//! Session-local cache backing Settings → Advanced → Device storage.
//! Only the numerical avatar/sticker slots and our authenticated media
//! entries participate. Downloads, dialog snapshots, saved message history
//! and session files are outside these namespaces.
use super::{atomic::write_atomic,protected::{self,directory,redirected,small_file}};
use crate::model::{MediaKind, MediaPreview};
use serde::{Deserialize,Serialize};
use std::{
    collections::HashMap, fs, io, path::{Path,PathBuf},
    sync::{Arc, Mutex, MutexGuard, OnceLock, Weak, atomic::{AtomicU64,Ordering}},
    time::{Duration,SystemTime,Instant},
};

mod index;
use index::Index;
#[cfg(test)] mod tests;

pub const MB:u64=1024*1024;
pub const GB:u64=1024*MB;
pub const DAYS:[u32;16]=[7,14,21,31,59,90,120,151,181,212,243,273,304,334,365,0];
pub const CATEGORIES:usize=6;
pub const ALL:Selection=[true;CATEGORIES];
pub type Selection=[bool;CATEGORIES];
pub const AVATAR_SLOTS:u64=2048;
pub const STICKER_SLOTS:u64=256;
const MEDIA_DIR:&str="blocks-v1";

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
#[repr(usize)]
pub enum Category{Image,Sticker,Voice,Round,Animation,Media}

pub const TAGS:[Category;CATEGORIES]=[Category::Image,Category::Sticker,Category::Voice,
    Category::Round,Category::Animation,Category::Media];

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct Usage{pub bytes:u64,pub count:usize}

#[derive(Clone,Debug,Default)]
pub struct Snapshot{
    pub usage:[Usage;CATEGORIES],
    pub disk:Option<(u64,u64)>,
    pub limits:Limits,
}
impl Snapshot {
    pub fn sizes(&self, selected:Selection)->[u64;CATEGORIES] {
        std::array::from_fn(|i| if selected[i]{self.usage[i].bytes}else{0})
    }
    pub fn total(&self)->u64{self.sizes(ALL).into_iter().sum()}
}

/// Indices on the same three discrete scales as settings_local_storage.cpp.
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
pub struct Limits{pub total:u8,pub media:u8,pub time:u8}
impl Default for Limits {
    fn default()->Self{Self{total:9,media:9,time:3}}
}
impl Limits {
    pub fn total_bytes(self)->u64{let i=self.total as u64;if i<8{(i+2)*100*MB}else{(i-7)*GB}}
    pub fn media_bytes(self)->u64{let i=self.media as u64;if i<9{(i+1)*100*MB}else{(i-8)*GB}}
    fn allowed(self)->[u64;2]{[self.total_bytes().saturating_sub(self.media_bytes()),self.media_bytes()]}
    fn valid(self)->bool{self.total<18 && self.media<18 && self.time<16 && self.allowed()[0]>=100*MB}
    pub fn change_total(&mut self,value:u8) {
        self.total=value.min(17);
        if self.allowed()[0]<100*MB {
            self.media=(0..18).rev().find(|&media|{
                let trial=Self{media,..*self};
                trial.media_bytes()*2<=self.total_bytes()
            }).unwrap_or(0);
        }
    }
    pub fn change_media(&mut self,value:u8) {
        self.media=value.min(17);
        if self.allowed()[0]<100*MB {
            self.total=(0..18).find(|&total|{
                let trial=Self{total,..*self};
                trial.total_bytes()>=2*self.media_bytes()
            }).unwrap_or(17);
        }
    }
    fn lifetime(self)->Option<Duration>{
        let days=*DAYS.get(self.time as usize)?;
        (days>0).then(||Duration::from_secs(u64::from(days)*86400))
    }
}

pub fn root(session:&Path)->PathBuf{session.with_file_name("preview-cache-v1")}

#[derive(Clone)]
pub struct Store(Arc<Inner>);

struct Inner {
    root:PathBuf,
    index:Mutex<Option<Index>>,
    initial:OnceLock<Limits>,
    version:AtomicU64,
    generation:[AtomicU64;CATEGORIES],
    writers:Arc<tokio::sync::Semaphore>,
}
impl Store {
    // A connection restart, an open player and the settings panel may
    // overlap. They must see the same index and invalidation generations.
    pub fn new(session:&Path)->Self {
        static STORES:OnceLock<Mutex<HashMap<PathBuf,Weak<Inner>>>>=OnceLock::new();
        let dir=root(session);
        let mut registry=STORES.get_or_init(Default::default).lock().unwrap_or_else(|e|e.into_inner());
        registry.retain(|_,store|store.strong_count()>0);
        if let Some(handle)=registry.get(&dir).and_then(Weak::upgrade) {return Self(handle)}
        let handle=Arc::new(Inner{root:dir.clone(),index:Mutex::new(None),initial:OnceLock::new(),version:AtomicU64::new(0),generation:Default::default(),writers:Arc::new(tokio::sync::Semaphore::new(3))});
        registry.insert(dir,Arc::downgrade(&handle));
        Self(handle)
    }
    fn lock(&self)->MutexGuard<'_,Option<Index>>{self.0.index.lock().unwrap_or_else(|e|e.into_inner())}
    fn prefs(&self)->PathBuf{self.0.root.join("limits.json")}
    fn limits(&self)->Limits{
        if !directory(&self.0.root).unwrap_or(false){return Limits::default()}
        small_file(&self.prefs(),512).ok().and_then(|v|serde_json::from_slice::<Limits>(&v).ok()).filter(|s|s.valid()).unwrap_or_default()
    }
    fn current<'a>(&self, guard:&'a mut Option<Index>)->io::Result<&'a mut Index>{
        if guard.is_none(){
            *guard=Some(Index::scan(&self.0.root,self.limits())?);
        }
        Ok(guard.as_mut().unwrap())
    }
    pub fn version(&self)->u64 {self.0.version.load(Ordering::Acquire)}
    fn dirty(&self){self.0.version.fetch_add(1,Ordering::Release);}
    pub fn stats(&self)->io::Result<Snapshot>{
        Ok(self.current(&mut self.lock())?.snapshot(&self.0.root))
    }
    pub fn inspect(&self)->io::Result<Snapshot>{
        let mut index=self.lock();
        let scanned=Index::scan(&self.0.root,self.limits())?;
        let result=scanned.snapshot(&self.0.root);
        *index=Some(scanned);
        Ok(result)
    }
    pub fn change(&self,limits:Limits)->io::Result<Snapshot>{
        if !limits.valid(){return Err(io::ErrorKind::InvalidInput.into())}
        let mut guard=self.lock();
        let index=self.current(&mut guard)?;
        if index.limits!=limits {
            directory(&self.0.root)?;
            write_atomic(&self.prefs(),&serde_json::to_vec(&limits)?)?;
            index.limits=limits;
            index.next_check=None;
            self.dirty();
            index.enforce(&self.0.root)?;
        }
        Ok(index.snapshot(&self.0.root))
    }
    pub fn clear(&self,selected:Selection)->io::Result<Snapshot>{
        let mut guard=self.lock();
        let mut disk=Index::scan(&self.0.root,self.limits())?;
        for (i,&checked) in selected.iter().enumerate(){
            if checked{self.0.generation[i].fetch_add(1,Ordering::AcqRel);}
        }
        // Update the index even if one of the entries was locked by Windows.
        let result=disk.clear(&self.0.root,selected);
        let stats=disk.snapshot(&self.0.root);
        *guard=Some(disk);
        self.dirty();
        result.map(|()|stats)
    }
    fn generation(&self,category:Category)->u64{self.0.generation[category as usize].load(Ordering::Acquire)}
    fn write(&self,path:&Path,tag:Category,bytes:&[u8],generation:u64)->io::Result<()>{
        let mut guard=self.lock();
        if self.generation(tag)!=generation{return Ok(())}
        let root=&self.0.root;
        directory(root)?;
        directory(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        // Legacy slots had no last-use tracking. Start their retention
        // window at migration instead of expiring them on first launch.
        if self.version()==0 && (directory(&root.join("avatars"))? || directory(&root.join("stickers"))?)
            && !self.prefs().exists() && !root.join(MEDIA_DIR).exists(){
            fs::create_dir_all(self.0.root.join(MEDIA_DIR))?;
        }
        let index=self.current(&mut guard)?;
        if bytes.len() as u64>index.limits.allowed()[usize::from(tag==Category::Media)] { return Ok(()) }
        write_atomic(path,bytes)?;
        self.dirty();
        let written=fs::symlink_metadata(path)?.modified()?;
        index.record(path.to_owned(),tag,bytes.len() as u64,written);
        index.enforce(root)
    }
    pub(crate) fn write_slot(&self, path:&Path,tag:Category,bytes:&[u8]){
        let _=self.write(path,tag,bytes,self.generation(tag));
    }
    pub(crate) fn read_slot(&self,path:&Path,limit:u64)->Option<Vec<u8>>{
        if !directory(&self.0.root).ok()? || !directory(path.parent()?).ok()? {return None}
        let bytes=small_file(path,limit).ok()?;
        // Do not hold up warm startup for a directory scan. If the user
        // configured expiry it also applies before the first new write.
        let mut guard=self.lock();
        let limits=guard.as_ref().map_or_else(||*self.0.initial.get_or_init(||self.limits()),|i|i.limits);
        let now=SystemTime::now();
        let mut used=fs::symlink_metadata(path).ok()?.modified().ok()?;
        if used.elapsed().unwrap_or_default()>=Duration::from_secs(86400) && path.parent()?.file_name()?!=MEDIA_DIR {
            used=used.max(index::legacy_floor(&self.0.root));
        }
        let age=now.duration_since(used).unwrap_or_default();
        if limits.lifetime().is_some_and(|life|age>life){return None}
        if age>=Duration::from_secs(3600)
            && let Ok(file)=fs::OpenOptions::new().write(true).open(path){
            let _=file.set_modified(now);
        }
        if let Some(index)=&mut *guard {index.touch(path,now)}
        Some(bytes)
    }
    /// Saved-music art shares the quota and cleanup category for images,
    /// but has its own surface. A photo id can equal a document id.
    pub(crate) fn cover(&self, account: i64, id: i64, size: i64) -> Option<Source> {
        if account <= 0 || id == 0 || size <= 0 { return None; }
        let tag = Category::Image;
        Some(Source {
            store: self.clone(), tag, account, id, size: size as u64,
            generation: self.generation(tag),
        })
    }
    pub fn source(&self,account:i64,info:&MediaPreview)->Option<Source>{
        if account<=0 || info.id==0 ||info.archived || info.ttl_seconds.is_some() || info.geo.is_some() || info.spoiler {return None}
        let tag=match info.kind{
            MediaKind::Sticker=>return None,
            MediaKind::Photo=>Category::Image,
            MediaKind::Gif=>Category::Animation,
            MediaKind::Audio if info.voice_waveform.is_some()=>Category::Voice,
            MediaKind::Video if info.round=>Category::Round,
            _=>Category::Media,
        };
        Some(Source{store:self.clone(),tag,account,id:info.id,size:info.file_size.unwrap_or_default(),generation:self.generation(tag)})
    }
}

#[derive(Clone)]
pub struct Source {
    store:Store,tag:Category,account:i64,id:i64,size:u64,generation:u64,
}
#[derive(Clone,Copy)]
pub enum Part{Preview,Animation,Image,Range(u64),Cover}
impl Part{
    fn max(self)->u64{match self{
        Self::Preview|Self::Cover=>4*MB,Self::Animation=>12*MB,Self::Image=>32*MB,Self::Range(_)=>MB,
    }}
}
impl Source {
    fn path(&self,part:Part)->PathBuf{
        use ring::digest::{Context,SHA256};
        let (surface,offset)=match part{Part::Preview=>(0,0),Part::Animation=>(1,0),Part::Image=>(2,0),Part::Range(n)=>(3,n),Part::Cover=>(4,0)};
        let mut hash=Context::new(&SHA256);
        hash.update(b"rayugram.media.v1");
        hash.update(&[surface,self.tag as u8]);
        for value in [self.account as u64,self.id as u64,self.size,offset] {hash.update(&value.to_le_bytes());}
        let mut name=format!("{}-",self.tag as usize);
        for byte in hash.finish().as_ref(){use std::fmt::Write;let _=write!(&mut name,"{byte:02x}");}
        self.store.0.root.join(MEDIA_DIR).join(name)
    }
    pub async fn read(&self,part:Part)->Option<Vec<u8>>{
        let src=self.clone();
        tokio::task::spawn_blocking(move||{
            let path=src.path(part);
            let protected=src.store.read_slot(&path,part.max()+4096)?;
            let mut data=protected::open(path.file_name()?.to_str()?.as_bytes(),&protected).ok()?;
            if data.is_empty() || data.len() as u64>part.max() || src.generation!=src.store.generation(src.tag){return None}
            Some(std::mem::take(&mut *data))
        }).await.ok()?
    }
    fn publish(&self,part:Part,data:&[u8])->io::Result<()>{
        if data.is_empty() || data.len() as u64>part.max(){return Err(io::ErrorKind::InvalidData.into())}
        let path=self.path(part);
        let scope=path.file_name().and_then(|s|s.to_str()).ok_or(io::ErrorKind::InvalidInput)?;
        let encrypted=protected::seal(scope.as_bytes(),data)?;
        self.store.write(&path,self.tag,&encrypted,self.generation)
    }
    pub fn queue(&self,part:Part,bytes:&[u8]){
        // Caching is best effort and never blocks the playback or UI thread.
        let Ok(permit)=self.store.0.writers.clone().try_acquire_owned() else{return};
        if bytes.is_empty() || bytes.len() as u64>part.max() || self.generation!=self.store.generation(self.tag){return}
        let (source,data)=(self.clone(),bytes.to_vec());
        tokio::task::spawn_blocking(move||{let _permit=permit;let _=source.publish(part,&data);});
    }
}

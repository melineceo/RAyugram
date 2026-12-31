//! Explicit downloads only. Never discover files by enumerating Downloads.
//! A catalog is local to one authorised Telegram account and one session,
//! and is not part of the cache emptied by Device storage.
use super::{atomic::write_atomic,protected};
use serde::{Serialize,Deserialize};
use std::{fs,io,path::{Path,PathBuf},sync::{Arc,Mutex,MutexGuard,
    atomic::{AtomicU8,AtomicU64,AtomicBool,Ordering}}};

mod disk;
pub(crate) mod opener;
pub(crate) use disk::mark_downloaded;
pub(crate) fn check_folder(path:&Path)->io::Result<()>{protected::directory(path).map(|_|())}

const MAX_INDEX:u64=32*1024*1024;
const RECEIVING:u8=0;
const CANCELLED:u8=1;
const PUBLISHING:u8=2;
const FINISHED:u8=3;

pub(crate) type Id=u64;
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub(crate) struct Origin{
    pub chat:i64,
    pub message:i32,
    pub media:i64,
    pub can_forward:bool,
    #[serde(default)]
    pub caption:bool,
}

#[derive(Clone,Debug,Serialize,Deserialize)]
pub(crate) struct Entry{
    pub id:Id,
    pub origin:Origin,
    pub path:PathBuf,
    pub started:i64,
    temporary:bool,
    identity:disk::Identity,
    // Transient completion time. A catalog read after a restart is never a new download.
    #[serde(skip)]
    finished:Option<std::time::Instant>,
}

#[derive(Clone)]
pub(crate) struct Row{
    pub account:i64,
    pub id:Id,
    pub origin:Origin,
    pub path:PathBuf,
    pub total:u64,
    pub started:i64,
    transfer:Option<Arc<Transfer>>,
    pub finished:Option<std::time::Instant>,
}
impl Row {
    pub fn active(&self)->bool{self.transfer.is_some()}
    pub fn received(&self)->u64{self.transfer.as_ref().map_or(self.total,|t|t.bytes.load(Ordering::Relaxed))}
    pub fn cancel(&self){if let Some(active)=&self.transfer{active.cancel();}}
    pub fn name(&self)->String{self.path.file_name().unwrap_or_default().to_string_lossy().into_owned()}
}

struct Transfer{
    bytes:AtomicU64,
    status:AtomicU8,
    stop:tokio::sync::Notify,
}
impl Transfer{
    fn cancel(&self){
        if self.status.compare_exchange(RECEIVING,CANCELLED,Ordering::AcqRel,Ordering::Acquire).is_ok(){
            self.stop.notify_one();
        }
    }
}

#[derive(Clone)]
pub(crate) struct Manager(Arc<Inner>);
struct Inner {
    account:i64,
    file:PathBuf,
    binding:Vec<u8>,
    temporary:PathBuf,
    data:Mutex<Option<Vec<Entry>>>,
    active:Mutex<Vec<Row>>,
    version:AtomicU64,
    ended:AtomicBool,
}
fn lock<T>(data:&Mutex<T>)->MutexGuard<'_,T>{
    data.lock().unwrap_or_else(|e|e.into_inner())
}
fn invalid()->io::Error{
    io::Error::new(io::ErrorKind::InvalidData,"Не удалось прочитать список загрузок.")
}
fn missing(error:&io::Error)->bool{
    matches!(error.kind(),io::ErrorKind::NotFound|io::ErrorKind::InvalidData)
}
impl Manager{
    pub fn new(session:&Path,account:i64)->Self{
        let file=session.with_file_name(format!("downloads-v1-{account}.dat"));
        let temporary=session.with_file_name(format!("temp_{account}"));
        let binding=format!("rayugram.downloads.v1/{account}/{}",session.to_string_lossy()).into_bytes();
        Self(Arc::new(Inner{account,file,binding,temporary,data:Mutex::new(None),active:Mutex::new(Vec::new()),
            version:AtomicU64::new(0),ended:AtomicBool::new(false)}))
    }
    pub fn account(&self)->i64{self.0.account}
    pub fn version(&self)->u64{self.0.version.load(Ordering::Acquire)}
    fn dirty(&self){self.0.version.fetch_add(1,Ordering::Release);}
    pub fn temporary(&self)->&Path{&self.0.temporary}
    fn read(&self)->io::Result<Vec<Entry>>{
        let bytes=match protected::small_file(&self.0.file,MAX_INDEX+4096){
            Err(err) if err.kind()==io::ErrorKind::NotFound=>return Ok(Vec::new()),
            other=>other?
        };
        let plain=protected::open(&self.0.binding,&bytes)?;
        let entries:Vec<Entry>=serde_json::from_slice(&plain).map_err(|_|invalid())?;
        if entries.iter().any(|e|!e.path.is_absolute()||e.origin.media==0||e.origin.message<=0
            ||e.origin.chat==0||e.identity.size==0||e.temporary&&e.path.parent()!=Some(self.temporary())){
            return Err(invalid());
        }
        Ok(entries)
    }
    fn persist(&self,entries:&[Entry])->io::Result<()>{
        if entries.is_empty(){
            return match fs::remove_file(&self.0.file){
                Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(()),
                other=>other,
            };
        }
        let bytes=zeroize::Zeroizing::new(serde_json::to_vec(entries)?);
        if bytes.len() as u64>MAX_INDEX{return Err(invalid());}
        let protected=protected::seal(&self.0.binding,&bytes)?;
        write_atomic(&self.0.file,&protected)
    }
    fn data<'a>(&self,guard:&'a mut Option<Vec<Entry>>)->io::Result<&'a mut Vec<Entry>>{
        if self.0.ended.load(Ordering::Acquire){return Err(io::ErrorKind::NotConnected.into());}
        if guard.is_none(){*guard=Some(self.read()?);}
        Ok(guard.as_mut().unwrap())
    }
    pub fn start(&self,origin:Origin)->Ticket{
        let id=uuid::Uuid::new_v4().as_u128() as u64;
        Ticket{manager:self.clone(),id,origin,started:chrono::Utc::now().timestamp_millis(),
            transfer:Arc::new(Transfer{bytes:AtomicU64::new(0),status:AtomicU8::new(RECEIVING),stop:Default::default()})}
    }

    /// Called on a background thread only. An unavailable removable drive
    /// must never stall a frame. Keep offline items in the on-disk catalog.
    pub fn list(&self)->io::Result<Vec<Row>>{
        let mut guard=lock(&self.0.data);
        let data=self.data(&mut guard)?;
        let mut rows=lock(&self.0.active).clone();
        let mut seen=rows.iter().map(|r|(r.origin.chat,r.origin.message,r.origin.media)).collect::<std::collections::HashSet<_>>();
        for entry in data.iter().rev(){
            let key=(entry.origin.chat,entry.origin.message,entry.origin.media);
            if !seen.contains(&key) && disk::read(&entry.path).is_ok_and(|id|id==entry.identity){
                seen.insert(key);
                rows.push(Row{account:self.account(),id:entry.id,origin:entry.origin,path:entry.path.clone(),
                    total:entry.identity.size,started:entry.started,transfer:None,finished:entry.finished});
            }
        }
        rows.sort_by_key(|r|std::cmp::Reverse(r.started));
        Ok(rows)
    }
    pub fn verified_path(&self,id:Id)->io::Result<PathBuf>{
        let mut guard=lock(&self.0.data);
        let item=self.data(&mut guard)?.iter().find(|e|e.id==id).ok_or(io::ErrorKind::NotFound)?;
        if disk::read(&item.path)?!=item.identity{return Err(invalid());}
        Ok(item.path.clone())
    }

    /// Called only for IDs captured before the explicit confirmation.
    /// Never turn an empty selection into an unbounded delete.
    pub fn remove(&self,ids:&[Id])->io::Result<()>{
        if ids.is_empty(){return Ok(());}
        let mut guard=lock(&self.0.data);
        let data=self.data(&mut guard)?;
        for active in lock(&self.0.active).iter().filter(|t|ids.contains(&t.id)){active.cancel();}
        let before=data.len();
        let mut result=Ok(());
        data.retain(|item|{
            if !ids.contains(&item.id){return true;}
            match disk::remove(&item.path,item.identity){
                Ok(())=>false,
                Err(e) if missing(&e)=>false,
                Err(e)=>{result=Err(e);true}
            }
        });
        self.dirty();
        if before!=data.len(){self.persist(data)?;}
        result
    }

    pub fn logout(&self)->io::Result<()>{
        let mut guard=lock(&self.0.data);
        self.0.ended.store(true,Ordering::Release);
        for row in lock(&self.0.active).drain(..){row.cancel();}
        let data=guard.take().map_or_else(||self.read(),Ok);
        let mut result=Ok(());
        match data{
            Ok(entries)=>for entry in entries.into_iter().filter(|e|e.temporary&&e.path.parent()==Some(self.temporary())){
                if let Err(e)=disk::remove(&entry.path,entry.identity) && !missing(&e){result=Err(e);}
            },
            Err(e)=>result=Err(e),
        }
        self.dirty();
        // Non-empty folders may contain user files and are always retained.
        if protected::directory(self.temporary()).unwrap_or(false){let _=fs::remove_dir(self.temporary());}
        self.persist(&[])?;
        result
    }
}

pub(crate) struct Ticket{
    manager:Manager,
    id:Id,
    origin:Origin,
    transfer:Arc<Transfer>,
    started:i64,
}
impl Ticket{
    pub fn temporary(&self)->PathBuf{self.manager.temporary().into()}
    pub fn begin(&self,path:PathBuf,expected:Option<u64>){
        if self.manager.0.ended.load(Ordering::Acquire){self.transfer.cancel();return;}
        lock(&self.manager.0.active).push(Row{account:self.manager.account(),id:self.id,
            origin:self.origin,path,total:expected.unwrap_or_default(),started:self.started,transfer:Some(self.transfer.clone()),finished:None});
        self.manager.dirty();
    }
    pub fn update(&self,bytes:u64){
        self.transfer.bytes.store(bytes,Ordering::Relaxed);
    }
    pub async fn cancelled(&self){
        if self.transfer.status.load(Ordering::Acquire)!=CANCELLED{self.transfer.stop.notified().await;}
    }
    /// Validate the completed temporary file first. Publishing, recording
    /// and logout are serialized. A catalog error does not invalidate an
    /// already completed user save.
    pub fn publish(&self,part:&Path,temporary:bool,move_file:impl FnOnce()->anyhow::Result<PathBuf>)->anyhow::Result<Option<(PathBuf,Option<String>)>>{
        let manager=&self.manager;
        let mut guard=lock(&manager.0.data);
        if manager.0.ended.load(Ordering::Acquire) ||
            self.transfer.status.compare_exchange(RECEIVING,PUBLISHING,Ordering::AcqRel,Ordering::Acquire).is_err(){return Ok(None);}
        mark_downloaded(part);
        let identity=disk::read(part);
        let path=move_file()?;
        let record=||->io::Result<()>{
            let identity=identity?;
            if disk::read(&path)?!=identity || temporary && path.parent()!=Some(manager.temporary()){return Err(invalid());}
            let data=manager.data(&mut guard)?;
            data.retain(|e|e.path!=path);
            data.push(Entry{id:self.id,origin:self.origin,path:path.clone(),started:self.started,temporary,identity,finished:Some(std::time::Instant::now())});
            manager.persist(data)
        };
        let error=record().err().map(|e|format!("Не удалось сохранить историю загрузок. {e}"));
        self.transfer.status.store(FINISHED,Ordering::Release);
        Ok(Some((path,error)))
    }
}
impl Drop for Ticket{
    fn drop(&mut self){
        lock(&self.manager.0.active).retain(|r|r.id!=self.id);
        self.manager.dirty();
    }
}

#[cfg(all(test,windows))]
pub(crate) mod tests;

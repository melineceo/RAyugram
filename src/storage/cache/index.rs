use super::*;

#[derive(Clone,Copy)]
struct Record {
    tag:Category,
    size:u64,
    used:SystemTime,
}
impl Record {
    fn pool(self)->usize {usize::from(self.tag==Category::Media)}
}

pub(super) struct Index {
    pub(super) limits:Limits,
    files:HashMap<PathBuf,Record>,
    bytes:[u64;2],
    pub(super) next_check:Option<Instant>,
}

fn category(directory:&str,name:&str)->Option<Category>{
    match directory {
        "avatars"|"stickers"=>{
            let n=name.parse::<u64>().ok()?;
            if name!=n.to_string(){return None;}
            match directory{
                "avatars" if n<AVATAR_SLOTS=>Some(Category::Image),
                "stickers" if n<STICKER_SLOTS=>Some(Category::Sticker),
                _=>None
            }
        }
        MEDIA_DIR=>{
            let (tag,key)=name.split_once('-')?;
            if tag.len()!=1 || key.len()!=64 || !key.as_bytes().iter().all(u8::is_ascii_hexdigit){return None;}
            let n=tag.parse::<usize>().ok()?;
            TAGS.get(n).copied()
        }
        _=>None
    }
}
fn scan_metadata(path:&Path)->io::Result<Option<fs::Metadata>>{
    match fs::symlink_metadata(path) {
        Ok(info) if info.is_file() && !redirected(&info)=>Ok(Some(info)),
        Ok(_)=>Ok(None),
        Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(None),
        Err(e)=>Err(e),
    }
}

pub(super) fn legacy_floor(root:&Path)->SystemTime {
    if root.join("limits.json").exists(){return SystemTime::UNIX_EPOCH;}
    fs::symlink_metadata(root.join(MEDIA_DIR)).and_then(|m|m.created()).unwrap_or_else(|_|SystemTime::now())
}

impl Index {
    pub(super) fn scan(root:&Path,limits:Limits)->io::Result<Self>{
        let mut state=Self{limits,files:HashMap::new(),bytes:[0;2],next_check:None};
        if !directory(root)?{return Ok(state)}
        let legacy=legacy_floor(root);
        for dir in ["avatars","stickers",MEDIA_DIR]{
            let path=root.join(dir);
            if !directory(&path)?{continue}
            for item in fs::read_dir(&path)?{
                let item=item?;
                let Some(tag)=item.file_name().to_str().and_then(|s|category(dir,s))else{continue};
                let Some(attrs)=scan_metadata(&item.path())? else{continue};
                let used=attrs.modified()?;
                state.record(item.path(),tag,attrs.len(),if dir==MEDIA_DIR{used}else{used.max(legacy)});
            }
        }
        Ok(state)
    }
    pub(super) fn record(&mut self,path:PathBuf,tag:Category,size:u64,used:SystemTime){
        let value=Record{tag,size,used};
        if let Some(old)=self.files.insert(path,value){
            self.bytes[old.pool()]=self.bytes[old.pool()].saturating_sub(old.size);
        }
        self.bytes[value.pool()]=self.bytes[value.pool()].saturating_add(size);
    }
    pub(super) fn snapshot(&self,root:&Path)->Snapshot{
        let mut stats=Snapshot{limits:self.limits,disk:capacity(root),..Default::default()};
        for record in self.files.values(){
            let bucket=&mut stats.usage[record.tag as usize];
            bucket.count+=1;
            bucket.bytes=bucket.bytes.saturating_add(record.size);
        }
        stats
    }
    pub(super) fn touch(&mut self,path:&Path,now:SystemTime){
        if let Some(record)=self.files.get_mut(path){record.used=now;}
    }
    // Entries are generated locally and never contain an arbitrary path.
    // Check scope again at removal because a directory may have been
    // replaced after scanning and before the user clicks Clear.
    fn remove(&mut self,root:&Path,path:&Path)->io::Result<()>{
        let Some(folder)=path.parent().filter(|p|p.parent()==Some(root)) else{return Err(io::ErrorKind::InvalidInput.into())};
        let dir=folder.file_name().and_then(|n|n.to_str()).ok_or(io::ErrorKind::InvalidInput)?;
        let kind=path.file_name().and_then(|n|n.to_str()).and_then(|n|category(dir,n));
        let Some(&record)=self.files.get(path) else{return Ok(())};
        if kind!=Some(record.tag){return Err(io::ErrorKind::InvalidInput.into())}
        if directory(root)? && directory(folder)? && let Some(attrs)=scan_metadata(path)? {
            if attrs.len()!=record.size || attrs.modified()?>record.used{
                self.record(path.to_owned(),record.tag,attrs.len(),attrs.modified()?);
                return Ok(())
            }
            match fs::remove_file(path){
                Ok(())=>(),
                Err(e) if e.kind()==io::ErrorKind::NotFound=>(),
                Err(e)=>return Err(e),
            }
        }
        self.bytes[record.pool()]=self.bytes[record.pool()].saturating_sub(record.size);
        self.files.remove(path);
        Ok(())
    }
    pub(super) fn clear(&mut self,root:&Path,selection:Selection)->io::Result<()>{
        let remove=self.files.iter().filter(|(_,r)|selection[r.tag as usize]).map(|(path,_)|path.clone()).collect::<Vec<_>>();
        let mut result=Ok(());
        for path in remove{
            if let Err(e)=self.remove(root,&path){result=Err(e);}
        }
        result
    }
    pub(super) fn enforce(&mut self,root:&Path)->io::Result<()>{
        let allowed=self.limits.allowed();
        let now=Instant::now();
        if self.next_check.is_some_and(|n|n>now) && (0..2).all(|i|self.bytes[i]<=allowed[i]) {return Ok(())}
        self.next_check=Some(now+Duration::from_secs(3600));
        self.trim(root,allowed,self.limits.lifetime(),SystemTime::now())
    }
    pub(super) fn trim(&mut self,root:&Path,allowed:[u64;2],age:Option<Duration>,now:SystemTime)->io::Result<()>{
        let mut oldest:Vec<_>=self.files.iter().map(|(p,r)|(p.clone(),*r)).collect();
        oldest.sort_unstable_by(|(a,x),(b,y)|x.used.cmp(&y.used).then_with(||a.cmp(b)));
        let mut result=Ok(());
        for (path,r) in oldest {
            let expired=age.is_some_and(|limit|now.duration_since(r.used).is_ok_and(|elapsed|elapsed>limit));
            if (expired || self.bytes[r.pool()]>allowed[r.pool()]) && let Err(e)=self.remove(root,&path) {result=Err(e);}
        }
        result
    }
}

#[cfg(windows)]
fn capacity(root:&Path)->Option<(u64,u64)>{
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let folder=root.parent()?;
    let path=folder.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let (mut total,mut free)=(0,0);
    // SAFETY: path is nul terminated and the output pointers live for the call.
    let ok=unsafe{GetDiskFreeSpaceExW(path.as_ptr(),&mut free,&mut total,std::ptr::null_mut())};
    (ok!=0&&total>0).then_some((total,free.min(total)))
}
#[cfg(not(windows))]
fn capacity(_:&Path)->Option<(u64,u64)>{None}

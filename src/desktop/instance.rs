//! One Windows instance per profile, as in Core::Sandbox. Activation
//! requests are validated both at startup and at the receiving end.
use super::{links::Kind, protocols};
use crate::storage::{atomic::write_atomic,protected};
use std::{ffi::OsString,fs::{self,File,TryLockError},io,os::windows::fs::OpenOptionsExt,
    path::{Path,PathBuf,Component,Prefix},sync::{Arc,atomic::{AtomicIsize,Ordering},mpsc},
    time::{Duration,Instant}};
use tokio::{io::{AsyncReadExt,AsyncWriteExt},net::windows::named_pipe::{
    ClientOptions,NamedPipeServer,ServerOptions},runtime::{Builder,Runtime},sync::oneshot,time::timeout};
use uuid::Uuid;
use windows_sys::Win32::{
    Storage::FileSystem::{FILE_SHARE_READ,FILE_SHARE_WRITE,FILE_FLAG_OPEN_REPARSE_POINT,SECURITY_IDENTIFICATION},
    UI::WindowsAndMessaging::{PostMessageW,WM_APP,AllowSetForegroundWindow},
};

const LIMIT:usize=256*1024;
const BINDING:&[u8]=b"RAyugram startup rendezvous 1";
pub(crate) const ACTIVATE:u32=WM_APP+0x48;

#[derive(Default,PartialEq,serde::Serialize,serde::Deserialize)]
#[cfg_attr(test,derive(Debug,Clone))]
pub(crate) enum Activation {
    #[default] Show,
    Files(Vec<PathBuf>),
    Url(String),
    ImportAyuHistory,
}

impl Activation {
    fn validate(&self)->io::Result<()>{
        match self{
            Self::Show|Self::ImportAyuHistory=>Ok(()),
            Self::Files(files) if !files.is_empty()=>validate(files),
            Self::Url(raw) if raw.len()<=8192
                && !raw.contains(['"','\\'])
                && !raw.chars().any(|c|c.is_control()||c.is_whitespace())
                && raw.split_once("://").is_some_and(|(scheme,tail)|{
                    (scheme.eq_ignore_ascii_case("tg")||scheme.eq_ignore_ascii_case("tonsite"))
                        && !tail.is_empty() && !tail.starts_with('/')
                }) => Ok(()),
            _=>Err(io::ErrorKind::InvalidInput.into())
        }
    }
}

#[derive(Default,PartialEq)]
#[cfg_attr(test,derive(Debug))]
struct Launch{autostart:bool,request:Activation}

fn valid_path(path:&Path)->bool{
    let mut components=path.components();
    if !matches!(components.next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
        || components.next()!=Some(Component::RootDir)||path.file_name().is_none(){return false;}
    components.all(|c|{
        let Component::Normal(part)=c else{return false};
        let Some(part)=part.to_str() else{return false};
        if part.is_empty()||part.ends_with(['.',' '])||part.contains([':', '*','?','"','<','>','|'])
            ||part.chars().any(char::is_control){return false;}
        // DOS devices remain special even with a normal-looking extension.
        let stem=part.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
        let port=stem.strip_prefix("COM").or_else(||stem.strip_prefix("LPT"));
        !matches!(stem.as_str(),"CON"|"CONOUT$"|"CONIN$"|"AUX"|"NUL"|"PRN")
            && !port.is_some_and(|s|s.chars().count()==1&&s.contains(['0','1','2','3','4','5','6','7','8','9','¹','²','³']))
    })
}

fn validate(files:&[PathBuf])->io::Result<()>{
    if files.len()>512||!files.iter().all(|p|valid_path(p)){
        return Err(io::Error::new(io::ErrorKind::InvalidInput,"Выберите файлы на локальном диске."));
    }
    Ok(())
}

impl Launch{
    fn parse(mut args:impl Iterator<Item=OsString>)->io::Result<Self>{
        match args.next(){
            Some(arg) if arg==Kind::Startup.arg()&&args.next().is_none()=>Ok(Self{autostart:true,..Default::default()}),
            Some(arg) if arg=="--import-ayu-history"=>{
                // An activation can only offer a chooser. A path supplied
                // by a second process must never authorize a database read.
                if args.next().is_some(){return Err(io::ErrorKind::InvalidInput.into())}
                Ok(Self{autostart:false,request:Activation::ImportAyuHistory})
            }
            Some(arg) if arg==Kind::SendTo.arg()=>{
                let files=args.map(PathBuf::from).collect::<Vec<_>>();
                if files.is_empty(){return Ok(Self::default())}
                let request=Activation::Files(files);
                request.validate()?;
                Ok(Self{autostart:false,request})
            }
            Some(arg) if arg==protocols::ARG=>{
                let address=args.next().and_then(|s|s.into_string().ok()).ok_or(io::ErrorKind::InvalidInput)?;
                if args.next().is_some(){return Err(io::ErrorKind::InvalidInput.into())}
                let request=Activation::Url(address);
                request.validate()?;
                Ok(Self{autostart:false,request})
            }
            _=>Ok(Self::default()),
        }
    }
}

fn pipe_name(id:Uuid)->String{format!(r"\\.\pipe\RAyugram-{id}")}
fn runtime()->io::Result<Runtime>{Builder::new_current_thread().enable_all().build()}

pub(crate) struct Instance{
    _lock:File,
    contact:PathBuf,
    stop:Option<oneshot::Sender<()>>,
    job:Option<std::thread::JoinHandle<()>>,
    hwnd:Arc<AtomicIsize>,
    inbox:mpsc::Receiver<Activation>,
    pub(crate) autostart:bool,
}

impl Instance{
    pub(crate) fn start(base:&crate::config::AppPaths)->io::Result<Option<Self>>{
        Self::claim(base.session.parent().ok_or(io::ErrorKind::InvalidInput)?,Launch::parse(std::env::args_os().skip(1))?)
    }
    fn claim(dir:&Path,launch:Launch)->io::Result<Option<Self>>{
        // Allow subsequent launches to try the lock. Do not truncate an
        // existing file or permit replacement while this handle is alive.
        let lock=File::options().create(true).truncate(false).read(true).write(true)
            .share_mode(FILE_SHARE_READ|FILE_SHARE_WRITE).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(dir.join("instance.lock"))?;
        if protected::redirected(&lock.metadata()?){return Err(io::ErrorKind::InvalidInput.into());}
        let contact=dir.join("instance.bin");
        let deadline=Instant::now()+Duration::from_secs(5);
        let mut client=None;
        loop{
            match lock.try_lock(){
                Ok(())=>break,
                Err(TryLockError::Error(e))=>return Err(e),
                Err(TryLockError::WouldBlock)=>{
                    if launch.autostart{return Ok(None)}
                    if client.is_none(){client=Some(runtime()?);}
                    // The first process may still be constructing the pipe.
                    // Retry discovery only. Never retry a delivered request.
                    if let Some(rt)=&client
                        && let Ok((id,mut stream))=rt.block_on(connect(&contact)){
                        rt.block_on(timeout_dialog(&mut stream,id,&launch.request))?;
                        return Ok(None);
                    }
                    if Instant::now()>=deadline{return Err(io::ErrorKind::TimedOut.into())}
                    std::thread::sleep(Duration::from_millis(45));
                }
            }
        }
        let rt=runtime()?;
        let id=Uuid::new_v4();
        let mut server={
            let _guard=rt.enter();
            ServerOptions::new().first_pipe_instance(true).reject_remote_clients(true).create(pipe_name(id))?
        };
        // An opaque per-process name, never any filenames or Telegram data.
        write_atomic(&contact,&protected::seal(BINDING,id.as_bytes())?)?;
        let (tx,inbox)=mpsc::sync_channel(8);
        if launch.request!=Activation::Show{let _=tx.try_send(launch.request);}
        let hwnd=Arc::new(AtomicIsize::new(0));
        let target=Arc::clone(&hwnd);
        let (stop,mut exit)=oneshot::channel();
        let job=std::thread::Builder::new().name("desktop-activation".into()).spawn(move||{
            rt.block_on(async move{
                loop{
                    tokio::select!{
                        _=&mut exit=>break,
                        connected=server.connect()=>{
                            if connected.is_err(){break}
                            let _=timeout(Duration::from_secs(3),accept(&mut server,id,&tx,&target)).await;
                            let _=server.disconnect();
                        }
                    }
                }
            });
        })?;
        Ok(Some(Self{_lock:lock,contact,stop:Some(stop),job:Some(job),hwnd,inbox,autostart:launch.autostart}))
    }
    pub(crate) fn attach(&self,hwnd:isize){self.hwnd.store(hwnd,Ordering::Release);}
    pub(crate) fn next(&self)->Option<Activation>{self.inbox.try_recv().ok()}
    pub(crate) fn discard(&self){while self.next().is_some(){}}
}
impl Drop for Instance{
    fn drop(&mut self){
        self.attach(0);
        let _=fs::remove_file(&self.contact);
        if let Some(stop)=self.stop.take(){let _=stop.send(());}
        if let Some(job)=self.job.take(){let _=job.join();}
    }
}

async fn connect(contact:&Path)->io::Result<(Uuid,tokio::net::windows::named_pipe::NamedPipeClient)>{
    let raw=protected::small_file(contact,4096)?;
    let id=Uuid::from_slice(&protected::open(BINDING,&raw)?).map_err(io::Error::other)?;
    let pipe=ClientOptions::new().security_qos_flags(SECURITY_IDENTIFICATION).open(pipe_name(id))?;
    Ok((id,pipe))
}

async fn timeout_dialog(pipe:&mut tokio::net::windows::named_pipe::NamedPipeClient,id:Uuid,request:&Activation)->io::Result<()>{
    timeout(Duration::from_secs(4),async{
        let data=protected::seal(id.as_bytes(),&serde_json::to_vec(request)?)?;
        if data.len()>LIMIT{return Err(io::ErrorKind::InvalidInput.into());}
        pipe.write_u32_le(data.len() as u32).await?;
        pipe.write_all(&data).await?;
        let pid=pipe.read_u32_le().await?;
        if pid==0{return Err(io::ErrorKind::WouldBlock.into())}
        // Shell launches can bring the original process to the foreground.
        if pid!=std::process::id(){unsafe{AllowSetForegroundWindow(pid);}}
        pipe.write_u8(1).await?;
        Ok(())
    }).await.map_err(io::Error::other)?
}
async fn accept(pipe:&mut NamedPipeServer,id:Uuid,tx:&mpsc::SyncSender<Activation>,hwnd:&AtomicIsize)->io::Result<()>{
    let n=pipe.read_u32_le().await? as usize;
    if n==0||n>LIMIT{return Err(io::ErrorKind::InvalidData.into());}
    let mut data=vec![0;n];
    pipe.read_exact(&mut data).await?;
    let request:Activation=serde_json::from_slice(&protected::open(id.as_bytes(),&data)?)?;
    request.validate()?;
    let accepted=tx.try_send(request).is_ok();
    pipe.write_u32_le(if accepted{std::process::id()}else{0}).await?;
    let _=timeout(Duration::from_secs(1),pipe.read_u8()).await;
    let handle=hwnd.load(Ordering::Acquire);
    if accepted && handle!=0{
        // Only wake the existing UI. The window message never carries data.
        unsafe{PostMessageW(handle as _,ACTIVATE,0,0);}
    }
    Ok(())
}

#[cfg(test)]
mod tests{
    use super::*;
    fn launch(args:&[&str])->io::Result<Launch>{Launch::parse(args.iter().map(OsString::from))}
    #[test]
    fn shell_protocol_rejects_file_mixing_and_malformed_addresses(){
        for bad in ["",r"C:\tmp\secret","tg://",r#"tg://user?id=123""#,"file://host/path",
            "https://t.me/user", "tg:///test", "tg://resolve?domain=a b","tg://user\n",r"tonsite://one\two"]{
            assert!(launch(&["-url",bad]).is_err());
        }
        assert!(launch(&["-url","tg://settings","--",r"C:\secret"]).is_err());
        assert!(launch(&["-url", &format!("tg://{}", "A".repeat(8193))]).is_err());
        assert!(Activation::Url("https://invalid.example".into()).validate().is_err());
        assert!(Activation::Files(vec![]).validate().is_err());
        assert_eq!(launch(&["--import-ayu-history"]).unwrap().request, Activation::ImportAyuHistory);
        assert!(launch(&["--import-ayu-history",r"C:\not-chosen.db"]).is_err());
    }
    #[test]
    fn shell_treats_user_input_as_one_local_batch_or_rejects_it(){
        assert_eq!(launch(&["-autostart"]).unwrap().autostart,true);
        assert_eq!(launch(&["-autostart","--"]).unwrap(),Launch::default());
        assert!(matches!(launch(&["--",r"C:\каталог\два слова;.png",r"D:\x\abc.1"]).unwrap().request,Activation::Files(f) if f.len()==2));
        for bad in [r"C:relative",r"\absolute",r"\\server\share\x",r"\\.\pipe\p",r"C:\folder\..\a",
            "tg://resolve?domain=user","https://example.org",r"C:\x:Ads",r"\\?\GLOBALROOT\z",r"C:\prn.jpg",r"C:\a\cOM1.txt"]{
            assert!(launch(&["--",r"C:\first",bad]).is_err(),"{bad}");
        }
        assert!(launch(&[r"C:\private.txt"]).unwrap().request==Activation::Show);
    }
    #[test]
    fn same_profile_hands_off_to_first_instance_without_writing_file_paths()->io::Result<()>{
        let dir=std::env::temp_dir().join(Uuid::new_v4().to_string());
        fs::create_dir(&dir)?;
        let first=Instance::claim(&dir,launch(&["-autostart"])?)?.unwrap();
        assert!(first.autostart);
        assert!(Instance::claim(&dir,launch(&["-autostart"])?)?.is_none());
        assert!(first.next().is_none());
        let files=launch(&["--",r"C:\Фото тест\1.jpg",r"C:\a.b"])?;
        let expected=files.request.clone();
        let initial=fs::read(&first.contact)?;
        assert!(Instance::claim(&dir,files)?.is_none());
        assert_eq!(first.next(),Some(expected));
        for url in ["tg://ayu/settings","tonsite://name.ton/"]{
            assert!(Instance::claim(&dir,launch(&["-url",url])?)?.is_none());
            assert_eq!(first.next(),Some(Activation::Url(url.into())));
        }
        for _ in 0..2{
            assert!(Instance::claim(&dir,Launch::default())?.is_none());
            assert_eq!(first.next(),Some(Activation::Show));
        }
        assert!(first.next().is_none());
        assert_eq!(fs::read(&first.contact)?,initial);
        drop(first);
        assert!(!dir.join("instance.bin").exists());
        let other=Instance::claim(&dir,launch(&["--",r"C:\this.png"])?)?.unwrap();
        assert_ne!(fs::read(&other.contact)?,initial);
        other.discard();
        assert!(other.next().is_none());
        drop(other);
        fs::remove_file(dir.join("instance.lock"))?;
        fs::remove_dir(dir)?;
        Ok(())
    }
}

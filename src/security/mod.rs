//! A single lock per process domain, shared by all account slots.
//! Expensive passcode work runs outside the UI and network runtimes.
mod local_key;
mod passcode;
mod session;
mod system;
#[cfg(test)]
mod tests;
pub(crate) use session::ProtectedSession;

use anyhow::{Context, Result, ensure};
use eframe::egui;
use local_key::{Envelope, Key};
use passcode::{PasscodePolicy, PasscodeRuntime, AutoLockDecision};
use serde::{Deserialize, Serialize};
use std::{fs, path::{Path,PathBuf}, sync::{Arc,Mutex,MutexGuard}, time::{Instant, Duration}};
use tokio::sync::{RwLock, oneshot};
use zeroize::Zeroizing;

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Config {
    envelope: Envelope,
    timeout: u32,
    hello: bool,
}

impl Config {
    fn read(path: &Path) -> Result<Option<Self>> {
        let contents = match fs::read(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            other => other?,
        };
        ensure!(contents.len()<=4096, "Повреждены настройки код-пароля");
        let config: Self = serde_json::from_slice(&contents)?;
        ensure!(config.envelope.valid() && valid_time(config.timeout), "Повреждены настройки код-пароля");
        Ok(Some(config))
    }
    fn save(&self, path: &Path) -> Result<()> {
        crate::storage::atomic::write_atomic(path,&serde_json::to_vec(self)?)?;
        Ok(())
    }
}

fn valid_time(seconds: u32)->bool {
    (60..86400).contains(&seconds) && seconds.is_multiple_of(60)
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Grant(u64);

pub(crate) enum Task {
    Create(Zeroizing<String>),
    Check(Zeroizing<String>),
    Unlock(Zeroizing<String>),
    Forget,
    Change(Grant,Zeroizing<String>),
    Disable(Grant),
    Timeout(Grant,u32),
    SystemUnlock(Grant,bool),
}

#[derive(Debug)]
pub(crate) enum Failure {
    Wrong, Same, Wait, Expired, Storage(anyhow::Error),
}
impl From<anyhow::Error> for Failure {
    fn from(error:anyhow::Error)->Self { Self::Storage(error) }
}
impl From<std::io::Error> for Failure {
    fn from(error:std::io::Error)->Self { Self::Storage(error.into()) }
}

pub(crate) type Reply = Result<Grant,Failure>;
pub(crate) type Pending = oneshot::Receiver<Reply>;
struct State{
    runtime:PasscodeRuntime,
    config:Option<Config>,
    epoch:u64,
    hello:Option<bool>,
    check:Option<oneshot::Receiver<bool>>,
}
struct Shared {
    base: Option<PathBuf>,
    state: Mutex<State>,
    key: RwLock<Option<Key>>,
}

#[derive(Clone)]
pub(crate) struct Lock(Arc<Shared>);

impl Lock {
    pub(crate) fn load(base: Option<PathBuf>)->Result<Self>{
        let config=base.as_ref().map(|p|Config::read(&p.with_file_name("local-passcode.json"))).transpose()?.flatten();
        let policy=config.as_ref().map(|c|PasscodePolicy::new(Duration::from_secs(c.timeout as u64))).transpose()?.unwrap_or_default();
        let runtime=PasscodeRuntime::new(config.is_some(),config.is_none(),true,Instant::now(),policy);
        Ok(Self(Arc::new(Shared{base,state:Mutex::new(State{runtime,config,epoch:0,hello:None,check:None}), key:Default::default()})))
    }
    fn state(&self)->MutexGuard<'_,State>{
        self.0.state.lock().expect("lock state")
    }
    fn base(&self)->Result<&Path>{
        self.0.base.as_deref().context("Нет доступа к каталогу аккаунтов")
    }
    fn slot(&self,path:&Path)->Result<u32>{
        let base=self.base()?;
        if path==base {return Ok(0);}
        let parent=path.parent().context("Неверный каталог сеанса")?;
        let slot=parent.file_name().and_then(|s|s.to_str()?.parse::<u32>().ok()).context("Неверный номер сеанса")?;
        ensure!(slot>0 && path==base.with_file_name("accounts").join(slot.to_string()).join("session.sqlite3"),"Посторонний каталог сеанса");
        Ok(slot)
    }
    fn check_file(&self)->Result<()> {
        let config = Config::read(&self.base()?.with_file_name("local-passcode.json"))?;
        ensure!(config==self.state().config,"Настройки код-пароля изменились. Перезапустите RAyugram.");
        Ok(())
    }
    pub(crate) fn enabled(&self)->bool{self.state().runtime.has_passcode()}
    pub(crate) fn locked(&self)->bool{self.state().runtime.is_ui_locked()}
    pub(crate) fn cold(&self)->bool{!self.state().runtime.is_storage_unlocked()}
    pub(crate) fn timeout(&self)->u32{self.state().config.as_ref().map_or(3600,|c|c.timeout)}
    pub(crate) fn system_input_time(now:Instant)->Option<Instant>{
        #[cfg(windows)] {system::last_input(now)}
        #[cfg(not(windows))] {let _=now;None}
    }
    pub(crate) fn last_input(now:Instant,ctx:&egui::Context)->Option<Instant>{
        #[cfg(windows)] if let Some(at)=system::last_input(now){return Some(at);}
        ctx.input(|i|i.events.iter().any(|e|matches!(e,egui::Event::Key{..}|egui::Event::PointerButton{..}|egui::Event::PointerMoved(_)|egui::Event::MouseWheel{..}))).then_some(now)
    }
    pub(crate) fn hello_available(&self,ctx:&egui::Context)->bool{
        let mut s=self.state();
        if let Some(value)=s.hello{return value;}
        let pending=s.check.get_or_insert_with(||system::request(ctx,None));
        match pending.try_recv() {
            Err(oneshot::error::TryRecvError::Empty)=>return false,
            result=>s.hello=Some(result.unwrap_or(false)),
        }
        s.check=None;
        s.hello.unwrap_or(false)
    }
    pub(crate) fn hello_request(ctx:&egui::Context,window:usize)->oneshot::Receiver<bool>{
        system::request(ctx,Some(window))
    }
    pub(crate) fn hello_enabled(&self)->bool{self.state().config.as_ref().is_some_and(|c|c.hello)}
    pub(crate) fn lock_now(&self)->bool{
        let mut s=self.state();
        if s.runtime.is_ui_locked() || !s.runtime.lock_now(){return false;}
        s.epoch=s.epoch.wrapping_add(1);
        true
    }
    // A platform verification can only unlock the in-memory domain it was
    // requested for. Cold startup always needs the passcode to unwrap the key.
    pub(crate) fn system_challenge(&self)->Option<Grant>{
        let s=self.state();
        (s.runtime.is_ui_locked() && s.runtime.is_storage_unlocked() && s.config.as_ref().is_some_and(|c|c.hello))
            .then_some(Grant(s.epoch))
    }
    pub(crate) fn system_verified(&self,challenge:Grant)->bool{
        let mut s=self.state();
        if challenge.0!=s.epoch || !s.runtime.is_ui_locked() || !s.config.as_ref().is_some_and(|c|c.hello) {return false;}
        if s.runtime.record_successful_unlock(Instant::now()).is_err(){return false;}
        s.epoch=s.epoch.wrapping_add(1);
        true
    }
    pub(crate) fn tick(&self,now:Instant,last_input:Option<Instant>,available:bool)->Option<Duration>{
        let mut s=self.state();
        s.runtime.set_session_available(available);
        // A wake event arriving after a suspended deadline must not count
        // as fresh activity before we check the missed timeout.
        if s.runtime.overdue(now) && s.runtime.lock_now() {
            s.epoch=s.epoch.wrapping_add(1);
            return None;
        }
        if let Some(activity)=last_input {
            // Use the OS idle clock even when the app was in the background.
            s.runtime.record_activity(activity.min(now));
        }
        match s.runtime.evaluate_auto_lock(now){
            AutoLockDecision::Lock=>{s.epoch=s.epoch.wrapping_add(1);None}
            AutoLockDecision::NotDue{at}=>Some(at.saturating_duration_since(now)),
            _=>None,
        }
    }
    pub(crate) fn submit(&self,ctx:&egui::Context,task:Task)->Pending {
        let (tx,rx)=oneshot::channel();
        let this=self.clone();
        let ctx=ctx.clone();
        let _=std::thread::Builder::new().name("rayugram-passcode".into()).spawn(move ||{
            let result=match tokio::runtime::Builder::new_current_thread().enable_all().build(){
                Ok(rt)=>rt.block_on(this.execute(task)),
                Err(e)=>Err(e.into()),
            };
            let _=tx.send(result);
            ctx.request_repaint();
        });
        rx
    }
    async fn execute(&self,task:Task)->Reply {
        let mut key=self.0.key.write().await;
        let base=self.base()?;
        let path=base.with_file_name("local-passcode.json");
        let file=fs::OpenOptions::new().create(true).truncate(false).write(true).read(true).open(base.with_file_name("local-passcode.lock"))?;
        file.try_lock().context("Настройки открыты в другом окне")?;
        self.check_file()?;
        let (initial,epoch,cold)={
            let s=self.state();
            let locked=s.runtime.is_ui_locked();
            match &task {
                Task::Create(_) if s.config.is_none() && !locked => {}
                Task::Forget if locked && s.config.is_some()=>{}
                Task::Unlock(_) | Task::Check(_) if locked==matches!(task, Task::Unlock(_)) && s.config.is_some()=>{
                    s.runtime.can_attempt(Instant::now()).map_err(|_|Failure::Wait)?;
                }
                Task::Change(g,_) | Task::Disable(g) | Task::Timeout(g,_) | Task::SystemUnlock(g,_)
                    if !locked && s.config.is_some() && g.0==s.epoch =>{}
                _=>return Err(Failure::Expired),
            }
            (s.config.clone(),s.epoch,!s.runtime.is_storage_unlocked())
        };
        if matches!(task,Task::Forget) {
            // Explicit all-profile sign out from the lock screen. The domain
            // has been dropped, so no worker can re-populate session keys.
            session::forget(base).await?;
            fs::remove_file(&path)?;
            *key=None;
            let mut s=self.state();
            s.config=None;
            s.runtime=PasscodeRuntime::new(false,true,false,Instant::now(),PasscodePolicy::default());
            s.epoch=s.epoch.wrapping_add(1);
            return Ok(Grant(s.epoch));
        }
        if let Task::Create(code)=task {
            let data=local_key::new_key()?;
            let config=Config{envelope:Envelope::wrap(&data,code.as_bytes())?,timeout:3600,hello:cfg!(windows)};
            let pending=session::prepare(base,&data,true,false).await?;
            config.save(&path)?;
            *key=Some(data);
            let grant={
                let mut s=self.state();
                s.config=Some(config);
                s.runtime=PasscodeRuntime::new(true,true,true,Instant::now(),Default::default());
                s.epoch=s.epoch.wrapping_add(1);
                Grant(s.epoch)
            };
            for tx in pending { tx.commit().await.context("Не удалось завершить защиту сеансов, перезапустите приложение")?; }
            return Ok(grant)
        }
        let mut config=initial.ok_or(Failure::Expired)?;
        match task {
            Task::Check(code) | Task::Unlock(code)=>{
                let Some(data)=config.envelope.unwrap(code.as_bytes()) else {
                    let _=self.state().runtime.record_failed_attempt(Instant::now());
                    return Err(Failure::Wrong);
                };
                if cold {
                    for tx in session::prepare(base,&data,true,true).await? {
                        tx.commit().await.context("Не удалось восстановить сеансы")?;
                    }
                    *key=Some(data);
                }
                let mut s=self.state();
                if s.epoch!=epoch{return Err(Failure::Expired);}
                s.runtime.mark_storage_unlocked();
                s.runtime.record_successful_unlock(Instant::now()).context("Сеансы заблокированы")?;
                s.epoch=s.epoch.wrapping_add(1);
                return Ok(Grant(s.epoch));
            }
            Task::Disable(_)=>{
                let data=key.as_ref().ok_or(Failure::Expired)?;
                let pending=session::prepare(base,data,false,false).await?;
                if self.state().epoch!=epoch{return Err(Failure::Expired);}
                for tx in pending {tx.commit().await.context("Не удалось снять защиту сеансов")?;}
                fs::remove_file(&path)?;
                *key=None;
                let mut s=self.state();
                s.config=None;
                s.runtime.clear_passcode();
                s.epoch=s.epoch.wrapping_add(1);
                return Ok(Grant(s.epoch))
            }
            Task::Change(_,code)=>{
                if config.envelope.unwrap(code.as_bytes()).is_some(){return Err(Failure::Same)}
                config.envelope=Envelope::wrap(key.as_ref().ok_or(Failure::Expired)?,code.as_bytes())?;
            }
            Task::Timeout(_,time) if valid_time(time)=>config.timeout=time,
            Task::SystemUnlock(_,on)=>config.hello=on,
            _=>return Err(Failure::Expired),
        }
        if self.state().epoch!=epoch{return Err(Failure::Expired);}
        config.save(&path)?;
        let mut s=self.state();
        s.runtime.set_policy(PasscodePolicy::new(Duration::from_secs(config.timeout as u64)).context("Неверный таймер блокировки")?);
        s.config=Some(config);
        if s.epoch!=epoch{return Err(Failure::Expired);}
        s.epoch=s.epoch.wrapping_add(1);
        Ok(Grant(s.epoch))
    }
}

use super::*;
use grammers_session::{Session, storages::SqliteSession, types::DcOption};

struct Temporary(PathBuf);

impl Temporary {
    fn new()->Self {
        let root=std::env::temp_dir().join(format!("rayu-passcode-{}",uuid::Uuid::new_v4()));
        fs::create_dir(&root).unwrap();
        fs::create_dir_all(root.join("accounts/1")).unwrap();
        Self(root.join("session.sqlite3"))
    }
    fn other(&self)->PathBuf{self.0.with_file_name("accounts/1/session.sqlite3")}
    fn lock(&self)->Lock{Lock::load(Some(self.0.clone())).unwrap()}
    fn metadata(&self)->PathBuf{self.0.with_file_name("local-passcode.json")}
}
impl Drop for Temporary{
    fn drop(&mut self) {
        let dir=self.0.parent().unwrap();
        assert_eq!(dir.parent(),Some(std::env::temp_dir().as_path()));
        assert!(dir.file_name().unwrap().to_str().unwrap().starts_with("rayu-passcode-"));
        let _=fs::remove_dir_all(dir);
    }
}

fn code(text:&str)->Zeroizing<String>{Zeroizing::new(text.to_owned())}
fn option(id:i32,v:u8)->DcOption{
    DcOption{id,ipv4:"127.0.0.1:41".parse().unwrap(),ipv6:"[::1]:41".parse().unwrap(),auth_key:Some([v;256])}
}
async fn create(profile:&Path,v:u8){
    let db=SqliteSession::open(profile).await.unwrap();
    db.set_dc_option(&option(2,v)).await.unwrap();
}

#[tokio::test]
async fn two_accounts_live_new_dcs_restart_rotate_and_disable(){
    let files=Temporary::new();
    create(&files.0,17).await;
    create(&files.other(),29).await;
    let lock=files.lock();
    let live=ProtectedSession::open(lock.clone(),&files.0).await.unwrap();
    assert!(!lock.enabled());
    assert!(matches!(lock.execute(Task::Forget).await, Err(Failure::Expired)));
    assert!(!files.metadata().exists());
    let grant=lock.execute(Task::Create(code("Тестовый 🐱"))).await.unwrap();
    assert!(lock.enabled());
    assert!(!lock.locked());
    assert_eq!(live.dc_option(2).unwrap(),Some(option(2,17)));
    for path in [&files.0,&files.other()] {
        let db=SqliteSession::open(path).await.unwrap();
        assert!(db.dc_option(2).unwrap().unwrap().auth_key.is_none());
        assert!(!fs::read(path).unwrap().windows(256).any(|w|w==[17u8;256]||w==[29u8;256]));
    }
    live.set_dc_option(&option(4,53)).await.unwrap();
    live.set_dc_option(&option(2,83)).await.unwrap();
    assert_eq!(live.dc_option(2).unwrap(),Some(option(2,83)));
    assert!(matches!(lock.execute(Task::Change(grant,code("Тестовый 🐱"))).await,Err(Failure::Same)));
    let changed=lock.execute(Task::Change(grant,code("replacement"))).await.unwrap();
    assert!(matches!(lock.execute(Task::Disable(grant)).await,Err(Failure::Expired)));
    lock.execute(Task::Timeout(changed,300)).await.unwrap();
    drop(live);
    drop(lock);
    let cold=files.lock();
    assert!(cold.locked()&&cold.cold());
    assert_eq!(cold.timeout(),300);
    assert!(cold.system_challenge().is_none());
    assert!(ProtectedSession::open(cold.clone(),&files.0).await.is_err());
    assert!(matches!(cold.execute(Task::Unlock(code("Тестовый 🐱"))).await,Err(Failure::Wrong)));
    cold.execute(Task::Unlock(code("replacement"))).await.unwrap();
    let first=ProtectedSession::open(cold.clone(),&files.0).await.unwrap();
    let second=ProtectedSession::open(cold.clone(),&files.other()).await.unwrap();
    assert_eq!(first.dc_option(2).unwrap(),Some(option(2,83)));
    assert_eq!(first.dc_option(4).unwrap(),Some(option(4,53)));
    assert_eq!(second.dc_option(2).unwrap(),Some(option(2,29)));
    let mut dc=option(4,53);dc.auth_key=None;
    first.set_dc_option(&dc).await.unwrap();
    let grant=cold.execute(Task::Check(code("replacement"))).await.unwrap();
    cold.execute(Task::Disable(grant)).await.unwrap();
    assert!(!cold.enabled() && !files.metadata().exists());
    for (path,value) in [(&files.0,83),(&files.other(),29)] {
        let db=SqliteSession::open(path).await.unwrap();
        assert_eq!(db.dc_option(2).unwrap(),Some(option(2,value)));
    }
    assert!(SqliteSession::open(&files.0).await.unwrap().dc_option(4).unwrap().unwrap().auth_key.is_none());
    first.set_dc_option(&option(2,65)).await.unwrap();
    assert_eq!(SqliteSession::open(&files.0).await.unwrap().dc_option(2).unwrap(),Some(option(2,65)));
}

#[tokio::test]
async fn no_access_or_replacement_on_damage_or_wrong_profile(){
    let files=Temporary::new();
    create(&files.0,78).await;
    let lock=files.lock();
    lock.execute(Task::Create(code("alpha"))).await.unwrap();
    let protected=fs::read(files.metadata()).unwrap();
    fs::write(files.metadata(),b"broken").unwrap();
    assert!(Lock::load(Some(files.0.clone())).is_err());
    fs::remove_file(files.metadata()).unwrap();
    let stale=files.lock();
    assert!(ProtectedSession::open(stale.clone(),&files.0).await.is_err());
    assert!(stale.execute(Task::Create(code("beta"))).await.is_err());
    assert!(!files.metadata().exists());
    fs::write(files.metadata(),protected).unwrap();
    fs::copy(&files.0,files.other()).unwrap();
    let cold=files.lock();
    assert!(matches!(cold.execute(Task::Unlock(code("alpha"))).await,Err(Failure::Storage(_))));
    assert!(cold.locked()&&cold.cold());
    fs::remove_file(files.other()).unwrap();
    cold.execute(Task::Unlock(code("alpha"))).await.unwrap();
    assert_eq!(ProtectedSession::open(cold,&files.0).await.unwrap().dc_option(2).unwrap(),Some(option(2,78)));
}

#[tokio::test]
async fn failed_preflight_rolls_back_and_interrupted_migration_resumes_on_unlock(){
    let files=Temporary::new();
    create(&files.0,58).await;
    fs::write(files.other(),b"bad database").unwrap();
    assert!(files.lock().execute(Task::Create(code("alpha"))).await.is_err());
    assert!(!files.metadata().exists());
    assert_eq!(SqliteSession::open(&files.0).await.unwrap().dc_option(2).unwrap(),Some(option(2,58)));
    fs::remove_file(files.other()).unwrap();
    create(&files.other(),45).await;
    let key=local_key::new_key().unwrap();
    let mut txs=session::prepare(&files.0,&key,true,false).await.unwrap();
    Config{envelope:Envelope::wrap(&key,b"alpha").unwrap(),timeout:3600,hello:false}.save(&files.metadata()).unwrap();
    txs.pop().unwrap().commit().await.unwrap();
    drop(txs);
    let lock=files.lock();
    lock.execute(Task::Unlock(code("alpha"))).await.unwrap();
    for (path,v) in [(&files.0,58),(&files.other(),45)]{
        assert!(SqliteSession::open(path).await.unwrap().dc_option(2).unwrap().unwrap().auth_key.is_none());
        assert_eq!(ProtectedSession::open(lock.clone(),path).await.unwrap().dc_option(2).unwrap(),Some(option(2,v)));
    }
}

#[tokio::test]
async fn hello_only_warm_and_lock_cancels_permissions_and_all_slot_forget(){
    let files=Temporary::new();
    create(&files.0,32).await;
    create(&files.other(),64).await;
    let lock=files.lock();
    let g=lock.execute(Task::Create(code("pass"))).await.unwrap();
    let g=lock.execute(Task::SystemUnlock(g,true)).await.unwrap();
    let g=lock.execute(Task::Timeout(g,60)).await.unwrap();
    let now=Instant::now();
    assert_eq!(lock.tick(now,Some(now),true),Some(Duration::from_secs(60)));
    let wake=now+Duration::from_secs(64);
    lock.tick(wake,Some(wake),true);
    assert!(lock.locked());
    assert!(matches!(lock.execute(Task::Disable(g)).await,Err(Failure::Expired)));
    let challenge=lock.system_challenge().unwrap();
    assert!(lock.system_verified(challenge));
    assert!(lock.lock_now());
    assert!(!lock.system_verified(challenge));
    let cold=files.lock();
    assert!(!cold.system_verified(challenge));
    assert!(cold.locked());
    assert!(cold.system_challenge().is_none());
    fs::write(files.0.with_file_name("accounts.json"),b"[]").unwrap();
    cold.execute(Task::Forget).await.unwrap();
    assert!(!cold.enabled()&&!cold.locked()&&!files.0.with_file_name("accounts.json").exists());
    for path in [&files.0,&files.other()]{
        assert!(SqliteSession::open(path).await.unwrap().dc_option(2).unwrap().unwrap().auth_key.is_none());
    }
}

#[test]
fn flood_grace_exact_threshold_and_late_retry(){
    let mut now=Instant::now();
    let mut runtime=PasscodeRuntime::new(true,false,true,now,Default::default());
    for seconds in [0,0,5,10,15,20,25,30,30]{
        runtime.record_failed_attempt(now).unwrap();
        let pause=Duration::from_secs(seconds);
        if seconds!=0{
            assert_eq!(runtime.can_attempt(now),Err(pause));
            assert!(runtime.record_failed_attempt(now+pause-Duration::from_millis(1)).is_err());
        }
        now+=pause;
        assert_eq!(runtime.can_attempt(now),Ok(()));
        now+=Duration::from_secs(1);
        assert_eq!(runtime.can_attempt(now),Ok(()));
    }
    assert_eq!(runtime.failed_attempts(),9);
    assert!(runtime.record_successful_unlock(now).is_err());
    runtime.mark_storage_unlocked();
    runtime.record_successful_unlock(now).unwrap();
    assert_eq!(runtime.failed_attempts(),0);
}

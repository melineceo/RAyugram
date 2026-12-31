use super::*;

pub(crate) struct Temp(pub(crate) PathBuf);
impl Temp{
    pub(crate) fn new()->Self{
        let path=std::env::temp_dir().join(format!("rayu-file-test-{}",uuid::Uuid::new_v4()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    pub(crate) fn manager(&self,owner:i64)->Manager{Manager::new(&self.0.join("session.sqlite3"),owner)}
}
impl Drop for Temp{
    fn drop(&mut self){
        let path=fs::canonicalize(&self.0).unwrap();
        assert_eq!(path.parent(),Some(fs::canonicalize(std::env::temp_dir()).unwrap().as_path()));
        assert!(path.file_name().unwrap().to_string_lossy().starts_with("rayu-file-test-"));
        assert!(protected::directory(&self.0).unwrap());
        fs::remove_dir_all(path).unwrap();
    }
}
fn origin(message:i32)->Origin{Origin{chat:-4123,message,media:6890+message as i64,can_forward:true,caption:false}}
pub(crate) fn save(manager:&Manager,id:i32,file:&Path,temporary:bool)->Id{
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let ticket=manager.start(origin(id));
    let path=file.with_extension("tmp");
    fs::write(&path,b"original").unwrap();
    ticket.begin(file.into(),Some(8));
    let (saved,warning)=ticket.publish(&path,temporary,||{fs::rename(&path,file)?;Ok(file.to_owned())}).unwrap().unwrap();
    assert!(warning.is_none(),"{warning:?}");
    assert_eq!(saved,file);
    ticket.id
}

#[test]
fn catalog_only_lists_published_files_and_reopens_for_one_user(){
    let temp=Temp::new();
    let manager=temp.manager(1);
    let path=temp.0.join("библиотека.txt");
    let stranger=temp.0.join("чужой.txt");
    fs::write(&stranger,b"unrelated").unwrap();
    assert!(manager.list().unwrap().is_empty());
    let id=save(&manager,1,&path,false);
    let bytes=fs::read(&manager.0.file).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("библиотека"));
    let restored=temp.manager(1);
    let rows=restored.list().unwrap();
    assert_eq!(rows.len(),1);
    assert_eq!((rows[0].id,rows[0].origin,rows[0].total),(id,origin(1),8));
    assert_eq!(restored.verified_path(id).unwrap(),path);
    let second=temp.manager(2);
    assert!(second.list().unwrap().is_empty());
    fs::write(&second.0.file,bytes).unwrap();
    // Use a freshly opened catalog so the read actually exercises DPAPI,
    // not the manager's already loaded empty list.
    let second=temp.manager(2);
    assert!(second.list().is_err());
    assert!(second.remove(&[id]).is_err());
    restored.remove(&[]).unwrap();
    assert!(path.exists());
    restored.remove(&[id]).unwrap();
    assert!(!path.exists());
    assert!(stranger.exists());
}

#[test]
fn modified_and_replaced_downloads_are_not_deleted(){
    let temp=Temp::new();
    let manager=temp.manager(5);
    let path=temp.0.join("test.txt");
    let same_size=temp.0.join("new.txt");
    let id=save(&manager,11,&path,false);
    let id2=save(&manager,12,&same_size,false);
    fs::write(&path,b"modified by user").unwrap();
    fs::rename(&same_size,temp.0.join("original.txt")).unwrap();
    fs::write(&same_size,b"new file").unwrap();
    assert!(manager.verified_path(id).is_err());
    assert!(manager.verified_path(id2).is_err());
    manager.remove(&[id,id2]).unwrap();
    assert_eq!(fs::read(path).unwrap(),b"modified by user");
    assert_eq!(fs::read(same_size).unwrap(),b"new file");
    assert!(manager.list().unwrap().is_empty());
}

#[test]
fn logout_removes_only_owned_unchanged_temporary_files(){
    let dir=Temp::new();
    let manager=dir.manager(18);
    let kept=dir.0.join("report.txt");
    let temp=manager.temporary().join("tmp.txt");
    let unrelated=manager.temporary().join("unrelated.txt");
    let modified=manager.temporary().join("edited.txt");
    save(&manager,8,&kept,false);
    save(&manager,9,&temp,true);
    save(&manager,10,&modified,true);
    fs::write(&unrelated,b"other").unwrap();
    fs::write(&modified,b"edited").unwrap();
    let pending=manager.start(origin(15));
    pending.begin(manager.temporary().join("not-started"),None);
    manager.logout().unwrap();
    assert!(manager.list().is_err());
    assert!(dir.manager(18).list().unwrap().is_empty());
    assert!(kept.exists()&&unrelated.exists()&&modified.exists());
    assert!(!temp.exists());
    assert!(pending.publish(&kept,true,||unreachable!()).unwrap().is_none());
}

#[tokio::test]
async fn cancelling_during_transfer_never_publishes_a_partial_download(){
    let dir=Temp::new();
    let manager=dir.manager(3);
    let path=dir.0.join("pending.txt");
    let transfer=manager.start(origin(25));
    assert!(manager.list().unwrap().is_empty());
    transfer.begin(path.clone(),Some(20));
    transfer.update(10);
    let rows=manager.list().unwrap();
    assert_eq!(rows[0].received(),10);
    assert!(rows[0].active());
    rows[0].cancel();
    tokio::time::timeout(std::time::Duration::from_secs(1),transfer.cancelled()).await.unwrap();
    assert!(transfer.publish(&path,false,||unreachable!()).unwrap().is_none());
    drop(transfer);
    assert!(manager.list().unwrap().is_empty());
    assert!(!path.exists()&&!manager.0.file.exists());
}

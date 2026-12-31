use super::*;

struct Scratch(PathBuf);
impl Scratch {
    fn new()->Self {
        let dir=std::env::temp_dir().join(format!("rayu-media-test-{}",uuid::Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn session(&self)->PathBuf{self.0.join("session.sqlite3")}
    fn open(&self)->Store {Store::new(&self.session())}
}
impl Drop for Scratch{
    fn drop(&mut self){
        assert_eq!(self.0.parent(),Some(std::env::temp_dir().as_path()));
        assert!(self.0.file_name().unwrap().to_string_lossy().starts_with("rayu-media-test-"));
        assert!(directory(&self.0).unwrap());
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn sample()->MediaPreview{
    MediaPreview{id:333,dc_id:None,resolution:None,kind:MediaKind::Video,round:false,media_unread:false,width:300,height:150,duration:Some(5.),voice_waveform:None,thumbnail_only:false,archived:false,spoiler:false,blurred_thumbnail:None, sticker: None, song: None,ttl_seconds:None,file_name:None,file_size:Some(132),mime_type:Some("video/mp4".into()),geo:None}
}

#[test]
fn slider_steps_and_dependent_limits_match_local_storage(){
    let mut l=Limits::default();
    assert_eq!(l.allowed(),[GB,GB]);
    assert_eq!(l.lifetime().unwrap().as_secs(),31*86400);
    l.change_total(0);
    assert_eq!(l.allowed(),[100*MB;2]);
    l.change_media(17);
    assert_eq!(l.total,17);
    assert_eq!(l.allowed(),[GB,9*GB]);
    l.change_total(8);
    assert_eq!(l.media_bytes(),500*MB);
    for a in 0..18{
        for b in 0..18{
            l.change_total(a);assert_eq!(l.total,a);assert!(l.valid());
            l.change_media(b);assert_eq!(l.media,b);assert!(l.valid());
        }
    }
}

#[test]
fn selective_clear_preserves_snapshots_other_categories_and_user_files(){
    let dir=Scratch::new();let store=dir.open();
    let root=&store.0.root;
    let avatar=root.join("avatars/7");
    let sticker=root.join("stickers/5");
    store.write_slot(&avatar,Category::Image,b"photo");
    store.write_slot(&sticker,Category::Sticker,b"animated");
    for path in ["../session.sqlite3","../ayu_media.db","../saved.txt","dialogs.json","filters.tl","avatars/2048","avatars/01","stickers/newfile.webp"]{
        write_atomic(&root.join(path),b"untouched").unwrap();
    }
    let before=store.inspect().unwrap();
    assert_eq!(before.total(),13);
    let mut selected=[false;6];selected[0]=true;
    assert_eq!(store.clear(selected).unwrap().total(),8);
    assert!(!avatar.exists());
    assert_eq!(fs::read(&sticker).unwrap(),b"animated");
    assert_eq!(store.clear(ALL).unwrap().total(),0);
    assert!(!sticker.exists());
    for path in ["../session.sqlite3","../ayu_media.db","../saved.txt","dialogs.json","filters.tl","avatars/2048","avatars/01","stickers/newfile.webp"]{
        assert_eq!(fs::read(root.join(path)).unwrap(),b"untouched");
    }
}

#[test]
fn quotas_remove_coldest_from_only_the_over_budget_pool_and_respect_never(){
    let dir=Scratch::new();let store=dir.open();let root=&store.0.root;
    let first=root.join("avatars/7");
    let next=root.join("avatars/9");
    let block=root.join(MEDIA_DIR).join(format!("5-{}","a".repeat(64)));
    for path in [&first,&next,&block]{write_atomic(path,b"1234").unwrap();}
    let now=SystemTime::now()+Duration::from_secs(600);
    let mut index=Index::scan(root,Limits::default()).unwrap();
    index.touch(&first,now);
    index.trim(root,[4,4],None,now).unwrap();
    assert!(first.exists()&&block.exists()&&!next.exists());
    index.trim(root,[4,4],Some(Duration::from_secs(10)),now).unwrap();
    assert!(first.exists()&&!block.exists());
}

#[test]
fn device_limits_are_persisted_for_the_right_session_only(){
    let a=Scratch::new();let b=Scratch::new();
    let prefs=Limits{total:17,media:8,time:15};
    assert!(a.open().change(Limits{total:0,media:3,time:16}).is_err());
    assert_eq!(a.open().change(prefs).unwrap().limits,prefs);
    assert_eq!(a.open().inspect().unwrap().limits,prefs);
    assert_eq!(b.open().inspect().unwrap().limits,Limits::default());
    assert!(prefs.lifetime().is_none());
}

#[test]
fn sensitive_preview_does_not_produce_a_disk_key(){
    let dir=Scratch::new();
    let cache=dir.open();
    assert!(cache.source(0,&sample()).is_none());
    assert!(cache.source(20,&MediaPreview{ttl_seconds:Some(1),..sample()}).is_none());
    assert!(cache.source(20,&MediaPreview{archived:true,..sample()}).is_none());
    assert!(cache.source(20,&MediaPreview{spoiler:true,..sample()}).is_none());
    assert!(cache.source(20,&MediaPreview{kind:MediaKind::Sticker,..sample()}).is_none());
    assert_eq!(cache.source(20,&MediaPreview{round:true,..sample()}).unwrap().tag,Category::Round);
    assert_eq!(cache.source(20,&MediaPreview{kind:MediaKind::Gif,..sample()}).unwrap().tag,Category::Animation);
    assert_eq!(cache.source(20,&MediaPreview{kind:MediaKind::Audio,voice_waveform:Some(vec![1]),..sample()}).unwrap().tag,Category::Voice);
}

#[cfg(windows)]
#[tokio::test]
async fn stream_parts_survive_restart_but_are_bound_to_media_account_and_offset(){
    let dir=Scratch::new();
    let part=Part::Range(0);
    let sample=sample();
    let original=dir.open().source(71,&sample).unwrap();
    let fragment=b"test sample with no real Telegram content";
    original.publish(part,fragment).unwrap();
    assert!(!fs::read(original.path(part)).unwrap().windows(fragment.len()).any(|w|w==fragment));
    drop(original);
    let cache=dir.open();
    let source=cache.source(71,&sample).unwrap();
    assert_eq!(source.read(part).await.as_deref(),Some(fragment.as_slice()));
    assert!(source.read(Part::Preview).await.is_none());
    let wrong=cache.source(28,&sample).unwrap();
    fs::copy(source.path(part),wrong.path(part)).unwrap();
    assert!(wrong.read(part).await.is_none());
    assert!(source.read(Part::Range(512)).await.is_none());
    let other=dir.open();
    other.clear(ALL).unwrap();
    source.publish(part,fragment).unwrap();
    assert!(!source.path(part).exists(),"late task recreated a cleared range");
    assert_eq!(other.inspect().unwrap().total(),0);
    let next=cache.source(71,&sample).unwrap();
    next.publish(part,fragment).unwrap();
    assert!(next.read(part).await.is_some());
}

#[cfg(windows)]
#[tokio::test]
async fn album_covers_survive_restart_as_account_scoped_images_and_respect_clear() {
    let dir = Scratch::new();
    let first = dir.open().cover(7, 333, 132).unwrap();
    first.publish(Part::Cover, b"test cover").unwrap();
    drop(first);
    let store = dir.open();
    let same = store.cover(7, 333, 132).unwrap();
    assert_eq!(same.read(Part::Cover).await.as_deref(), Some(&b"test cover"[..]));
    assert!(store.cover(42, 333, 132).unwrap().read(Part::Cover).await.is_none());
    assert!(store.cover(7, 333, 135).unwrap().read(Part::Cover).await.is_none());
    assert!(store.cover(0, 333, 132).is_none());
    let photo = store.source(7, &MediaPreview { kind: MediaKind::Photo, ..sample() }).unwrap();
    assert_eq!(photo.tag, same.tag);
    assert_ne!(photo.path(Part::Preview), same.path(Part::Cover));
    let mut images = [false; CATEGORIES];
    images[Category::Image as usize] = true;
    store.clear(images).unwrap();
    same.publish(Part::Cover, b"late reply").unwrap();
    assert!(!same.path(Part::Cover).exists());
}

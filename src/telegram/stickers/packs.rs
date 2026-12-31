//! StickerSetBox, StickersBox and ApiWrap::saveStickerSets.
//! The UI never has to fabricate an access hash or edit a document by index.
use super::{Item,Shelf};
use crate::telegram::forum::IconPack;
use grammers_client::Client;
use grammers_tl_types::{enums as e, functions::{messages as f,stickers as edit},types as t};
use std::{collections::HashSet,sync::atomic::{AtomicU64,Ordering}};
use anyhow::{bail,ensure,Context,Result};

#[derive(Debug,Clone)]
pub struct Request{
    pub account:i64,pub generation:u64,pub token:u64,pub action:Action,
}
#[derive(Debug,Clone)]
pub enum Action {
    Manage,
    ArchivePage(i64),
    FeaturedPage(i32),
    MarkFeatured(Vec<i64>),
    Save(Changes),
    Load(Reference),
    FindPack(Shelf,i64),
    Documents(Vec<i64>), Info(Key),
    Media(Item),
    Install(Key,Install),
    Modify(Key,Edit),
    Favorite(Item,bool),
    RemoveRecent(Item),
    SaveGif(Item,bool),
}
impl Action {
    pub fn writes(&self)->bool{!matches!(self,Self::Manage|Self::ArchivePage(_)|Self::FeaturedPage(_)|Self::Load(_)|Self::FindPack(..)|Self::Documents(_)|Self::Info(_)|Self::Media(_))}
}

#[derive(Debug,Clone,PartialEq,Eq)]
pub enum Reference { Id(Key), Name(String) }
impl Reference{
    fn input(&self)->e::InputStickerSet{
        match self{
            Self::Id(key)=>key.input(),
            Self::Name(name)=>t::InputStickerSetShortName{short_name:name.clone()}.into(),
        }
    }
    pub(crate) fn from_item(item:&Item)->Option<Self>{
        let e::Document::Document(raw)=item.doc.raw.document.as_ref()? else{return None;};
        let set=raw.attributes.iter().find_map(|attr|match attr{
            e::DocumentAttribute::CustomEmoji(emoji)=>Some(&emoji.stickerset),
            e::DocumentAttribute::Sticker(sticker)=>Some(&sticker.stickerset),
            _=>None,
        })?;
        match set{
            e::InputStickerSet::Id(id) if id.id!=0=>Some(Self::Id(Key{id:id.id,access_hash:id.access_hash})),
            e::InputStickerSet::ShortName(s) if !s.short_name.is_empty()=>Some(Self::Name(s.short_name.clone())),
            _=>None,
        }
    }
}

#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash)]
pub struct Key{pub id:i64,pub access_hash:i64}
impl Key{
    pub fn new(s:&t::StickerSet)->Self{Self{id:s.id,access_hash:s.access_hash}}
    fn input(self)->e::InputStickerSet{t::InputStickerSetId{id:self.id,access_hash:self.access_hash}.into()}
    pub fn shelf(self)->Shelf{Shelf::Set(self.id,self.access_hash)}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Install{Add,Archive,Remove}
#[derive(Clone,Debug)]
pub enum Edit{
    Rename(String), Reorder{document:i64,position:usize},Remove(i64), Delete, Add(Item), Upload(crate::media::sticker_encode::Upload,String),
}
#[derive(Debug,Clone)]
pub struct Pack{
    pub set:t::StickerSet,
    pub items:Vec<Item>,
    pub index:super::suggestions::Index,
}
impl Pack{
    pub fn key(&self)->Key{Key::new(&self.set)}
    pub fn installed(&self)->bool{self.set.installed_date.is_some()&&!self.set.archived}
    pub fn can_add(&self)->bool{
        self.set.creator&&!self.set.masks&&!self.items.is_empty()&&self.items.len()<limit(self.set.emojis)
    }
}
pub fn limit(emoji:bool)->usize{if emoji{200}else{120}}
#[derive(Debug,Clone,Default)]
pub struct Listing{
    pub packs:Vec<IconPack>,
    pub total:usize,
    pub unread:HashSet<i64>,
}
#[derive(Debug,Clone,Default)]
pub struct Manager{
    pub installed:Vec<IconPack>,
    pub recent:Vec<Item>,
    pub featured:Listing,
    pub archived:Listing,
}
#[derive(Debug,Clone,Default,PartialEq,Eq)]
pub struct Changes{
    pub initial:Vec<Key>, pub order:Vec<i64>,pub remove:Vec<Key>,pub clear_recent:bool,
}

impl Changes{
    pub fn reordered(&self)->bool {
        self.initial.iter().filter(|id|!self.remove.contains(id)).map(|k|k.id).ne(self.order.iter().copied())
    }
    pub fn dirty(&self)->bool{self.clear_recent||!self.remove.is_empty()||self.reordered()}
    fn validate(&self,current:impl Iterator<Item=Key>)->Result<()>{
        ensure!(self.initial.iter().copied().eq(current),"Список наборов изменился. Откройте его снова.");
        let mut expected=self.initial.iter().map(|k|k.id).collect::<HashSet<_>>();
        ensure!(expected.len()==self.initial.len(),"Неверный список наборов");
        for key in &self.remove{
            ensure!(self.initial.contains(key)&&expected.remove(&key.id),"Набор не установлен");
        }
        ensure!(self.order.len()==expected.len()&&self.order.iter().all(|id|expected.remove(id)),"Порядок наборов изменился");
        Ok(())
    }
}

#[derive(Debug,Clone)]
pub enum ResultPage{
    Manager(Manager),Archived(Listing),Featured(Listing),Pack(Pack),
    Media(std::sync::Arc<crate::media::DecodedMedia>),
    Sources(Vec<(i64,Key)>),Info(IconPack),
    Changed{key:Key,archived:Vec<i64>},Saved,Read,Favorite,
}

fn doc(item:&Item)->Result<e::InputDocument>{
    let Some(e::Document::Document(raw))=item.doc.raw.document.as_ref() else{bail!("Файл недоступен");};
    Ok(t::InputDocument{id:raw.id,access_hash:raw.access_hash,file_reference:raw.file_reference.clone()}.into())
}
fn unpack(result:e::messages::StickerSet)->Result<Pack>{
    let e::messages::StickerSet::Set(data)=result else{bail!("Набор не найден");};
    let e::StickerSet::Set(set)=data.set;
    let items=data.documents.into_iter().filter_map(Item::from_raw).collect();
    Ok(Pack{set,items,index:super::suggestions::Index::new(data.packs,&[],Vec::new())})
}
async fn load(client:&Client,reference:Reference)->Result<Pack>{
    unpack(client.invoke(&f::GetStickerSet{stickerset:reference.input(),hash:0}).await?)
}

async fn installed(client:&Client)->Result<Vec<IconPack>>{
    let e::messages::AllStickers::Stickers(list)=client.invoke(&f::GetAllStickers{hash:0}).await? else{bail!("Не удалось загрузить стикеры");};
    Ok(list.sets.into_iter().map(|e::StickerSet::Set(set)|set)
        .filter(|s|!s.archived&&!s.masks&&!s.emojis).map(|set|IconPack{set,cover:None}).collect())
}

pub(crate) fn covered(covered:e::StickerSetCovered)->IconPack{
    use e::StickerSetCovered::*;
    let (set,documents)=match covered{
        Covered(c)=>(c.set,vec![c.cover]),
        StickerSetMultiCovered(c)=>(c.set,c.covers),
        StickerSetFullCovered(c)=>(c.set,c.documents),
        StickerSetNoCovered(c)=>(c.set,vec![]),
    };
    let e::StickerSet::Set(set)=set;
    let cover=documents.into_iter().filter_map(Item::from_raw)
        .min_by_key(|d|set.thumb_document_id!=Some(d.doc.id()));
    IconPack{set,cover}
}
async fn featured(client:&Client,offset:Option<i32>)->Result<Listing>{
    let response=match offset{
        None=>client.invoke(&f::GetFeaturedStickers{hash:0}).await?,
        Some(offset)=>client.invoke(&f::GetOldFeaturedStickers{offset,limit:30,hash:0}).await?,
    };
    let e::messages::FeaturedStickers::Stickers(list)=response else{bail!("Не удалось загрузить популярные стикеры")};
    Ok(Listing{packs:list.sets.into_iter().map(covered).collect(),total:list.count.max(0) as usize,unread:list.unread.into_iter().collect()})
}
async fn archived(client:&Client,offset_id:i64)->Result<Listing>{
    let e::messages::ArchivedStickers::Stickers(list)=client.invoke(&f::GetArchivedStickers{
        masks:false,emojis:false,offset_id,limit:if offset_id==0{10}else{30},
    }).await?;
    Ok(Listing{packs:list.sets.into_iter().map(covered).collect(),total:list.count.max(0) as usize,unread:HashSet::new()})
}

fn active(generation:u64,latest:&AtomicU64)->Result<()>{
    ensure!(latest.load(Ordering::SeqCst)==generation,"Аккаунт изменён");
    Ok(())
}
async fn save(client:&Client,changes:Changes,generation:u64,latest:&AtomicU64)->Result<()>{
    if !changes.dirty(){return Ok(());}
    if changes.reordered()||!changes.remove.is_empty(){
        let current=installed(client).await?;
        changes.validate(current.iter().map(|p|Key::new(&p.set)))?;
    }
    if changes.clear_recent{
        active(generation,latest)?;
        ensure!(client.invoke(&f::ClearRecentStickers{attached:false}).await?,"Не удалось очистить недавние стикеры");
    }
    for key in &changes.remove{
        active(generation,latest)?;
        ensure!(client.invoke(&f::UninstallStickerSet{stickerset:key.input()}).await?,"Не удалось удалить набор");
    }
    if changes.reordered() && changes.order.len()>1{
        active(generation,latest)?;
        ensure!(client.invoke(&f::ReorderStickerSets{masks:false,emojis:false,order:changes.order}).await?,"Не удалось изменить порядок наборов");
    }
    Ok(())
}
async fn install(client:&Client,key:Key,how:Install)->Result<ResultPage>{
    let mut archived=vec![];
    match how{
        Install::Remove=>ensure!(client.invoke(&f::UninstallStickerSet{stickerset:key.input()}).await?,"Не удалось удалить набор"),
        Install::Add|Install::Archive=>{
            let changed=client.invoke(&f::InstallStickerSet{stickerset:key.input(),archived:how==Install::Archive}).await?;
            if let e::messages::StickerSetInstallResult::Archive(auto)=changed{
                archived=auto.sets.into_iter().map(|s|covered(s).set.id).collect();
            }
        }
    }
    Ok(ResultPage::Changed{key,archived})
}

impl Edit{
    fn validate(&self,pack:&Pack)->Result<()>{
        ensure!(pack.set.creator,"Изменять набор может только его владелец");
        let has=|id|pack.items.iter().any(|item|item.doc.id()==id);
        match self{
            Self::Rename(title)=>ensure!(!title.trim().is_empty()&&title.trim().chars().count()<=50,"Проверьте название набора"),
            Self::Reorder{document,position}=>ensure!(has(*document)&&*position<pack.items.len(),"Состав набора изменился"),
            Self::Remove(id)=>ensure!(has(*id),"Состав набора изменился"),
            Self::Add(item)=>{
                ensure!(pack.can_add(),"В наборе нет свободного места");
                ensure!(!has(item.doc.id()),"Уже в наборе");
            }
            Self::Upload(file,alt)=>{
                ensure!(pack.can_add(),"В наборе нет свободного места");
                ensure!(!alt.trim().is_empty(),"Выберите эмодзи");
                file.validate(pack.set.emojis)?;
            }
            Self::Delete=>{}
        }
        Ok(())
    }
}
fn upload_media(file:e::InputFile,media:&crate::media::sticker_encode::Upload,alt:&str)->f::UploadMedia{
    let (w,h)=(media.w as i32,media.h as i32);
    let size=if media.ms==0{
        t::DocumentAttributeImageSize{w,h}.into()
    }else{
        t::DocumentAttributeVideo{round_message:false,supports_streaming:false,nosound:true,duration:media.ms as f64/1_000.,
            w,h,preload_prefix_size:None,video_start_ts:None,video_codec:None}.into()
    };
    let sticker=t::DocumentAttributeSticker{mask:false,alt:alt.into(),stickerset:e::InputStickerSet::Empty,mask_coords:None};
    f::UploadMedia{business_connection_id:None,peer:e::InputPeer::PeerSelf,media:t::InputMediaUploadedDocument{
        force_file:false,nosound_video:false,spoiler:false,file,thumb:None,mime_type:media.mime().into(),
        attributes:vec![sticker.into(),size],stickers:None,video_cover:None,video_timestamp:None,ttl_seconds:None,
    }.into()}
}
async fn modify(client:&Client,key:Key,how:Edit,generation:u64,latest:&AtomicU64)->Result<ResultPage>{
    let pack=load(client,Reference::Id(key)).await?;
    how.validate(&pack)?;
    active(generation,latest)?;
    let item=|id|doc(pack.items.iter().find(|item|item.doc.id()==id).context("Файл недоступен")?);
    let result=match how{
        Edit::Rename(title)=>client.invoke(&edit::RenameStickerSet{stickerset:key.input(),title:title.trim().into()}).await?,
        Edit::Reorder{document,position}=>client.invoke(&edit::ChangeStickerPosition{sticker:item(document)?,position:position as i32}).await?,
        Edit::Remove(id)=>client.invoke(&edit::RemoveStickerFromSet{sticker:item(id)?}).await?,
        Edit::Delete=>{
            ensure!(client.invoke(&edit::DeleteStickerSet{stickerset:key.input()}).await?,"Не удалось удалить набор");
            return Ok(ResultPage::Changed{key,archived:vec![]});
        }
        Edit::Upload(media,alt)=>{
            let name=format!("{}.{}",if media.emoji{"emoji"}else{"sticker"},if media.ms==0{"webp"}else{"webm"});
            let upload=client.upload_stream(&mut std::io::Cursor::new(media.bytes.clone()),media.bytes.len(),name).await?;
            active(generation,latest)?;
            let e::MessageMedia::Document(data)=client.invoke(&upload_media(upload.raw,&media,&alt)).await? else{bail!("Не удалось загрузить файл");};
            let input=data.document.and_then(Item::from_raw).context("Не удалось загрузить файл")?;
            let sticker=t::InputStickerSetItem{document:doc(&input)?,emoji:alt,mask_coords:None,keywords:None}.into();
            active(generation,latest)?;
            client.invoke(&edit::AddStickerToSet{stickerset:key.input(),sticker}).await?
        }
        Edit::Add(input)=>{
            let sticker=t::InputStickerSetItem{
                document:doc(&input)?,emoji:if input.emoji.is_empty(){"🙂".into()}else{input.emoji},
                mask_coords:None,keywords:None,
            }.into();
            client.invoke(&edit::AddStickerToSet{stickerset:key.input(),sticker}).await?
        }
    };
    Ok(ResultPage::Pack(unpack(result)?))
}

fn manager_items(page:super::Page)->Result<Vec<Item>>{
    match page{
        super::Page::Indexed(items,_)|super::Page::Items(items)=>Ok(items),
        _=>bail!("Не удалось загрузить стикеры"),
    }
}

#[test]
fn manager_accepts_telegram_recent_page_with_dates_and_emoji(){
    let docs=manager_items(super::Page::Indexed(vec![super::test_item(1)],Default::default())).unwrap();
    assert_eq!(docs[0].doc.id(),1);
    assert!(manager_items(super::Page::Items(vec![])).unwrap().is_empty());
    assert!(manager_items(super::Page::Sets(vec![])).is_err());
}

pub(crate) async fn run(client:&Client,action:Action,generation:u64,latest:&AtomicU64)->Result<ResultPage>{
    active(generation,latest)?;
    Ok(match action {
        Action::Media(item)=>{
            let (_,media)=super::original(client,&item.doc,512).await.context("Не удалось открыть файл")?;
            ResultPage::Media(media.into())
        }
        Action::Documents(ids)=>{
            let mut keys=vec![];
            for part in ids.chunks(100){
                active(generation,latest)?;
                let rows=super::super::forum_preview::icon_documents(client,part.iter().copied()).await;
                keys.extend(rows.into_iter().filter_map(|(id,item)|{
                    let Reference::Id(key)=Reference::from_item(&item)? else{return None;};
                    Some((id,key))
                }));
            }
            ResultPage::Sources(keys)
        }
        Action::Info(key)=>{
            let pack=load(client,Reference::Id(key)).await?;
            let thumbnail=pack.set.thumb_document_id;
            let cover=pack.items.into_iter().min_by_key(|i|Some(i.doc.id())!=thumbnail);
            ResultPage::Info(IconPack{set:pack.set,cover})
        }
        Action::Load(reference)=>ResultPage::Pack(load(client,reference).await?),
        Action::FindPack(shelf,id)=>{
            ensure!(matches!(shelf,Shelf::Recent|Shelf::Favorites),"Набор не найден");
            let page=tokio::time::timeout(std::time::Duration::from_secs(10),super::load(client,shelf)).await??;
            let reference=manager_items(page)?.iter().find(|item|item.doc.id()==id)
                .and_then(Reference::from_item).context("Набор не найден")?;
            active(generation,latest)?;
            ResultPage::Pack(load(client,reference).await?)
        }
        Action::Manage=>{
            let (installed,recent,featured,archived)=tokio::try_join!(
                installed(client),super::load(client,Shelf::Recent),featured(client,None),archived(client,0)
            )?;
            let recent=manager_items(recent)?;
            ResultPage::Manager(Manager{installed,recent,featured,archived})
        }
        Action::ArchivePage(cursor)=>ResultPage::Archived(archived(client,cursor).await?),
        Action::FeaturedPage(offset)=>ResultPage::Featured(featured(client,Some(offset)).await?),
        Action::MarkFeatured(id)=>{
            if !id.is_empty(){ensure!(client.invoke(&f::ReadFeaturedStickers{id}).await?,"Не удалось отметить наборы просмотренными");}
            ResultPage::Read
        }
        Action::Install(key,how)=>install(client,key,how).await?,
        Action::Modify(key,edit)=>modify(client,key,edit,generation,latest).await?,
        Action::Save(changes)=>{
            save(client,changes,generation,latest).await?;
            ResultPage::Saved
        }
        Action::RemoveRecent(item)=>{
            ensure!(client.invoke(&f::SaveRecentSticker{attached:false,id:doc(&item)?,unsave:true}).await?,
                "Не удалось удалить стикер из недавних");
            ResultPage::Saved
        }
        Action::SaveGif(item,add)=>{
            ensure!(client.invoke(&f::SaveGif{id:doc(&item)?,unsave:!add}).await?,
                "Не удалось изменить сохранённые GIF");
            ResultPage::Saved
        }
        Action::Favorite(item,add)=>{
            ensure!(client.invoke(&f::FaveSticker{id:doc(&item)?,unfave:!add}).await?,"Не удалось изменить избранные стикеры");
            ResultPage::Favorite
        }
    })
}

#[cfg(test)]
mod tests{
    use super::*;
    use super::super::{test_item,test_set};
    #[test]
    fn validate_changes_before_first_mutation(){
        let installed=[1,2,3].map(|id|Key{id,access_hash:55});
        let mut draft=Changes{initial:installed.into(),order:vec![1,2,3],..Default::default()};
        assert!(!draft.dirty());
        draft.remove.push(installed[1]);
        draft.order.remove(1);
        assert!(draft.dirty()&&!draft.reordered());
        assert!(draft.validate(installed.into_iter()).is_ok());
        draft.order.reverse();
        assert!(draft.reordered());
        assert!(draft.validate(installed.into_iter()).is_ok());
        assert!(draft.validate(installed.into_iter().rev()).is_err());
        draft.order=vec![1,1];
        assert!(draft.validate(installed.into_iter()).is_err());
        draft.order=vec![1,2,3];
        assert!(draft.validate(installed.into_iter()).is_err());
        draft.order=vec![1,3];
        draft.remove.push(installed[1]);
        assert!(draft.validate(installed.into_iter()).is_err());
        assert!(active(6,&AtomicU64::new(7)).is_err());
        assert!(active(7,&AtomicU64::new(7)).is_ok());
    }
    #[test]
    fn foreign_stale_and_full_sets_reject_edits(){
        for emoji in [true,false]{
            let mut p=Pack{set:test_set(1,2,emoji),index:Default::default(),items:vec![test_item(11),test_item(12)]};
            let actions=[Edit::Delete,Edit::Rename("Зима".into()),Edit::Add(test_item(13)),Edit::Remove(12),Edit::Reorder{document:11,position:1}];
            assert!(!p.can_add());
            for edit in &actions{assert!(edit.validate(&p).is_err());}
            p.set.creator=true;
            for edit in &actions{assert!(edit.validate(&p).is_ok());}
            for edit in [Edit::Remove(14),Edit::Rename(" ".into()),Edit::Rename("🧡".repeat(51)),
                Edit::Reorder{document:12,position:2},Edit::Reorder{document:13,position:1},Edit::Add(test_item(12))]{
                assert!(edit.validate(&p).is_err());
            }
            p.items.resize_with(limit(emoji),||test_item(10));
            assert!(!p.can_add());
            assert!(Edit::Add(test_item(42)).validate(&p).is_err());
        }
    }
    #[test]
    fn create_document_only_builds_a_silent_upload_to_self(){
        let input=t::InputFile{id:23,parts:1,name:"emoji.webm".into(),md5_checksum:String::new()};
        let media=crate::media::sticker_encode::Upload{w:100,h:100,ms:1240,bytes:Default::default(),emoji:true};
        let req=upload_media(input.into(),&media,"💜🎲");
        assert!(matches!(req.peer,e::InputPeer::PeerSelf));
        let e::InputMedia::UploadedDocument(doc)=req.media else{panic!()};
        assert_eq!(doc.mime_type,"video/webm");
        assert!(matches!(&doc.attributes[0],e::DocumentAttribute::Sticker(v) if v.alt=="💜🎲"&& matches!(v.stickerset,e::InputStickerSet::Empty)));
        assert!(matches!(&doc.attributes[1],e::DocumentAttribute::Video(v)if v.nosound&&v.duration==1.24&&(v.w,v.h)==(100,100)));
        assert!(!Action::Media(test_item(1)).writes());
    }
}

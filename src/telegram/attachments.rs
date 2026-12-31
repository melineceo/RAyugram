//! File selection is local. Only a confirmed batch is moved into the Telegram worker.
//! Mirrors ui/chat/attach/attach_prepare.cpp and boxes/send_files_box.cpp.
use crate::text::entities::TextWithEntities;
use std::{fs::File,io::{Read,Seek},path::{Path,PathBuf},sync::Arc};
use eframe::egui::ColorImage;
use image::{DynamicImage, RgbaImage};
use grammers_tl_types::{self as tl, enums as e, types as t};

mod prepare;

/// Restrictions apply to the actual outgoing Telegram media type. A photo
/// sent as a document, for instance, needs SendFiles instead of SendPhotos.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Restrictions {
    pub photos: bool,
    pub videos: bool,
    pub music: bool,
    pub gifs: bool,
    pub stickers: bool,
    pub documents: bool,
    pub polls: bool,
    pub inline: bool,
    pub other: bool,
}

impl Restrictions {
    pub fn from_bans(restricted: impl Fn(fn(&t::ChatBannedRights) -> bool) -> bool) -> Self {
        let media = restricted(|r| r.send_messages || r.send_media);
        Self {
            photos: media || restricted(|r| r.send_photos),
            videos: media || restricted(|r| r.send_videos),
            music: media || restricted(|r| r.send_audios),
            documents: media || restricted(|r| r.send_docs),
            stickers: restricted(|r| r.send_messages || r.send_stickers),
            gifs: restricted(|r| r.send_messages || r.send_gifs),
            polls: restricted(|r| r.send_messages || r.send_polls),
            inline: restricted(|r| r.send_messages || r.send_inline),
            other: restricted(|r| r.send_messages || r.send_plain),
        }
    }
    pub fn all_files(self) -> bool {
        self.videos && self.music && self.gifs && self.stickers && self.documents
    }
    pub fn permits(self, item:&Item, way:Way, sticker:bool)->Result<(),String>{
        let error = if sticker || item.sticker() && (!way.photos || item.kind==Kind::Sticker){
            self.stickers.then_some("стикеры")
        } else {
            match item.kind{
                Kind::Photo if way.photos => self.photos.then_some("фотографии"),
                Kind::Video if way.photos => self.videos.then_some("видео"),
                Kind::Music => self.music.then_some("музыку"),
                Kind::Animated if way.photos => self.gifs.then_some("GIF"),
                _ => self.documents.then_some("файлы"),
            }
        };
        match error{
            Some(kind)=>Err(format!("В этом чате нельзя отправлять {kind}.")),
            None=>Ok(())
        }
    }
}
mod send;
pub(super) use send::{send,stage};
pub(crate) use prepare::{pick, prepare};

const ALBUM_LIMIT:usize=10;
const STANDARD_SIDE:u32=1280;
const LARGE_SIDE:u32=2560;

#[derive(Clone,Copy,Debug,PartialEq,Eq,serde::Deserialize,serde::Serialize)]
#[serde(default)]
pub(crate) struct Way{
    pub group:bool,
    pub photos:bool,
    pub large:bool,
}
impl Default for Way{
    fn default()->Self{Self{group:true,photos:true,large:false}}
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum Kind{Photo, Video, Music, File, Animated, Sticker}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum Album{Media,Files,Music,Single}

#[derive(Clone,Debug)]
pub(crate) struct Part{
    pub range:std::ops::Range<usize>,
    pub album:Album,
}

#[derive(Clone,Debug)]
enum Source {
    // Keep a handle to the selected file. A later rename/replacement of a path must
    // never cause a different file to be uploaded.
    Local(Arc<File>),
    SavedGif(Arc<super::stickers::Item>),
    EditedGif(Arc<Vec<u8>>,super::stickers::video::edit::Edit),
    Image(Arc<RgbaImage>),
}

#[derive(Clone,Debug)]
pub(crate) struct Item{
    source:Source,
    pub name:String,
    pub mime:String,
    pub bytes:u64,
    pub kind:Kind,
    pub width:u32,
    pub height:u32,
    pub seconds:f64,
    pub audio:bool,
    pub streamable:bool,
    pub preview:Option<Arc<ColorImage>>,
    pub spoiler:bool,
    pub caption:TextWithEntities,
}

impl Item{
    pub fn from_image(image:RgbaImage)->Self{
        let image=DynamicImage::ImageRgba8(image);
        let preview=prepare::preview(&image,616);
        Self{
            width:image.width(),height:image.height(),kind:Kind::Photo,seconds:0.,audio:false,streamable:false,
            bytes:image.as_bytes().len() as u64,source:Source::Image(Arc::new(image.into_rgba8())),
            name:"photo.png".into(),mime:"image/png".into(),
            preview:Some(preview),spoiler:false,caption:Default::default()
        }
    }
    pub fn saved_gif(doc:super::stickers::Item)->Self{
        let (width,height,seconds)=doc.video_size();
        Self{width,height,seconds,kind:Kind::Animated,bytes:doc.doc.size().unwrap_or(1) as u64,
            name:"animation.mp4".into(),mime:doc.doc.mime_type().unwrap_or("video/mp4").into(),
            source:Source::SavedGif(Arc::new(doc)),preview:None,spoiler:false,
            audio:false,streamable:true,caption:Default::default()}
    }
    pub fn edited_gif(data:Arc<Vec<u8>>,edit:super::stickers::video::edit::Edit,
        size:(u32,u32),preview:Arc<ColorImage>)->Self{
        Self{width:size.0,height:size.1,seconds:edit.end.saturating_sub(edit.start)as f64/1000.,
            kind:if edit.gif{Kind::Animated}else{Kind::Video},bytes:data.len()as u64,
            name:if edit.gif{"animation.mp4"}else{"video.mp4"}.into(),mime:"video/mp4".into(),
            source:Source::EditedGif(data,edit),preview:Some(preview),spoiler:false,
            audio:false,streamable:false,caption:Default::default()}
    }
    pub fn high_quality(&self)->bool{
        self.kind==Kind::Photo&&!self.sticker()&&self.width.max(self.height)>STANDARD_SIDE
    }
    pub fn media(&self)->bool{matches!(self.kind,Kind::Photo|Kind::Video)}
    pub fn sticker(&self)->bool{self.kind==Kind::Sticker||self.mime=="image/webp"}
    pub fn caption_allowed(&self,way:Way)->bool{
        self.kind!=Kind::Sticker&&(!self.sticker()||way.photos)
    }
    pub fn spoiler_allowed(&self,way:Way)->bool{
        self.kind==Kind::Video||self.kind==Kind::Photo&&way.photos||matches!(self.source,Source::SavedGif(_)|Source::EditedGif(..))
    }
    pub fn editable(&self)->bool{
        self.kind==Kind::Photo&&!self.sticker()
    }
    /// Image decoding and video probing use the same handle serially, off the UI thread.
    fn open(&self)->Result<File,String>{
        let Source::Local(handle)=&self.source else{return Err("Нет исходного файла".into())};
        let mut file=handle.try_clone().map_err(|e|e.to_string())?;
        if !file.metadata().is_ok_and(|m|m.is_file()&&m.len()==self.bytes){
            return Err(format!("Файл «{}» изменён. Выберите его заново.",self.name));
        }
        file.rewind().map_err(|e|e.to_string())?;
        Ok(file)
    }
    pub fn image(&self)->Result<DynamicImage,String>{
        match &self.source{
            Source::SavedGif(_)|Source::EditedGif(..)=>Err("Выберите изображение.".into()),
            Source::Image(image)=>Ok(DynamicImage::ImageRgba8((**image).clone())),
            Source::Local(_)=>super::settings_profile::read_oriented(self.open()?)
        }
    }
    fn album(&self,way:Way)->Album{
        if !way.group{return Album::Single}
        match self.kind{
            Kind::Photo|Kind::Video if way.photos=>Album::Media,
            Kind::Music=>Album::Music,
            Kind::Animated|Kind::Sticker=>Album::Single,
            Kind::Photo|Kind::Video|Kind::File=>Album::Files,
        }
    }
    pub fn rename(&mut self, proposed:&str)->bool{
        let proposed=proposed.trim();
        if !valid_name(proposed){return false}
        let mut name=PathBuf::from(proposed);
        if let Some(ext)=Path::new(&self.name).extension()
            && name.extension()!=Some(ext){
            name=PathBuf::from(format!("{proposed}.{}",ext.to_string_lossy()));
        }
        let name=name.to_string_lossy();
        if !valid_name(&name){return false}
        self.name=name.to_string();
        true
    }
}
fn valid_name(name:&str)->bool{
    !name.trim().is_empty()&&!name.ends_with(['.',' '])&&name.encode_utf16().count()<=255
        &&!name.contains(['/', '\\',':','*','?','"','<','>','|'])&&!name.chars().any(char::is_control)
}

pub(crate) fn can_group(items:&[Item])->bool{
    use Kind::*;
    items.windows(2).any(|w| {
        let (a,b)=(w[0].kind,w[1].kind);
        !matches!(a,Animated|Sticker)&&(a==b||matches!((a,b),
            (Photo, Video|File)|(Video|File, Photo)))
    })
}

pub(crate) fn parts(items:&[Item],way:Way)->Vec<Part>{
    let mut result=Vec::new();
    let mut from=0;
    while from<items.len(){
        let album=items[from].album(way);
        let mut end=from+1;
        if album!=Album::Single{
            while end<items.len()&&end-from<ALBUM_LIMIT&&items[end].album(way)==album{end+=1;}
        }
        result.push(Part{range:from..end,album:if end>from+1{album}else{Album::Single}});
        from=end;
    }
    result
}

pub(crate) fn invert_allowed(items:&[Item],way:Way)->bool{
    way.photos && (items.len()==1||way.group&&(2..=ALBUM_LIMIT).contains(&items.len())) &&
        items.iter().all(Item::media)
}

pub(crate) fn caption_index(items:&[Item],way:Way)->Option<usize>{
    let last=parts(items,way).pop()?;
    let i=if last.album==Album::Media{last.range.start}else{last.range.end-1};
    items[i].caption_allowed(way).then_some(i)
}

#[derive(Clone,Copy,PartialEq,Eq,Debug,Hash)]
pub(crate) struct Target{
    /// The scheduled section must never fall back to an immediate send.
    pub queue:bool,
    pub account:i64,
    pub generation:u64,
    pub chat:i64,
    pub author:Option<super::channel_tools::send_as::Author>,
    pub topic:Option<i32>,
    pub direct:Option<i64>,
    pub reply:Option<i32>,
}

impl Target{
    pub(crate) fn send_as(self) -> Result<Option<e::InputPeer>, String> {
        super::channel_tools::send_as::input(self.author, self.account, self.generation, self.chat, self.direct.is_some())
    }

    pub(crate) fn matches_direct(&self, peer: Option<&e::InputPeer>) -> bool {
        match (self.direct, peer) {
            (None, None) => true,
            (Some(sender), Some(peer)) => !self.queue && self.topic.is_none()
                && super::direct_actions::matches_sender(self.chat, sender, peer),
            _ => false,
        }
    }
    pub(crate) fn check_date(&self,at:Option<i32>,repeat:Option<i32>)->Result<(),String>{
        if self.queue && !at.is_some_and(|at|{
            let date=super::scheduled::Date{at,repeat,silent:false};
            date.valid(chrono::Utc::now().timestamp())
        }){return Err("Выберите время отправки в будущем.".to_owned());}
        Ok(())
    }
}

pub(crate) struct Batch{
    pub details:Option<super::reply::Details>,
    pub target:Target,
    pub direct_peer:Option<e::InputPeer>,
    pub items:Vec<Item>,
    pub way:Way,
    pub sticker:bool,
    pub invert:bool,
    pub silent:bool,
    pub schedule:Option<i32>,
    pub repeat:Option<i32>,
    pub premium:bool,
    pub draft:String,
}

impl Batch{
    pub(crate) fn validate(&self)->Result<(),String>{
        self.target.send_as()?;
        self.target.check_date(self.schedule,self.repeat)?;
        if self.items.is_empty()||self.target.account<=0||self.target.chat==0||
            !self.target.matches_direct(self.direct_peer.as_ref())||
            self.target.topic.is_some_and(|x|x<=0)||self.target.reply.is_some_and(|x|x<=0){
            return Err("Проверьте получателя и вложения.".into());
        }
        if self.invert && !invert_allowed(&self.items,self.way){
            return Err("Нельзя переместить подпись для этих файлов.".into());
        }
        if self.repeat.is_some()&&(self.schedule.is_none()||parts(&self.items,self.way).iter().any(|p|p.album!=Album::Single)){
            return Err("Повтор для альбома недоступен.".into());
        }
        if self.sticker && (self.items.len()!=1||self.items[0].kind!=Kind::Photo){
            return Err("Для стикера выберите одно изображение.".into());
        }
        let limit=super::MAX_ATTACHMENT_CAPTION_UTF16*if self.premium{2}else{1};
        for item in &self.items{
            if !valid_name(&item.name)||item.bytes==0||item.bytes>prepare::byte_limit(self.premium){
                return Err(format!("Проверьте имя и размер файла «{}».",item.name));
            }
            if item.caption.text.encode_utf16().count()>limit {
                return Err(format!("Сократите подпись до {limit} символов."));
            }
        }
        Ok(())
    }
}

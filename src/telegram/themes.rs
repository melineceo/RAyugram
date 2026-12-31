//! Desktop themes belong to the account. In particular, a theme returned
//! without a desktop document can still belong to us or have mobile settings.
use super::{media,wallpapers};
use anyhow::{Result, ensure, bail};
use grammers_client::Client;
use grammers_tl_types::{enums as e, functions::account as api, types as t};
use std::sync::Arc;

pub const MAX_FILE: usize = 5 * 1024 * 1024;
const FORMAT: &str = "tdesktop";

#[derive(Debug,Clone,Copy,Eq,PartialEq,Hash)]
pub struct Key {
    pub id:i64,
    pub hash:i64,
}
impl Key {
    fn input(self)->e::InputTheme {t::InputTheme{id:self.id,access_hash:self.hash}.into()}
}
#[derive(Debug,Clone)]
pub struct Theme {
    pub key: Key,
    pub slug:String,
    pub title:String,
    pub owner:bool,
    pub emoji:Option<String>,
    pub doc:Option<e::Document>,
    pub settings:Vec<t::ThemeSettings>,
}
impl Theme {
    pub fn setting(&self,dark:bool)->Option<&t::ThemeSettings>{
        self.settings.iter().find(|s|matches!(s.base_theme,e::BaseTheme::Night|e::BaseTheme::Tinted)==dark)
            .or_else(||self.settings.first())
    }
    pub fn url(&self)->Option<String>{
        (!self.slug.is_empty() && self.slug.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'))
            .then(||format!("https://t.me/addtheme/{}",self.slug))
    }
}
/// Some API layers also return the built-in emoticon gallery in GetThemes.
/// These are ChatTheme presets, not saved desktop themes. Keep user-created
/// themes even if the server has not provided a desktop document for them.
fn desktop_entry(e::Theme::Theme(t): &e::Theme) -> bool {
    t.creator
        || matches!(&t.document, Some(e::Document::Document(_)))
        || !(t.for_chat || t.default)
        || t.emoticon.as_deref().is_none_or(str::is_empty)
        || t.settings.as_deref().is_none_or(<[_]>::is_empty)
}

impl From<e::Theme> for Theme {
    fn from(e::Theme::Theme(t):e::Theme)->Self {
        Self{key:Key{id:t.id,hash:t.access_hash},title:t.title,slug:t.slug,owner:t.creator,
        emoji:t.emoticon.filter(|s|!s.is_empty()),doc:t.document.filter(|d|matches!(d,e::Document::Document(_))),
        settings:t.settings.unwrap_or_default().into_iter().map(|e::ThemeSettings::Settings(s)|s).collect()}
    }
}
#[derive(Debug,Clone)]
pub struct Publish {
    pub original:Option<Key>,
    pub title:String,
    pub slug:String,
    pub bytes:Vec<u8>,
}
pub fn valid_slug(slug:&str)->bool{
    (5..=64).contains(&slug.len()) && slug.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_')
}
#[derive(Debug,Clone)]
pub enum Request {
    List,
    Content(Option<bool>),
    Download(Key,e::Document),
    Mobile(Key,Box<t::ThemeSettings>),
    Inspect(Key),
    Unsave(Key),
    Install(Option<Key>,bool),
    Publish(Publish),
}
#[derive(Debug,Clone)]
pub enum Update {
    List(Vec<Theme>),
    Content(Option<bool>),
    File(Key,Vec<u8>),
    Mobile(Key,Option<Arc<image::RgbaImage>>),
    Inspected(Theme),
    Removed(Key),
    Installed,
    Published(Theme),
}
#[derive(Debug, Clone)]
pub struct Response {
    pub account:i64,
    pub generation:u64,
    pub id:u64,
    pub result:Result<Update,String>,
}
async fn inspect(client:&Client,key:Key)->Result<Theme>{
    let theme:Theme=client.invoke(&api::GetTheme{format:FORMAT.into(),theme:key.input()}).await?.into();
    ensure!(theme.owner && theme.key.id==key.id,"Изменять тему может только её создатель.");
    Ok(theme)
}
async fn publish(client:&Client,form:Publish)->Result<Theme>{
    let Publish{original,title,slug,bytes}=form;
    let len=bytes.len();
    ensure!(!title.trim().is_empty() && valid_slug(&slug),"Проверьте название и ссылку на тему.");
    ensure!((1..=MAX_FILE).contains(&len),"Некорректный размер файла темы.");
    let original=match original{Some(key)=>Some(inspect(client,key).await?),None=>None};
    let filename=format!("{slug}.tdesktop-theme");
    let file=client.upload_stream(&mut std::io::Cursor::new(bytes),len,filename.clone()).await?;
    let e::Document::Document(d)=client.invoke(&api::UploadTheme{
        file:file.raw,thumb:None,file_name:filename,mime_type:"application/x-tgtheme-tdesktop".into()
    }).await? else{bail!("Не удалось загрузить файл темы.")};
    let document=Some(t::InputDocument{id:d.id,access_hash:d.access_hash,file_reference:d.file_reference}.into());
    let result=if let Some(prev)=original {
        client.invoke(&api::UpdateTheme{format:FORMAT.into(),theme:prev.key.input(),
            title:(prev.title!=title).then_some(title),slug:(prev.slug!=slug).then_some(slug),document,settings:None}).await?
    }else{
        client.invoke(&api::CreateTheme{title,slug,document,settings:None}).await?
    };
    Ok(result.into())
}

pub async fn execute(client:&Client,account:i64,request:Request)->Result<Update>{
    if !matches!(request,Request::List|Request::Content(None)|Request::Download(..)|Request::Mobile(..)) {
        ensure!(account>0 && client.get_me().await?.id().bare_id()==Some(account),"Аккаунт изменился");
    }
    Ok(match request {
        Request::List=>{
            let e::account::Themes::Themes(data)=client.invoke(&api::GetThemes{format:FORMAT.into(),hash:0}).await?
                else{bail!("Список тем недоступен")};
            Update::List(data.themes.into_iter().filter(desktop_entry).map(Theme::from).collect())
        }
        Request::Content(value)=>{
            let e::account::ContentSettings::Settings(mut state)=client.invoke(&api::GetContentSettings{}).await?;
            if let Some(sensitive_enabled)=value {
                ensure!(state.sensitive_can_change,"Эта настройка недоступна.");
                if sensitive_enabled!=state.sensitive_enabled {
                    ensure!(client.invoke(&api::SetContentSettings{sensitive_enabled}).await?,"Не удалось сохранить настройку.");
                    let e::account::ContentSettings::Settings(current)=client.invoke(&api::GetContentSettings{}).await?;
                    state=current;
                }
            }
            Update::Content(state.sensitive_can_change.then_some(state.sensitive_enabled))
        }
        Request::Download(key,document)=>{
            ensure!(matches!(&document,e::Document::Document(d) if d.size>0 && d.size<=MAX_FILE as i64),"Некорректный размер файла темы.");
            let file=media::from_raw_document(document);
            Update::File(key,media::download_with_limit(client,&file,MAX_FILE as u64).await?)
        }
        Request::Mobile(key,s)=>{
            let pixels=match s.wallpaper.and_then(wallpapers::Paper::from_raw) {
                Some(p)=>Some(wallpapers::image(client,p,false).await?.bitmap),
                None=>None,
            };
            Update::Mobile(key,pixels)
        }
        Request::Unsave(key)=>{
            ensure!(client.invoke(&api::SaveTheme{theme:key.input(),unsave:true}).await?,"Не удалось удалить тему.");
            Update::Removed(key)
        }
        Request::Install(theme,dark)=>{
            ensure!(client.invoke(&api::InstallTheme{dark,theme:theme.map(Key::input),format:Some(FORMAT.into()),base_theme:None}).await?,"Не удалось применить тему.");
            Update::Installed
        }
        Request::Inspect(key)=>Update::Inspected(inspect(client,key).await?),
        Request::Publish(form)=>Update::Published(publish(client,form).await?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gallery_presets_do_not_replace_saved_desktop_and_owned_themes() {
        let mut chat = t::Theme {
            creator:false, default:false, for_chat:true, id:5, access_hash:9, slug:"hello".into(),
            title:"Custom".into(), emoticon:Some("💎".into()), document:None, installs_count:None,
            settings:Some(vec![t::ThemeSettings {
                message_colors_animated:false, base_theme:e::BaseTheme::Day,accent_color:0,
                outbox_accent_color:None, message_colors:None, wallpaper:None
            }.into()]),
        };
        assert!(!desktop_entry(&chat.clone().into()));
        chat.for_chat=false;
        chat.default=true;
        assert!(!desktop_entry(&chat.clone().into()));
        chat.creator=true;
        assert!(desktop_entry(&chat.clone().into()));
        chat.creator=false;
        chat.default=false;
        assert!(desktop_entry(&chat.clone().into()));
        chat.settings=None;
        chat.emoticon=None;
        assert!(desktop_entry(&chat.into()));
    }
}

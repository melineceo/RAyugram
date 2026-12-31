//! Settings security rows and nested pages. Keep drafts scoped to this account
//! and this visit. An old (or cancelled) response has no path to the next page.
use crate::{
    app::RAyugramApp,
    telegram::{Command,settings_security::{PasswordInfo,Request,Value,Reply}},
    ui::{
        appearance::{source_settings_row,source_texture,paint_left_elided,elided_text},
        calls::join,channel_settings::{footer_button_style,modal_footer_button},
        chats,history_menu,paint_icon,settings_store::business::header::{self,Art},
        theme::{color,semibold},
    },
};
use eframe::egui::{self,Align2,FontId,Rect,Sense,Vec2,vec2};
use grammers_tl_types::types::Passkey;
use std::time::{Duration,Instant};
use tokio::sync::oneshot;
use zeroize::{Zeroize,Zeroizing};

macro_rules! icon {
    ($name:literal)=>{include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),"/.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/",$name,"@2x.png"))}
}

use crate::telegram::settings_security::{cloud::{Action,ResultStep},labels::tr};

mod cloud;
pub(in crate::ui) mod form;
mod keys;
mod local;
use form::*;

#[derive(Default,Clone,Copy,PartialEq,Eq)]
enum Page {
    #[default] Root, Keys, LoginEmail, VerifyEmail, Cloud, Local,
}

enum Popup {
    KeysAbout, Delete(String), Email, Cloud(cloud::Confirm),
}

type Pending = Option<oneshot::Receiver<Reply>>;

#[derive(Default)]
pub(super) struct State {
    page: Page,
    keys_from_search: bool,
    enter_cloud_on_read: bool,
    popup: Option<Popup>,
    cloud:cloud::Flow,
    local:local::Flow,
    header: header::State,
    about: header::State,
    keys: Option<Vec<Passkey>>,
    password: Option<PasswordInfo>,
    password_read: Pending,
    keys_read: Pending,
    keys_read_at: Option<Instant>,
    entered: bool,
    action: Pending,
    last_read: Option<Instant>,
    read_error: Option<String>,
    keys_error: Option<String>,
    error: Option<String>,
    email: Zeroizing<String>,
    code: Zeroizing<String>,
    digits: usize,
    focus: bool,
}

fn request(app:&RAyugramApp, request:Request) -> Pending {
    let (reply,rx)=oneshot::channel();
    app.send(Command::AccountSecurity{account:app.account.id,generation:app.auth_generation,request,reply});
    Some(rx)
}

fn poll(ctx:&egui::Context, pending:&mut Pending)->Option<Reply>{
    use oneshot::error::TryRecvError;
    let result=match pending.as_mut()?.try_recv(){
        Ok(r)=>r,
        Err(TryRecvError::Closed)=>Err("Нет соединения с Telegram.".into()),
        Err(TryRecvError::Empty)=>{ctx.request_repaint_after(Duration::from_millis(40));return None;}
    };
    *pending=None;
    Some(result)
}

impl State {
    pub(super) fn title(&self)->Option<&'static str>{
        match self.page {
            Page::Root=>None,
            Page::Cloud=>Some(self.cloud.title()),
            Page::Local=>Some(tr("lng_settings_passcode_title","Код-пароль")),
            Page::Keys=>Some(tr("lng_settings_passkeys_title","Ключи доступа")),
            Page::LoginEmail|Page::VerifyEmail=>Some(tr("lng_settings_cloud_login_email_section_title","Почта для входа")),
        }
    }
    pub(super) fn leave(&mut self){
        self.goto(Page::Root);
        // Read-only requests belong to this account. Keep their last successful
        // values across settings pages so a refresh cannot move another row
        // under a pressed mouse button. Writes, popups and drafts are not kept.
        self.entered=false;
        if self.read_error.is_some(){self.last_read=None;}
        self.keys_error=None;
        self.read_error=None;
    }
    pub(super) fn open_keys_from_search(&mut self) {
        self.goto(Page::Keys);
        self.keys_from_search=true;
    }

    pub(super) fn open_cloud_password(&mut self, app:&RAyugramApp){
        self.goto(Page::Root);
        self.enter_cloud_on_read=true;
        self.load_password(app);
    }

    fn goto(&mut self,page:Page){
        self.enter_cloud_on_read=false;
        self.keys_from_search=false;
        if page!=Page::Cloud{self.cloud=Default::default();}
        if page!=Page::Local{self.local=Default::default();}
        self.page=page;
        self.popup=None;
        self.action=None;
        self.focus=true;
        self.error=None;
        self.header=Default::default();
        self.about=Default::default();
        self.code.zeroize();
        if !matches!(page,Page::LoginEmail|Page::VerifyEmail) {self.email.zeroize();}
    }
    pub(super) fn back(&mut self)->bool{
        if self.popup.take().is_some(){self.action=None;self.error=None;return true;}
        match self.page{
            Page::Root=>return false,
            Page::Keys if self.keys_from_search=>{
                self.goto(Page::Root);
                return false;
            },
            Page::VerifyEmail=>self.goto(Page::LoginEmail),
            Page::Cloud=>self.back_cloud(),
            Page::Local=>self.local_back(),
            _=>self.goto(Page::Root),
        }
        true
    }
    fn load_password(&mut self,app:&RAyugramApp){
        self.read_error=None;
        self.last_read=Some(Instant::now());
        self.password_read=request(app,Request::Password);
    }
    pub(super) fn read_summary(&mut self,app:&RAyugramApp, visible:bool){
        if self.password_read.is_none() && (self.last_read.is_none() || (visible || !self.entered) && self.page==Page::Root && self.popup.is_none()
            && self.last_read.is_some_and(|v|v.elapsed()>Duration::from_secs(60))){
            self.load_password(app);
        }
        if let Some(r)=poll(&app.context,&mut self.password_read){
            let jump=std::mem::take(&mut self.enter_cloud_on_read);
            match r {
                Ok(Value::Password(data))=>{
                    if jump && visible && self.page==Page::Root && self.popup.is_none(){
                        self.cloud=cloud::Flow::first(&data);
                        self.goto(Page::Cloud);
                    }
                    self.password=Some(data);
                },
                Err(e)=>self.read_error=Some(e),
                _=>{}
            }
        }
        let enabled=app.archive_preferences.settings.as_ref().and_then(|p|p.limits).is_some_and(|l|l.display_passkeys);
        let stale=self.keys_read_at.is_none_or(|t|t.elapsed()>=Duration::from_secs(5));
        if (self.keys.is_none() || !self.entered && stale) && self.keys_read.is_none() && self.keys_error.is_none()
            && (self.page==Page::Keys || enabled){
            self.keys_read_at=Some(Instant::now());
            self.keys_read=request(app,Request::Passkeys);
        }
        if let Some(r)=poll(&app.context,&mut self.keys_read){
            match r {
                Ok(Value::Keys(items))=>self.keys=Some(items),
                Err(e)=>self.keys_error=Some(e),
                _=>{}
            }
        }
        self.entered=true;
    }
    pub(super) fn update(&mut self,app:&RAyugramApp){
        self.read_summary(app,true);
        if let Some(r)=poll(&app.context,&mut self.action){
            match r {
                Ok(Value::Cloud(step))=> self.cloud_reply(app,step),
                Ok(Value::KeyDeleted(id))=>self.removed(&id),
                Ok(Value::KeyRegistered(Some(key)))=>self.registered(key),
                Ok(Value::KeyRegistered(None))=>self.error=None,
                Ok(Value::LoginCode(digits))=>{
                    self.digits=digits;
                    self.goto(Page::VerifyEmail);
                }
                Ok(Value::LoginChanged)=>{
                    self.goto(Page::Root);
                    self.load_password(app);
                }
                Err(e)=>{self.error=Some(e);self.focus=true;}
                _=>{}
            }
        }
    }
    pub(super) fn rows(&mut self,ui:&mut egui::Ui,app:&RAyugramApp){
        self.local_row(ui,app);
        let allowed=app.archive_preferences.settings.as_ref().and_then(|p|p.limits).is_some_and(|l|l.display_passkeys);
        if allowed && (crate::telegram::passkeys::supported() || self.keys.as_ref().is_some_and(|v|!v.is_empty())) {
            let label=match self.keys.as_deref() {
                None if self.keys_error.is_some()=>"Повторить".to_owned(),
                None=>"Загрузка…".to_owned(), Some([])=>"Выкл.".to_owned(),
                Some([key])=>app.display_text(&key.name).to_string(),
                Some(keys)=>keys.len().to_string(),
            };
            if source_settings_row(ui,icon!("permissions"),tr("lng_settings_passkeys_title","Ключи доступа"),Some(&label),true).clicked(){
                match self.keys.as_deref(){
                    Some([])=>self.popup=Some(Popup::KeysAbout),
                    Some(_)=>self.goto(Page::Keys),
                    None=>self.keys_error=None,
                }
            }
        }
        if let Some(email)=self.pattern(){
            let label=if email.contains(' '){"Выкл.".into()}else{mask_email(email)};
            if source_settings_row(ui,icon!("recovery_email"),tr("lng_settings_cloud_login_email_section_title","Почта для входа"),Some(app.display_text(&label)),true).clicked(){
                self.load_password(app);
                self.popup=Some(Popup::Email);
            }
        }
    }
    fn pattern(&self)->Option<&str>{self.password.as_ref()?.login_email.as_deref()}
    pub(super) fn content(&mut self,ui:&mut egui::Ui,app:&mut RAyugramApp)->bool{
        match self.page {
            Page::Root=>return false,
            Page::Cloud=>self.cloud_page(ui,app),
            Page::Local=>self.local_page(ui,app),
            Page::Keys=>self.passkeys(ui,app),
            Page::LoginEmail|Page::VerifyEmail=>self.login(ui,app),
        }
        true
    }
    pub(super) fn overlay(&mut self,root:&egui::Ui,app:&RAyugramApp)->bool{
        if self.page==Page::Local{return self.local_overlay(root,app);}
        let Some(popup)=self.popup.take() else{return false;};
        let decision=match &popup{
            Popup::Cloud(kind)=>self.cloud_confirm(root,*kind),
            Popup::KeysAbout=>self.about_keys(root,app),
            Popup::Delete(id)=>self.delete_key(root,app,id),
            Popup::Email=>self.explain_email(root,app),
        };
        match decision{
            Decision::Stay=>self.popup=Some(popup),
            Decision::Cancel=>{
                if matches!(popup,Popup::KeysAbout){self.header=Default::default();self.action=None;}
                self.error=None;self.about=Default::default();
            }
            Decision::Ok=>match popup{
                Popup::KeysAbout=>{
                    if let Some(parent)=app.store_settings.window.filter(|&h|h!=0)
                        && self.action.is_none() && self.can_register(app) {
                        self.error=None;
                        self.action=request(app,Request::RegisterPasskey{parent});
                    }
                    self.popup=Some(Popup::KeysAbout);
                },
                Popup::Cloud(kind)=>self.confirm_cloud(app,kind),
                Popup::Email=>self.goto(Page::LoginEmail),
                Popup::Delete(id)=>{
                    self.action=request(app,Request::DeletePasskey{id:id.clone()});
                    self.popup=Some(Popup::Delete(id));self.error=None;
                }
            },
        }
        true
    }
}
pub(in crate::ui) enum Decision {Stay,Cancel,Ok}

#[test]
fn passkey_summary_survives_navigation_without_retaining_an_edit() {
    let ctx=egui::Context::default();
    let app=RAyugramApp::isolated(&ctx);
    let key=Passkey{id:"record".into(),name:"provider".into(),date:1,software_emoji_id:None,last_usage_date:None};
    let (tx,rx)=oneshot::channel();
    let mut s=State{
        keys:Some(vec![key]),keys_read:Some(rx),last_read:Some(Instant::now()),
        email:Zeroizing::new("draft".into()),popup:Some(Popup::Delete("record".into())),
        page:Page::Keys,..Default::default()
    };
    s.leave();
    s.read_summary(&app,false);
    assert!(s.email.is_empty() && s.popup.is_none() && s.action.is_none());
    assert_eq!(s.keys.as_ref().unwrap().len(),1);
    assert!(tx.send(Ok(Value::Keys(Vec::new()))).is_ok());
    s.update(&app);
    assert!(s.keys.as_ref().unwrap().is_empty());
}

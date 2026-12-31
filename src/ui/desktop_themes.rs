//! Account-backed Desktop theme list, application and system theme binding.
use crate::{app::RAyugramApp as App,config::{Settings,AppPaths},
 telegram::{Command,themes::{Request,Key,Theme,Response,Update}}};
use super::theme::{Embedded,package::{Package,Selection}};
use eframe::egui::{self,Color32};
use std::{collections::HashMap,time::{Instant,Duration}};
use anyhow::{Result,Context};
mod cards;
#[cfg(test)]
mod tests;
mod editor;
mod dialogs;
pub(crate) use cards::{menu,section,content};
pub(crate) use editor::split;
pub(crate) use dialogs::overlay;

#[derive(Clone,Copy,PartialEq,Eq)]
enum Pending { List,Content,SetContent,File(Key),Mobile,Inspect,Install,Remove,Publish }
#[derive(Default)]
pub(crate) struct State {
    system:Option<egui::Theme>,
    packages:[Option<Package>;2],
    pending:HashMap<u64,Pending>,
    list:Vec<Theme>,
    fetched:Option<Instant>,
    content_fetched:Option<Instant>,
    opened:bool,
    content:Option<bool>,
    expanded:bool,
    docs:HashMap<Key,Result<Package,String>>,
    dialog:Option<dialogs::Dialog>,
    editor:Option<editor::Editor>,
    file:Option<dialogs::FileTask>,
    publishing:Option<Package>,
    message:Option<String>,
}
fn active(s:&Settings)->usize {s.embedded_theme.dark() as usize}
fn target(s:&Settings,mode:egui::Theme)->Embedded{
    let dark=mode==egui::Theme::Dark;
    let saved=s.day_and_night[dark as usize];
    if saved.dark()==dark {saved}
    else if dark{Embedded::Night}else{Embedded::Classic}
}
impl State {
    pub(crate) fn current(&self,s:&Settings)->Option<&Package>{self.packages[active(s)].as_ref()}
    fn select(&self,ctx:&egui::Context,s:&Settings){
        if let Some(p)=self.current(s){s.embedded_theme.select_custom(ctx,&p.colors);}
        else{s.embedded_theme.select_with_accent(ctx,s.theme_accents[s.embedded_theme as usize]);}
    }
    pub(crate) fn restore(ctx:&egui::Context,paths:Option<&AppPaths>,s:&mut Settings,error:&mut Option<String>)->Self{
        let mut state=Self{system:ctx.system_theme(),..Default::default()};
        if let Some(paths)=paths{
            for (i,selection) in s.custom_themes.iter_mut().enumerate(){
                if selection.file.is_empty(){continue;}
                let package=selection.path(&paths.settings).context("Не удалось найти тему.").and_then(|p|Package::from_file(&p));
                match package {
                    Ok(package)=>state.packages[i]=Some(package),
                    Err(err)=>{*error=Some(format!("Не удалось загрузить тему: {err}"));*selection=Selection::default();}
                }
            }
        }
        if s.system_night && let Some(mode)=state.system {
            s.embedded_theme=target(s,mode);
        }
        if let Some(p)=state.current(s) && s.wallpaper_file.is_none(){s.wallpaper_tiled=p.tiled;s.wallpaper_can_tile=p.wallpaper.is_some();}
        state.select(ctx,s);
        state
    }
    fn busy(&self,op:Pending)->bool{self.pending.values().any(|&x|x==op)}
    fn selection<'a>(&self,s:&'a Settings)->&'a Selection{&s.custom_themes[active(s)]}
    pub(super) fn content_visible(&self, settings: &crate::ayu::settings::AyuSettings) -> bool {
        !settings.streamer_mode && self.content.is_some()
    }
    pub(crate) fn editing(&self)->bool {self.editor.is_some()}
    pub(crate) fn modal(&self)->bool {self.dialog.is_some() || self.message.is_some()}
}
pub(crate) fn reset_session(app:&mut App){
    if app.themes.editor.is_some(){editor::close(app);}
    let packages=std::mem::take(&mut app.themes.packages);
    app.themes=State{packages,system:app.context.system_theme(),..Default::default()};
}
pub(crate) fn apply_current(app:&mut App) {
    app.themes.select(&app.context,&app.settings);
    let package=app.themes.current(&app.settings);
    if app.settings.wallpaper_file.is_none(){
        let tile=package.is_some_and(|p|p.tiled);
        app.settings.wallpaper_tiled=tile;
        app.appearance.wallpaper_tiled=tile;
        app.settings.wallpaper_can_tile=package.is_some_and(|p|p.wallpaper.is_some());
    }
    app.wallpapers.custom_background(&app.context,package.and_then(|p|p.wallpaper.clone()),&mut app.assets.background);
}
pub(crate) fn sync_system(app:&mut App,ctx:&egui::Context){
    let mode=ctx.system_theme();
    if !app.show_settings || app.settings_page!=super::SettingsPage::Chat {
        app.themes.opened=false;
    }
    if mode==app.themes.system {return;}
    app.themes.system=mode;
    if !app.settings.system_night || app.themes.editing(){return;}
    if let Some(mode)=mode{
        let value=target(&app.settings,mode);
        if app.settings.embedded_theme!=value{
            app.settings.embedded_theme=value;
            app.apply_theme();
        }
    }
}
pub(super) fn toggle_system(app:&mut App){
    if app.themes.editing(){editing_warning(app);return;}
    app.settings.system_night=!app.settings.system_night;
    app.settings_save_after=Some(Instant::now());
    app.themes.system=None;
    sync_system(app,&app.context.clone());
}
fn editing_warning(app:&mut App){
    app.themes.message=Some("Сначала завершите редактирование темы.".into());
}
fn bind_manual(settings:&mut Settings,theme:Embedded,system:Option<egui::Theme>){
    if system.is_some_and(|mode|(mode==egui::Theme::Dark)!=theme.dark()) {
        settings.system_night=false;
    }
}
pub(crate) fn select_builtin(app:&mut App,theme:Embedded)->bool{
    if app.themes.editing(){editing_warning(app);return false;}
    bind_manual(&mut app.settings,theme,app.themes.system);
    let i=theme.dark() as usize;
    if app.themes.packages[i].take().is_some(){
        let old=std::mem::take(&mut app.settings.custom_themes[i]);
        if old.cloud!=0 && old.account==app.account.id {request(app,Pending::Install,Request::Install(None,theme.dark()));}
        app.themes.remove_after_save(app.paths.as_ref(),&old,&app.settings);
    }
    true
}
impl State {
    fn remove_after_save(&self,paths:Option<&AppPaths>,old:&Selection,s:&Settings){
        if let Some(paths)=paths && let Some(path)=old.path(&paths.settings)
            && s.custom_themes.iter().all(|v|v.file!=old.file) && paths.save_settings(s).is_ok(){
            let _=std::fs::remove_file(path);
        }
    }
}
fn apply(app:&mut App,theme:Option<&Theme>,package:Package,title:&str)->Result<()>{
    let embedded=package.base();
    let i=embedded.dark() as usize;
    let mut next=app.settings.clone();
    let mut selection=Selection{title:title.into(),cloud:theme.map_or(0,|t|t.key.id),account:app.account.id,file:String::new()};
    if let Some(paths)=app.paths.as_ref(){ selection.store(&paths.settings,&package)?; }
    next.embedded_theme=embedded;
    next.day_and_night[i]=embedded;
    bind_manual(&mut next,embedded,app.themes.system);
    let old=std::mem::replace(&mut next.custom_themes[i],selection);
    if package.wallpaper.is_some(){
        next.wallpaper_file=None;
        next.wallpaper_source=None;
        next.wallpaper_tiled=package.tiled;
        next.wallpaper_can_tile=true;
        next.wallpaper_blurred=false;
        next.wallpaper_enabled=true;
        next.wallpaper_opacity_percent=100;
    }
    if let Some(paths)=app.paths.as_ref(){
        if let Err(e)=paths.save_settings(&next){
            if let Some(path)=next.custom_themes[i].path(&paths.settings){let _=std::fs::remove_file(path);}
            return Err(e)
        }
        if let Some(path)=old.path(&paths.settings) && next.custom_themes.iter().all(|s|s.file!=old.file) {let _=std::fs::remove_file(path);}
    }
    app.settings=next;
    if package.wallpaper.is_some(){
        app.wallpapers.reset_override();
        app.appearance.wallpaper_enabled=true;
        app.appearance.wallpaper_opacity_percent=100;
    }
    app.themes.packages[i]=Some(package);
    app.apply_theme();
    if theme.is_some() || old.cloud!=0 && old.account==app.account.id {
        request(app,Pending::Install,Request::Install(theme.map(|t|t.key),embedded.dark()));
    }
    Ok(())
}
fn request(app:&mut App,kind:Pending,r:Request) {
    if app.account.id<=0 || app.themes.busy(kind) {return;}
    let id=app.next_request_id();
    app.themes.pending.insert(id,kind);
    app.send(Command::Themes(app.account.id,app.auth_generation,id,Box::new(r)));
}
fn prefetch(app:&mut App){
    if app.themes.opened || app.account.id<=0 || app.ayu.streamer_mode{return;}
    app.themes.opened=true;
    if app.name_color.account_color_sample().is_none(){app.request_name_color(None);}
    prefetch_list(app);
}

// Settings::Main starts both reads before the user searches for a chat
// setting. A direct settings link can still bypass that section entirely.
pub(crate) fn prefetch_list(app: &mut App) {
    if app.account.id <= 0 || app.ayu.streamer_mode {
        return;
    }
    let expired = |stamp: Option<Instant>| stamp.is_none_or(|t| t.elapsed() >= Duration::from_secs(60));
    if expired(app.themes.fetched) {
        request(app, Pending::List, Request::List);
    }
    if expired(app.themes.content_fetched) && !app.themes.busy(Pending::SetContent) {
        request(app, Pending::Content, Request::Content(None));
    }
}
fn document(app:&mut App,t:&Theme){
    if let Some(doc)=t.doc.clone() && !app.themes.docs.contains_key(&t.key){
        request(app,Pending::File(t.key),Request::Download(t.key,doc));
    }
}
pub(crate) fn receive(app:&mut App,response:Response) {
    if (app.account.id,app.auth_generation)!=(response.account,response.generation){return;}
    let Some(kind)=app.themes.pending.remove(&response.id) else{return;};
    match response.result{
        Err(e)=>{
            match kind{
                Pending::File(key)=>{app.themes.docs.insert(key,Err(e));return;}
                Pending::List=>{app.themes.fetched=None;return;}
                Pending::Content=>{app.themes.content_fetched=None;return;}
                Pending::Publish=>app.themes.publishing=None,
                _=>{}
            }
            app.themes.message=Some(e);
        }
        Ok(Update::List(mut list))=>{
            list.sort_by_key(|t|t.doc.is_none());
            let old=std::mem::take(&mut app.themes.list);
            app.themes.docs.retain(|k,v|v.is_ok() && list.iter().any(|t|t.key==*k &&
                old.iter().any(|o|o.key==*k && o.doc==t.doc)));
            app.themes.list=list;
            app.themes.fetched=Some(Instant::now());
        }
        Ok(Update::Content(value))=>{
            app.themes.content_fetched=Some(Instant::now());
            app.themes.content=value;
        }
        Ok(Update::Removed(key))=>{
            app.themes.list.retain(|t|t.key!=key);
            app.themes.docs.remove(&key);
            let active=app.themes.selection(&app.settings);
            if active.cloud==key.id && active.account==app.account.id {
                let t=app.settings.embedded_theme;
                app.set_embedded_theme(t);
            }
        }
        Ok(Update::File(key,bytes))=>{
            app.themes.docs.insert(key,Package::parse(&bytes).map_err(|e|e.to_string()));
        }
        Ok(Update::Mobile(key,bg))=>{
            if let Some(t)=app.themes.list.iter().find(|t|t.key==key).cloned()
                && let Some(s)=t.setting(app.settings.embedded_theme.dark()){
                let mut package=mobile(app.settings.embedded_theme.dark(),s);
                package.wallpaper=bg;
                if let Err(e)=apply(app,Some(&t),package,&t.title){app.themes.message=Some(e.to_string());}
            }
        }
        Ok(Update::Installed)=>{}
        Ok(Update::Inspected(t))=>{
            if app.themes.editor.as_ref().and_then(|e|e.key())==Some(t.key){
                dialogs::save(app,Some(t));
            }
        }
        Ok(Update::Published(t))=>{
            if let Some(p)=app.themes.publishing.take(){
                editor::close(app);
                app.themes.dialog=None;
                if let Err(e)=apply(app,Some(&t),p.clone(),&t.title){app.themes.message=Some(e.to_string());}
                app.themes.list.retain(|entry|entry.key.id!=t.key.id);
                app.themes.docs.insert(t.key,Ok(p));
                app.themes.list.insert(0,t);
            }
        }
    }
    app.context.request_repaint();
}
fn mobile(dark:bool,s:&grammers_tl_types::types::ThemeSettings)->Package{
    let theme=if dark{Embedded::Night}else{Embedded::DayBlue};
    let mut colors=super::theme::accent_colors(theme,s.accent_color as u32&0xffffff);
    if let Some(rgb)=s.message_colors.as_ref().and_then(|v|v.first()).copied().or(s.outbox_accent_color){
        let [_,r,g,b]=rgb.to_be_bytes();
        let i=super::theme::palette_role("msgOutBg");
        colors[i]=Color32::from_rgb(r,g,b);
    }
    Package{colors,wallpaper:None,tiled:false}
}

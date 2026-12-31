//! The Downloads screen is a view of authorized sessions, never a scan
//! of a directory. All actions use (account, transfer) rather than a row
//! number: progress updates and new downloads can reorder the list.
use super::*;
use crate::{
    storage::downloads::{Id,Manager,Row,opener::{self,Intent,Warning}},
    ui::{assets::paint_icon,chats,history_menu,media_view},
};
use std::collections::{BTreeMap,BTreeSet};

mod dialogs;
mod view;
pub(in crate::ui) mod sidebar;
mod thumbnails;
#[cfg(test)]
mod tests;

const LIMIT:usize=100;
type Versions=Vec<(i64,u64)>;
#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord)]
struct Key(i64,Id);
impl Key{
    fn of(r:&Row)->Self{Self(r.account,r.id)}
}

#[derive(Default)]
pub(in crate::ui) struct Panel {
    versions:Versions,
    loading:Option<mpsc::Receiver<SnapshotRows>>,
    rows:Vec<Row>,
    selected:BTreeSet<Key>,
    anchor:Option<Key>,
    search:Option<String>,
    focus:bool,
    query_words:Vec<String>,
    dialog:Option<Dialog>,
    operations:Vec<mpsc::Receiver<std::io::Result<()>>>,
    thumbnails:thumbnails::Cache,
    error:Option<String>,
    initialized:bool,
    bar:sidebar::State,
    active:bool,
}

enum Dialog {
    Remove{ids:Vec<Key>,all:bool},
    Open{key:Key,intent:Intent,remember:bool},
    Forward(Vec<Key>),
}
struct SnapshotRows {
    versions:Versions,
    rows:Vec<Row>,
    error:Option<String>,
}

fn managers(app:&App)->impl Iterator<Item=&Manager>{
    app.downloads.iter().chain(&app.accounts.downloads)
}
fn manager(app:&App,account:i64)->Option<&Manager>{
    managers(app).find(|m|m.account()==account)
}

fn linked(app:&App,row:&Row)->bool {
    row.origin.message>0 && (row.account!=app.account.id||
        app.message(row.origin.chat,row.origin.message).is_none_or(|m|!m.local_deleted))
}

fn jump(app:&mut App,row:&Row) {
    app.show_settings=false;
    app.settings_search_return.clear();
    let origin=row.origin;
    if row.account==app.account.id {
        app.open_search_message(origin.chat,origin.message);
    }else{
        app.accounts.jump_to_download(row.account,origin.chat,origin.message);
    }
}

impl Panel {
    fn refresh(&mut self,ctx:&egui::Context,app:&App){
        self.refresh_catalogs(ctx, app, false);
    }
    fn refresh_catalogs(&mut self, ctx: &egui::Context, app: &App, current_only: bool) {
        let catalogs = || managers(app).filter(|m| !current_only || m.account() == app.account.id);
        let versions:Vec<_>=catalogs().map(|m|(m.account(),m.version())).collect();
        let detached=self.versions.iter().any(|(old,_)|!versions.iter().any(|(id,_)|id==old));
        let mut changed=detached;
        if detached { self.rows.retain(|row|versions.iter().any(|&(id,_)|row.account==id)); }
        if let Some(rx)=&self.loading {
            match rx.try_recv(){
                Ok(mut data)=>{
                    data.rows.retain(|row|versions.iter().any(|&(id,_)|row.account==id));
                    self.versions=data.versions;
                    self.rows=data.rows;
                    changed=true;
                    self.loading=None;
                    self.initialized=true;
                    if data.error.is_some(){self.error=data.error;}
                }
                Err(mpsc::TryRecvError::Empty)=>{}
                Err(mpsc::TryRecvError::Disconnected)=>{
                    self.loading=None;
                    self.initialized=true;
                    self.versions=versions.clone();
                    self.error=Some("Не удалось прочитать историю загрузок.".into());
                }
            }
        }
        self.operations.retain(|rx|match rx.try_recv(){
            Ok(Ok(()))=>false,
            Ok(Err(e))=>{self.initialized=false;self.error=Some(e.to_string());false}
            Err(mpsc::TryRecvError::Empty)=>true,
            Err(mpsc::TryRecvError::Disconnected)=>{self.error=Some("Операция прервана.".into());false}
        });
        if self.loading.is_none() && (!self.initialized||self.versions!=versions) {
            let catalogs=catalogs().cloned().collect::<Vec<_>>();
            let (tx,rx)=mpsc::channel();
            self.loading=Some(rx);
            let ctx=ctx.clone();
            std::thread::spawn(move||{
                let mut rows=Vec::new();
                let mut error=None;
                for catalog in catalogs{
                    match catalog.list(){
                        Ok(part)=>rows.extend(part),
                        Err(e)=>error=Some(format!("Не удалось прочитать историю загрузок. {e}")),
                    }
                }
                rows.sort_by_key(|r|std::cmp::Reverse(r.started));
                let _=tx.send(SnapshotRows{versions,rows,error});
                ctx.request_repaint();
            });
        }
        if changed {
            self.selected.retain(|&k|self.rows.iter().any(|row|Key::of(row)==k));
            if self.selected.is_empty(){self.anchor=None;}
            self.active=self.rows.iter().any(Row::active);
            self.bar.invalidate();
        }
        if !current_only { self.thumbnails.poll(ctx,&self.rows,changed); }
        if self.loading.is_some()||!self.operations.is_empty()||self.active{
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }
    // A shared-media window has its own launch confirmation. Reuse the
    // Downloads catalog, path validation and extension policy without
    // touching the search, selection or other accounts in Settings.
    pub(in crate::ui) fn update_shared(&mut self, app: &mut App) {
        self.refresh_catalogs(&app.context, app, true);
        if let Some(error) = self.error.take() {
            app.status_notice = Some((error, Instant::now()));
        }
    }

    pub(in crate::ui) fn shared_row(&self, account: i64, chat: i64, message: i32, media: i64) -> Option<&Row> {
        self.rows.iter().find(|row| {
            row.account == account && row.origin.chat == chat
                && row.origin.message == message && row.origin.media == media
        })
    }

    pub(in crate::ui) fn shared_file(&mut self, app: &App, id: Id, reveal: bool) {
        self.open_shared(app,id,reveal,false);
    }
    pub(in crate::ui) fn open_shared(&mut self, app:&App,id:Id,reveal:bool,choose:bool){
        let key = Key(app.account.id, id);
        let Some(row) = self.by_key(key).filter(|r| !r.active()) else { return; };
        let mut intent = Intent::for_path(&row.path, &app.settings.downloads);
        if choose { intent.action = opener::Action::Choose; }
        if reveal {
            self.open(&app.context, app, key, opener::Action::Reveal);
        } else if intent.warning.is_some() {
            self.dialog = Some(Dialog::Open { key, intent, remember: false });
        } else {
            self.open(&app.context, app, key, intent.action);
        }
    }

    pub(in crate::ui) fn shared_warning(&mut self, root: &egui::Ui, app: &mut App) -> bool {
        if self.dialog.is_none() { return false; }
        if app.ayu.streamer_mode { self.dialog = None; }
        else { dialogs::show(root, app, self); }
        true
    }

    fn run(&mut self,ctx:&egui::Context,task:impl FnOnce()->std::io::Result<()>+Send+'static){
        let (tx,rx)=mpsc::channel();
        self.operations.push(rx);
        let ctx=ctx.clone();
        std::thread::spawn(move||{
            let _=tx.send(task());
            ctx.request_repaint();
        });
    }
    fn by_key(&self,key:Key)->Option<&Row>{
        self.rows.iter().find(|r|Key::of(r)==key)
    }
    pub(in crate::ui) fn can_search(&self)->bool{self.rows.len()>10||self.search.is_some()}
    pub(in crate::ui) fn search(&mut self){self.search=Some(String::new());self.focus=true;}
    pub(in crate::ui) fn active_header(&self)->bool{!self.selected.is_empty()||self.search.is_some()}
    pub(in crate::ui) fn drop_selection(&mut self){
        self.selected.clear();
        self.anchor=None;
    }
    pub(in crate::ui) fn selected_count(&self)->usize{self.selected.len()}
    pub(in crate::ui) fn search_field(&mut self,ui:&mut egui::Ui,rect:Rect){
        let Some(value)=self.search.as_mut() else{return;};
        let id=ui.scope_id().with("downloads-field");
        if std::mem::take(&mut self.focus){ui.memory_mut(|m|m.request_focus(id));}
        let edit=ui.place(rect,egui::TextEdit::singleline(value).id(id)
            .hint_text("Поиск").frame(egui::Frame::NONE).font(FontId::proportional(14.))
            .margin(egui::Margin::ZERO).desired_width(rect.width()).align(Align2::LEFT_CENTER));
        if edit.changed(){
            self.query_words=words(value);
            ui.scroll_to_rect(rect,Some(egui::Align::Min));
        }
    }
    pub(in crate::ui) fn back(&mut self)->bool{
        if self.dialog.take().is_some(){return true;}
        if !self.selected.is_empty(){
            self.selected.clear();
            self.anchor=None;
            self.focus=self.search.is_some();
            return true;
        }
        if self.search.take().is_some(){
            self.query_words.clear();
            return true;
        }
        false
    }
    fn select(&mut self,key:Key,visible:&[Key],range:bool) {
        if !visible.contains(&key){return;}
        if range && let Some(anchor)=self.anchor
            && let Some(start)=visible.iter().position(|k|*k==anchor)
            && let Some(end)=visible.iter().position(|k|*k==key){
            for &item in &visible[start.min(end)..=start.max(end)]{
                if self.selected.len()>=LIMIT{break;}
                self.selected.insert(item);
            }
        }else if !self.selected.remove(&key) && self.selected.len()<LIMIT{
            self.selected.insert(key);
        }
        self.anchor=self.selected.contains(&key).then_some(key);
    }
    fn confirm(&mut self,ids:Vec<Key>,all:bool){
        if !ids.is_empty(){self.dialog=Some(Dialog::Remove{ids,all});}
    }
    pub(in crate::ui) fn confirm_selected(&mut self){
        self.confirm(self.selected.iter().copied().collect(),false);
    }
    pub(in crate::ui) fn forward_selected(&mut self){
        let ids=self.rows.iter().rev().map(Key::of).filter(|k|self.selected.contains(k)).collect();
        self.dialog=Some(Dialog::Forward(ids));
    }
    fn remove(&mut self,ctx:&egui::Context,app:&App,ids:Vec<Key>){
        let mut groups=BTreeMap::<i64,Vec<Id>>::new();
        for key in ids{
            self.selected.remove(&key);
            groups.entry(key.0).or_default().push(key.1);
        }
        for (account,ids) in groups{
            if let Some(m)=manager(app,account).cloned(){
                self.run(ctx,move||m.remove(&ids));
            }
        }
    }
    fn open(&mut self,ctx:&egui::Context,app:&App,key:Key,action:opener::Action){
        if let Some(m)=manager(app,key.0).cloned(){
            self.run(ctx,move||m.launch(key.1,action));
        }
    }
}

fn words(input:&str)->Vec<String>{
    input.to_lowercase().replace('ё',"е").split(|ch:char|!ch.is_alphanumeric())
        .filter(|s|!s.is_empty()).map(str::to_owned).collect()
}
fn found(name:&str,terms:&[String])->bool{
    if terms.is_empty(){return true;}
    let index=words(name);
    terms.iter().all(|term|index.iter().any(|w|w.starts_with(term)))
}
pub(in crate::ui) fn files(count:usize)->String{
    let suffix=if matches!(count%100,11..=14){"файлов"}else{
        match count%10{1=>"файл",2..=4=>"файла",_=>"файлов"}
    };
    format!("{count} {suffix}")
}
fn can_forward(app:&App,r:&Row)->bool{
    if r.account!=app.account.id || !r.origin.can_forward || r.origin.message<=0 || app.ayu.streamer_mode
        || history_menu::private_content_protected(app,r.origin.chat){return false;}
    if let Some(item)=app.message(r.origin.chat,r.origin.message){
        if item.local_deleted || item.is_service || !app.allows_copy(r.origin.chat,item)
            || item.media.as_ref().is_none_or(|m|m.id!=r.origin.media){return false;}
    }
    !app.filter_dialogs.get(&r.origin.chat).is_some_and(|d|d.no_forwards)
}
pub(in crate::ui) fn can_forward_selection(app:&App)->bool{
    let p=&app.storage_ui.downloads;
    !p.selected.is_empty()&&p.selected.iter().all(|k|p.by_key(*k).is_some_and(|row|can_forward(app,row)))
}

pub(in crate::ui) fn menu(ui:&mut egui::Ui,app:&mut App){
    let state=&mut app.storage_ui.downloads;
    let label=tr("lng_context_delete_all_files","Удалить все файлы");
    let text_width=ui.painter().layout_no_wrap(label.to_owned(),FontId::proportional(13.),color("windowFg")).size().x;
    ui.set_width(185f32.max(text_width+71.));
    let icon=appearance::source_texture(ui,icon!("menu/delete"));
    ui.add_enabled_ui(!state.rows.is_empty(),|ui|{
        if chats::menu_row(ui,Some(&icon),label,color("windowFg")).clicked(){
            state.confirm(state.rows.iter().map(Key::of).collect(),true);
            ui.close();
        }
    });
}

pub(in crate::ui) fn show(ui:&mut egui::Ui,app:&mut App,full_height:f32){
    if app.ayu.streamer_mode||app.downloads.is_none(){
        app.open_settings(SettingsPage::Advanced);
        return;
    }
    let mut panel=std::mem::take(&mut app.storage_ui.downloads);
    panel.refresh(ui.ctx(),app);
    view::rows(ui,app,&mut panel,full_height);
    if app.show_settings && app.settings_page==SettingsPage::Downloads{
        app.storage_ui.downloads=panel;
    }
}

pub(in crate::ui) fn overlay(root:&egui::Ui,app:&mut App){
    if !app.show_settings||app.ayu.streamer_mode{return;}
    let mut panel=std::mem::take(&mut app.storage_ui.downloads);
    dialogs::show(root,app,&mut panel);
    app.storage_ui.downloads=panel;
}

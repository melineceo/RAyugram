//! StickersBox / StickerSetBox. The list owns the pending order. A set
//! opened on top of the list can be dismissed without committing that order.
use super::{recent,IconPack,Item,Shelf,Library};
use crate::{
    app::RAyugramApp as App,
    telegram::{Command,settings_security::labels::tr,stickers::{packs::{
        Action,Changes,Edit,Install,Key,Listing,Manager,Pack,Reference,Request,ResultPage,
    }}},
    ui::{appearance::{layer::row,paint_left_elided},assets,channel_settings::{modal_footer_button,footer_button_style},
        channel_tools::resource,theme::{color,semibold}},
};
use eframe::egui::{self,Align2,Color32,FontId,Id,Pos2,Rect,Sense,Ui,Vec2,pos2,vec2};
use std::{collections::{HashMap,HashSet},time::{Duration,Instant}};
mod list;
mod view;
mod menu;
mod delivery;
mod prompts;
pub(in crate::ui) mod clipboard;
mod used;
pub(in crate::ui) use used::{message_footer,tag_footer,reaction_source};
use clipboard::copy_emoji;

mod add;
use menu::Menu;
use prompts::Prompt;

pub(crate) fn label()->&'static str{
    tr("lng_stickers_you_have","Редактировать наборы стикеров")
}
#[derive(Default)]
pub(crate) struct State {
    list:Option<list::List>,
    view:Option<view::View>,
    menu:Option<Menu>,
    delivery:Option<delivery::Later>,
    effects: menu::Effects,
    prompt:Option<Prompt>,
    add:Option<add::Picker>,
    used:used::Cache,
    pending:HashMap<u64,Action>,
    escape:bool,
}

fn text(ui:&Ui,value:&str,at:Pos2,align:Align2,font:FontId,fg:Color32){
    ui.painter().text(at,align,value,font,fg);
}
fn notice(app:&mut App,value:impl Into<String>){
    app.status_notice=Some((value.into(),Instant::now()));
}
fn overlay(id:Id)->egui::Modal{
    egui::Modal::new(id)
        .area(egui::Modal::default_area(id).anchor(Align2::CENTER_CENTER,vec2(0.,12.)))
        .frame(egui::Frame::NONE.fill(color("windowBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
}
fn bounds(ui:&Ui,height:f32)->Vec2{
    let screen=ui.ctx().content_rect();
    vec2((screen.width()-16.).clamp(1.,364.),(screen.height()-44.).clamp(1.,height))
}
fn loading(ui:&Ui,r:Rect){
    text(ui,tr("lng_contacts_loading","Загрузка…"),r.center(),Align2::CENTER_CENTER,
        FontId::proportional(13.),color("windowSubTextFg"));
}
fn button(ui:&Ui,r:Rect,id:Id)->egui::Response{
    ui.interact(r,id,Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand)
}
fn icon(ui:&Ui,at:Pos2,name:&'static str,data:[&'static [u8];3],fg:Color32){
    let image=assets::load_adaptive_mask(ui.ctx(),name,data);
    assets::paint_icon(ui.painter(),&image,Rect::from_center_size(at,Vec2::splat(24.)),fg);
}
pub(crate) fn manage(app:&mut App){
    let mut state=std::mem::take(&mut app.emoji_panel.manager);
    if state.list.is_none() && state.request(app,Action::Manage){
        state.list=Some(list::List::default());
    }
    app.emoji_panel.manager=state;
}
pub(crate) fn open(app:&mut App,reference:Reference,chat:Option<i64>){
    crate::ui::media_view::close(app);
    let mut state=std::mem::take(&mut app.emoji_panel.manager);
    state.load(app,reference,chat);
    app.emoji_panel.manager=state;
}
pub(in crate::ui) fn set_favorite(app: &mut App, item: Item, add: bool) {
    let mut state = std::mem::take(&mut app.emoji_panel.manager);
    state.request(app,Action::Favorite(item, add));
    app.emoji_panel.manager = state;
}

pub(in crate::ui) fn can_change(app: &App) -> bool {
    !app.emoji_panel.manager.busy()
}

pub(crate) fn receive(app:&mut App,token:u64,result:Result<ResultPage,String>){
    let mut state=std::mem::take(&mut app.emoji_panel.manager);
    if let Some(action)=state.pending.remove(&token){
        state.receive(app,action,result);
    }
    app.emoji_panel.manager=state;
}
impl State{
    pub(crate) fn remember(&mut self,keys:Vec<(i64,Key)>){self.used.learn(keys);}
    pub(crate) fn active(&self)->bool{
        self.delivery.is_some()||self.list.is_some()||self.view.is_some()||self.menu.is_some()||self.prompt.is_some()||self.add.is_some()
    }
    pub(crate) fn input(&mut self,ui:&Ui)->bool{
        self.escape=self.delivery.is_none() && self.active() && ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape));
        self.active()
    }
    fn busy(&self)->bool{
        self.pending.values().any(|a|a.writes()&&!matches!(a,Action::MarkFeatured(_)))
    }
    fn request(&mut self,app:&mut App,action:Action)->bool{
        if action.writes() && self.busy(){return false;}
        if app.account.id==0 || app.worker.is_none(){
            notice(app,"Нет соединения с Telegram");return false;
        }
        let token=app.next_request_id();
        self.pending.insert(token,action.clone());
        app.send(Command::StickerPacks(Box::new(Request{
            token,account:app.account.id,generation:app.auth_generation,action,
        })));
        true
    }
    fn load(&mut self,app:&mut App,reference:Reference,chat:Option<i64>){
        self.load_action(app,Action::Load(reference),chat);
    }
    fn load_action(&mut self,app:&mut App,action:Action,chat:Option<i64>){
        self.pending.retain(|_,a|!matches!(a,Action::Load(_)|Action::FindPack(..)));
        if self.request(app,action){
            if chat.is_some_and(|id| id > 0) {
                self.effects.load(app);
            }
            self.view=Some(view::View::new(chat));
            self.menu=None;
        }
    }
    fn close_view(&mut self){
        self.view=None;
        self.pending.retain(|_,a|!matches!(a,Action::Load(_)|Action::FindPack(..)));
    }
    fn close_list(&mut self,app:&mut App){
        let Some(list)=self.list.take() else{return};
        self.pending.retain(|_,a|!matches!(a,Action::Manage|Action::ArchivePage(_)|Action::FeaturedPage(_)));
        if list.attached.is_some(){self.pending.retain(|_,a|!matches!(a,Action::Info(_)));return;}
        let changes=list.changes();
        if changes.dirty() && !self.request(app,Action::Save(changes)){
            self.list=Some(list);
        }
    }
    fn receive(&mut self,app:&mut App,action:Action,result:Result<ResultPage,String>){
        if action.writes() && !matches!(action,Action::MarkFeatured(_)){
            // Invalidate even on failure. A batch may have partly succeeded.
            let panel=&mut app.emoji_panel;
            if matches!(action,Action::RemoveRecent(..)){
                panel.media.invalidate(Shelf::Recent);
            }else if matches!(action,Action::SaveGif(..)){
                panel.media.invalidate(Shelf::Gifs);
            }else if matches!(action,Action::Favorite(..)){
                panel.media.invalidate(Shelf::Favorites);
            }else{
                panel.invalidate_shelf(Shelf::Installed);
                if let Action::Save(c)=&action && c.clear_recent {panel.media.invalidate(Shelf::Recent);}
            }
        }
        let page=match result{
            Ok(page)=>page,
            Err(reason)=>{
                match &action{
                    Action::Info(key)=>{
                        self.used.failed(*key);
                        if self.list.as_ref().is_none_or(|l|l.attached.is_none()){return;}
                    }
                    Action::Documents(_)=>return,
                    Action::Load(_)|Action::FindPack(..)=>self.close_view(),
                    Action::Media(_)|Action::Modify(_,Edit::Add(_)|Edit::Upload(..))=>self.add=None,
                    Action::Manage=>self.list=None,
                    Action::MarkFeatured(_)=>return,
                    Action::ArchivePage(_)=>if let Some(l)=&mut self.list{l.archived_done=true;},
                    Action::FeaturedPage(_)=>if let Some(l)=&mut self.list{l.featured_done=true;},
                    _=>{}
                }
                notice(app,reason);
                return
            }
        };
        match page{
            ResultPage::Sources(rows)=>self.used.learn(rows),
            ResultPage::Info(meta)=>self.used.store(meta),
            ResultPage::Media(media)=>if let Some(picker)=&mut self.add{picker.media(media);},
            ResultPage::Manager(data)=>if let Some(l)=&mut self.list {l.replace(data);},
            ResultPage::Archived(data)=>if let Some(l)=&mut self.list {l.extend(data,true);},
            ResultPage::Featured(data)=>if let Some(l)=&mut self.list {l.extend(data,false);},
            ResultPage::Changed{key,archived}=>{
                self.used.forget(key);
                let op=match action{Action::Install(_,op)=>op,_=>Install::Remove};
                let visible=self.view.as_ref().and_then(|v|v.pack.as_ref()).filter(|p|p.key()==key);
                if let Some(l)=&mut self.list{l.installed(key,op,visible,&archived);}
                if visible.is_some(){self.close_view();}
                if op==Install::Archive{notice(app,tr("lng_stickers_has_been_archived","Стикеры добавлены в архив"));}
            }
            ResultPage::Pack(pack)=>{
                let key=pack.key();
                app.emoji_panel.media.store_pack(key.shelf(),pack.items.clone());
                app.emoji_panel.media.emoji_index.insert(key.shelf(),pack.index.clone());
                self.used.store(IconPack{set:pack.set.clone(),cover:pack.items.first().cloned()});
                if let Some(l)=&mut self.list{l.refresh(&pack);}
                if let Some(view)=&mut self.view && (matches!(action,Action::Load(_)|Action::FindPack(..))||
                    view.pack.as_ref().is_some_and(|p|p.key()==key)){
                    view.pack=Some(pack);
                }
                if let Action::Modify(_,Edit::Add(_)|Edit::Upload(..))=action{
                    self.add=None;
                    notice(app,tr("lng_stickers_create_added","Добавлено в набор"));
                }
            }
            ResultPage::Read|ResultPage::Favorite|ResultPage::Saved=>{}
        }
    }
}


#[derive(Clone)]
enum Intent{Menu(Menu),Open(Key,i64),Remove(Key,String),Install(Key),Manage,Forget(i64,Shelf,i64)}
fn intent_id()->Id{Id::unique("pack-selector-intent")}
fn queue(ui:&Ui,action:Intent){
    ui.ctx().data_mut(|data|data.insert_temp(intent_id(),action));
    ui.ctx().request_repaint();
}
pub(super) fn settings(ui:&Ui){queue(ui,Intent::Manage);}
pub(super) fn forget(ui:&Ui,chat:i64,part:Shelf,id:i64){queue(ui,Intent::Forget(chat,part,id));}
pub(super) fn picker(ui:&Ui,response:&egui::Response,part:Shelf,item:Option<&Item>,
    key:Option<&crate::telegram::gif_picker::Key>,chat:i64){
    if response.secondary_clicked(){
        let pos=response.interact_pointer_pos().unwrap_or(response.rect.center());
        queue(ui,Intent::Menu(Menu::picker(pos,part,item.cloned(),key.cloned(),chat)));
    }
}

pub(super) fn selector(ui:&Ui,response:&egui::Response,key:Option<recent::Key>,item:Option<&Item>,chat:i64){
    if response.secondary_clicked(){
        let pos=response.interact_pointer_pos().unwrap_or(response.rect.center());
        queue(ui,Intent::Menu(Menu::selector(pos,key,item.cloned(),Some(chat))));
    }
}
pub(super) fn shortcut(ui:&Ui,response:&egui::Response,pack:&IconPack){
    if response.secondary_clicked(){
        let pos=response.interact_pointer_pos().unwrap_or(response.rect.center());
        queue(ui,Intent::Menu(Menu::shortcut(pos,pack)));
    }
}
pub(super) fn search_title(ui:&Ui,row:Rect,pack:&IconPack,chat:i64){
    let key=Key::new(&pack.set);
    let hit=button(ui,row,ui.scope_id().with(("pack-count",key)));
    if hit.clicked(){queue(ui,Intent::Open(key,chat));}
    shortcut(ui,&hit,pack);
}
pub(super) fn heading(ui:&Ui,row:Rect,pack:&IconPack,chat:i64){
    let key=Key::new(&pack.set);
    let installed=pack.set.installed_date.is_some()&&!pack.set.archived;
    let end=row.right()-15.;
    let fg=color("windowActiveTextFg");
    let action=if installed{
        Rect::from_center_size(pos2(end-10.,row.top()+20.),Vec2::splat(20.))
    }else{
        let value=tr("lng_stickers_add","Добавить");
        let label=ui.painter().layout_no_wrap(value.into(),semibold(12.),fg);
        let r=Rect::from_min_size(pos2(end-label.size().x-18.,row.top()+8.),vec2(label.size().x+18.,24.));
        ui.painter().galley(r.center()-label.size()/2.,label,fg);
        r
    };
    let id=ui.scope_id().with(("pack-heading",key));
    let hit=button(ui,Rect::from_min_max(row.min,pos2(action.left()-2.,row.bottom())),id);
    if hit.clicked(){queue(ui,Intent::Open(key,chat));}
    shortcut(ui,&hit,pack);
    let hit=button(ui,action,id.with("action"));
    if installed{
        let glyph=crate::ui::appearance::source_texture(ui,include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/simple_close@2x.png"));
        assets::paint_icon(ui.painter(),&glyph,Rect::from_center_size(action.center(),Vec2::splat(10.)),
            color(if hit.hovered(){"smallCloseIconFgOver"}else{"smallCloseIconFg"}));
    }
    if hit.clicked(){
        queue(ui,if installed{Intent::Remove(key,pack.set.title.clone())}else{Intent::Install(key)});
    }
}
impl State{
    pub(super) fn search_response(&mut self,query:&super::IconQuery,result:&Result<super::IconSearch,String>){
        if let Some(picker)=&mut self.add && picker.search.requested.as_ref()==Some(query){
            picker.search.receive(query,result.clone());
        }
    }
}
pub(crate) fn show(root:&Ui,app:&mut App){
    let mut state=std::mem::take(&mut app.emoji_panel.manager);
    if let Some(intent)=root.ctx().data_mut(|d|{let intent=d.get_temp::<Intent>(intent_id());d.remove::<Intent>(intent_id());intent}) && !state.active(){
        match intent{
            Intent::Menu(m)=>state.menu=Some(m.bound(app,None)),
            Intent::Open(key,chat)=>state.load(app,Reference::Id(key),Some(chat)),
            Intent::Remove(key,title)=>state.prompt=Some(Prompt::Remove(key,title)),
            Intent::Install(key)=>{state.request(app,Action::Install(key,Install::Add));}
            Intent::Manage=>if state.request(app,Action::Manage){
                state.list=Some(list::List::default());
            },
            Intent::Forget(chat,part,id)=>if app.selected_chat==Some(chat)
                && let Some(item)=app.emoji_panel.media.items(part).and_then(|items|items.iter().find(|item|item.doc.id()==id)).cloned(){
                match part{
                    Shelf::Favorites=>{state.request(app,Action::Favorite(item,false));},
                    Shelf::Gifs=>{state.request(app,Action::SaveGif(item,false));},
                    _=>{}
                }
            },
        }
    }
    used::run(root,app,&mut state);
    if state.active(){
        // A close is always handled by the topmost layer at frame start.
        let escape=std::mem::take(&mut state.escape);
        let menu=state.menu.is_some();
        let prompt=state.prompt.is_some();
        let add=state.add.is_some();
        let view=state.view.is_some();
        let share=app.forwarding.selecting();
        let later=state.delivery.is_some();
        let free=!later&&!menu&&!prompt&&!add&&!share;
        list::show(root,app,&mut state,free&&!view,escape);
        view::show(root,app,&mut state,free,escape);
        if add{add::show(root,app,&mut state,!prompt&&!menu,escape);}
        if prompt{prompts::show(root,app,&mut state,!menu,escape);}
        if menu{menu::show(root,app,&mut state,escape);}
        if later{delivery::show(root,app,&mut state);}
    }
    if state.menu.is_none() { state.effects.close(); }
    app.emoji_panel.media.pack_visible(state.view.is_some() || state.list.is_some() || state.add.is_some());
    app.emoji_panel.manager=state;
}

pub(in crate::ui) fn plan_inline(app:&mut crate::app::RAyugramApp,target:crate::telegram::attachments::Target,key:crate::telegram::gif_picker::Key){
    if !target.queue{return;}
    let mut state=std::mem::take(&mut app.emoji_panel.manager);
    delivery::Document::Inline(key).choose(app,&mut state,target,crate::ui::forwarding::schedule::Choice::When);
    app.emoji_panel.manager=state;
    app.emoji_panel.open=false;
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::telegram::stickers::{test_set,test_item};
    #[test]
    fn refresh_drops_superseded_pages_and_keeps_good_rows_on_failure(){
        let mut panel=crate::ui::emoji_panel::EmojiPanelState::default();
        let pack=|id,hash|{
            let mut set=test_set(id,1,true);set.hash=hash;
            IconPack{set,cover:None}
        };
        let first=panel.catalog_revision;
        panel.catalog_response(first,Some(vec![pack(1,77)]),None);
        let shelf=Key::new(&pack(1,77).set).shelf();
        panel.media.store_pack(shelf,vec![test_item(2)]);
        panel.invalidate_shelf(Shelf::Installed);
        let next=panel.catalog_revision;
        panel.catalog_response(next,None,None);
        assert_eq!(panel.packs.len(),1);
        panel.catalog_response(next,Some(vec![pack(1,78),pack(2,44)]),None);
        assert_eq!(panel.packs.len(),2);
        assert!(panel.media.items(shelf).is_none());
        panel.catalog_response(first,Some(vec![pack(1,77)]),None);
        assert_eq!(panel.packs.len(),2);
        assert_eq!(panel.packs[0].set.hash,78);
        panel.catalog_response(next,Some(vec![]),None);
        assert!(panel.packs.is_empty());
    }
}

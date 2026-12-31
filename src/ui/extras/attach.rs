use super::*;
use crate::telegram::{extras::attach::{Lists,Attachment},settings_security::labels::tr};

#[derive(Default)]
pub(in crate::ui) struct Menu{
    pub(super) pending:bool,
    invalidated:bool,
    token:u64,
    pub(in crate::ui) icons:BTreeMap<i64,egui::TextureHandle>,
    pub(in crate::ui) items:Vec<Attachment>,
}

pub(super) fn ensure_loaded(app:&mut App){
    if app.extras.attach.pending || (app.extras.bots.is_some()&&!app.extras.attach.invalidated){return}
    app.extras.attach.invalidated=false;
    app.extras.attach.pending=true;
    app.extras.bots.get_or_insert_default();
    request(app,Request::Drawer);
}

pub(super) fn invalidate(app:&mut App){
    app.extras.attach.invalidated=true;
    app.context.request_repaint();
}

pub(super) fn loaded(app:&mut App,lists:Lists){
    app.extras.attach.pending=false;
    if app.extras.attach.invalidated{return}
    let token=app.next_request_id();
    app.extras.attach.token=token;
    app.extras.bots=Some(lists.drawer);
    app.extras.attach.items=lists.attachments;
    app.extras.attach.icons.retain(|key,_|lists.icons.iter().any(|(id,_)|id==key));
    for (id,doc) in lists.icons{
        request(app,Request::MenuIcon(token,id,doc));
    }
}
pub(super) fn icon(app:&mut App,token:u64,id:i64,image:Option<egui::ColorImage>){
    if token!=app.extras.attach.token||app.extras.attach.invalidated{return}
    if let Some(image)=image{
        app.extras.attach.icons.insert(id,app.context.load_texture(format!("bot-menu-{id}"),image,egui::TextureOptions::LINEAR));
    }
}

pub(super) fn removed(app:&mut App,id:i64){
    app.extras.attach.items.retain(|a|a.bot.id!=id);
    app.extras.attach.icons.remove(&id);
    if let Some(list)=&mut app.extras.bots{list.retain(|b|b.id!=id);}
    app.status_notice=Some((tr("lng_bot_remove_from_menu_done","Бот убран из меню.").into(),std::time::Instant::now()));
    invalidate(app);
}

pub(in crate::ui) fn context(app:&App,bot:&Bot,response:&egui::Response) -> bool {
    show_remove(app,bot,egui::Popup::context_menu(response))
}

// An attachment action belongs to an existing dropdown. Opening a second
// memory-backed popup would evict it, losing the anchor on the next frame.
pub(in crate::ui) fn show_remove(app:&App,bot:&Bot,popup:egui::Popup<'_>) -> bool {
    popup.frame(super::super::chats::popup_frame().inner_margin(egui::Margin::symmetric(0,5))).show(|ui|{
        let label=tr("lng_bot_remove_from_menu","Убрать из меню");
        let natural=ui.painter().layout_no_wrap(label.to_owned(),egui::FontId::proportional(13.),color("windowFg")).size().x+71.;
        ui.set_width(natural.ceil().max(157.));
        if super::super::chats::menu_row(ui,app.assets.menu.get(&assets::MenuIcon::Delete),label,color("windowFg")).clicked(){
            request(app,Request::RemoveBot(bot.clone()));
            ui.close();
        }
    }).is_some()
}

#[test]
fn stale_icons_and_inflight_lists_do_not_reappear_after_removal(){
    let ctx=egui::Context::default();
    let mut app=App::isolated(&ctx);
    let old=Bot{id:7,title:"old".into(),input:grammers_tl_types::enums::InputUser::UserSelf,disclaimer:false};
    app.extras.attach.pending=true;
    invalidate(&mut app);
    loaded(&mut app,Lists{drawer:vec![old.clone()],..Default::default()});
    assert!(!app.extras.has_drawer_bots());
    ensure_loaded(&mut app);
    loaded(&mut app,Lists{drawer:vec![old],..Default::default()});
    assert!(app.extras.has_drawer_bots());
    let stale=app.extras.attach.token;
    icon(&mut app,stale,7,Some(egui::ColorImage::filled([4;2],Color32::WHITE)));
    assert!(app.extras.attach.icons.contains_key(&7));
    removed(&mut app,7);
    assert!(!app.extras.has_drawer_bots());
    ensure_loaded(&mut app);
    loaded(&mut app,Lists::default());
    icon(&mut app,stale,7,Some(egui::ColorImage::filled([4;2],Color32::WHITE)));
    assert!(app.extras.attach.icons.is_empty());
    assert!(app.extras.apps.is_empty());
}

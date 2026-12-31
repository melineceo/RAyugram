//! The transient chat preview from history_view_chat_preview.cpp and
//! ui/chat/chat.style. It has its own scroll position, never its own read cursor.
use super::*;
use crate::ui::dialog_quick;
use std::time::Duration;

const SIZE: Vec2 = egui::vec2(380.,420.);
const HEADER: f32=52.;
const FOOTER: f32=39.;
const HOLD: f64=1.;

#[derive(Clone,Copy)]
struct Preview {
    chat:i64,
    origin: Pos2,
    opened: u64,
}

fn id(ctx:&egui::Context,app:&RAyugramApp)->egui::Id{
    egui::Id::unique(("preview-history",ctx.viewport_id(),app.account.id,app.auth_generation))
}
fn lookup(app:&RAyugramApp,peer:i64)->Option<&Chat>{
    app.chats.iter().chain(&app.archived_chats).find(|c|c.id==peer&&!c.community&&c.kind!=ChatKind::Archive)
}
fn open(ui:&egui::Ui,app:&RAyugramApp,chat:i64,pos:Pos2)->bool {
    if !ui.is_enabled() || app.ayu.streamer_mode || lookup(app,chat).is_none()
        || ui.memory(|m|m.top_modal_layer().is_some()) || egui::Popup::is_any_open(ui.ctx()){
        return false;
    }
    let key=id(ui.ctx(),app);
    let opened=ui.ctx().cumulative_frame_nr();
    ui.data_mut(|d|d.insert_temp(key,Preview{chat,origin:pos,opened}));
    egui::Popup::open_id(ui.ctx(),key);
    ui.ctx().request_repaint();
    true
}
pub(in crate::ui) fn keyboard(ui:&egui::Ui,app:&RAyugramApp)->bool{
    let Some(chat)=dialog_quick::hovered(ui.ctx()) else{return false;};
    let Some(cursor)=ui.input(|i|i.pointer.hover_pos()) else{return false;};
    open(ui,app,chat,cursor)
}
pub(super) fn row(ui:&egui::Ui,app:&RAyugramApp,chat:&Chat,r:&Response)->bool{
    if chat.community || app.ayu.streamer_mode || !ui.is_enabled(){return false;}
    let key=id(ui.ctx(),app);
    if egui::Popup::is_id_open(ui.ctx(),key){
        return ui.data(|d|d.get_temp::<Preview>(key)).is_some_and(|v|v.chat==chat.id);
    }
    let hold=key.with(("hold",chat.id));
    let (press,down,origin,alt,time,drag)=ui.input(|i|{
        let p=&i.pointer;
        (p.primary_pressed()||p.secondary_pressed(),p.primary_down()||p.secondary_down(),
         p.press_origin(),i.modifiers.alt||i.events.iter().any(|e|matches!(e,egui::Event::PointerButton{modifiers,pressed:true,..} if modifiers.alt)),i.time,p.is_decidedly_dragging()&&p.delta().length_sq()>0.)
    });
    let Some(origin)=origin.filter(|p|down&&r.rect.contains(*p)&&r.contains_pointer()&&!drag) else {
        ui.data_mut(|d|d.remove::<f64>(hold));
        return false;
    };
    if press && alt {return open(ui,app,chat.id,origin);}
    if origin.x-r.rect.left()>=68. || egui::Popup::is_any_open(ui.ctx()){return false;}
    if press {ui.data_mut(|d|d.insert_temp(hold,time));}
    let Some(start)=ui.data(|d|d.get_temp::<f64>(hold)) else{return false;};
    let left=HOLD-(time-start);
    if left>0. {
        ui.ctx().request_repaint_after(Duration::from_secs_f64(left));
        return false;
    }
    ui.data_mut(|d|d.remove::<f64>(hold));
    open(ui,app,chat.id,origin)
}

fn position(bounds:Rect,origin:Pos2,size:Vec2)->Pos2 {
    let x=if origin.x+size.x+5. <= bounds.right(){origin.x+5.}else{origin.x-size.x-5.};
    let y=if origin.y+size.y <= bounds.bottom(){origin.y}else{origin.y-size.y};
    egui::pos2(x.clamp(bounds.left(),(bounds.right()-size.x).max(bounds.left())),y.clamp(bounds.top(),(bounds.bottom()-size.y).max(bounds.top())))
}

pub(super) fn show(root:&egui::Ui,app:&mut RAyugramApp,actions:&mut Vec<MainAction>){
    let ctx=root.ctx();
    let key=id(ctx,app);
    let Some(state)=ctx.data(|d|d.get_temp::<Preview>(key)) else{return;};
    let close=||{
        egui::Popup::close_id(ctx,key);
        ctx.data_mut(|d|d.remove::<Preview>(key));
    };
    if !egui::Popup::is_id_open(ctx,key)||!root.is_enabled() || app.ayu.streamer_mode || app.show_settings||app.show_menu
       ||ctx.memory(|m|m.top_modal_layer().is_some())||!ctx.input(|i|i.focused){
        close();return;
    }
    let peer=state.chat;
    if lookup(app,peer).is_none(){close();return;}
    if state.opened==ctx.cumulative_frame_nr(){app.preload_chat_preview(peer);}
    let Some(chat)=lookup(app,peer) else{return;};
    let bounds=ctx.content_rect().shrink(5.);
    let size=SIZE.min(bounds.size());
    if size.x<120.||size.y<HEADER+FOOTER+20.{close();return;}
    let pos=position(bounds,state.origin,size);
    let mut mark=false;
    let mut leave=false;
    egui::Popup::new(key,ctx.clone(),pos,root.layer_id())
        .open_memory(None)
        .align_alternatives(&[])
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .frame(crate::ui::history_menu::history_popup_frame().inner_margin(0).corner_radius(6))
        .show(|ui|{
            ui.set_width(size.x);
            ui.spacing_mut().item_spacing=Vec2::ZERO;
            if header(ui,app,chat) {
                actions.push(MainAction::OpenReactionProfile(peer)); leave=true;
            }
            let footer=!chat.forum && (!chat.direct_messages || app.direct_topics.denied);
            let height=size.y-HEADER-if footer{FOOTER}else{0.};
            let (rect,hit)=ui.allocate_exact_size(Vec2::new(size.x,height),Sense::click());
            crate::ui::appearance::paint_wallpaper(ui,&app.appearance,&app.assets.background,rect,0.);
            let mut body=ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt((peer,state.opened)));
            body.set_clip_rect(rect.intersect(ui.clip_rect()));
            if let Some(hist)=app.histories.get(&peer).filter(|h|h.initialized||!h.messages.is_empty()){
                let selected=history(&mut body,app,chat,hist,actions);
                if hit.double_clicked(){
                    actions.push(selected.map_or(MainAction::Select(peer),|m|MainAction::OpenMessage(peer,m)));
                    leave=true;
                }
            } else if app.loading_messages.contains(&peer) {
                body.put(Rect::from_center_size(rect.center(),Vec2::splat(24.)),egui::Spinner::new());
            }
            let divider=egui::Stroke::new(1.,palette_color("shadowFg"));
            ui.painter().hline(rect.x_range(),rect.top()+0.5,divider);
            if footer{
                let unread=app.filter_dialogs.get(&peer).is_some_and(|d|d.has_unread() || d.has_mention());
                let label=if unread{"Пометить как прочитанное"}else{"Пометить как непрочитанное"};
                let (r,button)=ui.allocate_exact_size(egui::vec2(size.x,FOOTER),Sense::click());
                if button.hovered(){ui.painter().rect_filled(r,5,palette_color("windowBgOver"));}
                ui.painter().hline(r.x_range(),r.top()+0.5,divider);
                ui.painter().text(r.center(),Align2::CENTER_CENTER,label,semibold(14.),palette_color("windowActiveTextFg"));
                mark=button.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
            }
        });
    if mark||leave {close();}
    if mark {dialog_quick::shortcut(app,peer,dialog_quick::Action::Read);}
}
fn header(ui:&mut egui::Ui,app:&RAyugramApp,chat:&Chat)->bool{
    let (rect,button)=ui.allocate_exact_size(egui::vec2(ui.available_width(),HEADER),Sense::click());
    paint_search_avatar(ui,app,chat,rect.min+egui::vec2(30.,26.),40.);
    let (status,active)=chat_status(chat);
    let pos=rect.min+egui::vec2(60.,0.);
    let title=ellipsize(ui,&chat.title,semibold(13.),rect.width()-70.);
    ui.painter().text(pos+egui::vec2(0.,if status.is_empty(){26.}else{18.}),Align2::LEFT_CENTER,title,semibold(13.),palette_color("windowFg"));
    if !status.is_empty(){
        let label=ellipsize(ui,&status,FontId::proportional(13.),rect.width()-70.);
        ui.painter().text(pos+egui::vec2(0.,36.),Align2::LEFT_CENTER,label,FontId::proportional(13.),palette_color(if active{"windowActiveTextFg"}else{"windowSubTextFg"}));
    }
    button.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn history(ui:&mut egui::Ui,app:&RAyugramApp,chat:&Chat,h:&History,actions:&mut Vec<MainAction>)->Option<i32>{
    let mut current=None;
    let mut painting=Vec::new();
    let pointer=ui.input(|i|i.pointer.interact_pos());
    let area=egui::ScrollArea::vertical()
        .id_salt("history-preview")
        .auto_shrink([false,false])
        .stick_to_bottom(true)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui,|ui|{
            ui.visuals_mut().disabled_alpha=1.;
            ui.disable();
            ui.add_space(6.);
            let hidden=app.ayu_filters.hidden(&app.ayu,chat,&h.messages);
            let visible=||h.messages.iter().filter(|m|!hidden.contains(&m.id)&&!app.extras.hidden(chat.id,m.id));
            let groups=album::Groups::new(visible());
            let mut iter=visible().filter(|m|groups.is_leader_or_single(m)).peekable();
            let mut previous:Option<&Message>=None;
            let mut last_day=String::new();
            while let Some(m)=iter.next(){
                let top=ui.cursor().top();
                let day=format_day(m.timestamp);
                if last_day!=day{
                    day_separator(ui,&day,false);
                    previous=None;last_day=day;
                }
                if m.is_service {
                    let time=(!m.text.is_empty()&&m.timestamp>0).then(||crate::model::format_message_time(m.timestamp));
                    service_message(ui,app.display_text(&m.text),time.as_deref(),false);
                }else{
                    let before=previous.is_some_and(|p|can_attach(chat,p,m));
                    let after=iter.peek().is_some_and(|n|can_attach(chat,m,n)&&format_day(n.timestamp)==last_day);
                    message_bubble(ui,app,chat,m,before,after,groups.for_leader(m),false,&mut painting);
                }
                if pointer.is_some_and(|p|p.y>=top&&p.y<ui.cursor().top()){current=Some(m.id);}
                previous=Some(m);
            }
            ui.add_space(8.);
        });
    // Only forward requests needed to display the bubble. In particular, never
    // forward a read receipt, playback start or a button from an inline bot.
    actions.extend(painting.into_iter().filter(|a|matches!(a,MainAction::LoadMedia(..)|MainAction::TouchMedia(..)|MainAction::VisibleInlineEmoji(..)|MainAction::VisibleLargeEmoji(..)|MainAction::LoadReply(..))));
    crate::ui::scroll::overlay(ui,&area,crate::ui::scroll::Kind::History);
    if h.has_older && area.state.clamped_offset().y<60. && !app.loading_older.contains(&chat.id)
       && app.forum.topic_id(chat.id).is_none() && app.direct_topics.peer(chat.id,None).is_none() && app.discussion(chat.id).is_none(){
       actions.push(MainAction::LoadOlder(chat.id));
    }
    current
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event,Modifiers,PointerButton,RawInput,pos2,vec2};
    fn press(pos:Pos2,button:PointerButton,alt:bool,pressed:bool)->Event{
        Event::PointerButton{pos,button,pressed,modifiers:Modifiers{alt,..Default::default()}}
    }
    #[test]
    fn preview_rejects_communities_and_never_changes_selection_or_unread(){
        for (button,alt) in [(PointerButton::Primary,true),(PointerButton::Secondary,true),(PointerButton::Primary,false)]{
            let ctx=egui::Context::default();
            let mut app=RAyugramApp::isolated(&ctx);
            let mut chat=crate::app::test_dialog(42);
            chat.title="Preview".to_string();
            chat.unread=7;
            chat.community=true;
            app.chats.push(chat.clone());
            assert!(lookup(&app,42).is_none());
            app.chats.last_mut().unwrap().community=false;
            chat.community=false;
            let hist=app.histories.entry(42).or_default();
            hist.initialized=true;
            hist.messages.push_back(crate::app::history_test_message(6));
            let mut frame=|time:f64,events:Vec<Event>|{
                let mut actions=Vec::new();
                let mut out=ctx.run_ui(RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(800.,600.))),
                    time:Some(time),events,..Default::default()},|ui|{
                    let (_,response)=ui.allocate_exact_size(vec2(258.,62.),Sense::click());
                    row(ui,&app,&chat,&response);
                    show(ui,&mut app,&mut actions);
                });
                out.textures_delta.clear();
                assert!(actions.iter().all(|a|!matches!(a,MainAction::Select(..)|MainAction::DialogQuick(..)|MainAction::OpenMessage(..))));
                assert!(app.selected_chat.is_none());
                assert_eq!(lookup(&app,42).unwrap().unread,7);
                egui::Popup::is_id_open(&ctx,id(&ctx,&app))
            };
            let p=pos2(34.,32.);
            assert!(!frame(0.,vec![]));
            assert_eq!(frame(0.1,vec![Event::PointerMoved(p),press(p,button,alt,true)]),alt);
            assert_eq!(frame(1.09,vec![]),alt);
            assert!(frame(1.11,vec![]));
            assert!(frame(1.15,vec![press(p,button,alt,false)]));
            assert!(!frame(1.5,vec![Event::Key{key:egui::Key::Escape,physical_key:None,pressed:true,modifiers:Modifiers::NONE,repeat:false}]));
        }
    }
    #[test]
    fn preview_avoids_the_cursor_and_respects_both_viewport_edges(){
        let bounds=Rect::from_min_max(pos2(5.,5.),pos2(955.,1043.));
        assert_eq!(position(bounds,pos2(100.,200.),SIZE),pos2(105.,200.));
        assert_eq!(position(bounds,pos2(915.,980.),SIZE),pos2(530.,560.));
        assert_eq!(position(bounds,pos2(412.,202.),bounds.size()),bounds.min);
    }
}

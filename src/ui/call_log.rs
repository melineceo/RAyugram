//! calls_box_controller.cpp and group/calls_group_invite_controller.cpp.
use std::time::{Duration,Instant};
use chrono::{DateTime, Datelike, Local};
use eframe::egui::{self, Align2, FontId, Rect, Sense, Vec2, pos2, vec2};
use grammers_client::peer::Peer;
use crate::{app::RAyugramApp, telegram::{Command,call_log::{Action,Direction,Entry,Outcome}, calls::Target,profile}};
use super::{appearance::elided_text, assets, calls::{self,join}, channel_settings::modal_footer_button as button,
    channel_tools::resource, chats, controls,history_menu,paint_icon,scroll,theme::{color,semibold},widgets};
macro_rules! mask {
    ($ui:expr,$file:literal) => {assets::load_adaptive_mask($ui.ctx(),$file,resource!($file))};
}

pub(super) mod contacts;
pub(super) mod link;
mod conference;
mod live;
pub(in crate::ui) use conference::{resolve_message,resolve_slug};

const ROW: f32=56.;
#[derive(Default)]
pub struct Dialogs {
    picker:Option<contacts::Picker>,
    confirm:Option<Confirm>,
    link:Option<link::Link>,
    resolving:Option<conference::Pending>,
    joining:Option<conference::Join>,
    pending:Option<u64>,
    error:Option<String>,
}
struct Confirm {
    // Some is always a nonempty group of service messages in one dialog.
    selected:Option<(i64,Vec<i32>,String)>,
    revoke:bool,
}

impl Confirm {
    fn action(&self)->Action {
        match &self.selected {
            Some((peer,ids,_))=>Action::Remove{peer:*peer,ids:ids.clone(),revoke:self.revoke},
            None=>Action::Clear{revoke:self.revoke},
        }
    }
}

enum Intent {
    Stay, Close, Settings, New, Confirm(Confirm), Go(i64,i32), Call(Target), Retry,
}

fn submit(app:&mut RAyugramApp,action:Action)->u64{
    let request_id=app.next_request_id();
    app.send(Command::CallLogAction{request_id,action});
    request_id
}

pub fn receive(app:&mut RAyugramApp,request_id:u64,result:Result<Outcome,String>){
    if app.call_dialog.resolving.as_ref().is_some_and(|pending|pending.request==request_id){
        conference::resolved(app,result);
        return;
    }
    let d=&mut app.call_dialog;
    if let Some(picker)=&mut d.picker && picker.priority_request==Some(request_id) {
        picker.priority_request=None;
        if let Ok(Outcome::Found(p))=result{picker.priority=p;}
    }else if let Some(picker)=&mut d.picker && picker.request==Some(request_id) {
        picker.request=None;
        match result{
            Ok(Outcome::Found(users))=>picker.matches=users,
            Err(err)=>picker.error=Some(err),
            _=>(),
        }
    } else if d.pending==Some(request_id){
        d.pending=None;
        match result{
            Ok(Outcome::Removed)=>{
                if d.confirm.as_ref().is_some_and(|c|c.selected.is_none()){
                    app.call_log.page=Default::default();
                    app.call_log.pending=None;
                }
                d.confirm=None;
            }
            Ok(Outcome::Link(url,call))=>{
                d.picker=None;
                d.link=Some(link::Link::new(url,call));
            }
            Err(err)=>d.error=Some(err),
            _=>(),
        }
    }
}

pub(crate) fn show(root:&mut egui::Ui,app:&mut RAyugramApp)->Option<(i64,i32)>{
    if let Some(join)=app.call_dialog.joining.take(){
        if !join.show(root,app){app.call_dialog.joining=Some(join);}
        return None;
    }
    if !app.call_log.open && app.call_dialog.picker.is_none(){return None;}
    let mut state=std::mem::take(&mut app.call_dialog);
    let mut destination=None;
    let intent=if state.confirm.is_some(){
        confirmation(root,app,&mut state);
        Intent::Stay
    }else if let Some(link)=&mut state.link{
        if link.show(root,app){Intent::Close}else{Intent::Stay}
    }else if let Some(mut picker)=state.picker.take(){
        let result=picker.show(root,app,&mut state);
        if !picker.closed {state.picker=Some(picker);}
        result
    }else{
        history(root,app)
    };
    let close=matches!(intent,Intent::Close|Intent::Settings|Intent::Go(..)|Intent::Call(_));
    match intent{
        Intent::Stay|Intent::Close=>(),
        Intent::Settings=>{
            app.open_settings(super::SettingsPage::AudioVideo);
            app.media_settings.standalone=true;
        },
        Intent::New=>{
            super::directory::refresh_contacts(app);
            state.picker=Some(contacts::Picker::new());
        },
        Intent::Confirm(c)=>state.confirm=Some(c),
        Intent::Retry=>app.load_call_log(),
        Intent::Go(id,m)=>destination=Some((id,m)),
        Intent::Call(Target::User{id,..})=>{
            let title=app.call_log.page.peers.get(&id).or_else(||app.directory.peers.iter().find(|p|p.id().bot_api_dialog_id()==Some(id)))
                .or_else(||state.picker.as_ref().and_then(|p|p.matches.iter().find(|p|p.id().bot_api_dialog_id()==Some(id))))
                .map(|p|calls::name(p,app.ayu.streamer_mode))
                .or_else(||state.picker.as_ref().and_then(|p|p.selected_name(id).map(str::to_owned)))
                .or_else(||app.chats.iter().chain(&app.archived_chats).find(|c|c.id==id).map(|c|c.title.clone())).unwrap_or_default();
            calls::preview(app,id,title);
        }
        Intent::Call(target)=>calls::start(app,target),
    }
    if close {
        app.call_log.open=false;
        app.call_log.pending=None;
    }else{
        app.call_dialog=state;
    }
    destination
}

fn confirmation(root:&egui::Ui,app:&mut RAyugramApp,state:&mut Dialogs){
    let c=state.confirm.as_mut().unwrap();
    let (question,checkbox,ok,height)=if let Some((_,ids,name))=&c.selected{
        let n=ids.len() as i32;
        let q=if n==1{"Удалить сообщение?".to_owned()}else{
            format!("Удалить {n} {}?",chats::plural_ru(n,"сообщение","сообщения","сообщений"))
        };
        (q,format!("Также удалить для {name}"),"Удалить",148.)
    }else{
        ("Вы точно хотите полностью очистить журнал звонков?".into(),"Удалить для всех".into(),"Очистить",166.)
    };
    let pending=state.pending.is_some();
    let mut cancel=false;
    let mut submit_pressed=false;
    let response=join::dialog(root,"call-delete").show(root.ctx(),|ui|{
        let height=height+if state.error.is_some(){44.}else{0.};
        let (r,_)=ui.allocate_exact_size(vec2(320.,height),Sense::hover());
        join::wrap(ui,r.min+vec2(24.,21.),&question,14.,272.,22.);
        let y=r.bottom()-73.;
        let toggle=Rect::from_min_size(pos2(r.left()+24.,y-11.),vec2(272.,22.));
        let hit=ui.interact(toggle,ui.scope_id().with("revoke"),if pending{Sense::hover()}else{Sense::click()});
        if hit.clicked(){c.revoke=!c.revoke;}
        controls::check(ui,Rect::from_min_size(toggle.min,Vec2::splat(22.)),c.revoke,hit.hovered());
        let text=elided_text(ui,&checkbox,FontId::proportional(14.),color("windowFg"),238.).0;
        ui.painter().text(toggle.left_center()+vec2(34.,0.),Align2::LEFT_CENTER,text,FontId::proportional(14.),color("windowFg"));
        if !pending{hit.on_hover_cursor(egui::CursorIcon::PointingHand);}
        if let Some(err)=&state.error{join::wrap(ui,pos2(r.left()+24.,y-58.),err,13.,272.,20.);}
        let footer=Rect::from_min_max(r.left_bottom()-vec2(0.,54.),r.max);
        let (pressed,left)=crate::ui::channel_settings::footer_button_style(ui,footer,r.right()-10.,ok,!pending,true);
        submit_pressed=pressed;
        cancel=button(ui,footer,left-6.,"Отмена",!pending).0;
    });
    if !pending && (response.should_close()||cancel){
        state.confirm=None;
        state.error=None;
    }else if submit_pressed && !pending{
        state.pending=Some(submit(app,c.action()));
        state.error=None;
    }
}

fn date(timestamp:i64)->Option<DateTime<Local>>{
    DateTime::from_timestamp(timestamp,0).map(|time|time.with_timezone(&Local))
}
fn status(entry:&Entry,count:usize,now:DateTime<Local>)->String{
    let Some(time)=date(entry.timestamp) else{return String::new()};
    use crate::telegram::settings_security::labels::tr;
    let formatted=match (now.date_naive()-time.date_naive()).num_days(){
        0=>tr("lng_call_box_status_today","{time}").into(),
        1=>tr("lng_call_box_status_yesterday","вчера в {time}").into(),
        _=>tr("lng_call_box_status_date","{date} в {time}").replace("{date}",&crate::model::full_day(time,now.year())),
    }.replace("{time}",&time.format("%-H:%M").to_string());
    if count>1 {tr("lng_call_box_status_group","({amount}) {status}").replace("{amount}",&count.to_string()).replace("{status}",&formatted)}
    else {formatted}
}
fn group_len(entries:&[Entry])->usize{
    let Some(start)=entries.first()else{return 0};
    let day=date(start.timestamp).map(|t|t.date_naive());
    entries.iter().take_while(|e|e.chat_id==start.chat_id && e.direction==start.direction &&
        date(e.timestamp).map(|t|t.date_naive())==day).count()
}
pub(super) fn limit(app:&RAyugramApp)->usize{
    app.profile.as_ref().map_or(100,|p|p.conference_limit)
}
// Calls::ShowCallsBox uses GenericBox with a minimum content height.
// The call log grows with its grouped rows. The contact picker instead
// measures its unfiltered contents once in PeerListBox::prepare.
const NEW_CALL: f32 = 37.;
const SKIP: f32 = 6.;
const DESCRIPTION: f32 = 42.;
const ROW_MARGIN: f32 = 10.;

fn history_size(body: Vec2, rows: usize, rooms: usize) -> Vec2 {
    let above = if rooms == 0 {
        0.
    } else {
        35. + ROW * rooms as f32 + SKIP + 8. + SKIP
    };
    let content = above + NEW_CALL + SKIP + DESCRIPTION + 2. * ROW_MARGIN + rows as f32 * ROW;
    vec2(364., 48. + content.max(492.) + 54.).min((body - vec2(20., 22.)).max(Vec2::ZERO))
}

fn history_rows(page: &crate::telegram::call_log::Page) -> Vec<(&Peer, &[Entry])> {
    let mut entries = page.entries.as_slice();
    let mut result = Vec::new();
    while !entries.is_empty() {
        let (group, rest) = entries.split_at(group_len(entries));
        if let Some(peer) = page.peers.get(&group[0].chat_id) {
            result.push((peer, group));
        }
        entries = rest;
    }
    result
}

fn bounds(ui: &mut egui::Ui, size: Vec2) -> Rect {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    ui.allocate_exact_size(size, Sense::hover()).0
}

fn scroll_edges<R>(ui: &egui::Ui, area: &egui::scroll_area::ScrollAreaOutput<R>, search: bool) {
    let view = area.inner_rect;
    let offset = area.state.clamped_offset().y;
    let line = egui::Stroke::new(1., color("shadowFg"));
    if search || offset > 0. {
        ui.painter().hline(view.x_range(), view.top() + 0.5, line);
    }
    if offset + view.height() < area.content_size.y {
        ui.painter().hline(view.x_range(), view.bottom() - 0.5, line);
    }
}

fn list_text(ui: &egui::Ui, at: egui::Pos2, text: &str, font: FontId, ink: egui::Color32) {
    let run = crate::ui::theme::pixel_text(ui.painter().layout_no_wrap(text.to_owned(), font, ink));
    ui.painter().galley(at - vec2(0., run.size().y * 0.5), run, ink);
}

// PeerListRow::elementGeometry uses a 12px right margin. Keep the
// unpainted margin in the row, outside the join/redial button.
fn call_hit(ui: &egui::Ui, r: Rect, key: egui::Id) -> (egui::Response, egui::Response) {
    let body = ui.interact(r, key, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    // Qt uses a half-open rectangle. egui includes max, so exclude the
    // right and bottom edges before hit testing, not only at dispatch.
    let end = r.max - vec2(12., 0.);
    let action = Rect::from_min_max(
        r.right_top() - vec2(52., 0.),
        pos2(end.x.next_down(), end.y.next_down()),
    );
    let call = ui.interact(action, key.with("call"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    (body, call)
}

fn activate_call(call: &egui::Response) -> bool {
    call.clicked() && call.interact_pointer_pos().is_none_or(|pos| {
        let hit = call.interact_rect;
        hit.contains(pos)
    })
}
fn link_row(ui:&mut egui::Ui,title:&str,height:f32)->bool {
    let (r,resp)=ui.allocate_exact_size(vec2(ui.available_width(),height),Sense::click());
    if resp.hovered(){ui.painter().rect_filled(r,0.,color("windowBgOver"));}
    let fg=color("windowActiveTextFg");
    paint_icon(ui.painter(),&mask!(ui,"info/edit/group_manage_links"),Rect::from_center_size(r.left_center()+vec2(35.,0.),Vec2::splat(24.)),fg);
    list_text(ui,r.left_center()+vec2(74.,0.),title,semibold(14.),fg);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

// With a fixed pointer egui only records the anchor on Bool(true).
// Toggle opens memory without a position, leaving the menu invisible.
fn header_menu(more: &egui::Response) -> egui::Popup<'static> {
    let id = egui::Popup::default_response_id(more);
    let open = more.clicked().then(|| {
        egui::containers::SetOpenCommand::Bool(!egui::Popup::is_id_open(&more.ctx, id))
    });
    egui::Popup::menu(more).open_memory(open).at_pointer_fixed()
}

fn history(root:&egui::Ui,app:&RAyugramApp)->Intent{
    let mut intent=Intent::Stay;
    let log=&app.call_log;
    let groups=history_rows(&log.page);
    let rooms=live::visible(app);
    let size=history_size(super::window::body_rect(root).size(),groups.len(),rooms.len());
    let response=join::dialog(root,"calls-box").show(root.ctx(),|ui|{
        let r=bounds(ui,size);
        join::heading(ui,r,crate::telegram::settings_security::labels::tr("lng_call_box_title","Звонки"));
        let header=Rect::from_min_size(r.right_top()-vec2(48.,0.),Vec2::splat(48.));
        let more=ui.interact(header,ui.scope_id().with("more"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let dots=assets::load_adaptive_mask(ui.ctx(),"title-menu-dots",[
            include_bytes!("../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/title_menu_dots.png"),
            include_bytes!("../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/title_menu_dots@2x.png"),
            include_bytes!("../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/title_menu_dots@3x.png"),
        ]);
        paint_icon(ui.painter(),&dots,Rect::from_center_size(header.center()+vec2(-2.,3.),vec2(8.,20.)),
            color(if more.hovered(){"boxTitleCloseFgOver"}else{"boxTitleCloseFg"}));
        let menu_width = (ui.painter().layout_no_wrap("Настройки звонков".into(),
            FontId::proportional(13.), color("windowFg")).size().x.ceil() + 72.).max(193.);
        header_menu(&more).width(menu_width).style(history_menu::menu_style).frame(history_menu::history_popup_frame()).show(|ui|{
            ui.set_width(menu_width);
            ui.spacing_mut().item_spacing=Vec2::ZERO;
            if chats::menu_row(ui,Some(&mask!(ui,"menu/settings")),"Настройки звонков",color("windowFg")).clicked(){
                intent=Intent::Settings;ui.close();
            }
            if !log.page.entries.is_empty() && chats::menu_row(ui,Some(&mask!(ui,"menu/delete")),"Очистить всё",color("attentionButtonFg")).clicked(){
                intent=Intent::Confirm(Confirm{selected:None,revoke:false});ui.close();
            }
        });
        let view=Rect::from_min_max(r.min+vec2(0.,48.),r.max-vec2(0.,54.));
        let mut child=ui.new_child(egui::UiBuilder::new().max_rect(view));
        let area=scroll::vertical(&child,"calls-history",false).auto_shrink([false,false]).show(&mut child,|ui|{
            ui.spacing_mut().item_spacing=Vec2::ZERO;
            live::rows(ui,app,&rooms,&mut intent);
            if link_row(ui,"Новый звонок",NEW_CALL){intent=Intent::New;}
            ui.add_space(SKIP);
            let (about,_)=ui.allocate_exact_size(vec2(ui.available_width(),DESCRIPTION),Sense::hover());
            ui.painter().rect_filled(about,0.,color("boxDividerBg"));
            list_text(ui,about.min+vec2(22.,17.),&format!("Можно добавить до {} участников.",limit(app)),FontId::proportional(13.),color("windowSubTextFg"));
            ui.add_space(ROW_MARGIN);
            let now=Local::now();
            for &(peer, group) in &groups {
                row(ui,app,peer,group,now,&mut intent);
            }
            ui.add_space(ROW_MARGIN);
            if log.pending.is_some() || log.error.is_some() || log.page.entries.is_empty(){
                ui.add_space(16.);
                ui.vertical_centered(|ui|{
                    if log.pending.is_some(){ui.spinner();}
                    else if let Some(error)=&log.error{
                        ui.colored_label(color("windowSubTextFg"),error);
                        if ui.link("Повторить").clicked(){intent=Intent::Retry;}
                    }else{ui.colored_label(color("windowSubTextFg"),"Вы ещё не совершали звонков в Telegram.");}
                });
            }
        });
        scroll::overlay(&child,&area,scroll::Kind::Dialogs);
        scroll_edges(ui,&area,false);
        if matches!(intent,Intent::Stay) && log.pending.is_none() && log.error.is_none() && log.page.next_offset.is_some()
            && area.state.clamped_offset().y+area.inner_rect.height()>=area.content_size.y-48.{
            intent=Intent::Retry;
        }
        if button(ui,Rect::from_min_max(view.left_bottom(),r.max),r.right()-10.,"Закрыть",true).0{intent=Intent::Close;}
    });
    if response.should_close(){Intent::Close}else{intent}
}

fn row(ui:&mut egui::Ui,app:&RAyugramApp,peer:&Peer,group:&[Entry],now:DateTime<Local>,intent:&mut Intent) {
    let entry=&group[0];
    let id=entry.chat_id;
    let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),ROW),Sense::hover());
    if !ui.is_rect_visible(r){return;}
    let key=ui.scope_id().with(("call",id,entry.message_id));
    let (body,call)=call_hit(ui,r,key);
    if body.hovered()||call.hovered()||egui::Popup::is_id_open(ui.ctx(),egui::Popup::default_response_id(&body)){
        ui.painter().rect_filled(r,0.,color("windowBgOver"));
    }
    let title=calls::name(peer,app.ayu.streamer_mode);
    avatar(ui,app,r.left_center()+vec2(37.,0.),id,&title,42.);
    let title=elided_text(ui,&title,semibold(13.),color("windowFg"),r.width()-126.).0;
    list_text(ui,r.min+vec2(74.,18.),&title,semibold(13.),color("windowFg"));
    let arrow=if entry.direction==Direction::Outgoing{mask!(ui,"calls/call_arrow_out")}else{mask!(ui,"calls/call_arrow_in")};
    paint_icon(ui.painter(),&arrow,Rect::from_center_size(r.min+vec2(80.,39.),Vec2::splat(16.)),color(if entry.direction==Direction::Missed{"callArrowMissedFg"}else{"callArrowFg"}));
    let status=status(entry,group.len(),now);
    list_text(ui,r.min+vec2(92.,39.),&status,FontId::proportional(13.),color("windowSubTextFg"));
    let icon=if entry.video{mask!(ui,"calls/call_camera_active")}else{mask!(ui,"calls/call_answer")};
    paint_icon(ui.painter(),&icon,Rect::from_center_size(call.rect.center(),Vec2::splat(36.)),color(if call.hovered(){"menuIconFgOver"}else{"menuIconFg"}));
    if body.clicked(){*intent=Intent::Go(id,entry.message_id);}
    // rowRightActionClicked in Calls::BoxController starts an audio call even for a video row.
    if activate_call(&call){*intent=Intent::Call(Target::User{id,video:false});}
    egui::Popup::context_menu(&body).width(213.).style(history_menu::menu_style).frame(history_menu::history_popup_frame()).show(|ui|{
        ui.set_width(213.);
        ui.spacing_mut().item_spacing=Vec2::ZERO;
        if chats::menu_row(ui,Some(&mask!(ui,"menu/delete")),"Удалить выбранное",color("windowFg")).clicked(){
            let name=match peer{
                Peer::User(user)=>app.display_text(user.first_name().unwrap_or_default()).to_string(),
                _=>calls::name(peer,app.ayu.streamer_mode)
            };
            *intent=Intent::Confirm(Confirm{selected:Some((id,group.iter().map(|e|e.message_id).collect(),name)),revoke:true});
            ui.close();
        }
        if chats::menu_row(ui,Some(&mask!(ui,"menu/show_in_chat")),"Перейти к сообщению",color("windowFg")).clicked(){
            *intent=Intent::Go(id,entry.message_id);
            ui.close();
        }
    });
}

pub(super) fn avatar(ui:&mut egui::Ui,app:&RAyugramApp,center:egui::Pos2,id:i64,name:&str,size:f32){
    if app.ayu.streamer_mode{return;}
    app.request_avatar(id);
    widgets::avatar(ui,Rect::from_center_size(center,Vec2::splat(size)),app.avatar_for(id),name,id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn calls_box_measures_grouped_rows_and_live_rooms_within_the_window() {
        let snapped = vec2(960., 1024.);
        assert_eq!(history_size(snapped, 0, 0), vec2(364., 594.));
        assert_eq!(history_size(snapped, 6, 0), vec2(364., 594.));
        assert_eq!(history_size(snapped, 6, 1), vec2(364., 654.));
        assert_eq!(history_size(snapped, 8, 0), vec2(364., 655.));
        assert_eq!(history_size(snapped, 30, 0), vec2(364., 1002.));
        assert_eq!(history_size(vec2(800., 632.), 30, 2), vec2(364., 610.));
        assert_eq!(history_size(vec2(355., 532.), 1, 1), vec2(335., 510.));
    }

    #[test]
    fn three_dots_remember_the_pointer_only_on_a_primary_click() {
        let ctx = egui::Context::default();
        let pos = pos2(60., 30.);
        let frame = |events: Vec<egui::Event>| {
            let mut visible = false;
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800., 650.))),
                events,
                ..Default::default()
            }, |ui| {
                let response = ui.interact(Rect::from_center_size(pos, Vec2::splat(44.)),
                    ui.scope_id().with("more"), Sense::click());
                visible = header_menu(&response).show(|ui| { ui.label("Настройки звонков"); }).is_some();
            });
            output.textures_delta.clear();
            visible
        };
        let click = |button| {
            let button_event = |pressed| egui::Event::PointerButton {
                pos, button, pressed, modifiers: egui::Modifiers::NONE,
            };
            frame(vec![egui::Event::PointerMoved(pos), button_event(true)]);
            frame(vec![button_event(false)]);
            frame(Vec::new())
        };
        assert!(!frame(Vec::new()));
        assert!(!click(egui::PointerButton::Secondary));
        assert!(click(egui::PointerButton::Primary));
    }

    #[test]
    fn log_sorting_does_not_coalesce_disjoint_or_different_calls(){
        let now=Local.with_ymd_and_hms(2026,12,12,13,10,0).unwrap();
        let first=Entry{message_id:7,chat_id:3,timestamp:Local.with_ymd_and_hms(2026,11,9,20,48,0).unwrap().timestamp(),
            direction:Direction::Missed,video:false};
        let mut group=vec![first.clone(),Entry{message_id:6,video:true,..first.clone()}];
        assert_eq!(status(&first,2,now),"(2) 9 ноября в 20:48");
        assert_eq!(group_len(&group),2);
        for item in [
            Entry{chat_id:5,..first.clone()},Entry{direction:Direction::Incoming,..first.clone()},Entry{timestamp:first.timestamp-86400,..first.clone()}
        ]{
            group.push(item);group.push(first.clone());
            assert_eq!(group_len(&group),2);
            group.truncate(2);
        }
        let later=Entry{timestamp:now.timestamp(),..first};
        assert_eq!(status(&later,1,now),"13:10");
        assert_eq!(status(&later,2,now),"(2) 13:10");
        assert_eq!(status(&later,1,now+chrono::Days::new(1)),"вчера в 13:10");
    }
}


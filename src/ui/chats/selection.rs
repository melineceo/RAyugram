use super::*;
use std::collections::BTreeSet;
type Selected=BTreeSet<i32>;

pub(super) fn peer(app:&RAyugramApp,chat:i64)->Option<&Chat>{
    app.discussion(chat).and_then(|t|t.chat()).or_else(||app.chats.iter().chain(&app.archived_chats).find(|c|c.id==chat))
}
pub(in crate::ui) fn ids(ctx:&egui::Context,chat:i64)->Selected{
    ctx.data(|d|d.get_temp::<Selected>(selected_message_key(chat)).unwrap_or_default())
}
pub(in crate::ui) fn clear(ctx:&egui::Context,chat:i64){
    ctx.data_mut(|d|d.remove::<Selected>(selected_message_key(chat)));
}

use crate::{telegram::settings_security::labels::tr,ui::{controls,power,theme::color}};
use egui::{pos2,vec2};

const LIMIT:usize=100;

#[derive(Clone,Copy,PartialEq)]
struct Scope{
    account:i64, generation:u64,
    conversation:Option<i64>, chat:Option<i64>, thread:Option<i32>, direct:Option<i64>, pins:bool,
}
pub(super) fn sync(ui:&egui::Ui,app:&RAyugramApp){
    let conversation=app.selected_chat;
    let discussion=app.channel_tools.discussion.as_ref().filter(|t|Some(t.source.0)==conversation);
    let chat=discussion.and_then(|t|t.chat().map(|c|c.id)).or(conversation);
    let scope=Scope{
        account:app.account.id, generation:app.auth_generation, conversation,chat,
        thread:discussion.map(|t|t.source.1).or_else(||chat.and_then(|id|app.composer_topic(id))),
        direct:app.direct_topics.selected.filter(|_|app.direct_topics.chat==chat),
        pins:chat.is_some_and(|id| crate::ui::channel_tools::pins::active(app,id)),
    };
    let key=egui::Id::unique("history-selection-scope");
    ui.data_mut(|d|{
        if let Some(prev)=d.get_temp::<Scope>(key) && prev!=scope && let Some(chat)=prev.chat{
            d.remove::<Selected>(selected_message_key(chat));
        }
        d.insert_temp(key,scope);
    });
    let Some(chat)=chat else{return;};
    let selected = ids(ui.ctx(), chat);
    if selected.is_empty() { return; }
    let Some(peer) = peer(app, chat).filter(|c| allowed(app, c)) else {
        clear(ui.ctx(), chat);
        return;
    };
    if ui.is_enabled()
        && !app.forwarding.selecting()
        && app.delete_candidate.is_none()
        && app.extras.shot.is_none()
        && !egui::Popup::is_any_open(ui.ctx())
        && ui.memory(|m| m.top_modal_layer().is_none())
    {
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            clear(ui.ctx(), chat);
        } else if ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)))
            && !editor_owns_copy(ui, chat)
        {
            ui.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Copy)));
            if let Some(text) = copy_text(app, peer, &selected) {
                ui.ctx().copy_text(text);
            }
        }
    }
}

// Keep a selection in the composer or a focused search field in charge of Ctrl+C.
fn editor_owns_copy(ui: &egui::Ui, chat: i64) -> bool {
    let Some(id) = ui.memory(|m| m.focused()) else { return false };
    id != compose_field_id(chat) || egui::text_edit::TextEditState::load(ui.ctx(), id)
        .and_then(|s| s.cursor.char_range())
        .is_some_and(|range| !range.is_empty())
}

fn item(m:&Message)->bool{m.id>0&&!m.is_service&&!m.local_deleted}

// HistoryInner::setupSharingDisallowed / hasSelectRestriction. The peer's
// restriction controls selection. Each action still checks the chosen items.
pub(super) fn allowed(app: &RAyugramApp, chat: &Chat) -> bool {
    !matches!(chat.kind, ChatKind::Channel | ChatKind::Group)
        || !app.filter_dialogs.get(&chat.id).is_some_and(|d| d.no_forwards)
        || crate::ui::channel_tools::menu_rights(app, chat.id).is_some_and(|r| r.delete_messages)
}

// Clicking the time, unlike clicking an album tile, acts on the whole group.
// Register this after the body so an overlaid timestamp cannot open the media.
pub(super) fn date_hit(
    ui: &egui::Ui, app: &RAyugramApp, chat: &Chat, m: &Message,
    area: Option<Rect>, album: Option<&[&Message]>,
) -> Option<Response> {
    let area = area.filter(|r| r.is_positive())?;
    if app.extras.rendering_shot || !item(m) {
        return None;
    }
    let id = ui.scope_id().with(("message-date", chat.id, m.id));
    let response = ui.interact(area, id, Sense::click());
    if response.clicked() && allowed(app, chat)
        && !jump_down::covers(ui.ctx(), chat.id, pins::active(app, chat.id))
    {
        crate::ui::fragment::clear(ui.ctx());
        if let Some(parts) = album {
            let group = parts.iter().filter(|p| item(p)).map(|p| p.id).collect::<Vec<_>>();
            toggle(ui.ctx(), chat.id, &group);
        } else {
            toggle(ui.ctx(), chat.id, &[m.id]);
        }
    }
    Some(response)
}
pub(in crate::ui) fn toggle(ctx:&egui::Context,chat:i64,targets:&[i32]){
    if targets.is_empty()||targets.iter().any(|id|*id<=0){return;}
    ctx.data_mut(|d|{
        let set=d.get_temp_mut_or_default::<Selected>(selected_message_key(chat));
        if targets.iter().all(|id|set.contains(id)){
            for id in targets{set.remove(id);}
        }else if set.len()+targets.iter().filter(|id|!set.contains(id)).count()<=LIMIT{
            set.extend(targets.iter().copied());
        }
    });
    ctx.request_repaint();
}

// HistoryInner::addSelectMessageAction. A jump in IDs alone is not a count,
// and a range that would exceed the limit must not be partially selected.
pub(super) fn range(app:&RAyugramApp,chat:&Chat,to:i32,set:&Selected)->Option<Selected>{
    let &from=set.iter().min_by_key(|id|id.abs_diff(to))?;
    if set.contains(&to)||set.len()>=LIMIT{return None;}
    let h=app.visible_history(chat.id)?;
    let hidden=app.ayu_filters.hidden(&app.ayu,chat,&h.messages);
    let reveal=app.ayu_filter_ui.sharing.contains(&chat.id);
    let visible=||h.messages.iter().filter(|m|item(m)&&!app.extras.hidden(chat.id,m.id)&&(reveal||!hidden.contains(&m.id)));
    let range=from.min(to)..=from.max(to);
    let mut result=set.clone();
    let groups=visible().filter(|m|range.contains(&m.id)).filter_map(|m|m.grouped_id).collect::<BTreeSet<_>>();
    let mut found=false;
    for m in visible(){
        found|=m.id==from;
        if range.contains(&m.id)||m.grouped_id.is_some_and(|id|groups.contains(&id)){
            result.insert(m.id);
            if result.len()>LIMIT{return None;}
        }
    }
    (found&&result.contains(&to)).then_some(result)
}

#[derive(Clone,Copy,Debug,PartialEq)]
pub(super) struct Rights{
    pub forward:bool, pub delete:bool, pub copy:bool, pub shot:bool, pub unpin:bool,
}
pub(super) fn rights(app:&RAyugramApp,chat:&Chat,selected:&Selected)->Rights{
    let mut all=!selected.is_empty()&&selected.len()<=LIMIT;
    let mut forward=!app.ayu.streamer_mode;
    let mut delete=true;
    let mut copy=!app.ayu.streamer_mode;
    let mut has_text=selected.len()>1;
    let mut unpin=false;
    for &id in selected{
        let Some(m)=app.message(chat.id,id).filter(|m|item(m))else{all=false;break;};
        unpin |= pins::can_unpin_selected(app,chat.id,m);
        forward &= app.allows_forward(chat,m);
        delete &= app.can_delete_message(chat,m)&&!app.pending_message_actions.contains(&(chat.id,id));
        copy &= app.allows_copy(chat.id,m);
        has_text |= !m.text_is_card_title()
            && (!m.text.is_empty() || m.media.is_some() || m.poll.is_some());
    }
    Rights{forward:all&&forward,delete:all&&delete,copy:all&&copy&&has_text,shot:all&&copy&&app.ayu.show_message_shot,unpin:all&&unpin}
}

#[derive(Clone,Copy,PartialEq)]
enum Action{Forward,Delete,Shot,Cancel}
fn buttons(ui:&mut egui::Ui,r:Rect,allowed:Rights,count:usize,one_column:bool)->Option<Action>{
    let mut action=None;
    let paint = ui.painter().clone();
    let layout = |s:&str,w:f32| crate::ui::widgets::pixel_line(&paint,s,semibold(13.),w,1);
    let n=count.to_string();
    let (number,nw)=layout(&n,f32::INFINITY);
    let clear=tr("lng_selected_clear","Отмена").to_uppercase();
    let cw=(layout(&clear,f32::INFINITY).1+18.).min((r.width()*0.3).max(1.));
    let entries=[
        (allowed.forward,Action::Forward,tr("lng_selected_forward","Переслать")),
        (allowed.delete,Action::Delete,tr("lng_selected_delete","Удалить")),
        (allowed.shot,Action::Shot,"Снимок"),
    ].into_iter().filter(|x|x.0).map(|(_,action,title)|{
        let s=title.to_uppercase();
        // RoundButton counts the digits, applying the 7px skip only at paint time.
        let content=layout(&s,f32::INFINITY).1+nw;
        (action,s,content)
    }).collect::<Vec<_>>();
    let mut x=r.left()+10.+if one_column{0.}else{1.};
    let available=(r.right()-10.-cw-x-10.*entries.len() as f32).max(0.);
    let full=entries.iter().map(|e|e.2+34.).sum::<f32>();
    let shrink=((full-available)/entries.len().max(1) as f32).max(0.);
    let y=r.center().y.round()-17.;
    for (index,(kind,title,content)) in entries.iter().enumerate(){
        let w=(content+34.-shrink).max(1.);
        let rect=Rect::from_min_size(pos2(x,y),vec2(w,34.));
        let left=if index==0{8}else{4};
        let right=if index+1==entries.len(){8}else{4};
        let rounding=egui::CornerRadius{nw:left,sw:left,ne:right,se:right};
        let hit=ui.interact(rect,ui.scope_id().with(("selected",index)),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        hit.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,true,format!("{title} {n}")));
        let over=hit.hovered();
        ui.painter().rect_filled(rect,rounding,color(if over{"activeButtonBgOver"}else{"activeButtonBg"}));
        if hit.is_pointer_button_down_on(){ui.painter().rect_filled(rect,rounding,color("activeButtonBgRipple"));}
        let fg=color(if over{"activeButtonFgOver"}else{"activeButtonFg"});
        let num=color(if over{"activeButtonSecondaryFgOver"}else{"activeButtonSecondaryFg"});
        let padding=((w-content)*0.5).clamp(10.,17.).min((w-nw-7.).max(0.)*0.5);
        let (text,tw)=layout(title,(w-2.*padding-nw).max(1.));
        let painter=ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
        painter.galley(rect.min+vec2(padding,8.),text,fg);
        painter.galley(rect.min+vec2(padding+tw+7.,8.),number.clone(),num);
        if hit.clicked(){action=Some(*kind);}
        x+=w+10.;
    }
    let rect=Rect::from_min_size(pos2(r.right()-10.-cw,y),vec2(cw,34.));
    let hit=ui.interact(rect,ui.scope_id().with("clear-selection"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.hovered(){ui.painter().rect_filled(rect,4.,color("lightButtonBgOver"));}
    let fg=color(if hit.hovered(){"lightButtonFgOver"}else{"lightButtonFg"});
    let (text,width)=layout(&clear,(cw-8.).max(1.));
    ui.painter().galley(rect.min+vec2((cw-width)*0.5,8.),text,fg);
    if hit.clicked(){action=Some(Action::Cancel);}
    action
}

pub(super) fn header(ui:&mut egui::Ui,app:&mut RAyugramApp,chat:&Chat,one_column:bool)->bool{
    let mut selected=ids(ui.ctx(),chat.id);
    let old_count=selected.len();
    selected.retain(|&id|app.message(chat.id,id).is_some_and(item)&&!app.extras.hidden(chat.id,id));
    if old_count!=selected.len(){
        ui.data_mut(|d|d.insert_temp(selected_message_key(chat.id),selected.clone()));
    }
    let duration=power::interface_duration(ui.ctx(),0.15);
    let progress=ui.ctx().animate_bool_with_time_and_easing(selected_message_key(chat.id).with("top"),!selected.is_empty(),duration,egui::emath::easing::circular_out);
    if selected.is_empty(){return false;}
    let allowed=rights(app,chat,&selected);
    let action=egui::Panel::top(("chat-header",chat.id))
        .exact_size(TOP_BAR_HEIGHT).frame(egui::Frame::new().fill(color("windowBg")))
        .show(ui,|ui|{
            let rect=ui.max_rect();
            ui.set_clip_rect(ui.clip_rect().intersect(rect));
            buttons(ui,rect.translate(vec2(0.,(TOP_BAR_HEIGHT*(progress-1.)).round())),allowed,selected.len(),one_column)
        }).inner;
    let batch=||selected.iter().copied().collect::<Vec<_>>();
    match action{
        Some(Action::Cancel)=>clear(ui.ctx(),chat.id),
        Some(Action::Delete)=>deletion::open(app,chat.id,&batch()),
        Some(Action::Forward)=>crate::ui::forwarding::from_selection(app,chat.id,&batch()),
        Some(Action::Shot)=>app.extras.shot=Some((chat.clone(),batch())),
        None=>{}
    }
    true
}

// HistoryView::Message::paint and Element::selectionOffset. One check per
// row, even for an album. Clicking a tile toggles only that part.
#[derive(Default)]
pub(super) struct Row{
    pub selected:bool,
    pub active:bool,
    pub shift:f32,
}
impl Row{
    pub(super) fn new(ui:&egui::Ui,app:&RAyugramApp,chat:&Chat,m:&Message,album:Option<&[&Message]>,right:bool)->Self{
        if app.extras.rendering_shot||!item(m){return Self::default();}
        let set=ids(ui.ctx(),chat.id);
        let active=!set.is_empty();
        let selected=active && album.map_or_else(||set.contains(&m.id),|parts|parts.iter().all(|m|set.contains(&m.id)));
        // historyScroll.deltax and the 16px right margin leave 24px of travel.
        let shift=if active&&right{24.}else{0.};
        Self{selected,active,shift}
    }
    pub(super) fn check(&self,ui:&egui::Ui,chat:i64,message:&Message,album:Option<&[&Message]>,row:Rect,bubble:Rect){
        if !self.active||!ui.is_rect_visible(bubble){return;}
        let id=egui::Id::unique(("history-check",chat,message.id));
        let center=pos2(row.right()-24.,bubble.bottom()-15.);
        let hit=ui.interact(Rect::from_center_size(center,Vec2::splat(26.)),id,Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().circle_filled(center,10.,color("msgServiceBg"));
        ui.painter().circle_stroke(center,10.,(2.,color("windowBg")));
        let f=ui.ctx().animate_bool_with_time_and_easing(id.with("tick"),self.selected,power::interface_duration(ui.ctx(),0.16),egui::emath::easing::cubic_out);
        if f>0.{
            ui.painter().circle_filled(center,9.*f,color("boxTextFgGood"));
            let image=controls::check_icon(ui);
            let mut mask=Rect::from_center_size(center,vec2(14.,9.));
            mask.max.x=mask.left()+mask.width()*f;
            ui.painter().image(image.id(),mask,Rect::from_min_max(Pos2::ZERO,pos2(f,1.)),color("overviewCheckFgActive"));
        }
        if hit.clicked(){
            if let Some(parts)=album{
                toggle(ui.ctx(),chat,&parts.iter().filter(|m|item(m)).map(|m|m.id).collect::<Vec<_>>());
            }else{toggle(ui.ctx(),chat,&[message.id]);}
        }
    }
}
pub(super) fn select_body(ui:&egui::Ui,r:Rect,chat:i64,message:&Message){
    let hit=ui.interact(r,egui::Id::unique(("history-select",chat,message.id)),Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.clicked(){toggle(ui.ctx(),chat,&[message.id]);}
}

// HistoryItemText omits generated titles. A multi-selection still
// includes the date and author of a card with an empty clipboard body.
fn copy_text(app:&RAyugramApp,chat:&Chat,set:&Selected)->Option<String>{
    if !rights(app,chat,set).copy{return None;}
    let mut messages=set.iter().map(|id|app.message(chat.id,*id)).collect::<Option<Vec<_>>>()?;
    messages.sort_by_key(|m|(m.timestamp,m.id));
    let author=|m:&Message|sender_title(app,chat,m).unwrap_or_else(||if m.outgoing{app.account.name.as_str()}else{&chat.title}).to_owned();
    let mut lines=Vec::new();
    for m in messages{
        let mut body=String::new();
        if let Some(media)=m.media.as_ref(){
            let label=media.file_name.as_deref().filter(|s|!s.is_empty()).unwrap_or_else(||media.kind.label());
            body=format!("[ {label} ]");
        }
        if !m.text_is_card_title() && !m.text.is_empty() {
            if !body.is_empty(){body.push('\n');}
            body.push_str(&m.text);
        }
        if set.len()==1{return (!body.is_empty()).then_some(body);}
        let date=chrono::DateTime::from_timestamp(m.timestamp,0)?.with_timezone(&chrono::Local);
        let mut prefix=format!("[{} {}] {}",date.format("%d.%m.%Y"),crate::model::format_message_time(m.timestamp),author(m));
        if let Some(reply)=&m.reply_to{
            let key=(reply.peer_id.unwrap_or(chat.id),reply.message_id);
            let source=app.message(key.0,key.1).or_else(||app.reply_previews.get(&key)?.as_ref().map(|p|&p.message));
            if let Some(source)=source && app.allows_copy(key.0,source){
                prefix.push(' ');
                prefix.push_str(&tr("lng_context_copy_in_reply_to","в ответ на {name}").replace("{name}",&author(source)));
                if let Some(quote)=reply.quote_text.as_deref().filter(|s|!s.is_empty()){
                    lines.push(format!("{prefix}:\n> {quote}\n{body}"));
                    continue;
                }
            }
        }
        lines.push(format!("{prefix}: {body}"));
    }
    Some(lines.join("\n"))
}

const COPY:&str="Копировать выбранное как текст";
const DELETE:&str="Удалить выбранное";
const FORWARD:&str="Переслать выбранное";
const CLEAR:&str="Отменить выбор";
const RANGE:&str="Выделить до этого сообщения";
pub(super) fn labels(allowed:Rights)->[(&'static str,bool);5]{
    [(tr("lng_context_copy_selected_items",COPY),allowed.copy),
     (tr("lng_context_forward_selected",FORWARD),allowed.forward),
     (tr("lng_context_delete_selected",DELETE),allowed.delete),
     (tr("lng_context_unpin_selected","Открепить выбранное"),allowed.unpin),
     (tr("lng_context_clear_selection",CLEAR),true)]
}
pub(super) fn range_label()->&'static str{tr("lng_context_select_msg_bulk",RANGE)}
pub(super) fn menu(ui:&mut egui::Ui,app:&RAyugramApp,chat:&Chat,m:&Message,set:&Selected,actions:&mut Vec<MainAction>){
    use crate::ui::assets::MenuIcon;
    if !set.contains(&m.id){
        if item(m) && allowed(app,chat){
            if message_menu_item(ui,"select",tr("lng_context_select_msg","Выделить")){
                toggle(ui.ctx(),chat.id,&[m.id]);
                ui.close();
            }
            if let Some(extended)=range(app,chat,m.id,set) && message_menu_item(ui,"select",range_label()){
                ui.data_mut(|d|d.insert_temp(selected_message_key(chat.id),extended));
                ui.close();
            }
        }
        return;
    }
    let [(copy,can_copy),(forward,can_forward),(delete,can_delete),(unpin,can_unpin),(clear,_)]=labels(rights(app,chat,set));
    let row=|ui:&mut egui::Ui,icon,title|menu_row(ui,Some(&app.assets.menu[&icon]),title,color("windowFg")).menu_click();
    if can_copy && row(ui,MenuIcon::Copy,copy) && let Some(text)=copy_text(app,chat,set){
        ui.ctx().copy_text(text);
        ui.close();
    }
    if can_forward&&row(ui,MenuIcon::Forward,forward){
        actions.push(MainAction::ForwardSet(chat.id,set.iter().copied().collect()));
        ui.close();
    }
    if can_delete&&row(ui,MenuIcon::Delete,delete){
        actions.push(MainAction::DeleteSet(chat.id,set.iter().copied().collect()));
        ui.close();
    }
    if can_unpin&&row(ui,MenuIcon::Unpin,unpin){
        actions.push(MainAction::UnpinSelected(chat.id));
        ui.close();
    }
    if message_menu_item(ui,"select",clear){
        self::clear(ui.ctx(),chat.id);
        ui.close();
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::ui::chats::tests::{private_chat,text_message};
    fn setup(ctx:&egui::Context)->RAyugramApp{
        let mut app=RAyugramApp::isolated(ctx);
        app.account.id=1;
        app.selected_chat=Some(42);
        app.chats.push(private_chat(42));
        let h=app.histories.entry(42).or_default();
        h.initialized=true;
        h.messages.extend((1..=102).map(text_message));
        app
    }
    #[test]
    fn selection_buttons_measure_the_label_and_digits_separately(){
        let ctx=egui::Context::default();
        let _app=setup(&ctx);
        let mut out=ctx.run_ui(egui::RawInput{
            screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,vec2(960.,1048.))),
            ..Default::default()
        },|ui|{
            let r=Rect::from_min_max(pos2(333.,24.),pos2(959.,78.));
            buttons(ui,r,Rights{forward:true,delete:true,copy:true,shot:true,unpin:true},1,false);
        });
        out.textures_delta.clear();
        let controls=out.shapes.iter().filter_map(|s|match &s.shape{
            egui::Shape::Rect(r) if r.rect.height()==34. => Some((r.rect.left(),r.rect.width())),
            _=>None
        }).collect::<Vec<_>>();
        let digits=out.shapes.iter().filter_map(|s|match &s.shape{
            egui::Shape::Text(t) if t.galley.text()=="1" => Some(t.pos.x),
            _=>None,
        }).collect::<Vec<_>>();
        assert_eq!(controls,[(344.,114.),(468.,101.),(579.,99.)]);
        assert_eq!(digits,[441.,552.,661.]);
        assert!(out.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="ОТМЕНА" && t.pos.x==885.)));
    }

    #[test]
    fn range_uses_nearest_item_ignores_services_and_never_truncates(){
        let ctx=egui::Context::default();
        let mut app=setup(&ctx);
        let chat=&app.chats[0];
        assert!(range(&app,chat,101,&Selected::from([1])).is_none());
        app.histories.get_mut(&42).unwrap().messages[5].is_service=true;
        assert_eq!(range(&app,chat,101,&Selected::from([1])).unwrap().len(),100);
        assert_eq!(range(&app,chat,4,&Selected::from([8,99])).unwrap(),Selected::from([4,5,7,8,99]));
        let hundred=(1..=100).collect::<Vec<_>>();
        toggle(&ctx,42,&hundred);
        toggle(&ctx,42,&[101,102]);
        assert_eq!(ids(&ctx,42),hundred.into_iter().collect());
        toggle(&ctx,42,&[10,9]);
        assert_eq!(ids(&ctx,42).len(),98);
    }
    #[test]
    fn copy_and_forward_revalidate_every_message(){
        let ctx=egui::Context::default();
        let mut app=setup(&ctx);
        let selected=Selected::from([7,8]);
        let chat=app.chats[0].clone();
        assert!(rights(&app,&chat,&selected).forward);
        let text=copy_text(&app,&chat,&selected).unwrap();
        assert_eq!(text.lines().count(),2);
        assert!(text.lines().all(|line|line.starts_with('[')&&line.ends_with(": Hi")));
        app.histories.get_mut(&42).unwrap().messages[7].no_forwards=true;
        let r=rights(&app,&chat,&selected);
        assert!(!r.forward&&!r.shot&&!r.copy&&r.delete);
        assert!(copy_text(&app,&chat,&selected).is_none());
        crate::ui::forwarding::from_selection(&mut app,42,&[7,8]);
        assert!(!app.forwarding.selecting());
        crate::ui::forwarding::from_selection(&mut app,42,&[8,7]);
        assert!(!app.forwarding.selecting());
        crate::ui::forwarding::from_selection(&mut app,42,&[6,7]);
        assert!(app.forwarding.selecting());
    }
    #[test]
    fn copy_key_prefers_selected_draft_and_leaves_search_input_alone() {
        use egui::text::{CCursor, CCursorRange};
        let ctx = egui::Context::default();
        let app = setup(&ctx);
        toggle(&ctx, 42, &[8]);
        let composer = compose_field_id(42);
        for (owner, end, preserve) in [(composer, 2, true), (composer, 0, false),
            (egui::Id::unique("chat-search"), 0, true)]
        {
            let mut edit = egui::text_edit::TextEditState::default();
            edit.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(end))));
            edit.store(&ctx, owner);
            let mut output = ctx.run_ui(egui::RawInput {
                events: vec![egui::Event::Copy], ..Default::default()
            }, |ui| {
                ui.memory_mut(|m| m.request_focus(owner));
                sync(ui, &app);
                assert_eq!(ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy))), preserve);
            });
            output.textures_delta.clear();
            let copied = output.platform_output.commands.iter()
                .any(|c| matches!(c, egui::OutputCommand::CopyText(s) if s == "Hi"));
            assert_eq!(copied, !preserve);
        }
    }
    #[test]
    fn switching_chat_or_session_discards_selection(){
        let ctx=egui::Context::default();
        let mut app=setup(&ctx);
        let refresh=|app:&RAyugramApp|{
            let mut out=ctx.run_ui(Default::default(),|ui|sync(ui,app));
            out.textures_delta.clear();
        };
        refresh(&app);
        toggle(&ctx,42,&[8]);
        refresh(&app);
        assert_eq!(ids(&ctx,42).len(),1);
        app.auth_generation+=1;
        refresh(&app);
        assert!(ids(&ctx,42).is_empty());
        toggle(&ctx,42,&[7]);
        app.selected_chat=Some(50);
        refresh(&app);
        assert!(ids(&ctx,42).is_empty());
    }
}

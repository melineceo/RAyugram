//! settings_notifications_type.cpp, PeerListRowWithLink and AddExceptionBoxController.
use super::{appearance,dialogs::{self,Target},tr,join,Category,Values,State,RAyugramApp as App};
use crate::{model::{Chat,ChatKind},telegram::ChannelNotifyChange,ui::{
    self,assets::{MenuIcon,paint_icon},call_log::{avatar,contacts::search_matches},channel_settings::modal_footer_button,
    multi_select,scroll,theme::color,
}};
use eframe::egui::{self,vec2,Align2,FontId,Rect,Sense,Vec2};
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Picker{
    category:Option<Category>,
    selection:multi_select::Selection,
    focus:bool,
    query:String,
    active:Option<i64>,
}

fn action(ui:&mut egui::Ui,app:&App,add:bool,label:&str,active:bool)->bool{
    let (r,response)=ui.allocate_exact_size(vec2(ui.available_width(),40.),if active{Sense::click()}else{Sense::hover()});
    let color_role=if !active{"windowSubTextFg"}else if add{"windowActiveTextFg"}else{"attentionButtonFg"};
    if active && response.hovered(){ui.painter().rect_filled(r,0.,color("windowBgOver"));}
    ui::settings_search::highlight(ui,label,r);
    let icon=if add{MenuIcon::Invite}else{MenuIcon::Delete};
    paint_icon(ui.painter(),&app.assets.menu[&icon],Rect::from_center_size(r.left_center()+vec2(32.,0.),Vec2::splat(24.)),color(color_role));
    appearance::paint_left_elided(ui,r,label,FontId::proportional(14.),color(color_role),r.left()+60.,r.right()-22.);
    active&&response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn person(ui:&mut egui::Ui,app:&App,chat:&Chat,values:Option<Values>,focus:bool,busy:bool)->(egui::Response,bool){
    let title=app.chat_display_title(chat);
    let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),56.),Sense::hover());
    let id=ui.scope_id().with(("notification-peer",chat.id));
    let label=tr("lng_notification_exceptions_remove","Убрать");
    let link_width=ui.painter().layout_no_wrap(label.to_owned(),FontId::proportional(13.),color("windowActiveTextFg")).size().x;
    let link=Rect::from_min_size(r.right_center()-vec2(link_width+21.,13.),vec2(link_width,26.));
    let link_response=values.is_some().then(||ui.interact(link,id.with("remove"),if busy{Sense::hover()}else{Sense::click()}));
    let remove=link_response.as_ref().is_some_and(|b|b.clicked());
    let area=if values.is_some(){Rect::from_min_max(r.min,r.max-vec2(link_width+23.,0.))}else{r};
    let row=ui.interact(area,id,if busy{Sense::hover()}else{Sense::click()}).on_hover_cursor(egui::CursorIcon::PointingHand);
    if row.hovered()||focus||link_response.as_ref().is_some_and(|r|r.hovered()){ui.painter().rect_filled(r,0.,color("windowBgOver"));}
    let right=if let Some(b)=link_response{
        let ink=color(if busy{"windowSubTextFg"}else{"windowActiveTextFg"});
        ui.painter().text(link.center(),Align2::CENTER_CENTER,label,FontId::proportional(13.),ink);
        if !busy&&b.on_hover_cursor(egui::CursorIcon::PointingHand).hovered(){ui.painter().hline(link.x_range(),link.center().y+9.,egui::Stroke::new(1.,ink));}
        link.left()-10.
    }else{r.right()-22.};
    avatar(ui,app,r.left_center()+vec2(37.,0.),chat.id,title,42.);
    ui::peer_list_badges::Badges::for_peer(app,chat.id,Some(chat),None).paint(
        ui,app,title,Rect::from_min_size(r.min+vec2(74.,6.),vec2((right-r.left()-74.).max(0.),24.)),
        color("windowBoldFg"),row.hovered()||focus);
    let (status,active)=if let Some(value)=values{
        let enabled=super::enabled(ui,value);
        let label=if enabled{tr("lng_notification_exceptions_unmuted","Уведомления включены")}else{tr("lng_notification_exceptions_muted","Без уведомлений")};
        (label.to_owned(),false)
    }else{ui::chats::peer_list_status(chat)};
    if !app.ayu.streamer_mode || values.is_some(){
        appearance::paint_left_elided(ui,r.translate(vec2(0.,11.)),&status,FontId::proportional(13.),color(if active{"windowActiveTextFg"}else{"windowSubTextFg"}),r.left()+74.,right);
    }
    (row,remove)
}

fn visible(ui:&egui::Ui,len:usize)->std::ops::Range<usize>{
    let top=ui.cursor().min.y;
    let a=((ui.clip_rect().top()-top)/56.).floor().max(0.)as usize;
    let b=((ui.clip_rect().bottom()-top)/56.).ceil().max(0.)as usize;
    a.min(len)..b.max(a).min(len)
}

pub(super) fn category(ui:&mut egui::Ui,app:&mut App,state:&mut State,category:Category,defaults:Values){
    let clearing=!state.exceptions.clearing.is_empty();
    if action(ui,app,true,tr("lng_notification_exceptions_add","Добавить исключение"),!clearing){
        state.picker=Some(Picker{focus:true,category:Some(category),..Default::default()});
    }
    let row=state.exceptions.for_category(category);
    if row.needs_load()||row.retry(ui){state.exceptions.load(app,category);return}
    let Some(rows)=&row.values else{return};
    let len=rows.len();
    let range=visible(ui,len);
    ui.add_space(range.start as f32*56.);
    for i in range.clone(){
        let entry=&state.exceptions.for_category(category).values.as_ref().unwrap()[i];
        let id=entry.chat.id;
        let values=Values{until:entry.until,tone:entry.tone.unwrap_or(defaults.tone)};
        let busy=app.notify_pending(id)||clearing;
        let (response,remove)=person(ui,app,&entry.chat,Some(values),false,busy);
        if !busy{
            if remove{app.change_exception(id,ChannelNotifyChange::Reset);}
            else{
                let target=Target{peer:Some(id),category};
                dialogs::menu(&response,app,state,target,values,response.clicked()||response.secondary_clicked(),true);
            }
        }
    }
    ui.add_space((len-range.end)as f32*56.);
    if len>1&&action(ui,app,false,tr("lng_notification_exceptions_clear","Удалить все исключения"),!clearing){
        let ids=state.exceptions.for_category(category).values.iter().flatten().map(|r|r.chat.id).collect();
        state.prompt=Some(dialogs::Prompt::Clear(category,ids));
    }
    ui.add_space(12.);
}

fn eligible(chat:&Chat,account:i64,category:Category)->bool{
    chat.id!=account&&!matches!(chat.id,0|489000|1271266957)&&!matches!(chat.kind,ChatKind::Archive|ChatKind::Saved)&&!chat.community&&Category::for_chat(chat)==category
}

pub(super) fn picker(root:&egui::Ui,app:&mut App,state:&mut State,picker:&mut Picker)->bool{
    let Some(category)=picker.category else{return false};
    let Some(defaults)=app.notifications[category as usize].values else{return false};
    let mut cancel=false;
    let nested=state.mute.is_some()||state.tone.is_some()||egui::Popup::is_any_open(root.ctx());
    let modal=join::dialog(root,"add-notification-exception").show(root.ctx(),|ui|{
        ui.spacing_mut().item_spacing=Vec2::ZERO;
        // Keep only indices, as the menu can update app while drawing.
        let mut seen=HashSet::new();
        let mut chats:Vec<_>=app.chats.iter().chain(&app.archived_chats).enumerate()
            .filter(|(_,c)|eligible(c,app.account.id,category)
                &&app.filter_dialogs.get(&c.id).is_some_and(|d|d.notification_exception)
                &&seen.insert(c.id))
            .map(|(i,c)|(i,c.id)).collect();
        let size=picker.selection.list_size(root,||20.+56.*chats.len() as f32);
        let (r,_)=ui.allocate_exact_size(size,Sense::hover());
        join::heading(ui,r,tr("lng_notification_exceptions_add","Добавить исключение"));
        let top=Rect::from_min_size(r.min+vec2(0.,48.),vec2(r.width(),44.));
        let (height,_,mut changed)=picker.selection.show(ui,app,top,&[],&mut picker.query,&mut picker.focus);
        if !nested && !picker.query.is_empty() && ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape)){
            picker.query.clear();picker.focus=true;changed=true;
        }
        if changed{picker.active=None;}
        let clip=Rect::from_min_max(top.min+vec2(0.,height+1.),r.max-vec2(0.,54.));
        let mut body=ui.new_child(egui::UiBuilder::new().max_rect(clip));
        body.shrink_clip_rect(clip);
        let term=picker.query.trim().to_lowercase();
        if !term.is_empty(){
            chats.retain(|&(i,_)|{
                let c=chat_at(app,i);
                search_matches(&app.chat_display_title(c).to_lowercase(),
                    &c.username.as_deref().unwrap_or_default().to_lowercase(),&term)
            });
        }
        let key=|k|!nested && ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,k));
        let next=key(egui::Key::ArrowDown);
        let prev=key(egui::Key::ArrowUp);
        let enter=key(egui::Key::Enter);
        let mut scroll_to=None;
        if !chats.is_empty()&&(next||prev){
            let old=chats.iter().position(|&(_,id)|Some(id)==picker.active);
            let index=if next{old.map_or(0,|n|n+1).min(chats.len()-1)}else{old.unwrap_or(chats.len()).saturating_sub(1)};
            picker.active=Some(chats[index].1);
            scroll_to=Some(index);
        }else if !nested&&ui.input(|i|i.pointer.is_moving()){picker.active=None;}
        if enter&&picker.active.is_none(){picker.active=chats.first().map(|p|p.1);}
        let mut area=scroll::vertical(&body,"exception-picker",false).auto_shrink([false,false]);
        if changed{area=area.vertical_scroll_offset(0.);}
        let scrolled=area.show(&mut body,|ui|{
            ui.spacing_mut().item_spacing=Vec2::ZERO;
            ui.add_space(9.);
            if chats.is_empty(){
                ui.add_space(22.);
                ui.vertical_centered(|ui|ui.colored_label(color("windowSubTextFg"),"Ничего не найдено"));
            }
            if let Some(index)=scroll_to{
                ui.scroll_to_rect(Rect::from_min_size(ui.cursor().min+vec2(0.,index as f32*56.),vec2(1.,56.)),None);
            }
            let range=visible(ui,chats.len());
            ui.add_space(range.start as f32*56.);
            for &(i,id) in &chats[range.clone()]{
                let chat=chat_at(app,i);
                let busy=app.notify_pending(id)||state.adding.is_some();
                let focused=picker.active==Some(id);
                let (response,_)=person(ui,app,chat,None,focused,busy);
                if busy{continue}
                let explicit=state.exceptions.lookup(id);
                let dialog=app.filter_dialogs.get(&id);
                let values=Values{
                    until:explicit.map(|e|e.until).or_else(||dialog.and_then(|d|d.mute_until)).unwrap_or(defaults.until),
                    tone:explicit.and_then(|e|e.tone).or_else(||dialog.and_then(|d|d.tone)).unwrap_or(defaults.tone),
                };
                let target=Target{category,peer:Some(id)};
                let open=response.clicked()||response.secondary_clicked()||(focused&&enter);
                dialogs::menu(&response,app,state,target,values,open,false);
            }
            ui.add_space((chats.len()-range.end)as f32*56.);
        });
        scroll::overlay(&body,&scrolled,scroll::Kind::Dialogs);
        let bar=Rect::from_min_max(r.left_bottom()-vec2(0.,54.),r.max);
        cancel=modal_footer_button(ui,bar,r.right()-10.,"Отмена",true).0;
    });
    !cancel&&(nested||!modal.should_close())
}

fn chat_at(app:&App,i:usize)->&Chat{
    if i<app.chats.len(){&app.chats[i]}else{&app.archived_chats[i-app.chats.len()]}
}

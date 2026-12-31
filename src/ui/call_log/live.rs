//! Calls::GroupCalls::ListController. Basic chats and empty scheduled calls
//! must not appear here, even when they offer a video button in the title bar.
use super::*;
use crate::{model::Chat, telegram::settings_security::labels::tr};
use grammers_session::types::{PeerId,PeerKind};

fn is_channel(id:i64)->bool{
    PeerId::from_bot_api_dialog_id(id).is_some_and(|p|p.kind()==PeerKind::Channel)
}

pub(super) fn visible(app:&RAyugramApp)->Vec<&Chat>{
    // kFirstPageCount is 20 and the reference checks count > 20 before incrementing.
    let mut result=Vec::new();
    let mut add=|chat:&Chat| {
        if is_channel(chat.id)
            && crate::ui::channel_tools::menu_rights(app,chat.id).is_some_and(|r|r.call_not_empty)
            && !result.contains(&chat.id){
            result.push(chat.id);
        }
    };
    for chat in app.chats.iter().filter(|p|p.pinned).chain(app.chats.iter().filter(|p|!p.pinned).take(21)){
        add(chat);
    }
    for id in &app.call_log.live_updates{
        if let Some(chat)=app.chats.iter().chain(&app.archived_chats).find(|p|p.id==*id){add(chat);}
    }
    result.into_iter().filter_map(|id|app.chats.iter().chain(&app.archived_chats).find(|c|c.id==id)).collect()
}

fn status(chat:&Chat)->String{
    match (chat.broadcast,chat.username.as_deref().is_some_and(|s|!s.is_empty())){
        (true,true)=>tr("lng_create_public_channel_title","Публичный канал"),
        (true,false)=>tr("lng_create_private_channel_title","Частный канал"),
        (false,true)=>tr("lng_create_public_group_title","Публичная группа"),
        (false,false)=>tr("lng_create_private_group_title","Частная группа"),
    }.to_lowercase()
}

pub(super) fn rows(ui:&mut egui::Ui,app:&RAyugramApp,peers:&[&Chat],intent:&mut Intent){
    if peers.is_empty(){return}
    crate::ui::appearance::subsection_title(ui,tr("lng_call_box_groupcalls_subtitle","Активные видеочаты"));
    for chat in peers{
        let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),ROW),Sense::hover());
        if !ui.is_rect_visible(r){continue;}
        let id=chat.id;
        let key=ui.scope_id().with(("live-call",id));
        let (body,call)=call_hit(ui,r,key);
        if body.hovered()||call.hovered(){ui.painter().rect_filled(r,0.,color("windowBgOver"));}
        let title=app.display_text(&chat.title);
        avatar(ui,app,r.left_center()+vec2(37.,0.),id,title,42.);
        let title=elided_text(ui,title,semibold(13.),color("windowFg"),r.width()-126.).0;
        list_text(ui,r.min+vec2(74.,18.),&title,semibold(13.),color("windowFg"));
        list_text(ui,r.min+vec2(74.,39.),&status(chat),FontId::proportional(13.),color("windowSubTextFg"));
        let icon=mask!(ui,"top_bar_group_call");
        paint_icon(ui.painter(),&icon,Rect::from_center_size(call.rect.center(),Vec2::splat(32.)),color(if call.hovered(){"menuIconFgOver"}else{"menuIconFg"}));
        if body.clicked(){*intent=Intent::Go(id,0);}
        if activate_call(&call){
            *intent=Intent::Call(Target::Group{id,broadcast:chat.broadcast,create:false,expected:None,join_as:None,title:None,schedule:None});
        }
    }
    ui.add_space(6.);
    let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),8.),Sense::hover());
    ui.painter().rect_filled(r,0.,color("boxDividerBg"));
    ui.add_space(6.);
}

#[cfg(test)]
mod tests{
 use super::*;
 use crate::telegram::{channel_tools::MenuRights,filters::{FilterDialog,PeerClass}};

 #[test]
 fn live_calls_only_show_nonempty_channels_and_join_never_creates_a_call(){
    let ctx=egui::Context::default();
    let mut app=RAyugramApp::isolated(&ctx);
    app.call_log.open=true;
    for (id,broadcast) in [(-12,false),(-1_000_000_000_031,true),(-1_000_000_000_032,false)]{
        let mut chat=chats::tests::private_chat(id);
        chat.kind=if broadcast{crate::model::ChatKind::Channel}else{crate::model::ChatKind::Group};
        chat.broadcast=broadcast;
        app.chats.push(chat);
        app.filter_dialogs.insert(id,FilterDialog {
            chat_id:id,class:if broadcast {PeerClass::Broadcast}else{PeerClass::Group},
            folder_id:None,muted:false,silent_posts:None,mute_until:None,tone:None,
            timer_access:Default::default(),history_ttl:0,admin_access:Default::default(),
            channel_menu:Some(MenuRights{joined:true,..Default::default()}),
            private_attachments:Default::default(),can_post_messages:true,
            notification_exception:false,notification_reply:Default::default(),
            no_forwards:false,channel_pts:None,read_inbox_max_id:0,unread_count:0,forum_badge:None,unread_mark:false,unread_mentions_count:0,
            fake_unread_while_opened:false,
        });
    }
    let stream=app.chats[1].id;
    let group=app.chats[2].id;
    for id in [-12,stream,group]{
        crate::ui::channel_tools::update_call(&mut app,id,true,id!=group);
    }
    assert_eq!(visible(&app).iter().map(|c|c.id).collect::<Vec<_>>(),[stream]);
    let mut intent=Intent::Stay;
    let mut frame=|events|{
        let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,vec2(364.,240.))),events,..Default::default()},|ui|{
            ui.spacing_mut().item_spacing=Vec2::ZERO;
            rows(ui,&app,&visible(&app),&mut intent);
        });
        out.textures_delta.clear();
        std::mem::replace(&mut intent,Intent::Stay)
    };
    assert!(matches!(frame(vec![]),Intent::Stay));
    for (x,button) in [(335.,egui::PointerButton::Secondary),
        (145.,egui::PointerButton::Primary),(311.,egui::PointerButton::Primary),
        (312.,egui::PointerButton::Primary),(335.,egui::PointerButton::Primary),
        (351.,egui::PointerButton::Primary),(352.,egui::PointerButton::Primary),
        (358.,egui::PointerButton::Primary)]{
        let pos=pos2(x,60.);
        let click=|pressed|vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{button,pos,pressed,modifiers:egui::Modifiers::NONE}];
        assert!(matches!(frame(click(true)),Intent::Stay));
        let i=frame(click(false));
        if button==egui::PointerButton::Secondary{assert!(matches!(i,Intent::Stay));}
        else if !(312.0..352.0).contains(&x){assert!(matches!(i,Intent::Go(chat,0) if chat==stream),"x={x}");}
        else{assert!(matches!(i,Intent::Call(Target::Group{id,create:false,broadcast:true,schedule:None,..}) if id==stream));}
    }
    crate::ui::channel_tools::update_call(&mut app,stream,false,false);
    crate::ui::channel_tools::update_call(&mut app,group,true,true);
    assert_eq!(visible(&app).iter().map(|c|c.id).collect::<Vec<_>>(),[group]);
    crate::ui::channel_tools::update_call(&mut app,group,true,false);
    assert!(visible(&app).is_empty());
 }
}

//! history_view_call.cpp, chat.style historyCall*. The timestamp is part of
//! the media and is not drawn a second time in the bottom information.
use super::*;
use crate::{
    telegram::call_log::Call,
    ui::{appearance::elided_text,assets::load_adaptive_mask,call_log,calls,channel_tools::resource},
};
#[cfg(test)]
use std::collections::BTreeSet;

pub(super) const SIZE:Vec2=Vec2::new(240.,56.);

pub(super) fn card(ui:&egui::Ui,app:&RAyugramApp,chat:&Chat,message:&Message,call:&Call,rect:Rect,top_minus:f32,actions:&mut Vec<MainAction>){
    if !ui.is_rect_visible(rect) || rect.width()<23. {return;}
    let selected=!app.extras.rendering_shot && selection::ids(ui.ctx(),chat.id).contains(&message.id);
    let painter=ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
    let origin=rect.min-Vec2::new(0.,top_minus);
    let outgoing=outgoing_layout(chat,message);
    let tint=|keys:[&'static str;4]|palette_color(keys[usize::from(outgoing)*2+usize::from(selected)]);
    let title_color=tint(["historyFileNameInFg","historyFileNameInFgSelected","historyFileNameOutFg","historyFileNameOutFgSelected"]);
    let media_color=tint(["mediaInFg","mediaInFgSelected","mediaOutFg","mediaOutFgSelected"]);
    let glyph_color=tint(["msgFileInBg","msgFileInBgSelected","msgFileOutBg","msgFileOutBgSelected"]);
    let width=rect.width().min(SIZE.x);
    let has_icon=width>=100.;
    let space=width-if has_icon{48.}else{0.};
    let title_font=semibold(13.);
    let title=elided_text(ui,call.title(message.outgoing),title_font.clone(),title_color,space-16.).0;
    painter.text(origin+Vec2::new(16.,9.),Align2::LEFT_TOP,title,title_font,title_color);
    macro_rules! mask{($file:literal)=>{load_adaptive_mask(ui.ctx(),$file,resource!($file))}}
    let (arrow,fg)=if call.missed(){
        (mask!("calls/call_arrow_in"),palette_color(if selected{"historyCallArrowMissedInFgSelected"}else{"historyCallArrowMissedInFg"}))
    }else if outgoing{
        (mask!("calls/call_arrow_out"),palette_color(if selected{"historyCallArrowOutFgSelected"}else{"historyCallArrowOutFg"}))
    }else{
        (mask!("calls/call_arrow_in"),palette_color(if selected{"historyCallArrowInFgSelected"}else{"historyCallArrowInFg"}))
    };
    paint_icon(&painter,&arrow,Rect::from_min_size(origin+Vec2::new(15.,30.),Vec2::splat(16.)),fg);
    let status=call.status(crate::model::format_message_time(message.timestamp));
    let font=FontId::proportional(13.);
    let status=elided_text(ui,&status,font.clone(),media_color,space-36.).0;
    painter.text(origin+Vec2::new(36.,29.),Align2::LEFT_TOP,status,font,media_color);
    if has_icon{
        let icon=if call.video{mask!("calls/call_camera_active")}else if call.conference(){mask!("calls/call_group")}else{mask!("calls/call_answer")};
        paint_icon(&painter,&icon,Rect::from_min_size(origin+Vec2::new(width-48.,10.),Vec2::splat(36.)),glyph_color);
    }
    if app.extras.rendering_shot || !selection::ids(ui.ctx(),chat.id).is_empty() || message.local_deleted || message.id<=0 || !calls::can_call(app,chat){return;}
    let hit=ui.interact(rect,ui.scope_id().with(("history-call",chat.id,message.id)),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    hit.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,true,call.preview(message.outgoing)));
    if hit.clicked(){actions.push(MainAction::OpenCall(chat.id,message.id));}
}

pub(super) fn open(app:&mut RAyugramApp,chat:i64,id:i32){
    let Some(msg)=app.message(chat,id).filter(|m|!m.local_deleted && m.id>0) else{return;};
    let Some(data)=msg.call.as_deref() else{return;};
    let Some(peer)=app.chats.iter().chain(&app.archived_chats).find(|p|p.id==chat && calls::can_call(app,p)) else{return;};
    if let Some(conference)=data.conference_id{
        call_log::resolve_message(app,chat,id,conference);
    }else{
        let title=app.display_text(&peer.title).to_owned();
        calls::preview(app,chat,title);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{telegram::{Command,TelegramHandle}, ui::chats::tests::{text_message,private_chat}};
    use egui::{Event,PointerButton,Pos2,RawInput};
    use grammers_tl_types::{types::MessageActionPhoneCall,enums::PhoneCallDiscardReason};

    #[test]
    fn call_card_opens_only_a_preview_and_obeys_selection() {
        let ctx=egui::Context::default();
        let mut app=RAyugramApp::isolated(&ctx);
        app.account.id=1;
        let (handle,mut rx)=TelegramHandle::capture();
        app.worker=Some(handle);
        app.chats.push(private_chat(42));
        app.selected_chat=Some(42);
        let mut msg=text_message(7);
        let call=Call::from_action(&MessageActionPhoneCall{
            call_id:81,video:false,duration:None,reason:Some(PhoneCallDiscardReason::Missed)
        }.into()).unwrap();
        msg.text=call.title(true).into();
        msg.formatted=crate::text::entities::TextWithEntities::plain(&msg.text);
        msg.call=Some(Box::new(call));
        let h=app.histories.entry(42).or_default();
        h.initialized=true;
        let mut first=text_message(3);
        first.timestamp=msg.timestamp-120;
        h.messages.push_back(first);
        h.messages.push_back(msg);
        let frame=|app:&mut RAyugramApp,events| {
            let mut out=ctx.run_ui(RawInput{
                screen_rect:Some(Rect::from_min_size(Pos2::ZERO,Vec2::new(510.,580.))),events,..Default::default()
            },|ui|show_main_with_attach_callbacks(app,ui,AttachCallbacks::default()));
            out.textures_delta.clear();
            out.shapes.into_iter().filter_map(|s|match s.shape {
                egui::Shape::Text(t) if s.clip_rect.contains(t.pos)=>Some((t.galley.job.text.clone(),t.pos,s.clip_rect)),
                _=>None
            }).collect::<Vec<_>>()
        };
        let click=|app:&mut RAyugramApp,pos,button|{
            for pressed in [true,false]{
                frame(app,vec![Event::PointerMoved(pos),Event::PointerButton{pos,button,pressed,modifiers:egui::Modifiers::NONE}]);
            }
            frame(app,vec![]);
            frame(app,vec![])
        };
        for _ in 0..3 {frame(&mut app,vec![]);}
        let labels=frame(&mut app,vec![]);
        let mut rows=labels.iter().filter(|(s,_,_)|s=="Отменённый звонок");
        let (_,pos,rect)=rows.next().unwrap_or_else(||panic!("no call title {labels:?}"));
        assert!(rows.next().is_none(),"call title is duplicated");
        assert_eq!(rect.size(),SIZE);
        assert_eq!(*pos-rect.min,Vec2::new(16.,9.));
        let time=crate::model::format_message_time(1_700_000_007);
        assert_eq!(labels.iter().filter(|(s,_,_)|s==&time).count(),1);
        let menu=click(&mut app,rect.center(),PointerButton::Secondary);
        assert!(!app.calls.active());
        for (expected,visible) in [("Ответить",true),("Удалить",true),("Выделить",true),
                ("Переслать",false),("Копировать текст",false),("Закрепить",false),("Изменить",false)] {
            assert_eq!(menu.iter().any(|(s,_,_)|s==expected),visible,"{expected} in {menu:?}");
        }
        let at=menu.iter().find(|(s,_,_)|s=="Выделить").unwrap().1+Vec2::splat(6.);
        click(&mut app,at,PointerButton::Primary);
        assert_eq!(selection::ids(&ctx,42),BTreeSet::from([7]));
        let check=ctx.read_response(egui::Id::unique(("history-check",42_i64,3_i32))).unwrap();
        click(&mut app,check.rect.center(),PointerButton::Primary);
        assert_eq!(selection::ids(&ctx,42),BTreeSet::from([3,7]));
        let current=ctx.read_response(egui::Id::unique(("history-select",42_i64,7_i32))).unwrap();
        click(&mut app,current.rect.center(),PointerButton::Primary);
        assert_eq!(selection::ids(&ctx,42),BTreeSet::from([3]));
        click(&mut app,current.rect.center(),PointerButton::Primary);
        assert_eq!(selection::ids(&ctx,42),BTreeSet::from([3,7]));
        assert!(!app.calls.active());
        let labels=frame(&mut app,vec![]);
        let shifted=labels.iter().find(|(s,_,_)|s=="Отменённый звонок").unwrap().2;
        assert_eq!(shifted,rect.translate(Vec2::new(-24.,0.)));
        let menu=click(&mut app,shifted.center(),PointerButton::Secondary);
        for (expected,visible) in [("Ответить",true),("Удалить выбранное",true),("Отменить выбор",true),
            ("Копировать выбранное как текст",true),("Переслать выбранное",false),("Удалить",false),("Пожаловаться",false)]{
            assert_eq!(menu.iter().any(|(s,_,_)|s==expected),visible,"{expected} in {menu:?}");
        }
        let escape=||vec![Event::Key{key:egui::Key::Escape,pressed:true,physical_key:None,repeat:false,modifiers:egui::Modifiers::NONE}];
        frame(&mut app,escape());
        frame(&mut app,vec![]);
        assert!(!egui::Popup::is_any_open(&ctx));
        assert_eq!(selection::ids(&ctx,42),BTreeSet::from([3,7]));
        frame(&mut app,escape());
        frame(&mut app,vec![]);
        assert!(selection::ids(&ctx,42).is_empty());
        click(&mut app,rect.center(),PointerButton::Primary);
        assert!(app.calls.active());
        while let Ok(cmd)=rx.try_recv(){assert!(!matches!(cmd,Command::Call(_)|Command::CallLogAction{..}));}
    }
}

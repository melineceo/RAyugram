//! History selection uses the same confirmation for a single item and a set.
//! The dialog must never silently widen the user's choice if a chat changes.
use super::*;
use crate::{
    telegram::{Command,clock,message_actions::deletion::{Plan,Request},settings_security::labels::{counted,tr}},
    ui::{calls::join,channel_settings,controls,theme::color},
};
use egui::{pos2,vec2};
use std::{collections::HashSet,time::{Duration,Instant}};

pub(crate) struct Dialog{
    account:i64,
    generation:u64,
    plan:Plan,
    default_revoke:bool,
    revoke:bool,
    remember:bool,
    viewer_item:Option<Box<crate::model::Message>>,
}
impl Dialog{
    pub(crate) fn affected(&self,chat:i64,ids:&HashSet<i32>)->bool{
        self.plan.chat==chat && self.plan.ids.iter().any(|id|ids.contains(id))
    }
    fn valid(&self,app:&RAyugramApp)->bool{
        self.account==app.account.id && self.generation==app.auth_generation
            && plan(app,self.plan.chat,&self.plan.ids,self.viewer_item.as_deref()).as_ref()==Some(&self.plan)
    }
}

fn plan(app:&RAyugramApp,chat:i64,ids:&[i32],viewer_item:Option<&crate::model::Message>)->Option<Plan>{
    if app.account.id<=0 || app.worker.is_none()||ids.is_empty()||ids.len()>100{return None;}
    let peer=selection::peer(app,chat)?;
    let messages=ids.iter().map(|id|app.message_for_action(chat,*id).or_else(||viewer_item.filter(|item|item.id==*id)).filter(|m|app.can_delete_message(peer,m)&&!app.pending_message_actions.contains(&(chat,*id))))
        .collect::<Option<Vec<_>>>()?;
    let admin=crate::ui::channel_tools::menu_rights(app,chat).is_some_and(|r|r.delete_messages);
    Plan::new(peer,messages,app.revoke_limits,admin,clock::server_time())
}
pub(in crate::ui) fn open(app:&mut RAyugramApp,chat:i64,ids:&[i32]){
    prepare(app,chat,ids,None);
}
pub(in crate::ui) fn open_viewer(app:&mut RAyugramApp,chat:i64,item:crate::model::Message){
    let id=item.id;
    let fallback=app.message_for_action(chat,id).is_none().then(||Box::new(item));
    prepare(app,chat,&[id],fallback)
}
fn prepare(app:&mut RAyugramApp,chat:i64,ids:&[i32],viewer_item:Option<Box<crate::model::Message>>){
    if app.delete_candidate.is_some(){return;}
    let Some(plan)=plan(app,chat,ids,viewer_item.as_deref()) else{return;};
    let revoke=!plan.revocable.is_empty()&&!app.settings.delete_only_for_me;
    app.delete_candidate=Some(Dialog{viewer_item,account:app.account.id,generation:app.auth_generation,plan,default_revoke:revoke,revoke,remember:false});
}

fn wording(plan:&Plan,peer:&Chat,name:&str)->(String,Option<String>){
    let n=plan.ids.len();
    let k=plan.revocable.len();
    let mut question=if n==1{tr("lng_selected_delete_sure_this","Удалить сообщение?").to_owned()}else{
        counted("lng_selected_delete_sure",n,["Удалить {count} сообщение?","Удалить {count} сообщения?","Удалить {count} сообщений?"])
    };
    let mut extra=String::new();
    let check=if k==0{
        extra=match peer.kind{
            ChatKind::Saved=>String::new(),
            _ if plan.channel && peer.broadcast=>String::new(),
            _ if plan.channel=>counted("lng_delete_for_everyone_hint",n,["Сообщение будет удалено у всех участников чата.","Сообщения будут удалены у всех участников чата.","Сообщения будут удалены у всех участников чата."]),
            ChatKind::Group=>counted("lng_delete_for_me_chat_hint",n,["Сообщение будет удалено только у Вас, у других участников чата оно останется.","Сообщения будут удалены только у Вас, у других участников чата они останутся.","Сообщения будут удалены только у Вас, у других участников чата они останутся."]),
            _=>counted("lng_delete_for_me_hint",n,["Сообщение будет удалено только у Вас.","Сообщения будут удалены только у Вас.","Сообщения будут удалены только у Вас."]),
        };
        None
    }else if k==n{
        Some(if peer.kind==ChatKind::Private{
            tr("lng_delete_for_other_check","Также удалить для {user}").replace("{user}",name)
        }else{tr("lng_delete_for_everyone_check","Удалить для всех").to_owned()})
    }else{
        extra=match (peer.kind==ChatKind::Private,k){
            (true,1)=>tr("lng_selected_unsend_about_user_one","Вы можете удалить своё сообщение и у {user}, выбрав «Удалить мои сообщения».").to_owned(),
            (true,_)=>counted("lng_selected_unsend_about_user",k,["Вы можете удалить своё {count} сообщение и у {user}, выбрав «Удалить мои сообщения».","Вы можете удалить свои {count} сообщения и у {user}, выбрав «Удалить мои сообщения».","Вы можете удалить свои {count} сообщений и у {user}, выбрав «Удалить мои сообщения»."]),
            (false,1)=>tr("lng_selected_unsend_about_group_one","Вы можете удалить своё сообщение и у других участников группы, выбрав «Удалить мои сообщения».").to_owned(),
            (false,_)=>counted("lng_selected_unsend_about_group",k,["Вы можете удалить своё {count} сообщение и у других участников группы, выбрав «Удалить мои сообщения».","Вы можете удалить свои {count} сообщения и у других участников группы, выбрав «Удалить мои сообщения».","Вы можете удалить свои {count} сообщений и у других участников группы, выбрав «Удалить мои сообщения»."]),
        }.replace("{user}",name);
        Some(tr("lng_delete_for_other_my","Удалить мои сообщения").to_owned())
    };
    if !extra.is_empty(){question.push_str("\n\n");question.push_str(&extra);}
    (question,check)
}

fn checkbox(ui:&mut egui::Ui,salt:&str,at:Pos2,label:&str,on:&mut bool){
    let id=ui.scope_id().with(salt);
    let r=Rect::from_min_size(at,vec2(272.,22.));
    let hit=ui.interact(r,id,Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.clicked(){*on=!*on;}
    controls::check_with_id(ui,id,Rect::from_min_size(at,Vec2::splat(22.)),*on,hit.hovered());
    let font=FontId::proportional(14.);
    let text=crate::ui::appearance::elided_text(ui,label,font.clone(),color("windowFg"),238.).0;
    ui.painter().text(r.left_center()+vec2(34.,0.),Align2::LEFT_CENTER,text,font,color("windowFg"));
}

pub(in crate::ui) fn show(root:&mut egui::Ui,app:&mut RAyugramApp){
    let Some(mut d)=app.delete_candidate.take()else{return;};
    let Some(chat)=selection::peer(app,d.plan.chat)else{return;};
    if d.account!=app.account.id||d.generation!=app.auth_generation{return;}
    let name=app.display_text(chat.title.split_whitespace().next().unwrap_or(&chat.title));
    let (text,revoke)=wording(&d.plan,chat,name);
    let mut confirm=false;
    let mut cancel=false;
    let mut job=egui::text::LayoutJob::simple(text,FontId::proportional(14.),color("windowFg"),272.);
    job.sections[0].format.line_height=Some(22.);
    let lines=root.painter().layout_job(job);
    let response=join::dialog(root,"history-delete").show(root.ctx(),|ui|{
        let extra=if revoke.is_some(){42.}else{0.}+if d.revoke!=d.default_revoke{32.}else{0.};
        let (r,_)=ui.allocate_exact_size(vec2(320.,14.+lines.size().y+8.+extra+54.),Sense::hover());
        let origin=r.min+vec2(24.,14.);
        let start=origin+vec2(0.,lines.size().y+20.);
        ui.painter().galley(origin,lines,color("windowFg"));
        if let Some(label)=revoke{
            let visible=d.revoke!=d.default_revoke;
            checkbox(ui,"revoke",start,&label,&mut d.revoke);
            if visible{
                checkbox(ui,"remember",start+vec2(0.,32.),tr("lng_remember","Запомнить мой выбор"),&mut d.remember);
            }
            if visible!=(d.revoke!=d.default_revoke){ui.ctx().request_repaint();}
        }
        let footer=Rect::from_min_max(pos2(r.left(),r.bottom()-54.),r.max);
        let (delete,left)=channel_settings::footer_button_style(ui,footer,r.right()-10.,tr("lng_box_delete","Удалить"),true,true);
        cancel=channel_settings::modal_footer_button(ui,footer,left-6.,tr("lng_cancel","Отмена"),true).0;
        confirm=delete||ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Enter));
    });
    if cancel||response.should_close(){return;}
    if confirm {submit(root.ctx(),app,d);}else{app.delete_candidate=Some(d);}
}
fn submit(ctx:&egui::Context,app:&mut RAyugramApp,d:Dialog){
    if !d.valid(app){return;}
    if d.remember&&d.revoke!=d.default_revoke&&!d.plan.revocable.is_empty(){
        app.settings.delete_only_for_me=!d.revoke;
        app.settings_save_after=Some(Instant::now()+Duration::from_millis(400));
    }
    let chat=d.plan.chat;
    if selection::ids(ctx,chat).iter().copied().eq(d.plan.ids.iter().copied()){
        selection::clear(ctx,chat);
    }
    app.pending_message_actions.extend(d.plan.ids.iter().map(|&id|(chat,id)));
    app.send(Command::DeleteMessages(Box::new(Request{account:d.account,generation:d.generation,plan:d.plan,revoke:d.revoke})));
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::ui::chats::tests::{private_chat,text_message};
    use crate::telegram::TelegramHandle;
    use egui::{Event,PointerButton,Modifiers,Key,Context};
    fn fixture(ctx:&Context)->RAyugramApp{
        let mut app=RAyugramApp::isolated(ctx);
        app.account.id=15;
        app.auth_generation=20;
        app.selected_chat=Some(42);
        app.chats.push(private_chat(42));
        let h=app.histories.entry(42).or_default();
        h.initialized=true;
        let mut m=text_message(8);
        m.timestamp=clock::server_time()-10;
        h.messages.push_back(m);
        h.messages.push_back(text_message(7));
        app
    }
    fn frame(ctx:&Context,app:&mut RAyugramApp,events:Vec<Event>)->Vec<(String,Pos2)>{
        let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(600.,600.))),events,..Default::default()},|ui|show(ui,app));
        out.textures_delta.clear();
        out.shapes.into_iter().filter_map(|s|match s.shape{
            egui::Shape::Text(text)=>Some((text.galley.job.text.clone(),text.pos)),_=>None
        }).collect()
    }
    fn click(ctx:&Context,app:&mut RAyugramApp,button:PointerButton,pos:Pos2){
        for pressed in [true,false]{
            frame(ctx,app,vec![Event::PointerMoved(pos),Event::PointerButton{pos,pressed,button,modifiers:Modifiers::NONE}]);
        }
        for _ in 0..4{frame(ctx,app,vec![]);}
    }
    fn key(key:Key)->Event{
        Event::Key{key,pressed:true,physical_key:None,repeat:false,modifiers:Modifiers::NONE}
    }
    #[test]
    fn confirmation_controls_require_primary_click_and_cancel_writes_nothing(){
        let ctx=Context::default();
        let mut app=fixture(&ctx);
        let (worker,mut rx)=TelegramHandle::capture();
        app.worker=Some(worker);
        open(&mut app,42,&[8]);
        for _ in 0..4{frame(&ctx,&mut app,vec![]);}
        let labels=frame(&ctx,&mut app,vec![]);
        let at=|text:&str|labels.iter().find(|(label,_)|label.contains(text)).unwrap_or_else(||panic!("{text} {labels:?}")).1+vec2(7.,8.);
        assert!(app.delete_candidate.as_ref().unwrap().revoke);
        click(&ctx,&mut app,PointerButton::Secondary,at("Также удалить"));
        assert!(app.delete_candidate.as_ref().unwrap().revoke);
        click(&ctx,&mut app,PointerButton::Primary,at("Также удалить"));
        assert!(!app.delete_candidate.as_ref().unwrap().revoke);
        let after=frame(&ctx,&mut app,vec![]);
        let remember=after.iter().find(|(s,_)|s.contains("Запомнить")).unwrap().1+vec2(7.,8.);
        click(&ctx,&mut app,PointerButton::Primary,remember);
        assert!(app.delete_candidate.as_ref().unwrap().remember);
        frame(&ctx,&mut app,vec![key(Key::Escape)]);
        assert!(app.delete_candidate.is_none());
        assert!(rx.try_recv().is_err());
        assert!(!app.settings.delete_only_for_me);
        assert!(app.message(42,8).is_some());
    }
    #[test]
    fn stale_missing_pending_or_expired_selection_cannot_dispatch(){
        let ctx=Context::default();
        let mut app=fixture(&ctx);
        let (worker,mut rx)=TelegramHandle::capture();
        app.worker=Some(worker);
        for wrong in [vec![],vec![-1],vec![8,8],vec![7,9]]{
            open(&mut app,42,&wrong);
            assert!(app.delete_candidate.is_none());
        }
        open(&mut app,42,&[8]);
        let stale=app.delete_candidate.take().unwrap();
        app.auth_generation+=1;
        submit(&ctx,&mut app,stale);
        open(&mut app,42,&[8]);
        let stale=app.delete_candidate.take().unwrap();
        app.histories.get_mut(&42).unwrap().messages[0].timestamp=1;
        submit(&ctx,&mut app,stale);
        app.pending_message_actions.insert((42,8));
        open(&mut app,42,&[8]);
        assert!(app.delete_candidate.is_none());
        assert!(rx.try_recv().is_err());
    }
    #[test]
    fn confirmed_set_is_exact_and_remember_only_applies_on_submit(){
        let ctx=Context::default();
        let mut app=fixture(&ctx);
        let (worker,mut rx)=TelegramHandle::capture();
        app.worker=Some(worker);
        selection::toggle(&ctx,42,&[7,8]);
        open(&mut app,42,&[8,7]);
        let d=app.delete_candidate.as_mut().unwrap();
        assert_eq!(d.plan.revocable,[8]);
        d.remember=true;
        d.revoke=false;
        for _ in 0..4{frame(&ctx,&mut app,vec![]);}
        frame(&ctx,&mut app,vec![key(Key::Enter)]);
        assert!(app.delete_candidate.is_none());
        assert!(selection::ids(&ctx,42).is_empty());
        assert!(app.settings.delete_only_for_me);
        assert!(app.settings_save_after.is_some());
        let Command::DeleteMessages(r)=rx.try_recv().unwrap()else{panic!("unexpected action");};
        assert_eq!((r.account,r.generation,r.plan.chat,r.revoke),(15,20,42,false));
        assert_eq!(r.plan.ids,[7,8]);
        assert!(app.pending_message_actions.contains(&(42,8)));
        assert!(rx.try_recv().is_err());
    }
}

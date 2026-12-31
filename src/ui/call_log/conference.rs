//! SessionNavigation::resolveConferenceCall and Calls::Group::ConferenceCallJoinConfirm.
//! Resolving a card only looks up the current room. Joining is a separate action.
use super::*;
use crate::telegram::settings_security::labels::{counted,tr};
use grammers_tl_types::{enums::InputGroupCall,types::{GroupCall,InputGroupCallInviteMessage,InputGroupCallSlug}};

pub(super) struct Pending {
    pub request:u64,
    owner:i64,
    message:Option<(i64,i32,i64)>,
    input:InputGroupCall,
}

#[derive(Clone)]
pub(super) struct Existing {
    pub call:Box<GroupCall>,
    pub input:InputGroupCall,
}
impl Existing {
    pub fn target(&self,users:Vec<(i64,bool)>)->Target{
        Target::Rejoin{call:self.call.clone(),input:self.input.clone(),users}
    }
}

pub(super) struct Join{
    room:Existing,
    inviter:Option<String>,
    participants:Vec<Peer>,
}

pub(in crate::ui) fn resolve_message(app:&mut RAyugramApp,chat:i64,id:i32,conference:i64) {
    if id<=0 || chat<=0 || conference==0{return;}
    lookup(app,InputGroupCallInviteMessage{msg_id:id}.into(),Some((chat,id,conference)));
}

pub(in crate::ui) fn resolve_slug(app:&mut RAyugramApp,slug:String) {
    if slug.is_empty(){return;}
    lookup(app,InputGroupCallSlug{slug}.into(),None);
}

fn lookup(app:&mut RAyugramApp,input:InputGroupCall,message:Option<(i64,i32,i64)>){
    if app.calls.activate_current(){return;}
    let request=submit(app,Action::Resolve(input.clone()));
    app.call_dialog.resolving=Some(Pending{request,owner:app.account.id,message,input});
}

pub(super) fn resolved(app:&mut RAyugramApp,result:Result<Outcome,String>){
    let Some(pending)=app.call_dialog.resolving.take() else{return;};
    if app.calls.active() || pending.owner!=app.account.id{return;}
    let mut inviter=None;
    let mut prioritize=Vec::new();
    if let Some((chat,id,expected))=pending.message{
        if app.selected_chat!=Some(chat){return;}
        let Some(message)=app.message(chat,id).filter(|m|!m.local_deleted) else{return;};
        let Some(data)=message.call.as_ref().filter(|c|c.conference_id==Some(expected)) else{return;};
        if !message.outgoing{
            prioritize.push(chat);
            inviter=app.chats.iter().chain(&app.archived_chats).find(|p|p.id==chat)
                .map(|p|p.title.split_whitespace().next().unwrap_or("").to_owned());
        }
        for &id in &data.other_participants{
            if id>0 && id!=app.account.id && !prioritize.contains(&id){prioritize.push(id);}
        }
    }
    let (call,participants)=match result{
        Ok(Outcome::Resolved{call,participants})=>(call,participants),
        Err(_) if pending.message.is_some()=>(None,Vec::new()),
        Err(e)=>{app.status_notice=Some((e,Instant::now()));return;}
        _=>return,
    };
    if let (Some(c),Some((_,_,id)))=(&call,pending.message) && c.id!=id{return;}
    let room=call.map(|call|Existing{call,input:pending.input});
    if pending.message.is_some() && (room.is_none() || participants.is_empty()){
        super::super::directory::refresh_contacts(app);
        let request=app.next_request_id();
        app.send(Command::CachedUsers{request_id:request,users:prioritize});
        app.call_dialog.picker=Some(contacts::Picker::restart(room,request));
    }else if let Some(room)=room{
        app.call_dialog.joining=Some(Join{room,inviter,participants});
    }else{
        app.status_notice=Some((tr("lng_confcall_link_inactive","Эта ссылка на звонок больше не действует.").into(),Instant::now()));
    }
}

fn joined(names:&[String],count:usize)->String{
    let text=match names.len(){
        0=>return String::new(),
        1=>tr("lng_confcall_already_joined_one","{user} уже в звонке.").into(),
        2=>tr("lng_confcall_already_joined_two","{user} и {other} уже в звонке.").into(),
        3=>tr("lng_confcall_already_joined_three","{user}, {other} и {third} уже в звонке.").into(),
        _=>counted("lng_confcall_already_joined_many",count.max(names.len())-2,
            ["{user}, {other} и ещё {count} человек уже в звонке.","{user}, {other} и ещё {count} человека уже в звонке.","{user}, {other} и ещё {count} человек уже в звонке."])
    };
    ["{user}","{other}","{third}"].into_iter().zip(names).fold(text.replace("**",""),|s,(k,v)|s.replace(k,v))
}

fn centered(ui:&egui::Ui,text:String,width:f32)->std::sync::Arc<egui::Galley>{
    let mut job=egui::text::LayoutJob::simple(text,FontId::proportional(13.),color("windowFg"),width-48.);
    job.halign=egui::Align::Center;
    job.wrap.max_rows=4;
    ui.painter().layout_job(job)
}
fn logo(ui:&egui::Ui,r:Rect){
    let center=r.center_top()+vec2(0.,64.);
    ui.painter().circle_filled(center,32.,color("windowBgActive"));
    paint_icon(ui.painter(),&mask!(ui,"calls/group_call_logo"),Rect::from_center_size(center,Vec2::splat(48.)),color("windowFgActive"));
}

pub(super) fn inactive(ui:&egui::Ui,r:Rect)->f32{
    let text=centered(ui,tr("lng_confcall_inactive_about","Этот звонок больше не активен.\nВы можете начать новый.").into(),r.width());
    let h=143.+text.size().y+20.;
    let x=r.center().x;
    logo(ui,r);
    ui.painter().text(pos2(x,r.top()+117.),Align2::CENTER_CENTER,tr("lng_confcall_inactive_title","Начать групповой звонок"),semibold(16.),color("boxTitleFg"));
    ui.painter().galley(pos2(x,r.top()+143.),text,color("windowFg"));
    ui.painter().rect_filled(Rect::from_min_size(r.min+vec2(0.,h-8.),vec2(r.width(),8.)),0.,color("boxDividerBg"));
    h
}

impl Join{
    pub(super) fn show(&self,root:&egui::Ui,app:&mut RAyugramApp)->bool{
        let mut close=false;
        let modal=join::dialog(root,"join-conference").show(root.ctx(),|ui|{
            let width=364f32.min(root.max_rect().width()-20.);
            let count=self.room.call.participants_count.max(0) as usize;
            let names=self.participants.iter().map(|p|match p{
                Peer::User(user) if !app.ayu.streamer_mode=>user.first_name().unwrap_or_default().to_owned(),
                p=>calls::name(p,app.ayu.streamer_mode)
            }).collect::<Vec<_>>();
            let intro=if let Some(inviter)=&self.inviter{
                tr("lng_confcall_join_text_inviter","{user} приглашает Вас присоединиться к звонку в Telegram.").replace("{user}",app.display_text(inviter))
            }else{tr("lng_confcall_join_text","Вас приглашают присоединиться к звонку в Telegram.").to_owned()};
            let intro=centered(ui,intro,width);
            let people=(!names.is_empty()).then(||centered(ui,joined(&names,count),width));
            let top=143.+intro.size().y;
            let height=top+people.as_ref().map_or(0.,|p|69.+p.size().y)+90.;
            let (r,_)=ui.allocate_exact_size(vec2(width,height),Sense::hover());
            let fg=color("windowFg");
            let x=r.center().x;
            logo(ui,r);
            let close_btn=Rect::from_center_size(r.right_top()+vec2(-24.,24.),Vec2::splat(40.));
            let xhit=ui.interact(close_btn,ui.scope_id().with("close-join"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            paint_icon(ui.painter(),&app.assets.menu[&assets::MenuIcon::Close],Rect::from_center_size(close_btn.center(),Vec2::splat(24.)),color(if xhit.hovered(){"windowFg"}else{"windowSubTextFg"}));
            close|=xhit.clicked();
            ui.painter().text(pos2(x,r.top()+117.),Align2::CENTER_CENTER,tr("lng_confcall_join_title","Групповой звонок"),semibold(16.),color("boxTitleFg"));
            ui.painter().galley(pos2(x,r.top()+143.),intro,fg);
            if let Some(text)=people{
                let y=r.top()+top;
                ui.painter().hline(r.left()+24.0..=r.right()-24.,y+8.,(1.,color("boxDividerBg")));
                let n=names.len().min(5);
                for index in (0..n).rev(){
                    let pos=pos2(x+(index as f32-(n-1)as f32/2.)*20.,y+35.);
                    ui.painter().circle_filled(pos,20.,color("boxBg"));
                    if let Some(id)=self.participants[index].id().bot_api_dialog_id(){
                        avatar(ui,app,pos,id,&names[index],36.);
                    }
                }
                ui.painter().galley(pos2(x,y+69.),text,fg);
            }
            let button=Rect::from_min_size(r.left_bottom()+vec2(24.,-66.),vec2(r.width()-48.,42.));
            let response=ui.interact(button,ui.scope_id().with("join"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            ui.painter().rect_filled(button,6.,color(if response.hovered(){"activeButtonBgOver"}else{"activeButtonBg"}));
            ui.painter().text(button.center(),Align2::CENTER_CENTER,tr("lng_confcall_join_button","Присоединиться к звонку"),semibold(13.),color("activeButtonFg"));
            if response.clicked(){
                if count>=limit(app){
                    app.status_notice=Some((tr("lng_confcall_participants_limit","В этом звонке уже максимальное количество участников.").to_owned(),Instant::now()));
                }else{
                    calls::start(app,self.room.target(Vec::new()));
                    close=true;
                }
            }
        });
        close||modal.should_close()
    }
}

#[cfg(test)]
mod tests{
    use super::*;

    fn room(id:i64)->Box<GroupCall>{
        use grammers_tl_types::{Serializable,Deserializable};
        let mut bytes=Vec::new();
        let mut put=|data:&[u8]|bytes.extend_from_slice(data);
        (1u32<<14).serialize(&mut put); // conference
        id.serialize(&mut put);
        9i64.serialize(&mut put);
        0i32.serialize(&mut put);
        5i32.serialize(&mut put);
        1i32.serialize(&mut put);
        Box::new(GroupCall::from_bytes(&bytes).unwrap())
    }

    #[test]
    fn conference_links_are_scoped_to_the_current_account_and_dont_dial() {
        let ctx=egui::Context::default();
        let mut app=RAyugramApp::isolated(&ctx);
        app.account.id=1;
        let (handle,mut rx)=crate::telegram::TelegramHandle::capture();
        app.worker=Some(handle);
        let mut next=|raw:&str,app:&mut RAyugramApp|{
            crate::ui::protocol::open_protocol(app,raw);
            let Command::CallLogAction{request_id,action:Action::Resolve(InputGroupCall::Slug(link))}=rx.try_recv().unwrap() else{panic!()};
            assert_eq!(link.slug,"test-a_B");
            request_id
        };
        let a=next("tg://call?slug=test-a_B",&mut app);
        let b=next("tg://call?slug=test-a_B",&mut app);
        let done=||Ok(Outcome::Resolved{call:Some(room(83)),participants:vec![]});
        receive(&mut app,a,done());
        assert!(app.call_dialog.joining.is_none());
        app.account.id=2;
        receive(&mut app,b,done());
        assert!(app.call_dialog.joining.is_none());
        let c=next("tg://call?slug=test-a_B",&mut app);
        receive(&mut app,c,done());
        assert!(app.call_dialog.joining.is_some()&&!app.calls.active());
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn conference_cards_discard_stale_replies_and_preselect_no_one(){
        use grammers_tl_types::types::{MessageActionConferenceCall,PeerUser};
        let ctx=egui::Context::default();
        let mut app=RAyugramApp::isolated(&ctx);
        app.account.id=1;
        let (handle,mut rx)=crate::telegram::TelegramHandle::capture();
        app.worker=Some(handle);
        app.chats.push(chats::tests::private_chat(42));
        app.selected_chat=Some(42);
        let mut msg=chats::tests::text_message(9);
        msg.outgoing=false;
        msg.call=crate::telegram::call_log::Call::from_action(&MessageActionConferenceCall{
            active:true,missed:false,video:false,duration:None,call_id:83,
            other_participants:Some([1,42,73,73].map(|user_id|PeerUser{user_id}.into()).to_vec())
        }.into()).map(Box::new);
        let h=app.histories.entry(42).or_default();
        h.initialized=true;
        h.messages.push_back(msg);
        let mut next=|app:&mut RAyugramApp|{
            resolve_message(app,42,9,83);
            let Command::CallLogAction{request_id,action:Action::Resolve(InputGroupCall::InviteMessage(input))}=rx.try_recv().unwrap() else{panic!()};
            assert_eq!(input.msg_id,9);
            request_id
        };
        let a=next(&mut app);
        app.selected_chat=None;
        receive(&mut app,a,Err("inactive".into()));
        assert!(app.call_dialog.picker.is_none());
        app.selected_chat=Some(42);
        let b=next(&mut app);
        receive(&mut app,b,Ok(Outcome::Resolved{call:Some(room(21)),participants:vec![]}));
        assert!(app.call_dialog.picker.is_none());
        let c=next(&mut app);
        receive(&mut app,c,Ok(Outcome::Resolved{call:None,participants:vec![]}));
        let picker=app.call_dialog.picker.as_ref().unwrap();
        let mut prioritized=false;
        while let Ok(cmd)=rx.try_recv(){
            match cmd{
                Command::CachedUsers{request_id,users}=>{
                    assert_eq!(Some(request_id),picker.priority_request);
                    assert_eq!(users,[42,73]);
                    prioritized=true;
                }
                Command::Call(_)=>panic!("joining requires confirmation"),
                _=>{}
            }
        }
        assert!(prioritized && !app.calls.active());
    }

    #[test]
    fn participants_count_uses_server_total_when_page_is_partial(){
        assert_eq!(joined(&[],0),"");
        let names=["A","B","C","D"].map(String::from);
        assert_eq!(joined(&names[..1],1),"A уже в звонке.");
        assert_eq!(joined(&names,15),"A, B и ещё 13 человек уже в звонке.");
    }
}

//! One send-menu path for the composer and the Shortcuts dialog. The
//! calendar is shared with the forwarding and sticker compose controls.
use crate::{app::{RAyugramApp as App,ComposeMode}, ui::{forwarding::{self,schedule,Options},history_menu}};
use eframe::egui;

#[derive(PartialEq,Debug,Clone,Copy,Hash,Eq)]
pub(crate) struct Target {
    account:i64,
    generation:u64,
    pub chat:i64,
    pub topic:Option<i32>,
    direct:Option<i64>,
    pub edit:Option<i32>,
    scheduled:bool,
}
impl Target {
    pub(super) fn new(app:&App,chat:i64)->Self{
        Self{account:app.account.id,generation:app.auth_generation,chat,scheduled:app.scheduled.active(chat),
            topic:app.composer_topic(chat),
            direct:app.direct_topics.selected.filter(|_|app.direct_topics.chat==Some(chat)),
            edit:app.compose_message.as_ref().and_then(|(id,m,mode)|(*id==chat&&*mode==ComposeMode::Edit).then_some(m.id))}
    }
    pub(super) fn current(self,app:&App)->bool {
        (app.selected_chat==Some(self.chat)||app.discussion(self.chat).is_some())&&Self::new(app,self.chat)==self
    }
    pub(super) fn can_send(self,app:&App)->bool{
        !app.chat_search_active && !app.sending.contains(&self.chat) && !app.voice.has_draft() &&
        app.forum_writable(self.chat) && self.current(app)
        && app.discussion(self.chat).and_then(|t|t.chat()).into_iter().chain(&app.chats).chain(&app.archived_chats)
            .find(|c|c.id==self.chat).is_some_and(|c|app.can_publish(c))
    }
}

enum Stage { Calendar(schedule::When), Ready(Options) }
pub(crate) struct Pending{
    target:Target,
    text:String,
    reply:Option<i32>,
    forward:bool,
    stage:Stage,
}
fn reply(app:&App,id:i64)->Option<i32>{
    app.compose_message.as_ref().and_then(|(c,m,mode)|(*c==id&&*mode==ComposeMode::Reply).then_some(m.id))
}
impl Pending{
    fn valid(&self,app:&App)->bool{
        let id=self.target.chat;
        self.target.edit.is_none()&&self.target.can_send(app)
            && app.composer_draft(id)==self.text && reply(app,id)==self.reply
            && (!app.scheduled.active(id)&&forwarding::has_draft(app,id))==self.forward
    }
}
pub(super) fn start(app:&mut App,chat:i64,draft:&str,entry:schedule::Entry)->bool{
    let target=Target::new(app,chat);
    let forward=!app.scheduled.active(chat)&&forwarding::has_draft(app,chat);
    if (draft.trim().is_empty()&&!forward)||target.edit.is_some()||!target.can_send(app)||app.pending_schedule.is_some(){return false;}
    let stage=match entry{
        schedule::Entry::When if schedule::choices(app,&[chat]).iter().any(|(c,_)|*c==schedule::Choice::When)
            => Stage::Calendar(schedule::When::new(app,&[chat])),
        schedule::Entry::Send(options)=>Stage::Ready(options),
        _=>return false,
    };
    app.pending_schedule=Some(Pending{target,reply:reply(app,chat),text:draft.to_owned(),forward,stage});
    app.context.request_repaint();
    true
}
pub(in crate::ui) fn shortcut(app:&mut App,chat:i64)->bool{
    let draft=app.composer_draft(chat).to_owned();
    start(app,chat,&draft,schedule::Entry::When)
}

pub(super) fn menu(ui:&egui::Ui,app:&mut App,chat:i64,draft:&str,response:&egui::Response){
    if !response.secondary_clicked()&&!response.context_menu_opened(){return;}
    let ids=[chat];
    if schedule::choices(app,&ids).is_empty(){return;}
    let width=schedule::standalone_width(ui,app,&ids);
    egui::Popup::context_menu(response).width(width).frame(history_menu::history_popup_frame())
        .style(history_menu::menu_style).show(|ui|{
            ui.set_width(width);
            ui.spacing_mut().item_spacing=egui::Vec2::ZERO;
            let entry=schedule::actions(ui,app,&ids);
            if !matches!(entry,schedule::Entry::None){start(app,chat,draft,entry);}
        });
}
pub(super) fn dialog(root:&egui::Ui,app:&mut App){
    let Some(mut pending)=app.pending_schedule.take() else{return;};
    if !pending.valid(app){return;}
    let chat=pending.target.chat;
    let result=match &mut pending.stage{
        Stage::Calendar(when)=>when.show(root,app),
        Stage::Ready(options)=>schedule::Decision::Send(*options),
    };
    match result{
        schedule::Decision::Stay=>app.pending_schedule=Some(pending),
        schedule::Decision::Cancel=>root.memory_mut(|m|m.request_focus(super::compose_field_id(chat))),
        schedule::Decision::Send(options)=>{
            if options.schedule.is_some()&&!schedule::choices(app,&[chat]).iter().any(|(c,_)|*c==schedule::Choice::When){return;}
            if app.scheduled.active(chat){
                super::scheduled::send_text(app,chat,pending.text,options);
            }else if pending.forward{
                app.set_composer_draft(chat,String::new());
                forwarding::send_with_options(app,chat,pending.text,options);
            }else{
                app.send_draft_text(chat,pending.text,options.silent,options.schedule,options.repeat);
            }
        }
    }
}

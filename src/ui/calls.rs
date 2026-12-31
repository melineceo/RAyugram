use std::time::{Instant,Duration};
use eframe::egui;
pub(super) mod join;
pub(crate) mod live;
mod panel;
mod sound;
mod video;
use grammers_client::peer::Peer;

use crate::{
    app::RAyugramApp,
    telegram::{Command,calls::{Action,Attempt,Control,Event,Kind,Stage,Target,View}},
};

#[derive(Default)]
pub struct State {
    view:Option<View>,
    choose:Option<join::Choice>,
    focus:bool,
    pending:bool,
    closed_at:Option<Instant>,
    notice:Option<(String,Instant)>,
    panel:panel::Panel,
    sound:sound::Sound,
}

impl State {
    pub(super) fn activate_current(&mut self)->bool{
        let active=self.active();
        if active{self.focus=true;}
        active
    }
    pub fn active(&self)->bool {
        self.pending || self.view.as_ref().is_some_and(|v| !v.stage.finished())
    }
}

pub(super) fn name(peer:&Peer,hidden:bool)->String{
    if hidden {return "…".to_owned();}
    match peer {
        Peer::User(user) if user.deleted()=>"Удалённый аккаунт".into(),
        Peer::User(user)=>user.full_name(),
        p=>p.name().unwrap_or_default().to_owned(),
    }
}

pub fn start(app:&mut RAyugramApp,target:Target){
    if app.calls.activate_current(){return;}
    app.calls=State{pending:true,..Default::default()};
    if let Target::User{id,video}=target{
        let title=app.chats.iter().chain(&app.archived_chats).find(|c|c.id==id).map(|c|c.title.clone())
            .or_else(||app.call_log.page.peers.get(&id).map(|p|name(p,app.ayu.streamer_mode)))
            .unwrap_or_default();
        let mut view=View::preview(id,title);
        dial(app,&mut view,video);
        app.calls.focus=true;
        app.calls.view=Some(view);
    }else{
        app.send(Command::Call(Action::Start(target,app.settings.audio.clone(),Attempt::new(true,false))));
    }
}

fn dial(app:&mut RAyugramApp,view:&mut View,video:bool){
    view.request(video);
    app.calls.pending=true;
    app.calls.closed_at=None;
    app.calls.sound.update(None,view,app.settings.audio.call_devices().output);
    let target=Target::User{id:view.peer_id,video};
    app.send(Command::Call(Action::Start(target,app.settings.audio.clone(),view.attempt.clone())));
}

pub fn can_call(app:&RAyugramApp,chat:&crate::model::Chat)->bool{
    chat.kind==crate::model::ChatKind::Private && !chat.bot && chat.id!=app.account.id
        && chat.id>0 && chat.id%1000!=0 && !chat.title.is_empty()
}

pub fn preview(app:&mut RAyugramApp,id:i64,title:String){
    if app.calls.activate_current(){return;}
    if app.peer_info.chat==Some(id) && app.peer_info.result.as_ref().is_some_and(|r|r.as_ref().is_ok_and(|p|p.calls_private)){
        app.status_notice=Some((crate::telegram::settings_security::labels::tr("lng_call_error_not_available","Не удалось позвонить пользователю {user} из-за его настроек конфиденциальности.").replace("{user}",app.display_text(&title)),Instant::now()));
        return;
    }
    let title=app.display_text(&title).to_owned();
    app.calls=State{view:Some(View::preview(id,title)),focus:true,..Default::default()};
}

pub fn phone_button(app:&mut RAyugramApp,chat:&crate::model::Chat,button:egui::Response) {
    if button.clicked(){preview(app,chat.id,chat.title.clone());}
    if let Some(video)=phone_menu(&button){start(app,Target::User{id:chat.id,video});}
}

// HistoryView::TopBarWidget::showCallMenu gives explicit confirmation only
// to a chosen menu item. A regular button click is always a preview.
fn phone_menu(button:&egui::Response)->Option<bool>{
    use crate::{ui::{chats,history_menu,theme::color},telegram::settings_security::labels::tr};
    let mut start_video=None;
    egui::Popup::menu(button)
        .open_memory(button.secondary_clicked().then_some(egui::SetOpenCommand::Toggle))
        .anchor(button.rect.right_top()+egui::vec2(15.,45.))
        .align(egui::RectAlign::BOTTOM_END).width(156.)
        .style(history_menu::menu_style).frame(history_menu::history_popup_frame())
        .show(|ui|{
            ui.set_width(156.);
            ui.spacing_mut().item_spacing=egui::Vec2::ZERO;
            for (label,video) in [(tr("lng_profile_action_short_call","Звонок"),false),(tr("lng_call_start_video","Вкл. видео"),true)]{
                if chats::menu_row(ui,None,label,color("windowFg")).clicked(){
                    start_video=Some(video);
                    ui.close();
                }
            }
        });
    start_video
}

pub fn group(app:&mut RAyugramApp,id:i64,broadcast:bool,create:bool,schedule:bool){
    if app.calls.activate_current() { return; }
    let expected = app.channel_tools.live.call_id(id);
    if (schedule && !create) || (create && expected.is_some()) {
        app.status_notice = Some(("В этом чате уже есть видеочат".into(), Instant::now()));
        return;
    }
    let target = Target::Group { id, broadcast, create, expected, join_as:None, title:None, schedule:None };
    if schedule {
        // ChooseJoinAsProcess::CreateScheduled opens the time picker before
        // requesting possible identities. Cancelling sends no call command.
        app.calls.choose = Some(join::Choice::schedule(target));
    } else {
        start(app, target);
    }
}

pub fn show(root:&mut egui::Ui,app:&mut RAyugramApp){
    if let Some(mut choice)=app.calls.choose.take(){
        // Match the content area used by the main chat, below the custom title bar.
        let body=root.new_child(egui::UiBuilder::new().max_rect(root.available_rect_before_wrap()));
        match choice.show(&body,app) {
            join::Decision::Keep=>app.calls.choose=Some(choice),
            join::Decision::Start(target)=>start(app,target),
            join::Decision::Cancel=>(),
        }
    }
    if let Some(mut view)=app.calls.view.take(){
        let mut panel=std::mem::take(&mut app.calls.panel);
        let show=panel.show(root,app,&mut view);
        if show {
            app.calls.panel=panel;
            app.calls.view=Some(view);
        }
    }
}

pub(super) fn bar(ui:&mut egui::Ui,app:&mut RAyugramApp){
    panel::bar(ui,app);
}

pub(crate) fn lock(app:&mut RAyugramApp) {
    app.calls.choose=None;
    if let Some(view)=&app.calls.view {
        if view.sharing {control(app,Control::Share(None));}
        if view.camera {control(app,Control::Camera(false));}
        if !view.muted && !view.stage.finished() {control(app,Control::Muted(true));}
    }
}

pub fn control(app:&RAyugramApp,value:Control) {
    if let Some(v)=&app.calls.view {
        app.send(Command::Call(v.change(value)));
    }
}

pub fn receive(app:&mut RAyugramApp,ctx:&egui::Context,event:Event){
    match event {
        Event::Changed(view)=>{
            let changed=app.calls.view.as_ref().is_none_or(|prev|prev.token()!=view.token());
            if changed {
                app.calls=State{focus:true,..Default::default()};
            }
            app.calls.pending=false;
            if view.stage.finished(){
                app.calls.closed_at=Some(Instant::now());
                if let Some(error)=&view.error{
                    app.status_notice=Some((error.clone(),Instant::now()));
                }
            }
            app.calls.sound.update(app.calls.view.as_ref(),&view,app.settings.audio.call_devices().output);
            app.calls.view=Some(view);
        }
        Event::Choose{target,peers,default}=>{
            app.calls.pending=false;
            app.calls.choose=Some(join::Choice::new(target,peers,default));
        }
        Event::Invitees{token,request,result}=>{
            if app.calls.view.as_ref().is_some_and(|v|v.token()==token){
                app.calls.panel.invite_page(request,result);
            }
        }
        Event::Invited{token,names}=>{
            use crate::telegram::settings_security::labels::{tr,counted};
            if app.calls.view.as_ref().is_some_and(|v|v.token()==token){
                let notice=if let [one]=names.as_slice(){
                    tr("lng_group_call_invite_done_user","Вы пригласили {user} в видеочат.").replace("{user}",app.display_text(one))
                }else{
                    counted("lng_group_call_invite_done_many",names.len(),["Вы пригласили {count} участника в видеочат.","Вы пригласили {count} участников в видеочат.","Вы пригласили {count} участников в видеочат."]).replace("**","")
                };
                app.calls.notice=Some((notice,Instant::now()));
            }
        }
        Event::Sent(token)=>{
            if app.calls.view.as_ref().is_some_and(|v|v.token()==token){app.calls.panel.message_result(true);}
        }
        Event::Link(link)=>{
            ctx.copy_text(link);
            app.calls.notice=Some(("Ссылка скопирована".into(),Instant::now()));
        }
        Event::Error(err)=>{
            if app.calls.pending && app.calls.view.as_ref().is_some_and(|v|v.stage==Stage::Requesting){
                app.calls=State::default();
            }
            app.calls.panel.message_result(false);
            app.calls.pending=false;
            app.status_notice=Some((err.clone(),Instant::now()));
            app.calls.notice=Some((err,Instant::now()));
        }
    }
    ctx.request_repaint();
}

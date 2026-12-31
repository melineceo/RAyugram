//! Shared recipient picker and per-topic compose drafts. The only path to
//! Telegram is an explicit send action or Desktop's ForwardToSelf shortcut.
use crate::{
    app::RAyugramApp as App,
    model::{Chat,ChatKind,Message},
    telegram::{Command,forwarding::{Request,Source},settings_security::labels::tr},
    ui::{appearance,call_log,calls::join,chats,controls,history_menu,multi_select,paint_icon,scroll,
        theme::{color,semibold}},
};
use eframe::egui::{self,Align2,FontId,Rect,Sense,Vec2,vec2};
use std::{collections::HashMap,time::Instant};

mod picker;
mod recipients;
mod threads;
pub(super) mod schedule;
use picker::Picker;
pub(super) use picker::Handoff;

#[derive(Copy,Clone,PartialEq,Eq,Hash)]
struct Destination {
    chat:i64,
    topic:Option<i32>,
    direct:Option<i64>,
}
impl Destination {
    fn active(app:&App,chat:i64)->Self{
        Self{chat,topic:app.composer_topic(chat),
            direct:app.direct_topics.selected.filter(|_|app.direct_topics.chat==Some(chat))}
    }
}
#[derive(Clone)]
struct Audio {
    account:i64,
    generation:u64,
    origin:i64,
    input:grammers_tl_types::types::InputDocument,
}
#[derive(Clone)]
struct Draft{
    sources:Vec<Source>,
    audio:Option<Box<Audio>>,
    names:Vec<String>,
    preview:String,
    captions:bool,
    hide_author:bool,
    hide_caption:bool,
}
#[derive(Default)]
pub(crate) struct State{
    drafts:HashMap<Destination,Draft>,
    picker:Option<Picker>,
    pending:HashMap<u64,Pending>,
}

struct Pending {
    destinations:Vec<i64>,
    action:PendingAction,
}

enum PendingAction{Forward(usize),Link}

impl State{
    pub(crate) fn deleted(&mut self,chat:i64,ids:&std::collections::HashSet<i32>){
        let valid=|d:&Draft|!d.sources.iter().any(|s|s.chat==chat&&ids.contains(&s.message));
        self.drafts.retain(|_,draft|valid(draft));
        if self.picker.as_ref().is_some_and(|p|p.draft().is_some_and(|d|!valid(d)) || p.reply_deleted(chat,ids)){self.picker=None;}
    }
    pub(crate) fn selecting(&self)->bool{self.picker.is_some()}
    pub(crate) fn story_viewer(&self)->bool{self.picker.as_ref().is_some_and(Picker::story_viewer)}
    pub(crate) fn accepts_search(&self,token:u64)->bool{
        self.picker.as_ref().is_some_and(|p|p.search_id==Some(token))
    }
    pub(crate) fn receive_search(&mut self,result:Result<crate::telegram::call_log::Outcome,String>){
        if let Some(p)=&mut self.picker{p.results(result);}
    }
    pub(crate) fn close_picker(&mut self){self.picker=None;}
    pub(crate) fn awaiting_send(&self,token:u64)->bool{self.pending.contains_key(&token)}
    pub(crate) fn awaiting(&self,chat:i64,token:u64)->bool{
        self.picker.as_ref().is_some_and(|p|p.awaiting(chat,token))
    }
    pub(crate) fn forum(&mut self,result:Result<crate::telegram::forum::Response,String>){
        if let Some(p)=&mut self.picker{p.forum(result);}
    }
    pub(crate) fn direct(&mut self,result:crate::telegram::saved::DirectSources){
        if let Some(p)=&mut self.picker{p.direct(result);}
    }
}

fn begin(app:&mut App,sources:Vec<Source>,message:Option<&Message>,name:String){
    if sources.is_empty()||app.account.id<=0||app.ayu.streamer_mode{return;}
    let mut names=Vec::new();
    let mut captions=false;
    for item in &sources{
        let m=message.or_else(||app.message_for_action(item.chat,item.message));
        captions|=m.is_some_and(|m|!m.text.is_empty()&&m.media.is_some());
        let from=m.and_then(|m|m.sender.as_ref())
            .or_else(||app.chats.iter().chain(&app.archived_chats).find(|c|c.id==item.chat).map(|c|&c.title));
        if let Some(from)=from && !names.contains(from){names.push(from.clone());}
    }
    let preview=if sources.len()>1{count_label(sources.len())}else{name};
    let draft=Draft{audio:None,sources,names,preview,captions,hide_author:false,hide_caption:false};
    app.forwarding.picker=Some(Picker::new(draft));
    if app.worker.is_some(){super::directory::refresh_contacts(app);}
}
pub(super) fn reply_in_another(app:&mut App,chat:i64,message:Message,quote:Option<crate::telegram::reply::Quote>){
    if message.local_deleted || !app.allows_copy(chat,&message) || app.ayu.streamer_mode {return;}
    app.forwarding.picker=Some(Picker::reply(chat,message,quote));
    app.close_emoji_panel();
}

pub(super) fn save_profile_item(app:&mut App,item:crate::telegram::forwarding::links::Attachment){
    if !app.forwarding.selecting() && app.account.id>0 && !app.ayu.streamer_mode {
        Picker::save_profile_item(app,item);
    }
}

// A profile track isn't a message. It still uses the forward UI, including
// folder tabs, the per-topic composer and explicit multi-selection.
pub(super) fn forward_track(app:&mut App,origin:i64,input:grammers_tl_types::types::InputDocument,preview:String){
    if app.forwarding.selecting() || app.account.id<=0 || origin==0 || app.ayu.streamer_mode ||
        input.id==0 || input.file_reference.is_empty() {return;}
    let audio=Audio{account:app.account.id,generation:app.auth_generation,origin,input};
    let draft=Draft{audio:Some(Box::new(audio)),sources:vec![],names:vec![],preview,
        captions:false,hide_author:true,hide_caption:false};
    app.forwarding.picker=Some(Picker::new(draft));
    if app.worker.is_some(){super::directory::refresh_contacts(app);}
}

fn music_allowed(app:&App,id:i64)->bool{
    id==app.account.id || app.filter_dialogs.get(&id).is_none_or(|d|{
        if let Some(c)=d.channel_menu{
            (c.joined||c.manage_direct) && !c.attachments.music
        }else{!d.private_attachments.music}
    })
}

pub(super) fn share_profile_item(app:&mut App,item:crate::telegram::forwarding::links::Attachment){
    if app.forwarding.selecting() || app.account.id<=0 || app.ayu.streamer_mode {return;}
    app.forwarding.picker=Some(Picker::profile(app,item));
    if app.worker.is_some(){super::directory::refresh_contacts(app);}
}

// ApiWrap::exportDirectStoryLink uses the public username and the story id.
fn direct_story_url(name:Option<&str>, id:i32)->String{
    name.map(|s|s.trim_start_matches('@')).filter(|s|id>0 && !s.is_empty() &&
        s.bytes().all(|c|c.is_ascii_alphanumeric() || c==b'_')).map_or_else(String::new,|s|format!("https://t.me/{s}/s/{id}"))
}

pub(super) fn share_story(app:&mut App,peer:i64,story:grammers_tl_types::types::InputMediaStory,viewer:bool) {
    if app.forwarding.selecting() || app.account.id<=0 || app.ayu.streamer_mode || story.id<=0 {return;}
    let name=if app.account.id==peer {app.account.username.as_deref()}
        else {app.chats.iter().chain(&app.archived_chats).find(|c|c.id==peer).and_then(|c|c.username.as_deref())};
    let url=direct_story_url(name,story.id);
    app.forwarding.picker=Some(Picker::story(story,url,viewer));
}

pub(super) fn share_link(app:&mut App,url:String){
    if !app.forwarding.selecting() && app.account.id>0 && !app.ayu.streamer_mode && !url.is_empty(){
        app.forwarding.picker=Some(Picker::link(url));
        if app.worker.is_some(){super::directory::refresh_contacts(app);}
    }
}

// MainWidget::handleStartFiles uses the one-recipient variant, including
// Saved Messages. A file selection never hits the quick-forward shortcut.
pub(crate) fn offer_files(app:&mut App,files:Vec<std::path::PathBuf>){
    if files.is_empty()||app.account.id<=0||app.ayu.streamer_mode||app.forwarding.selecting()||app.attachments.active(){return;}
    app.forwarding.picker=Some(Picker::files(files));
    if app.worker.is_some(){super::directory::refresh_contacts(app);}
}

pub(super) fn from_selection(app:&mut App,chat:i64,ids:&[i32]){
    if ids.is_empty()||ids.len()>100||!ids.windows(2).all(|w|w[0]<w[1]){return;}
    let Some(peer)=app.discussion(chat).and_then(|t|t.chat()).or_else(||app.chats.iter().chain(&app.archived_chats).find(|c|c.id==chat))else{return;};
    let mut sources=Vec::with_capacity(ids.len());
    for &id in ids{
        let Some(m)=app.message_for_action(chat,id).filter(|m|app.allows_forward(peer,m))else{return;};
        if ids.len()==1{return from_message(app,chat,&m.clone());}
        sources.push(Source{chat,message:id,media:m.media.as_ref().map(|m|m.id)});
    }
    begin(app,sources,None,count_label(ids.len()));
}

pub(super) fn save_message(app:&mut App,chat:i64,id:i32){
    if app.account.id==chat || app.account.id<=0 || app.passcode.locked() || app.signing_out || app.forwarding.selecting(){return;}
    let Some(m)=app.message_for_action(chat,id).filter(|m|app.allows_copy(chat,m) && !m.local_deleted && !m.is_service && m.id>0) else{return;};
    let source=Source{chat,message:id,media:m.media.as_ref().map(|m|m.id)};
    let draft=Draft{sources:vec![source],audio:None,names:Vec::new(),preview:String::new(),
        captions:!m.text.is_empty(),hide_author:false,hide_caption:false};
    submit(app,&draft,vec![app.account.id],None,Default::default(),Options::default());
}

pub(super) fn from_message(app:&mut App,chat:i64,message:&Message){
    if !app.allows_copy(chat,message)||message.id<=0||message.is_service||message.call.is_some()||message.local_deleted{return;}
    let source=Source{chat,message:message.id,media:message.media.as_ref().map(|m|m.id)};
    let preview=if message.text.trim().is_empty(){
        message.media.as_ref().map(|m|m.file_name.clone().unwrap_or_else(||m.kind.label().into())).unwrap_or_default()
    }else{message.text.split_whitespace().collect::<Vec<_>>().join(" ")};
    begin(app,vec![source],Some(message),preview);
}
pub(super) fn from_downloads(app:&mut App,rows:&[&crate::storage::downloads::Row]){
    if rows.iter().any(|r|r.account!=app.account.id||!r.origin.can_forward){return;}
    let sources=rows.iter().map(|r|Source{chat:r.origin.chat,message:r.origin.message,media:Some(r.origin.media)}).collect();
    if rows.is_empty(){return;}
    begin(app,sources,None,rows[0].name());
    let caption=rows.iter().any(|r|r.origin.caption&&app.message(r.origin.chat,r.origin.message).is_none());
    if let Some(picker)=&mut app.forwarding.picker{
        if let Some(draft)=picker.draft_mut(){draft.captions|=caption;}
    }
}

pub(crate) fn finished(app:&mut App,token:u64,result:Result<(),String>){
    let Some(job)=app.forwarding.pending.remove(&token) else{return;};
    let text=match result{
        Ok(())=>match job.action{
            PendingAction::Link=>tr("lng_share_done","Готово!").into(),
            PendingAction::Forward(n) if job.destinations==[app.account.id]=>if n==1{"Сообщение сохранено в Избранном"}else{"Сообщения сохранены в Избранном"}.into(),
            PendingAction::Forward(n)=>if n==1{"Сообщение переслано"}else{"Сообщения пересланы"}.into(),
        },
        Err(error)=>error,
    };
    app.status_notice=Some((text,Instant::now()));
}

#[derive(Default,Clone,Copy)]
pub(super) struct Options{
    pub(super) silent:Option<bool>,
    pub(super) repeat:Option<i32>,
    pub(super) schedule:Option<i32>,
    pub(super) direct:Option<i64>,
}
fn submit(app:&mut App,draft:&Draft,destinations:Vec<i64>,topic:Option<i32>,
    comment:crate::text::entities::TextWithEntities,options:Options)->bool{
    let direct=options.direct.and_then(|id|destinations.first().and_then(|&chat|app.direct_topics.peer(chat,Some(id))));
    let source_ok = if let Some(a)=draft.audio.as_deref() {
        a.account==app.account.id && a.generation==app.auth_generation && a.input.id!=0 &&
        !a.input.file_reference.is_empty() && draft.sources.is_empty() &&
        destinations.iter().all(|id| music_allowed(app,*id)) &&
        (destinations.len()==1 || (direct.is_none() && topic.is_none()))
    }else{ !draft.sources.is_empty() };
    if options.direct.is_some()!=direct.is_some()||app.worker.is_none() || app.account.id<=0 || destinations.is_empty()||!source_ok
        || app.ayu.streamer_mode || draft.sources.iter().any(|s|
            history_menu::private_content_protected(app,s.chat)||
            app.message_for_action(s.chat,s.message).is_some_and(|m|!app.allows_copy(s.chat,m)||m.local_deleted))
        ||destinations.iter().any(|id|app.sending.contains(id)||
            app.forwarding.pending.values().any(|job|job.destinations.contains(id))||
            app.chats.iter().chain(&app.archived_chats).find(|c|c.id==*id).is_some_and(|c|
            c.community||c.forum!=topic.is_some()||c.direct_messages!=direct.is_some()||
            if c.direct_messages{app.direct_channel_admin(*id)==Some(false)}else{!app.can_publish(c)})){
        app.status_notice=Some(("Сейчас переслать сообщение нельзя.".into(),Instant::now()));
        return false;
    }
    let token=app.next_request_id();
    let ghost=app.ayu.ghost_profile(app.account.id as u64).reduce();
    let silent=options.silent.unwrap_or_else(||ghost.send_without_sound||
        (destinations.len()==1&&app.silent_posts(destinations[0])));
    let schedule=options.schedule.or_else(||ghost.use_scheduled_messages.then(||(chrono::Utc::now().timestamp()+12) as i32));
    let author=match destinations.as_slice(){
        [chat] if has_draft(app,*chat) && direct.is_none()=>super::channel_tools::send_as::author(app,*chat),
        _=>None,
    };
    if let Some(a)=draft.audio.as_deref() {
        use crate::telegram::forwarding::links::{Share,Target,Thread,Attachment};
        let thread=if let Some(peer)=direct{
            Thread::Inbox(peer)
        }else if let Some(id)=topic{Thread::Topic(id)}else{Thread::Chat};
        let targets=destinations.iter().map(|&chat|Target{chat,thread:thread.clone(),
          silent:options.silent.unwrap_or_else(||ghost.send_without_sound||app.silent_posts(chat))}).collect();
        let request=Share{author,account:a.account,generation:a.generation,token,targets,text:comment,
            attachment:Some(Attachment::Music(a.input.clone())),schedule,repeat:options.repeat};
        if let Err(message)=request.validate(){
            app.status_notice=Some((message,Instant::now()));return false;
        }
        app.forwarding.pending.insert(token,Pending{destinations,action:PendingAction::Forward(1)});
        app.send(Command::ShareLink(Box::new(request)));
        app.after_action();
        return true;
    }
    let request=Request{author,
        account:app.account.id,generation:app.auth_generation,token,
        sources:draft.sources.clone(),destinations:destinations.clone(),
        topic,direct,comment,silent,schedule,repeat:options.repeat,hide_author:draft.hide_author,hide_caption:draft.hide_caption,
        timed:None,
    };
    app.forwarding.pending.insert(token,Pending{destinations,action:PendingAction::Forward(draft.sources.len())});
    app.send(Command::ForwardMessages(Box::new(request)));
    app.after_action();
    true
}
pub(super) fn has_draft(app:&App,chat:i64)->bool{
    app.compose_message.as_ref().is_none_or(|(id,_,_)|*id!=chat)
        &&app.forwarding.drafts.contains_key(&Destination::active(app,chat))
}
pub(super) fn cancel(app:&mut App,chat:i64){
    app.forwarding.drafts.remove(&Destination::active(app,chat));
}
pub(super) fn send_draft(app:&mut App,chat:i64,text:String){
    send_with_options(app,chat,text,Options::default());
}
pub(super) fn send_with_options(app:&mut App,chat:i64,text:String,options:Options){
    let topic=app.composer_topic(chat);
    let key=Destination::active(app,chat);
    let Some(draft)=app.forwarding.drafts.get(&key).cloned()else{
        app.set_composer_draft(chat,text);
        return;
    };
    let formatted=app.composer_emoji_preview(chat,&text).unwrap_or_else(||crate::text::composer::parse_outgoing(&text));
    if app.selected_chat==Some(chat)&&has_draft(app,chat)&&app.forum_writable(chat)
        &&submit(app,&draft,vec![chat],topic,formatted,Options{direct:key.direct,..options}){
        app.forwarding.drafts.remove(&key);
    }else{app.set_composer_draft(chat,text);}
}

fn count_label(count:usize)->String{
    let suffix=match (count%100,count%10){(11..=14,_)=>"сообщений",(_,1)=>"сообщение",(_,2..=4)=>"сообщения",_=>"сообщений"};
    format!("{count} {suffix}")
}
pub(super) fn composer(ui:&mut egui::Ui,app:&mut App,chat:i64,cancel:&egui::TextureHandle)->bool{
    let key=Destination::active(app,chat);
    let Some(draft)=app.forwarding.drafts.get_mut(&key) else{return false;};
    let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),49.),Sense::hover());
    let icon=appearance::source_texture(ui,include_bytes!(
        "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/chat/input_forward.png"));
    paint_icon(ui.painter(),&icon,Rect::from_min_size(r.min+vec2(7.,7.),Vec2::splat(40.)),color("windowBgActive"));
    let cancel_rect=Rect::from_min_size(r.right_top()-vec2(49.,0.),Vec2::splat(49.));
    let hit=ui.interact(cancel_rect,ui.scope_id().with("cancel-forward"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    paint_icon(ui.painter(),cancel,Rect::from_center_size(cancel_rect.center(),Vec2::splat(24.)),color(if hit.hovered(){"menuIconFgOver"}else{"menuIconFg"}));
    let name=if draft.hide_author||draft.names.is_empty(){"Пересланное сообщение".into()}else{format!("От {}",draft.names.join(", "))};
    let body=if draft.hide_caption&&draft.captions{"Медиа"}else{&draft.preview};
    for (label,y,font,fg) in [(&*name,16.,semibold(13.),color("windowBgActive")),
        (body,33.,FontId::proportional(13.),color("windowFg"))]{
        appearance::paint_left_elided(ui,r.translate(vec2(0.,y-r.height()/2.)),label,font,fg,r.left()+53.,cancel_rect.left()-6.);
    }
    if draft.audio.is_none(){
    let info=ui.interact(r.with_max_x(cancel_rect.left()),ui.scope_id().with("forward-options"),Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    egui::Popup::menu(&info).frame(history_menu::history_popup_frame()).align(egui::RectAlign::TOP_START)
        .show(|ui|picker::options(ui,draft));
    }
    hit.clicked()||(!egui::Popup::is_any_open(ui.ctx()) && !app.show_settings&& !app.show_menu
        && ui.ctx().memory(|m|m.top_modal_layer().is_none())
        &&ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape)))
}

pub(super) fn timestamp_label(seconds:i32)->String{
    let seconds=seconds.max(0);
    let (h,m,s)=(seconds/3600,seconds/60%60,seconds%60);
    if h>0 {format!("{h}:{m:02}:{s:02}")}else{format!("{m}:{s:02}")}
}

pub(super) fn share_video(app:&mut App,chat:&Chat,m:&Message,seconds:i32)->bool{
    if app.forwarding.selecting()||app.ayu.streamer_mode||app.account.id<=0||seconds<0
        ||!app.allows_forward(chat,m)||m.web_page.is_some(){return false;}
    let Some(media)=m.media.as_ref().filter(|media|
        media.kind==crate::model::MediaKind::Video && !media.round && media.ttl_seconds.is_none())else{return false};
    let draft=Draft{audio:None,sources:vec![Source{chat:chat.id,message:m.id,media:Some(media.id)}],
        names:vec![m.sender.clone().unwrap_or_else(||chat.title.clone())],
        preview:media.kind.label().to_string(),captions:!m.text.is_empty(),hide_author:false,hide_caption:false};
    app.forwarding.picker=Some(Picker::at_time(chat,draft,seconds));
    if app.worker.is_some(){super::directory::refresh_contacts(app);}
    true
}

pub(super) fn show(root:&egui::Ui,app:&mut App){
    if app.media_viewer.as_ref().is_some_and(|v|v.sharing()) || app.forwarding.story_viewer(){return;}
    show_in_viewer(root,app);
}

pub(super) fn show_in_viewer(root:&egui::Ui,app:&mut App){
    let Some(mut picker)=app.forwarding.picker.take()else{return;};
    if !app.ayu.streamer_mode&&!picker.show(root,app){app.forwarding.picker=Some(picker);}
}

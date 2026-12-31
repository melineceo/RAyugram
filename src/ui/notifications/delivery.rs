//! The Telegram update stream is the only source of new-message alerts.
//! A dialog refresh, cached page, history edit, or repeated push must never
//! create an alert. Check privacy, topic visibility and rights again at use.
use super::{egui,Action,App,Category,Command,Content,Duration,HashSet,Hub,Instant,NotificationPreferences as Prefs,Policy,Tone,VecDeque,overlay,popup};
use crate::{
    app::Screen,
    config::NotifyView,
    model::{Chat,Message},
    telegram::{MessageNotification,settings_notifications::reply::{Access,Reply},settings_security::labels::{tr,counted}},
    text::entities::EntityKind,
};
use std::collections::{BTreeMap,HashMap};

mod topics;

const GROUP_DELAY:Duration=Duration::from_secs(1);
const ALERT_DELAY:Duration=Duration::from_millis(500);
const QUEUE_LIMIT:usize=64;
const WINDOW_LIMIT:usize=5;
const PLATFORM_DELAY:Duration=Duration::from_millis(500);
// The same grace period covers late socket events and resolving missing
// notification settings. Telegram's intentional cloud delay is applied later.
const DELIVERY_GRACE:Duration=Duration::from_secs(6);

// The update stream also replays getDifference after startup and network gaps.
// Bound only the alert side of that stream. History, unread counts and PTS
// must still receive every update. Keep the boundary in local time so that
// a clock correction from help.getConfig applies to both operands.
struct LiveWindow(i64);

impl Default for LiveWindow {
    fn default() -> Self { Self(chrono::Utc::now().timestamp()) }
}

impl LiveWindow {
    fn accepts(&self, sent: i64, now: i64) -> bool {
        sent > 0 && sent >= self.0 && now.abs_diff(sent) <= DELIVERY_GRACE.as_secs()
    }
}

#[derive(Clone,Copy,Eq,PartialEq,Hash,Debug)]
pub(crate) struct Target{
    account:i64, generation:u64,
    chat:i64, message:i32,
    forum:Option<i32>, direct:Option<i64>,
    exact:bool,
}

impl Target{
    pub(crate) fn belongs(self,app:&App)->bool{
        app.screen==Screen::Main && !app.accounts.session_ended && !app.passcode.locked()
            && app.account.id==self.account && self.account>0 && app.auth_generation==self.generation
    }
    fn visible(self,app:&App,focused:bool)->bool{
        if !focused || app.selected_chat!=Some(self.chat) || app.show_settings || app.channel_tools.log_open() {
            return false;
        }
        if app.forum.in_topics(self.chat) {
            return app.forum.topic_id(self.chat).is_some_and(|topic| {
                topic == self.forum.unwrap_or(crate::telegram::forum::GENERAL)
            });
        }
        if let Some(sub)=self.direct && app.direct_topics.selected!=Some(sub){return false;}
        true
    }
    pub(crate) fn open(self,app:&mut App){
        if !self.belongs(app){return;}
        app.show_menu=false;
        if app.show_settings{crate::ui::ayu_settings::close_panel(app);}
        if let Some(topic)=self.forum{
            if self.exact{app.open_forum_message(self.chat,topic,self.message);}
            else{app.select_chat(self.chat);app.select_forum_topic(self.chat,topic);}
        }else if let Some(sub)=self.direct{
            app.select_chat(self.chat);
            app.select_direct_topic(self.chat,Some(sub));
        }else if self.exact{
            app.open_search_message(self.chat,self.message);
        }else{
            app.select_chat(self.chat);
        }
    }
    fn read(self,app:&App){
        if let Some(topic)=self.forum{
            app.send(Command::ReadForumTopic{chat:self.chat,topic,message:self.message});
        }else{
            app.mark_chat_read(self.chat);
        }
    }
}

#[derive(Clone)]
pub(super) struct Alert{
    pub(super) target:Target,
    pub(super) chat:i64,
    author:Option<i64>,sender:String,text:String,
    meta:MessageNotification,
    album:Option<i64>,forwards:usize,
    at:i64,
}
struct Waiting{
    alert:Alert,
    after:Instant,
    ring:Option<Instant>,
    expire:Instant,
}

fn flat(s:&str,max:usize)->String{
    let mut s=s.chars().take(max+1).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some((end,_))=s.char_indices().nth(max){s.truncate(end);s.push('…');}
    s
}

fn teaser(peer:i64,message:&Message,chat:Option<&Chat>)->String{
    if message.grouped_id.is_some(){return tr("lng_in_dlg_album","Альбом").to_owned();}
    let label=message.media.as_ref().map(|m|m.kind.label()).unwrap_or_default();
    if message.media.as_ref().is_some_and(|m|m.ttl_seconds.is_some()||m.spoiler){return label.to_owned();}
    let source=&message.formatted;
    let text=if source.text.is_empty(){message.text.as_str()}else{source.text.as_str()};
    let mut visible=if text.is_empty(){
        flat(chat.filter(|c|c.top_message==message.id).map_or(label,|c|c.preview.as_str()),256)
    }else{
        let mut i=0usize;
        let spans=source.entities.iter().filter(|e|e.kind==EntityKind::Spoiler).map(|e|e.range).collect::<Vec<_>>();
        let result=text.chars().take(257).map(|c|{
            let offset=i;
            i+=c.len_utf16();
            if spans.iter().any(|r|r.offset<i && r.offset.saturating_add(r.length)>offset)
                || (matches!(peer,777000|489000) && c.is_numeric()){'•'}else{c}
        }).collect::<String>();
        flat(&result,256)
    };
    if visible.is_empty(){visible=tr("lng_notification_preview","У Вас новое сообщение").to_owned();}
    else if !label.is_empty()&&!visible.starts_with(label){visible=format!("{label}, {visible}");}
    visible
}

fn chat(app:&App,id:i64)->Option<&Chat>{app.chats.iter().chain(&app.archived_chats).find(|c|c.id==id)}
fn allowed(app:&App,chat:&Chat,alert:&Alert)->bool{
    if alert.meta.pinned&&!app.settings.notifications.pinned_messages{return false;}
    if let Some(topic) = alert.target.forum {
        let Some(rule) = app.alerts.traffic.topics.values(chat.id, topic) else { return false };
        if let Some(until) = rule.until {
            return i64::from(until) <= crate::telegram::clock::server_time();
        }
    }
    !app.alert_muted(chat.id,Category::for_chat(chat))
}
fn can_reply(app:&App,chat:&Chat,target:Target)->bool{
    if app.settings.experimental.hide_reply { return false; }
    if chat.broadcast||chat.community||matches!(chat.id,777000|489000){return false;}
    let Some(dialog)=app.filter_dialogs.get(&chat.id)else{return false;};
    if dialog.notification_reply!=Access::Allowed
        && !(dialog.notification_reply==Access::Premium && app.account.premium)
        && !(dialog.notification_reply==Access::Slow && app.alerts.traffic.slow.get(&chat.id)
            .is_some_and(|(until,when)|i64::from(*until)<=chrono::Utc::now().timestamp()&&when.elapsed()<Duration::from_secs(60))){
        return false;
    }
    if chat.id<0 && !dialog.channel_menu.as_ref().is_some_and(|r|r.joined&&!r.attachments.other){return false;}
    if let Some(id)=target.forum&&app.forum.chat==Some(chat.id)
        && app.forum.topics.iter().chain(app.forum.current.iter()).any(|topic|topic.id==id&&topic.closed)
        && !dialog.channel_menu.as_ref().is_some_and(|r|r.manage_topics){return false;}
    !chat.direct_messages||target.direct.is_some()
}
fn tone(app:&App,category:Category,id:i64)->Tone{
    app.filter_dialogs.get(&id).and_then(|d|d.tone)
        .or_else(||app.notifications[category as usize].values.as_ref().map(|v|v.tone)).unwrap_or(Tone::Default)
}

fn content(app:&App,chat:&Chat,alert:&Alert,view:NotifyView,accounts:bool)->Content{
    let show=view!=NotifyView::Hidden;
    let mark=view==NotifyView::Preview;
    let mut title=if show{flat(app.chat_display_title(chat),96)}else{"RAyugram".into()};
    if show && accounts{
        let name=app.account.username.as_deref().unwrap_or(&app.account.name).trim_start_matches('@');
        if !name.is_empty(){title.push_str(" ➜ ");title.push_str(name);}
    }
    let subtitle=if show && chat.id<0 && !chat.broadcast && alert.author!=Some(chat.id){alert.sender.clone()}else{String::new()};
    let body=if !mark{tr("lng_notification_preview","У Вас новое сообщение").to_owned()}
        else if alert.forwards>1{counted("lng_forward_messages",alert.forwards,["{count} пересланное сообщение","{count} пересланных сообщения","{count} пересланных сообщений"])}
        else if alert.forwards==1{format!("➥ {}",alert.text)}
        else{alert.text.clone()};
    Content{title,subtitle,body,mark,reply:mark&&can_reply(app,chat,alert.target),picture:show}
}

#[derive(Default)]
pub(super) struct Traffic{
    live:LiveWindow,
    topics: topics::Topics,
    recent:VecDeque<(i64,i32)>,
    pending:VecDeque<Waiting>,
    custom:VecDeque<popup::Popup>,
    #[cfg(windows)]
    native:VecDeque<(Alert,super::windows::Balloon)>,
    #[cfg(windows)]
    avatars:VecDeque<(i64,image::RgbaImage)>,
    slow:HashMap<i64,(i32,Instant)>,
    sound_time:HashMap<i64,Instant>,
    last_style:Option<(NotifyView,bool)>,
}
impl Traffic{
    fn active(&self)->bool{
        #[cfg(windows)]
        if !self.native.is_empty(){return true;}
        !self.pending.is_empty()||!self.custom.is_empty()
    }
    fn retain(&mut self,keep:impl Fn(&Alert)->bool){
        self.pending.retain(|x|keep(&x.alert));
        self.custom.retain(|x|keep(&x.alert));
        #[cfg(windows)]
        self.native.retain(|(x,_)|keep(x));
    }
    fn reset(&mut self){
        self.pending.clear();
        self.custom.clear();
        #[cfg(windows)]{
            self.avatars.clear();
            self.native.clear();
        }
    }
    fn enqueue(&mut self,alert:Alert,now:Instant,delay:Duration){
        let key=(alert.chat,alert.target.message);
        if self.recent.contains(&key){return;}
        if self.recent.len()>=512{self.recent.pop_front();}
        self.recent.push_back(key);
        let after=now+delay;
        let group=alert.album.is_some()||alert.forwards>0;
        let ring=(!alert.meta.silent).then_some(after);
        // Forwarded messages from one author and items of one album share
        // the wait-for-group timeout, but sound is due at the original time.
        if group && let Some(last)=self.pending.iter_mut().rev().find(|w|w.alert.chat==alert.chat)
            && last.alert.target.forum==alert.target.forum && last.alert.target.direct==alert.target.direct
            && last.alert.at.abs_diff(alert.at)<2
            && (alert.album.is_some()&&alert.album==last.alert.album
                || alert.forwards>0&&last.alert.forwards>0&&alert.author==last.alert.author&&alert.album.is_none()&&last.alert.album.is_none()){
            last.alert.forwards+=alert.forwards;
            last.after=after+GROUP_DELAY;
            last.expire=last.after+DELIVERY_GRACE;
            last.ring=last.ring.or(ring);
            return;
        }
        if self.pending.len()>=QUEUE_LIMIT{self.pending.pop_front();}
        let after=if group{after+GROUP_DELAY}else{after};
        self.pending.push_back(Waiting{alert,after,ring,expire:after+DELIVERY_GRACE});
    }
}

impl Hub{
    pub(crate) fn connected(&mut self){
        self.traffic.live=LiveWindow::default();
        self.traffic.topics.reset();
        self.traffic.pending.clear();
        // Do not discard a reply the user is already typing on reconnect.
        self.traffic.custom.retain(|view|view.editing());
        self.pending=None;
    }
    pub(crate) fn read_through(&mut self,id:i64,max_id:i32){
        self.traffic.retain(|item|item.chat!=id||item.target.message>max_id);
    }
    pub(crate) fn read(&mut self,id:i64){
        self.traffic.retain(|item|item.chat!=id);
    }
    pub(crate) fn deleted(&mut self,chat:Option<i64>,ids:&HashSet<i32>){
        self.traffic.retain(|a|{
            let matches=chat.map_or_else(||grammers_session::types::PeerId::from_bot_api_dialog_id(a.chat)
                .is_some_and(|id|id.kind()!=grammers_session::types::PeerKind::Channel),|id|a.chat==id);
            !matches||!ids.contains(&a.target.message)
        });
    }
    #[cfg(windows)]
    pub(crate) fn avatar(&mut self,chat:i64,raw:&image::RgbaImage){
        let store=&mut self.traffic.avatars;
        store.retain(|(id,_)|*id!=chat);
        if store.len()>=96{store.pop_front();}
        store.push_back((chat,image::imageops::thumbnail(raw,80,80)));
    }
    pub(crate) fn slow(&mut self,id:i64,until:i32){
        self.traffic.slow.insert(id,(until,Instant::now()));
    }
    pub(crate) fn sent(&mut self,id:i64){self.traffic.slow.remove(&id);}
    pub(crate) fn failed_reply(&mut self,data:Reply){
        // Never replace either the local or cloud composer draft.
        let target=Target{account:data.account,generation:data.generation,chat:data.chat,message:data.message,forum:data.forum,direct:data.direct,exact:false};
        if let Some(card)=self.traffic.custom.iter_mut().find(|p|p.alert.target.chat==data.chat&&p.alert.target.message==data.message){
            card.retry(data.text);
        }else{
            let alert=Alert{target,chat:data.chat,sender:String::new(),author:None,text:String::new(),
                meta:MessageNotification{silent:true,pinned:false,mentioned:false},album:None,forwards:0,at:0};
            let mut popup=popup::Popup::new(alert);
            popup.retry(data.text);
            self.traffic.custom.push_front(popup);
        }
    }
}

pub(crate) fn enqueue(app:&mut App,chat_id:i64,peer:Option<&Chat>,msg:&Message,meta:Option<MessageNotification>,active:bool){
    let Some(meta)=meta else{return;};
    if app.account.id<=0 || app.screen!=Screen::Main || chat_id==app.account.id
        || msg.outgoing ||msg.local_deleted||msg.id<=0||app.passcode.locked()||app.ayu.streamer_mode
        || msg.forwarded_from.as_ref().is_some_and(|f|f.imported){return;}
    let Some(sent)=crate::telegram::clock::local_time(msg.timestamp) else{return;};
    if !app.alerts.traffic.live.accepts(sent.timestamp(),chrono::Utc::now().timestamp()){return;}
    let known=peer.or_else(||chat(app,chat_id));
    let forum = msg.forum_topic_id.or_else(|| {
        known.filter(|c| c.forum && !c.direct_messages && !c.community)
            .map(|_| crate::telegram::forum::GENERAL)
    });
    let target=Target{account:app.account.id,generation:app.auth_generation,chat:chat_id,message:msg.id,
        forum,direct:msg.topic_peer_id,exact:meta.mentioned&&chat_id<0};
    if target.visible(app,active&&app.context.input(|i|i.viewport().focused.unwrap_or(i.focused))){return;}
    if forum.is_none() && let Some(c)=known && app.filter_dialogs.contains_key(&chat_id)
        && app.alert_muted(chat_id,Category::for_chat(c)){return;}
    if app.ayu.filters_enabled && known.is_none_or(|c|app.ayu_filters.hidden(&app.ayu,c,&VecDeque::from([msg.clone()])).contains(&msg.id)){return;}
    let alert=Alert{target,chat:chat_id,author:msg.sender_id,sender:flat(msg.sender.as_deref().unwrap_or_default(),96),
        text:teaser(chat_id,msg,known),meta,album:msg.grouped_id,forwards:usize::from(msg.forwarded_from.is_some()),at:msg.timestamp};
    let delay=app.extras.delay(chrono::Utc::now().timestamp_millis(),alert.forwards>0,app.ayu.disable_notifications_delay);
    app.alerts.traffic.enqueue(alert,Instant::now(),delay);
    app.context.request_repaint_after(delay);
}

fn platform(ctx:&egui::Context,prefs:&Prefs)->Policy{
    let key=egui::Id::unique(("notification-policy",prefs.native,prefs.respect_focus));
    if let Some((at,mode))=ctx.data(|d|d.get_temp::<(Instant,Policy)>(key)) && at.elapsed()<PLATFORM_DELAY{return mode;}
    #[cfg(windows)]
    let mode=super::windows::policy(prefs.native,prefs.respect_focus);
    #[cfg(not(windows))]
    let mode=Policy::default();
    ctx.data_mut(|d|d.insert_temp(key,(Instant::now(),mode)));
    mode
}

struct Stack<'a>{
    prefs:&'a Prefs,
    focused:bool,
    accounts:bool,
    policy:Policy,
    screen:Option<egui::Rect>,
    visible:usize,
    offset:f32,
    total:usize,
    now:Instant,
    hovered:bool,
    open:Option<Target>,
    ringing:bool,
}

fn issue(app:&mut App,stack:&mut Stack<'_>,alert:Alert){
    let prefs=stack.prefs;
    if !prefs.desktop{return;}
    let Some(c)=chat(app,alert.chat)else{return;};
    let id=c.id;
    if app.filter_dialogs.get(&id).is_some_and(|d|d.notification_reply==Access::Slow)
        && app.alerts.traffic.slow.get(&id).is_none_or(|(_,t)|t.elapsed()>Duration::from_secs(60)){
        app.send(Command::NotificationSlowMode{account:app.account.id,generation:app.auth_generation,chat:id});
        app.alerts.slow(id,i32::MAX);
    }
    if prefs.view!=NotifyView::Hidden&&app.avatar_for(id).is_none(){app.request_avatar(id);}
    #[cfg(windows)]
    if prefs.native{
        let Some(c)=chat(app,id)else{return;};
        let info=content(app,c,&alert,prefs.view,stack.accounts);
        let photo=app.alerts.traffic.avatars.iter().find(|(k,_)|*k==id).map(|(_,image)|image);
        match super::windows::show(&app.context,&app.shell_links,&info,photo){
            Ok(Some(view))=>{
                let balloons=&mut app.alerts.traffic.native;
                if balloons.len()>=QUEUE_LIMIT{balloons.pop_front();}
                balloons.push_back((alert,view));
                return;
            }
            Ok(None)=>return, // disabled in Windows, do not override by opening our own popup
            Err(_)=>{} // stale shortcut or Windows API unavailable
        }
    }
    if !stack.policy.suppress_custom{
        let list=&mut app.alerts.traffic.custom;
        if list.len()>=QUEUE_LIMIT{
            let Some(index)=list.iter().rposition(|p|!p.editing())else{return;};
            list.remove(index);
        }
        list.push_back(popup::Popup::new(alert));
    }
}

fn flush(app:&mut App,stack:&mut Stack<'_>,focused:bool){
    let now=stack.now;
    let prefs=stack.prefs;
    let mut waiting=std::mem::take(&mut app.alerts.traffic.pending);
    let mut sound=None;
    while let Some(mut item)=waiting.pop_front(){
        let id=item.alert.chat;
        if now>item.expire||!item.alert.target.belongs(app)||item.alert.target.visible(app,focused){continue;}
        let due=item.ring.map_or(item.after,|ring|ring.min(item.after));
        if now<due{
            app.context.request_repaint_after(due-now);
            app.alerts.traffic.pending.push_back(item);
            continue;
        }
        if item.alert.target.forum.is_none()
            && chat(app,id).is_some_and(|c| c.forum && !c.direct_messages && !c.community)
        {
            item.alert.target.forum = Some(crate::telegram::forum::GENERAL);
        }
        if !topics::resolve(app, item.alert.target, now) {
            app.context.request_repaint_after(Duration::from_millis(250));
            app.alerts.traffic.pending.push_back(item);
            continue;
        }
        let Some(c)=chat(app,id)else{
            app.context.request_repaint_after(Duration::from_millis(250));
            app.alerts.traffic.pending.push_back(item);
            continue;
        };
        let category=Category::for_chat(c);
        if !app.filter_dialogs.contains_key(&id)
            || (app.notifications[category as usize].values.is_none()&&app.filter_dialogs.get(&id).is_none_or(|d|d.mute_until.is_none())){
            // An abbreviated update can beat both getDialogs and the mute
            // defaults. Wait for the real exception, never assume unmuted.
            app.context.request_repaint_after(Duration::from_millis(250));
            app.alerts.traffic.pending.push_back(item);
            continue;
        }
        if !allowed(app,c,&item.alert){continue;}
        if item.ring.is_some_and(|at|at<=now){
            item.ring=None;
            let kind = item.alert.target.forum
                .and_then(|topic| app.alerts.traffic.topics.values(id, topic))
                .and_then(|rule| rule.tone)
                .unwrap_or_else(|| tone(app,category,id));
            if kind!=Tone::None&&app.alerts.traffic.sound_time.get(&id).is_none_or(|t|now.saturating_duration_since(*t)>=ALERT_DELAY){
                app.alerts.traffic.sound_time.insert(id,now);
                sound=Some((kind,super::delivery_level(prefs,app.account.id,category,id)));
            }
        }
        if now>=item.after{issue(app,stack,item.alert);}
        else{
            app.context.request_repaint_after(item.after-now);
            app.alerts.traffic.pending.push_back(item);
        }
    }
    app.alerts.traffic.sound_time.retain(|_,t|now.saturating_duration_since(*t)<ALERT_DELAY);
    if let Some((kind,volume))=sound && !stack.ringing{
        if prefs.flash_taskbar&&!stack.focused&&!stack.policy.suppress_flash{
            app.context.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
        }
        if prefs.sound&&!stack.policy.suppress_sound{super::play(app,kind,volume,false);}
        stack.ringing=true;
    }
}

fn action(app:&mut App,stack:&mut Stack<'_>,alert:&Alert,action:Action){
    let target=alert.target;
    let Some(c)=chat(app,target.chat)else{return;};
    if !target.belongs(app)||app.ayu.streamer_mode||!allowed(app,c,alert)||stack.policy.locked{return;}
    match action{
        Action::Open=>{
            stack.open=Some(target);
            app.alerts.dismiss_target(target);
        }
        Action::Mark if stack.prefs.view==NotifyView::Preview=>{
            target.read(app);
            app.alerts.dismiss_target(target);
        }
        Action::Reply(text) if stack.prefs.view==NotifyView::Preview&&can_reply(app,c,target)&&!text.trim().is_empty()=>{
            let ghost=app.ayu.ghost_profile(app.account.id as u64).reduce();
            app.send(Command::ReplyToNotification(Reply{
                account:target.account,generation:target.generation,chat:target.chat,message:target.message,
                forum:target.forum,direct:target.direct,text,
                silent:app.silent_posts(target.chat)||ghost.send_without_sound,
                schedule:ghost.use_scheduled_messages,
            }));
            app.after_action();
            app.alerts.dismiss_target(target);
        }
        Action::Failed if !stack.policy.suppress_custom=>{
            app.alerts.traffic.custom.push_back(popup::Popup::new(alert.clone()));
        }
        _=>{}
    }
}

fn process(app:&mut App,stack:&mut Stack<'_>,current:bool){
    let prefs=stack.prefs;
    if app.account.id==0||app.passcode.locked()||app.ayu.streamer_mode||app.signing_out
        ||!current&&!prefs.from_all||stack.policy.locked{
        app.alerts.traffic.reset();
        app.alerts.pending=None;
        app.alerts.sound.stop();
        return;
    }
    let style=(prefs.view,prefs.native);
    if !prefs.desktop||app.alerts.traffic.last_style.replace(style).is_some_and(|previous|previous!=style){
        app.alerts.traffic.custom.clear();
        #[cfg(windows)]
        app.alerts.traffic.native.clear();
    }
    #[cfg(windows)]
    if !prefs.native||prefs.view==NotifyView::Hidden{app.alerts.traffic.avatars.clear();}
    if !app.alerts.traffic.active(){return;}
    let focused=current&&stack.focused;
    flush(app,stack,focused);
    let keep=|app:&App,alert:&Alert|alert.target.belongs(app)&&!alert.target.visible(app,focused)
        &&chat(app,alert.chat).is_some_and(|c|allowed(app,c,alert));
    let mut actions=Vec::new();
    #[cfg(windows)]{
        let mut native=std::mem::take(&mut app.alerts.traffic.native);
        native.retain(|(alert,balloon)|{
            if !keep(app,alert){return false;}
            if let Ok(reply)=balloon.receiver.try_recv(){actions.push((alert.clone(),reply));false}else{true}
        });
        app.alerts.traffic.native=native;
    }
    let mut popups=std::mem::take(&mut app.alerts.traffic.custom);
    let limit=(prefs.count as usize).clamp(1,WINDOW_LIMIT);
    popups.retain_mut(|view|{
        if view.expired_in_queue(stack.now,DELIVERY_GRACE){return false;}
        if !keep(app,&view.alert){return false;}
        if stack.policy.suppress_custom{return false;}
        if stack.visible>=limit{stack.total+=1;view.defer(&app.context);return true;}
        let Some(c)=chat(app,view.alert.chat)else{return false;};
        let info=content(app,c,&view.alert,prefs.view,stack.accounts);
        let screen=*stack.screen.get_or_insert_with(||overlay::desktop(&app.context,&prefs.display));
        let origin=overlay::place(screen,prefs.position,stack.offset,view.height());
        let result=view.show(app,origin,&info,stack.now,stack.policy.busy,stack.hovered);
        stack.hovered|=view.hovered;
        if let Some(result)=result{
            actions.push((view.alert.clone(),result));
            false
        }else{
            stack.total+=1;
            stack.visible+=1;
            stack.offset+=view.height()+overlay::DY;
            true
        }
    });
    app.alerts.traffic.custom=popups;
    for (alert,result) in actions{action(app,stack,&alert,result);}
    if app.alerts.traffic.active(){app.context.request_repaint_after(PLATFORM_DELAY);}
}

/// Called during App::logic so delivery continues while the root window
/// is minimized. The foreground account owns desktop-wide policy. Peers,
/// notification overrides, custom audio and actions stay session-local.
pub(crate) fn present(current:&mut App,others:&mut BTreeMap<u32,Box<App>>)->Option<Target>{
    if !current.alerts.traffic.active()&&!others.values().any(|app|app.alerts.traffic.active()){return None;}
    if current.ayu.streamer_enabled() ||current.passcode.locked(){
        for app in std::iter::once(current).chain(others.values_mut().map(Box::as_mut)){app.alerts.traffic.reset();}
        return None;
    }
    let ctx=current.context.clone();
    let prefs=current.settings.notifications.clone();
    let mut stack=Stack{
        prefs:&prefs,focused:ctx.input(|i|i.viewport().focused.unwrap_or(i.raw.focused)),
        accounts:others.values().any(|app|app.screen==Screen::Main&&app.account.id>0),
        policy:platform(&ctx,&prefs),screen:None,visible:0,offset:0.,total:0,now:Instant::now(),hovered:false,open:None,ringing:false,
    };
    process(current,&mut stack,true);
    for app in others.values_mut(){process(app,&mut stack,false);}
    if stack.total>1 && let Some(screen)=stack.screen{
        let origin=overlay::place(screen,prefs.position,stack.offset,36.);
        if popup::hide_all(&ctx,origin){
            for app in std::iter::once(current).chain(others.values_mut().map(Box::as_mut)){app.alerts.traffic.reset();}
        }
    }
    if stack.open.is_some(){
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }
    stack.open
}

#[cfg(test)]
mod tests;

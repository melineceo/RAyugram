//! Call signalling runs on the authorised account's MTProto connection. The
//! WebRTC engine is local to its worker. Native operations must finish before
//! the engine is freed, even when the account is being switched.
pub(super) mod dh;
mod direct;
pub(super) mod group;
pub use group::invitations::{InvitePage, Invitee, InvitationKind};
mod media;
mod transport;
mod attempt;
pub use attempt::Attempt;

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use grammers_client::{Client, peer::Peer};
use grammers_session::{Session, storages::SqliteSession, types::{PeerId, PeerRef}};
use grammers_tl_types::{self as tl, enums as e, functions as f, types as t};
use ntgcalls as ntg;
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

use crate::ui::settings_media::Preferences;
use super::{EventSender, clock};
use media::{Media, Signal};
pub use media::{Devices, Frame, Video, VideoKey};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Direct { incoming: bool, video: bool },
    Group { broadcast: bool },
    Conference,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Preview, Requesting, Waiting, Ringing, Incoming, Exchanging, Connecting, Connected, Ended, Busy, Failed,
}

impl Stage {
    pub fn finished(self) -> bool {
        matches!(self, Self::Ended | Self::Busy | Self::Failed)
    }
}

#[derive(Clone, Debug)]
pub struct Participant {
    pub id: i64,
    pub peer: Option<Peer>,
    pub name: String,
    pub about: String,
    pub me: bool,
    pub muted: bool,
    pub locked: bool,
    pub raised: bool,
    pub volume: i32,
    pub muted_by_me: bool,
    pub source: i32,
}

#[derive(Clone, Debug, Default)]
pub struct Room {
    /// Only the explicit server title. The fallback peer name is a hint, never an edit.
    pub title: String,
    pub manager: bool,
    pub can_send: bool,
    pub public: bool,
    pub locked: bool,
    pub raised: bool,
    pub join_muted: bool,
    pub can_change_join_muted: bool,
    pub can_change_messages: bool,
    pub messages: bool,
    pub recording: bool,
    pub can_video: bool,
    pub total: i32,
    pub members: Vec<Participant>,
    pub join_as: i64,
    pub aliases: Vec<Peer>,
    pub link: Option<String>,
    pub chat: Vec<ChatLine>,
    pub scheduled: Option<i32>,
    pub subscribed: bool,
}

#[derive(Clone, Debug)]
pub struct ChatLine {
    pub id: i32,
    pub from: i64,
    pub text: String,
    pub date: i32,
}

#[derive(Clone, Debug)]
pub struct View {
    pub attempt: Arc<Attempt>,
    pub peer_id: i64,
    pub peer: Option<Peer>,
    pub title: String,
    pub kind: Kind,
    pub stage: Stage,
    pub started: Option<Instant>,
    pub muted: bool,
    pub camera: bool,
    pub sharing: bool,
    pub other_muted: bool,
    pub fingerprint: String,
    pub video: Video,
    pub room: Room,
    pub screens: Vec<(String,String)>,
    pub devices: Arc<Devices>,
    pub error: Option<String>,
}

impl View {
    pub fn preview(peer_id:i64,title:String)->Self{
        Self{
            attempt:Attempt::new(false,false),peer_id,peer:None,title,kind:Kind::Direct{incoming:false,video:false},
            stage:Stage::Preview,started:None,muted:false,camera:false,sharing:false,other_muted:false,
            fingerprint:String::new(),video:Video::default(),room:Room::default(),screens:vec![],devices:Default::default(),error:None,
        }
    }
    pub fn direct(&self) -> bool { matches!(self.kind, Kind::Direct { .. }) }
    pub fn broadcast(&self) -> bool { matches!(self.kind, Kind::Group { broadcast: true }) }
}

#[derive(Clone, Debug)]
pub enum Target {
    User { id:i64, video:bool },
    Group { id:i64, broadcast:bool, create:bool, expected:Option<i64>, join_as:Option<i64>, title:Option<String>, schedule:Option<i32> },
    Conference(Vec<(i64, bool)>),
    FromLink(Box<t::GroupCall>),
    Rejoin { call:Box<t::GroupCall>, input:e::InputGroupCall, users:Vec<(i64,bool)> },
}

impl Target {
    pub fn peer_id(&self) -> i64 {
        match self { Self::User{id,..} | Self::Group{id,..} => *id, Self::Conference(_) | Self::FromLink(_) | Self::Rejoin{..}=> 0 }
    }
}

#[derive(Debug)]
pub enum Control {
    Accept,
    Leave { end_for_all:bool },
    Muted(bool),
    Camera(bool),
    Share(Option<String>),
    Screens,
    RefreshDevices,
    JoinAs(i64),
    JoinMuted(bool),
    Messages(bool),
    Message(String),
    Rename(String),
    FindInvitees { request:Uuid, query:String, offset:i32 },
    Invite { users:Vec<Invitee>, add:Vec<i64> },
    InviteLink { speaker:bool },
    EditMember { id:i64, muted:Option<bool>, volume:Option<i32> },
    Record { start:bool, title:Option<String>, portrait:Option<bool> },
    StartScheduled,
    Subscribe(bool),
}

pub enum Action {
    Start(Target, Preferences, Arc<Attempt>),
    Devices(Preferences),
    Change(Uuid, Control),
}

#[derive(Clone,Debug)]
pub enum Event {
    Changed(View),
    Choose { target:Target, peers:Vec<Peer>, default:i64 },
    Link(String),
    Invitees { token:Uuid, request:Uuid, result:Result<InvitePage,String> },
    Invited { token:Uuid, names:Vec<String> },
    Sent(Uuid),
    Error(String),
}

enum Input {
    Ui(Action, Option<PeerRef>),
    Update(Box<e::Update>),
}

struct Worker {
    tx:mpsc::UnboundedSender<Input>,
    stop:oneshot::Sender<()>,
    done:oneshot::Receiver<()>,
}

pub(super) struct Bridge {
    client: Client,
    session: Arc<SqliteSession>,
    events: EventSender,
    audio: Preferences,
    worker: Option<Worker>,
    outgoing: Option<Arc<Attempt>>,
}

impl Bridge {
    pub(super) fn new(client:&Client,session:&Arc<SqliteSession>,events:&EventSender,audio:Preferences) -> Self {
        Self {client:client.clone(),session:session.clone(),events:events.clone(),audio,worker:None,outgoing:None}
    }
    pub(super) fn update(&mut self,owner:i64,update:&e::Update) {
        if owner==0 {return;}
        match update {
            e::Update::PhoneCall(v) if matches!(v.phone_call,e::PhoneCall::Requested(_)) => (),
            e::Update::PhoneCall(_) | e::Update::PhoneCallSignalingData(_) |
            e::Update::GroupCallParticipants(_) | e::Update::GroupCall(_) |
            e::Update::GroupCallChainBlocks(_) | e::Update::GroupCallMessage(_) | e::Update::DeleteGroupCallMessages(_) if self.worker.is_some()=>(),
            _=>return,
        }
        self.send(owner, Input::Update(Box::new(update.clone())));
    }
    pub(super) fn action(&mut self,owner:i64,action:Action,peers:&HashMap<i64,PeerRef>) {
        if owner==0 { return; }
        let peer=match &action {
            Action::Devices(audio) => {
                self.audio=audio.clone();
                if self.worker.is_none(){return;}
                None
            }
            Action::Start(target,audio,attempt) => {
                if matches!(target,Target::User{..}) {self.outgoing=Some(attempt.clone());}
                self.audio=audio.clone();
                peers.get(&target.peer_id()).copied()
            }
            Action::Change(..)=>None,
        };
        self.send(owner,Input::Ui(action,peer));
    }

    fn send(&mut self,owner:i64,input:Input) {
        if self.worker.as_ref().is_none_or(|w|w.tx.is_closed()) {
            let (tx,rx)=mpsc::unbounded_channel();
            let (stop,closing)=oneshot::channel();
            let (notify,done)=oneshot::channel();
            let net=Network{owner,client:self.client.clone(),session:self.session.clone(),events:self.events.clone()};
            let handle=tokio::runtime::Handle::current();
            let audio=self.audio.clone();
            let thread=std::thread::Builder::new().name("rayugram-call".into()).stack_size(8*1024*1024)
                .spawn(move || {
                    handle.block_on(worker(net,audio,rx,closing));
                    let _=notify.send(());
                });
            if thread.is_err() {
                self.events.send(super::Event::Call(owner,Box::new(Event::Error("Не удалось запустить звонок".into()))));
                return;
            }
            self.worker=Some(Worker{tx,stop,done});
        }
        if let Some(worker)=&self.worker { let _=worker.tx.send(input); }
    }

    pub(super) async fn shutdown(&mut self) {
        if let Some(attempt)=self.outgoing.take(){attempt.cancel();}
        if let Some(Worker{tx,stop,done})=self.worker.take() {
            let _=stop.send(());
            drop(tx);
            let _=done.await;
        }
    }
}

#[derive(Clone)]
struct Network {
    owner:i64,
    client:Client,
    session:Arc<SqliteSession>,
    events:EventSender,
}

// Unit tests can exercise the real TL request/response boundary and native
// engine within a single async task, with no Telegram session or network.
#[cfg(test)]
tokio::task_local! {
    static TEST_CALL_RPC: Box<dyn Fn(&[u8]) -> Result<Vec<u8>> + Send + Sync>;
}

impl Network {
    fn emit(&self,event:Event) {
        self.events.send(super::Event::Call(self.owner,Box::new(event)));
    }
    async fn rpc<R:tl::RemoteCall>(&self,request:&R)->Result<R::Return> {
        #[cfg(test)]
        if let Ok(bytes) = TEST_CALL_RPC.try_with(|rpc| rpc(&request.to_bytes())) {
            return Ok(<R::Return as tl::Deserializable>::from_bytes(&bytes?)?);
        }
        Ok(tokio::time::timeout(Duration::from_secs(12),self.client.invoke(request))
            .await.context("Истекло время ожидания ответа Telegram")??)
    }
    async fn peer(&self,id:i64)->Result<PeerRef>{
        let peer_id=PeerId::from_bot_api_dialog_id(id).context("Чат недоступен")?;
        self.session.peer_ref(peer_id).await?.context("Чат недоступен")
    }
    async fn input(&self,id:i64)->Result<e::InputPeer>{
        if id==self.owner { Ok(e::InputPeer::PeerSelf) } else { Ok(self.peer(id).await?.into()) }
    }
}

struct Active {
    net:Network,
    prefs:Preferences,
    view:View,
    media:Media,
    direct:direct::Direct,
    group:group::Group,
    deadline:Option<Instant>,
    screen:Option<String>,
    initialized:bool,
    remote_end:bool,
}

impl Active {
    fn new(net:&Network,audio:&Preferences,id:i64,kind:Kind,attempt:Arc<Attempt>)->Result<Self>{
        let media=Media::new(net.events.context.clone())?;
        Ok(Self::with_media(net, audio, id, kind, attempt, media))
    }

    fn with_media(net:&Network,audio:&Preferences,id:i64,kind:Kind,attempt:Arc<Attempt>,media:Media)->Self {
        let incoming=matches!(kind,Kind::Direct{incoming:true,..});
        let (muted,camera)=attempt.media();
        let view=View{
            attempt,peer_id:id,peer:None,title:String::new(),kind,
            stage:if incoming { Stage::Incoming } else { Stage::Requesting },
            started:None, muted,camera,
            sharing:false,other_muted:false,fingerprint:String::new(),video:media.video.clone(),
            room:Room::default(),screens:Vec::new(),devices:Arc::new(Devices::list(&media.devices)),error:None,
        };
        Self{net:net.clone(),prefs:audio.clone(),view,media,direct:Default::default(),group:Default::default(),
            deadline:None,screen:None,initialized:false,remote_end:false}
    }
    fn publish(&self){ self.net.emit(Event::Changed(self.view.clone())); }
    fn stage(&mut self,stage:Stage) {
        if self.view.stage.finished() || self.view.stage==stage {return;}
        self.view.stage=stage;
        if stage==Stage::Connected && self.view.started.is_none() { self.view.started=Some(Instant::now()); }
        let [receive,ring,connect]=clock::call_timeouts();
        self.deadline=match stage {
            Stage::Waiting=>Some(Instant::now()+receive),
            Stage::Incoming|Stage::Ringing=>Some(Instant::now()+ring),
            Stage::Exchanging|Stage::Connecting=>Some(Instant::now()+connect),
            _=>None,
        };
        self.publish();
    }
    fn peer(&mut self,peer:Peer) {
        self.view.title=peer_name(&peer);
        self.view.peer=Some(peer);
    }
    fn cancelled(&mut self)->bool{
        if !self.view.attempt.cancelled(){return false;}
        self.stage(Stage::Ended);
        true
    }
    fn failed(&mut self,error:anyhow::Error){
        if self.cancelled() {return;}
        self.view.error=Some(description(&error));
        self.stage(Stage::Failed);
    }
    async fn start(&mut self,target:Target,cached:Option<PeerRef>)->Result<()> {
        let peer=match cached {
            Some(reference) if reference.id.bot_api_dialog_id()==Some(target.peer_id())=>Some(reference),
            _ if target.peer_id()!=0=>Some(self.net.peer(target.peer_id()).await?),
            _=>None,
        };
        match target {
            Target::User{..}=>self.dial(peer.context("Абонент недоступен")?).await,
            Target::Group{..}=>self.join_group(peer.context("Чат недоступен")?,target).await,
            Target::Conference(users)=>self.conference(users,None,None).await,
            Target::FromLink(call)=>self.conference(Vec::new(),Some(*call),None).await,
            Target::Rejoin{call,input,users}=>self.conference(users,Some(*call),Some(input)).await,
        }
    }

    async fn capture(&mut self,muted:bool,camera:bool,screen:Option<String>)->Result<()> {
        // A direct call has a native handle during DH negotiation. It has
        // no tracks until confirmation, and no permission to open the mic yet.
        if self.initialized && (!self.view.direct() || self.direct.connected) {
            self.media.capture(self.view.peer_id,&self.prefs,muted,camera,screen.as_deref(),!self.view.direct()).await?;
        }
        self.view.muted=muted;
        self.view.camera=camera;
        self.view.sharing=screen.is_some();
        self.screen=screen;
        self.publish();
        Ok(())
    }

    async fn control(&mut self,command:Control)->Result<()> {
        if self.cancelled(){return Ok(());}
        match command {
            Control::Leave{end_for_all}=>{
                let end=end_for_all && !self.view.direct() && self.view.room.manager;
                self.group.discard=end;
                self.stage(Stage::Ended);
            }
            Control::Accept if self.view.stage==Stage::Incoming=>{
                if let Err(error)=self.accept().await { self.failed(error); }
            }
            Control::RefreshDevices=>{
                self.media.devices=ntg::NTgCalls::get_media_devices()?;
                self.view.devices=Arc::new(Devices::list(&self.media.devices));
                self.publish();
            }
            Control::Screens=>{
                self.media.devices=ntg::NTgCalls::get_media_devices()?;
                self.view.screens=self.media.devices.screen.iter().map(|e|(e.name.clone(),e.metadata.clone())).collect();
                self.publish();
            }
            Control::Muted(muted) if self.view.direct()=>self.capture(muted,self.view.camera,self.screen.clone()).await?,
            Control::Camera(on) if self.view.direct()=>self.capture(self.view.muted,on,if on {None}else{self.screen.clone()}).await?,
            Control::Share(screen) if self.view.direct()=>self.capture(self.view.muted,false,screen).await?,
            command if !self.view.direct()=>self.group_control(command).await?,
            _=>(),
        }
        Ok(())
    }

    async fn devices(&mut self,prefs:Preferences)->Result<()> {
        let prev=self.prefs.clone();
        self.prefs=prefs;
        if self.initialized && (!self.view.direct() || self.direct.connected) {
            self.media.devices=ntg::NTgCalls::get_media_devices()?;
            if prev.call_devices().output!=self.prefs.call_devices().output {
                self.media.playback(self.view.peer_id,&self.prefs).await?;
            }
            if prev.call_devices().input!=self.prefs.call_devices().input || prev.camera!=self.prefs.camera || prev.noise_suppression!=self.prefs.noise_suppression {
                self.capture(self.view.muted,self.view.camera,self.screen.clone()).await?;
            }
        }
        Ok(())
    }

    async fn signal(&mut self,signal:Signal)->Result<()> {
        if self.cancelled() { return Ok(()); }
        match signal {
            Signal::Filtered(None)=>{
                self.capture(true,self.view.camera,self.screen.clone()).await?;
                self.net.emit(Event::Error("Не удалось получить звук с микрофона".into()));
            }
            Signal::Filtered(Some(pcm))=>{
                if self.initialized && !self.view.muted{
                    self.media.engine.send_external_frame(self.view.peer_id,ntg::StreamDevice::Microphone,&pcm,&ntg::FrameData{
                        absolute_capture_timestamp_ms:chrono::Utc::now().timestamp_millis(),rotation:ntg::VideoRotation::VideoRotation0,width:0,height:0
                    }).await?;
                }
            }
            Signal::Connection(info) if info.kind==ntg::ConnectionKind::Normal=>{
                match info.state {
                    ntg::ConnectionState::Connected=>self.stage(Stage::Connected),
                    ntg::ConnectionState::Connecting=>self.stage(Stage::Connecting),
                    ntg::ConnectionState::Closed=>self.stage(Stage::Ended),
                    ntg::ConnectionState::Failed | ntg::ConnectionState::Timeout=>bail!("Не удалось установить соединение"),
                }
            }
            Signal::Source(remote)=>{
                if self.view.direct() && remote.device==ntg::StreamDevice::Microphone {
                    self.view.other_muted=remote.state!=ntg::StreamStatus::Active;
                    self.publish();
                }
                if remote.state==ntg::StreamStatus::Idling && matches!(remote.device,ntg::StreamDevice::Camera|ntg::StreamDevice::Screen) {
                    self.media.video.remove(false,Some(i64::from(remote.ssrc)),remote.device==ntg::StreamDevice::Screen);
                }
            }
            Signal::Fingerprint(value)=>{ self.view.fingerprint=value;self.publish(); }
            Signal::Data(data) if self.view.direct()=>self.signal_out(data).await?,
            Signal::Ended(ntg::StreamDevice::Screen) if self.view.sharing=>self.control(Control::Share(None)).await?,
            Signal::Ended(ntg::StreamDevice::Camera) if self.view.camera=>self.control(Control::Camera(false)).await?,
            signal if !self.view.direct()=>self.group_signal(signal).await?,
            _=>(),
        }
        Ok(())
    }

    async fn finish(&mut self){
        self.group.cancel_invite_search();
        if self.initialized {
            let _=self.media.engine.stop(self.view.peer_id).await;
            self.initialized=false;
        }
        if self.remote_end {return;}
        // Local capture and playback have already stopped. A network outage
        // during hangup must not keep the application open.
        let _=tokio::time::timeout(Duration::from_secs(3),async {
            if self.view.direct(){self.discard().await}else{self.leave_group().await}
        }).await;
    }
}

async fn worker(net:Network,mut audio:Preferences,mut rx:mpsc::UnboundedReceiver<Input>,mut stop:oneshot::Receiver<()>) {
    let mut current:Option<Active>=None;
    let mut tick=tokio::time::interval(Duration::from_millis(500));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        let next=tokio::select! {
            biased;
            _=&mut stop=>break,
            input=rx.recv()=>match input { Some(input)=>input, None=>break },
            signal=async { current.as_mut().unwrap().media.next().await }, if current.is_some()=>{
                let call=current.as_mut().unwrap();
                if let Some(signal)=signal {
                    if let Err(error)=call.signal(signal).await {call.failed(error);}
                }
                if call.view.stage.finished() {call.finish().await;current=None;}
                continue;
            }
            _=tick.tick(),if current.is_some()=>{
                let call=current.as_mut().unwrap();
                if call.deadline.is_some_and(|until|Instant::now()>=until) {
                    call.direct.timed_out();
                    if matches!(call.view.stage,Stage::Exchanging | Stage::Connecting) {call.failed(anyhow::anyhow!("Не удалось установить соединение"));}
                    else { call.stage(Stage::Ended); }
                } else if !call.view.direct() {
                    call.group_tick().await;
                }
                if call.view.stage.finished(){call.finish().await;current=None;}
                continue;
            }
        };
        let result=match next {
            Input::Ui(Action::Start(target,prefs,attempt),cached)=>{
                audio=prefs;
                if let Some(call)=&current { call.publish(); continue; }
                let kind=match &target {
                    Target::User{video,..}=>Kind::Direct{incoming:false,video:*video},
                    Target::Group{broadcast,..}=>Kind::Group{broadcast:*broadcast},
                    Target::Conference(_)|Target::FromLink(_)|Target::Rejoin{..}=>Kind::Conference,
                };
                match Active::new(&net,&audio,target.peer_id(),kind,attempt) {
                    Ok(mut call)=>{
                        if let Err(err)=call.start(target,cached).await {call.failed(err);}
                        current=Some(call);
                        Ok(())
                    }
                    Err(err)=>Err(err),
                }
            }
            Input::Ui(Action::Change(token,command),_)=>{
                if let Some(call)=current.as_mut().filter(|c|c.view.token()==token){call.control(command).await}else{Ok(())}
            }
            Input::Ui(Action::Devices(prefs),_)=>{
                audio=prefs;
                if let Some(call)=current.as_mut(){call.devices(audio.clone()).await}else{Ok(())}
            }
            Input::Update(raw)=>{
                if let e::Update::PhoneCall(t::UpdatePhoneCall{phone_call:e::PhoneCall::Requested(req)})=*raw {
                    if !direct::incoming_for(&req,net.owner,clock::server_time()) {continue;}
                    if let Some(call)=&current {
                        if call.direct.id()!=Some(req.id){direct::busy(&net,&req).await;}
                        continue;
                    }
                    match Active::new(&net,&audio,req.admin_id,Kind::Direct{incoming:true,video:req.video},Attempt::new(false,false)) {
                        Ok(mut call)=>{
                            if let Err(e)=call.incoming(req).await {call.failed(e);}
                            current=Some(call);
                            Ok(())
                        }
                        Err(err)=>Err(err),
                    }
                } else if let Some(call)=current.as_mut() {
                    if call.cancelled(){
                        call.finish().await;
                        current=None;
                        continue;
                    }
                    let result=if call.view.direct(){call.phone_update(*raw).await}else{call.group_update(*raw).await};
                    if let Err(err)=result {call.failed(err);}
                    Ok(())
                }else{Ok(())}
            }
        };
        if let Err(e)=result { net.emit(Event::Error(description(&e))); }
        if current.as_ref().is_some_and(|c|c.view.stage.finished()) {
            if let Some(mut call)=current.take(){ call.finish().await; }
        }
    }
    if let Some(mut call)=current {call.finish().await;}
}

fn peer_name(peer:&Peer)->String {
    match peer {
        Peer::User(user) if user.deleted()=>"Удалённый аккаунт".into(),
        Peer::User(user)=>user.full_name(),
        peer=>peer.name().unwrap_or_default().to_owned(),
    }
}

fn description(err:&anyhow::Error)->String {
    let msg=err.to_string();
    for (key,text) in [
        ("USER_PRIVACY_RESTRICTED","Звонок невозможен из-за настроек конфиденциальности пользователя."),
        ("PARTICIPANT_VERSION_OUTDATED","У собеседника устаревшая версия Telegram, которая не поддерживает звонки."),
        ("GROUPCALL_FORBIDDEN","Видеочат завершён"),
        ("GROUPCALL_INVALID","Видеочат завершён"),
        ("GROUPCALL_JOIN_MISSING","Вы покинули видеочат"),
        ("CHAT_ADMIN_REQUIRED","Недостаточно прав"),
    ] {
        if msg.contains(key){return text.into();}
    }
    msg
}

//! Voice chats, live streams and conference calls. A join uses the server's
//! current call, never implicitly creates a replacement if a live chat ends.
use super::*;
use super::super::{channel_settings,channel_tools};

mod members;
mod entry;
#[cfg(test)]
mod joined_tests;
pub(crate) mod invitations;
mod controls;
mod stream;

#[derive(Clone, Copy, PartialEq, Eq)]
enum LostSource {
    ParticipantLeft,
    NotJoined,
}

#[derive(Default)]
pub(super) struct Group {
    pub discard:bool,
    handle:Option<t::InputGroupCall>,
    parent:Option<PeerRef>,
    source:Option<i32>,
    // The same peer can join again from a different device.
    retired_sources: std::collections::HashSet<i32>,
    recover_after: Option<Instant>,
    last_recovery: Option<Instant>,
    stream_dc:Option<i32>,
    version:i32,
    members:HashMap<i64,t::GroupCallParticipant>,
    peers:HashMap<i64,Peer>,
    endpoints:HashMap<(i64,bool),String>,
    next_check:Option<Instant>,
    next_refresh:Option<Instant>,
    paid:bool,
    transitioning:bool,
    invite_search:Option<tokio::task::AbortHandle>,
}

impl Group {
    pub(super) fn cancel_invite_search(&mut self){
        if let Some(handle)=self.invite_search.take(){handle.abort();}
    }
    // Join responses carry the peers for participant deltas separately.
    // A participant may not be included in the next paginated snapshot.
    fn join_updates(&mut self, client: &Client, mut value: e::Updates) -> Vec<e::Update> {
        match &mut value {
            e::Updates::Updates(v) => self.remember(client, std::mem::take(&mut v.users), std::mem::take(&mut v.chats)),
            e::Updates::Combined(v) => self.remember(client, std::mem::take(&mut v.users), std::mem::take(&mut v.chats)),
            _ => {}
        }
        updates(value)
    }
    fn accept_source(&mut self, identity: i64, source: i32) {
        if let Some(previous) = self.source.replace(source) {
            self.retired_sources.insert(previous);
        }
        if let Some(previous) = self.members.remove(&identity) {
            self.retired_sources.insert(previous.source);
        }
        self.retired_sources.remove(&source);
        self.recover_after = None;
    }

    fn input(&self)->Result<e::InputGroupCall>{
        Ok(self.handle.clone().context("Видеочат завершён")?.into())
    }
    fn matches(&self,call:&e::InputGroupCall)->bool {
        matches!(call,e::InputGroupCall::Call(x) if self.handle.as_ref().is_some_and(|h|h.id==x.id))
    }
    fn remember(&mut self,client:&Client,users:Vec<e::User>,chats:Vec<e::Chat>){
        for peer in users.into_iter().map(|u|Peer::User(grammers_client::peer::User::from_raw(client,u)))
            .chain(chats.into_iter().map(|c|Peer::from_raw(client,c))){
            if let Some(id)=peer.id().bot_api_dialog_id(){ self.peers.insert(id,peer); }
        }
    }
}

fn dialog_id(peer:&e::Peer)->Option<i64>{PeerId::from(peer.clone()).bot_api_dialog_id()}
pub(in crate::telegram) fn updates(value:e::Updates)->Vec<e::Update>{
    match value {
        e::Updates::Updates(v)=>v.updates,
        e::Updates::Combined(v)=>v.updates,
        e::Updates::UpdateShort(v)=>vec![v.update],
        _=>vec![],
    }
}

fn parameters(raw:&[e::Update],presentation:bool)->Result<&str>{
    let result=raw.iter().find_map(|item|match item{
        e::Update::GroupCallConnection(c) if c.presentation==presentation=>{
            let e::DataJson::Json(ref json)=c.params;
            Some(json.data.as_str())
        }
        _=>None,
    }).context("Telegram не передал параметры подключения")?;
    ensure!(!result.contains('\0') && serde_json::from_str::<serde_json::Value>(result)?.is_object(),"Некорректные параметры подключения");
    Ok(result)
}

fn ssrc(payload:&str)->Result<i32>{
    let params=serde_json::from_str::<serde_json::Value>(payload)?;
    let source=params["ssrc"].as_i64().context("Нет идентификатора аудиопотока")?;
    ensure!((i32::MIN as i64..=u32::MAX as i64).contains(&source),"Некорректный идентификатор аудиопотока");
    Ok(source as i32)
}

fn default_alias(ids:&[i64],owner:i64,previous:Option<i64>,exists:bool)->Option<(i64,bool)>{
    let chosen=previous.filter(|id|ids.contains(id));
    let first=chosen.or_else(||ids.contains(&owner).then_some(owner)).or_else(||ids.first().copied())?;
    Some((first,!(ids==[owner] || exists && chosen.is_some())))
}

impl Active {
    fn remember_room(&mut self,call:t::GroupCall){
        self.group.handle=Some(t::InputGroupCall{id:call.id,access_hash:call.access_hash});
        let room=&mut self.view.room;
        room.manager|=call.creator;
        room.total=call.participants_count;
        room.join_muted=call.join_muted;
        room.can_change_join_muted=call.can_change_join_muted;
        room.can_change_messages=call.can_change_messages_enabled;
        room.messages=call.messages_enabled;
        room.recording=call.record_start_date.is_some();
        room.can_video=call.can_start_video;
        room.scheduled=call.schedule_date;
        room.subscribed=call.schedule_start_subscribed;
        if let Some(link)=call.invite_link{room.link=Some(link);}
        self.group.paid=call.send_paid_messages_stars.is_some_and(|v|v>0);
        self.group.stream_dc=call.stream_dc_id.or(self.group.stream_dc);
        self.group.version=self.group.version.max(call.version);
        room.title=call.title.unwrap_or_default();
        if !room.title.is_empty() {
            self.view.title=room.title.clone();
        }else if let Some(peer)=&self.view.peer{self.view.title=peer_name(peer);}
    }

    async fn input_as(&self,id:i64)->Result<e::InputPeer>{
        if id==self.net.owner {return Ok(e::InputPeer::PeerSelf)}
        if let Some(peer)=self.group.peers.get(&id) && let Ok(Some(r))=peer.to_ref().await {return Ok(r.into())}
        self.net.input(id).await
    }

    pub(super) async fn join_group(&mut self,peer:PeerRef,target:Target)->Result<()> {
        let Target::Group{create,ref title,schedule,..}=target else {bail!("Чат недоступен")};
        let (channel,group,chats)=tokio::time::timeout(Duration::from_secs(12),channel_settings::full(&self.net.client,peer)).await??;
        let (handle,previous)=match (channel,group) {
            (Some(c),_)=>(c.call,c.groupcall_default_join_as),
            (_,Some(g))=>(g.call,g.groupcall_default_join_as),
            _=>bail!("Чат недоступен"),
        };
        if self.cancelled() {return Ok(());}
        self.group.remember(&self.net.client,vec![],chats);
        let chat=self.group.peers.get(&self.view.peer_id).cloned().context("Чат недоступен")?;
        let access=channel_tools::menu_rights(&chat);
        self.view.room.manager=access.is_some_and(|r|r.manage_call);
        self.view.room.can_send=access.is_some_and(|r|r.joined && !r.attachments.other);
        self.view.room.public=chat.username().is_some_and(|u|!u.is_empty());
        self.group.parent=Some(peer);
        let current = entry::room(&target, handle.as_ref(), self.view.room.manager)?;
        let confirm_personal = channel_tools::raw_channel(&chat).is_some_and(entry::confirm_personal);
        self.peer(chat);
        let e::phone::JoinAsPeers::Peers(list)=self.net.rpc(&f::phone::GetGroupCallJoinAs{peer:peer.into()}).await?;
        if self.cancelled() {return Ok(());}
        self.group.remember(&self.net.client,list.users,list.chats);
        let mut ids = Vec::new();
        for id in list.peers.iter().filter_map(dialog_id) {
            if !ids.contains(&id) { ids.push(id); }
        }
        let aliases = ids.iter().filter_map(|id| self.group.peers.get(id).cloned()).collect::<Vec<_>>();
        let previous = previous.as_ref().and_then(dialog_id);
        let selected = match entry::identity(&target, &ids, self.net.owner, previous, confirm_personal)? {
            entry::Identity::Use(id) => id,
            entry::Identity::Ask(default) => {
                ensure!(self.group.peers.contains_key(&default), "Этот профиль недоступен");
                // Also bind choices reached from an empty call's header or
                // the call log, where the room id may not be known until now.
                let mut target = target;
                if let Target::Group { expected, .. } = &mut target { *expected = current; }
                self.net.emit(Event::Choose { target, peers: aliases, default });
                self.remote_end = true;
                self.view.stage = Stage::Ended;
                return Ok(());
            }
        };
        self.view.room.aliases=aliases;
        self.view.room.join_as=selected;
        self.publish();
        if let Some(e::InputGroupCall::Call(call))=handle{
            self.group.handle=Some(call);
        }else{
            ensure!(create && self.view.room.manager,"Недостаточно прав");
            if let Some(date)=schedule {
                ensure!(i64::from(date) > clock::server_time(), "Выберите время в будущем");
            }
            if self.cancelled() {return Ok(());}
            let response=self.net.rpc(&f::phone::CreateGroupCall{
                peer:peer.into(),random_id:Uuid::new_v4().as_u128() as i32,
                rtmp_stream:false,title:title.clone().filter(|s|!s.trim().is_empty()),schedule_date:schedule,
            }).await?;
            self.created(&updates(response))?;
        }
        if self.cancelled() {return Ok(());}
        self.refresh_room().await?;
        if self.view.stage.finished() || self.cancelled() {return Ok(());}
        if self.view.room.scheduled.is_some() {
            // Save the selected profile for the waiting room, as in
            // GroupCall::saveDefaultJoinAs. A failed preference write does
            // not undo a successful creation or join the live room.
            if schedule.is_some() && previous != Some(selected) {
                if let Ok(join_as) = self.input_as(selected).await {
                    if let Err(err) = self.net.rpc(&f::phone::SaveDefaultGroupCallJoinAs {
                        peer: peer.into(), join_as,
                    }).await {
                        self.net.emit(Event::Error(description(&err)));
                    }
                }
            }
            self.publish();
            return Ok(());
        }
        ensure!(schedule.is_none(), "Видеочат уже начался");
        self.join().await
    }

    fn created(&mut self,raw:&[e::Update])->Result<()> {
        let call=raw.iter().find_map(|u|match u{
            e::Update::GroupCall(t::UpdateGroupCall{call:e::GroupCall::Call(c),..})=>Some(c.clone()),
            _=>None,
        }).context("Telegram не вернул созданный звонок")?;
        self.remember_room(call);
        Ok(())
    }

    async fn reset_group_media(&mut self) {
        if self.initialized {
            let _ = self.media.engine.stop(self.view.peer_id).await;
            self.initialized = false;
        }
        // A Closed callback from the old transport must not end the new one.
        let devices = self.media.devices.clone();
        self.media = Media::with_devices(self.net.events.context.clone(), devices);
        self.view.video = self.media.video.clone();
        self.group.endpoints.clear();
    }

    async fn join(&mut self)->Result<()> {
        if self.cancelled() {return Ok(());}
        let id = self.view.peer_id;
        self.view.muted = true;
        self.view.camera = false;
        self.view.sharing = false;
        self.screen = None;
        self.group.transitioning = true;
        self.stage(Stage::Connecting);
        let login = self.input_as(self.view.room.join_as).await?;
        let mut retried = false;
        loop {
            let payload = self.media.engine.create_call(id).await?;
            self.initialized = true;
            let source = ssrc(&payload)?;
            self.media.capture(id, &self.prefs, true, false, None, true).await?;
            self.media.playback(id, &self.prefs).await?;
            if self.cancelled() {return Ok(());}
            let result = self.net.rpc(&f::phone::JoinGroupCall {
                muted: true, video_stopped: true, call: self.group.input()?,
                join_as: login.clone(), invite_hash: None, public_key: None, block: None,
                params: t::DataJson {data: payload}.into(),
            }).await;
            match result {
                Err(e) if !retried && e.to_string().contains("GROUPCALL_SSRC_DUPLICATE_MUCH") => {
                    // GroupCall::joinFail generates a new source. Never reuse
                    // the rejected payload or create a different voice chat.
                    retried = true;
                    self.reset_group_media().await;
                    if self.cancelled() {return Ok(());}
                }
                Err(e) => return Err(e),
                Ok(response) => {
                    self.group.accept_source(self.view.room.join_as, source);
                    if self.cancelled() {return Ok(());}
                    let raw = self.group.join_updates(&self.net.client, response);
                    return self.connect_room(raw).await;
                }
            }
        }
    }

    pub(super) async fn conference(&mut self,users:Vec<(i64,bool)>,existing:Option<t::GroupCall>,source:Option<e::InputGroupCall>)->Result<()> {
        let id=self.net.owner;
        self.view.peer_id=id;
        self.view.room.join_as=id;
        self.view.room.manager=existing.is_none();
        self.view.title="Групповой звонок".into();
        self.view.muted=true;
        self.stage(Stage::Connecting);
        self.media.engine.create_p2p_call(id).await?;
        self.initialized=true;
        // Calls::GroupCall::refreshLastBlockAndJoin. An invitation made without
        // joining can still be empty, in which case we supply the initial block.
        let joining=existing.is_some();
        let last_block=if let Some(call)=existing{
            ensure!(call.conference,"Это не ссылка на конференцию");
            self.remember_room(call);
            let result=self.net.rpc(&f::phone::GetGroupCallChainBlocks{
                // GroupCall::inputCallSafe uses the invitation for the initial chain and join.
                call:source.clone().unwrap_or(self.group.input()?),sub_chain_id:0,offset:-1,limit:1,
            }).await?;
            updates(result).into_iter().find_map(|u|match u {
                e::Update::GroupCallChainBlocks(mut b) if b.sub_chain_id==0 && self.group.matches(&b.call)=>b.blocks.pop(),
                _=>None,
            })
        }else{None};
        let params=self.media.engine.init_conference(id,id,last_block.as_deref()).await?;
        let invitation=source;
        let source=ssrc(&params.payload)?;
        self.media.capture(id,&self.prefs,true,false,None,true).await?;
        self.media.playback(id,&self.prefs).await?;
        let public_key=params.public_key.try_into().map_err(|_|anyhow::anyhow!("Неверный ключ звонка"))?;
        let data=t::DataJson{data:params.payload}.into();
        let result=if joining{
            self.net.rpc(&f::phone::JoinGroupCall{
                muted:true,video_stopped:true,call:invitation.unwrap_or(self.group.input()?),join_as:e::InputPeer::PeerSelf,invite_hash:None,
                params:data,public_key:Some(public_key),block:Some(params.block),
            }).await?
        }else{
            self.net.rpc(&f::phone::CreateConferenceCall{
                join:true,muted:true,video_stopped:true,random_id:Uuid::new_v4().as_u128() as i32,
                params:Some(data),public_key:Some(public_key),block:Some(params.block),
            }).await?
        };
        let raw = self.group.join_updates(&self.net.client, result);
        if !joining {self.created(&raw)?;}
        self.group.accept_source(self.view.room.join_as, source);
        self.connect_room(raw).await?;
        for (peer, video) in users {
            if let Err(e)=self.invite_conference(peer,video).await {self.net.emit(Event::Error(description(&e)));}
        }
        Ok(())
    }

    async fn connect_room(&mut self,raw:Vec<e::Update>)->Result<()> {
        let params=parameters(&raw,false)?;
        self.media.engine.connect(self.view.peer_id,params,false).await?;
        self.group.transitioning=false;
        self.group.next_check=Some(Instant::now()+Duration::from_secs(4));
        // As in GroupCall::joinDone, apply the confirmed join before waiting
        // for another page of participants. Let the worker consume the native
        // Connected event even on a slow or failed getGroupCall refresh.
        let mut participants = Vec::new();
        for item in raw {
            match item {
                e::Update::GroupCallChainBlocks(c)
                    if self.view.kind == Kind::Conference && self.group.matches(&c.call) =>
                {
                    self.media.engine.apply_blocks(self.view.peer_id,c.sub_chain_id,c.next_offset,&c.blocks,false).await?;
                }
                e::Update::GroupCallParticipants(p) if self.group.matches(&p.call) => {
                    self.group.version = self.group.version.max(p.version);
                    participants.extend(p.participants);
                }
                e::Update::GroupCall(g) if self.group.handle.as_ref().is_some_and(|h| h.id == g.call.id()) => {
                    match g.call {
                        e::GroupCall::Call(c) if !c.min => self.remember_room(c),
                        e::GroupCall::Discarded(_) => {
                            self.remote_end = true;
                            self.stage(Stage::Ended);
                            return Ok(());
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        self.members(participants, false).await?;
        self.group.next_refresh = Some(Instant::now() + Duration::from_secs(1));
        self.publish();
        Ok(())
    }

    pub(super) async fn group_update(&mut self,update:e::Update)->Result<()> {
        match update {
            e::Update::GroupCall(g) if self.group.handle.as_ref().is_some_and(|h|h.id==g.call.id())=>{
                match g.call {
                    e::GroupCall::Call(c) if !c.min=>{
                        let starting=self.view.room.scheduled.is_some() && c.schedule_date.is_none();
                        self.remember_room(c);
                        if starting && !self.initialized{self.join().await?;}
                    }
                    e::GroupCall::Discarded(_)=>{self.remote_end=true;self.stage(Stage::Ended);}
                    _=>return Ok(()),
                }
            }
            e::Update::GroupCallParticipants(p) if self.group.matches(&p.call)=>{
                if p.version>self.group.version+1 {
                    self.refresh_room().await?;
                }else if p.version>=self.group.version || p.participants.iter().all(|e::GroupCallParticipant::Participant(p)|!p.versioned) {
                    self.group.version=self.group.version.max(p.version);
                    self.members(p.participants,false).await?;
                }
            }
            e::Update::GroupCallMessage(m) if self.group.matches(&m.call)=>{
                let e::GroupCallMessage::Message(item)=m.message;
                let e::TextWithEntities::Entities(text)=item.message;
                let chat=&mut self.view.room.chat;
                if chat.iter().any(|c|c.id==item.id) {return Ok(());}
                chat.push(ChatLine{id:item.id,from:dialog_id(&item.from_id).unwrap_or_default(),date:item.date,text:text.text});
                if chat.len()>100{chat.remove(0);}
            }
            e::Update::DeleteGroupCallMessages(d) if self.group.matches(&d.call)=>{
                self.view.room.chat.retain(|m|!d.messages.contains(&m.id));
            }
            e::Update::GroupCallChainBlocks(c) if self.group.matches(&c.call) && self.view.kind==Kind::Conference=>{
                self.media.engine.apply_blocks(self.view.peer_id,c.sub_chain_id,c.next_offset,&c.blocks,false).await?;
            }
            _=>return Ok(()),
        }
        self.publish();
        Ok(())
    }

    // Verify the *current* identity before recovering a lost source. A lost
    // connection must never move the user back from another device, create a
    // new room after it ended, or restart a local camera or microphone.
    async fn recover_source(&mut self, source: i32, cause: LostSource) -> Result<()> {
        self.group.recover_after = None;
        if self.cancelled() { return Ok(()); }
        ensure!(matches!(self.view.kind, Kind::Group { .. }), "Видеочат завершён");
        let identity = self.view.room.join_as;
        let e::phone::GroupParticipants::Participants(page) = self.net.rpc(
            &f::phone::GetGroupParticipants {
                call: self.group.input()?, ids: vec![self.input_as(identity).await?],
                sources: vec![], offset: String::new(), limit: 1,
            }
        ).await?;
        if self.cancelled() { return Ok(()); }
        for e::GroupCallParticipant::Participant(p) in page.participants {
            if dialog_id(&p.peer) != Some(identity) || p.left { continue; }
            if p.source != source {
                self.remote_end = true;
                self.stage(Stage::Ended);
                return Ok(());
            }
            // An old "left" can be followed by a healthy matching row.
            // A failed checkGroupCall is authoritative about the transport
            // even while the participant list still contains the old row.
            if cause == LostSource::ParticipantLeft { return Ok(()); }
        }
        ensure!(self.group.last_recovery.is_none_or(|t| t.elapsed() > Duration::from_secs(15)),
            "Не удалось восстановить соединение с видеочатом");
        self.group.last_recovery = Some(Instant::now());
        self.group.transitioning = true;
        self.group.retired_sources.insert(source);
        self.group.source = None;
        self.group.members.remove(&identity);
        self.reset_group_media().await;
        self.join().await
    }

    pub(super) async fn group_tick(&mut self){
        if !self.initialized || self.cancelled() {return;}
        let Some(source) = self.group.source else { return; };
        if self.group.recover_after.is_some_and(|t| t <= Instant::now()) {
            if let Err(e) = self.recover_source(source, LostSource::ParticipantLeft).await {self.failed(e);}
            return;
        }
        if self.view.stage == Stage::Connecting && self.group.next_check.is_some_and(|d|d<=Instant::now()){
            self.group.next_check=Some(Instant::now()+Duration::from_secs(4));
            let Ok(call)=self.group.input()else{return;};
            let result=tokio::time::timeout(Duration::from_secs(2),self.net.rpc(&f::phone::CheckGroupCall{call,sources:vec![source]})).await;
            let lost = match result {
                Ok(Ok(sources)) => !sources.contains(&source),
                Ok(Err(e)) => {
                    let message = e.to_string();
                    if message.contains("GROUPCALL_INVALID") || message.contains("GROUPCALL_FORBIDDEN") {
                        self.remote_end = true;
                        self.stage(Stage::Ended);
                        return;
                    }
                    message.contains("GROUPCALL_JOIN_MISSING")
                }
                Err(_) => false,
            };
            if lost {
                if matches!(self.view.kind, Kind::Group { .. }) {
                    if let Err(e) = self.recover_source(source, LostSource::NotJoined).await {self.failed(e);}
                } else {
                    self.remote_end=true;
                    self.stage(Stage::Ended);
                }
                return;
            }
        }
        if self.group.next_refresh.is_some_and(|d|d<=Instant::now()){
            self.group.next_refresh=Some(Instant::now()+Duration::from_secs(20));
            if self.refresh_room().await.is_ok(){self.publish();}
        }
    }

    pub(super) async fn leave_group(&self)->Result<()> {
        let Some(handle)=&self.group.handle else{return Ok(())};
        let call=handle.clone().into();
        if self.group.discard && self.view.room.manager {
            self.net.rpc(&f::phone::DiscardGroupCall{call}).await?;
        } else if let Some(source)=self.group.source{
            self.net.rpc(&f::phone::LeaveGroupCall{call,source}).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn join_as_uses_the_existing_identity_only_for_the_existing_call(){
        assert_eq!(default_alias(&[1],1,None,false),Some((1,false)));
        assert_eq!(default_alias(&[1,-100],1,Some(-100),true),Some((-100,false)));
        assert_eq!(default_alias(&[1,-100],1,Some(-100),false),Some((-100,true)));
        assert_eq!(default_alias(&[1,-100],1,Some(-200),true),Some((1,true)));
        assert_eq!(default_alias(&[-100],1,None,true),Some((-100,true)));
        assert_eq!(default_alias(&[],1,None,true),None);
    }
    #[test]
    fn sources_round_trip_the_unsigned_ssrc_in_telegram_ints(){
        assert_eq!(ssrc(r#"{"ssrc":4294967295}"#).unwrap(),-1);
        assert_eq!(ssrc(r#"{"ssrc":-2}"#).unwrap(),-2);
        assert!(ssrc("{}").is_err());
        assert!(ssrc(r#"{"ssrc":4294967296}"#).is_err());
    }
    #[test]
    fn group_callbacks_do_not_cross_sessions(){
        let group=Group{handle:Some(t::InputGroupCall{id:33,access_hash:12}),..Default::default()};
        assert!(!group.matches(&t::InputGroupCall{id:34,access_hash:12}.into()));
        assert!(group.matches(&t::InputGroupCall{id:33,access_hash:12}.into()));
    }
}

use super::*;

fn add_track(id:i64,screen:bool,raw:&e::GroupCallParticipantVideo)->Option<Track>{
    let e::GroupCallParticipantVideo::Video(video)=raw;
    if video.paused || video.endpoint.is_empty() || video.endpoint.contains('\0') {return None;}
    let groups=video.source_groups.iter().filter_map(|e::GroupCallParticipantVideoSourceGroup::Group(g)| {
        if g.semantics.contains('\0') || g.sources.is_empty() {return None;}
        Some(ntg::SsrcGroup{semantics:g.semantics.clone(),ssrcs:g.sources.iter().map(|v|*v as u32).collect()})
    }).collect::<Vec<_>>();
    (!groups.is_empty()).then(||Track{id,screen,endpoint:video.endpoint.clone(),groups})
}

struct Track {
    id:i64,
    screen:bool,
    endpoint:String,
    groups:Vec<ntg::SsrcGroup>,
}

impl Active {
    pub(super) async fn refresh_room(&mut self)->Result<()> {
        let e::phone::GroupCall::Call(snapshot)=self.net.rpc(&f::phone::GetGroupCall{call:self.group.input()?,limit:100}).await?;
        let e::GroupCall::Call(call)=snapshot.call else{
            self.remote_end=true;
            self.stage(Stage::Ended);
            return Ok(());
        };
        self.group.remember(&self.net.client,snapshot.users,snapshot.chats);
        self.remember_room(call);
        let mut participants=snapshot.participants;
        let mut offset=snapshot.participants_next_offset;
        while !offset.is_empty() && participants.len()<200 {
            let next=self.participants(vec![],offset.clone()).await?;
            participants.extend(next.participants);
            if next.next_offset==offset {break;}
            offset=next.next_offset;
        }
        self.group.next_refresh=Some(Instant::now()+Duration::from_secs(20));
        self.members(participants,true).await
    }

    async fn participants(&mut self,sources:Vec<i32>,offset:String)->Result<t::phone::GroupParticipants>{
        let e::phone::GroupParticipants::Participants(part)=self.net.rpc(&f::phone::GetGroupParticipants{
            call:self.group.input()?,ids:vec![],sources,offset,limit:100,
        }).await?;
        let mut part=part;
        self.group.remember(&self.net.client,std::mem::take(&mut part.users),std::mem::take(&mut part.chats));
        Ok(part)
    }

    pub(super) async fn resolve_sources(&mut self,sources:Vec<u32>)->Result<()>{
        if sources.is_empty(){return Ok(());}
        let sources=sources.into_iter().map(|s|s as i32).collect::<Vec<_>>();
        for subset in sources.chunks(100) {
            let part=self.participants(subset.to_vec(),String::new()).await?;
            self.members(part.participants,false).await?;
        }
        self.publish();
        Ok(())
    }

    pub(super) async fn members(&mut self,updates:Vec<e::GroupCallParticipant>,replace:bool)->Result<()> {
        if replace {self.group.members.clear();}
        let mut must_mute=false;
        for e::GroupCallParticipant::Participant(mut p) in updates {
            let Some(id)=dialog_id(&p.peer)else{continue;};
            let me=id==self.view.room.join_as;
            if me && let Some(local) = self.group.source && !self.group.transitioning {
                if p.source != local {
                    // applySelfUpdate: an old "left" often arrives *after*
                    // the join reply when this account was already present.
                    if p.left || self.group.retired_sources.contains(&p.source) {
                        continue;
                    }
                    if p.is_self || p.min {
                        // The user moved again. Do not send Leave for the
                        // replacement, or try to reclaim the call.
                        self.remote_end = true;
                        self.stage(Stage::Ended);
                        return Ok(());
                    }
                    continue;
                }
                if p.left && matches!(self.view.kind, Kind::Group { .. }) {
                    // Let a matching takeover in this batch/queue win first.
                    self.group.recover_after = Some(Instant::now() + Duration::from_millis(450));
                    continue;
                }
                self.group.recover_after = None;
                if p.left {
                    self.remote_end = true;
                    self.stage(Stage::Ended);
                    return Ok(());
                }
            }
            if p.left {
                if self.group.members.get(&id).is_some_and(|old|old.source==p.source){
                    self.group.members.remove(&id);
                    if !replace {self.view.room.total=(self.view.room.total-1).max(0);}
                }
                continue;
            }
            if me {
                self.view.room.locked=p.muted && !p.can_self_unmute;
                self.view.room.raised=p.raise_hand_rating.is_some();
                must_mute|=p.muted && !self.view.muted;
            }
            if p.min && let Some(old)=self.group.members.get(&id){
                if p.about.is_none(){p.about.clone_from(&old.about);}
                if p.volume.is_none(){p.volume=old.volume;}
                p.muted_by_you=old.muted_by_you;
            }
            if !self.group.peers.contains_key(&id) {
                self.group.next_refresh=Some(Instant::now()+Duration::from_secs(1));
            }
            if self.group.members.insert(id,p).is_none() && !replace {
                self.view.room.total=self.view.room.total.max(self.group.members.len() as i32);
            }
        }
        let mut ordered:Vec<_>=self.group.members.iter().collect();
        ordered.sort_by_key(|(id,p)|(**id!=self.view.room.join_as,std::cmp::Reverse(p.active_date.unwrap_or(p.date)),**id));
        let mut rows=Vec::new();
        let mut tracks=Vec::new();
        for (&id,p) in ordered {
            let peer=self.group.peers.get(&id).cloned();
            let me=id==self.view.room.join_as;
            rows.push(Participant{
                id,name:peer.as_ref().map(peer_name).unwrap_or_default(),peer,
                about:p.about.clone().unwrap_or_default(),me,muted:p.muted,
                locked:p.muted && !p.can_self_unmute,raised:p.raise_hand_rating.is_some(),
                volume:p.volume.unwrap_or(10_000),muted_by_me:p.muted_by_you,source:p.source,
            });
            if !me && self.initialized {
                for (screen,video) in [(true,&p.presentation),(false,&p.video)]{
                    if let Some(v)=video && tracks.len()<12 && let Some(track)=add_track(id,screen,v){
                        tracks.push(track);
                    }
                }
            }
        }
        // GroupCall::applyMeInCallLocally. Only a successful join gives us
        // a local source. Large calls and hidden-listener snapshots may omit
        // our row even though Telegram has already accepted that identity.
        let me = self.view.room.join_as;
        if let Some(source) = self.group.source
            && !self.group.members.contains_key(&me)
            && let Some(peer) = self.group.peers.get(&me)
        {
            let previous = self.view.room.members.iter().find(|p| p.me && p.id == me && p.source == source);
            rows.insert(0, Participant {
                id: me, name: peer_name(peer), peer: Some(peer.clone()),
                about: previous.map(|p| p.about.clone()).unwrap_or_default(),
                me: true, muted: self.view.muted, locked: self.view.room.locked,
                raised: self.view.room.raised, volume: previous.map_or(10_000, |p| p.volume),
                muted_by_me: false, source,
            });
        }
        self.view.room.members=rows;
        if !self.initialized{return Ok(());}
        if must_mute { self.capture(true,self.view.camera,self.screen.clone()).await?; }
        let id=self.view.peer_id;
        // NTgCalls 3.0.7 dispatches this method to ConferenceCall only.
        // Ordinary voice chats and broadcasts handle audio inside GroupCall.
        // Their video subscriptions below are still required.
        if self.view.kind == Kind::Conference {
            let mappings = self.view.room.members.iter()
                .filter(|p| !p.me && p.source != 0)
                .map(|p| ntg::SsrcMapping { user_id: p.id, ssrc: p.source })
                .collect::<Vec<_>>();
            if !mappings.is_empty() {
                self.media.engine.update_audio_ssrc_mappings(id, &mappings).await?;
            }
        }
        let old=std::mem::take(&mut self.group.endpoints);
        for (key,name) in old {
            if tracks.iter().any(|t|(t.id,t.screen)==key && t.endpoint==name){
                self.group.endpoints.insert(key,name);
            }else{
                let _=self.media.engine.remove_incoming_video(id,&name).await;
            }
        }
        for t in tracks{
            let key=(t.id,t.screen);
            if !self.group.endpoints.contains_key(&key) && self.media.engine.add_incoming_video(id,t.id,&t.endpoint,&t.groups).await.is_ok(){
                self.group.endpoints.insert(key,t.endpoint);
            }
        }
        Ok(())
    }
}

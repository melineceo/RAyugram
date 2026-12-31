use super::*;

impl Active {
    pub(super) async fn invite_conference(&self,id:i64,video:bool)->Result<()> {
        ensure!(id>0 && id!=self.net.owner && id%1000!=0,"Нельзя пригласить этого пользователя");
        let user_id=e::InputUser::from(self.net.peer(id).await?);
        self.net.rpc(&f::phone::InviteConferenceCallParticipant{
            call:self.group.input()?,user_id,video,
        }).await?;
        Ok(())
    }


    async fn edit(&self,id:i64,muted:Option<bool>,volume:Option<i32>,raise_hand:Option<bool>,video:Option<bool>)->Result<e::Updates> {
        let participant=self.input_as(id).await?;
        self.net.rpc(&f::phone::EditGroupCallParticipant{
            call:self.group.input()?,participant,muted,volume,raise_hand,
            video_stopped:video.map(|v|!v),video_paused:None,presentation_paused:None,
        }).await
    }

    async fn group_mute(&mut self,muted:bool)->Result<e::Updates>{
        let me=self.view.room.join_as;
        if self.view.room.locked{
            return self.edit(me,None,None,Some(!self.view.room.raised),None).await;
        }
        // Never restore a microphone after a failed attempt to mute it.
        if muted {
            self.capture(true,self.view.camera,self.screen.clone()).await?;
        }
        let response=self.edit(me,Some(muted),None,None,None).await?;
        if self.cancelled() {return Ok(response);}
        if !muted && let Err(error)=self.capture(false,self.view.camera,self.screen.clone()).await {
            let _=self.edit(me,Some(true),None,None,None).await;
            return Err(error);
        }
        Ok(response)
    }

    async fn group_camera(&mut self,on:bool)->Result<e::Updates>{
        ensure!(!on || self.view.room.can_video && !self.view.room.locked,"Видео недоступно");
        self.capture(self.view.muted,on,self.screen.clone()).await?;
        let result=self.edit(self.view.room.join_as,None,None,None,Some(on)).await;
        if on && result.is_err(){
            self.capture(self.view.muted,false,self.screen.clone()).await?;
        }
        result
    }

    async fn share(&mut self,screen:Option<String>)->Result<()>{
        let id=self.view.peer_id;
        let call=self.group.input()?;
        if screen.is_none() {
            self.capture(self.view.muted,self.view.camera,None).await?;
            let _=self.media.engine.stop_presentation(id).await;
            self.net.rpc(&f::phone::LeaveGroupCallPresentation{call}).await?;
        } else {
            ensure!(self.view.room.can_video && !self.view.room.locked,"Демонстрация экрана недоступна");
            let data=self.media.engine.init_presentation(id).await?;
            let result=async{
                let response=self.net.rpc(&f::phone::JoinGroupCallPresentation{
                    call:call.clone(),params:t::DataJson{data}.into(),
                }).await?;
                let raw=updates(response);
                self.media.engine.connect(id,parameters(&raw,true)?,true).await?;
                self.capture(self.view.muted,self.view.camera,screen).await
            }.await;
            if let Err(err)=result {
                let _=self.media.engine.stop_presentation(id).await;
                let _=self.net.rpc(&f::phone::LeaveGroupCallPresentation{call}).await;
                return Err(err);
            }
        }
        Ok(())
    }

    async fn switch_identity(&mut self,id:i64)->Result<()>{
        ensure!(self.view.room.aliases.iter().any(|p|p.id().bot_api_dialog_id()==Some(id)),"Этот профиль недоступен");
        if id==self.view.room.join_as {return Ok(());}
        let join_as=self.input_as(id).await?;
        let peer=self.group.parent.context("Чат недоступен")?;
        self.net.rpc(&f::phone::SaveDefaultGroupCallJoinAs{peer:peer.into(),join_as}).await?;
        self.group.transitioning=true;
        self.reset_group_media().await;
        self.leave_group().await?;
        if let Some(old) = self.group.source.take() {
            self.group.retired_sources.insert(old);
            self.group.members.remove(&self.view.room.join_as);
        }
        self.group.recover_after = None;
        self.view.room.join_as=id;
        self.view.room.raised=false;
        if self.view.room.scheduled.is_none(){self.join().await?;}
        self.publish();
        Ok(())
    }

    pub(in crate::telegram::calls) async fn group_control(&mut self,command:Control)->Result<()> {
        let call=self.group.input()?;
        let manager=self.view.room.manager;
        let active=self.initialized;
        let result=match command {
            Control::Muted(false) if self.view.stage != Stage::Connected => return Ok(()),
            Control::Muted(muted) if active=>self.group_mute(muted).await?,
            Control::Camera(on) if active=>self.group_camera(on).await?,
            Control::Share(source) if active=>return self.share(source).await,
            Control::FindInvitees{request,query,offset}=>{
                self.find_invitees(request,query,offset);
                return Ok(());
            }
            Control::Invite{users,add}=>return self.invite_users(users,add).await,
            Control::JoinAs(id)=>{
                if let Err(err)=self.switch_identity(id).await{
                    if self.group.transitioning {self.failed(err);}else{return Err(err);}
                }
                return Ok(());
            }
            Control::Rename(title) if manager && self.view.kind != Kind::Conference=>{
                if title.trim() == self.view.room.title { return Ok(()); }
                ensure!(title.trim().encode_utf16().count()<=40, "Слишком длинное название");
                self.net.rpc(&f::phone::EditGroupCallTitle{call,title:title.trim().to_owned()}).await?
            }
            Control::InviteLink{speaker}=>{
                ensure!(!speaker || manager,"Недостаточно прав");
                let e::phone::ExportedGroupCallInvite::Invite(v)=self.net.rpc(&f::phone::ExportGroupCallInvite{call,can_self_unmute:speaker}).await?;
                self.net.emit(Event::Link(v.link));
                return Ok(());
            }
            Control::Messages(enabled) if self.view.room.can_change_messages=>{
                self.net.rpc(&f::phone::ToggleGroupCallSettings{call,reset_invite_hash:false,join_muted:None,
                    messages_enabled:Some(enabled),send_paid_messages_stars:None}).await?
            }
            Control::JoinMuted(enabled) if self.view.room.can_change_join_muted=>{
                self.net.rpc(&f::phone::ToggleGroupCallSettings{call,reset_invite_hash:false,join_muted:Some(enabled),
                    messages_enabled:None,send_paid_messages_stars:None}).await?
            }
            Control::Message(text) if self.view.room.messages && active=>{
                ensure!(!self.group.paid,"Для отправки сообщения требуется оплата звёздами");
                ensure!(!text.trim().is_empty(),"Сообщение пустое");
                let message=t::TextWithEntities{text:text.trim().to_owned(),entities:vec![]}.into();
                let updates=self.net.rpc(&f::phone::SendGroupCallMessage{
                    call,random_id:Uuid::new_v4().as_u128() as i64,message,allow_paid_stars:None,send_as:None,
                }).await?; 
                self.net.emit(Event::Sent(self.view.token()));
                updates
            }
            Control::EditMember{id,muted,volume} if active=>{
                ensure!(id!=self.view.room.join_as && self.group.members.contains_key(&id),"Участник недоступен");
                self.edit(id,muted,volume.map(|v|v.clamp(1,20_000)),None,None).await?
            }
            Control::Record{start,title,portrait} if active && manager && self.view.kind!=Kind::Conference && self.view.room.scheduled.is_none()=>{
                if start == self.view.room.recording { return Ok(()); }
                let portrait=portrait.filter(|_|start);
                let title=title.map(|value|value.trim().to_owned()).filter(|t|start && !t.is_empty());
                self.net.rpc(&f::phone::ToggleGroupCallRecord{
                    call,start,title,video:portrait.is_some(),video_portrait:portrait,
                }).await?
            }
            Control::StartScheduled if manager && self.view.room.scheduled.is_some()=>{
                self.net.rpc(&f::phone::StartScheduledGroupCall{call}).await?
            }
            Control::Subscribe(subscribed) if self.view.room.scheduled.is_some()=>{
                self.net.rpc(&f::phone::ToggleGroupCallStartSubscription{call,subscribed}).await?
            }
            _=>bail!("Действие недоступно"),
        };
        for update in updates(result) {self.group_update(update).await?;}
        self.publish();
        Ok(())
    }
}

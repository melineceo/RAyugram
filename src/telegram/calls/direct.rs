//! A personal call has a different server id from the user. Never pass an
//! update for a different call (including another device's call) to WebRTC.
use super::*;
use e::PhoneCallDiscardReason as Reason;

#[derive(Default)]
pub(super) struct Direct {
    handle:Option<t::InputPhoneCall>,
    ga_hash:Option<Vec<u8>>,
    early:Vec<Vec<u8>>,
    pub(super) connected:bool,
    timeout:bool,
}

impl Direct {
    pub(super) fn id(&self)->Option<i64>{self.handle.as_ref().map(|h|h.id)}
    fn input(&self)->Result<e::InputPhoneCall>{
        Ok(self.handle.clone().context("Звонок завершён")?.into())
    }
    fn waiting(&mut self,wait:&t::PhoneCallWaiting){
        self.handle=Some(t::InputPhoneCall{id:wait.id,access_hash:wait.access_hash});
    }
    fn queue(&mut self,data:Vec<u8>)->Result<()>{
        ensure!(self.early.len()<64 && data.len()<=65536,"Слишком много ранних пакетов звонка");
        self.early.push(data);
        Ok(())
    }
    pub(super) fn timed_out(&mut self){self.timeout=true;}
}

pub(super) fn incoming_for(req:&t::PhoneCallRequested,owner:i64,now:i64)->bool{
    req.participant_id==owner && req.admin_id>0 && req.admin_id!=owner &&
        req.g_a_hash.len()==32 && i64::from(req.date)+clock::call_timeouts()[1].as_secs() as i64>=now
}

fn protocol()->Result<e::PhoneCallProtocol>{
    let p=ntg::NTgCalls::get_protocol()?;
    Ok(t::PhoneCallProtocol{min_layer:p.min_layer,max_layer:p.max_layer,udp_p2p:p.udp_p2p,
        udp_reflector:p.udp_reflector,library_versions:p.library_versions}.into())
}

fn server(connection:e::PhoneConnection)->Option<ntg::RTCServer>{
    let result=match connection {
        e::PhoneConnection::Webrtc(c)=>ntg::RTCServer{
            id:c.id as u64,ipv4:c.ip,ipv6:c.ipv6,port:c.port.try_into().ok()?,
            username:c.username,password:c.password,turn:c.turn,stun:c.stun,tcp:false,peer_tag:vec![],
        },
        e::PhoneConnection::Connection(c) if c.peer_tag.len()==16=>ntg::RTCServer{
            id:c.id as u64,ipv4:c.ip,ipv6:c.ipv6,port:c.port.try_into().ok()?,
            username:String::new(),password:String::new(),turn:true,stun:false,tcp:c.tcp,peer_tag:c.peer_tag,
        },
        _=>return None,
    };
    (result.port!=0 && [&result.ipv4,&result.ipv6,&result.username,&result.password].iter().all(|s|!s.contains('\0'))).then_some(result)
}

pub(super) async fn busy(net:&Network,req:&t::PhoneCallRequested) {
    let peer=t::InputPhoneCall{id:req.id,access_hash:req.access_hash}.into();
    let client=net.client.clone();
    let video=req.video;
    tokio::spawn(async move{
        let _=client.invoke(&f::phone::DiscardCall{video,peer,duration:0,reason:Reason::Busy,connection_id:0}).await;
    });
}

fn reason(incoming:bool,accepted:bool,timeout:bool,failed:bool)->Reason{
    if failed {Reason::Disconnect}
    else if timeout || (!accepted && !incoming){Reason::Missed}
    else if !accepted {Reason::Busy}
    else {Reason::Hangup}
}

impl Active {
    async fn exchange(&mut self)->Result<Vec<u8>>{
        let config=self.net.rpc(&f::messages::GetDhConfig{version:0,random_length:256}).await?;
        let e::messages::DhConfig::Config(config)=config else {bail!("Telegram не передал параметры шифрования")};
        let params=dh::checked(config.g,config.p,config.random).context("Неверные параметры шифрования")?;
        let id=self.view.peer_id;
        self.media.engine.create_p2p_call(id).await?;
        self.initialized=true;
        Ok(self.media.engine.init_exchange(id,&params,self.direct.ga_hash.as_deref()).await?)
    }

    pub(super) async fn dial(&mut self,peer:PeerRef)->Result<()> {
        let Kind::Direct{video,..}=self.view.kind else {bail!("Неверный тип звонка")};
        ensure!(self.view.peer_id>0 && self.view.peer_id!=self.net.owner && self.view.peer_id%1000!=0,"Звонки недоступны");
        if self.cancelled(){return Ok(());}
        let user=tokio::time::timeout(Duration::from_secs(6),self.net.client.resolve_peer(peer)).await??;
        ensure!(matches!(&user,Peer::User(u) if !u.is_bot() && !u.is_self() && !u.deleted()),"Звонки недоступны");
        if self.cancelled(){return Ok(());}
        self.peer(user);
        self.publish();
        let hash=self.exchange().await?;
        if self.cancelled(){return Ok(());}
        let e::phone::PhoneCall::Call(response)=self.net.rpc(&f::phone::RequestCall{
            video,user_id:peer.into(),random_id:Uuid::new_v4().as_u128() as i32,g_a_hash:hash,protocol:protocol()?,
        }).await?;
        match response.phone_call {
            e::PhoneCall::Waiting(wait) if wait.admin_id==self.net.owner && wait.participant_id==self.view.peer_id=>{
                self.direct.waiting(&wait);
                // Always keep Telegram's handle before honoring a local hangup
                // so finish() can discard an already delivered RequestCall.
                if self.cancelled(){return Ok(());}
                self.stage(if wait.receive_date.is_some_and(|d|d!=0){Stage::Ringing}else{Stage::Waiting});
            }
            e::PhoneCall::Discarded(d)=>self.discarded(d),
            _=>bail!("Абонент недоступен"),
        }
        Ok(())
    }

    pub(super) async fn incoming(&mut self,req:t::PhoneCallRequested)->Result<()>{
        self.direct.handle=Some(t::InputPhoneCall{id:req.id,access_hash:req.access_hash});
        self.direct.ga_hash=Some(req.g_a_hash);
        self.net.rpc(&f::phone::ReceivedCall{peer:self.direct.input()?}).await?;
        self.deadline=Some(Instant::now()+clock::call_timeouts()[1]);
        if let Ok(reference)=self.net.peer(req.admin_id).await &&
            let Ok(Ok(user))=tokio::time::timeout(Duration::from_secs(3),self.net.client.resolve_peer(reference)).await {
            self.peer(user);
        }
        self.publish();
        Ok(())
    }

    pub(super) async fn accept(&mut self)->Result<()>{
        ensure!(self.view.stage==Stage::Incoming,"Звонок завершён");
        self.stage(Stage::Exchanging);
        let g_b=self.exchange().await?;
        if self.cancelled(){return Ok(());}
        let e::phone::PhoneCall::Call(response)=self.net.rpc(&f::phone::AcceptCall{
            peer:self.direct.input()?,g_b,protocol:protocol()?,
        }).await?;
        ensure!(Some(response.phone_call.id())==self.direct.id(),"Идентификатор звонка изменился");
        match response.phone_call {
            e::PhoneCall::Waiting(_)=>(),
            e::PhoneCall::Call(confirmed)=>self.establish(confirmed,None).await?,
            e::PhoneCall::Discarded(d)=>self.discarded(d),
            _=>bail!("Звонок завершён"),
        }
        Ok(())
    }

    fn discarded(&mut self,d:t::PhoneCallDiscarded){
        self.remote_end=true;
        self.stage(if matches!(d.reason,Some(Reason::Busy)){Stage::Busy}else{Stage::Ended});
    }

    pub(super) async fn phone_update(&mut self,update:e::Update)->Result<()>{
        let active=self.direct.id();
        let call=match update {
            e::Update::PhoneCall(u) if Some(u.phone_call.id())==active=>u.phone_call,
            e::Update::PhoneCallSignalingData(u) if Some(u.phone_call_id)==active=>{
                if self.direct.connected {
                    self.media.engine.send_signaling_data(self.view.peer_id,&u.data).await?;
                }else{self.direct.queue(u.data)?;}
                return Ok(());
            }
            _=>return Ok(()),
        };
        let incoming=self.direct.ga_hash.is_some();
        match call {
            e::PhoneCall::Waiting(w) if !incoming && self.view.stage==Stage::Waiting && w.receive_date.is_some_and(|d|d!=0)=>self.stage(Stage::Ringing),
            e::PhoneCall::Accepted(accepted) if !incoming && matches!(self.view.stage,Stage::Waiting|Stage::Ringing)=>{
                ensure!(accepted.admin_id==self.net.owner && accepted.participant_id==self.view.peer_id &&
                    self.direct.handle.as_ref().is_some_and(|h|h.access_hash==accepted.access_hash) &&
                    (1..=256).contains(&accepted.g_b.len()),"Ошибочные параметры звонка");
                self.stage(Stage::Exchanging);
                let auth=self.media.engine.exchange_keys(self.view.peer_id,&accepted.g_b,0).await?;
                if self.cancelled(){return Ok(());}
                let e::phone::PhoneCall::Call(result)=self.net.rpc(&f::phone::ConfirmCall{
                    peer:self.direct.input()?,g_a:auth.g_a_or_b,key_fingerprint:auth.key_fingerprint,protocol:protocol()?,
                }).await?;
                ensure!(Some(result.phone_call.id())==active,"Идентификатор звонка изменился");
                match result.phone_call {
                    e::PhoneCall::Call(confirmed)=>self.establish(confirmed,Some(auth.key_fingerprint)).await?,
                    e::PhoneCall::Discarded(d)=>self.discarded(d),
                    _=>bail!("Не удалось подтвердить звонок"),
                }
            }
            e::PhoneCall::Call(confirmed) if incoming && self.view.stage==Stage::Exchanging=>{
                self.establish(confirmed,None).await?;
            }
            e::PhoneCall::Call(_) | e::PhoneCall::Accepted(_) if self.view.stage==Stage::Incoming=>{
                // Another session answered first. Do not hang up their call.
                self.remote_end=true;
                self.stage(Stage::Ended);
            }
            e::PhoneCall::Discarded(d)=>self.discarded(d),
            e::PhoneCall::Empty(_)=>{self.remote_end=true;self.stage(Stage::Ended);}
            _=>(),
        }
        Ok(())
    }

    async fn establish(&mut self,call:t::PhoneCall,our_fingerprint:Option<i64>)->Result<()>{
        if self.cancelled(){return Ok(());}
        let id=self.view.peer_id;
        let (admin,other)=if self.direct.ga_hash.is_some(){(id,self.net.owner)}else{(self.net.owner,id)};
        ensure!(call.admin_id==admin && call.participant_id==other &&
            self.direct.handle.as_ref().is_some_and(|h|h.id==call.id && h.access_hash==call.access_hash),
            "Данные участников звонка не совпадают");
        if let Some(key)=our_fingerprint {
            ensure!(call.key_fingerprint==key,"Ключи звонка не совпадают");
        }else{
            ensure!((1..=256).contains(&call.g_a_or_b.len()),"Неверный ключ звонка");
            // The engine verifies the original SHA256(g_a) and fingerprint.
            self.media.engine.exchange_keys(id,&call.g_a_or_b,call.key_fingerprint).await?;
        }
        let e::PhoneCallProtocol::Protocol(protocol)=call.protocol;
        let servers=call.connections.into_iter().filter_map(server).collect::<Vec<_>>();
        let params=call.custom_parameters.map(|e::DataJson::Json(s)|s.data);
        ensure!(protocol.library_versions.iter().all(|v|!v.contains('\0')) && params.as_ref().is_none_or(|p|!p.contains('\0')),
            "Неподдерживаемый протокол звонка");
        self.view.fingerprint=self.media.engine.get_emojis_fingerprint(id).await?;
        self.stage(Stage::Connecting);
        self.media.playback(id,&self.prefs).await?;
        if self.cancelled(){return Ok(());}
        (self.view.muted,self.view.camera)=self.view.attempt.media();
        if self.view.camera {self.screen=None; self.view.sharing=false;}
        self.media.capture(id,&self.prefs,self.view.muted,self.view.camera,self.screen.as_deref(),false).await?;
        if self.cancelled(){return Ok(());}
        // NTgCalls' initial remote state is Idling. Only state changes are
        // delivered, so a muted peer sends no initial microphone callback.
        self.view.other_muted=true;
        super::transport::connect(&self.media.engine,id,&servers,&protocol.library_versions,
            call.p2p_allowed,params.as_deref(),self.view.muted).await?;
        self.direct.connected=true;
        for data in self.direct.early.drain(..) {
            self.media.engine.send_signaling_data(id,&data).await?;
        }
        Ok(())
    }

    pub(super) async fn signal_out(&self,data:Vec<u8>)->Result<()> {
        self.net.rpc(&f::phone::SendSignalingData{peer:self.direct.input()?,data}).await?;
        Ok(())
    }
    pub(super) async fn discard(&self)->Result<()> {
        let Kind::Direct{incoming,video}=self.view.kind else{return Ok(())};
        if self.direct.handle.is_none() {return Ok(());}
        self.net.rpc(&f::phone::DiscardCall{
            video,peer:self.direct.input()?,duration:self.view.started.map_or(0,|t| t.elapsed().as_secs() as i32),
            reason:reason(incoming,self.direct.connected || incoming && self.initialized,self.direct.timeout,self.view.error.is_some()),
            connection_id:0,
        }).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expired_and_other_account_rings_are_ignored(){
        let mut req=t::PhoneCallRequested{video:false,id:8,access_hash:2,date:100,admin_id:40,participant_id:30,
            g_a_hash:vec![0;32],protocol:protocol().unwrap()};
        assert!(incoming_for(&req,30,101));
        assert!(!incoming_for(&req,40,101));
        assert!(!incoming_for(&req,30,400));
        req.g_a_hash.clear();
        assert!(!incoming_for(&req,30,101));
    }

    #[test]
    fn discard_reasons_and_signal_bounds(){
        assert!(matches!(reason(true,false,false,false),Reason::Busy));
        assert!(matches!(reason(false,false,false,false),Reason::Missed));
        assert!(matches!(reason(true,false,true,false),Reason::Missed));
        assert!(matches!(reason(false,true,false,false),Reason::Hangup));
        assert!(matches!(reason(true,true,false,true),Reason::Disconnect));
        let mut direct=Direct::default();
        assert!(direct.queue(vec![1;65537]).is_err());
        for _ in 0..64{direct.queue(vec![1]).unwrap();}
        assert!(direct.queue(vec![2]).is_err());
    }

    #[test]
    fn relay_data_is_checked_before_entering_the_native_library(){
        let mut c=t::PhoneConnection{id:1,ip:"127.0.0.1".to_owned(),ipv6:String::new(),
            port:443,tcp:false,peer_tag:vec![8;16]};
        assert!(server(c.clone().into()).is_some());
        c.port=-1;
        assert!(server(c.clone().into()).is_none());
        c.port=443;
        c.ip.push('\0');
        assert!(server(c.into()).is_none());
    }
}

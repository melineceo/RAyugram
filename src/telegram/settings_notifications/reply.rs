//! Window::Notifications::Manager::notificationReplied.
use crate::telegram::{entities,forum,saved};
use grammers_client::Client;
use grammers_session::types::PeerRef;
use grammers_tl_types::{self as tl,enums as e};

#[derive(Clone,Debug)]
pub(crate) struct Reply{
    pub account:i64,
    pub generation:u64,
    pub chat:i64,
    pub message:i32,
    pub forum:Option<i32>,
    pub direct:Option<i64>,
    pub text:String,
    pub silent:bool,
    pub schedule:bool,
}

impl Reply {
    fn request(&self,parent:e::InputPeer,sub:Option<e::InputPeer>,now:i32)->Result<tl::functions::messages::SendMessage,String>{
        let text=crate::text::composer::parse_outgoing(self.text.trim());
        if self.chat==0||self.message<=0||text.text.is_empty()||text.text.encode_utf16().count()>4096{
            return Err("Проверьте длину сообщения.".into());
        }
        let reply=if self.direct.is_some(){
            Some(saved::direct_reply(sub.ok_or("Нет доступа к чату.")?,Some(self.message)))
        }else if self.chat<0{
            forum::reply(self.forum.unwrap_or(forum::GENERAL),Some(self.message))
        }else{None};
        let tags=entities::to_tl(&text);
        Ok(saved::text_request(parent,reply,text.text,tags,self.silent,
            self.schedule.then_some(now.saturating_add(12)),None,uuid::Uuid::new_v4().as_u64_pair().1 as i64,false))
    }

    pub(in crate::telegram) async fn send(&self,client:&Client,peer:Option<PeerRef>,direct:Option<PeerRef>)
        ->Result<Option<crate::model::Message>,String>{
        let peer=peer.filter(|p|p.id.bot_api_dialog_id()==Some(self.chat)).ok_or("Нет доступа к чату.")?;
        let sub=direct.filter(|p|p.id.bot_api_dialog_id()==self.direct).map(Into::into);
        let request=self.request(peer.into(),sub,chrono::Utc::now().timestamp() as i32)?;
        let updates=client.invoke(&request).await.map_err(|e|crate::telegram::rpc_error(&e))?;
        if self.schedule{return Ok(None);}
        let message=saved::sent_from_updates(client,peer,updates,request.random_id).await?;
        Ok(message.map(|raw|{
            let mut msg=crate::telegram::convert_message(&raw);
            msg.outgoing=true;
            msg.topic_peer_id=self.direct;
            msg.forum_topic_id=self.forum;
            msg
        }))
    }
}

#[test]
fn notification_reply_preserves_drafts_silence_and_exact_topic(){
    let mut data=Reply{account:111,generation:4,chat:22,message:54,forum:None,direct:None,text:"  Привет 👋  ".into(),silent:true,schedule:false};
    let make=|r:&Reply|r.request(e::InputPeer::PeerSelf,None,500);
    let r=make(&data).unwrap();
    assert!(!r.clear_draft&&r.silent&&r.allow_paid_stars.is_none()&&r.reply_to.is_none());
    assert_eq!(r.message,"Привет 👋");
    data.chat=-1000000000022;
    data.forum=Some(3);
    data.schedule=true;
    let r=make(&data).unwrap();
    assert_eq!(r.schedule_date,Some(512));
    let Some(e::InputReplyTo::Message(id))=r.reply_to else{panic!("lost reply")};
    assert_eq!((id.reply_to_msg_id,id.top_msg_id),(54,Some(3)));
    data.forum=None;
    data.direct=Some(120);
    assert!(make(&data).is_err());
    let r=data.request(e::InputPeer::PeerSelf,Some(e::InputPeer::PeerSelf),500).unwrap();
    let Some(e::InputReplyTo::Message(id))=r.reply_to else{panic!("lost topic")};
    assert!(id.monoforum_peer_id.is_some());
    data.text=" \n ".into();
    assert!(make(&data).is_err());
}

#[derive(Clone,Copy,PartialEq,Eq,Debug,Default)]
pub(crate) enum Access {
    #[default]
    Denied,
    Allowed,
    Premium,
    Slow,
}
impl Access {
    pub(in crate::telegram) fn for_peer(peer:&grammers_client::peer::Peer)->Self{
        use grammers_client::peer::Peer;
        match peer{
            Peer::User(user)=>match &user.raw{
                e::User::User(u) if !u.deleted&&!u.is_self&&!u.restricted&&u.send_paid_messages_stars.unwrap_or_default()==0=>{
                    if u.contact_require_premium&&!u.contact{Self::Premium}else{Self::Allowed}
                }
                _=>Self::Denied
            },
            Peer::Group(g)=>match &g.raw{
                e::Chat::Chat(c) if !c.left&&!c.deactivated=>Self::Allowed,
                e::Chat::Channel(c) if !c.left&&!c.restricted=>{
                    if c.creator||c.admin_rights.is_some(){Self::Allowed}
                    else if c.gigagroup||c.send_paid_messages_stars.unwrap_or_default()>0{Self::Denied}
                    else if c.slowmode_enabled{Self::Slow}
                    else{Self::Allowed}
                }
                _=>Self::Denied,
            },
            _=>Self::Denied
        }
    }
}

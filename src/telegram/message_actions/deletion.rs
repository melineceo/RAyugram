//! DeleteMessagesBox::revokeText and HistoryItem::canDeleteForEveryone.
//! Keep the exact set being confirmed. In particular, deleting locally in a
//! basic group must not accidentally revoke another participant's messages.
use super::*;
use crate::model::{Chat, ChatKind, Message};
use grammers_session::types::{PeerId, PeerKind};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Limits {
    private: i32,
    groups: i32,
    inbox: bool,
    edit: i32,
}

impl Default for Limits {
    fn default()->Self {
        // mtproto_config.h defaults until help.getConfig completes.
        Self {private:172_800, groups:172_800, inbox:false, edit:172_800}
    }
}
impl From<&tl::types::Config> for Limits {
    fn from(cfg:&tl::types::Config)->Self{
        Self{private:cfg.revoke_pm_time_limit, groups:cfg.revoke_time_limit, inbox:cfg.revoke_pm_inbox, edit:cfg.edit_time_limit}
    }
}

impl Limits {
    /// HistoryItem::allowsEdit and PeerData::canEditMessagesIndefinitely.
    /// In basic groups the exemption for channel editors never applies.
    pub(crate) fn can_edit(self, chat:&Chat, m:&Message,
        rights:crate::telegram::channel_tools::MenuRights, now:i64
    )->bool {
        if m.id<=0 || m.is_service || m.call.is_some() || m.local_deleted || m.edit_forbidden
            || m.is_dice || m.forwarded_from.is_some() || m.invoice.is_some() || m.poll.is_some()
            || m.media.as_ref().is_some_and(|d|d.kind==crate::model::MediaKind::Sticker || d.round || d.geo.is_some()) {
            return false;
        }
        if chat.kind==ChatKind::Saved { return true; }
        let channel=PeerId::from_bot_api_dialog_id(chat.id).is_some_and(|id|id.kind()==PeerKind::Channel);
        let unlimited=channel && if chat.broadcast {rights.edit_messages} else {rights.pin_messages};
        if !unlimited && now.saturating_sub(m.timestamp) >= i64::from(self.edit.max(0)) {return false;}
        if chat.broadcast {rights.edit_messages || m.outgoing && rights.post_messages} else {m.outgoing}
    }
}

#[derive(Clone,Debug,PartialEq,Eq)]
pub(crate) struct Plan {
    pub chat:i64,
    pub ids:Vec<i32>,
    pub revocable:Vec<i32>,
    pub channel:bool,
    bot:bool,
}
impl Plan {
    pub fn new<'a>(chat:&Chat,messages:impl IntoIterator<Item=&'a Message>,limits:Limits,other_group_messages:bool,now:i64)->Option<Self>{
        let channel=PeerId::from_bot_api_dialog_id(chat.id)?.kind()==PeerKind::Channel;
        let mut all=BTreeSet::new();
        let mut can=Vec::new();
        let mut own=Vec::new();
        for m in messages{
            if m.id<=0||m.local_deleted||m.is_service||m.forum_topic_id==Some(m.id)||!all.insert(m.id)||all.len()>100{return None;}
            if channel||chat.kind==ChatKind::Saved{continue;}
            let age=now.saturating_sub(m.timestamp);
            let allowed=match chat.kind{
                ChatKind::Private=> !chat.bot&&age<i64::from(limits.private)
                    &&(!m.is_dice||age>=86400)&&(m.outgoing||limits.inbox),
                ChatKind::Group=>age<i64::from(limits.groups)&&(m.outgoing||other_group_messages),
                _=>false,
            };
            if allowed{
                can.push(m.id);
                if m.outgoing{own.push(m.id);}
            }
        }
        if all.is_empty(){return None;}
        // A mixed selection offers "Unsend my messages", never a broader
        // revocation for everyone than is spelled out by that checkbox.
        let mut revocable=if can.len()==all.len(){can}else{own};
        revocable.sort_unstable();
        Some(Self{chat:chat.id,ids:all.into_iter().collect(),revocable,channel,bot:chat.kind==ChatKind::Private&&chat.bot})
    }
    fn batches(&self,revoke:bool)->Option<Vec<(bool,Vec<i32>)>>{
        if self.ids.is_empty()||self.ids.len()>100||self.ids[0]<=0||!self.ids.windows(2).all(|w|w[0]<w[1])
            ||self.channel!=(PeerId::from_bot_api_dialog_id(self.chat)?.kind()==PeerKind::Channel){return None;}
        if self.bot&&self.chat>0{return Some(vec![(true,self.ids.clone())]);}
        if !revoke||self.channel {return Some(vec![(false,self.ids.clone())]);}
        let (both,local):(Vec<_>,Vec<_>)=self.ids.iter().copied().partition(|id|self.revocable.binary_search(id).is_ok());
        if both.is_empty() || both!=self.revocable{return None;}
        let mut result=vec![(true,both)];
        if !local.is_empty(){result.push((false,local));}
        Some(result)
    }
}

pub(crate) struct Request {
    pub account:i64, pub generation:u64, pub plan:Plan, pub revoke:bool
}

pub(in crate::telegram) async fn send(client:&Client,peer:Option<PeerRef>,req:&Request,events:&crate::telegram::EventSender,current:impl Fn()->bool) {
    use crate::telegram::Event;
    let chat=req.plan.chat;
    let fail=|ids:&[i32],error:String|{
        if current(){
            for &id in ids {
                events.send(Event::MessageActionFailed{chat_id:chat,message_id:id,error:error.clone()});
            }
        }
    };
    let Some((peer,batches))=peer.filter(|p|p.id.bot_api_dialog_id()==Some(chat)).zip(req.plan.batches(req.revoke)) else{
        fail(&req.plan.ids,"Чат ещё не синхронизирован".into());return;
    };
    for (revoke,ids) in batches {
        if !current(){return;}
        let result=if req.plan.channel {
            client.invoke(&tl::functions::channels::DeleteMessages{channel:peer.into(),id:ids.clone()}).await
        } else{
            client.invoke(&tl::functions::messages::DeleteMessages{revoke,id:ids.clone()}).await
        };
        if !current(){return;}
        match result {
            Ok(_)=>{events.send(Event::MessagesDeleted{chat_id:Some(chat),ids});}
            Err(e)=>fail(&ids,crate::telegram::rpc_error(&e)),
        }
    }
}

#[cfg(test)]
mod tests{
 use super::*;
 use crate::app::history_test_message;
 #[test]
 fn edit_time_exemption_requires_saved_or_matching_channel_rights(){
    let mut chat=crate::ui::chats::tests::private_chat(24);
    let mut m=history_test_message(15);
    m.outgoing=true;
    m.timestamp=20;
    let limits=Limits{edit:30,..Limits::default()};
    let mut rights=crate::telegram::channel_tools::MenuRights::default();
    rights.pin_messages=true;
    assert!(limits.can_edit(&chat,&m,rights,49));
    assert!(!limits.can_edit(&chat,&m,rights,50));
    chat.kind=ChatKind::Group;
    chat.id=-23;
    assert!(!limits.can_edit(&chat,&m,rights,51));
    chat.id=-1_000_000_000_023;
    assert!(limits.can_edit(&chat,&m,rights,51));
    m.outgoing=false;
    assert!(!limits.can_edit(&chat,&m,rights,51));
    chat.broadcast=true;
    rights.post_messages=true;
    assert!(!limits.can_edit(&chat,&m,rights,49));
    rights.edit_messages=true;
    assert!(limits.can_edit(&chat,&m,rights,51));
    chat.kind=ChatKind::Saved;
    assert!(limits.can_edit(&chat,&m,Default::default(),51));
    m.edit_forbidden=true;
    assert!(!limits.can_edit(&chat,&m,rights,21));
 }
 #[test]
 fn invalid_ids_and_unchecked_messages_cannot_be_revoked(){
    let mut plan=Plan{chat:-83,ids:vec![5,9,12],revocable:vec![5,12],channel:false,bot:false};
    assert_eq!(plan.batches(true),Some(vec![(true,vec![5,12]),(false,vec![9])]));
    assert_eq!(plan.batches(false),Some(vec![(false,vec![5,9,12])]));
    plan.revocable=vec![5,13];
    assert_eq!(plan.batches(true),None);
    plan.channel=true;
    assert_eq!(plan.batches(false),None);
    plan.chat=-1_000_000_000_042;
    assert_eq!(plan.batches(true),Some(vec![(false,vec![5,9,12])]));
    plan.ids=vec![1,1];
    assert!(plan.batches(false).is_none());
    plan.ids=(1..=101).collect();
    assert!(plan.batches(false).is_none());
 }
 #[test]
 fn revoke_window_includes_authority_and_ends_on_server_boundary(){
    let mut c=crate::ui::chats::tests::private_chat(24);
    let mut m=history_test_message(3);
    let mut other=history_test_message(4);
    m.timestamp=10;
    m.outgoing=true;
    other.timestamp=10;
    let limits=Limits{private:100000,groups:10,inbox:true,..Limits::default()};
    let plan=|c:&Chat,m:&Message,t,admin|Plan::new(c,[&other,m],limits,admin,t).unwrap().revocable;
    assert_eq!(plan(&c,&m,11,false),[3,4]);
    m.is_dice=true;
    assert!(plan(&c,&m,11,false).is_empty());
    assert_eq!(plan(&c,&m,86410,false),[3,4]);
    c.bot=true;
    assert!(plan(&c,&m,86410,false).is_empty());
    c.kind=ChatKind::Group;
    c.id=-67;
    assert_eq!(plan(&c,&m,19,false),[3]);
    assert_eq!(plan(&c,&m,19,true),[3,4]);
    assert!(plan(&c,&m,20,true).is_empty());
    c.id=-1_000_000_000_123;
    assert!(plan(&c,&m,19,true).is_empty());
 }
}

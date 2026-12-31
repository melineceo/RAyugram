//! account.getNotifyExceptions is separate from getDialogs. In particular,
//! an explicit mute_until = 0 is an exception, not an inherited setting.
use super::Category;
use super::super::{channel_tools::{self,Tone},discovery_chat,peer_id};
use crate::model::{Chat,ChatKind};
use grammers_client::{Client,peer::Peer};
use grammers_tl_types::{functions::account as rpc,enums as e,types as t};
use std::collections::HashMap;

#[derive(Clone,Debug)]
pub(crate) struct Entry{
    pub chat:Chat,
    pub until:i32,
    pub tone:Option<Tone>,
}

impl Category {
    pub(crate) fn for_chat(chat:&Chat)->Self {
        match chat.kind{
            ChatKind::Channel if chat.broadcast=>Self::Channels,
            ChatKind::Group|ChatKind::Channel=>Self::Groups,
            _=>Self::Private,
        }
    }
}

pub(in crate::telegram) fn eligible(peer:&Peer)->bool{
    match peer {
        Peer::User(u)=>matches!(&u.raw,e::User::User(v) if !v.deleted&&!u.is_self()),
        Peer::Group(g)=>matches!(&g.raw,e::Chat::Chat(v) if !v.deactivated)
            ||matches!(&g.raw,e::Chat::Channel(_)),
        Peer::Channel(_)=>true,
        Peer::Community(_)=>false,
    }
}

pub(crate) struct Loaded {
    pub peers: Vec<Peer>,
    pub rows: Vec<Entry>,
}

fn exception(update:e::Update)->Option<(i64,(i32,Option<Tone>))>{
    let e::Update::NotifySettings(u)=update else{return None};
    let e::NotifyPeer::Peer(p)=u.peer else{return None};
    let e::PeerNotifySettings::Settings(s)=u.notify_settings;
    Some((peer_id(&p.peer),(s.mute_until?,s.other_sound.as_ref().map(|v|Tone::from_raw(Some(v))))))
}

fn request(category:Category)->rpc::GetNotifyExceptions{
    rpc::GetNotifyExceptions{compare_sound:false,compare_stories:false,peer:Some(category.peer())}
}

pub(crate) async fn load(client:&Client,category:Category)->Result<Loaded,String>{
    let result=client.invoke(&request(category)).await.map_err(|e|super::super::rpc_error(&e))?;
    let (updates,mut users,mut chats)=match result{
        e::Updates::Updates(r)=>(r.updates,r.users,r.chats),
        e::Updates::Combined(r)=>(r.updates,r.users,r.chats),
        _=>return Err("Не удалось получить исключения.".into()),
    };
    let mut values:HashMap<_,_>=updates.into_iter().filter_map(exception).collect();
    users.retain(|user|matches!(user,e::User::User(v) if !v.deleted&&!v.is_self));
    chats.retain(|chat|matches!(chat,e::Chat::Chat(v) if !v.deactivated)||matches!(chat,e::Chat::Channel(_)));
    let mut peers=channel_tools::peer_list(client,users,chats);
    let mut rows=Vec::new();
    peers.retain(|peer|{
        if !eligible(peer){return false}
        let Some(id)=peer.id().bot_api_dialog_id()else{return false};
        let Some((until,tone))=values.remove(&id)else{return false};
        let chat=discovery_chat(peer,channel_tools::peer_name(peer));
        if Category::for_chat(&chat)!=category||chat.community{return false}
        rows.push(Entry{chat,until,tone});
        true
    });
    Ok(Loaded{peers,rows})
}

pub(in crate::telegram) fn reset()->t::InputPeerNotifySettings{
    t::InputPeerNotifySettings{
        show_previews:None,silent:None,mute_until:None,sound:None,
        stories_muted:None,stories_hide_sender:None,stories_sound:None,
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn exception_scope_and_reset_never_change_account_defaults(){
        assert!(matches!(request(Category::Channels).peer,Some(e::InputNotifyPeer::InputNotifyBroadcasts)));
        assert!(matches!(request(Category::Private).peer,Some(e::InputNotifyPeer::InputNotifyUsers)));
        let groups=request(Category::Groups);
        assert!(matches!(groups.peer,Some(e::InputNotifyPeer::InputNotifyChats)));
        assert!(!groups.compare_sound&&!groups.compare_stories);
        let cleared=reset();
        assert!(cleared.mute_until.is_none()&&cleared.sound.is_none()&&cleared.silent.is_none());
        assert!(cleared.stories_sound.is_none()&&cleared.stories_muted.is_none());
    }
}

//! Personal call history from Telegram service messages.

use std::collections::{HashMap, HashSet};

use grammers_client::{Client, peer::Peer};
use grammers_mtsender::InvocationError;
use grammers_session::types::PeerId;
use grammers_tl_types as tl;
use super::{Event, EventSender, search};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Incoming,
    Outgoing,
    Missed,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub chat_id: i64,
    pub message_id: i32,
    pub timestamp: i64,
    pub direction: Direction,
    pub video: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub peers: HashMap<i64, Peer>,
    pub entries: Vec<Entry>,
    pub next_offset: Option<i32>,
}

#[derive(Default)]
pub struct State {
    pub open: bool,
    pub pending: Option<u64>,
    pub page: Page,
    pub live_updates: Vec<i64>,
    pub error: Option<String>,
}

impl State {
    pub fn receive(&mut self, request_id: u64, result: Result<Page, String>) {
        if self.pending != Some(request_id) {
            return;
        }
        self.pending = None;
        match result {
            Ok(page) => {
                let mut seen: HashSet<_> = self
                    .page
                    .entries
                    .iter()
                    .map(|entry| (entry.chat_id, entry.message_id))
                    .collect();
                self.page.entries.extend(
                    page.entries
                        .into_iter()
                        .filter(|entry| seen.insert((entry.chat_id, entry.message_id))),
                );
                self.page.peers.extend(page.peers);
                self.page.next_offset = page.next_offset;
            }
            Err(error) => self.error = Some(error),
        }
    }
}

fn direction(outgoing: bool, missed: bool) -> Direction {
    if outgoing {
        Direction::Outgoing
    } else if missed {
        Direction::Missed
    } else {
        Direction::Incoming
    }
}

mod history;
pub(crate) use history::Call;

pub async fn fetch(client: &Client, offset_id: i32) -> Result<Page, InvocationError> {
    let result = client
        .invoke(&tl::functions::messages::Search {
            peer: tl::enums::InputPeer::Empty,
            q: String::new(),
            from_id: None,
            saved_peer_id: None,
            saved_reaction: None,
            top_msg_id: None,
            filter: tl::types::InputMessagesFilterPhoneCalls { missed: false }.into(),
            min_date: 0,
            max_date: 0,
            offset_id,
            add_offset: 0,
            limit: if offset_id == 0 { 100 } else { 20 },
            max_id: 0,
            min_id: 0,
            hash: 0,
        })
        .await?;
    let (messages, users, chats, has_more) = match result {
        tl::enums::messages::Messages::Messages(data) => {
            (data.messages, data.users, data.chats, false)
        }
        tl::enums::messages::Messages::Slice(data) => (data.messages, data.users, data.chats, true),
        tl::enums::messages::Messages::ChannelMessages(data) => {
            (data.messages, data.users, data.chats, true)
        }
        tl::enums::messages::Messages::NotModified(_) => return Ok(Page::default()),
    };
    let peers = users
        .into_iter()
        .map(|user| Peer::User(grammers_client::peer::User::from_raw(client, user)))
        .chain(chats.into_iter().map(|chat| Peer::from_raw(client, chat)))
        .filter_map(|peer| peer.id().bot_api_dialog_id().map(|id| (id, peer)))
        .collect();
    let mut next_offset = None;
    let mut entries = Vec::new();
    for message in messages {
        let id = match &message {
            tl::enums::Message::Empty(raw) => raw.id,
            tl::enums::Message::Message(raw) => raw.id,
            tl::enums::Message::Service(raw) => raw.id,
        };
        if has_more && id > 0 && (offset_id == 0 || id < offset_id) {
            next_offset = Some(id);
        }
        let tl::enums::Message::Service(raw) = message else {
            continue;
        };
        let Some(call) = Call::from_action(&raw.action) else {
            continue;
        };
        if let Some(chat_id) = PeerId::from(raw.peer_id).bot_api_dialog_id() {
            entries.push(Entry {
                chat_id,
                message_id: raw.id,
                timestamp: i64::from(raw.date),
                direction: direction(raw.out, call.missed()),
                video: call.video,
            });
        }
    }
    Ok(Page {
        entries,
        peers,
        next_offset,
    })
}

/// Keep "no selection" distinct from clearing every call. Only a confirmed
/// Clear action is ever allowed to invoke DeletePhoneCallHistory.
pub enum Action {
    Clear { revoke: bool },
    Remove { peer: i64, ids: Vec<i32>, revoke: bool },
    Search(String,search::ChatType),
    CreateLink,
    Resolve(tl::enums::InputGroupCall),
}

#[derive(Debug,Clone)]
pub enum Outcome {
    Removed,
    Found(Vec<Peer>),
    Link(String,Box<tl::types::GroupCall>),
    Resolved { call:Option<Box<tl::types::GroupCall>>, participants:Vec<Peer> },
}

fn delete_batches(peer: i64, ids: Vec<i32>, revoke: bool) -> anyhow::Result<Vec<tl::functions::messages::DeleteMessages>> {
    anyhow::ensure!(peer>0 && !ids.is_empty() && ids.iter().all(|id|*id>0),"Некорректный список звонков");
    Ok(ids.chunks(100).map(|chunk| tl::functions::messages::DeleteMessages{revoke,id:chunk.to_vec()}).collect())
}

fn create_link() -> tl::functions::phone::CreateConferenceCall {
    tl::functions::phone::CreateConferenceCall{
        join:false, muted:false, video_stopped:false, random_id:uuid::Uuid::new_v4().as_u128() as i32,
        public_key:None,block:None,params:None,
    }
}

pub(super) async fn execute(client:&Client,events:&EventSender,action:Action)->anyhow::Result<Outcome>{
    use tl::{enums as e, functions as f};
    match action {
        Action::Search(query,chat_type)=>{
            let request=search::Request{scope:search::Scope::Chats,chat:None,query,
                chat_type,include_archived:true,saved_tag:None};
            let mut page=search::search_peers(client,&request).await?;
            Ok(Outcome::Found(page.my_chats.into_iter().chain(page.found_chats)
                .filter_map(|id|page.peers.remove(&id)).collect()))
        }
        Action::Resolve(call)=>{
            // Resolving an invite is read-only, including for an empty conference.
            let e::phone::GroupCall::Call(data)=client.invoke(&f::phone::GetGroupCall{call,limit:5}).await?;
            let call=match data.call {
                e::GroupCall::Call(c) if c.conference=>Some(Box::new(c)),
                e::GroupCall::Discarded(_)=>None,
                _=>anyhow::bail!("Ссылка не относится к групповому звонку"),
            };
            let mut peers=super::saved::peer_map(client,data.users,data.chats);
            let participants=data.participants.into_iter().filter_map(|entry|{
                let e::GroupCallParticipant::Participant(p)=entry;
                if p.left{return None;}
                peers.remove(&PeerId::from(p.peer).bot_api_dialog_id()?)
            }).collect();
            Ok(Outcome::Resolved{call,participants})
        }
        Action::CreateLink=>{
            let updates=super::calls::group::updates(client.invoke(&create_link()).await?);
            let call=updates.into_iter().find_map(|update|match update{
                e::Update::GroupCall(value)=>match value.call{
                    e::GroupCall::Call(call) if call.conference=>Some(call),
                    _=>None,
                },
                _=>None,
            }).ok_or_else(||anyhow::anyhow!("Telegram не вернул созданный звонок"))?;
            let url=call.invite_link.clone().filter(|v|!v.is_empty()).ok_or_else(||anyhow::anyhow!("Telegram не вернул ссылку на звонок"))?;
            Ok(Outcome::Link(url,Box::new(call)))
        }
        Action::Remove{peer,ids,revoke}=>{
            for batch in delete_batches(peer,ids,revoke)? {
                client.invoke(&batch).await?;
                events.send(Event::MessagesDeleted{chat_id:Some(peer),ids:batch.id});
            }
            Ok(Outcome::Removed)
        }
        Action::Clear{revoke}=>{
            loop {
                let e::messages::AffectedFoundMessages::Messages(page)=client.invoke(
                    &f::messages::DeletePhoneCallHistory{revoke}).await?;
                // Apply each acknowledged page immediately even if a later page fails.
                let empty=page.messages.is_empty();
                events.send(Event::MessagesDeleted{chat_id:None,ids:page.messages});
                if page.offset<=0 {break;}
                anyhow::ensure!(!empty,"Telegram не подтвердил очистку журнала звонков");
            }
            Ok(Outcome::Removed)
        }
    }
}

#[cfg(test)]
#[test]
fn remove_is_never_clear_and_link_does_not_join() {
    assert!(delete_batches(5,vec![],true).is_err());
    assert!(delete_batches(-5,vec![10],false).is_err());
    assert!(delete_batches(5,vec![0],true).is_err());
    let ids:Vec<_>=(1..=205).collect();
    let batches=delete_batches(5,ids.clone(),false).unwrap();
    assert_eq!(batches.len(),3);
    assert!(batches.iter().all(|batch|!batch.revoke && batch.id.len()<=100));
    assert_eq!(batches.into_iter().flat_map(|batch|batch.id).collect::<Vec<_>>(),ids);
    assert!(delete_batches(5,vec![7,8],true).unwrap()[0].revoke);
    let link=create_link();
    assert!(!link.join && link.params.is_none() && link.public_key.is_none() && link.block.is_none());
}

#[cfg(test)]
#[test]
fn missed_or_busy_is_incoming_only() {
    assert_eq!(direction(true, true), Direction::Outgoing);
    assert_eq!(direction(false, true), Direction::Missed);
    assert_eq!(direction(false, false), Direction::Incoming);
}

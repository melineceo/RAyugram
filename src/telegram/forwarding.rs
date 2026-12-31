//! Validate all sources against the current Telegram session before even
//! sending a comment. A cached download is never uploaded as a substitute
//! for a protected, removed or replaced message.
use super::{
    Client, Event, EventSender, PeerId, PeerRef, SqliteSession, chat_and_message, convert_message,
    extras, rpc_error, story_peer, tl,
};
use crate::text::entities::TextWithEntities;
use std::collections::{HashMap, HashSet};
pub(crate) mod links;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source {
    pub chat: i64,
    pub message: i32,
    pub media: Option<i64>,
}
/// ShareBox keeps each recipient's selected topic and notification policy.
#[derive(Clone, Debug)]
pub(crate) struct Timed {
    pub seconds: i32,
    pub targets: Vec<links::Target>,
}

#[derive(Clone, Debug)]
pub struct Request {
    pub author: Option<super::channel_tools::send_as::Author>,
    pub account: i64,
    pub generation: u64,
    pub token: u64,
    pub sources: Vec<Source>,
    pub destinations: Vec<i64>,
    pub topic: Option<i32>,
    pub direct: Option<tl::enums::InputPeer>,
    pub comment: TextWithEntities,
    pub silent: bool,
    pub schedule: Option<i32>,
    pub repeat: Option<i32>,
    pub hide_author: bool,
    pub hide_caption: bool,
    pub timed: Option<Timed>,
}

impl Request {
    pub(super) fn peers(&self) -> impl Iterator<Item = i64> + '_ {
        self.sources
            .iter()
            .map(|s| s.chat)
            .chain(self.destinations.iter().copied())
    }
    fn validate(&self) -> Result<(), String> {
        if self.author.is_some()
            && (self.destinations.len() != 1 || self.timed.is_some() || self.direct.is_some())
        {
            return Err("Проверьте, от чьего имени отправляется сообщение.".into());
        }
        let mut seen = HashSet::new();
        let mut dest = HashSet::new();
        if self.sources.is_empty()
            || self.sources.len() > 100
            || self.destinations.is_empty()
            || self.destinations.len() > 100
            || self
                .sources
                .iter()
                .any(|s| s.chat == 0 || s.message <= 0 || !seen.insert((s.chat, s.message)))
            || self
                .destinations
                .iter()
                .any(|id| *id == 0 || !dest.insert(*id))
            || self
                .topic
                .is_some_and(|topic| topic <= 0 || self.destinations.len() != 1)
            || (self.direct.is_some() && (self.topic.is_some() || self.destinations.len() != 1))
            || self.repeat.is_some_and(|p| {
                self.schedule.is_none_or(|t| t <= 0 || t == 0x7ffffffe)
                    || ![1, 7, 14, 30, 91, 182, 365]
                        .into_iter()
                        .any(|d| p == d * 86400)
            })
            || self.timed.as_ref().is_some_and(|t| {
                t.seconds < 0
                    || self.sources.len() != 1
                    || self.sources[0].media.is_none()
                    || self.direct.is_some()
                    || self.topic.is_some()
                    || t.targets.len() != self.destinations.len()
                    || t.targets
                        .iter()
                        .zip(&self.destinations)
                        .any(|(target, id)| {
                            target.chat != *id
                                || matches!(target.thread,links::Thread::Topic(n) if n<=0)
                                || matches!(
                                    target.thread,
                                    links::Thread::Inbox(tl::enums::InputPeer::Empty)
                                )
                        })
            })
            || self.comment.text.encode_utf16().count() > 4096
        {
            return Err("Не удалось подготовить пересылку.".into());
        }
        Ok(())
    }

    // Keep source order. Merging non-adjacent runs of one chat would
    // reorder a selection from several conversations.
    fn groups(&self) -> impl Iterator<Item = &[Source]> {
        self.sources.chunk_by(|a, b| a.chat == b.chat)
    }
    fn raw(
        &self,
        from: PeerRef,
        to: PeerRef,
        group: &[Source],
    ) -> tl::functions::messages::ForwardMessages {
        let mut request = extras::repeat_request(
            from,
            extras::Repeat {
                chat: group[0].chat,
                message: group[0].message,
                topic: self.topic,
                reply: None,
                silent: self.silent,
                no_quote: self.hide_author || self.hide_caption,
                schedule: self.schedule,
            },
        );
        request.to_peer = to.into();
        request.reply_to = self
            .direct
            .clone()
            .map(|monoforum_peer_id| tl::types::InputReplyToMonoForum { monoforum_peer_id }.into());
        request.id = group.iter().map(|s| s.message).collect();
        request.random_id = group
            .iter()
            .map(|_| uuid::Uuid::new_v4().as_u128() as i64)
            .collect();
        request.drop_media_captions = self.hide_caption;
        request.schedule_repeat_period = self.repeat;
        request.video_timestamp = self.timed.as_ref().map(|item| item.seconds);
        request
    }
}

fn matches(source: &Source, peer: i64, m: &crate::model::Message) -> bool {
    source.chat == peer
        && source.message == m.id
        && !m.no_forwards
        && !m.is_service
        && !m.local_deleted
        && m.media
            .as_ref()
            .is_none_or(|media| media.ttl_seconds.is_none() && !media.archived)
        && source
            .media
            .is_none_or(|id| m.media.as_ref().is_some_and(|media| media.id == id))
}

fn report(event: &EventSender, m: &super::TelegramMessage) {
    if let Some((chat, message)) = chat_and_message(m, None) {
        event.send(Event::NewMessage {
            chat,
            message,
            notification: None,
        });
    }
}

pub(super) async fn send(
    client: &Client,
    session: &SqliteSession,
    events: &EventSender,
    request: &Request,
    mut peers: HashMap<i64, PeerRef>,
    current: impl Fn() -> bool,
) -> Result<(), String> {
    request.validate()?;
    let send_as = super::channel_tools::send_as::input(
        request.author, request.account, request.generation, request.destinations[0], request.direct.is_some(),
    )?;
    let ensure = || {
        if current() {
            Ok(())
        } else {
            Err("Сеанс изменился.".to_owned())
        }
    };
    for id in request.peers() {
        ensure()?;
        if !peers.contains_key(&id) {
            let peer = if id == request.account {
                PeerRef {
                    id: PeerId::self_user(),
                    auth: Default::default(),
                }
            } else {
                story_peer(session, None, id)
                    .await
                    .map_err(|_| "Чат ещё не синхронизирован".to_owned())?
            };
            peers.insert(id, peer);
        }
    }
    for group in request.groups() {
        ensure()?;
        let ids = group.iter().map(|s| s.message).collect::<Vec<_>>();
        let items = client
            .get_messages_by_id(peers[&group[0].chat], &ids)
            .await
            .map_err(|e| rpc_error(&e))?;
        if items.len() != group.len()
            || !group.iter().zip(&items).all(|(source, item)| {
                item.as_ref().is_some_and(|m| {
                    m.peer_id().bot_api_dialog_id().is_some_and(|id| {
                        let message = convert_message(m);
                        matches(source, id, &message)
                            && request.timed.as_ref().is_none_or(|timed| {
                                message.web_page.is_none()
                                    && message.media.as_ref().is_some_and(|media| {
                                        media.kind == crate::model::MediaKind::Video
                                            && !media.round
                                            && media.duration.is_none_or(|length| {
                                                f64::from(timed.seconds) <= length.ceil()
                                            })
                                    })
                            })
                    })
                })
            })
        {
            return Err("Это сообщение больше нельзя переслать.".into());
        }
    }
    let mut accepted = false;
    let outcome = async {
        for (index, id) in request.destinations.iter().enumerate() {
            let customized = request.timed.as_ref().map(|timed| {
                let mut target_request = request.clone();
                let target = &timed.targets[index];
                target_request.silent = target.silent;
                match &target.thread {
                    links::Thread::Chat => (),
                    links::Thread::Topic(topic) => target_request.topic = Some(*topic),
                    links::Thread::Inbox(peer) => target_request.direct = Some(peer.clone()),
                }
                target_request
            });
            let request = customized.as_ref().unwrap_or(request);
            let target = peers[id];
            if !request.comment.text.is_empty() {
                ensure()?;
                let schedule = request
                    .schedule
                    .and_then(|timestamp| u64::try_from(timestamp).ok())
                    .map(|s| std::time::UNIX_EPOCH + std::time::Duration::from_secs(s));
                let reply = request
                    .direct
                    .clone()
                    .map(|monoforum_peer_id| {
                        tl::types::InputReplyToMonoForum { monoforum_peer_id }.into()
                    })
                    .or_else(|| request.topic.and_then(|id| super::forum::reply(id, None)));
                let sent = super::saved::send_thread_text_with_repeat(
                    client,
                    target,
                    request.comment.clone(),
                    reply,
                    schedule,
                    request.silent,
                    None,
                    request.repeat,
                    send_as.clone(),
                )
                .await?;
                accepted = true;
                if schedule.is_none()
                    && let Some(m) = sent
                {
                    report(events, &m);
                }
            }
            for group in request.groups() {
                ensure()?;
                let mut raw = request.raw(peers[&group[0].chat], target, group);
                raw.send_as = send_as.clone();
                let response = client.invoke(&raw).await.map_err(|e| rpc_error(&e))?;
                accepted = true;
                if request.schedule.is_some() {
                    continue;
                }
                let updates = match response {
                    tl::enums::Updates::Updates(data) => data.updates,
                    tl::enums::Updates::Combined(data) => data.updates,
                    tl::enums::Updates::UpdateShort(data) => vec![data.update],
                    _ => Vec::new(),
                };
                let mut ids = updates
                    .iter()
                    .filter_map(|update| match update {
                        tl::enums::Update::MessageId(item)
                            if raw.random_id.contains(&item.random_id) =>
                        {
                            Some(item.id)
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                ids.sort_unstable();
                ids.dedup();
                if !ids.is_empty()
                    && current()
                    && let Ok(items) = client.get_messages_by_id(target, &ids).await
                {
                    for item in items.into_iter().flatten() {
                        report(events, &item);
                    }
                }
            }
        }
        Ok::<_, String>(())
    }
    .await;
    outcome.map_err(|e| {
        if accepted {
            format!(
                "Пересылка выполнена частично. Проверьте историю перед повторной отправкой. {e}"
            )
        } else {
            e
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn batch() -> Request {
        Request {
            author: None,
            account: 10,
            generation: 1,
            token: 2,
            sources: vec![
                Source {
                    chat: 15,
                    message: 7,
                    media: None,
                },
                Source {
                    chat: 15,
                    message: 8,
                    media: None,
                },
                Source {
                    chat: 16,
                    message: 7,
                    media: Some(100),
                },
                Source {
                    chat: 15,
                    message: 9,
                    media: None,
                },
            ],
            destinations: vec![18],
            topic: Some(33),
            direct: None,
            comment: Default::default(),
            silent: true,
            schedule: Some(12345),
            repeat: Some(86400),
            hide_author: false,
            hide_caption: true,
            timed: None,
        }
    }
    #[test]
    fn forward_batches_preserve_order_metadata_and_never_pay() {
        let r = batch();
        assert!(r.validate().is_ok());
        let groups = r.groups().collect::<Vec<_>>();
        assert_eq!(
            groups.iter().map(|s| s.len()).collect::<Vec<_>>(),
            [2, 1, 1]
        );
        let peer = |id| PeerRef {
            id: PeerId::user(id).unwrap(),
            auth: Default::default(),
        };
        let raw = r.raw(peer(15), peer(18), groups[0]);
        assert_eq!(raw.id, [7, 8]);
        assert_eq!(raw.random_id.len(), 2);
        assert_ne!(raw.random_id[0], raw.random_id[1]);
        assert_eq!(raw.from_peer, peer(15).into());
        assert_eq!(raw.to_peer, peer(18).into());
        assert!(raw.silent && raw.drop_author && raw.drop_media_captions);
        assert_eq!((raw.top_msg_id, raw.schedule_date), (Some(33), Some(12345)));
        assert_eq!(raw.schedule_repeat_period, Some(86400));
        assert!(!raw.allow_paid_floodskip && raw.allow_paid_stars.is_none());
    }
    #[test]
    fn timed_forward_attaches_timestamp_only_to_one_revalidated_video() {
        let mut r = batch();
        r.topic = None;
        r.timed = Some(Timed {
            seconds: 11,
            targets: vec![links::Target {
                chat: 18,
                thread: links::Thread::Chat,
                silent: true,
            }],
        });
        assert!(r.validate().is_err());
        r.sources = vec![r.sources[2]];
        assert!(r.validate().is_ok());
        let peer = |id| PeerRef {
            id: PeerId::user(id).unwrap(),
            auth: Default::default(),
        };
        let raw = r.raw(peer(16), peer(18), &r.sources);
        assert_eq!(raw.video_timestamp, Some(11));
        assert!(raw.allow_paid_stars.is_none());
        r.timed.as_mut().unwrap().seconds = -1;
        assert!(r.validate().is_err());
        r.timed.as_mut().unwrap().seconds = 0;
        r.destinations = vec![22];
        assert!(r.validate().is_err());
    }
    #[test]
    fn channel_inbox_uses_an_explicit_peer_never_a_forum_topic() {
        let mut request = batch();
        let peer = PeerRef {
            id: PeerId::user(99).unwrap(),
            auth: Default::default(),
        };
        request.direct = Some(peer.into());
        assert!(request.validate().is_err());
        request.topic = None;
        assert!(request.validate().is_ok());
        let raw = request.raw(peer, peer, &request.sources[..1]);
        assert!(raw.top_msg_id.is_none());
        assert_eq!(
            raw.reply_to,
            Some(
                tl::types::InputReplyToMonoForum {
                    monoforum_peer_id: peer.into()
                }
                .into()
            )
        );
        request.destinations.push(17);
        assert!(request.validate().is_err());
    }
    #[test]
    fn reject_empty_mixed_topic_or_duplicate_requests_before_rpc() {
        let mut batch = batch();
        batch.destinations.push(19);
        assert!(batch.validate().is_err());
        batch.topic = None;
        assert!(batch.validate().is_ok());
        batch.destinations.push(18);
        assert!(batch.validate().is_err());
        batch.destinations.pop();
        batch.sources.push(batch.sources[0]);
        assert!(batch.validate().is_err());
        batch.sources.clear();
        assert!(batch.validate().is_err());
    }
}

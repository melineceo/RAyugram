use grammers_client::Client;
use grammers_session::types::{PeerKind, PeerRef};
use grammers_tl_types as tl;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Mute(bool),
    Pin { folder: i32, value: bool },
    Unread(bool),
    ReadForum,
    Archive(bool),
    Delete { revoke: bool },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub account: i64,
    pub generation: u64,
    pub chat: i64,
    pub op: Operation,
}
impl Request {
    pub fn current(self, account: i64, generation: u64) -> bool {
        self.account != 0 && self.account == account && self.generation == generation
    }
}

fn pin_filter(
    raw: &mut tl::enums::DialogFilter,
    account: i64,
    chat: i64,
    peer: tl::enums::InputPeer,
    value: bool,
) -> Result<(), String> {
    let (pinned, include) = match raw {
        tl::enums::DialogFilter::Filter(f) => (&mut f.pinned_peers, &mut f.include_peers),
        tl::enums::DialogFilter::Chatlist(f) => (&mut f.pinned_peers, &mut f.include_peers),
        _ => return Err("Папка недоступна".into()),
    };
    let matches = |p: &tl::enums::InputPeer| {
        super::filters::FilterPeer::from_input(p.clone(), account)
            .is_some_and(|p| p.chat_id == chat)
    };
    if pinned.iter().any(matches) == value {
        return Ok(());
    }
    if value {
        include.retain(|p| !matches(p));
        pinned.insert(0, peer);
    } else {
        pinned.retain(|p| !matches(p));
        if !include.iter().any(matches) {
            include.push(peer);
        }
    }
    Ok(())
}

pub async fn apply(
    client: &Client,
    peer: PeerRef,
    req: Request,
    current: impl Fn() -> bool,
) -> Result<(), String> {
    let guard = || {
        if current() {
            Ok(())
        } else {
            Err("Сеанс изменился".to_owned())
        }
    };
    let dialog = tl::types::InputDialogPeer { peer: peer.into() };
    let rpc = |e| super::rpc_error(&e);
    let confirmed = |ok| {
        if ok {
            Ok(())
        } else {
            Err("Telegram не подтвердил изменение".to_owned())
        }
    };
    guard()?;
    match req.op {
        Operation::Mute(value) => {
            let target: tl::enums::InputNotifyPeer =
                tl::types::InputNotifyPeer { peer: peer.into() }.into();
            let tl::enums::PeerNotifySettings::Settings(s) = client
                .invoke(&tl::functions::account::GetNotifySettings {
                    peer: target.clone(),
                })
                .await
                .map_err(rpc)?;
            let mut settings = super::settings_notifications::input_settings(s);
            settings.mute_until = Some(if value { i32::MAX } else { 0 });
            guard()?;
            confirmed(
                client
                    .invoke(&tl::functions::account::UpdateNotifySettings {
                        peer: target,
                        settings: settings.into(),
                    })
                    .await
                    .map_err(rpc)?,
            )
        }
        Operation::Pin { folder: 0, value } => confirmed(
            client
                .invoke(&tl::functions::messages::ToggleDialogPin {
                    pinned: value,
                    peer: dialog.into(),
                })
                .await
                .map_err(rpc)?,
        ),
        Operation::Pin { folder, value } => {
            let tl::enums::messages::DialogFilters::Filters(filters) = client
                .invoke(&tl::functions::messages::GetDialogFilters {})
                .await
                .map_err(rpc)?;
            let mut filter = filters
                .filters
                .into_iter()
                .find(|f| match f {
                    tl::enums::DialogFilter::Filter(f) => f.id == folder,
                    tl::enums::DialogFilter::Chatlist(f) => f.id == folder,
                    _ => false,
                })
                .ok_or("Папка больше недоступна")?;
            pin_filter(&mut filter, req.account, req.chat, peer.into(), value)?;
            guard()?;
            confirmed(
                client
                    .invoke(&tl::functions::messages::UpdateDialogFilter {
                        id: folder,
                        filter: Some(filter),
                    })
                    .await
                    .map_err(rpc)?,
            )
        }
        Operation::Archive(value) => client
            .invoke(&tl::functions::folders::EditPeerFolders {
                folder_peers: vec![
                    tl::types::InputFolderPeer {
                        peer: peer.into(),
                        folder_id: i32::from(value),
                    }
                    .into(),
                ],
            })
            .await
            .map(drop)
            .map_err(rpc),
        Operation::Unread(value) => {
            if !value {
                client.mark_as_read(peer).await.map_err(rpc)?;
                guard()?;
            }
            confirmed(
                client
                    .invoke(&tl::functions::messages::MarkDialogUnread {
                        unread: value,
                        parent_peer: None,
                        peer: dialog.into(),
                    })
                    .await
                    .map_err(rpc)?,
            )
        }
        Operation::ReadForum => {
            let mut cursor = (0, 0, 0);
            let mut seen = std::collections::HashSet::new();
            loop {
                guard()?;
                let tl::enums::messages::ForumTopics::Topics(page) = client
                    .invoke(&tl::functions::messages::GetForumTopics {
                        peer: peer.into(),
                        q: None,
                        offset_date: cursor.0,
                        offset_id: cursor.1,
                        offset_topic: cursor.2,
                        limit: 100,
                    })
                    .await
                    .map_err(rpc)?;
                let count = page.topics.len();
                let mut next = None;
                for topic in page.topics {
                    let tl::enums::ForumTopic::Topic(topic) = topic else {
                        continue;
                    };
                    let date = if page.order_by_create_date {
                        topic.date
                    } else {
                        page.messages
                            .iter()
                            .find_map(|m| match m {
                                tl::enums::Message::Message(m) if m.id == topic.top_message => {
                                    Some(m.date)
                                }
                                tl::enums::Message::Service(m) if m.id == topic.top_message => {
                                    Some(m.date)
                                }
                                _ => None,
                            })
                            .unwrap_or(topic.date)
                    };
                    next = Some((date, topic.top_message, topic.id));
                    if topic.unread_count > 0 && seen.insert(topic.id) {
                        guard()?;
                        confirmed(
                            client
                                .invoke(&tl::functions::messages::ReadDiscussion {
                                    peer: peer.into(),
                                    msg_id: topic.id,
                                    read_max_id: topic.top_message,
                                })
                                .await
                                .map_err(rpc)?,
                        )?;
                    }
                }
                if count < 100 {
                    break;
                }
                cursor = next
                    .filter(|n| *n != cursor)
                    .ok_or("Не удалось загрузить следующую страницу тем форума")?;
            }
            Ok(())
        }
        Operation::Delete { revoke } => {
            if peer.id.kind() == PeerKind::Channel {
                return client.delete_dialog(peer).await.map_err(rpc);
            }
            if peer.id.kind() == PeerKind::Chat {
                client.delete_dialog(peer).await.map_err(rpc)?;
            }
            loop {
                guard()?;
                let tl::enums::messages::AffectedHistory::History(r) = client
                    .invoke(&tl::functions::messages::DeleteHistory {
                        just_clear: false,
                        revoke,
                        peer: peer.into(),
                        max_id: 0,
                        min_date: None,
                        max_date: None,
                    })
                    .await
                    .map_err(rpc)?;
                if r.offset == 0 {
                    break;
                }
            }
            Ok(())
        }
    }
}

#[test]
fn quick_dialog_folder_pin_preserves_rules_members_and_access_hashes() {
    let p = |id: i64| {
        tl::enums::InputPeer::User(tl::types::InputPeerUser {
            user_id: id,
            access_hash: id * 71,
        })
    };
    let source = tl::types::DialogFilterChatlist {
        has_my_invites: true,
        title_noanimate: true,
        id: 6,
        title: tl::types::TextWithEntities {
            text: "Folder".into(),
            entities: vec![],
        }
        .into(),
        emoticon: None,
        color: Some(4),
        pinned_peers: vec![p(1)],
        include_peers: vec![p(2), p(3)],
    };
    let mut raw = tl::enums::DialogFilter::Chatlist(source.clone());
    pin_filter(&mut raw, 42, 2, p(2), true).unwrap();
    let mut want = source.clone();
    want.pinned_peers = vec![p(2), p(1)];
    want.include_peers = vec![p(3)];
    assert_eq!(raw, tl::enums::DialogFilter::Chatlist(want.clone()));
    pin_filter(&mut raw, 42, 2, p(2), true).unwrap();
    assert_eq!(raw, tl::enums::DialogFilter::Chatlist(want));
    pin_filter(&mut raw, 42, 2, p(2), false).unwrap();
    let mut want = source;
    want.include_peers = vec![p(3), p(2)];
    assert_eq!(raw, tl::enums::DialogFilter::Chatlist(want));
}

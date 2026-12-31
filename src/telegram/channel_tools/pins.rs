//! Pinned messages are a slice of the same history as the chat. Keep message
//! ids, attachment handles and permissions, so opening a pin never flattens
//! a giveaway or a media post into its short bar preview.
use super::{Client, Loaded, Media, PAGE, Page, Peer, PeerRef, Result, e, f};
use crate::model::{ChatPreviewThumbnail, Message};

mod selected;

pub(crate) const LIMIT: usize = PAGE as usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Latest,
    Oldest,
    Before(i32),
    After(i32),
    Around(i32),
}

impl Edge {
    fn offsets(self) -> (i32, i32) {
        match self {
            Self::Latest => (0, 0),
            Self::Oldest => (1, -PAGE),
            Self::Before(id) => (id, 0),
            Self::After(id) => (id.saturating_add(1), -PAGE),
            Self::Around(id) => (id, -PAGE / 2),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Query {
    Slice(Edge),
    Thumbnail(i32),
    UnpinAll {
        latest: i32,
        count: usize,
    },
    UnpinSelected {
        account: i64,
        generation: u64,
        ids: Vec<i32>,
    },
}

#[derive(Clone, Debug)]
pub struct Batch {
    pub messages: Vec<Message>,
    pub media: Vec<(i32, Media)>,
    pub summaries: Vec<(i32, String)>,
    pub calls: Vec<(i32, String)>,
    pub count: usize,
    pub skipped_newer: Option<usize>,
}

#[derive(Clone, Debug)]
pub enum Reply {
    Slice(Batch),
    Thumbnail(Option<ChatPreviewThumbnail>),
    Cleared,
    Unpinned {
        ids: Vec<i32>,
        error: Option<String>,
    },
}

fn search(peer: PeerRef, edge: Edge) -> f::messages::Search {
    let (offset_id, add_offset) = edge.offsets();
    f::messages::Search {
        peer: peer.into(),
        q: String::new(),
        filter: e::MessagesFilter::InputMessagesFilterPinned,
        min_date: 0,
        max_date: 0,
        offset_id,
        add_offset,
        limit: PAGE,
        max_id: 0,
        min_id: 0,
        hash: 0,
        from_id: None,
        saved_peer_id: None,
        saved_reaction: None,
        top_msg_id: None,
    }
}

fn convert(
    peer: PeerRef,
    rows: Vec<e::Message>,
    peers: &[Peer],
    count: usize,
    skipped_newer: Option<usize>,
) -> Batch {
    use super::super::{convert_raw_message, name_color, peer_forbids_forward, peer_id};
    let parent = peers.iter().find(|p| p.id() == peer.id);
    let protected = parent.is_some_and(peer_forbids_forward);
    let mut result = Batch {
        messages: Vec::with_capacity(rows.len()),
        media: Vec::new(),
        summaries: Vec::with_capacity(rows.len()),
        calls: Vec::new(),
        count,
        skipped_newer,
    };
    for raw in rows.into_iter().rev() {
        let (from, out, media) = match &raw {
            e::Message::Message(m) => (
                m.from_id.as_ref(),
                m.out,
                m.media.clone().and_then(Media::from_raw),
            ),
            e::Message::Service(m) => (m.from_id.as_ref(), m.out, None),
            e::Message::Empty(_) => continue,
        };
        let sender = from.map(peer_id);
        let author = sender.and_then(|id| {
            peers
                .iter()
                .find(|p| p.id().bot_api_dialog_id() == Some(id))
        });
        let out = out
            || matches!(author, Some(Peer::User(user)) if matches!(&user.raw,e::User::User(u) if u.is_self));
        let mut m = convert_raw_message(&raw, media.as_ref(), author, sender, out, protected);
        if let Some(Peer::Channel(channel)) = parent {
            name_color::apply_post_style(&mut m, &raw, &channel.raw);
        }
        m.pinned = true;
        if let e::Message::Message(row) = &raw
            && row.reply_markup.is_none()
            && let Some(e::MessageMedia::WebPage(web)) = row.media.as_ref()
            && let e::WebPage::Page(page) = &web.webpage
            && matches!(
                page.r#type.as_deref(),
                Some("telegram_voicechat" | "telegram_livestream" | "telegram_call")
            )
            && !page.url.is_empty()
        {
            result.calls.push((m.id, page.url.clone()));
        }
        if m.media.is_some()
            && let Some(media) = media
        {
            result.media.push((m.id, media));
        }
        let line = super::body(&raw);
        result.summaries.push((
            m.id,
            if line.is_empty() {
                m.text.clone()
            } else {
                line
            },
        ));
        result.messages.push(m);
    }
    result
}

fn page_info(page: &e::messages::Messages, edge: Edge) -> (usize, Option<usize>) {
    use e::messages::Messages;
    let (count, offset, len) = match page {
        Messages::Messages(m) => return (m.messages.len(), Some(0)),
        Messages::ChannelMessages(m) => (m.count, m.offset_id_offset, m.messages.len()),
        Messages::Slice(m) => (m.count, m.offset_id_offset, m.messages.len()),
        Messages::NotModified(m) => (m.count, None, 0),
    };
    let count = (count.max(0) as usize).max(len);
    let rest = count - len;
    // offset_id_offset is measured from the latest message, before
    // add_offset is applied. Telegram may omit it on exact boundaries.
    let skipped = match edge {
        Edge::Latest => Some(0),
        Edge::Oldest => Some(rest),
        _ if rest == 0 => Some(0),
        _ => offset.map(|n| (n.saturating_add(edge.offsets().1).max(0) as usize).min(rest)),
    };
    (count, skipped)
}

fn verify_unpin(
    latest: i32,
    count: usize,
    details: &super::Details,
    current: &e::messages::Messages,
) -> Result<()> {
    let top = match current {
        e::messages::Messages::Messages(m) => m.messages.first(),
        e::messages::Messages::ChannelMessages(m) => m.messages.first(),
        e::messages::Messages::Slice(m) => m.messages.first(),
        _ => None,
    }
    .and_then(super::message_id);
    anyhow::ensure!(
        details.private_pin || details.rights.is_some_and(|r| r.pin_messages),
        "Недостаточно прав для открепления сообщений"
    );
    anyhow::ensure!(
        count > 0
            && latest > 0
            && top == Some(latest)
            && page_info(current, Edge::Latest).0 == count,
        "Список закреплённых сообщений изменился"
    );
    Ok(())
}

pub(super) async fn load(
    client: &Client,
    peer: PeerRef,
    query: Query,
    current: &(dyn Fn(i64, u64) -> bool + Sync),
) -> Result<Loaded> {
    let result = match query {
        Query::Slice(edge) => {
            let page = client.invoke(&search(peer, edge)).await?;
            let (count, skipped) = page_info(&page, edge);
            let (messages, users, chats) = super::unpack(page);
            let peers = super::peer_list(client, users, chats);
            let batch = convert(peer, messages, &peers, count, skipped);
            return Ok(Loaded {
                page: Page::Pins(Reply::Slice(batch)),
                peers,
            });
        }
        Query::Thumbnail(id) => {
            let message = client
                .get_messages_by_id(peer, &[id])
                .await?
                .pop()
                .flatten();
            let thumb = match message.filter(|m| m.id() == id).and_then(|m| m.media()) {
                Some(media) => super::pinned_thumbnail(client, id, media).await,
                None => None,
            };
            Reply::Thumbnail(thumb)
        }
        Query::UnpinSelected {
            account,
            generation,
            ids,
        } => selected::send(client, peer, account, ids, || current(account, generation)).await?,
        Query::UnpinAll { latest, count } => {
            let Page::Details(details) = super::details(client, peer).await?.page else {
                anyhow::bail!("Не удалось проверить права")
            };
            let current = client.invoke(&search(peer, Edge::Latest)).await?;
            verify_unpin(latest, count, &details, &current)?;
            let request = f::messages::UnpinAllMessages {
                peer: peer.into(),
                top_msg_id: None,
                saved_peer_id: None,
            };
            loop {
                let e::messages::AffectedHistory::History(changes) =
                    client.invoke(&request).await?;
                if changes.offset <= 0 {
                    break;
                }
            }
            Reply::Cleared
        }
    };
    Ok(Page::Pins(result).into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::{
        self,
        channel_tools::{Details, MenuRights},
    };
    use grammers_session::types::PeerId;
    use grammers_tl_types::types as t;
    fn peer() -> PeerRef {
        PeerRef {
            id: PeerId::channel_unchecked(42),
            auth: Default::default(),
        }
    }
    fn raw(id: i32) -> t::Message {
        let mut item =
            telegram::message_tests::incoming(t::PeerChannel { channel_id: 42 }.into(), "");
        item.id = id;
        item.pinned = true;
        item
    }
    #[test]
    fn search_uses_pin_filter_and_both_offsets() {
        for (edge, expected) in [
            (Edge::Latest, (0, 0)),
            (Edge::Oldest, (1, -PAGE)),
            (Edge::Before(82), (82, 0)),
            (Edge::After(82), (83, -PAGE)),
            (Edge::Around(82), (82, -PAGE / 2)),
        ] {
            let q = search(peer(), edge);
            assert!(matches!(
                q.filter,
                e::MessagesFilter::InputMessagesFilterPinned
            ));
            assert_eq!((q.offset_id, q.add_offset), expected);
            assert_eq!(q.limit, PAGE);
        }
    }
    #[test]
    fn pinned_giveaway_keeps_eligible_peers_and_mixed_prizes() {
        let mut item = raw(230);
        item.media = Some(
            t::MessageMediaGiveaway {
                only_new_subscribers: false,
                winners_are_visible: true,
                channels: vec![42, 43],
                countries_iso2: None,
                prize_description: Some("Дополнительный приз".into()),
                quantity: 1,
                months: Some(12),
                stars: None,
                until_date: 1800000000,
            }
            .into(),
        );
        let batch = convert(peer(), vec![item.into(), raw(180).into()], &[], 2, Some(0));
        assert_eq!(batch.messages[0].id, 180);
        let row = &batch.messages[1];
        assert!(row.pinned);
        let giveaway = row.giveaway.as_deref().unwrap();
        assert_eq!(giveaway.channels, [-1000000000042, -1000000000043]);
        assert_eq!(giveaway.extra, "Дополнительный приз");
        assert_eq!(giveaway.duration(), "на 1 год");
        assert_eq!(batch.summaries[1], (230, giveaway.title()));
    }
    #[test]
    fn clear_rechecks_rights_and_changed_pins_before_request() {
        let current = t::messages::Messages {
            messages: vec![raw(23).into(), raw(7).into()],
            topics: vec![],
            users: vec![],
            chats: vec![],
        }
        .into();
        let mut details = Details::default();
        assert!(verify_unpin(23, 2, &details, &current).is_err());
        details.rights = Some(MenuRights {
            pin_messages: true,
            ..Default::default()
        });
        assert!(verify_unpin(23, 2, &details, &current).is_ok());
        assert!(verify_unpin(22, 2, &details, &current).is_err());
        assert!(verify_unpin(23, 1, &details, &current).is_err());
    }
}

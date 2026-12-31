use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use grammers_client::Client;
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;

pub const FIRST_PAGE: i32 = 20;
const SHOWN: usize = 8;

/// A forum contributes one chat to a folder, but an independent number of
/// messages to the window title. Neither count is the dialog's unread_count.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Badge {
    pub topics: i32,
    pub muted_topics: i32,
    pub messages: usize,
    pub muted_messages: usize,
    pub mention: bool,
}

impl Badge {
    pub fn counter(self) -> i32 {
        // Dialogs::IncludeInBadge::UnmutedOrAll
        if self.topics == self.muted_topics {
            self.topics
        } else {
            self.topics - self.muted_topics
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TopicState {
    pub id: i32,
    pub top: i32,
    pub read: i32,
    pub unread: i32,
    pub mention: bool,
    pub until: Option<i32>,
}

impl TopicState {
    pub fn from_topic(t: &tl::types::ForumTopic) -> Option<Self> {
        (!t.short).then(|| Self {
            id: t.id,
            top: t.top_message,
            read: t.read_inbox_max_id,
            unread: t.unread_count,
            mention: t.unread_mentions_count > 0,
            until: super::settings_notifications::PeerValues::parse(&t.notify_settings).until,
        })
    }

    pub fn displayed(self) -> i32 {
        // RepliesList::displayedUnreadCount excludes an unknown read position.
        if self.read > 1 { self.unread.max(0) } else { 0 }
    }

    pub(crate) fn advance(&mut self, max_id: i32) {
        self.read = self.read.max(max_id);
        if self.top <= self.read {
            self.unread = 0;
            self.mention = false;
        }
    }
}

#[derive(Clone, Debug)]
pub struct Page {
    pub topics: Vec<Topic>,
    pub(crate) counters: Vec<TopicState>,
    pub(crate) complete: bool,
}

#[derive(Clone, Debug)]
pub struct Topic {
    pub id: i32,
    pub notify: Option<super::settings_notifications::PeerValues>,
    pub title: String,
    pub icon: Option<String>,
    pub top_message: i32,
    pub unread: bool,
}

pub struct Preview {
    pub pending: Option<u64>,
    pub snapshot: (i32, i32),
    pub topics: Option<Vec<Topic>>,
    counters: HashMap<i32, TopicState>,
    pub checked_at: Instant,
    pub refresh_after: Instant,
}

impl Preview {
    pub fn new(now: Instant) -> Self {
        Self {
            pending: None,
            snapshot: (0, 0),
            topics: None,
            counters: HashMap::new(),
            checked_at: now.checked_sub(Self::MIN_INTERVAL).unwrap_or(now),
            refresh_after: now,
        }
    }

    const MIN_INTERVAL: Duration = Duration::from_secs(3);

    pub(crate) fn next_request(&self) -> Instant {
        self.refresh_after.max(self.checked_at + Self::MIN_INTERVAL)
    }

    pub(crate) fn ready(&self, now: Instant, snapshot: (i32, i32)) -> bool {
        self.pending.is_none()
            && self.checked_at + Self::MIN_INTERVAL <= now
            && (self.snapshot != snapshot || self.refresh_after <= now)
    }

    pub(crate) fn counter_for(&self, id: i32) -> Option<TopicState> {
        self.counters.get(&id).copied()
    }

    fn invalidate(&mut self) {
        // An older request must not restore a deleted top, roll back a
        // topic's notification settings or postpone a partial-read refresh.
        self.pending = None;
        self.refresh_after = Instant::now();
    }

    pub(crate) fn deleted(&mut self, ids: &HashSet<i32>) -> bool {
        let mut affected = false;
        for row in self.counters.values_mut() {
            if row.top > 0 && ids.contains(&row.top) {
                // ForumTopic::applyItemRemoved marks the top unknown, so the
                // next server response is allowed to move it backwards.
                row.top = 0;
                affected = true;
            } else if row.unread > 0 && ids.iter().any(|&id| id > row.read && id < row.top) {
                affected = true;
            }
        }
        if affected {
            self.invalidate();
        }
        affected
    }

    pub(crate) fn merge(&mut self, rows: impl IntoIterator<Item = TopicState>, complete: bool) {
        let mut current = if complete {
            HashMap::new()
        } else {
            std::mem::take(&mut self.counters)
        };
        for mut row in rows {
            if let Some(old) = self.counters.get(&row.id).or_else(|| current.get(&row.id)) {
                if old.top > row.top {
                    // A live message was received after the request started.
                    row.top = old.top;
                    row.unread = old.unread;
                    row.mention = old.mention;
                }
                if old.read > row.read {
                    if row.top == old.top {
                        row.unread = old.unread;
                        row.mention = old.mention;
                    }
                    row.advance(old.read);
                }
            }
            current.insert(row.id, row);
        }
        self.counters = current;
        self.sync_titles();
    }

    pub(crate) fn badge(&self, inherited_mute: bool, now: i64, expiry: &mut Option<i64>) -> Badge {
        let mut result = Badge::default();
        for row in self.counters.values() {
            result.mention |= row.mention;
            let count = row.displayed() as usize;
            if count == 0 {
                continue;
            }
            result.topics += 1;
            result.messages += count;
            // Explicit zero un-mutes a topic even if the whole group is silent.
            let muted = match row.until {
                None => inherited_mute,
                Some(until) if i64::from(until) > now => {
                    if until != i32::MAX {
                        let at = i64::from(until);
                        *expiry = Some(expiry.map_or(at, |old| old.min(at)));
                    }
                    true
                }
                Some(_) => false,
            };
            if muted {
                result.muted_topics += 1;
                result.muted_messages += count;
            }
        }
        result
    }

    pub(crate) fn read(&mut self, topic: Option<i32>, max_id: i32) {
        if let Some(id) = topic {
            let row = self.counters.entry(id).or_insert(TopicState {
                id,
                ..Default::default()
            });
            if row.read >= max_id {
                return;
            }
            row.advance(max_id);
        } else {
            for row in self.counters.values_mut() {
                row.advance(max_id);
            }
        }
        self.sync_titles();
        // Partial reads do not carry the remaining per-topic count.
        self.invalidate();
    }

    pub(crate) fn incoming(&mut self, topic: i32, id: i32) {
        let Some(row) = self.counters.get_mut(&topic) else {
            // This topic may have just entered the most recent page.
            self.refresh_after = Instant::now();
            return;
        };
        if id > row.top && id > row.read {
            row.top = id;
            row.unread = row.unread.saturating_add(1);
            self.sync_titles();
        }
    }

    pub(crate) fn set_until(&mut self, topic: i32, until: Option<i32>) {
        if let Some(row) = self.counters.get_mut(&topic) {
            row.until = until;
        }
        if self.pending.is_some() {
            self.invalidate();
        }
    }

    fn sync_titles(&mut self) {
        if let Some(topics) = &mut self.topics {
            for t in topics {
                if let Some(row) = self.counters.get(&t.id) {
                    t.unread = row.displayed() > 0 || row.mention;
                }
            }
        }
    }
}

pub async fn load(
    client: &Client,
    peer: PeerRef,
) -> Result<Page, grammers_client::InvocationError> {
    let tl::enums::messages::ForumTopics::Topics(page) = client
        .invoke(&tl::functions::messages::GetForumTopics {
            peer: peer.into(),
            q: None,
            offset_date: 0,
            offset_id: 0,
            offset_topic: 0,
            limit: FIRST_PAGE,
        })
        .await?;
    // The server puts pinned topics first. AyuGram sorts preview topics by
    // their latest visible message, independently of the pinned order.
    let dates: HashMap<_, _> = page
        .messages
        .into_iter()
        .filter_map(|message| match message {
            tl::enums::Message::Message(m) => Some((m.id, m.date)),
            tl::enums::Message::Service(m) => Some((m.id, m.date)),
            _ => None,
        })
        .collect();
    // Use the complete page for badges, before choosing the latest eight
    // names. ForumTopic::applyTopic does not overwrite counts on short data.
    let complete = page.topics.len() >= page.count.max(0) as usize
        && !page
            .topics
            .iter()
            .any(|t| matches!(t, tl::enums::ForumTopic::Topic(t) if t.short));
    let counters = page
        .topics
        .iter()
        .filter_map(|topic| match topic {
            tl::enums::ForumTopic::Topic(t) if t.pinned || t.top_message > 0 => {
                TopicState::from_topic(t)
            }
            _ => None,
        })
        .collect();
    let mut topics = page
        .topics
        .into_iter()
        .filter_map(|topic| match topic {
            tl::enums::ForumTopic::Topic(topic) if !topic.hidden && !topic.title_missing => {
                Some(topic)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    topics.sort_by_key(|topic| {
        std::cmp::Reverse((
            dates.get(&topic.top_message).copied().unwrap_or(topic.date),
            topic.top_message,
        ))
    });
    topics.truncate(SHOWN);
    let icons = icon_alts(
        client,
        topics.iter().filter_map(|topic| topic.icon_emoji_id),
    )
    .await;
    let topics = topics
        .into_iter()
        .map(|topic| Topic {
            id: topic.id,
            notify: (!topic.short)
                .then(|| super::settings_notifications::PeerValues::parse(&topic.notify_settings)),
            title: topic.title,
            icon: if topic.id == 1 {
                Some("#".into())
            } else {
                topic.icon_emoji_id.and_then(|id| icons.get(&id).cloned())
            },
            top_message: topic.top_message,
            unread: (topic.read_inbox_max_id > 1 && topic.unread_count > 0)
                || topic.unread_mentions_count > 0,
        })
        .collect();
    Ok(Page {
        topics,
        counters,
        complete,
    })
}

pub(super) async fn icon_documents(
    client: &Client,
    documents: impl Iterator<Item = i64>,
) -> HashMap<i64, super::stickers::Item> {
    let mut documents: Vec<_> = documents.collect();
    documents.sort_unstable();
    documents.dedup();
    let mut icons = HashMap::new();
    if !documents.is_empty()
        && let Ok(result) = client
            .invoke(&tl::functions::messages::GetCustomEmojiDocuments {
                document_id: documents,
            })
            .await
    {
        icons.extend(
            result
                .into_iter()
                .filter_map(super::stickers::Item::from_raw)
                .map(|item| (item.doc.id(), item)),
        );
    }
    icons
}

async fn icon_alts(client: &Client, documents: impl Iterator<Item = i64>) -> HashMap<i64, String> {
    icon_documents(client, documents)
        .await
        .into_iter()
        .filter_map(|(id, icon)| (!icon.emoji.is_empty()).then_some((id, icon.emoji)))
        .collect()
}

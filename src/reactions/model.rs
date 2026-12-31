#![allow(dead_code)]

use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

pub(crate) const POLL_INTERVAL: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum ReactionId {
    Emoji(String),
    CustomEmoji(i64),
    Paid,
}

impl ReactionId {
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Emoji(value) if value.is_empty())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReactionCount {
    pub id: ReactionId,
    pub count: u32,
    pub my: bool,
    pub chosen_order: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentReaction {
    pub peer_id: i64,
    pub date: i32,
    pub big: bool,
    pub unread: bool,
    pub my: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopReactor {
    pub peer_id: Option<i64>,
    pub count: u32,
    pub top: bool,
    pub my: bool,
    pub anonymous: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReactionsUpdate {
    pub counts: Vec<ReactionCount>,
    pub recent: Vec<(ReactionId, RecentReaction)>,
    pub top_reactors: Vec<TopReactor>,
    pub can_see_list: bool,
    pub reactions_as_tags: bool,
    pub min: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToggleOutcome {
    Added,
    Removed,
    Unchanged,
    LimitReached,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeOutcome {
    Changed,
    Unchanged,
    NeedsFullRefresh,
    IgnoredInFlight,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MessageReactions {
    counts: Vec<ReactionCount>,
    recent: BTreeMap<ReactionId, Vec<RecentReaction>>,
    top_reactors: Vec<TopReactor>,
    can_see_list: bool,
    reactions_as_tags: bool,
    self_peer_id: Option<i64>,
    sending: bool,
    last_sync: Option<Instant>,
}

impl MessageReactions {
    pub fn new(self_peer_id: Option<i64>) -> Self {
        Self {
            counts: Vec::new(),
            recent: BTreeMap::new(),
            top_reactors: Vec::new(),
            can_see_list: false,
            reactions_as_tags: false,
            self_peer_id,
            sending: false,
            last_sync: None,
        }
    }

    pub fn counts(&self) -> &[ReactionCount] {
        &self.counts
    }

    pub fn recent(&self) -> &BTreeMap<ReactionId, Vec<RecentReaction>> {
        &self.recent
    }

    pub fn top_reactors(&self) -> &[TopReactor] {
        &self.top_reactors
    }

    pub fn can_see_list(&self) -> bool {
        self.can_see_list
    }

    pub fn reactions_as_tags(&self) -> bool {
        self.reactions_as_tags
    }

    pub fn sending(&self) -> bool {
        self.sending
    }

    pub fn set_sending(&mut self, sending: bool) {
        self.sending = sending;
    }

    pub fn poll_delay(&self, now: Instant) -> Option<Duration> {
        (!self.sending).then(|| {
            self.last_sync.map_or(Duration::ZERO, |last| {
                POLL_INTERVAL.saturating_sub(now.saturating_duration_since(last))
            })
        })
    }

    pub fn begin_poll(&mut self, now: Instant) -> bool {
        if self.poll_delay(now) != Some(Duration::ZERO) {
            return false;
        }
        self.last_sync = Some(now);
        true
    }

    pub fn is_current_poll(&self, started: Instant) -> bool {
        !self.sending && self.last_sync == Some(started)
    }

    pub fn set_self_peer_id(&mut self, self_peer_id: i64) {
        self.self_peer_id = Some(self_peer_id);
    }

    pub fn chosen(&self) -> Vec<ReactionId> {
        self.counts
            .iter()
            .filter(|reaction| reaction.my && !reaction.id.is_empty() && reaction.id != ReactionId::Paid)
            .map(|reaction| reaction.id.clone())
            .collect()
    }

    pub fn has_unread(&self) -> bool {
        self.recent
            .values()
            .flatten()
            .any(|reaction| reaction.unread)
    }

    pub fn mark_read(&mut self) {
        for reaction in self.recent.values_mut().flatten() {
            reaction.unread = false;
        }
    }

    pub fn toggle(&mut self, id: ReactionId, limit: usize) -> ToggleOutcome {
        if self
            .counts
            .iter()
            .any(|reaction| reaction.my && reaction.id == id)
        {
            return self.remove(&id);
        }
        self.add(id, limit)
    }

    pub fn add(&mut self, id: ReactionId, limit: usize) -> ToggleOutcome {
        if id.is_empty() || matches!(id, ReactionId::Paid) {
            return ToggleOutcome::Unchanged;
        }
        if self
            .counts
            .iter()
            .any(|reaction| reaction.my && reaction.id == id)
        {
            return ToggleOutcome::Unchanged;
        }
        if limit == 0 {
            return ToggleOutcome::LimitReached;
        }

        let mut remove = self
            .counts
            .iter()
            .enumerate()
            .filter(|(_, reaction)| reaction.my && reaction.id != ReactionId::Paid)
            .map(|(index, _)| index)
            .skip(limit - 1)
            .collect::<Vec<_>>();
        remove.sort_unstable_by(|a, b| b.cmp(a));
        for index in remove {
            self.remove_at(index);
        }

        let chosen_order = self
            .counts
            .iter()
            .filter_map(|reaction| reaction.chosen_order)
            .max()
            .unwrap_or(-1)
            .saturating_add(1);
        if let Some(index) = self.counts.iter().position(|reaction| reaction.id == id) {
            let mut reaction = self.counts.remove(index);
            reaction.my = true;
            reaction.count = reaction.count.saturating_add(1);
            reaction.chosen_order = Some(chosen_order);
            self.counts.push(reaction);
        } else {
            self.counts.push(ReactionCount {
                id: id.clone(),
                count: 1,
                my: true,
                chosen_order: Some(chosen_order),
            });
        }
        if let Some(peer_id) = self.self_peer_id {
            self.recent.entry(id).or_default().insert(
                0,
                RecentReaction {
                    peer_id,
                    date: 0,
                    big: false,
                    unread: false,
                    my: true,
                },
            );
        }
        ToggleOutcome::Added
    }

    pub fn remove(&mut self, id: &ReactionId) -> ToggleOutcome {
        if *id == ReactionId::Paid { return ToggleOutcome::Unchanged; }
        let Some(index) = self
            .counts
            .iter()
            .position(|reaction| reaction.id == *id && reaction.my)
        else {
            return ToggleOutcome::Unchanged;
        };
        self.remove_at(index);
        ToggleOutcome::Removed
    }

    fn remove_at(&mut self, index: usize) {
        let id = self.counts[index].id.clone();
        self.counts[index].my = false;
        self.counts[index].chosen_order = None;
        self.counts[index].count = self.counts[index].count.saturating_sub(1);
        if self.counts[index].count == 0 {
            self.counts.remove(index);
        }
        if let Some(recent) = self.recent.get_mut(&id) {
            recent.retain(|reaction| !reaction.my);
            if recent.is_empty() {
                self.recent.remove(&id);
            }
        }
    }

    pub fn apply_update(&mut self, update: ReactionsUpdate) -> MergeOutcome {
        if self.sending {
            return MergeOutcome::IgnoredInFlight;
        }
        self.last_sync = Some(Instant::now());
        if update.min && self.has_unread() && self.content_changed(&update) {
            return MergeOutcome::NeedsFullRefresh;
        }

        let before = self.clone();
        let mut counts = Vec::with_capacity(update.counts.len());
        for incoming in &update.counts {
            if incoming.id.is_empty() {
                continue;
            }
            let previous = self.counts.iter().find(|item| item.id == incoming.id);
            counts.push(ReactionCount {
                id: incoming.id.clone(),
                count: incoming.count,
                my: if update.min {
                    previous.is_some_and(|reaction| reaction.my)
                } else {
                    incoming.chosen_order.is_some()
                },
                chosen_order: if update.min {
                    previous.and_then(|reaction| reaction.chosen_order)
                } else {
                    incoming.chosen_order
                },
            });
        }
        if !update.min && update.counts.iter().any(|item| item.chosen_order.is_some()) {
            counts.sort_by_key(|reaction| {
                if reaction.my {
                    reaction.chosen_order.unwrap_or(i32::MAX)
                } else {
                    i32::MIN
                }
            });
        }

        let recent = self.merge_recent(&update, &counts);
        let top_reactors = self.merge_top(&update);
        self.counts = counts;
        self.recent = recent;
        self.top_reactors = top_reactors;
        self.can_see_list = update.can_see_list;
        self.reactions_as_tags = update.reactions_as_tags;

        if *self == before {
            MergeOutcome::Unchanged
        } else {
            MergeOutcome::Changed
        }
    }

    fn content_changed(&self, update: &ReactionsUpdate) -> bool {
        let counts = update
            .counts
            .iter()
            .filter(|reaction| !reaction.id.is_empty())
            .collect::<Vec<_>>();
        if counts.len() != self.counts.len()
            || counts.iter().any(|incoming| {
                self.counts
                    .iter()
                    .find(|current| current.id == incoming.id)
                    .is_none_or(|current| current.count != incoming.count)
            })
        {
            return true;
        }
        let counts = update.counts.clone();
        let recent = self.merge_recent(update, &counts);
        if recent.len() != self.recent.len() {
            return true;
        }
        recent.iter().any(|(id, incoming)| {
            self.recent.get(id).is_none_or(|current| {
                current.len() != incoming.len()
                    || current
                        .iter()
                        .zip(incoming)
                        .any(|(a, b)| a.peer_id != b.peer_id || a.big != b.big || a.my != b.my)
            })
        })
    }

    fn merge_recent(
        &self,
        update: &ReactionsUpdate,
        counts: &[ReactionCount],
    ) -> BTreeMap<ReactionId, Vec<RecentReaction>> {
        let mut result = BTreeMap::<ReactionId, Vec<RecentReaction>>::new();
        for (id, incoming) in &update.recent {
            let Some(count) = counts.iter().find(|reaction| reaction.id == *id) else {
                continue;
            };
            let reactions = result.entry(id.clone()).or_default();
            if reactions.len() >= count.count as usize {
                continue;
            }
            let my = if self.self_peer_id == Some(incoming.peer_id) {
                true
            } else if update.min {
                self.recent
                    .get(id)
                    .into_iter()
                    .flatten()
                    .find(|reaction| reaction.peer_id == incoming.peer_id)
                    .is_some_and(|reaction| reaction.my)
            } else {
                incoming.my
            };
            reactions.push(RecentReaction {
                my,
                ..incoming.clone()
            });
        }
        result
    }

    fn merge_top(&self, update: &ReactionsUpdate) -> Vec<TopReactor> {
        let mut result = update
            .top_reactors
            .iter()
            .map(|incoming| {
                let my = if incoming.peer_id.is_some() && incoming.peer_id == self.self_peer_id {
                    true
                } else if update.min {
                    self.top_reactors
                        .iter()
                        .find(|reaction| reaction.peer_id == incoming.peer_id)
                        .is_some_and(|reaction| reaction.my)
                } else {
                    incoming.my
                };
                TopReactor {
                    my,
                    ..incoming.clone()
                }
            })
            .collect::<Vec<_>>();
        if update.min
            && !result.iter().any(|reaction| reaction.my)
            && let Some(previous) = self
                .top_reactors
                .iter()
                .find(|reaction| reaction.my && !reaction.top)
        {
            result.push(previous.clone());
        }
        result.sort_by_key(|reaction| std::cmp::Reverse(reaction.count));
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_messages_with_no_reactions_can_poll_and_newer_updates_win() {
        let mut reactions = MessageReactions::new(None);
        let started = Instant::now() - Duration::from_secs(1);
        assert!(reactions.begin_poll(started));
        assert!(reactions.is_current_poll(started));
        assert!(!reactions.begin_poll(started + Duration::from_secs(1)));

        let new = ReactionsUpdate {
            counts: vec![ReactionCount {
                id: ReactionId::Emoji("❤️".into()),
                count: 1,
                my: false,
                chosen_order: None,
            }],
            ..Default::default()
        };
        assert_eq!(reactions.apply_update(new), MergeOutcome::Changed);
        assert!(!reactions.is_current_poll(started));

        let resync = Instant::now() + POLL_INTERVAL;
        assert!(reactions.begin_poll(resync));
        assert!(reactions.is_current_poll(resync));
        reactions.set_sending(true);
        assert_eq!(reactions.poll_delay(resync), None);
        assert!(!reactions.is_current_poll(resync));
    }
}


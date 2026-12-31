use std::collections::{BTreeMap, HashMap, HashSet};

use grammers_session::types::PeerRef;
use grammers_tl_types as tl;

pub type FilterId = i32;

pub const ALL_CHATS_FILTER_ID: FilterId = 0;
pub const MAIN_FOLDER_ID: i32 = 0;

/// GetPeerDialogs also returns the last message of channels we no longer
/// follow. Keep those peers for the editor, but never promote them to chats.
/// Read the raw variant before Peer::from_raw erases ChannelForbidden.
#[derive(Clone, Copy, Debug, Default)]
pub(super) enum DialogPresence {
    #[default]
    History,
    Member,
    LeftChannel,
    Migrated,
    Community(bool),
}

impl DialogPresence {
    pub(super) fn for_chat(chat: &tl::enums::Chat) -> Self {
        use tl::enums::Chat as C;
        match chat {
            C::Chat(group) if group.migrated_to.is_some() => Self::Migrated,
            C::Chat(group) if !group.left && !group.deactivated => Self::Member,
            C::Channel(c) if c.left => Self::LeftChannel,
            C::ChannelForbidden(_) => Self::LeftChannel,
            C::Community(c) => Self::Community(!c.left && c.collapsed_in_dialogs),
            C::CommunityForbidden(_) => Self::Community(false),
            _ => Self::History,
        }
    }

    // History::shouldBeInChatList, for known (non-promoted) dialog entries.
    pub(super) fn visible(self, pinned: bool, top_message: i32) -> bool {
        match self {
            Self::Migrated => false,
            Self::Community(collapsed) => collapsed,
            Self::Member => true,
            Self::LeftChannel => pinned,
            Self::History => pinned || top_message > 0,
        }
    }
}

// An unavailable history may still be named explicitly in a saved
// filter. Only a membership flag can evict a live row on a partial fetch.
#[derive(Clone, Debug)]
pub struct InactiveDialog {
    pub chat: crate::model::Chat,
    pub withdrawn: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FilterPeer {
    pub chat_id: i64,
    pub input: tl::enums::InputPeer,
}

impl FilterPeer {
    pub fn from_input(input: tl::enums::InputPeer, self_chat_id: i64) -> Option<Self> {
        let chat_id = match &input {
            tl::enums::InputPeer::Empty => return None,
            tl::enums::InputPeer::PeerSelf => self_chat_id,
            _ => PeerRef::from(&input).id.bot_api_dialog_id()?,
        };
        Some(Self { chat_id, input })
    }

    pub fn input_dialog_peer(&self) -> tl::enums::InputDialogPeer {
        tl::enums::InputDialogPeer::Peer(tl::types::InputDialogPeer {
            peer: self.input.clone(),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilterRules {
    pub contacts: bool,
    pub non_contacts: bool,
    pub groups: bool,
    pub broadcasts: bool,
    pub bots: bool,
    pub exclude_muted: bool,
    pub exclude_read: bool,
    pub exclude_archived: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilterKind {
    Default,
    Rules(FilterRules),
    Chatlist { has_my_invites: bool },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct PeerMembership {
    excluded: HashSet<i64>,
    always: HashSet<i64>,
    pinned: HashMap<i64, usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatFilter {
    pub id: FilterId,
    pub title: tl::enums::TextWithEntities,
    pub emoticon: Option<String>,
    pub color: Option<i32>,
    pub title_noanimate: bool,
    pub kind: FilterKind,
    pub pinned_peers: Vec<FilterPeer>,
    pub include_peers: Vec<FilterPeer>,
    pub exclude_peers: Vec<FilterPeer>,
    peer_membership: PeerMembership,
}

impl ChatFilter {
    /// Data::ChatFilter equality used by the suggested-folders list.
    /// Telegram may reissue the same rule with a new id or a different pin order.
    pub(crate) fn same_suggestion(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.title == other.title
            && self.emoticon.as_deref().unwrap_or_default() == other.emoticon.as_deref().unwrap_or_default()
            && self.color == other.color
            && self.peer_membership.always == other.peer_membership.always
            && self.peer_membership.excluded == other.peer_membership.excluded
    }

    pub fn default_filter() -> Self {
        Self {
            id: ALL_CHATS_FILTER_ID,
            title: tl::enums::TextWithEntities::Entities(tl::types::TextWithEntities {
                text: String::new(),
                entities: Vec::new(),
            }),
            emoticon: None,
            color: None,
            title_noanimate: false,
            kind: FilterKind::Default,
            pinned_peers: Vec::new(),
            include_peers: Vec::new(),
            exclude_peers: Vec::new(),
            peer_membership: PeerMembership::default(),
        }
    }

    pub fn from_tl(filter: tl::enums::DialogFilter, self_chat_id: i64) -> Self {
        let mut filter = match filter {
            tl::enums::DialogFilter::Default => Self::default_filter(),
            tl::enums::DialogFilter::Filter(data) => Self {
                id: data.id,
                title: data.title,
                emoticon: data.emoticon,
                color: data.color,
                title_noanimate: data.title_noanimate,
                kind: FilterKind::Rules(FilterRules {
                    contacts: data.contacts,
                    non_contacts: data.non_contacts,
                    groups: data.groups,
                    broadcasts: data.broadcasts,
                    bots: data.bots,
                    exclude_muted: data.exclude_muted,
                    exclude_read: data.exclude_read,
                    exclude_archived: data.exclude_archived,
                }),
                pinned_peers: convert_peers(data.pinned_peers, self_chat_id),
                include_peers: convert_peers(data.include_peers, self_chat_id),
                exclude_peers: convert_peers(data.exclude_peers, self_chat_id),
                peer_membership: PeerMembership::default(),
            },
            tl::enums::DialogFilter::Chatlist(data) => Self {
                id: data.id,
                title: data.title,
                emoticon: data.emoticon,
                color: data.color,
                title_noanimate: data.title_noanimate,
                kind: FilterKind::Chatlist {
                    has_my_invites: data.has_my_invites,
                },
                pinned_peers: convert_peers(data.pinned_peers, self_chat_id),
                include_peers: convert_peers(data.include_peers, self_chat_id),
                exclude_peers: Vec::new(),
                peer_membership: PeerMembership::default(),
            },
        };
        filter.rebuild_peer_membership();
        filter
    }

    pub fn contains(&self, dialog: &FilterDialog) -> bool {
        if self.peer_membership.excluded.contains(&dialog.chat_id) {
            return false;
        }

        self.is_always(dialog.chat_id) || self.matches_rules(dialog)
    }

    /// Data::CanRemoveFromChatFilter ignores negative rules. A filter with no
    /// sources would be invalid even if "hide muted" is checked.
    pub fn can_remove(&self, dialog: &FilterDialog) -> bool {
        let sources = matches!(&self.kind, FilterKind::Rules(r)
            if r.contacts || r.non_contacts || r.groups || r.broadcasts || r.bots);
        self.id != 0 && (sources || self.peer_membership.always.len() > 1)
            && self.contains(dialog)
    }

    pub(super) fn matches_rules(&self, dialog: &FilterDialog) -> bool {
        match &self.kind {
            FilterKind::Default => true,
            FilterKind::Chatlist { .. } => false,
            FilterKind::Rules(rules) => {
                let matches_type = match dialog.class {
                    PeerClass::Contact => rules.contacts,
                    PeerClass::NonContact => rules.non_contacts,
                    PeerClass::Bot => rules.bots,
                    PeerClass::Group => rules.groups,
                    PeerClass::Broadcast => rules.broadcasts,
                    PeerClass::Community => false,
                };
                if !matches_type {
                    return false;
                }

                let mention = dialog.has_mention();
                if rules.exclude_muted
                    && dialog.muted
                    && !(mention && dialog.folder_id == Some(MAIN_FOLDER_ID))
                {
                    return false;
                }

                let unread = dialog.has_unread();
                if rules.exclude_read && !unread && !mention && !dialog.fake_unread_while_opened {
                    return false;
                }

                !rules.exclude_archived || dialog.folder_id == Some(MAIN_FOLDER_ID)
            }
        }
    }

    pub fn pinned_index(&self, chat_id: i64) -> Option<usize> {
        self.peer_membership.pinned.get(&chat_id).copied()
    }

    pub(crate) fn is_always(&self, chat_id: i64) -> bool {
        self.peer_membership.always.contains(&chat_id)
    }

    fn rebuild_peer_membership(&mut self) {
        self.peer_membership.excluded =
            self.exclude_peers.iter().map(|peer| peer.chat_id).collect();
        self.peer_membership.always = self
            .include_peers
            .iter()
            .chain(&self.pinned_peers)
            .map(|peer| peer.chat_id)
            .collect();
        self.peer_membership.pinned = self
            .pinned_peers
            .iter()
            .enumerate()
            .rev()
            .map(|(index, peer)| (peer.chat_id, index))
            .collect();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeerClass {
    Contact,
    NonContact,
    Bot,
    Group,
    Broadcast,
    Community,
}

/// Eligibility of an existing dialog in the global auto-delete selector.
/// Group permissions are evaluated against the current menu rights at click time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimerAccess {
    #[default]
    Hidden,
    Personal,
    Premium,
    Group,
    Channel,
}

impl TimerAccess {
    pub(crate) fn from_peer(peer:&grammers_client::peer::Peer) -> Self {
        use grammers_client::peer::Peer;
        match peer {
            Peer::User(user) if !user.is_self() => match &user.raw {
                tl::enums::User::User(u) if !(u.deleted || u.min)
                    && !matches!(u.id, 333000 | 777000 | 489000 | 1271266957)
                    && u.send_paid_messages_stars.unwrap_or(0) == 0 => {
                    if u.contact_require_premium { Self::Premium } else { Self::Personal }
                }
                _ => Self::Hidden
            },
            Peer::Group(group) => match &group.raw {
                tl::enums::Chat::Chat(c) if c.migrated_to.is_none() => Self::Group,
                tl::enums::Chat::Channel(c) if c.megagroup => Self::Group,
                _ => Self::Hidden,
            },
            Peer::Channel(c) if c.raw.megagroup => Self::Group,
            Peer::Channel(_) => Self::Channel,
            _ => Self::Hidden,
        }
    }

    // None hides a dialog. A restricted group remains visible with the
    // explanation from TTLChatsBoxController when selected.
    pub fn can_select(self, premium:bool, rights:Option<super::channel_tools::MenuRights>) -> Option<bool> {
        match self {
            Self::Personal => Some(true),
            Self::Premium => premium.then_some(true),
            Self::Channel | Self::Group => {
                let rights=rights.filter(|r|r.joined)?;
                (self==Self::Group || rights.edit_info).then_some(rights.edit_info)
            }
            Self::Hidden => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilterDialog {
    pub timer_access: TimerAccess,
    pub history_ttl: i32,
    pub chat_id: i64,
    pub class: PeerClass,
    pub folder_id: Option<i32>,
    pub muted: bool,
    pub silent_posts: Option<bool>,
    pub mute_until: Option<i32>,
    pub tone: Option<super::channel_tools::Tone>,
    pub admin_access: super::channel_tools::AdminAccess,
    pub channel_menu: Option<super::channel_tools::MenuRights>,
    pub private_attachments:super::attachments::Restrictions,
    pub can_post_messages: bool,
    pub(crate) notification_exception:bool,
    pub(crate) notification_reply:super::settings_notifications::reply::Access,
    pub no_forwards: bool,
    /// Channel event sequence last observed on the Telegram worker.
    pub(crate) channel_pts: Option<i32>,
    pub read_inbox_max_id: i32,
    /// Telegram's raw dialog count, kept separate from per-topic read state.
    pub unread_count: i32,
    pub forum_badge: Option<super::forum_preview::Badge>,
    pub unread_mark: bool,
    pub unread_mentions_count: i32,
    pub fake_unread_while_opened: bool,
}

impl FilterDialog {
    // Dialog pages and live updates can finish in either order. Track only
    // the sequence used for read receipts. Session catch-up has its own cursor.
    pub(super) fn remember(&self, dialogs: &mut HashMap<i64, Self>) {
        let mut incoming = self.clone();
        if let Some(old) = dialogs.get(&self.chat_id) {
            incoming.channel_pts = incoming.channel_pts.max(old.channel_pts);
        }
        dialogs.insert(self.chat_id, incoming);
    }

    pub(super) fn observe_channel(
        dialogs: &mut HashMap<i64, Self>,
        message_box: Option<grammers_session::updates::MessageBox>,
    ) {
        use grammers_session::{types::PeerId, updates::MessageBox};
        if let Some(MessageBox::Channel { channel_id, pts }) = message_box
            && let Some(id) = PeerId::channel(channel_id).and_then(PeerId::bot_api_dialog_id)
            && let Some(dialog) = dialogs.get_mut(&id)
        {
            dialog.channel_pts = dialog.channel_pts.max(Some(pts));
        }
    }

    pub(super) fn confirmed_channel_count(&self, pts: i32, count: i32) -> Option<i32> {
        (self.channel_pts == Some(pts)).then_some(count)
    }

    /// History::chatListBadgesState uses non-muted unread topics if there
    /// are any, otherwise all unread topics. A manual mark has no number.
    pub fn display_unread(&self) -> i32 {
        self.forum_badge.map_or(self.unread_count, |badge| badge.counter())
    }

    pub fn has_unread(&self) -> bool {
        self.forum_badge.map_or(self.unread_count > 0 || self.unread_mark, |badge| badge.topics > 0)
    }

    pub fn has_mention(&self) -> bool {
        self.forum_badge.map_or(self.unread_mentions_count > 0, |badge| badge.mention)
    }

    pub fn unread_muted(&self) -> bool {
        self.forum_badge.map_or(self.muted, |badge| badge.topics == badge.muted_topics)
    }
}

/// window_filters_menu.cpp counts unread dialogs plus manual unread marks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FolderUnread {
    pub dialogs: usize,
    total: usize,
    muted: usize,
    messages: usize,
    muted_messages: usize,
}

impl FolderUnread {
    pub fn record(
        &mut self,
        filter: &ChatFilter,
        archived: bool,
        count: i32,
        dialog: Option<&FilterDialog>,
    ) {
        let belongs = if filter.id == ALL_CHATS_FILTER_ID {
            !archived
        } else {
            dialog.is_some_and(|d| filter.contains(d))
        };
        if belongs {
            self.record_dialog(count, dialog);
        }
    }

    pub fn record_dialog(&mut self, count: i32, dialog: Option<&FilterDialog>) {
        self.dialogs += 1;
        let (messages, silent) = if let Some(badge) = dialog.and_then(|d| d.forum_badge) {
            // AdjustedForumUnreadState collapses topics into a single chat,
            // preserving the exact muted fraction for the message counter.
            (badge.messages, badge.muted_messages)
        } else {
            let count = count.max(i32::from(dialog.is_some_and(|d| d.unread_mark))) as usize;
            (count, if dialog.is_some_and(|d| d.muted) { count } else { 0 })
        };
        if messages != 0 {
            self.total += 1;
            self.muted += usize::from(silent == messages);
            self.messages = self.messages.saturating_add(messages);
            self.muted_messages = self.muted_messages.saturating_add(silent);
        }
    }

    /// The archive contributes to the session badge as an all-muted list.
    /// The "All chats" tab deliberately excludes it (MainListMapUnreadState).
    pub fn including_archive(mut self, archive: Self) -> Self {
        self.dialogs += archive.dialogs;
        self.total += archive.total;
        self.muted += archive.total;
        self.messages = self.messages.saturating_add(archive.messages);
        self.muted_messages = self.muted_messages.saturating_add(archive.messages);
        self
    }

    pub fn badge(self, include_muted: bool, hidden: bool) -> (usize, bool) {
        if hidden {
            return (0, false);
        }
        if !include_muted {
            return (self.total - self.muted, false);
        }
        (self.total, self.total != 0 && self.total == self.muted)
    }

    pub fn global_badge(self, include_muted: bool, count_messages: bool) -> usize {
        if count_messages {
            self.messages - if include_muted { 0 } else { self.muted_messages }
        } else {
            self.badge(include_muted, false).0
        }
    }
}

#[test]
fn folder_dialogs_exclude_missing_history_and_left_channels_but_count_read_chats() {
    use DialogPresence::*;
    assert!(!LeftChannel.visible(false, 17));
    assert!(!Migrated.visible(true, 17));
    assert!(!Community(false).visible(true, 3));
    assert!(Community(true).visible(false, 0));
    assert!(History.visible(true, 0));
    assert!(!History.visible(false, 0));
    assert!(History.visible(false, 17));
    assert!(Member.visible(false, 0));
    let mut counts = FolderUnread::default();
    let all = ChatFilter::default_filter();
    counts.record(&all, false, 0, None);
    counts.record(&all, true, 42, None);
    assert_eq!(counts.dialogs, 1);
    assert_eq!(counts.badge(true, false), (0, false));
}

#[cfg(test)]
pub(crate) fn test_filter_dialog(id:i64) -> FilterDialog {
    FilterDialog {
        chat_id: id,
        class: PeerClass::Group,
        folder_id: Some(1),
        muted: true,
        silent_posts: None,
        mute_until: None,
        tone: None,
        timer_access: Default::default(),
        history_ttl: 0,
        admin_access: Default::default(),
        channel_menu: None,
        private_attachments:Default::default(),
        can_post_messages: false,
        notification_exception:true,
        notification_reply:Default::default(),
        no_forwards: false,
        channel_pts: None,
        read_inbox_max_id: 0,
        unread_count: 0,
        forum_badge: None,
        unread_mark: true,
        unread_mentions_count: 0,
        fake_unread_while_opened: false,
    }
}

#[cfg(test)]
#[test]
fn folder_badges_count_dialogs_and_marks_with_real_filter_membership() {
    let all = ChatFilter::default_filter();
    let mut custom = all.clone();
    custom.id = 2;
    custom.kind = FilterKind::Rules(FilterRules {
        groups: true,
        ..Default::default()
    });
    let mut dialog = test_filter_dialog(1);
    let mut counts = FolderUnread::default();
    counts.record(&all, true, 0, Some(&dialog));
    assert_eq!(counts.badge(true, false), (0, false));
    counts.record(&custom, true, 0, Some(&dialog));
    assert_eq!(counts.badge(true, false), (1, true));
    assert_eq!(counts.badge(false, false), (0, false));
    dialog.muted = false;
    counts.record(&custom, false, 142, Some(&dialog));
    assert_eq!(counts.badge(true, false), (2, false));
    assert_eq!(counts.badge(false, false), (1, false));
    assert_eq!(counts.badge(true, true), (0, false));
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplyUpdate {
    Unchanged,
    Changed,
    ReloadRequired,
}

#[derive(Clone, Debug)]
pub struct Filters {
    self_chat_id: i64,
    ordered: Vec<FilterId>,
    by_id: BTreeMap<FilterId, ChatFilter>,
    tags_enabled: bool,
    loaded: bool,
    revision: u64,
}

#[allow(dead_code)]
impl Filters {
    pub fn new(self_chat_id: i64) -> Self {
        let default = ChatFilter::default_filter();
        Self {
            self_chat_id,
            ordered: vec![default.id],
            by_id: BTreeMap::from([(default.id, default)]),
            tags_enabled: false,
            loaded: false,
            revision: 0,
        }
    }

    pub fn apply_snapshot(&mut self, snapshot: tl::types::messages::DialogFilters) -> bool {
        let mut ordered = Vec::with_capacity(snapshot.filters.len() + 1);
        let mut by_id = BTreeMap::new();
        for raw in snapshot.filters {
            let filter = ChatFilter::from_tl(raw, self.self_chat_id);
            let id = filter.id;
            if by_id.insert(id, filter).is_none() {
                ordered.push(id);
            }
        }
        by_id.entry(ALL_CHATS_FILTER_ID).or_insert_with(|| {
            ordered.insert(0, ALL_CHATS_FILTER_ID);
            ChatFilter::default_filter()
        });

        let changed = !self.loaded
            || self.tags_enabled != snapshot.tags_enabled
            || self.ordered != ordered
            || self.by_id != by_id;
        self.ordered = ordered;
        self.by_id = by_id;
        self.tags_enabled = snapshot.tags_enabled;
        self.loaded = true;
        if changed {
            self.bump_revision();
        }
        changed
    }

    pub fn apply_update(&mut self, update: &tl::enums::Update) -> ApplyUpdate {
        match update {
            tl::enums::Update::DialogFilter(update) => match &update.filter {
                Some(filter) => self.upsert(ChatFilter::from_tl(filter.clone(), self.self_chat_id)),
                None => self.remove(update.id),
            },
            tl::enums::Update::DialogFilterOrder(update) => self.apply_order(&update.order),
            tl::enums::Update::DialogFilters => ApplyUpdate::ReloadRequired,
            _ => ApplyUpdate::Unchanged,
        }
    }

    pub fn required_dialog_peers(
        &self,
        known_chat_ids: &HashSet<i64>,
    ) -> Vec<tl::enums::InputDialogPeer> {
        let mut seen = HashSet::new();
        let mut result = Vec::new();
        for filter in self.iter() {
            for peer in filter
                .include_peers
                .iter()
                .chain(filter.pinned_peers.iter())
                .chain(filter.exclude_peers.iter())
            {
                if !known_chat_ids.contains(&peer.chat_id) && seen.insert(peer.chat_id) {
                    result.push(peer.input_dialog_peer());
                }
            }
        }
        result
    }

    #[allow(dead_code)]
    pub fn matches(&self, id: FilterId, dialog: &FilterDialog) -> Option<bool> {
        self.get(id).map(|filter| filter.contains(dialog))
    }

    pub fn get(&self, id: FilterId) -> Option<&ChatFilter> {
        self.by_id.get(&id)
    }

    pub fn ordered_ids(&self) -> &[FilterId] {
        &self.ordered
    }

    pub fn iter(&self) -> impl Iterator<Item = &ChatFilter> {
        self.ordered.iter().filter_map(|id| self.by_id.get(id))
    }

    pub fn archive_needed(&self) -> bool {
        self.iter().any(|filter| match &filter.kind {
            FilterKind::Rules(rules) => !rules.exclude_archived,
            FilterKind::Default | FilterKind::Chatlist { .. } => true,
        })
    }

    pub fn tags_enabled(&self) -> bool {
        self.tags_enabled
    }

    pub fn loaded(&self) -> bool {
        self.loaded
    }

    pub fn has(&self) -> bool {
        self.ordered.len() > 1
    }

    pub fn len(&self) -> usize {
        self.ordered.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ordered.is_empty()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn upsert(&mut self, filter: ChatFilter) -> ApplyUpdate {
        if filter.id == ALL_CHATS_FILTER_ID {
            return ApplyUpdate::Unchanged;
        }
        let id = filter.id;
        let is_new = !self.by_id.contains_key(&id);
        if self.by_id.get(&id) == Some(&filter) {
            return ApplyUpdate::Unchanged;
        }
        self.by_id.insert(id, filter);
        if is_new {
            self.ordered.push(id);
        }
        self.bump_revision();
        ApplyUpdate::Changed
    }

    fn remove(&mut self, id: FilterId) -> ApplyUpdate {
        if id == ALL_CHATS_FILTER_ID || self.by_id.remove(&id).is_none() {
            return ApplyUpdate::Unchanged;
        }
        self.ordered.retain(|current| *current != id);
        self.bump_revision();
        ApplyUpdate::Changed
    }

    fn apply_order(&mut self, order: &[FilterId]) -> ApplyUpdate {
        let unique = order.iter().copied().collect::<HashSet<_>>();
        if order.len() != self.ordered.len()
            || unique.len() != order.len()
            || unique.iter().any(|id| !self.by_id.contains_key(id))
        {
            return ApplyUpdate::ReloadRequired;
        }
        if self.ordered == order {
            return ApplyUpdate::Unchanged;
        }
        self.ordered = order.to_vec();
        self.bump_revision();
        ApplyUpdate::Changed
    }

    fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
}

fn convert_peers(peers: Vec<tl::enums::InputPeer>, self_chat_id: i64) -> Vec<FilterPeer> {
    peers
        .into_iter()
        .filter_map(|input| FilterPeer::from_input(input, self_chat_id))
        .collect()
}

#[test]
fn channel_read_receipts_match_only_the_current_peer_sequence() {
    use grammers_session::updates::MessageBox;
    let chat = -1_000_000_000_023;
    let mut known = HashMap::new();
    let mut row = test_filter_dialog(chat);
    row.channel_pts = Some(100);
    row.remember(&mut known);
    FilterDialog::observe_channel(&mut known, Some(MessageBox::Common { pts: 111 }));
    FilterDialog::observe_channel(&mut known, Some(MessageBox::Channel { channel_id: 24, pts: 111 }));
    assert_eq!(known[&chat].confirmed_channel_count(100, 8), Some(8));
    FilterDialog::observe_channel(&mut known, Some(MessageBox::Channel { channel_id: 23, pts: 101 }));
    row.remember(&mut known);
    assert_eq!(known[&chat].confirmed_channel_count(100, 0), None);
    assert_eq!(known[&chat].confirmed_channel_count(102, 4), None);
    assert_eq!(known[&chat].confirmed_channel_count(101, 9), Some(9));
    row.channel_pts = Some(107);
    row.remember(&mut known);
    assert_eq!(known[&chat].confirmed_channel_count(107, 7), Some(7));
}

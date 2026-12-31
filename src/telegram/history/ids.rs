use std::{cmp::Ordering, collections::HashMap, error::Error, fmt};

use crate::domain::{MessageKey, MessageRecord, PeerId};

pub type MsgId = i64;
pub type RandomId = u64;
pub type StoryId = i32;

pub const START_CLIENT_MSG_ID: MsgId = 0x01 - (1_i64 << 58);
pub const CLIENT_MSG_IDS: MsgId = 1_i64 << 31;
pub const END_CLIENT_MSG_ID: MsgId = START_CLIENT_MSG_ID + CLIENT_MSG_IDS;
pub const START_STORY_MSG_ID: MsgId = END_CLIENT_MSG_ID + 1;
pub const SERVER_MAX_STORY_ID: StoryId = 1_i32 << 30;
pub const STORY_MSG_IDS: MsgId = SERVER_MAX_STORY_ID as MsgId;
pub const END_STORY_MSG_ID: MsgId = START_STORY_MSG_ID + STORY_MSG_IDS;
pub const SERVER_MAX_MSG_ID: MsgId = 1_i64 << 56;
pub const SCHEDULED_MAX_MSG_ID: MsgId = SERVER_MAX_MSG_ID + (1_i64 << 32);
pub const SHORTCUT_MAX_MSG_ID: MsgId = SCHEDULED_MAX_MSG_ID + (1_i64 << 32);
pub const WELCOME_MAX_MSG_ID: MsgId = SHORTCUT_MAX_MSG_ID + (1_i64 << 32);

pub const SPECIAL_MSG_ID_SHIFT: MsgId = END_STORY_MSG_ID;
pub const SHOW_AT_THE_END_MSG_ID: MsgId = SPECIAL_MSG_ID_SHIFT + 1;
pub const SWITCH_AT_TOP_MSG_ID: MsgId = SPECIAL_MSG_ID_SHIFT + 2;
pub const SHOW_AND_START_BOT_MSG_ID: MsgId = SPECIAL_MSG_ID_SHIFT + 4;
pub const SHOW_AND_MAYBE_START_BOT_MSG_ID: MsgId = SPECIAL_MSG_ID_SHIFT + 5;
pub const SHOW_FOR_CHOOSE_MESSAGES_MSG_ID: MsgId = SPECIAL_MSG_ID_SHIFT + 6;
pub const SHOW_AT_UNREAD_MSG_ID: MsgId = 0;
pub const SEARCH_QUERY_OFFSET_HINT: MsgId = -1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FullMsgId {
    pub peer: PeerId,
    pub msg: MsgId,
}

impl FullMsgId {
    pub const fn new(peer: PeerId, msg: MsgId) -> Self {
        Self { peer, msg }
    }

    pub const fn is_valid(self) -> bool {
        self.msg != 0
    }

    pub const fn with_msg(self, msg: MsgId) -> Self {
        Self::new(self.peer, msg)
    }

    pub const fn is_client_msg_id(self) -> bool {
        is_client_msg_id(self.msg)
    }

    pub const fn is_server_msg_id(self) -> bool {
        is_server_msg_id(self.msg)
    }

    pub fn server_key(self) -> Option<MessageKey> {
        if !self.is_server_msg_id() {
            return None;
        }
        let id = i32::try_from(self.msg).ok()?;
        let key = MessageKey::new(self.peer, id);
        key.is_valid().then_some(key)
    }
}

impl From<MessageKey> for FullMsgId {
    fn from(key: MessageKey) -> Self {
        Self::new(key.peer, key.id as MsgId)
    }
}

impl TryFrom<FullMsgId> for MessageKey {
    type Error = IdRangeError;

    fn try_from(id: FullMsgId) -> Result<Self, Self::Error> {
        id.server_key()
            .ok_or(IdRangeError::ExpectedServerId(id.msg))
    }
}

impl PartialOrd for FullMsgId {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for FullMsgId {
    fn cmp(&self, other: &Self) -> Ordering {
        self.peer
            .bare_id()
            .unwrap_or(i64::MIN)
            .cmp(&other.peer.bare_id().unwrap_or(i64::MIN))
            .then_with(|| self.msg.cmp(&other.msg))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MessagePosition {
    pub full_id: FullMsgId,
    pub date: i64,
}

impl MessagePosition {
    pub const fn new(full_id: FullMsgId, date: i64) -> Self {
        Self { full_id, date }
    }

    pub fn from_message(message: &MessageRecord) -> Self {
        Self::new(FullMsgId::from(message.key), message.timestamp)
    }
}

impl PartialOrd for MessagePosition {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for MessagePosition {
    fn cmp(&self, other: &Self) -> Ordering {
        self.date
            .cmp(&other.date)
            .then_with(|| self.full_id.cmp(&other.full_id))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageIdKind {
    Client,
    Story,
    Server,
    Scheduled,
    Shortcut,
    Welcome,
    Special,
    Unknown,
}

pub const fn message_id_kind(id: MsgId) -> MessageIdKind {
    if is_client_msg_id(id) {
        MessageIdKind::Client
    } else if is_story_msg_id(id) {
        MessageIdKind::Story
    } else if is_server_msg_id(id) {
        MessageIdKind::Server
    } else if is_scheduled_msg_id(id) {
        MessageIdKind::Scheduled
    } else if is_shortcut_msg_id(id) {
        MessageIdKind::Shortcut
    } else if is_welcome_msg_id(id) {
        MessageIdKind::Welcome
    } else if is_special_msg_id(id) {
        MessageIdKind::Special
    } else {
        MessageIdKind::Unknown
    }
}

pub const fn is_client_msg_id(id: MsgId) -> bool {
    id >= START_CLIENT_MSG_ID && id < END_CLIENT_MSG_ID
}

pub const fn client_msg_index(id: MsgId) -> Option<i32> {
    if !is_client_msg_id(id) {
        return None;
    }
    Some((id - START_CLIENT_MSG_ID) as i32)
}

pub const fn client_msg_by_index(index: i32) -> Option<MsgId> {
    if index < 0 {
        return None;
    }
    let id = START_CLIENT_MSG_ID + index as MsgId;
    if is_client_msg_id(id) { Some(id) } else { None }
}

pub const fn is_story_msg_id(id: MsgId) -> bool {
    id >= START_STORY_MSG_ID && id < END_STORY_MSG_ID
}

pub const fn story_id_from_msg_id(id: MsgId) -> Option<StoryId> {
    if !is_story_msg_id(id) {
        return None;
    }
    Some((id - START_STORY_MSG_ID) as StoryId)
}

pub const fn story_id_to_msg_id(id: StoryId) -> Option<MsgId> {
    if id < 0 {
        return None;
    }
    let msg_id = START_STORY_MSG_ID + id as MsgId;
    if is_story_msg_id(msg_id) {
        Some(msg_id)
    } else {
        None
    }
}

pub const fn is_server_msg_id(id: MsgId) -> bool {
    id > 0 && id < SERVER_MAX_MSG_ID
}

pub const fn is_scheduled_msg_id(id: MsgId) -> bool {
    id > SERVER_MAX_MSG_ID && id < SCHEDULED_MAX_MSG_ID
}

pub const fn scheduled_msg_id_from_server(id: MsgId) -> Option<MsgId> {
    if !is_server_msg_id(id) {
        return None;
    }
    let local = SERVER_MAX_MSG_ID + id + 1;
    if is_scheduled_msg_id(local) {
        Some(local)
    } else {
        None
    }
}

pub const fn server_msg_id_from_scheduled(id: MsgId) -> Option<MsgId> {
    if !is_scheduled_msg_id(id) {
        return None;
    }
    let server = id - SERVER_MAX_MSG_ID - 1;
    if is_server_msg_id(server) {
        Some(server)
    } else {
        None
    }
}

pub const fn is_shortcut_msg_id(id: MsgId) -> bool {
    id > SCHEDULED_MAX_MSG_ID && id < SHORTCUT_MAX_MSG_ID
}

pub const fn shortcut_msg_id_from_server(id: MsgId) -> Option<MsgId> {
    if !is_server_msg_id(id) {
        return None;
    }
    let local = SCHEDULED_MAX_MSG_ID + id + 1;
    if is_shortcut_msg_id(local) {
        Some(local)
    } else {
        None
    }
}

pub const fn server_msg_id_from_shortcut(id: MsgId) -> Option<MsgId> {
    if !is_shortcut_msg_id(id) {
        return None;
    }
    let server = id - SCHEDULED_MAX_MSG_ID - 1;
    if is_server_msg_id(server) {
        Some(server)
    } else {
        None
    }
}

pub const fn is_welcome_msg_id(id: MsgId) -> bool {
    id > SHORTCUT_MAX_MSG_ID && id < WELCOME_MAX_MSG_ID
}

pub const fn welcome_msg_id_from_server(id: MsgId) -> Option<MsgId> {
    if !is_server_msg_id(id) {
        return None;
    }
    let local = SHORTCUT_MAX_MSG_ID + id + 1;
    if is_welcome_msg_id(local) {
        Some(local)
    } else {
        None
    }
}

pub const fn server_msg_id_from_welcome(id: MsgId) -> Option<MsgId> {
    if !is_welcome_msg_id(id) {
        return None;
    }
    let server = id - SHORTCUT_MAX_MSG_ID - 1;
    if is_server_msg_id(server) {
        Some(server)
    } else {
        None
    }
}

pub const fn is_special_msg_id(id: MsgId) -> bool {
    matches!(
        id,
        SHOW_AT_THE_END_MSG_ID
            | SWITCH_AT_TOP_MSG_ID
            | SHOW_AND_START_BOT_MSG_ID
            | SHOW_AND_MAYBE_START_BOT_MSG_ID
            | SHOW_FOR_CHOOSE_MESSAGES_MSG_ID
    )
}

pub fn server_tl_id(id: MsgId) -> Result<i32, IdRangeError> {
    if !is_server_msg_id(id) {
        return Err(IdRangeError::ExpectedServerId(id));
    }
    i32::try_from(id).map_err(|_| IdRangeError::ExpectedTelegramInt(id))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdRangeError {
    ExpectedServerId(MsgId),
    ExpectedTelegramInt(MsgId),
}

impl fmt::Display for IdRangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ExpectedServerId(id) => write!(f, "expected a server message id, got {id}"),
            Self::ExpectedTelegramInt(id) => {
                write!(f, "message id does not fit Telegram int: {id}")
            }
        }
    }
}

impl Error for IdRangeError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdReassignment {
    random_id: RandomId,
    local: FullMsgId,
    server: FullMsgId,
}

impl IdReassignment {
    pub const fn random_id(self) -> RandomId {
        self.random_id
    }

    pub const fn local(self) -> FullMsgId {
        self.local
    }

    pub const fn server(self) -> FullMsgId {
        self.server
    }

    pub fn server_key(self) -> MessageKey {
        self.server
            .server_key()
            .expect("IdReassignment validates its server id")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RekeyError {
    ZeroRandomId,
    ExpectedClientId(MsgId),
    ExpectedServerId(MsgId),
    RandomIdNotFound(RandomId),
    DuplicateRandomId(RandomId),
    ConflictingLocalId(FullMsgId),
}

impl fmt::Display for RekeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroRandomId => f.write_str("random id must be nonzero"),
            Self::ExpectedClientId(id) => write!(f, "expected a client message id, got {id}"),
            Self::ExpectedServerId(id) => write!(f, "expected a server message id, got {id}"),
            Self::RandomIdNotFound(random) => write!(f, "random id is not registered: {random}"),
            Self::DuplicateRandomId(random) => {
                write!(f, "random id is already registered: {random}")
            }
            Self::ConflictingLocalId(id) => write!(
                f,
                "local message id is registered with another random id: {}",
                id.msg
            ),
        }
    }
}

impl Error for RekeyError {}

#[derive(Clone, Debug, Default)]
pub struct RandomIdRegistry {
    by_random: HashMap<RandomId, FullMsgId>,
    by_local: HashMap<FullMsgId, RandomId>,
}

impl RandomIdRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.by_random.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_random.is_empty()
    }

    pub fn register(&mut self, random_id: RandomId, local: FullMsgId) -> Result<(), RekeyError> {
        if random_id == 0 {
            return Err(RekeyError::ZeroRandomId);
        }
        if !local.is_client_msg_id() {
            return Err(RekeyError::ExpectedClientId(local.msg));
        }
        if self.by_random.contains_key(&random_id) {
            return Err(RekeyError::DuplicateRandomId(random_id));
        }
        if self.by_local.contains_key(&local) {
            return Err(RekeyError::ConflictingLocalId(local));
        }
        self.by_random.insert(random_id, local);
        self.by_local.insert(local, random_id);
        Ok(())
    }

    pub fn resolve(&self, random_id: RandomId) -> Option<FullMsgId> {
        self.by_random.get(&random_id).copied()
    }

    pub fn random_for(&self, local: FullMsgId) -> Option<RandomId> {
        self.by_local.get(&local).copied()
    }

    pub fn forget(&mut self, random_id: RandomId) -> Option<FullMsgId> {
        let local = self.by_random.remove(&random_id)?;
        self.by_local.remove(&local);
        Some(local)
    }

    pub fn rekey(
        &mut self,
        random_id: RandomId,
        server_id: MsgId,
    ) -> Result<IdReassignment, RekeyError> {
        if !is_server_msg_id(server_id) {
            return Err(RekeyError::ExpectedServerId(server_id));
        }
        let local = self
            .resolve(random_id)
            .ok_or(RekeyError::RandomIdNotFound(random_id))?;
        let server = local.with_msg(server_id);
        let forgotten = self
            .forget(random_id)
            .expect("the random id was resolved immediately before rekey");
        debug_assert_eq!(forgotten, local);
        Ok(IdReassignment {
            random_id,
            local,
            server,
        })
    }
}

#[derive(Clone, Debug)]
pub struct LocalIdAllocator {
    peer: PeerId,
    next: MsgId,
}

impl LocalIdAllocator {
    pub const fn new(peer: PeerId) -> Self {
        Self {
            peer,
            next: START_CLIENT_MSG_ID,
        }
    }

    pub fn allocate(&mut self) -> Option<FullMsgId> {
        if self.next >= END_CLIENT_MSG_ID {
            return None;
        }
        let id = FullMsgId::new(self.peer, self.next);
        self.next += 1;
        Some(id)
    }
}

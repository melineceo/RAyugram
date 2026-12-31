use super::{
    ids::{MessageKey, PeerId},
    media::MediaRecord,
    text::FormattedText,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServiceAction {
    Empty,
    PinMessage { message_id: Option<i32> },
    NewTitle { title: String },
    NewPhoto { photo_id: Option<i64> },
    DeletePhoto,
    UserJoined,
    UserLeft,
    ChatCreated { title: String },
    ChannelCreated { title: String },
    MigratedTo { channel_id: i64 },
    MigratedFrom { title: String, chat_id: i64 },
    TtlChanged { period: i64 },
    Unsupported { kind: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplyHeader {
    pub message_id: i32,
    pub peer: Option<PeerId>,
    pub top_message_id: Option<i32>,
    pub quote: Option<FormattedText>,
    pub quote_offset: Option<u32>,
    pub forum_topic: bool,
    pub scheduled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForwardHeader {
    pub peer: Option<PeerId>,
    pub message_id: Option<i32>,
    pub date: i64,
    pub author: Option<String>,
    pub imported: bool,
    pub saved_from_peer: Option<PeerId>,
    pub saved_from_message_id: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Reaction {
    Emoji(String),
    CustomEmoji(i64),
    Paid,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReactionCount {
    pub reaction: Reaction,
    pub count: u32,
    pub chosen: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerReaction {
    pub peer: PeerId,
    pub reaction: Reaction,
    pub date: i64,
    pub big: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MessageReactions {
    pub counts: Vec<ReactionCount>,
    pub recent: Vec<PeerReaction>,
    pub can_see_list: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MessageContent {
    Empty,
    Media(MediaRecord),
    Service(ServiceAction),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageRecord {
    pub key: MessageKey,
    pub sender: Option<PeerId>,
    pub text: FormattedText,
    pub content: MessageContent,
    pub timestamp: i64,
    pub edit_timestamp: Option<i64>,
    pub outgoing: bool,
    pub mentioned: bool,
    pub silent: bool,
    pub pinned: bool,
    pub has_spoiler: bool,
    pub reply: Option<ReplyHeader>,
    pub forward: Option<ForwardHeader>,
    pub grouped_id: Option<i64>,
    pub reactions: MessageReactions,
    pub views: Option<u32>,
    pub forwards: Option<u32>,
    pub reply_count: Option<u32>,
}

impl MessageRecord {
    pub fn new(key: MessageKey, timestamp: i64) -> Self {
        Self {
            key,
            sender: None,
            text: FormattedText::default(),
            content: MessageContent::Empty,
            timestamp,
            edit_timestamp: None,
            outgoing: false,
            mentioned: false,
            silent: false,
            pinned: false,
            has_spoiler: false,
            reply: None,
            forward: None,
            grouped_id: None,
            reactions: MessageReactions::default(),
            views: None,
            forwards: None,
            reply_count: None,
        }
    }

    pub fn is_valid(&self) -> bool {
        self.key.is_valid() && self.media().is_none_or(|media| media.message == self.key)
    }

    pub fn is_service(&self) -> bool {
        matches!(&self.content, MessageContent::Service(_))
    }

    pub fn media(&self) -> Option<&MediaRecord> {
        match &self.content {
            MessageContent::Media(media) => Some(media),
            _ => None,
        }
    }
}

use super::ids::PeerId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PeerKind {
    User,
    Group,
    Channel,
    Community,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PeerPhoto {
    pub id: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerRecord {
    pub id: PeerId,
    pub kind: PeerKind,
    pub title: String,
    pub usernames: Vec<String>,
    pub photo: Option<PeerPhoto>,
    pub is_self: bool,
    pub is_bot: bool,
    pub is_contact: bool,
    pub is_mutual_contact: bool,
    pub is_broadcast: bool,
    pub is_deleted: bool,
    pub is_verified: bool,
    pub is_scam: bool,
    pub is_fake: bool,
    pub is_premium: bool,
}

impl PeerRecord {
    pub fn new(id: PeerId, kind: PeerKind, title: impl Into<String>) -> Self {
        Self {
            id,
            kind,
            title: title.into(),
            usernames: Vec::new(),
            photo: None,
            is_self: false,
            is_bot: false,
            is_contact: false,
            is_mutual_contact: false,
            is_broadcast: false,
            is_deleted: false,
            is_verified: false,
            is_scam: false,
            is_fake: false,
            is_premium: false,
        }
    }

    pub fn username(&self) -> Option<&str> {
        self.usernames.first().map(String::as_str)
    }
}

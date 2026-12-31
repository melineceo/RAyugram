//! Data::RecentPeers. This is the account's local search history. It is
//! independent of contacts.getTopPeers, which must never be reset by Clear.
use super::RAyugramApp;
use crate::{
    model::{Chat, ChatKind},
    storage::{atomic::write_atomic, protected},
};
use grammers_session::types::PeerId;
use std::{
    io,
    path::{Path, PathBuf},
};

const LIMIT: usize = 48;

#[derive(Default)]
pub(crate) struct RecentPeers {
    owner: Option<i64>,
    list: Vec<Chat>,
}

// Explicitly drop all message data. Unknown results can outlive a page from
// contacts.search, but we never persist their message text or access hash.
fn header(chat: &Chat) -> Chat {
    Chat {
        id: chat.id,
        name_color: chat.name_color.clone(),
        title: chat.title.clone(),
        username: chat.username.clone(),
        kind: chat.kind,
        bot: chat.bot,
        bot_has_main_app: chat.bot_has_main_app,
        marks: chat.marks,
        verified: chat.verified,
        scam: chat.scam,
        fake: chat.fake,
        members_count: chat.members_count,
        broadcast: chat.broadcast,
        forum: chat.forum,
        community: chat.community,
        direct_messages: chat.direct_messages,
        auto_translation: chat.auto_translation,
        preview: String::new(),
        preview_style: Default::default(),
        preview_sender: None,
        preview_sender_id: None,
        preview_thumbnail: None,
        timestamp: 0,
        unread: 0,
        top_message: 0,
        outgoing: false,
        pinned: false,
        pin_order: None,
        read_outbox_max_id: 0,
        presence: None,
    }
}

fn binding(owner: i64) -> String {
    format!("RAyugram search suggestions v1/{owner}")
}
fn file(path: &Path, owner: i64) -> PathBuf {
    path.with_file_name(format!("recent-peers-{owner}.bin"))
}

impl RecentPeers {
    pub(crate) fn list(&self) -> &[Chat] {
        &self.list
    }
    pub(crate) fn get(&self, id: i64) -> Option<&Chat> {
        self.list.iter().find(|c| c.id == id)
    }

    fn bump(&mut self, chat: &Chat) {
        self.list.retain(|c| c.id != chat.id);
        self.list.insert(0, header(chat));
        self.list.truncate(LIMIT);
    }

    fn read(path: &Path, owner: i64) -> io::Result<Vec<Chat>> {
        let blob = protected::small_file(&file(path, owner), 512 * 1024)?;
        let data = protected::open(binding(owner).as_bytes(), &blob)?;
        let stored: Vec<Chat> = serde_json::from_slice(&data)?;
        let mut seen = std::collections::HashSet::new();
        Ok(stored
            .iter()
            .filter(|c| {
                c.kind != ChatKind::Archive
                    && PeerId::from_bot_api_dialog_id(c.id).is_some()
                    && seen.insert(c.id)
            })
            .take(LIMIT)
            .map(header)
            .collect())
    }

    fn write(&self, path: &Path, owner: i64) -> io::Result<()> {
        let path = file(path, owner);
        if self.list.is_empty() {
            return match std::fs::remove_file(path) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                result => result,
            };
        }
        let json = serde_json::to_vec(&self.list)?;
        let data = protected::seal(binding(owner).as_bytes(), &json)?;
        write_atomic(&path, &data)
    }
}

impl RAyugramApp {
    pub(crate) fn load_recents(&mut self) {
        let owner = self.account.id;
        if self.recent_peers.owner == Some(owner) {
            return;
        }
        let list = self
            .session_path()
            .and_then(|path| match RecentPeers::read(path, owner) {
                Ok(list) => Some(list),
                Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                Err(error) => {
                    tracing::warn!(%error,"Cannot load recent peers");
                    None
                }
            })
            .unwrap_or_default();
        self.recent_peers = RecentPeers {
            owner: Some(owner),
            list,
        };
    }
    pub(crate) fn remember_recent(&mut self, id: i64) {
        self.load_recents();
        let Some(chat) = self
            .chats
            .iter()
            .chain(&self.archived_chats)
            .chain(self.recent_peers.list())
            .find(|chat| chat.id == id && chat.kind != ChatKind::Archive)
            .map(header)
            .or_else(|| {
                self.global_search.page.peers.get(&id).map(|peer| {
                    let name = match peer {
                        grammers_client::peer::Peer::User(user) if user.is_self() => {
                            "Избранное".to_owned()
                        }
                        grammers_client::peer::Peer::User(user) => user.full_name(),
                        _ => peer.name().unwrap_or_default().to_owned(),
                    };
                    crate::telegram::discovery_chat(peer, name)
                })
            })
        else {
            return;
        };
        self.recent_peers.bump(&chat);
        self.write_recents();
    }
    pub(crate) fn forget_recent(&mut self, id: Option<i64>) {
        if let Some(id) = id {
            self.load_recents();
            self.recent_peers.list.retain(|chat| chat.id != id);
        } else {
            self.recent_peers = RecentPeers {
                owner: Some(self.account.id),
                list: Vec::new(),
            };
        }
        self.write_recents();
    }
    fn write_recents(&self) {
        if let Some(path) = self.session_path()
            && let Err(error) = self.recent_peers.write(path, self.account.id)
        {
            tracing::warn!(%error,"Cannot save recent peers");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn peer(n: i64) -> Chat {
        Chat {
            id: n,
            title: format!("Contact {n}"),
            username: None,
            kind: ChatKind::Private,
            name_color: None,
            preview: "private preview".into(),
            preview_style: Default::default(),
            top_message: 20,
            preview_sender: Some("private name".into()),
            preview_sender_id: Some(215),
            preview_thumbnail: None,
            timestamp: 20,
            unread: 8,
            outgoing: true,
            pinned: true,
            bot: false,
            bot_has_main_app: false,
            marks: Default::default(),
            pin_order: Some(1),
            read_outbox_max_id: 4,
            verified: false,
            scam: false,
            fake: false,
            presence: Some(crate::model::Presence::Online { expires: i32::MAX }),
            members_count: None,
            broadcast: false,
            forum: false,
            community: false,
            direct_messages: false,
            auto_translation: false,
        }
    }
    #[test]
    fn newest_first_unique_bounded_and_no_message_data() {
        let mut peers = RecentPeers::default();
        for id in 1..=54 {
            peers.bump(&peer(id));
        }
        peers.bump(&peer(35));
        assert_eq!(peers.list().len(), 48);
        assert_eq!(peers.list()[0].id, 35);
        assert_eq!(peers.list()[1].id, 54);
        assert_eq!(peers.list().last().unwrap().id, 7);
        assert_eq!(peers.list().iter().filter(|p| p.id == 35).count(), 1);
        assert!(
            !serde_json::to_string(peers.list())
                .unwrap()
                .contains("private ")
        );
        assert!(!peers.list()[0].pinned);
        assert_eq!(peers.list()[0].unread, 0);
    }
    #[cfg(windows)]
    #[test]
    fn persisted_history_is_bound_to_its_owner_and_clear_is_local() {
        let temp = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&temp).unwrap();
        let path = &temp.join("test.session");
        let mut peers = RecentPeers::default();
        peers.bump(&peer(42));
        peers.write(path, 101).unwrap();
        assert_eq!(RecentPeers::read(path, 101).unwrap()[0].id, 42);
        let blob = std::fs::read(file(path, 101)).unwrap();
        assert!(!blob.windows(10).any(|data| data == b"Contact 42"));
        std::fs::write(file(path, 102), blob).unwrap();
        assert!(RecentPeers::read(path, 102).is_err());
        peers.list.clear();
        peers.write(path, 101).unwrap();
        assert!(!file(path, 101).exists());
        assert!(file(path, 102).is_file());
        peers.write(path, 102).unwrap();
        std::fs::remove_dir(temp).unwrap();
    }
}

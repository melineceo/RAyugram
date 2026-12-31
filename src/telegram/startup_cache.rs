use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::{model::Chat, storage::atomic::write_atomic};
use grammers_tl_types::{Deserializable, Serializable, types::messages::DialogFilters};

// Only the first screenful of real dialog data is stored. The server remains
// the source of the dialog cursor, permissions and unread counts.
const DIALOG_CACHE_LIMIT: u64 = 2 * 1024 * 1024;
use crate::storage::cache::{self, AVATAR_SLOTS, STICKER_SLOTS, Category, Store};
pub(super) const STICKER_LIMIT: usize = 512 * 1024;
const AVATAR_LIMIT: usize = 32 * 1024;

#[derive(Clone)]
pub(super) struct Cache { root: PathBuf, pub(super) media: Store }

impl Cache {
    pub(super) fn new(session: &Path) -> Self {
        Self { root: cache::root(session), media: Store::new(session) }
    }

    pub(super) fn load_dialogs(&self, account: i64) -> Option<Vec<Chat>> {
        let path = self.root.join("dialogs.json");
        let bytes = read_limited(&path, DIALOG_CACHE_LIMIT)?;
        let (owner, dialogs): (i64, Vec<Chat>) = serde_json::from_slice(&bytes).ok()?;
        (account > 0 && owner == account).then_some(dialogs)
    }

    pub(super) fn save_dialogs(&self, account: i64, dialogs: &[Chat]) {
        if account > 0
            && let Ok(bytes) = serde_json::to_vec(&(account, dialogs))
            && bytes.len() as u64 <= DIALOG_CACHE_LIMIT
        {
            let _ = write_atomic(&self.root.join("dialogs.json"), &bytes);
        }
    }

    pub(super) fn load_filters(&self, account: i64) -> Option<DialogFilters> {
        let bytes = read_limited(&self.root.join("filters.tl"), DIALOG_CACHE_LIMIT)?;
        if account <= 0 || bytes.get(..8)? != account.to_le_bytes() {
            return None;
        }
        DialogFilters::from_bytes(&bytes[8..]).ok()
    }

    pub(super) fn save_filters(&self, account: i64, filters: &DialogFilters) {
        if account <= 0 {
            return;
        }
        let mut bytes = account.to_le_bytes().to_vec();
        filters.serialize(&mut |chunk| bytes.extend_from_slice(chunk));
        if bytes.len() as u64 <= DIALOG_CACHE_LIMIT {
            let _ = write_atomic(&self.root.join("filters.tl"), &bytes);
        }
    }

    pub(super) fn read_sticker(&self, id: i64) -> Option<Vec<u8>> {
        let mut bytes = self.media.read_slot(&self.sticker_path(id), STICKER_LIMIT as u64 + 8)?;
        if bytes.len() <= 8 || bytes[..8] != id.to_le_bytes() {
            return None;
        }
        bytes.drain(..8);
        Some(bytes)
    }

    pub(super) fn write_sticker(&self, id: i64, bytes: &[u8]) {
        if bytes.is_empty() || bytes.len() > STICKER_LIMIT {
            return;
        }
        let mut entry = Vec::with_capacity(8 + bytes.len());
        entry.extend_from_slice(&id.to_le_bytes());
        entry.extend_from_slice(bytes);
        self.media.write_slot(&self.sticker_path(id), Category::Sticker, &entry);
    }

    fn sticker_path(&self, id: i64) -> PathBuf {
        self.slot("stickers", id, STICKER_SLOTS)
    }

    pub(super) fn read_avatar(&self, account: i64, peer: i64, photo: i64) -> Option<Vec<u8>> {
        let mut bytes = self.media.read_slot(&self.slot("avatars", peer, AVATAR_SLOTS), AVATAR_LIMIT as u64 + 24)?;
        if bytes.len() <= 24
            || bytes[..8] != account.to_le_bytes()
            || bytes[8..16] != peer.to_le_bytes()
            || bytes[16..24] != photo.to_le_bytes()
        {
            return None;
        }
        bytes.drain(..24);
        Some(bytes)
    }

    pub(super) fn write_avatar(&self, account: i64, peer: i64, photo: i64, bytes: &[u8]) {
        if account <= 0 || bytes.is_empty() || bytes.len() > AVATAR_LIMIT {
            return;
        }
        let mut entry = Vec::with_capacity(24 + bytes.len());
        entry.extend_from_slice(&account.to_le_bytes());
        entry.extend_from_slice(&peer.to_le_bytes());
        entry.extend_from_slice(&photo.to_le_bytes());
        entry.extend_from_slice(bytes);
        self.media.write_slot(&self.slot("avatars", peer, AVATAR_SLOTS), Category::Image, &entry);
    }

    fn slot(&self, directory: &str, id: i64, slots: u64) -> PathBuf {
        let id = id as u64;
        let slot = (id ^ (id >> 32)).wrapping_mul(0x9e3779b97f4a7c15) >> (64 - slots.ilog2());
        self.root.join(directory).join(slot.to_string())
    }
}

fn read_limited(path: &Path, limit: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut file = fs::File::open(path).ok()?.take(limit + 1);
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn cached_avatar_is_valid_only_for_its_account_peer_and_current_photo() {
        let directory = std::env::temp_dir().join(format!("rayugram-avatar-cache-{}", uuid::Uuid::new_v4()));
        let cache = Cache::new(&directory.join("session.sqlite3"));
        let peer = -1000000000042;
        cache.write_avatar(7, peer, 123, b"first photo");
        assert_eq!(cache.read_avatar(7, peer, 123).as_deref(), Some(b"first photo".as_slice()));
        assert!(cache.read_avatar(8, peer, 123).is_none());
        assert!(cache.read_avatar(7, peer - 1, 123).is_none());
        assert!(cache.read_avatar(7, peer, 124).is_none());
        cache.write_avatar(7, peer, 124, b"new photo");
        assert!(cache.read_avatar(7, peer, 123).is_none());
        assert_eq!(cache.read_avatar(7, peer, 124).as_deref(), Some(b"new photo".as_slice()));
        fs::remove_file(cache.slot("avatars", peer, AVATAR_SLOTS)).unwrap();
        fs::remove_dir(cache.root.join("avatars")).unwrap();
        fs::remove_dir(cache.root).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn warm_cache_keeps_dialogs_scoped_to_the_account_and_checks_sticker_identity() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("rayugram-cache-{}-{stamp}", std::process::id()));
        let cache = Cache::new(&directory.join("session.sqlite3"));
        let chat = crate::app::test_dialog(17);
        cache.save_dialogs(41, &[chat]);
        assert_eq!(cache.load_dialogs(41).unwrap()[0].id, 17);
        assert!(cache.load_dialogs(42).is_none());
        cache.save_filters(
            41,
            &DialogFilters {
                tags_enabled: true,
                filters: vec![grammers_tl_types::enums::DialogFilter::Default],
            },
        );
        assert!(cache.load_filters(41).unwrap().tags_enabled);
        assert!(cache.load_filters(42).is_none());

        let id = 19;
        let colliding = (20..10_000)
            .find(|&other| cache.sticker_path(other) == cache.sticker_path(id))
            .unwrap();
        cache.write_sticker(id, b"first");
        assert_eq!(cache.read_sticker(id).as_deref(), Some(b"first".as_slice()));
        cache.write_sticker(colliding, b"second");
        assert!(cache.read_sticker(id).is_none());
        assert_eq!(
            cache.read_sticker(colliding).as_deref(),
            Some(b"second".as_slice())
        );

        fs::remove_file(cache.sticker_path(colliding)).unwrap();
        fs::remove_file(cache.root.join("dialogs.json")).unwrap();
        fs::remove_file(cache.root.join("filters.tl")).unwrap();
        fs::remove_dir(cache.root.join("stickers")).unwrap();
        fs::remove_dir(cache.root).unwrap();
        fs::remove_dir(directory).unwrap();
    }
}

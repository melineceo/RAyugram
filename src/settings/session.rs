use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const DEFAULT_CACHE_SIZE_BYTES: u64 = 1024 * 1024 * 1024;
pub const DEFAULT_CACHE_TIME_SECONDS: u32 = 31 * 24 * 60 * 60;
pub const MAX_CACHE_ENTRY_BYTES: u64 = 10 * 1024 * 1024;
pub const MIN_NORMAL_CACHE_BYTES: u64 = 100 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DefaultNotify {
    User,
    Group,
    Broadcast,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ThreadKey {
    pub peer_id: i64,
    pub topic_root_id: i32,
    pub monoforum_peer_id: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CacheSettings {
    pub normal_size_bytes: u64,
    pub media_size_bytes: u64,
    pub time_limit_seconds: u32,
}

impl Default for CacheSettings {
    fn default() -> Self {
        Self {
            normal_size_bytes: DEFAULT_CACHE_SIZE_BYTES,
            media_size_bytes: DEFAULT_CACHE_SIZE_BYTES,
            time_limit_seconds: DEFAULT_CACHE_TIME_SECONDS,
        }
    }
}

impl CacheSettings {
    pub fn total_size_bytes(&self) -> u64 {
        self.normal_size_bytes.saturating_add(self.media_size_bytes)
    }

    pub fn normalize(&mut self) {
        if self.normal_size_bytes < MIN_NORMAL_CACHE_BYTES
            || self.normal_size_bytes <= MAX_CACHE_ENTRY_BYTES
        {
            self.normal_size_bytes = DEFAULT_CACHE_SIZE_BYTES;
        }
        if self.media_size_bytes <= MAX_CACHE_ENTRY_BYTES {
            self.media_size_bytes = DEFAULT_CACHE_SIZE_BYTES;
        }
    }

    pub fn is_valid(&self) -> bool {
        self.normal_size_bytes >= MIN_NORMAL_CACHE_BYTES
            && self.normal_size_bytes > MAX_CACHE_ENTRY_BYTES
            && self.media_size_bytes > MAX_CACHE_ENTRY_BYTES
            && self.normal_size_bytes <= self.total_size_bytes()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionSettings {
    pub archive_collapsed: bool,
    pub archive_in_main_menu: bool,
    pub dialogs_filters_enabled: bool,
    pub phone_number_hidden: bool,
    pub cache: CacheSettings,
    pub mute_periods: Vec<i64>,
    pub default_ringtone_volumes: BTreeMap<DefaultNotify, u16>,
    pub thread_ringtone_volumes: BTreeMap<ThreadKey, u16>,
}

impl Default for SessionSettings {
    fn default() -> Self {
        Self {
            archive_collapsed: false,
            archive_in_main_menu: false,
            dialogs_filters_enabled: false,
            phone_number_hidden: false,
            cache: CacheSettings::default(),
            mute_periods: Vec::new(),
            default_ringtone_volumes: BTreeMap::new(),
            thread_ringtone_volumes: BTreeMap::new(),
        }
    }
}

impl SessionSettings {
    pub fn normalize(&mut self) {
        self.cache.normalize();
        self.mute_periods.sort_unstable();
        self.mute_periods.dedup();
        if self.mute_periods.len() > 2 {
            self.mute_periods.drain(..self.mute_periods.len() - 2);
        }
        self.default_ringtone_volumes
            .retain(|_, volume| (1..=100).contains(volume));
        self.thread_ringtone_volumes
            .retain(|_, volume| (1..=100).contains(volume));
    }

    pub fn set_default_ringtone_volume(&mut self, kind: DefaultNotify, volume: u16) {
        set_volume(&mut self.default_ringtone_volumes, kind, volume);
    }

    pub fn set_thread_ringtone_volume(&mut self, thread: ThreadKey, volume: u16) {
        set_volume(&mut self.thread_ringtone_volumes, thread, volume);
    }

    pub fn default_ringtone_volume(&self, kind: DefaultNotify) -> u16 {
        self.default_ringtone_volumes
            .get(&kind)
            .copied()
            .unwrap_or(100)
    }

    pub fn thread_ringtone_volume(&self, thread: ThreadKey, default_kind: DefaultNotify) -> u16 {
        self.thread_ringtone_volumes
            .get(&thread)
            .copied()
            .unwrap_or_else(|| self.default_ringtone_volume(default_kind))
    }
}

fn set_volume<K: Ord>(volumes: &mut BTreeMap<K, u16>, key: K, volume: u16) {
    if (1..=100).contains(&volume) {
        volumes.insert(key, volume);
    } else {
        volumes.remove(&key);
    }
}

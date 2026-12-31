#![allow(dead_code)]

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Visitor};

pub const GLOBAL_GHOST_PROFILE_ID: u64 = 0;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(u8)]
pub enum SendWithoutSoundOption {
    #[default]
    Never = 0,
    InGhostMode = 1,
    Always = 2,
}

impl Serialize for SendWithoutSoundOption {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_u8(*self as u8)
    }
}

struct SendWithoutSoundVisitor;

impl<'de> Visitor<'de> for SendWithoutSoundVisitor {
    type Value = SendWithoutSoundOption;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a ghost sound option number or a legacy boolean")
    }

    fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E> {
        Ok(if value {
            SendWithoutSoundOption::Always
        } else {
            SendWithoutSoundOption::Never
        })
    }

    fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E> {
        Ok(match value {
            1 => SendWithoutSoundOption::InGhostMode,
            2 => SendWithoutSoundOption::Always,
            _ => SendWithoutSoundOption::Never,
        })
    }

    fn visit_i64<E: serde::de::Error>(self, value: i64) -> Result<Self::Value, E> {
        self.visit_u64(value.max(0) as u64)
    }
}

impl<'de> Deserialize<'de> for SendWithoutSoundOption {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_any(SendWithoutSoundVisitor)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GhostModeReduction {
    pub active: bool,
    pub use_scheduled_messages: bool,
    pub send_without_sound: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GhostModeAccountSettings {
    send_read_messages: bool,
    send_read_stories: bool,
    send_online_packets: bool,
    send_upload_progress: bool,
    send_offline_packet_after_online: bool,
    mark_read_after_action: bool,
    use_scheduled_messages: bool,
    send_without_sound: SendWithoutSoundOption,
    suggest_ghost_mode_before_viewing_story: bool,
    send_read_messages_locked: bool,
    send_read_stories_locked: bool,
    send_online_packets_locked: bool,
    send_upload_progress_locked: bool,
    send_offline_packet_after_online_locked: bool,
}

impl Default for GhostModeAccountSettings {
    fn default() -> Self {
        Self {
            send_read_messages: true,
            send_read_stories: true,
            send_online_packets: true,
            send_upload_progress: true,
            send_offline_packet_after_online: false,
            mark_read_after_action: true,
            use_scheduled_messages: false,
            send_without_sound: SendWithoutSoundOption::Never,
            suggest_ghost_mode_before_viewing_story: true,
            send_read_messages_locked: false,
            send_read_stories_locked: false,
            send_online_packets_locked: false,
            send_upload_progress_locked: false,
            send_offline_packet_after_online_locked: false,
        }
    }
}

impl GhostModeAccountSettings {
    pub fn reduce(&self) -> GhostModeReduction {
        let active = (self.send_read_messages_locked || !self.send_read_messages)
            && (self.send_read_stories_locked || !self.send_read_stories)
            && (self.send_online_packets_locked || !self.send_online_packets)
            && (self.send_upload_progress_locked || !self.send_upload_progress)
            && (self.send_offline_packet_after_online_locked
                || self.send_offline_packet_after_online);

        GhostModeReduction {
            active,
            use_scheduled_messages: active && self.use_scheduled_messages,
            send_without_sound: match self.send_without_sound {
                SendWithoutSoundOption::Never => false,
                SendWithoutSoundOption::InGhostMode => active,
                SendWithoutSoundOption::Always => true,
            },
        }
    }

    pub fn is_ghost_mode_active(&self) -> bool {
        self.reduce().active
    }

    pub fn is_use_scheduled_messages(&self) -> bool {
        self.reduce().use_scheduled_messages
    }

    pub fn should_send_without_sound(&self) -> bool {
        self.reduce().send_without_sound
    }

    pub fn set_ghost_mode_enabled(&mut self, enabled: bool) -> bool {
        let before = self.clone();
        if !self.send_read_messages_locked {
            self.send_read_messages = !enabled;
        }
        if !self.send_read_stories_locked {
            self.send_read_stories = !enabled;
        }
        if !self.send_online_packets_locked {
            self.send_online_packets = !enabled;
        }
        if !self.send_upload_progress_locked {
            self.send_upload_progress = !enabled;
        }
        if !self.send_offline_packet_after_online_locked {
            self.send_offline_packet_after_online = enabled;
        }
        *self != before
    }

    pub fn copy_from(&mut self, other: &Self) {
        *self = other.clone();
    }

    pub fn send_read_messages(&self) -> bool {
        self.send_read_messages
    }

    pub fn send_read_stories(&self) -> bool {
        self.send_read_stories
    }

    pub fn send_online_packets(&self) -> bool {
        self.send_online_packets
    }

    pub fn send_upload_progress(&self) -> bool {
        self.send_upload_progress
    }

    pub fn send_offline_packet_after_online(&self) -> bool {
        self.send_offline_packet_after_online
    }

    pub fn mark_read_after_action(&self) -> bool {
        self.mark_read_after_action
    }

    pub fn use_scheduled_messages(&self) -> bool {
        self.use_scheduled_messages
    }

    pub fn send_without_sound(&self) -> SendWithoutSoundOption {
        self.send_without_sound
    }

    pub fn suggest_ghost_mode_before_viewing_story(&self) -> bool {
        self.suggest_ghost_mode_before_viewing_story
    }

    pub fn send_read_messages_locked(&self) -> bool {
        self.send_read_messages_locked
    }

    pub fn send_read_stories_locked(&self) -> bool {
        self.send_read_stories_locked
    }

    pub fn send_online_packets_locked(&self) -> bool {
        self.send_online_packets_locked
    }

    pub fn send_upload_progress_locked(&self) -> bool {
        self.send_upload_progress_locked
    }

    pub fn send_offline_packet_after_online_locked(&self) -> bool {
        self.send_offline_packet_after_online_locked
    }

    pub fn send_read_messages_mut(&mut self) -> &mut bool {
        &mut self.send_read_messages
    }

    pub fn send_online_packets_mut(&mut self) -> &mut bool {
        &mut self.send_online_packets
    }

    pub fn send_upload_progress_mut(&mut self) -> &mut bool {
        &mut self.send_upload_progress
    }

    pub fn send_offline_packet_after_online_mut(&mut self) -> &mut bool {
        &mut self.send_offline_packet_after_online
    }

    pub fn use_scheduled_messages_mut(&mut self) -> &mut bool {
        &mut self.use_scheduled_messages
    }

    pub fn send_without_sound_mut(&mut self) -> &mut SendWithoutSoundOption {
        &mut self.send_without_sound
    }

    pub fn set_send_read_messages(&mut self, value: bool) -> bool {
        replace_changed(&mut self.send_read_messages, value)
    }

    pub fn set_send_read_stories(&mut self, value: bool) -> bool {
        replace_changed(&mut self.send_read_stories, value)
    }

    pub fn set_send_online_packets(&mut self, value: bool) -> bool {
        replace_changed(&mut self.send_online_packets, value)
    }

    pub fn set_send_upload_progress(&mut self, value: bool) -> bool {
        replace_changed(&mut self.send_upload_progress, value)
    }

    pub fn set_send_offline_packet_after_online(&mut self, value: bool) -> bool {
        replace_changed(&mut self.send_offline_packet_after_online, value)
    }

    pub fn set_mark_read_after_action(&mut self, value: bool) -> bool {
        replace_changed(&mut self.mark_read_after_action, value)
    }

    pub fn set_use_scheduled_messages(&mut self, value: bool) -> bool {
        replace_changed(&mut self.use_scheduled_messages, value)
    }

    pub fn set_send_without_sound(&mut self, value: SendWithoutSoundOption) -> bool {
        replace_changed(&mut self.send_without_sound, value)
    }

    pub fn set_suggest_ghost_mode_before_viewing_story(&mut self, value: bool) -> bool {
        replace_changed(&mut self.suggest_ghost_mode_before_viewing_story, value)
    }

    pub fn set_send_read_messages_locked(&mut self, value: bool) -> bool {
        replace_changed(&mut self.send_read_messages_locked, value)
    }

    pub fn set_send_read_stories_locked(&mut self, value: bool) -> bool {
        replace_changed(&mut self.send_read_stories_locked, value)
    }

    pub fn set_send_online_packets_locked(&mut self, value: bool) -> bool {
        replace_changed(&mut self.send_online_packets_locked, value)
    }

    pub fn set_send_upload_progress_locked(&mut self, value: bool) -> bool {
        replace_changed(&mut self.send_upload_progress_locked, value)
    }

    pub fn set_send_offline_packet_after_online_locked(&mut self, value: bool) -> bool {
        replace_changed(&mut self.send_offline_packet_after_online_locked, value)
    }
}

fn replace_changed<T>(target: &mut T, value: T) -> bool
where
    T: PartialEq,
{
    if *target == value {
        return false;
    }
    *target = value;
    true
}

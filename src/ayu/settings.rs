#![allow(dead_code)]

pub(crate) mod checks;

use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::ayu::{
    appearance::{
        DEFAULT_MESSAGE_BUBBLE_RADIUS, DEFAULT_WIDE_MULTIPLIER, MAX_MESSAGE_BUBBLE_RADIUS,
        MAX_WIDE_MULTIPLIER, MIN_MESSAGE_BUBBLE_RADIUS, MIN_WIDE_MULTIPLIER,
    },
    ghost::{GLOBAL_GHOST_PROFILE_ID, GhostModeAccountSettings},
    userpic::{DEFAULT_AVATAR_CORNERS, MIN_AVATAR_CORNERS},
};

macro_rules! numeric_enum {
    ($name:ident, $default:ident, { $($variant:ident = $value:literal),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
        #[serde(into = "u8", from = "u8")]
        #[repr(u8)]
        pub enum $name {
            $($variant = $value),+
        }

        impl Default for $name {
            fn default() -> Self {
                Self::$default
            }
        }

        impl From<$name> for u8 {
            fn from(value: $name) -> Self {
                value as u8
            }
        }

        impl From<u8> for $name {
            fn from(value: u8) -> Self {
                match value {
                    $($value => Self::$variant),+,
                    _ => Self::$default,
                }
            }
        }
    };
}

numeric_enum!(PeerIdDisplay, BotApi, {
    Hidden = 0,
    TelegramApi = 1,
    BotApi = 2,
});

numeric_enum!(ChannelBottomButton, DiscussWithFallback, {
    Hidden = 0,
    MuteUnmute = 1,
    DiscussWithFallback = 2,
});

numeric_enum!(ContextMenuVisibility, Visible, {
    Hidden = 0,
    Visible = 1,
    VisibleWithModifier = 2,
});

fn deserialize_context_menu_visibility<'de, D>(
    deserializer: D,
    default: ContextMenuVisibility,
) -> Result<ContextMenuVisibility, D::Error>
where
    D: Deserializer<'de>,
{
    let value = i64::deserialize(deserializer)?;
    Ok(match value {
        0 => ContextMenuVisibility::Hidden,
        1 => ContextMenuVisibility::Visible,
        2 => ContextMenuVisibility::VisibleWithModifier,
        _ => default,
    })
}

fn deserialize_visible_context_menu_visibility<'de, D>(
    deserializer: D,
) -> Result<ContextMenuVisibility, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_context_menu_visibility(deserializer, ContextMenuVisibility::Visible)
}

fn deserialize_hidden_context_menu_visibility<'de, D>(
    deserializer: D,
) -> Result<ContextMenuVisibility, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_context_menu_visibility(deserializer, ContextMenuVisibility::Hidden)
}

fn deserialize_modifier_context_menu_visibility<'de, D>(
    deserializer: D,
) -> Result<ContextMenuVisibility, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_context_menu_visibility(deserializer, ContextMenuVisibility::VisibleWithModifier)
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TranslationProvider {
    #[default]
    Telegram,
    Google,
    Yandex,
    Native,
}

impl TranslationProvider {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Telegram => "telegram",
            Self::Google => "google",
            Self::Yandex => "yandex",
            Self::Native => "native",
        }
    }
}

impl From<&str> for TranslationProvider {
    fn from(value: &str) -> Self {
        match value {
            "google" => Self::Google,
            "yandex" => Self::Yandex,
            "native" => Self::Native,
            _ => Self::Telegram,
        }
    }
}

impl Serialize for TranslationProvider {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for TranslationProvider {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(Self::from(value.as_str()))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MessageShotSettings {
    pub show_background: bool,
    pub show_date: bool,
    pub show_reactions: bool,
    pub show_header_decorations: bool,
    pub show_colorful_replies: bool,
    pub reveal_spoilers: bool,
    pub embedded_theme_type: i32,
    pub embedded_theme_accent_color: u32,
    pub cloud_theme_id: u64,
    pub cloud_theme_access_hash: u64,
    pub cloud_theme_document_id: u64,
    pub cloud_theme_title: String,
    pub cloud_theme_account_id: u64,
}

impl Default for MessageShotSettings {
    fn default() -> Self {
        Self {
            show_background: true,
            show_date: false,
            show_reactions: false,
            show_header_decorations: true,
            show_colorful_replies: true,
            reveal_spoilers: true,
            embedded_theme_type: -1,
            embedded_theme_accent_color: 0,
            cloud_theme_id: 0,
            cloud_theme_access_hash: 0,
            cloud_theme_document_id: 0,
            cloud_theme_title: String::new(),
            cloud_theme_account_id: 0,
        }
    }
}

impl MessageShotSettings {
    pub fn is_cloud_theme_empty(&self) -> bool {
        self.cloud_theme_id == 0
            && self.cloud_theme_access_hash == 0
            && self.cloud_theme_document_id == 0
            && self.cloud_theme_title.is_empty()
    }

    pub fn set_embedded_theme(&mut self, theme_type: i32, accent_color: u32) {
        self.embedded_theme_type = theme_type;
        self.embedded_theme_accent_color = accent_color;
        self.clear_cloud_theme_data();
    }

    pub fn set_cloud_theme(
        &mut self,
        account_id: u64,
        id: u64,
        access_hash: u64,
        document_id: u64,
        title: impl Into<String>,
    ) {
        self.embedded_theme_type = -1;
        self.embedded_theme_accent_color = 0;
        self.cloud_theme_account_id = account_id;
        self.cloud_theme_id = id;
        self.cloud_theme_access_hash = access_hash;
        self.cloud_theme_document_id = document_id;
        self.cloud_theme_title = title.into();
    }

    pub fn clear_theme(&mut self) {
        self.embedded_theme_type = -1;
        self.embedded_theme_accent_color = 0;
        self.clear_cloud_theme_data();
    }

    fn clear_cloud_theme_data(&mut self) {
        self.cloud_theme_id = 0;
        self.cloud_theme_access_hash = 0;
        self.cloud_theme_document_id = 0;
        self.cloud_theme_title.clear();
        self.cloud_theme_account_id = 0;
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ValidationOptions {
    pub native_translation_available: bool,
    pub max_avatar_corners: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AyuSettings {
    pub ghost_mode_settings: BTreeMap<u64, GhostModeAccountSettings>,
    pub use_global_ghost_mode: bool,
    pub save_deleted_messages: bool,
    pub save_messages_history: bool,
    pub save_for_bots: bool,
    pub shadow_ban_ids: BTreeSet<i64>,
    pub filters_enabled: bool,
    pub filters_enabled_in_chats: bool,
    pub hide_from_blocked: bool,
    pub semi_transparent_deleted_messages: bool,
    pub disable_ads: bool,
    pub disable_stories: bool,
    pub disable_custom_backgrounds: bool,
    pub hide_premium_statuses: bool,
    pub show_only_added_emojis_and_stickers: bool,
    pub collapse_similar_channels: bool,
    pub hide_similar_channels: bool,
    pub message_bubble_radius: i32,
    pub disable_open_link_warning: bool,
    pub wide_multiplier: f64,
    pub spoof_webview_as_android: bool,
    pub increase_webview_height: bool,
    pub increase_webview_width: bool,
    pub material_switches: bool,
    pub remove_message_tail: bool,
    pub disable_notifications_delay: bool,
    pub local_premium: bool,
    pub show_channel_reactions: bool,
    pub show_group_reactions: bool,
    pub show_private_chat_reactions: bool,
    pub app_icon: String,
    pub simple_quotes_and_replies: bool,
    pub hide_fast_share: bool,
    pub replace_bottom_info_with_icons: bool,
    pub deleted_mark: String,
    pub edited_mark: String,
    pub unlimited_recent_stickers: bool,
    #[serde(deserialize_with = "deserialize_visible_context_menu_visibility")]
    pub show_reactions_panel_in_context_menu: ContextMenuVisibility,
    #[serde(deserialize_with = "deserialize_visible_context_menu_visibility")]
    pub show_views_panel_in_context_menu: ContextMenuVisibility,
    #[serde(deserialize_with = "deserialize_hidden_context_menu_visibility")]
    pub show_hide_message_in_context_menu: ContextMenuVisibility,
    #[serde(deserialize_with = "deserialize_modifier_context_menu_visibility")]
    pub show_user_messages_in_context_menu: ContextMenuVisibility,
    #[serde(deserialize_with = "deserialize_modifier_context_menu_visibility")]
    pub show_message_details_in_context_menu: ContextMenuVisibility,
    #[serde(deserialize_with = "deserialize_hidden_context_menu_visibility")]
    pub show_repeat_message_in_context_menu: ContextMenuVisibility,
    #[serde(deserialize_with = "deserialize_visible_context_menu_visibility")]
    pub show_add_filter_in_context_menu: ContextMenuVisibility,
    pub show_attach_button_in_message_field: bool,
    pub show_commands_button_in_message_field: bool,
    pub show_emoji_button_in_message_field: bool,
    pub show_microphone_button_in_message_field: bool,
    pub show_auto_delete_button_in_message_field: bool,
    pub show_gift_button_in_message_field: bool,
    pub show_ai_editor_button_in_message_field: bool,
    pub show_attach_popup: bool,
    pub show_emoji_popup: bool,
    pub show_my_profile_in_drawer: bool,
    pub show_bots_in_drawer: bool,
    pub show_new_group_in_drawer: bool,
    pub show_new_channel_in_drawer: bool,
    pub show_contacts_in_drawer: bool,
    pub show_calls_in_drawer: bool,
    pub show_saved_messages_in_drawer: bool,
    pub show_l_read_toggle_in_drawer: bool,
    pub show_s_read_toggle_in_drawer: bool,
    pub show_night_mode_toggle_in_drawer: bool,
    pub show_ghost_toggle_in_drawer: bool,
    pub show_streamer_toggle_in_drawer: bool,
    pub show_ghost_toggle_in_tray: bool,
    pub show_streamer_toggle_in_tray: bool,
    pub mono_font: String,
    pub hide_notification_counters: bool,
    pub hide_notification_badge: bool,
    pub hide_all_chats_folder: bool,
    pub channel_bottom_button: ChannelBottomButton,
    pub quick_admin_shortcuts: bool,
    pub disable_greeting_sticker: bool,
    pub show_peer_id: PeerIdDisplay,
    pub show_message_seconds: bool,
    pub show_message_shot: bool,
    pub filter_zalgo: bool,
    pub sticker_confirmation: bool,
    pub gif_confirmation: bool,
    pub voice_confirmation: bool,
    pub round_confirmation: bool,
    pub translation_provider: TranslationProvider,
    pub adaptive_cover_color: bool,
    pub improve_link_previews: bool,
    pub crash_reporting: bool,
    pub avatar_corners: i32,
    pub single_corner_radius: bool,
    /// The persistent AyuGram flag. The legacy redaction pass only runs
    /// when native capture exclusion could not be applied.
    #[serde(rename="streamerMode")]
    pub exclude_from_capture: bool,
    #[serde(skip)]
    pub streamer_mode: bool,
    pub message_shot_settings: MessageShotSettings,
}

impl Default for AyuSettings {
    fn default() -> Self {
        Self {
            ghost_mode_settings: BTreeMap::new(),
            use_global_ghost_mode: true,
            save_deleted_messages: true,
            save_messages_history: true,
            save_for_bots: false,
            shadow_ban_ids: BTreeSet::new(),
            filters_enabled: false,
            filters_enabled_in_chats: false,
            hide_from_blocked: false,
            semi_transparent_deleted_messages: false,
            disable_ads: true,
            disable_stories: false,
            disable_custom_backgrounds: false,
            hide_premium_statuses: false,
            show_only_added_emojis_and_stickers: false,
            collapse_similar_channels: true,
            hide_similar_channels: false,
            message_bubble_radius: DEFAULT_MESSAGE_BUBBLE_RADIUS,
            disable_open_link_warning: false,
            wide_multiplier: DEFAULT_WIDE_MULTIPLIER,
            spoof_webview_as_android: false,
            increase_webview_height: false,
            increase_webview_width: false,
            material_switches: true,
            remove_message_tail: false,
            disable_notifications_delay: false,
            local_premium: false,
            show_channel_reactions: true,
            show_group_reactions: true,
            show_private_chat_reactions: true,
            app_icon: "default".to_owned(),
            simple_quotes_and_replies: false,
            hide_fast_share: false,
            replace_bottom_info_with_icons: true,
            deleted_mark: "🧹".to_owned(),
            edited_mark: "edited".to_owned(),
            unlimited_recent_stickers: false,
            show_reactions_panel_in_context_menu: ContextMenuVisibility::Visible,
            show_views_panel_in_context_menu: ContextMenuVisibility::Visible,
            show_hide_message_in_context_menu: ContextMenuVisibility::Hidden,
            show_user_messages_in_context_menu: ContextMenuVisibility::VisibleWithModifier,
            show_message_details_in_context_menu: ContextMenuVisibility::VisibleWithModifier,
            show_repeat_message_in_context_menu: ContextMenuVisibility::Hidden,
            show_add_filter_in_context_menu: ContextMenuVisibility::Visible,
            show_attach_button_in_message_field: true,
            show_commands_button_in_message_field: true,
            show_emoji_button_in_message_field: true,
            show_microphone_button_in_message_field: true,
            show_auto_delete_button_in_message_field: true,
            show_gift_button_in_message_field: true,
            show_ai_editor_button_in_message_field: true,
            show_attach_popup: true,
            show_emoji_popup: true,
            show_my_profile_in_drawer: true,
            show_bots_in_drawer: true,
            show_new_group_in_drawer: true,
            show_new_channel_in_drawer: true,
            show_contacts_in_drawer: true,
            show_calls_in_drawer: true,
            show_saved_messages_in_drawer: true,
            show_l_read_toggle_in_drawer: false,
            show_s_read_toggle_in_drawer: true,
            show_night_mode_toggle_in_drawer: true,
            show_ghost_toggle_in_drawer: true,
            show_streamer_toggle_in_drawer: false,
            show_ghost_toggle_in_tray: true,
            show_streamer_toggle_in_tray: false,
            mono_font: String::new(),
            hide_notification_counters: false,
            hide_notification_badge: false,
            hide_all_chats_folder: false,
            channel_bottom_button: ChannelBottomButton::DiscussWithFallback,
            quick_admin_shortcuts: true,
            disable_greeting_sticker: false,
            show_peer_id: PeerIdDisplay::BotApi,
            show_message_seconds: false,
            show_message_shot: true,
            filter_zalgo: false,
            sticker_confirmation: false,
            gif_confirmation: false,
            voice_confirmation: false,
            round_confirmation: false,
            translation_provider: TranslationProvider::Telegram,
            adaptive_cover_color: true,
            improve_link_previews: false,
            crash_reporting: true,
            avatar_corners: DEFAULT_AVATAR_CORNERS,
            single_corner_radius: false,
            exclude_from_capture: false,
            streamer_mode: false,
            message_shot_settings: MessageShotSettings::default(),
        }
    }
}

impl AyuSettings {
    pub fn from_json_str(
        source: &str,
        validation: ValidationOptions,
    ) -> Result<Self, serde_json::Error> {
        let value = serde_json::from_str(source)?;
        Self::from_json_value(value, validation)
    }

    pub fn from_json_value(
        mut value: serde_json::Value,
        validation: ValidationOptions,
    ) -> Result<Self, serde_json::Error> {
        migrate_legacy_json(&mut value);
        let mut settings: Self = serde_json::from_value(value)?;
        settings.validate(validation);
        Ok(settings)
    }

    pub fn to_json_value(&self) -> Result<serde_json::Value, serde_json::Error> {
        serde_json::to_value(self)
    }

    pub fn to_json_string(&self) -> Result<String, serde_json::Error> {
        let mut output = Vec::new();
        let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
        let mut serializer = serde_json::Serializer::with_formatter(&mut output, formatter);
        self.serialize(&mut serializer)?;
        Ok(String::from_utf8(output).expect("JSON serialization must produce UTF-8"))
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn validate(&mut self, options: ValidationOptions) -> bool {
        let defaults = Self::default();
        let mut modified = false;

        modified |= validate_range(
            &mut self.message_bubble_radius,
            MIN_MESSAGE_BUBBLE_RADIUS,
            MAX_MESSAGE_BUBBLE_RADIUS,
            defaults.message_bubble_radius,
        );
        if !self.wide_multiplier.is_finite() {
            self.wide_multiplier = defaults.wide_multiplier;
            modified = true;
        }
        modified |= validate_range(
            &mut self.wide_multiplier,
            MIN_WIDE_MULTIPLIER,
            MAX_WIDE_MULTIPLIER,
            defaults.wide_multiplier,
        );
        modified |= validate_range(
            &mut self.avatar_corners,
            MIN_AVATAR_CORNERS,
            options.max_avatar_corners,
            defaults.avatar_corners,
        );

        if self.translation_provider == TranslationProvider::Native
            && !options.native_translation_available
        {
            self.translation_provider = TranslationProvider::Telegram;
            modified = true;
        }

        let embedded_type = self.message_shot_settings.embedded_theme_type;
        if embedded_type != -1 && !(0..=3).contains(&embedded_type) {
            self.message_shot_settings.embedded_theme_type = -1;
            self.message_shot_settings.embedded_theme_accent_color = 0;
            modified = true;
        }

        modified
    }

    pub const fn streamer_enabled(&self) -> bool {
        self.exclude_from_capture || self.streamer_mode
    }

    pub const fn ghost_profile_id(&self, user_id: u64) -> u64 {
        if self.use_global_ghost_mode {
            GLOBAL_GHOST_PROFILE_ID
        } else {
            user_id
        }
    }

    pub fn ghost_profile(&self, user_id: u64) -> Cow<'_, GhostModeAccountSettings> {
        match self
            .ghost_mode_settings
            .get(&self.ghost_profile_id(user_id))
        {
            Some(profile) => Cow::Borrowed(profile),
            None => Cow::Owned(GhostModeAccountSettings::default()),
        }
    }

    pub fn ghost_profile_mut(&mut self, user_id: u64) -> &mut GhostModeAccountSettings {
        let profile_id = self.ghost_profile_id(user_id);
        self.ghost_mode_settings.entry(profile_id).or_default()
    }

    pub fn copy_ghost_profile(&mut self, source_user_id: u64, target_user_id: u64) {
        let source = self.ghost_profile(source_user_id).into_owned();
        self.ghost_profile_mut(target_user_id).copy_from(&source);
    }

    pub fn set_use_global_ghost_mode(&mut self, enabled: bool) -> bool {
        replace_changed(&mut self.use_global_ghost_mode, enabled)
    }

    pub fn set_ghost_mode_enabled(&mut self, user_id: u64, enabled: bool) -> bool {
        self.ghost_profile_mut(user_id)
            .set_ghost_mode_enabled(enabled)
    }

    pub fn add_shadow_ban(&mut self, id: i64) -> bool {
        self.shadow_ban_ids.insert(id)
    }

    pub fn remove_shadow_ban(&mut self, id: i64) -> bool {
        self.shadow_ban_ids.remove(&id)
    }

    pub fn is_shadow_banned(&self, id: i64) -> bool {
        self.shadow_ban_ids.contains(&id)
    }
}

fn validate_range<T>(value: &mut T, min: T, max: T, default: T) -> bool
where
    T: Copy + PartialOrd,
{
    if *value < min || *value > max {
        *value = default;
        return true;
    }
    false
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

fn migrate_legacy_json(value: &mut serde_json::Value) {
    let Some(root) = value.as_object_mut() else {
        return;
    };

    if !root.contains_key("ghostModeSettings") {
        const KEYS: &[&str] = &[
            "sendReadMessages",
            "sendReadStories",
            "sendOnlinePackets",
            "sendUploadProgress",
            "sendOfflinePacketAfterOnline",
            "markReadAfterAction",
            "useScheduledMessages",
            "sendWithoutSound",
        ];
        let mut global = serde_json::Map::new();
        for key in KEYS {
            if let Some(value) = root.get(*key) {
                global.insert((*key).to_owned(), value.clone());
            }
        }
        let mut profiles = serde_json::Map::new();
        profiles.insert(
            GLOBAL_GHOST_PROFILE_ID.to_string(),
            serde_json::Value::Object(global),
        );
        root.insert(
            "ghostModeSettings".to_owned(),
            serde_json::Value::Object(profiles),
        );
        root.insert(
            "useGlobalGhostMode".to_owned(),
            serde_json::Value::Bool(true),
        );
    }

    if let Some(shot) = root
        .get_mut("messageShotSettings")
        .and_then(serde_json::Value::as_object_mut)
    {
        copy_legacy_key(shot, "themeType", "embeddedThemeType");
        copy_legacy_key(shot, "themeAccentColor", "embeddedThemeAccentColor");
    }
}

fn copy_legacy_key(
    object: &mut serde_json::Map<String, serde_json::Value>,
    legacy: &str,
    current: &str,
) {
    if object.contains_key(current) {
        return;
    }
    if let Some(value) = object.get(legacy) {
        object.insert(current.to_owned(), value.clone());
    }
}

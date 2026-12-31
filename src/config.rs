use std::{env, fs, path::PathBuf};

use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::{
    ayu::settings::{AyuSettings, ValidationOptions},
    storage::atomic::write_atomic,
};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Settings {
    #[serde(default,skip_serializing_if="rayugram_connection::Stored::is_default")]
    pub connection: rayugram_connection::Stored,
    #[serde(default)]
    pub proxy_check_ip_warning_shown:bool,
    #[serde(default)]
    pub power: crate::ui::power::Preferences,
    #[serde(default)]
    pub audio: crate::ui::settings_media::Preferences,
    #[serde(default)]
    pub music: crate::ui::extras::music::Preferences,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub custom_device_model: String,
    #[serde(default)]
    pub downloads: DownloadPreferences,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(crate) auto_download: std::collections::BTreeMap<String, crate::ui::auto_download::Rules>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(crate) recent_settings: std::collections::BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(crate) archive_layout: std::collections::BTreeMap<i64, crate::ui::archive_preferences::Layout>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(crate) hidden_pins: std::collections::BTreeMap<i64, std::collections::BTreeMap<i64, i32>>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub(crate) phone_spoiler_accounts: std::collections::BTreeSet<i64>,
    #[serde(default)]
    pub notifications: NotificationPreferences,
    #[serde(default)]
    pub window_title: WindowTitlePreferences,
    #[serde(default)]
    pub desktop: DesktopPreferences,
    #[serde(default)]
    pub(crate) send_files: crate::telegram::attachments::Way,
    #[serde(default)]
    pub(crate) delete_only_for_me:bool,
    // Distribution builds read the application parameters from the executable.
    // Do not duplicate them in every user's settings.toml.
    #[cfg_attr(rayugram_release_input, serde(skip_serializing))]
    pub api_id: Option<i32>,
    #[serde(default)]
    #[cfg_attr(rayugram_release_input, serde(skip_serializing))]
    pub api_hash: String,
    #[serde(skip)]
    pub embedded_credentials: bool,
    #[serde(default = "default_interface_scale")]
    pub interface_scale_percent: u16,
    #[serde(default = "default_percent")]
    pub text_scale_percent: u16,
    #[serde(default)]
    pub font_family: String,
    #[serde(default)]
    pub embedded_theme: crate::ui::theme::Embedded,
    #[serde(default, with = "theme_accent_table")]
    pub theme_accents: [Option<u32>; 4],
    #[serde(default = "default_day_and_night")]
    pub day_and_night: [crate::ui::theme::Embedded; 2],
    #[serde(default = "default_enabled")]
    pub system_night: bool,
    #[serde(default)]
    pub custom_themes: [crate::ui::theme::package::Selection; 2],
    #[serde(default = "default_percent")]
    pub wallpaper_opacity_percent: u16,
    #[serde(default = "default_enabled")]
    pub wallpaper_enabled: bool,
    #[serde(default)]
    pub(crate) profile_media_zoom: i32,
    #[cfg(windows)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) media_pip_placement: Option<crate::ui::media_view::PipPlacement>,
    #[cfg(windows)]
    #[serde(default)]
    pub(crate) media_view_window: crate::ui::media_view::WindowPreferences,
    #[serde(default)]
    pub(crate) media_playback: crate::ui::media_view::PlaybackPreferences,
    #[cfg(windows)] #[serde(default)]
    pub(crate) iv:crate::ui::tonsite::Preferences,
    #[serde(default)]
    pub recent_emoji: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_emoji_ratings: Vec<u16>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_emoji_hidden: Vec<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub extra_reactions: std::collections::BTreeMap<String, Vec<crate::reactions::model::ReactionId>>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub emoji_variants: std::collections::BTreeMap<String, u8>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub recent_custom_emoji: std::collections::BTreeMap<String, Vec<(u16, i64, u16)>>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(crate) direct_tab_positions:
        std::collections::BTreeMap<String, crate::ui::direct_topics::Position>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub shortcuts: crate::ui::shortcuts::Overrides,
    #[serde(default, skip_serializing_if="String::is_empty")]
    pub ai_apply_tone_slug: String,
    #[serde(default)]
    pub wallpaper_file: Option<i64>,
    #[serde(default)]
    pub wallpaper_source: Option<i64>,
    #[serde(default)]
    pub wallpaper_blurred: bool,
    #[serde(default)]
    pub wallpaper_tiled: bool,
    #[serde(default)]
    pub wallpaper_can_tile: bool,
    #[serde(default = "default_enabled")]
    pub large_emoji: bool,
    #[serde(default)]
    pub emoji_input: crate::ui::emoji_panel::input::Options,
    #[serde(default)]
    pub emoji_set:u8,
    #[serde(default = "default_enabled")]
    pub loop_animated_stickers: bool,
    #[serde(default)]
    pub send_with_ctrl_enter: bool,
    #[serde(default)]
    pub dialog_swipe: crate::ui::dialog_quick::Action,
    #[serde(default)]
    pub quick_action: crate::ui::appearance::QuickAction,
    #[serde(default = "default_enabled")]
    pub corner_reply: bool,
    #[serde(default="default_enabled")]
    pub corner_reaction: bool,
    #[serde(default="default_enabled")]
    pub next_channel: bool,
    #[serde(default = "default_enabled")]
    pub adaptive_for_wide: bool,
    #[serde(default)]
    pub translation: crate::ui::translation::Preferences,
    #[serde(default)]
    pub language: crate::telegram::language::Choice,
    #[serde(default = "default_enabled")]
    pub include_muted_counter_folders: bool,
    #[serde(default = "default_dialogs_width_ratio")]
    pub dialogs_width_ratio: f32,
    #[serde(default)]
    pub horizontal_folders: bool,
    #[serde(default)]
    pub folder_tab_mode: FolderTabMode,
    #[serde(default)]
    pub tabbed_selector_section: bool,
    #[serde(default)]
    pub third_section_info: bool,
    #[serde(default)]
    pub forum_hide_chats_list: bool,
    #[serde(default)]
    pub experimental: Experimental,
    #[serde(default = "default_enabled")]
    pub system_spellcheck: bool,
    // Only entries explicitly added by the user via this application.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub spelling_words: std::collections::BTreeSet<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub content_protection_intro_views: std::collections::BTreeMap<String, u8>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct NotificationPreferences {
    pub desktop: bool,
    pub sound: bool,
    pub volume: u8,
    pub view: NotifyView,
    pub from_all: bool,
    pub native: bool,
    pub respect_focus: bool,
    pub position: NotifyCorner,
    pub count: u8,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub display: String,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub volumes: std::collections::BTreeMap<String, u8>,
    pub flash_taskbar: bool,
    #[serde(default)]
    pub(crate) tray_restore_sound:bool,
    #[serde(default)]
    pub(crate) tray_restore_flash:bool,
    pub pinned_messages: bool,
    pub include_muted_counter: bool,
    pub count_unread_messages: bool,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(crate) mute_periods: std::collections::BTreeMap<String, Vec<i32>>,
}

/// The three states of Core::Settings::NotifyView. A preview can never
/// expose the text of a message while the sender is hidden.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub enum FolderTabMode {
    #[default]
    Default,
    TextOnly,
    TextAndIcons,
    IconsOnly,
}

impl FolderTabMode {
    pub fn icons(self, horizontal: bool) -> bool {
        match self {
            Self::Default => !horizontal,
            Self::TextOnly => false,
            Self::TextAndIcons | Self::IconsOnly => true,
        }
    }

    pub fn labels(self) -> bool {
        self != Self::IconsOnly
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub enum NotifyView {
    Hidden,
    Name,
    #[default]
    Preview,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub enum NotifyCorner {
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}

impl NotificationPreferences{
    /// tray.cpp toggles all three switches here only. The settings page
    /// leaves audio and flashing independent of popup visibility.
    pub(crate) fn tray_toggle(&mut self){
        self.desktop=!self.desktop;
        if self.desktop{
            self.sound|=std::mem::take(&mut self.tray_restore_sound);
            self.flash_taskbar|=std::mem::take(&mut self.tray_restore_flash);
        }else{
            self.tray_restore_sound=std::mem::take(&mut self.sound);
            self.tray_restore_flash=std::mem::take(&mut self.flash_taskbar);
        }
    }
}

impl Default for NotificationPreferences {
    fn default() -> Self {
        Self {
            desktop: true,
            sound: true,
            volume: 100,
            view: NotifyView::Preview,
            from_all: true,
            native: false,
            respect_focus: false,
            position: NotifyCorner::BottomRight,
            count: 3,
            display: String::new(),
            volumes: Default::default(),
            flash_taskbar: true,
            tray_restore_sound:false,
            tray_restore_flash:false,
            pinned_messages: true,
            include_muted_counter: true,
            count_unread_messages: true,
            mute_periods: Default::default(),
        }
    }
}

/// Exactly one of the three modes is representable, including on disk.
/// Neither a settings edit nor switching profiles can leave both entry points hidden.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub enum WorkMode {
    #[default]
    WindowAndTray,
    WindowOnly,
    TrayOnly,
}

impl WorkMode {
    pub fn tray(self) -> bool { self != Self::WindowOnly }
    pub fn taskbar(self) -> bool { self != Self::TrayOnly }
    pub fn with_tray(self, on:bool) -> Self {
        if !on {Self::WindowOnly} else if self.taskbar(){Self::WindowAndTray} else {Self::TrayOnly}
    }
    pub fn with_taskbar(self, on:bool) -> Self {
        if !on {Self::TrayOnly} else if self.tray(){Self::WindowAndTray} else {Self::WindowOnly}
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct DesktopPreferences {
    pub mode: WorkMode,
    pub monochrome: bool,
    pub close_to_taskbar: bool,
    pub autostart: bool,
    pub start_minimized: bool,
    pub restore_windows: bool,
    pub send_to: bool,
}

impl Default for DesktopPreferences {
    fn default()->Self{
        Self { mode: WorkMode::default(), monochrome: true, close_to_taskbar: false,
            autostart:false, start_minimized:false, restore_windows:false, send_to:false }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct WindowTitlePreferences {
    pub hide_chat_name: bool,
    pub hide_account_name: bool,
    pub hide_total_unread: bool,
    pub native_frame: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct DownloadPreferences {
    pub folder: DownloadFolder,
    pub ask: bool,
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub(crate) no_warning_extensions: std::collections::BTreeSet<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) skip_ip_warning: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadFolder {
    #[default]
    Default,
    Temporary,
    Custom(PathBuf),
}

impl DownloadFolder {
    pub fn directory(&self) -> Option<PathBuf> {
        match self {
            Self::Default => directories::UserDirs::new()
                .and_then(|user| user.download_dir().map(|dir|dir.join("RAyugram Desktop"))),
            Self::Temporary => Some(env::temp_dir().join("RAyugram")),
            Self::Custom(path) => Some(path.clone()),
        }
    }
}

pub fn default_dialogs_width_ratio() -> f32 {
    5.0 / 14.0
}

fn default_day_and_night() -> [crate::ui::theme::Embedded; 2] {
    use crate::ui::theme::Embedded::{Classic, Night};
    [Classic, Night]
}

// TOML tables can omit an accent for an individual theme. TOML arrays cannot represent null.
mod theme_accent_table {
    use serde::{Deserialize, Deserializer, Serializer, ser::SerializeMap};
    use std::collections::BTreeMap;
    const NAMES: [&str; 4] = ["classic", "day_blue", "night", "night_green"];

    pub fn serialize<S: Serializer>(
        accents: &[Option<u32>; 4],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let mut table = serializer.serialize_map(None)?;
        for (name, accent) in NAMES.into_iter().zip(accents) {
            if let Some(rgb) = accent {
                table.serialize_entry(name, rgb)?;
            }
        }
        table.end()
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<[Option<u32>; 4], D::Error> {
        let colors = BTreeMap::<String, u32>::deserialize(deserializer)?;
        Ok(NAMES.map(|name| colors.get(name).copied().filter(|rgb| *rgb <= 0xffffff)))
    }
}

#[cfg(test)]
mod theme_settings_tests {
    use super::*;
    #[test]
    fn partial_accent_choices_round_trip_and_old_settings_keep_defaults() {
        let mut preferences: Settings = toml::from_str("").unwrap();
        assert_eq!(preferences.theme_accents, [None; 4]);
        assert!(preferences.loop_animated_stickers);
        preferences.theme_accents[1] = Some(0x58aaff);
        preferences.theme_accents[3] = Some(0xe8a526);
        let saved = toml::to_string(&preferences).unwrap();
        assert_eq!(
            toml::from_str::<Settings>(&saved).unwrap().theme_accents,
            preferences.theme_accents
        );
    }

    #[test]
    fn custom_download_folder_survives_settings_round_trip() {
        let mut settings: Settings = toml::from_str("").unwrap();
        assert!(matches!(settings.downloads.folder, DownloadFolder::Default));
        assert!(!settings.downloads.ask);
        let path = PathBuf::from("my downloads");
        settings.downloads.folder = DownloadFolder::Custom(path.clone());
        settings.downloads.ask = true;
        let encoded = toml::to_string_pretty(&settings).unwrap();
        let decoded: Settings = toml::from_str(&encoded).unwrap();
        assert!(matches!(decoded.downloads.folder, DownloadFolder::Custom(saved) if saved == path));
        assert!(decoded.downloads.ask);
    }
}

fn default_interface_scale() -> u16 {
    0
}

fn default_percent() -> u16 {
    100
}

fn default_enabled() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            connection: Default::default(),
            proxy_check_ip_warning_shown:false,
            power: Default::default(),
            audio: Default::default(),
            music: Default::default(),
            custom_device_model: String::new(),
            downloads: Default::default(),
            auto_download: Default::default(),
            recent_settings: Default::default(),
            archive_layout: Default::default(),
            hidden_pins: Default::default(),
            phone_spoiler_accounts: Default::default(),
            notifications: Default::default(),
            window_title: Default::default(),
            desktop: Default::default(),
            send_files: Default::default(),
            delete_only_for_me:false,
            api_id: None,
            api_hash: String::new(),
            embedded_credentials: false,
            interface_scale_percent: default_interface_scale(),
            text_scale_percent: default_percent(),
            font_family: String::new(),
            embedded_theme: Default::default(),
            theme_accents: [None; 4],
            day_and_night: default_day_and_night(),
            system_night: true,
            custom_themes: Default::default(),
            extra_reactions: Default::default(),
            wallpaper_opacity_percent: default_percent(),
            wallpaper_enabled: default_enabled(),
            profile_media_zoom: 0,
            #[cfg(windows)]
            media_pip_placement: None,
            #[cfg(windows)]
            media_view_window: Default::default(),
            media_playback: Default::default(),
            #[cfg(windows)] iv:Default::default(),
            recent_emoji: Vec::new(),
            recent_emoji_ratings: Vec::new(),
            recent_emoji_hidden: Vec::new(),
            emoji_variants: Default::default(),
            recent_custom_emoji: Default::default(),
            direct_tab_positions: Default::default(),
            shortcuts: Default::default(),
            ai_apply_tone_slug: String::new(),
            wallpaper_file: None,
            wallpaper_source: None,
            wallpaper_blurred: false,
            wallpaper_tiled: false,
            wallpaper_can_tile: false,
            large_emoji: true,
            emoji_input: Default::default(),
            emoji_set:0,
            loop_animated_stickers: true,
            send_with_ctrl_enter: false,
            dialog_swipe: Default::default(),
            quick_action: Default::default(),
            corner_reply: true,
            corner_reaction: true,
            next_channel: true,
            adaptive_for_wide: true,
            translation: Default::default(),
            language: Default::default(),
            include_muted_counter_folders: true,
            dialogs_width_ratio: default_dialogs_width_ratio(),
            horizontal_folders: false,
            folder_tab_mode: Default::default(),
            tabbed_selector_section: false,
            third_section_info: false,
            forum_hide_chats_list: false,
            experimental: Experimental::default(),
            system_spellcheck: true,
            spelling_words: Default::default(),
            content_protection_intro_views: Default::default(),
        }
    }
}

impl Settings {
    pub fn dialogs_width_ratio(&self) -> f32 {
        if self.dialogs_width_ratio.is_finite() && self.dialogs_width_ratio > 0.0 {
            self.dialogs_width_ratio.clamp(0.01, 1.0)
        } else {
            default_dialogs_width_ratio()
        }
    }

    pub fn is_complete(&self) -> bool {
        self.api_id.is_some_and(|id| id > 0) && !self.api_hash.trim().is_empty()
    }

    pub fn apply_embedded(&mut self) {
        #[cfg(rayugram_release_input)]
        let (id, hash) = {
            let pair = include_str!(env!("RAYUGRAM_RELEASE_INPUT"));
            let (id, hash) = pair.split_once('\n').expect("missing release API parameters");
            (id.trim().parse::<i32>().ok(), hash.trim())
        };
        #[cfg(not(rayugram_release_input))]
        let id = option_env!("RAYUGRAM_API_ID").and_then(|id| id.trim().parse().ok());
        #[cfg(not(rayugram_release_input))]
        let hash = option_env!("RAYUGRAM_API_HASH").unwrap_or_default().trim();
        if let (Some(id), false) = (id, hash.is_empty()) {
            self.api_id = Some(id);
            self.api_hash = hash.to_owned();
            self.embedded_credentials = true;
        }
    }

    pub fn apply_environment(&mut self) {
        if let Ok(id) = env::var("RAYUGRAM_API_ID") {
            self.api_id = id.trim().parse().ok();
        }
        if let Ok(hash) = env::var("RAYUGRAM_API_HASH") {
            self.api_hash = hash.trim().to_owned();
        }
    }
}

#[derive(Clone)]
pub struct AppPaths {
    pub settings: PathBuf,
    pub session: PathBuf,
    pub ayu_settings: PathBuf,
    pub ayu_database: PathBuf,
    pub ayu_media: PathBuf,
}

impl AppPaths {
    pub fn discover() -> Result<Self> {
        let directories = ProjectDirs::from("one", "AyuGram", "RAyugram")
            .context("Не удалось определить системную папку приложения")?;
        let data = directories.data_dir();
        fs::create_dir_all(data)
            .with_context(|| format!("Не удалось создать папку данных {}", data.display()))?;
        Ok(Self {
            settings: data.join("settings.toml"),
            session: data.join("session.sqlite3"),
            ayu_settings: data.join("ayu_settings.json"),
            ayu_database: data.join("ayudata.db"),
            ayu_media: data.join("ayu_media"),
        })
    }

    pub fn load_settings(&self) -> Result<Settings> {
        let mut settings = if self.settings.exists() {
            let source = fs::read_to_string(&self.settings)
                .with_context(|| format!("Не удалось прочитать {}", self.settings.display()))?;
            toml::from_str(&source).context("Некорректный settings.toml")?
        } else {
            Settings::default()
        };
        settings.apply_embedded();
        settings.apply_environment();
        Ok(settings)
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        let source = toml::to_string_pretty(settings).context("Не удалось сохранить настройки")?;
        write_atomic(&self.settings, source.as_bytes())
            .with_context(|| format!("Не удалось записать {}", self.settings.display()))?;
        Ok(())
    }

    pub fn load_ayu_settings(&self) -> Result<AyuSettings> {
        if !self.ayu_settings.exists() {
            return Ok(AyuSettings::default());
        }
        let source = fs::read_to_string(&self.ayu_settings)
            .with_context(|| format!("Не удалось прочитать {}", self.ayu_settings.display()))?;
        AyuSettings::from_json_str(
            &source,
            ValidationOptions {
                native_translation_available: false,
                max_avatar_corners: 23,
            },
        )
        .context("Некорректный ayu_settings.json")
    }

    pub fn save_ayu_settings(&self, settings: &AyuSettings) -> Result<()> {
        let source = settings
            .to_json_string()
            .context("Не удалось сериализовать настройки AyuGram")?;
        write_atomic(&self.ayu_settings, source.as_bytes())
            .with_context(|| format!("Не удалось записать {}", self.ayu_settings.display()))?;
        Ok(())
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct Experimental {
    pub unread_on_top: bool,
    pub mute_icon: bool,
    pub profile_in_menu: bool,
    pub hide_reply: bool,
    pub new_windows_size_as_first: bool,
    pub favorite_link: String,
}

use serde::{Deserialize, Serialize};

pub const DEFAULT_AUTO_LOCK_SECONDS: u32 = 3600;
pub const MAX_NOTIFICATIONS: i32 = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotifyView {
    #[default]
    ShowPreview,
    ShowName,
    ShowNothing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreenCorner {
    TopLeft,
    TopRight,
    #[default]
    BottomRight,
    BottomLeft,
    TopCenter,
}

impl ScreenCorner {
    pub fn is_left(self) -> bool {
        matches!(self, Self::TopLeft | Self::BottomLeft | Self::TopCenter)
    }

    pub fn is_top(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopRight | Self::TopCenter)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkMode {
    #[default]
    WindowAndTray,
    TrayOnly,
    WindowOnly,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseBehavior {
    #[default]
    Quit,
    CloseToTaskbar,
    RunInBackground,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowTitleContent {
    pub hide_chat_name: bool,
    pub hide_account_name: bool,
    pub hide_total_unread: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationSettings {
    pub desktop_enabled: bool,
    pub sound_enabled: bool,
    pub flash_bounce_enabled: bool,
    pub view: NotifyView,
    pub native: Option<bool>,
    pub max_visible: i32,
    pub corner: ScreenCorner,
    pub display_checksum: i32,
    pub include_muted: bool,
    pub include_muted_folders: bool,
    pub count_unread_messages: bool,
    pub notify_from_all: bool,
    pub master_volume: u16,
    pub skip_toasts_in_focus: bool,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            desktop_enabled: true,
            sound_enabled: true,
            flash_bounce_enabled: true,
            view: NotifyView::ShowPreview,
            native: None,
            max_visible: 3,
            corner: ScreenCorner::BottomRight,
            display_checksum: 0,
            include_muted: true,
            include_muted_folders: true,
            count_unread_messages: true,
            notify_from_all: true,
            master_volume: 100,
            skip_toasts_in_focus: false,
        }
    }
}

impl NotificationSettings {
    pub fn normalize(&mut self) {
        self.max_visible = self.max_visible.clamp(1, MAX_NOTIFICATIONS);
        self.master_volume = self.master_volume.min(100);
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LaunchSettings {
    pub auto_start: bool,
    pub start_minimized: bool,
    pub send_to_menu: bool,
    pub seen_tray_tooltip: bool,
    pub work_mode: WorkMode,
    pub close_behavior: CloseBehavior,
    pub tray_icon_monochrome: bool,
    pub native_window_frame: bool,
}

impl Default for LaunchSettings {
    fn default() -> Self {
        Self {
            auto_start: false,
            start_minimized: false,
            send_to_menu: false,
            seen_tray_tooltip: false,
            work_mode: WorkMode::WindowAndTray,
            close_behavior: CloseBehavior::Quit,
            tray_icon_monochrome: true,
            native_window_frame: false,
        }
    }
}

impl LaunchSettings {
    pub fn normalize(&mut self, has_local_passcode: bool) {
        if has_local_passcode {
            self.start_minimized = false;
        }
    }

    pub fn tray_enabled(&self) -> bool {
        self.work_mode != WorkMode::WindowOnly
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SecuritySettings {
    pub auto_lock_seconds: u32,
    pub system_unlock_enabled: bool,
}

impl Default for SecuritySettings {
    fn default() -> Self {
        Self {
            auto_lock_seconds: DEFAULT_AUTO_LOCK_SECONDS,
            system_unlock_enabled: false,
        }
    }
}

impl SecuritySettings {
    pub fn normalize(&mut self) {
        if self.auto_lock_seconds == 0 {
            self.auto_lock_seconds = DEFAULT_AUTO_LOCK_SECONDS;
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub notifications: NotificationSettings,
    pub launch: LaunchSettings,
    pub security: SecuritySettings,
    pub window_title: WindowTitleContent,
}

impl AppSettings {
    pub fn normalize(&mut self, has_local_passcode: bool) {
        self.notifications.normalize();
        self.launch.normalize(has_local_passcode);
        self.security.normalize();
    }
}

//! Platform detection and art from settings_active_sessions.cpp, TypeFromEntry.
use super::*;
use crate::ui::appearance::source_texture;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Windows,
    Mac,
    Linux,
    Ubuntu,
    Android,
    Iphone,
    Ipad,
    Chrome,
    Edge,
    Firefox,
    Safari,
    Web,
    Other,
}

impl Kind {
    pub(super) fn detect(api: i32, model: &str, platform: &str, system: &str) -> Self {
        let device = model.to_lowercase();
        let os = format!("{platform} {system}").to_lowercase();
        let browser = if ["edg/", "edgios/", "edga/"]
            .iter()
            .any(|v| device.contains(v))
        {
            Some(Self::Edge)
        } else if device.contains("chrome") {
            Some(Self::Chrome)
        } else if device.contains("safari") {
            Some(Self::Safari)
        } else if device.contains("firefox") {
            Some(Self::Firefox)
        } else {
            None
        };
        let desktop = if os.contains("windows") {
            Some(Self::Windows)
        } else if os.contains("macos") {
            Some(Self::Mac)
        } else if os.contains("ubuntu") || os.contains("unity") {
            Some(Self::Ubuntu)
        } else if os.contains("linux") {
            Some(Self::Linux)
        } else {
            None
        };
        match api {
            5 | 6 | 24 | 1026 | 1083 | 2458 | 2521 | 21724 => Self::Android,
            2040 | 17349 | 611335 => desktop.unwrap_or(Self::Linux),
            2834 => Self::Mac,
            2496 | 739222 | 1025907 => browser.unwrap_or(Self::Web),
            _ if device.contains("chromebook") => Self::Other,
            _ if browser.is_some() => browser.unwrap(),
            _ if device.contains("iphone") => Self::Iphone,
            _ if device.contains("ipad") => Self::Ipad,
            1 | 7 | 10840 | 16352 => Self::Iphone,
            _ if desktop.is_some() => desktop.unwrap(),
            _ if os.contains("android") => Self::Android,
            _ if os.contains("ios") => Self::Iphone,
            _ => Self::Other,
        }
    }
    fn artwork(self) -> (&'static [u8], Option<&'static [u8]>, Option<&'static [u8]>) {
        macro_rules! file {
            ($name:literal,$ext:literal)=>{include_bytes!(concat!("../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/settings/devices/device_",$name,$ext)) as &'static [u8]}
        }
        macro_rules! animated {
            ($name:literal) => {
                (file!($name, "@2x.png"), Some(file!($name, ".lottie")), None)
            };
        }
        macro_rules! still {
            ($name:literal) => {
                (
                    file!($name, "@2x.png"),
                    None,
                    Some(file!($name, "_large@2x.png")),
                )
            };
        }
        match self {
            Self::Windows => animated!("desktop_win"),
            Self::Mac => animated!("desktop_mac"),
            Self::Linux => animated!("linux"),
            Self::Ubuntu => animated!("linux_ubuntu"),
            Self::Android => animated!("phone_android"),
            Self::Iphone => animated!("phone_ios"),
            Self::Ipad => animated!("tablet_ios"),
            Self::Chrome => animated!("web_chrome"),
            Self::Edge => animated!("web_edge"),
            Self::Firefox => animated!("web_firefox"),
            Self::Safari => animated!("web_safari"),
            Self::Web => still!("web_other"),
            Self::Other => still!("other"),
        }
    }
    fn gradient(self) -> (Color32, Color32) {
        macro_rules! pair {
            ($number:literal) => {
                (
                    color(concat!("historyPeer", $number, "UserpicBg")),
                    color(concat!("historyPeer", $number, "UserpicBg2")),
                )
            };
        }
        match self {
            Self::Windows | Self::Mac | Self::Other => pair!("4"),
            Self::Ubuntu => pair!("8"),
            Self::Linux => pair!("5"),
            Self::Iphone | Self::Ipad => pair!("7"),
            Self::Android => pair!("2"),
            _ => pair!("6"),
        }
    }
    pub(super) fn paint(self, ui: &egui::Ui, at: egui::Pos2, opened: Option<Instant>) {
        let size = if opened.is_some() { 70. } else { 42. };
        let (a, b) = self.gradient();
        let id = egui::Id::unique(("device-gradient", a, b));
        let bg = ui
            .ctx()
            .data(|data| data.get_temp::<egui::TextureHandle>(id))
            .unwrap_or_else(|| {
                let mut pixels = egui::ColorImage::filled([140, 140], Color32::TRANSPARENT);
                for y in 0..140 {
                    let line = a.lerp_to_gamma(b, y as f32 / 139.);
                    for x in 0..140 {
                        let distance = vec2(x as f32 - 69.5, y as f32 - 69.5).length();
                        pixels[(x, y)] = line.gamma_multiply((70.5 - distance).clamp(0., 1.));
                    }
                }
                let texture =
                    ui.ctx()
                        .load_texture("settings-device", pixels, egui::TextureOptions::LINEAR);
                ui.ctx()
                    .data_mut(|data| data.insert_temp(id, texture.clone()));
                texture
            });
        let rect = |d: f32| Rect::from_center_size(at, Vec2::splat(d));
        paint_icon(ui.painter(), &bg, rect(size), Color32::WHITE);
        let (icon, animation, big) = self.artwork();
        let tint = color("historyPeerUserpicFg");
        if let (Some(opened), Some(data)) = (opened, animation)
            && crate::ui::dialog_quick::animation::draw_asset(
                ui.painter(),
                data,
                rect(52.),
                opened.elapsed().as_secs_f64(),
                None,
                tint,
            )
        {
            return;
        }
        let texture = source_texture(
            ui,
            if opened.is_some() {
                big.unwrap_or(icon)
            } else {
                icon
            },
        );
        let d = if opened.is_some() && big.is_none() {
            52.
        } else {
            texture.size()[0] as f32 / 2.
        };
        paint_icon(ui.painter(), &texture, rect(d), tint);
    }
}

#[test]
fn detect_device_by_application_before_os_and_browser() {
    for (api, name, os, kind) in [
        (6, "Chrome", "Linux", Kind::Android),
        (2040, "x", "Ubuntu Linux", Kind::Ubuntu),
        (2834, "a", "", Kind::Mac),
        (2496, "Chrome Safari Edg/120", "Windows", Kind::Edge),
        (2496, "Other", "macOS", Kind::Web),
        (10840, "iPad", "ios", Kind::Ipad),
        (21, "Chromebook", "Chrome", Kind::Other),
        (101, "Firefox", "Windows", Kind::Firefox),
        (21, "Desktop", "Windows", Kind::Windows),
    ] {
        assert_eq!(Kind::detect(api, name, os, ""), kind);
    }
}

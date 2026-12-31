//! Advanced / Auto-download. The account owns the policy, the two boxes own
//! their drafts. See data_auto_download.cpp and boxes/auto_download_box.cpp.
use super::{
    appearance::{
        no_icon_settings_row, paint_left_elided, section_divider, settings_row_response,
        subsection_title, toggle_row,
    },
    assets::{MenuIcon, paint_icon},
    controls, scroll,
    settings_notifications::split_row,
    theme::{color, semibold},
    widgets::avatar,
};
use crate::{
    app::RAyugramApp,
    model::{Chat, ChatKind, MediaKind, MediaPreview},
};
use eframe::egui::{self, Align2, FontId, Rect, Sense, Vec2};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

#[cfg(windows)]
mod playback;
#[cfg(windows)]
pub(crate) use playback::Playback;
#[cfg(windows)]
pub(super) use playback::Visible;

const MIB: u64 = 1024 * 1024;
const CHANNEL: usize = 2;
const EXCEPTIONS: [&str; 2] = [
    "Всегда загружать автоматически",
    "Не загружать автоматически",
];
const SOURCES: [(&str, MenuIcon); 3] = [
    ("В личных чатах", MenuIcon::Profile),
    ("В группах", MenuIcon::Groups),
    ("В каналах", MenuIcon::Channel),
];

fn source(chat: &Chat) -> usize {
    if chat.broadcast {
        CHANNEL
    } else {
        match chat.kind {
            ChatKind::Group => 1,
            ChatKind::Channel if chat.forum || chat.direct_messages => 1,
            ChatKind::Channel => CHANNEL,
            _ => 0,
        }
    }
}

// Export::View::SizeLimitByIndex, also used by the auto-download editor.
fn megabytes(index: u16) -> u64 {
    let n = u64::from(index.min(99)) + 1;
    match n {
        1..=10 => n,
        11..=30 => 10 + (n - 10) * 2,
        31..=40 => 50 + (n - 30) * 5,
        41..=60 => 100 + (n - 40) * 10,
        61..=70 => 300 + (n - 60) * 20,
        71..=80 => 500 + (n - 70) * 50,
        81..=90 => 1000 + (n - 80) * 100,
        _ => 2000 + (n - 90) * 200,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Rules([Rule; 3]);

impl Default for Rules {
    fn default() -> Self {
        Self(std::array::from_fn(Rule::defaults))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Rule {
    photos: bool,
    files: bool,
    video_messages: bool,
    video: bool,
    gifs: bool,
    download: u16,
    autoplay: u16,
    peers: [BTreeSet<i64>; 2],
}

impl Rule {
    fn defaults(category: usize) -> Self {
        Self {
            photos: true,
            files: category != CHANNEL,
            video_messages: true,
            video: true,
            gifs: true,
            download: 10,
            autoplay: 29,
            peers: Default::default(),
        }
    }
    fn enabled(&self) -> bool {
        self.photos || self.files || self.video_messages || self.video || self.gifs
    }
    fn toggle(&mut self, category: usize, on: bool) {
        let peers = std::mem::take(&mut self.peers);
        *self = Self::defaults(category);
        self.peers = peers;
        if !on {
            self.photos = false;
            self.files = false;
            self.video_messages = false;
            self.video = false;
            self.gifs = false;
            self.download = 9;
        }
    }
    fn select(&mut self, bucket: usize, peers: BTreeSet<i64>) {
        self.peers[1 - bucket].retain(|id| !peers.contains(id));
        self.peers[bucket] = peers;
    }
    fn limit(&self, category: usize, chat: i64, kind: MediaKind, round: bool) -> u64 {
        if kind == MediaKind::Sticker {
            return u64::MAX;
        }
        if self.peers[1].contains(&chat) {
            return 0;
        }
        let (enabled, index, default) = match kind {
            MediaKind::Photo => (self.photos, self.download, 12),
            MediaKind::Document => (
                self.files,
                self.download,
                if category == CHANNEL { 0 } else { 12 },
            ),
            MediaKind::Video if round => (self.video_messages, self.autoplay, 50),
            MediaKind::Video => (self.video, self.autoplay, 50),
            MediaKind::Gif => (self.gifs, self.autoplay, 50),
            _ => return 0,
        };
        let mb = if enabled {
            megabytes(index)
        } else if self.peers[0].contains(&chat) {
            default
        } else {
            0
        };
        mb * MIB
    }
}

/// AyuMusicButton requests the thumbnail using the private-chat file
/// policy, independent of the chat in the window behind the profile.
pub(super) fn profile_cover(app: &RAyugramApp, size: i64) -> bool {
    let Ok(bytes) = u64::try_from(size) else {
        return false;
    };
    let rule = app
        .settings
        .auto_download
        .get(&app.account.id.to_string())
        .map(|rules| &rules.0[0]);
    let default;
    let rule = match rule {
        Some(rule) => rule,
        None => {
            default = Rule::defaults(0);
            &default
        }
    };
    rule.files && bytes <= megabytes(rule.download) * MIB
}

pub(super) fn allowed(app: &RAyugramApp, chat: &Chat, media: &MediaPreview) -> bool {
    if media.geo.is_some() || media.kind == MediaKind::Sticker {
        return true;
    }
    let category = source(chat);
    let default;
    let rule = if let Some(rules) = app.settings.auto_download.get(&app.account.id.to_string()) {
        &rules.0[category]
    } else {
        default = Rule::defaults(category);
        &default
    };
    let limit = rule.limit(category, chat.id, media.kind, media.round);
    limit > 0 && media.file_size.is_none_or(|size| size <= limit)
}

#[derive(Clone)]
struct Editor {
    category: usize,
    rule: Rule,
    picker: Option<Picker>,
}
#[derive(Clone)]
struct Picker {
    bucket: usize,
    peers: BTreeSet<i64>,
    query: String,
}

pub(super) fn section(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    let id = egui::Id::unique(("auto-download", app.account.id));
    let mut draft = ui.data_mut(|d| {
        let draft = d.get_temp::<Editor>(id);
        d.remove::<Editor>(id);
        draft
    });
    let key = app.account.id.to_string();
    let mut changed = false;
    subsection_title(ui, "Автозагрузка медиа");
    for (category, (caption, icon)) in SOURCES.into_iter().enumerate() {
        let rule = app.settings.auto_download.get(&key).map(|r| &r.0[category]);
        let (open, toggle) = split_row(
            ui,
            &app.assets.menu[&icon],
            caption,
            None,
            Some(rule.is_none_or(Rule::enabled)),
            true,
        );
        if open {
            let mut rule = rule.cloned().unwrap_or_else(|| Rule::defaults(category));
            if !rule.photos && !rule.files {
                rule.download = 9;
            }
            if !rule.video_messages && !rule.video && !rule.gifs {
                rule.autoplay = 29;
            }
            draft = Some(Editor {
                category,
                rule,
                picker: None,
            });
        }
        if let Some(on) = toggle {
            app.settings.auto_download.entry(key.clone()).or_default().0[category]
                .toggle(category, on);
            changed = true;
        }
    }
    if let Some(mut draft) = draft {
        let mut save = false;
        let mut cancel = false;
        let was_picking = draft.picker.is_some();
        let modal = egui::Modal::new(id.with("edit"))
            .frame(box_frame())
            .show(ui.ctx(), |ui| {
                ui.set_width(320.);
                ui.spacing_mut().item_spacing.y = 0.;
                title(ui, "Настройки");
                let area = scroll::vertical(ui, ("rule", draft.category), false)
                    .max_height((ui.ctx().input(|i| i.content_rect()).height() - 124.).max(100.))
                    .show(ui, |ui| edit(ui, &mut draft));
                scroll::overlay(ui, &area, scroll::Kind::Dialogs);
                (save, cancel) = footer(ui);
            });
        if let Some(mut picker) = draft.picker.take() {
            match pick(ui.ctx(), app, draft.category, &mut picker) {
                Some(true) => draft.rule.select(picker.bucket, picker.peers),
                Some(false) => {}
                None => draft.picker = Some(picker),
            }
        }
        if save && !was_picking {
            app.settings.auto_download.entry(key).or_default().0[draft.category] = draft.rule;
            changed = true;
        } else if was_picking || (!cancel && !modal.should_close()) {
            ui.data_mut(|d| d.insert_temp(id, draft));
        }
    }
    if changed {
        app.settings_save_after = Some(Instant::now() + Duration::from_millis(500));
    }
}

fn box_frame() -> egui::Frame {
    egui::Frame::new().fill(color("boxBg")).corner_radius(6.)
}
fn title(ui: &mut egui::Ui, text: &str) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.), Sense::hover());
    ui.painter().text(
        r.left_center() + Vec2::new(24., 0.),
        Align2::LEFT_CENTER,
        text,
        semibold(16.),
        color("windowBoldFg"),
    );
}
fn footer(ui: &mut egui::Ui) -> (bool, bool) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 54.), Sense::hover());
    let button = |label: &str, x: f32, width: f32| {
        let rect =
            Rect::from_center_size(r.right_center() - Vec2::new(x, 0.), Vec2::new(width, 36.));
        let resp = ui
            .interact(rect, ui.scope_id().with(label), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if resp.hovered() || resp.is_pointer_button_down_on() {
            ui.painter().rect_filled(rect, 5., color("windowBgOver"));
        }
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            semibold(14.),
            color("windowActiveTextFg"),
        );
        resp.clicked()
    };
    (button("Сохранить", 63., 98.), button("Отмена", 164., 78.))
}
fn limit_slider(ui: &mut egui::Ui, key: &str, value: &mut u16) {
    let limit = format!("до {} МБ", megabytes(*value));
    settings_row_response(ui, 22., "По размеру", Some(&limit), false, true);
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(22, 0))
        .show(ui, |ui| {
            controls::settings_slider(ui, ui.scope_id().with(key), value, 0..=99, true);
        });
    ui.add_space(2.);
}
fn edit(ui: &mut egui::Ui, editor: &mut Editor) {
    let rule = &mut editor.rule;
    subsection_title(ui, "Загружать автоматически");
    toggle_row(ui, "Фотографии", &mut rule.photos, true);
    toggle_row(ui, "Файлы", &mut rule.files, true);
    limit_slider(ui, "download", &mut rule.download);
    ui.add_space(12.);
    subsection_title(ui, "Автовоспроизведение");
    toggle_row(ui, "Видеосообщения", &mut rule.video_messages, true);
    toggle_row(ui, "Видео", &mut rule.video, true);
    toggle_row(ui, "GIF", &mut rule.gifs, true);
    limit_slider(ui, "play", &mut rule.autoplay);
    ui.add_space(6.);
    section_divider(ui);
    subsection_title(ui, "Исключения");
    for (bucket, label) in EXCEPTIONS.into_iter().enumerate() {
        let n = rule.peers[bucket].len();
        let right = if n == 0 {
            [
                "Добавить пользователей",
                "Добавить группы",
                "Добавить каналы",
            ][editor.category]
                .to_string()
        } else {
            let declension = match (n % 100, n % 10) {
                (11..=14, _) => 2,
                (_, 1) => 0,
                (_, 2..=4) => 1,
                _ => 2,
            };
            let kind = [
                ["пользователь", "пользователя", "пользователей"],
                ["группа", "группы", "групп"],
                ["канал", "канала", "каналов"],
            ][editor.category][declension];
            format!("{n} {kind}")
        };
        if no_icon_settings_row(ui, label, Some(&right), true).clicked() {
            editor.picker = Some(Picker {
                bucket,
                peers: rule.peers[bucket].clone(),
                query: String::new(),
            });
        }
    }
}

fn pick(
    ctx: &egui::Context,
    app: &RAyugramApp,
    category: usize,
    picker: &mut Picker,
) -> Option<bool> {
    let modal = egui::Modal::new(egui::Id::unique((
        "auto-download-peers",
        category,
        picker.bucket,
    )))
    .frame(box_frame())
    .show(ctx, |ui| {
        ui.set_width(364.);
        ui.spacing_mut().item_spacing.y = 0.;
        title(ui, EXCEPTIONS[picker.bucket]);
        let (search, _) = ui.allocate_exact_size(Vec2::new(364., 44.), Sense::hover());
        paint_icon(
            ui.painter(),
            &app.assets.search,
            Rect::from_center_size(search.left_center() + Vec2::new(26., 0.), Vec2::splat(20.)),
            color("windowSubTextFg"),
        );
        let mut field = search.shrink2(Vec2::new(12., 10.));
        field.min.x = search.left() + 48.;
        ui.put(
            field,
            egui::TextEdit::singleline(&mut picker.query)
                .frame(egui::Frame::NONE)
                .hint_text("Поиск")
                .font(FontId::proportional(13.)),
        );
        ui.painter()
            .hline(search.x_range(), search.bottom(), (1., color("shadowFg")));
        let query = picker.query.trim().trim_start_matches('@').to_lowercase();
        let list: Vec<_> = app
            .chats
            .iter()
            .chain(&app.archived_chats)
            .filter(|chat| {
                source(chat) == category
                    && !matches!(chat.kind, ChatKind::Saved | ChatKind::Archive)
                    && chat.id != app.account.id
                    && !matches!(chat.id, 777000 | 489000 | 1271266957)
                    && (query.is_empty()
                        || app
                            .display_text(&chat.title)
                            .to_lowercase()
                            .contains(&query)
                        || (!app.ayu.streamer_mode
                            && chat
                                .username
                                .as_ref()
                                .is_some_and(|u| u.to_lowercase().contains(&query))))
            })
            .collect();
        let view = scroll::vertical(ui, ("peers", category, &query), false)
            .max_height((ctx.input(|i| i.content_rect()).height() - 166.).max(112.))
            .auto_shrink([false, false])
            .show_rows(ui, 56., list.len(), |ui, range| {
                for chat in &list[range] {
                    let (r, resp) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 56.), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 0., color("windowBgOver"));
                    }
                    if resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                        && !picker.peers.remove(&chat.id)
                    {
                        picker.peers.insert(chat.id);
                    }
                    let name = app.display_text(&chat.title);
                    let center = r.left_center() + Vec2::new(37., 0.);
                    let selected = picker.peers.contains(&chat.id);
                    if !app.ayu.streamer_mode {
                        app.request_avatar(chat.id);
                    }
                    let photo = if app.ayu.streamer_mode {
                        None
                    } else {
                        app.avatar_for(chat.id)
                    };
                    avatar(
                        ui,
                        Rect::from_center_size(
                            center,
                            Vec2::splat(if selected { 34. } else { 42. }),
                        ),
                        photo,
                        name,
                        chat.id,
                    );
                    if selected {
                        ui.painter()
                            .circle_stroke(center, 20., (2., color("windowBgActive")));
                        let p = center + Vec2::splat(14.);
                        ui.painter().circle_filled(p, 9., color("windowBgActive"));
                        ui.painter().add(egui::Shape::line(
                            vec![
                                p + Vec2::new(-4., 0.),
                                p + Vec2::new(-1., 3.),
                                p + Vec2::new(5., -3.),
                            ],
                            (1.5, color("windowFgActive")),
                        ));
                    }
                    paint_left_elided(
                        ui,
                        r.translate(Vec2::new(0., -10.)),
                        name,
                        semibold(13.),
                        color("windowBoldFg"),
                        r.left() + 74.,
                        r.right() - 16.,
                    );
                    let status = match category {
                        1 => "группа",
                        2 => "канал",
                        _ if chat.bot => "бот",
                        _ if chat.is_online() => "в сети",
                        _ => "",
                    };
                    ui.painter().text(
                        r.left_center() + Vec2::new(74., 11.),
                        Align2::LEFT_CENTER,
                        status,
                        FontId::proportional(13.),
                        color("windowSubTextFg"),
                    );
                }
            });
        scroll::overlay(ui, &view, scroll::Kind::Dialogs);
        footer(ui)
    });
    if modal.inner.0 {
        Some(true)
    } else if modal.inner.1 || modal.should_close() {
        Some(false)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limits_and_overrides_follow_source_defaults() {
        assert_eq!(
            [0, 9, 10, 29, 39, 59, 69, 79, 89, 99].map(megabytes),
            [1, 10, 12, 50, 100, 300, 500, 1000, 2000, 4000]
        );
        for i in 1..100 {
            assert!(megabytes(i) > megabytes(i - 1));
        }
        let mut groups = Rule::defaults(1);
        groups.select(0, BTreeSet::from([-1, -2]));
        groups.select(1, BTreeSet::from([-2]));
        assert!(!groups.peers[0].contains(&-2));
        groups.toggle(1, false);
        assert!(!groups.enabled());
        assert_eq!(groups.limit(1, -1, MediaKind::Photo, false), 12 * MIB);
        assert_eq!(groups.limit(1, -1, MediaKind::Video, true), 50 * MIB);
        assert_eq!(groups.limit(1, -3, MediaKind::Photo, false), 0);
        groups.toggle(1, true);
        assert_eq!(groups.limit(1, -2, MediaKind::Gif, false), 0);
        assert_eq!(groups.limit(1, -2, MediaKind::Sticker, false), u64::MAX);
        assert_eq!(groups.limit(1, -3, MediaKind::Document, false), 12 * MIB);
        let channels = Rule::defaults(CHANNEL);
        assert_eq!(channels.limit(CHANNEL, -1, MediaKind::Document, false), 0);
    }
    #[test]
    fn saved_rules_are_scoped_by_account_and_chat_type() {
        let mut settings = crate::config::Settings::default();
        let rules = settings.auto_download.entry("123".into()).or_default();
        rules.0[0].toggle(0, false);
        rules.0[1].select(0, BTreeSet::from([-999999999999]));
        let stored = toml::to_string(&settings).unwrap();
        let loaded: crate::config::Settings = toml::from_str(&stored).unwrap();
        assert_eq!(loaded.auto_download, settings.auto_download);
        assert!(loaded.auto_download.get("456").is_none());
        assert!(loaded.auto_download["123"].0[1].enabled());
        assert!(!loaded.auto_download["123"].0[0].enabled());
    }
}

#[test]
fn profile_music_uses_private_file_limit_and_account() {
    let mut app = RAyugramApp::isolated(&egui::Context::default());
    app.account.id = 7;
    assert!(profile_cover(&app, 12 * MIB as i64));
    assert!(!profile_cover(&app, 12 * MIB as i64 + 1));
    assert!(!profile_cover(&app, -1));
    app.settings.auto_download.entry("7".into()).or_default().0[0].toggle(0, false);
    assert!(!profile_cover(&app, 2048));
    app.account.id = 8;
    assert!(profile_cover(&app, 2048));
}

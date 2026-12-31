use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, FontId, Id, Pos2, Rect, Role, Sense, Vec2, WidgetInfo, pos2, vec2,
};
use serde::{Deserialize, Serialize};

use crate::app::RAyugramApp;

use super::{
    appearance::{divider_text, elided_text, paint_left_elided, section_divider},
    assets::{load_adaptive_mask, paint_icon},
    controls::{check_with_id, paint_toggle},
    theme::{color, semibold},
};

const WIDTH: f32 = 364.0;
const TITLE_HEIGHT: f32 = 48.0;
const ROW_HEIGHT: f32 = 36.0;
const FOOTER_HEIGHT: f32 = 54.0;
const NESTED_ROW_HEIGHT: f32 = 38.0;
const TOGGLE_AREA_WIDTH: f32 = 70.0;
const FONT_SIZE: f32 = 14.0;
const SYSTEM_CHECK_INTERVAL: Duration = Duration::from_secs(15);
const EFFECTIVE_KEY: &str = "power-effective";
pub(super) const MENU_TITLE: &str = "Заряд батареи и анимация";

const STICKER_GROUP: &str = "Анимация стикеров";
const EMOJI_GROUP: &str = "Анимация эмодзи";
const CHAT_GROUP: &str = "Анимации в чатах";

// ShowPowerSavingBox keeps the underlying layer. Its optional filter selects
// the group button for HighlightWidget, without expanding it or toggling it.
const ROUTES: [(&str, Option<&str>); 4] = [
    ("power-saving", None),
    ("power-saving/stickers", Some(STICKER_GROUP)),
    ("power-saving/emoji", Some(EMOJI_GROUP)),
    ("power-saving/effects", Some(CHAT_GROUP)),
];

pub(super) fn route(path: &str) -> Option<&'static str> {
    ROUTES.iter().find(|(name, _)| *name == path).map(|&(name, _)| name)
}

pub(super) fn open_link(app: &mut RAyugramApp, path: &str) -> bool {
    let Some(&(_, target)) = ROUTES.iter().find(|(name, _)| *name == path) else {
        return false;
    };
    if app.account.id > 0 {
        app.power.open(app.settings.power);
        if let Some(draft) = &mut app.power.draft {
            draft.standalone = !app.show_settings;
            draft.highlight = target;
        }
        if let Some(target) = target {
            super::settings_search::locate(&app.context, target);
        }
        app.context.request_repaint();
    }
    true
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct Preferences {
    pub automatic: bool,
    pub panel_stickers: bool,
    pub chat_stickers: bool,
    pub emoji_panel: bool,
    pub emoji_reactions: bool,
    pub emoji_chat: bool,
    pub emoji_status: bool,
    pub chat_background: bool,
    pub chat_spoiler: bool,
    pub chat_effects: bool,
    pub calls: bool,
    pub interface: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            automatic: true,
            panel_stickers: true,
            chat_stickers: true,
            emoji_panel: true,
            emoji_reactions: true,
            emoji_chat: true,
            emoji_status: true,
            chat_background: true,
            chat_spoiler: true,
            chat_effects: true,
            calls: true,
            interface: true,
        }
    }
}

#[derive(Default)]
pub struct State {
    system: Option<bool>,
    system_checked: bool,
    next_check: Option<Instant>,
    effective: Option<Preferences>,
    draft: Option<Draft>,
}

#[derive(Clone, Copy)]
struct Draft {
    preferences: Preferences,
    expanded: [bool; 3],
    standalone: bool,
    highlight: Option<&'static str>,
}

impl State {
    pub(crate) fn is_open(&self) -> bool {
        self.draft.is_some()
    }

    pub(crate) fn open(&mut self, preferences: Preferences) {
        self.check_system(Instant::now());
        self.draft = Some(Draft {
            preferences,
            expanded: [false; 3],
            standalone: false,
            highlight: None,
        });
    }

    pub(super) fn standalone(&self) -> bool {
        self.draft.is_some_and(|draft| draft.standalone)
    }

    pub(crate) fn close(&mut self) {
        self.draft = None;
    }

    fn check_system(&mut self, now: Instant) {
        self.system = battery_saver();
        self.system_checked = true;
        self.next_check = self.system.map(|_| now + SYSTEM_CHECK_INTERVAL);
    }

    pub fn sync(&mut self, ctx: &egui::Context, preferences: Preferences) {
        let now = Instant::now();
        let watch_system = preferences.automatic || self.draft.is_some();
        if !self.system_checked || (watch_system && self.next_check.is_some_and(|time| now >= time))
        {
            self.check_system(now);
        }
        if watch_system && let Some(check) = self.next_check {
            ctx.request_repaint_after(check.saturating_duration_since(now));
        }
        let effective = preferences.effective(self.system);
        if self.effective == Some(effective) {
            return;
        }
        if self
            .effective
            .is_none_or(|prev| prev.interface != effective.interface)
        {
            ctx.all_styles_mut(|style| {
                if effective.interface {
                    style.animation_time = 0.15;
                    style.scroll_animation = Default::default();
                } else {
                    style.animation_time = 0.0;
                    style.scroll_animation = egui::style::ScrollAnimation::none();
                }
            });
        }
        self.effective = Some(effective);
        ctx.data_mut(|data| data.insert_temp(Id::unique(EFFECTIVE_KEY), effective));
        ctx.request_repaint();
    }
}

impl Preferences {
    fn effective(self, system: Option<bool>) -> Self {
        if self.automatic && system == Some(true) {
            Self {
                automatic: self.automatic,
                panel_stickers: false,
                chat_stickers: false,
                emoji_panel: false,
                emoji_reactions: false,
                emoji_chat: false,
                emoji_status: false,
                chat_background: false,
                chat_spoiler: false,
                chat_effects: false,
                calls: false,
                interface: false,
            }
        } else {
            self
        }
    }
}

pub(super) fn effective(ctx: &egui::Context) -> Preferences {
    ctx.data(|data| data.get_temp::<Preferences>(Id::unique(EFFECTIVE_KEY)))
        .unwrap_or_default()
}

pub(super) fn interface_duration(ctx: &egui::Context, seconds: f32) -> f32 {
    if effective(ctx).interface {
        seconds
    } else {
        0.0
    }
}

#[cfg(windows)]
fn battery_saver() -> Option<bool> {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

    const NO_SYSTEM_BATTERY: u8 = 128;
    const BATTERY_STATUS_UNKNOWN: u8 = 255;

    let mut status = SYSTEM_POWER_STATUS::default();
    let available = unsafe { GetSystemPowerStatus(&mut status) } != 0
        && status.BatteryFlag != BATTERY_STATUS_UNKNOWN
        && status.BatteryFlag & NO_SYSTEM_BATTERY == 0;
    available.then_some(status.SystemStatusFlag == 1)
}

#[cfg(not(windows))]
fn battery_saver() -> Option<bool> {
    None
}

pub(super) fn show(ctx: &egui::Context, app: &mut RAyugramApp) {
    let Some(mut draft) = app.power.draft else {
        return;
    };
    let system = app.power.system;
    let viewport = ctx.content_rect();
    let width = WIDTH.min((viewport.width() - 16.0).max(0.0));
    let modal_id = Id::unique("power-saving-box");
    let offset = super::window::dialog_offset(ctx);
    let modal = egui::Modal::new(modal_id)
        .area(
            egui::Modal::default_area(modal_id)
                .anchor(Align2::CENTER_CENTER, offset)
                .fade_in(effective(ctx).interface),
        )
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.0))
        .backdrop_color(color("layerBg"))
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.set_max_height((viewport.height() - offset.y * 2. - 16.).max(0.));
            ui.spacing_mut().item_spacing.y = 0.0;
            let title = row(ui, TITLE_HEIGHT);
            ui.painter().text(
                title.left_top() + vec2(24.0, 13.0),
                Align2::LEFT_TOP,
                "Энергосбережение",
                semibold(16.0),
                color("boxTitleFg"),
            );
            let shadow = row(ui, 1.0);
            ui.painter().rect_filled(shadow, 0.0, color("shadowFg"));
            let available =
                (viewport.height() - offset.y * 2.0 - TITLE_HEIGHT - FOOTER_HEIGHT - 17.0).max(0.0);
            let scroll = super::scroll::vertical(ui, "power-options", false)
                .max_height(available)
                .auto_shrink([false, true])
                .show(ui, |ui| options(ui, &mut draft, system));
            super::scroll::overlay(ui, &scroll, super::scroll::Kind::Dialogs);
            buttons(ui)
        });
    match modal.inner {
        Some(Action::Save) => {
            app.power.check_system(Instant::now());
            let preferences = if draft.preferences.automatic && app.power.system == Some(true) {
                Preferences {
                    automatic: true,
                    ..app.settings.power
                }
            } else {
                draft.preferences
            };
            app.settings.power = preferences;
            app.settings_save_after = Some(Instant::now());
            app.power.close();
            app.power.sync(ctx, preferences);
        }
        Some(Action::Cancel) => app.power.close(),
        None if modal.should_close() => app.power.close(),
        None => app.power.draft = Some(draft),
    }
}

fn options(ui: &mut egui::Ui, draft: &mut Draft, system: Option<bool>) {
    let manual = !(draft.preferences.automatic && system == Some(true));
    let subtitle = row(ui, 37.0);
    ui.painter().text(
        subtitle.left_top() + vec2(22.0, 11.0),
        Align2::LEFT_TOP,
        "Параметры энергосбережения",
        semibold(FONT_SIZE),
        color("windowActiveTextFg"),
    );
    let start = subtitle.min;
    let p = &mut draft.preferences;
    group(
        ui,
        &mut draft.expanded[0],
        manual,
        draft.highlight,
        STICKER_GROUP,
        STICKERS,
        &mut [
            ("Автозапуск в панели", &mut p.panel_stickers),
            ("Автозапуск в чатах", &mut p.chat_stickers),
        ],
    );
    group(
        ui,
        &mut draft.expanded[1],
        manual,
        draft.highlight,
        EMOJI_GROUP,
        EMOJI,
        &mut [
            ("Автозапуск в панели", &mut p.emoji_panel),
            ("Автозапуск в меню реакций", &mut p.emoji_reactions),
            ("Автозапуск в сообщениях", &mut p.emoji_chat),
            ("Автозапуск в статусах", &mut p.emoji_status),
        ],
    );
    group(
        ui,
        &mut draft.expanded[2],
        manual,
        draft.highlight,
        CHAT_GROUP,
        CHAT,
        &mut [
            ("Вращение обоев", &mut p.chat_background),
            ("Анимация спойлера", &mut p.chat_spoiler),
            ("Эффекты сообщений", &mut p.chat_effects),
        ],
    );
    let calls_icon = load_adaptive_mask(ui.ctx(), "power-calls", PHONE);
    toggle_row(
        ui,
        "Анимации звонков",
        Some(calls_icon),
        &mut p.calls,
        manual,
    );
    let interface_icon = load_adaptive_mask(ui.ctx(), "power-interface", INTERFACE);
    toggle_row(
        ui,
        "Анимации интерфейса",
        Some(interface_icon),
        &mut draft.preferences.interface,
        manual,
    );
    if !manual {
        let overlay =
            Rect::from_min_max(start, pos2(subtitle.right(), ui.next_widget_position().y));
        ui.painter()
            .rect_filled(overlay, 0.0, color("boxBg").gamma_multiply(96.0 / 255.0));
    }
    if let Some(saving) = system {
        section_divider(ui);
        toggle_row(
            ui,
            "Автоматически",
            None,
            &mut draft.preferences.automatic,
            true,
        );
        divider_text(
            ui,
            if saving && draft.preferences.automatic {
                "Включён режим энергосбережения Windows. Отключите автоматический режим, чтобы менять настройки анимации."
            } else {
                "Отключает анимации при включении режима энергосбережения Windows."
            },
        );
    }
}

fn group(
    ui: &mut egui::Ui,
    expanded: &mut bool,
    enabled: bool,
    highlight: Option<&'static str>,
    title: &'static str,
    masks: [&'static [u8]; 3],
    entries: &mut [(&str, &mut bool)],
) {
    let rect = row(ui, ROW_HEIGHT);
    let id = ui.make_persistent_id(title);
    let toggle_area =
        Rect::from_min_max(pos2(rect.right() - TOGGLE_AREA_WIDTH, rect.top()), rect.max);
    let expand_area = Rect::from_min_max(rect.min, pos2(toggle_area.left(), rect.bottom()));
    let toggle = button(ui, toggle_area, id.with("toggle"), enabled);
    let expand = button(ui, expand_area, id, enabled);
    if expand.clicked() {
        *expanded = !*expanded;
    }
    let total = entries.len();
    let mut count = if enabled {
        entries.iter().filter(|(_, v)| **v).count()
    } else {
        0
    };
    if toggle.clicked() {
        let enable_all = count == 0;
        for (_, value) in entries.iter_mut() {
            **value = enable_all;
        }
        count = if enable_all { total } else { 0 };
    }
    let label = format!("{title}  {count}/{total}");
    expand.widget_info(|| WidgetInfo::selected(Role::Button, enabled, *expanded, &label));
    toggle.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, count > 0, title));
    let icon = load_adaptive_mask(ui.ctx(), title, masks);
    paint_row_icon(ui, rect, &icon);
    let progress = ui.ctx().animate_bool_with_time_and_easing(
        id.with("expanded"),
        *expanded,
        interface_duration(ui.ctx(), 0.15),
        egui::emath::easing::cubic_out,
    );
    paint_group_label(
        ui,
        expand_area,
        enabled && over(&expand),
        title,
        (count, total),
        progress,
    );
    let switch = toggle_rect(rect);
    ui.painter().rect_filled(
        Rect::from_min_size(
            pos2(toggle_area.left() - 1.0, switch.top()),
            vec2(1.0, switch.height()),
        ),
        0.0,
        color("windowBgOver"),
    );
    paint_switch(ui, &toggle, switch, count > 0, enabled);
    if highlight == Some(title) {
        super::settings_search::highlight(ui, title, rect);
    }
    if progress > 0.0 {
        let full_height = NESTED_ROW_HEIGHT * total as f32;
        let shown = row(ui, full_height * progress);
        let full = Rect::from_min_size(shown.min, vec2(shown.width(), full_height));
        let mut body = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(full));
        body.set_clip_rect(body.clip_rect().intersect(shown));
        for (name, value) in entries.iter_mut() {
            check_row(&mut body, name, value, enabled && *expanded, enabled);
        }
    }
}

fn paint_group_label(
    ui: &egui::Ui,
    rect: Rect,
    hovered: bool,
    title: &str,
    (count, total): (usize, usize),
    progress: f32,
) {
    let tint = row_text(hovered);
    let count = format!("  {count}/{total}");
    let font = FontId::proportional(13.0);
    let count_font = semibold(13.0);
    let arrow = load_adaptive_mask(ui.ctx(), "power-expand", EXPAND);
    let arrow_size = Vec2::splat(24.0);
    let left = rect.left() + 57.0;
    let count_width = ui
        .painter()
        .layout_no_wrap(count.clone(), count_font.clone(), tint)
        .size()
        .x;
    let (title, _) = elided_text(
        ui,
        title,
        font.clone(),
        tint,
        rect.right() - left - count_width - arrow_size.x - 5.0,
    );
    // AddInnerToggle positions the chevron from a single rich label. Match
    // the 13 px Open Sans advance used by the other compact settings labels
    // instead of rounding the normal and bold runs independently.
    let mut job = egui::text::LayoutJob::simple(title, font, tint, f32::INFINITY);
    job.append(&count, 0., egui::TextFormat::simple(count_font, tint));
    for section in &mut job.sections {
        section.format.extra_letter_spacing = -0.15;
    }
    let label = ui.painter().layout_job(job);
    let size = label.size();
    let y = rect.center().y;
    ui.painter().galley(pos2(left, y - size.y * 0.5), label, tint);
    let arrow_rect = Rect::from_center_size(
        pos2((left + size.x + 5.).min(rect.right() - arrow_size.x) + arrow_size.x * 0.5, y),
        arrow_size,
    );
    let mut mesh = egui::Mesh::with_texture(arrow.id());
    mesh.add_rect_with_uv(
        arrow_rect,
        Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
        color("windowBoldFg"),
    );
    mesh.rotate(
        egui::emath::Rot2::from_angle(progress * std::f32::consts::PI),
        arrow_rect.center(),
    );
    ui.painter().add(egui::Shape::mesh(mesh));
}

fn check_row(ui: &mut egui::Ui, title: &str, value: &mut bool, enabled: bool, show_checked: bool) {
    // A transparent checkbox sits above a full-width RippleButton. Its
    // vertical padding is clickable, but hovering does not tint the row.
    let rect = row(ui, NESTED_ROW_HEIGHT);
    let response = ui.interact(
        rect,
        ui.make_persistent_id(title),
        if enabled { Sense::click() } else { Sense::hover() },
    );
    let response = if enabled {
        if response.is_pointer_button_down_on() {
            ui.painter().rect_filled(rect, 0.0, color("windowBgRipple"));
        }
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    if response.clicked() {
        *value = !*value;
    }
    let checked = show_checked && *value;
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, checked, title));
    let diameter = super::style::metrics::CHECK_DIAMETER;
    check_with_id(
        ui,
        response.id,
        Rect::from_min_size(
            pos2(rect.left() + 57.0, rect.center().y - diameter / 2.0),
            Vec2::splat(diameter),
        ),
        checked,
        false,
    );
    paint_left_elided(
        ui,
        rect,
        title,
        FontId::proportional(FONT_SIZE),
        color("windowFg"),
        rect.left() + 57.0 + diameter + 15.0,
        rect.right() - 22.0,
    );
}

fn toggle_row(
    ui: &mut egui::Ui,
    title: &str,
    icon: Option<egui::TextureHandle>,
    value: &mut bool,
    enabled: bool,
) {
    let rect = row(ui, ROW_HEIGHT);
    let response = button(ui, rect, ui.make_persistent_id(title), enabled);
    if response.clicked() {
        *value = !*value;
    }
    response
        .widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, enabled && *value, title));
    let left = if let Some(icon) = icon {
        paint_row_icon(ui, rect, &icon);
        57.0
    } else {
        22.0
    };
    let switch = toggle_rect(rect);
    paint_left_elided(
        ui,
        rect,
        title,
        FontId::proportional(FONT_SIZE),
        row_text(enabled && over(&response)),
        rect.left() + left,
        switch.left() - 22.0,
    );
    paint_switch(ui, &response, switch, enabled && *value, enabled);
}

fn toggle_rect(row: Rect) -> Rect {
    let width = super::style::metrics::TOGGLE_WIDTH;
    let height = super::style::metrics::TOGGLE_HEIGHT;
    Rect::from_center_size(
        pos2(row.right() - 20.0 - width / 2.0, row.center().y),
        vec2(width, height),
    )
}

fn paint_switch(
    ui: &egui::Ui,
    response: &egui::Response,
    rect: Rect,
    checked: bool,
    enabled: bool,
) {
    paint_toggle(
        ui,
        response.id,
        rect,
        checked,
        color("windowBgActive"),
        color(if enabled && over(response) {
            "menuIconFgOver"
        } else {
            "menuIconFg"
        }),
    );
}

fn paint_row_icon(ui: &egui::Ui, row: Rect, icon: &egui::TextureHandle) {
    paint_icon(
        ui.painter(),
        icon,
        Rect::from_center_size(pos2(row.left() + 32.0, row.center().y), Vec2::splat(24.0)),
        color("windowBoldFg"),
    );
}

fn row(ui: &mut egui::Ui, height: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover())
        .0
}

fn row_text(hovered: bool) -> egui::Color32 {
    color(if hovered {
        "windowBoldFgOver"
    } else {
        "windowBoldFg"
    })
}

fn over(response: &egui::Response) -> bool {
    response.hovered() || response.is_pointer_button_down_on() || response.has_focus()
}

fn button(ui: &egui::Ui, rect: Rect, id: Id, enabled: bool) -> egui::Response {
    let response = ui.interact(
        rect,
        id,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if !enabled {
        return response;
    }
    if over(&response) {
        ui.painter().rect_filled(
            rect,
            0.0,
            color(if response.is_pointer_button_down_on() {
                "windowBgRipple"
            } else {
                "windowBgOver"
            }),
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

enum Action {
    Save,
    Cancel,
}

fn buttons(ui: &mut egui::Ui) -> Option<Action> {
    let footer = row(ui, FOOTER_HEIGHT);
    let mut right = footer.right() - 10.0;
    for (title, action) in [("Сохранить", Action::Save), ("Отмена", Action::Cancel)]
    {
        let font = semibold(FONT_SIZE);
        let text_width = ui
            .painter()
            .layout_no_wrap(title.to_owned(), font.clone(), color("lightButtonFg"))
            .size()
            .x;
        let rect = Rect::from_min_size(
            pos2(right - text_width - 30.0, footer.top() + 10.0),
            vec2(text_width + 30.0, 34.0),
        );
        right = rect.left() - 6.0;
        let response = ui
            .interact(rect, ui.make_persistent_id(title), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, title));
        let hovered = over(&response);
        let bg = if response.is_pointer_button_down_on() {
            "lightButtonBgRipple"
        } else if hovered {
            "lightButtonBgOver"
        } else {
            "lightButtonBg"
        };
        ui.painter().rect_filled(rect, 4.0, color(bg));
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            title,
            font,
            color(if hovered {
                "lightButtonFgOver"
            } else {
                "lightButtonFg"
            }),
        );
        if response.clicked() {
            return Some(action);
        }
    }
    None
}

macro_rules! masks {
    ($path:literal) => {
        [
            include_bytes!(concat!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                $path,
                ".png"
            )),
            include_bytes!(concat!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                $path,
                "@2x.png"
            )),
            include_bytes!(concat!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                $path,
                "@3x.png"
            )),
        ]
    };
}

const STICKERS: [&[u8]; 3] = masks!("menu/stickers");
const EMOJI: [&[u8]; 3] = masks!("menu/emoji");
const CHAT: [&[u8]; 3] = masks!("menu/chat_bubble");
const PHONE: [&[u8]; 3] = masks!("menu/phone");
const INTERFACE: [&[u8]; 3] = masks!("menu/start_stream");
const EXPAND: [&[u8]; 3] = masks!("info/edit/expand_arrow_small");

#[test]
fn automatic_saving_does_not_overwrite_manual_choices() {
    let settings = Preferences {
        chat_stickers: false,
        ..Default::default()
    };
    assert_eq!(settings.effective(Some(false)), settings);
    assert!(!settings.effective(Some(true)).interface);
    assert!(
        Preferences {
            automatic: false,
            ..settings
        }
        .effective(Some(true))
        .interface
    );
}

#[test]
fn modal_changes_sticker_choices_only_after_save() {
    use crate::ui::SettingsPage;

    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let legacy: Preferences = toml::from_str(
        "automatic = false\npanel_stickers = true\nchat_stickers = false\ninterface = false",
    )
    .unwrap();
    app.settings.power = legacy;
    app.power.sync(&ctx, legacy);
    assert_eq!(ctx.global_style().animation_time, 0.0);
    app.open_settings(SettingsPage::Advanced);
    let frame = |app: &mut RAyugramApp, events| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960.0, 720.0))),
                events,
                ..Default::default()
            },
            |_| show(&ctx, app),
        );
        output.textures_delta.clear();
    };
    let open = |app: &mut RAyugramApp| {
        app.open_settings(SettingsPage::Power);
        app.power.system = None;
        frame(app, vec![]);
        frame(app, vec![]);
    };
    let click = |app: &mut RAyugramApp, pos| {
        for pressed in [true, false] {
            frame(
                app,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        for _ in 0..4 {
            frame(app, vec![]);
        }
    };
    let bounds = || {
        ctx.memory(|memory| memory.area_rect(Id::unique("power-saving-box")))
            .unwrap()
    };
    open(&mut app);
    let collapsed = bounds();
    assert_eq!(collapsed.width(), WIDTH);
    assert_eq!(collapsed.height(), 320.);
    let sticker_center = TITLE_HEIGHT + 1.0 + 37.0 + ROW_HEIGHT / 2.0;
    click(&mut app, collapsed.left_top() + vec2(100.0, sticker_center));
    let expanded = bounds();
    assert_eq!(
        expanded.height() - collapsed.height(),
        NESTED_ROW_HEIGHT * 2.0
    );
    // A pixel on each side of the boundary between the two checkbox rows.
    let boundary = expanded.left_top() + vec2(100., sticker_center + ROW_HEIGHT / 2. + NESTED_ROW_HEIGHT);
    click(&mut app, boundary + vec2(0., 1.));
    let prefs = app.power.draft.unwrap().preferences;
    assert!(prefs.panel_stickers && prefs.chat_stickers);
    click(&mut app, boundary - vec2(0., 1.));
    let prefs = app.power.draft.unwrap().preferences;
    assert!(!prefs.panel_stickers && prefs.chat_stickers);
    frame(
        &mut app,
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(app.power.draft.is_none());
    assert_eq!(app.settings.power, legacy);
    assert_eq!(app.settings_page, SettingsPage::Advanced);

    // The master switch disables every leaf when at least one is on.
    // Duplicated child captions must remain independent across groups.
    open(&mut app);
    let expand = |app: &mut RAyugramApp, y| {
        click(app, bounds().left_top() + vec2(100., sticker_center + y));
    };
    expand(&mut app, ROW_HEIGHT);
    assert_eq!(bounds().height(), 472.);
    expand(&mut app, 2. * ROW_HEIGHT + NESTED_ROW_HEIGHT);
    let partial = app.power.draft.unwrap().preferences;
    assert!(!partial.emoji_reactions);
    assert!(partial.emoji_chat && partial.emoji_status && partial.emoji_panel);
    click(
        &mut app,
        bounds().right_top() + vec2(-36., sticker_center + ROW_HEIGHT),
    );
    let all_off = app.power.draft.unwrap().preferences;
    assert!(
        !(all_off.emoji_reactions
            || all_off.emoji_panel
            || all_off.emoji_chat
            || all_off.emoji_status)
    );
    expand(&mut app, 2. * ROW_HEIGHT + 4. * NESTED_ROW_HEIGHT);
    expand(&mut app, 0.);
    assert_eq!(bounds().height(), 662.);
    for dy in [0., NESTED_ROW_HEIGHT, 2. * NESTED_ROW_HEIGHT] {
        expand(&mut app, 3. * ROW_HEIGHT + 6. * NESTED_ROW_HEIGHT + dy);
    }
    expand(&mut app, 3. * ROW_HEIGHT + 9. * NESTED_ROW_HEIGHT);
    expand(&mut app, 2. * ROW_HEIGHT + 2. * NESTED_ROW_HEIGHT);
    let changed = app.power.draft.unwrap().preferences;
    assert!(changed.emoji_panel);
    assert!(changed.panel_stickers);
    assert!(
        !(changed.chat_spoiler || changed.chat_background || changed.chat_effects || changed.calls)
    );
    assert_eq!(app.settings.power, legacy);
    click(
        &mut app,
        bounds().right_bottom() - vec2(160., FOOTER_HEIGHT / 2.),
    );
    assert!(app.power.draft.is_none());
    assert_eq!(app.settings.power, legacy);
    assert_eq!(
        toml::from_str::<Preferences>(&toml::to_string(&changed).unwrap()).unwrap(),
        changed
    );

    open(&mut app);
    let rect = bounds();
    click(&mut app, rect.right_top() + vec2(-36.0, sticker_center));
    click(
        &mut app,
        rect.right_bottom() - vec2(30.0, FOOTER_HEIGHT / 2.0),
    );
    assert!(app.power.draft.is_none());
    assert_eq!(
        app.settings.power,
        Preferences {
            panel_stickers: false,
            ..legacy
        }
    );
    assert_eq!(effective(&ctx), app.settings.power);
    assert_eq!(app.settings_page, SettingsPage::Advanced);
}

#[test]
fn power_routes_highlight_only_the_matching_parent_and_keep_the_underlying_layer() {
    use crate::ui::{SettingsPage, protocol::open_protocol, settings_search::telegram_target};
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    open_protocol(&mut app, "tg://settings/power-saving");
    assert!(!app.power.is_open());
    app.account.id = 42;
    let before = app.settings.power;
    for (path, title) in ROUTES {
        let url = format!("tg://settings/{path}");
        assert_eq!(telegram_target(&url), Some(path));
        open_protocol(&mut app, &url);
        assert!(!app.show_settings && app.power.standalone());
        let draft = app.power.draft.unwrap();
        assert_eq!(draft.highlight, title);
        assert_eq!(draft.expanded, [false; 3]);
        assert_eq!(draft.preferences, before);
        app.power.close();
    }
    assert!(telegram_target("tg://settings/power-saving/emoji/unknown").is_none());
    app.open_settings(SettingsPage::Advanced);
    open_protocol(&mut app, "tg://settings/power-saving/effects");
    assert!(app.show_settings && app.power.is_open() && !app.power.standalone());
    assert_eq!(app.power.draft.unwrap().highlight, Some(CHAT_GROUP));
    assert_eq!(app.settings_page, SettingsPage::Advanced);
    assert_eq!(app.settings.power, before);
}

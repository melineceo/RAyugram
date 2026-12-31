//! Settings::ArchiveSettingsBox and ArchiveHintBox. The placement of the
//! archive is local to an account. Only the two privacy controls use MTProto.
use super::appearance::{divider_text, layer::row, subsection_title, toggle_row};
use crate::app::RAyugramApp;
use crate::telegram::{
    Command,
    archive_preferences::{Change, Keep, Preferences},
    settings_security::labels::tr,
};
use crate::ui::{
    assets::{load_adaptive_mask, paint_icon},
    channel_settings::modal_footer_button,
    channel_tools::resource,
    theme::{color, semibold},
};
use eframe::egui::{self, Align2, FontId, Id, Rect, Sense, Vec2, vec2};
use std::time::{Duration, Instant};

pub(crate) mod menu;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub(crate) struct Layout {
    pub collapsed: bool,
    pub in_menu: bool,
}

pub(crate) fn layout(app: &RAyugramApp) -> Layout {
    app.settings
        .archive_layout
        .get(&app.account.id)
        .copied()
        .unwrap_or_default()
}

fn set_layout(app: &mut RAyugramApp, value: Layout) {
    if app.account.id == 0 || value == layout(app) {
        return;
    }
    if value == Layout::default() {
        app.settings.archive_layout.remove(&app.account.id);
    } else {
        app.settings.archive_layout.insert(app.account.id, value);
    }
    app.filter_dirty = true;
    app.settings_save_after = Some(Instant::now() + Duration::from_millis(500));
    app.context.request_repaint();
}

#[derive(Default)]
pub(crate) struct Panel {
    pub(crate) search: Option<Scope>,
    pub(crate) focus_search: bool,
    pub(crate) empty_scope: bool,
    open: bool,
    hint: bool,
    toast: Option<Instant>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    Archive,
    All,
    Posts,
}

pub(in crate::ui) fn begin_search(app: &mut RAyugramApp) {
    if !app.show_archive {
        return;
    }
    if app.archive_panel.search.is_none() {
        app.chat_search.clear();
        app.chat_search_active = false;
        app.set_global_search(None);
        app.archive_panel.search = Some(Scope::Archive);
        app.archive_panel.empty_scope = false;
    }
    app.archive_panel.focus_search = true;
}

// Dialogs::Widget::cancelSearch clears the query first. A subsequent
// cancellation dismisses the search bar without leaving the folder.
pub(in crate::ui) fn cancel_search(app: &mut RAyugramApp) {
    let had_query = !app.chat_search.is_empty();
    app.chat_search.clear();
    app.set_global_search(None);
    if !had_query {
        app.archive_panel.search = None;
    } else if app.archive_panel.search == Some(Scope::Posts) {
        app.archive_panel.search = Some(Scope::Archive);
    }
    app.archive_panel.empty_scope = false;
    app.archive_panel.focus_search = had_query;
    app.context.request_repaint();
}

#[derive(Default)]
pub struct State {
    pub(super) pending: Option<u64>,
    pub(super) settings: Option<Preferences>,
    pub(super) enabled_for_unknown: bool,
    pub(super) error: Option<String>,
}

impl State {
    pub fn receive(&mut self, id: u64, result: Result<Preferences, String>) {
        if self.pending != Some(id) {
            return;
        }
        self.pending = None;
        match result {
            Ok(mut s) => {
                if s.limits.is_none() {
                    s.limits = self.settings.as_ref().and_then(|v| v.limits);
                }
                if let Some(allowed) = s.may_autoarchive {
                    self.enabled_for_unknown = allowed
                }
                self.settings = Some(s);
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }
}

pub(super) fn request(app: &mut RAyugramApp, change: Option<Change>) {
    if app.archive_preferences.pending.is_some() {
        return;
    }
    let id = app.next_request_id();
    app.archive_preferences.pending = Some(id);
    app.archive_preferences.error = None;
    app.send(Command::ArchivePreferences {
        account: app.account.id,
        generation: app.auth_generation,
        id,
        change,
    });
}

fn modal(ctx: &egui::Context, name: &'static str) -> egui::Modal {
    let id = Id::unique((name, ctx.viewport_id()));
    egui::Modal::new(id)
        .area(
            egui::Modal::default_area(id)
                .anchor(Align2::CENTER_CENTER, super::window::dialog_offset(ctx))
                .fade_in(super::power::effective(ctx).interface),
        )
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
}

fn scroll(ui: &mut egui::Ui, reserved: f32, inner: impl FnOnce(&mut egui::Ui)) {
    let height = (ui.ctx().content_rect().height()
        - super::window::dialog_offset(ui.ctx()).y * 2.
        - 16.
        - reserved)
        .max(55.);
    let out = super::scroll::vertical(ui, "archive-settings-scroll", false)
        .auto_shrink([false, true])
        .max_height(height)
        .show(ui, inner);
    super::scroll::overlay(ui, &out, super::scroll::Kind::Dialogs);
}

pub fn show(ctx: &egui::Context, app: &mut RAyugramApp, clicked: bool) {
    if clicked {
        app.archive_panel.open = true;
        request(app, None);
    }
    if let Some(until) = app.archive_panel.toast {
        if until <= Instant::now() {
            app.archive_panel.toast = None;
        } else {
            let text = tr(
                "lng_context_archive_to_menu_info",
                "Архив теперь в главном меню!\nЧтобы вернуть его в список чатов, нажмите правой клавишей на кнопку архива.",
            );
            let viewport = ctx.content_rect();
            let width = 364f32.min((viewport.width() - 16.).max(1.));
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                Id::unique("archive-moved"),
            ));
            let ink = color("toastFg");
            let g = painter.layout(
                text.to_owned(),
                FontId::proportional(13.),
                ink,
                (width - 38.).max(1.),
            );
            let rect = Rect::from_center_size(
                viewport.center() + super::window::dialog_offset(ctx),
                vec2(width, g.size().y + 24.),
            );
            painter.rect_filled(rect, 8., color("toastBg"));
            painter.galley(rect.min + vec2(19., 12.), g, ink);
            ctx.request_repaint_after(until.saturating_duration_since(Instant::now()));
        }
    }
    if app.archive_panel.open {
        settings(ctx, app);
    } else if app.archive_panel.hint {
        hint(ctx, app);
    }
}

fn settings(ctx: &egui::Context, app: &mut RAyugramApp) {
    let state = &app.archive_preferences;
    let enabled = state.pending.is_none();
    let mut reload = false;
    let mut change = None;
    let layer=modal(ctx,"archive-preferences").show(ctx, |ui| {
        ui.set_width(364f32.min((ctx.content_rect().width()-16.).max(1.)));
        ui.spacing_mut().item_spacing=Vec2::ZERO;
        let title=row(ui,48.);
        ui.painter().text(title.left_center()+vec2(24.,0.),Align2::LEFT_CENTER,
            tr("lng_settings_archive_title","Настройки архива"),semibold(16.),color("windowBoldFg"));
        scroll(ui,102.,|ui|{
            if let Some(settings)=&state.settings {
                let label=tr("lng_settings_always_in_archive","Всегда оставлять в архиве");
                let mut section=|heading:&str,label:&str,mut on:bool,about:&str,create:fn(bool)->Change|{
                    ui.add_space(6.);
                    subsection_title(ui,heading);
                    if toggle_row(ui,label,&mut on,enabled) { change=Some(create(on)); }
                    ui.add_space(6.);
                    divider_text(ui,about);
                };
                section(tr("lng_settings_unmuted_chats","Чаты с вкл. уведомлениями"),label,settings.keep==Keep::All,
                    tr("lng_settings_unmuted_chats_about","Оставлять чаты в архиве, даже если для них включены уведомления и приходит новое сообщение."),
                    |on|Change::Keep(if on {Keep::All} else {Keep::Folders}));
                if settings.keep!=Keep::All {
                    section(tr("lng_settings_chats_from_folders","Чаты из папок"),label,settings.keep==Keep::Folders,
                        tr("lng_settings_chats_from_folders_about","Оставлять чаты из папок в архиве, даже если для них включены уведомления и приходит новое сообщение."),
                        |on|Change::Keep(if on {Keep::Folders} else {Keep::Unmuted}));
                }
                if state.enabled_for_unknown || settings.unknown_senders {
                    section(tr("lng_settings_new_unknown","Новые чаты с незнакомцами"),
                        tr("lng_settings_auto_archive","В архив и без уведомлений"), settings.unknown_senders,
                        tr("lng_settings_auto_archive_about","Автоматически отключать уведомления о новых чатах, группах и каналах от неконтактов и помещать их в архив."),
                        Change::UnknownSenders);
                }
            } else if !enabled {
                ui.vertical_centered(|ui| {ui.spinner();});
            }
            if let Some(error)=&state.error {
                divider_text(ui,error);
                reload=ui.link("Повторить").clicked();
            }
        });
        let foot=row(ui,54.);
        modal_footer_button(ui,foot,foot.right()-10.,tr("lng_about_done","Готово"),true).0
    });
    if layer.inner || layer.should_close() {
        app.archive_panel.open = false;
        ctx.request_repaint();
    }
    if reload || change.is_some() {
        request(app, change);
    }
}

// The explanatory text and its trailing link share a paragraph. Hit-test
// only the actual glyphs, including when the link wraps on a narrow window.
fn explanation(ui: &mut egui::Ui, unarchive: bool) -> bool {
    let template = if unarchive {
        tr(
            "lng_archive_hint_about_unmuted",
            "Когда приходят новые сообщения, чаты с включёнными уведомлениями возвращаются в список чатов, остальные остаются в архиве. {link}",
        )
    } else {
        tr(
            "lng_archive_hint_about",
            "Чаты остаются в архиве, когда приходят новые сообщения. {link}",
        )
    };
    let link = tr("lng_archive_hint_about_link", "Изменить {emoji}").replace("{emoji}", "\u{2002}");
    let (before, after) = template.split_once("{link}").unwrap_or((template, ""));
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = (ui.available_width() - 48.).max(1.);
    let fmt = |ink| egui::TextFormat {
        font_id: FontId::proportional(12.),
        line_height: Some(17.),
        color: ink,
        ..Default::default()
    };
    job.append(before, 0., fmt(color("windowSubTextFg")));
    job.append(&link, 0., fmt(color("windowActiveTextFg")));
    job.append(after, 0., fmt(color("windowSubTextFg")));
    let g = ui.painter().layout_job(job);
    let origin = row(ui, g.size().y).min + vec2(24., 0.);
    let start = before.chars().count();
    let range = start..start + link.chars().count();
    let mut offset = 0;
    let mut clicked = false;
    let arrow = load_adaptive_mask(
        ui.ctx(),
        "archive-more",
        resource!("dialogs/dialogs_topic_arrow"),
    );
    let arrow_pos = link
        .chars()
        .position(|ch| ch == '\u{2002}')
        .map(|at| at + start);
    for (i, line) in g.rows.iter().enumerate() {
        let end = offset + line.glyphs.len();
        if range.start < end && range.end > offset {
            let left = line.x_offset(egui::text::CharIndex(range.start.saturating_sub(offset)));
            let right = line.x_offset(egui::text::CharIndex(range.end.min(end) - offset));
            let rect = Rect::from_min_size(
                origin + vec2(left, line.rect().top()),
                vec2(right - left, line.rect().height()),
            );
            let r = ui
                .interact(
                    rect,
                    ui.scope_id().with(("archive-edit", i)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if r.hovered() {
                ui.painter().hline(
                    rect.x_range(),
                    rect.bottom() - 2.,
                    egui::Stroke::new(1., color("windowActiveTextFg")),
                );
            }
            if let Some(at) = arrow_pos.filter(|&at| (offset..end).contains(&at)) {
                let x = line.x_offset(egui::text::CharIndex(at - offset));
                paint_icon(
                    ui.painter(),
                    &arrow,
                    Rect::from_min_size(
                        origin + vec2(x - 2., line.rect().top() + 5.),
                        vec2(8., 12.),
                    ),
                    color("historyReplyIconFg"),
                );
            }
            clicked |= r.clicked();
        }
        offset = end + usize::from(line.ends_with_newline);
    }
    ui.painter().galley(origin, g, color("windowSubTextFg"));
    clicked
}

fn hint(ctx: &egui::Context, app: &mut RAyugramApp) {
    let unarchive = app
        .archive_preferences
        .settings
        .as_ref()
        .is_some_and(|s| s.keep != Keep::All);
    let mut edit = false;
    let layer = modal(ctx, "archive-hint").show(ctx, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        ui.set_width(320f32.min((ctx.content_rect().width() - 16.).max(1.)));
        scroll(ui, 56., |ui| {
            ui.add_space(18.);
            let center = row(ui, 48.).center();
            ui.painter()
                .circle_filled(center, 24., color("activeButtonBg"));
            paint_icon(
                ui.painter(),
                &app.assets.archive,
                Rect::from_center_size(center, Vec2::splat(24.)),
                color("activeButtonFg"),
            );
            ui.add_space(12.);
            let title = row(ui, 22.);
            ui.painter().text(
                title.center(),
                Align2::CENTER_CENTER,
                tr("lng_archive_hint_title", "Это Ваш архив"),
                semibold(16.),
                color("windowBoldFg"),
            );
            ui.add_space(12.);
            edit = explanation(ui, unarchive);
            ui.add_space(24.);
            for (name, asset, heading, about) in [
                (
                    "hint-archive",
                    resource!("menu/archive"),
                    tr("lng_archive_hint_section_1", "Архив чатов"),
                    tr(
                        "lng_archive_hint_section_1_info",
                        "Чат можно перенести в архив и обратно, проведя по нему вбок.",
                    ),
                ),
                (
                    "hint-hide",
                    resource!("menu/stealth"),
                    tr("lng_archive_hint_section_2", "Скрытие архива"),
                    tr(
                        "lng_archive_hint_section_2_info",
                        "Скрыть архив из списка чатов можно, проведя по нему пальцем влево.",
                    ),
                ),
                (
                    "hint-story",
                    resource!("menu/stories_saved_section"),
                    tr("lng_archive_hint_section_3", "Истории"),
                    tr(
                        "lng_archive_hint_section_3_info",
                        "Вы можете добавлять истории контактов в архив отдельно от чатов.",
                    ),
                ),
            ] {
                let label = row(ui, 18.);
                let ink = color("windowBoldFg");
                let icon = load_adaptive_mask(ctx, name, asset);
                paint_icon(
                    ui.painter(),
                    &icon,
                    Rect::from_min_size(label.min + vec2(18., 3.), Vec2::splat(24.)),
                    ink,
                );
                ui.painter().text(
                    label.left_center() + vec2(60., 0.),
                    Align2::LEFT_CENTER,
                    heading,
                    semibold(13.),
                    ink,
                );
                ui.add_space(3.);
                let fg = color("windowSubTextFg");
                let mut job = egui::text::LayoutJob::simple(
                    about.to_owned(),
                    FontId::proportional(12.),
                    fg,
                    (ui.available_width() - 84.).max(1.),
                );
                job.sections[0].format.line_height = Some(17.);
                let g = ui.painter().layout_job(job);
                let rect = row(ui, g.size().y);
                ui.painter().galley(rect.min + vec2(60., 0.), g, fg);
                ui.add_space(12.);
            }
            // ArchiveHintBox separates the section container and the button.
            ui.add_space(30.);
        });
        let foot = row(ui, 34.).shrink2(vec2(12., 0.));
        let hit = ui
            .interact(foot, ui.scope_id().with("archive-hint-ok"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(
            foot,
            4.,
            color(if hit.hovered() || hit.is_pointer_button_down_on() {
                "activeButtonBgOver"
            } else {
                "activeButtonBg"
            }),
        );
        ui.painter().text(
            foot.center(),
            Align2::CENTER_CENTER,
            tr("lng_archive_hint_button", "ОК"),
            semibold(13.),
            color("activeButtonFg"),
        );
        ui.add_space(22.);
        hit.clicked()
    });
    if edit {
        app.archive_panel.open = true;
        request(app, None);
        ctx.request_repaint();
    } else if layer.inner || layer.should_close() {
        app.archive_panel.hint = false;
        ctx.request_repaint();
    }
}

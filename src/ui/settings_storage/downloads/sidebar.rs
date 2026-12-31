//! Dialogs::Suggestions and the download bar share the verified history catalog.
//! Never issue a network search for local file names, or probe paths from a frame.
use super::*;
use crate::ui::power::interface_duration;

const HEIGHT: f32 = 46.;
const KEEP: Duration = Duration::from_secs(5);

impl Panel {
    pub(in crate::ui) fn update_history(&mut self, app: &mut App) {
        self.refresh_catalogs(&app.context, app, false);
        if let Some(error) = self.error.take() {
            app.status_notice = Some((error, Instant::now()));
        }
    }
}

pub(in crate::ui) fn label() -> &'static str {
    tr("lng_downloads_section", "Загрузки")
}

pub(in crate::ui) fn allowed(app: &App) -> bool {
    !app.ayu.streamer_mode
        && app
            .downloads
            .as_ref()
            .is_some_and(|m| m.account() == app.account.id)
}

pub(in crate::ui) fn available(app: &App) -> bool {
    allowed(app)
        && app
            .storage_ui
            .history_files
            .as_ref()
            .is_some_and(|p| !p.rows.is_empty())
}

pub(in crate::ui) fn reset_selection(app: &mut App) {
    if let Some(p) = &mut app.storage_ui.history_files {
        p.drop_selection();
        p.query_words.clear();
    }
}

pub(in crate::ui) fn list(ui: &mut egui::Ui, app: &mut App, query: &str) -> bool {
    let Some(mut p) = app.storage_ui.history_files.take() else {
        return false;
    };
    let salt = ("dialogs-downloads", app.account.id, app.auth_generation);
    let terms = words(query);
    if p.query_words != terms {
        p.drop_selection();
        p.query_words = terms;
        crate::ui::scroll::reset(ui, salt);
    }
    let height = ui.available_height();
    let output = crate::ui::scroll::vertical(ui, salt, false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        view::rows(ui, app, &mut p, height)
    });
    crate::ui::scroll::overlay(ui, &output, crate::ui::scroll::Kind::Dialogs);
    app.storage_ui.history_files = Some(p);
    output.inner
}

// Visibility is collected by the history layout pass, including non-previewable
// files and all the members of grouped messages. Ignore a closed/replaced pane.
#[derive(Clone)]
struct Visible {
    frame: u64,
    chat: i64,
    messages: Vec<i32>,
}

fn visibility_id(app: &App) -> egui::Id {
    egui::Id::unique(("download-items", app.account.id, app.auth_generation))
}

pub(in crate::ui) fn visible(ui: &egui::Ui, app: &App, chat: i64, messages: Vec<i32>) {
    if app.in_chat_window() || !allowed(app) {
        return;
    }
    let frame = ui.ctx().cumulative_frame_nr();
    ui.data_mut(|d| {
        d.insert_temp(
            visibility_id(app),
            Visible {
                frame,
                chat,
                messages,
            },
        )
    });
}

#[derive(Default)]
pub(super) struct State {
    dirty: bool,
    shown: bool,
    dismissed: Option<Instant>,
    expires: Option<Instant>,
    items: Vec<Row>,
}

impl State {
    pub(super) fn invalidate(&mut self) {
        self.dirty = true;
    }
    fn sync(&mut self, rows: &[Row], now: Instant, is_visible: impl Fn(&Row) -> bool) {
        if self.dirty {
            self.dirty = false;
            // A new transfer joins an existing batch until the manager clears it.
            let active = self.expires.is_none_or(|end| end > now);
            let previous = self.items.iter().map(Key::of).collect::<BTreeSet<_>>();
            let mut items = Vec::new();
            for row in rows {
                let recent = row.finished.is_some_and(|end| {
                    self.dismissed.is_none_or(|at| end > at)
                        && (now.saturating_duration_since(end) < KEEP
                            || active && previous.contains(&Key::of(row)))
                });
                if row.active() || recent {
                    items.push(row.clone());
                }
            }
            let continued = active && items.iter().any(|r| previous.contains(&Key::of(r)));
            self.shown = (continued && self.shown)
                || items
                    .iter()
                    .any(|r| (!continued || !previous.contains(&Key::of(r))) && !is_visible(r));
            self.expires = if items.iter().any(Row::active) {
                None
            } else {
                items
                    .iter()
                    .filter_map(|r| r.finished)
                    .max()
                    .map(|end| end + KEEP)
            };
            self.items = items;
        }
        if self.expires.is_some_and(|end| end <= now) {
            self.clear(now);
        } else if !self.shown && self.items.iter().any(|r| r.active() && !is_visible(r)) {
            self.shown = true;
        }
    }
    fn clear(&mut self, now: Instant) {
        self.shown = false;
        self.expires = None;
        self.dismissed = Some(now);
        self.items.clear();
    }
}

pub(in crate::ui) fn bar(ui: &mut egui::Ui, app: &mut App, bounds: Rect) -> (f32, bool) {
    if !allowed(app) || app.in_chat_window() {
        return (0., false);
    }
    let Some(mut panel) = app.storage_ui.history_files.take() else {
        return (0., false);
    };
    let now = Instant::now();
    let state = &mut panel.bar;
    if state.dirty || !state.items.is_empty() {
        let frame = ui.ctx().cumulative_frame_nr();
        let visible = ui
            .data(|d| d.get_temp::<Visible>(visibility_id(app)))
            .filter(|v| frame.saturating_sub(v.frame) <= 1 && app.selected_chat == Some(v.chat));
        state.sync(&panel.rows, now, |r| {
            r.account == app.account.id
                && r.origin.message > 0
                && visible.as_ref().is_some_and(|v| {
                    v.chat == r.origin.chat && v.messages.contains(&r.origin.message)
                })
        });
    }
    if let Some(end) = state.expires {
        ui.ctx()
            .request_repaint_after(end.saturating_duration_since(now));
    }
    let id = ui
        .scope_id()
        .with(("downloads-bar", app.account.id, app.auth_generation));
    let duration = interface_duration(ui.ctx(), 0.15);
    let scale = ui
        .ctx()
        .animate_bool_with_time(id.with("visible"), state.shown, duration);
    // Never reserve dead space or leave an old file clickable after removal.
    if state.items.is_empty() {
        app.storage_ui.history_files = Some(panel);
        return (0., false);
    }
    let height = (scale * HEIGHT).round().min(bounds.height());
    let mut clicked = false;
    if height > 0.
        && let Some(first) = state.items.first()
    {
        let rect = Rect::from_min_size(
            bounds.left_bottom() - vec2(0., height),
            vec2(bounds.width(), HEIGHT),
        );
        let done = state.expires.is_some();
        let finished = ui
            .ctx()
            .animate_bool_with_time(id.with("done"), done, duration);
        let response = ui
            .interact(rect.intersect(bounds), id, Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let thumb = if state.items.len() == 1 {
            panel.thumbnails.get(ui, app, first)
        } else {
            None
        };
        let target = state.items.len() == 1 && linked(app, first);
        let title = if state.items.len() == 1 {
            first.name()
        } else {
            files(state.items.len())
        };
        let (bytes, total) = state.items.iter().fold((0_u64, 0_u64), |(b, t), r| {
            (b.saturating_add(r.received()), t.saturating_add(r.total))
        });
        let info = if done {
            if target {
                tr("lng_downloads_view_in_chat", "Показать в чате")
            } else {
                tr("lng_downloads_view_in_section", "Показать в загрузках")
            }
            .to_owned()
        } else if total > 0 {
            chats::files::progress(bytes, total)
        } else {
            crate::media::presentation::format_file_size(bytes)
        };
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{title} {info}"))
        });
        let over = response.hovered() || response.is_pointer_button_down_on();
        let p = ui.painter_at(bounds.intersect(rect));
        p.rect_filled(
            rect,
            0.,
            color(if response.is_pointer_button_down_on() {
                "windowBgRipple"
            } else {
                "windowBg"
            }),
        );
        p.hline(rect.x_range(), rect.top() + 0.5, (1., color("shadowFg")));
        let center = rect.left_center() + vec2(27., 0.);
        let shade = color("windowBgActive");
        if finished < 1. {
            let progress = if done {
                1.
            } else {
                (bytes as f32 / total.max(1) as f32).clamp(0.01, 1.)
            };
            let angle = -std::f32::consts::FRAC_PI_2;
            let sweep = std::f32::consts::TAU * progress;
            p.add(egui::Shape::line(
                (0..=50)
                    .map(|i| center + Vec2::angled(angle + sweep * i as f32 / 50.) * 15.)
                    .collect(),
                egui::Stroke::new(2., shade.gamma_multiply(1. - finished)),
            ));
        }
        let radius = 12. + 4. * finished;
        if let Some(texture) = thumb {
            let dim = texture.size_vec2();
            let uv = Rect::from_center_size(pos2(0.5, 0.5), Vec2::splat(dim.x.min(dim.y)) / dim);
            let r = Rect::from_center_size(center, Vec2::splat(2. * radius));
            p.add(
                egui::epaint::RectShape::filled(r, radius, Color32::WHITE)
                    .with_texture(texture.id(), uv),
            );
        } else {
            p.circle_filled(center, radius, shade);
            let icon = appearance::source_texture(ui, icon!("dialogs/dialogs_downloads"));
            paint_icon(
                &p,
                &icon,
                Rect::from_center_size(center, Vec2::splat(16. + 4. * finished)),
                color("windowFgActive"),
            );
        }
        let arrow = appearance::source_texture(ui, icon!("fast_to_original"));
        let right = rect.right() - 10. - arrow.size_vec2().x;
        paint_icon(
            &p,
            &arrow,
            Rect::from_center_size(
                pos2(right + arrow.size_vec2().x * 0.5, rect.center().y),
                arrow.size_vec2(),
            ),
            color(if over { "menuIconFgOver" } else { "menuIconFg" }),
        );
        let text = |value: &str, top: f32, font: FontId, fg: Color32| {
            let (line, _) = appearance::elided_text(
                ui,
                value,
                font.clone(),
                fg,
                (right - rect.left() - 57.).max(0.),
            );
            p.text(rect.min + vec2(57., top), Align2::LEFT_TOP, line, font, fg);
        };
        text(&title, 4., semibold(13.), color("windowBoldFg"));
        text(
            &info,
            23.,
            FontId::proportional(12.),
            color(if done {
                "windowActiveTextFg"
            } else {
                "windowSubTextFg"
            }),
        );
        if response.clicked() {
            clicked = true;
            if target {
                jump(app, first);
            } else {
                app.open_settings(SettingsPage::Downloads);
            }
            if done {
                state.clear(now);
            }
        }
    }
    app.storage_ui.history_files = Some(panel);
    (height, clicked)
}

#[cfg(all(test,windows))]
mod tests;

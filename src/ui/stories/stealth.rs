//! Confirmation for "View anonymously" on the expanded stories strip.
//! Only a verified Telegram interval is allowed to start this viewer.
use super::*;
use crate::{
    telegram::{clock::server_time, settings_security::labels::tr, stories::stealth::Mode},
    ui::{
        assets, ayu_settings,
        calls::join,
        channel_tools::resource,
        paint_icon, settings_store,
        theme::{color, semibold},
    },
};
use egui::{FontId, pos2, vec2};

#[derive(Default)]
pub(super) struct State {
    server: Option<((i64, u64), Mode)>,
    dialog: Option<Dialog>,
    require_active: bool,
}

struct Dialog {
    target: Target,
    requested: bool,
    error: Option<String>,
}

impl State {
    pub(super) fn visible(&self) -> bool {
        self.dialog.is_some()
    }
    pub(super) fn cancel(&mut self) {
        self.dialog = None;
        self.require_active = false;
    }
    fn mode(&self, app: &RAyugramApp) -> Mode {
        self.server
            .filter(|(key, _)| *key == (app.account.id, app.auth_generation))
            .map(|(_, m)| m)
            .unwrap_or_default()
    }
    pub(super) fn active(&self, app: &RAyugramApp) -> bool {
        self.mode(app).active_until > server_time()
    }
    pub(super) fn read_deadline(&self, app: &RAyugramApp) -> Option<i64> {
        self.require_active.then(|| self.mode(app).active_until)
    }
    pub(super) fn expired(&self, app: &RAyugramApp) -> bool {
        self.require_active && !self.active(app)
    }
}

fn remaining(left: i64) -> String {
    let n = left.max(0);
    if n >= 3600 {
        format!("{}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60)
    } else {
        format!("{}:{:02}", n / 60, n % 60)
    }
}

pub(super) fn begin(app: &mut RAyugramApp, peer: i64) {
    if is_open(app) {
        return;
    }
    let Some(id) = app
        .stories
        .iter()
        .find(|e| e.chat_id == peer && e.counts().unread > 0 && !e.counts().live)
        .and_then(|e| e.first_to_show())
    else {
        return;
    };
    let target = target(app, (peer, id));
    app.story_view.stealth.dialog = Some(Dialog {
        target,
        requested: false,
        error: None,
    });
    if app.story_view.stealth.active(app) {
        enter(app, true);
    }
}

fn enter(app: &mut RAyugramApp, already: bool) {
    let state = &mut app.story_view.stealth;
    let Some(d) = state.dialog.take() else { return };
    let t = d.target;
    let left = app.story_view.stealth.mode(app).active_until - server_time();
    if left <= 0
        || !t.matches(app.account.id, app.auth_generation)
        || !app
            .stories
            .iter()
            .any(|e| e.chat_id == t.peer && e.first_to_show() == Some(t.id) && !e.counts().live)
    {
        return;
    }
    let text = if already {
        let title = tr("lng_stealth_mode_already_title", "Вы в режиме инкогнито");
        let details = tr(
            "lng_stealth_mode_already_about",
            "Авторы историй не увидят Вас в списках зрителей ещё {left}.",
        )
        .replace("{left}", &remaining(left));
        format!("{title}\n{details}")
    } else {
        let title = tr(
            "lng_stealth_mode_enabled_tip_title",
            "Режим инкогнито включён",
        );
        let details = tr(
            "lng_stealth_mode_enabled_tip",
            "Ваши просмотры скрыты за последние 5 минут и на следующие 25 минут.",
        );
        format!("{title}\n{details}")
    };
    open(app, t.peer);
    if !app.story_view.queue.is_empty() {
        app.story_view.stealth.require_active = true;
        app.status_notice = Some((text.replace("**", ""), Instant::now()));
    }
}

pub(crate) fn received(app: &mut RAyugramApp, token: Option<u64>, result: Result<Mode, String>) {
    let now = server_time();
    let state = &mut app.story_view.stealth;
    if token.is_some_and(|key| {
        !state
            .dialog
            .as_ref()
            .is_some_and(|d| d.requested && d.target.token == key)
    }) {
        return;
    }
    if let Ok(mode) = result {
        state.server = Some(((app.account.id, app.auth_generation), mode));
    }
    let Some(d) = state.dialog.as_mut() else {
        return;
    };
    if result.as_ref().is_ok_and(|mode| mode.active_until > now) {
        enter(app, false);
    } else if token.is_some() {
        d.requested = false;
        d.error = Some(
            result
                .err()
                .unwrap_or_else(|| "Telegram не подтвердил включение режима инкогнито.".into()),
        );
    }
}

fn feature(
    ui: &egui::Ui,
    at: Pos2,
    key: &'static str,
    images: [&'static [u8]; 3],
    title: &str,
    about: &str,
) -> f32 {
    let icon = assets::load_adaptive_mask(ui.ctx(), key, images);
    paint_icon(
        ui.painter(),
        &icon,
        Rect::from_min_size(at + vec2(3., 7.), Vec2::splat(24.)),
        color("windowActiveTextFg"),
    );
    let mut y = at.y;
    for (line, font, ink) in [
        (title, semibold(13.), color("windowBoldFg")),
        (about, FontId::proportional(13.), color("windowSubTextFg")),
    ] {
        let text = ui.painter().layout(line.to_owned(), font, ink, 270.);
        let pos = pos2(at.x + 46., y);
        y += text.size().y + 2.;
        ui.painter().galley(pos, text, ink);
    }
    y - 2. + 6.
}

fn draw(ui: &mut egui::Ui, d: &Dialog, premium: bool, cooldown: i64) -> (bool, bool) {
    ui.set_width(364.);
    let min = ui.next_widget_position();
    let painter = ui.painter();
    let center = min + vec2(182., 64.);
    painter.circle_filled(center, 36., color("windowBgActive"));
    let logo = assets::load_adaptive_mask(
        ui.ctx(),
        "story-stealth-logo",
        resource!("stories/stealth_logo"),
    );
    paint_icon(
        painter,
        &logo,
        Rect::from_center_size(center, Vec2::splat(48.)),
        color("windowFgActive"),
    );
    let close = ayu_settings::header_button(
        ui,
        Rect::from_min_size(min + vec2(316., 0.), Vec2::splat(48.)),
        "Закрыть",
        "story-stealth-close",
        4.,
        Vec2::splat(32.),
        resource!("info/info_close"),
        false,
    )
    .clicked();
    let title = painter.text(
        min + vec2(182., 117.),
        Align2::CENTER_TOP,
        tr("lng_stealth_mode_title", "Режим инкогнито"),
        semibold(16.),
        color("boxTitleFg"),
    );
    let about = if premium {
        tr(
            "lng_stealth_mode_about",
            "Включите режим инкогнито, чтобы смотреть истории и не появляться в списках зрителей.",
        )
    } else {
        tr(
            "lng_stealth_mode_unlock_about",
            "С Telegram Premium можно смотреть истории и не появляться в списках зрителей.",
        )
    };
    let ink = color("windowSubTextFg");
    let mut job =
        egui::text::LayoutJob::simple(about.to_owned(), FontId::proportional(13.), ink, 316.);
    job.halign = egui::Align::Center;
    let message = painter.layout_job(job);
    let pos = pos2(center.x, title.bottom() + 5.);
    let mut bottom = pos.y + message.size().y + 15.;
    painter.galley(pos, message, ink);
    bottom = feature(
        ui,
        pos2(min.x + 24., bottom + 8.),
        "story-stealth-past",
        resource!("stories/stealth_5m"),
        tr("lng_stealth_mode_past_title", "Скрыть недавние просмотры"),
        tr(
            "lng_stealth_mode_past_about",
            "Скрыть мои просмотры за последние 5 минут.",
        ),
    );
    bottom = feature(
        ui,
        pos2(min.x + 24., bottom + 8.),
        "story-stealth-future",
        resource!("stories/stealth_25m"),
        tr("lng_stealth_mode_next_title", "Скрыть будущие просмотры"),
        tr(
            "lng_stealth_mode_next_about",
            "Скрыть мои просмотры на следующие 25 минут.",
        ),
    );
    if let Some(err) = &d.error {
        let ink = color("attentionButtonFg");
        let error = painter.layout(err.clone(), FontId::proportional(13.), ink, 316.);
        let pos = pos2(min.x + 24., bottom + 6.);
        bottom = pos.y + error.size().y;
        painter.galley(pos, error, ink);
    }
    let button = Rect::from_min_size(pos2(min.x + 10., bottom + 21.), vec2(344., 42.));
    ui.allocate_exact_size(vec2(364., button.bottom() + 10. - min.y), Sense::hover());
    let response = ui.interact(
        button,
        egui::Id::unique("story-stealth-action"),
        if d.requested {
            Sense::hover()
        } else {
            Sense::click()
        },
    );
    ui.painter().rect_filled(
        button,
        4.,
        color(if response.hovered() && !d.requested {
            "activeButtonBgOver"
        } else {
            "activeButtonBg"
        }),
    );
    let ink = color("activeButtonFg");
    if d.requested {
        egui::Spinner::new().size(20.).color(ink).paint_at(
            ui,
            Rect::from_center_size(button.center(), Vec2::splat(20.)),
        );
    } else {
        let label = if !premium {
            tr("lng_stealth_mode_unlock", "Открыть режим инкогнито").to_owned()
        } else if cooldown > 0 {
            ui.ctx().request_repaint_after(Duration::from_millis(250));
            tr("lng_stealth_mode_cooldown_in", "Доступно через {left}")
                .replace("{left}", &remaining(cooldown))
        } else {
            tr(
                "lng_stealth_mode_enable_and_open",
                "Включить и открыть историю",
            )
            .to_owned()
        };
        let label = ui.painter().text(
            button.center(),
            Align2::CENTER_CENTER,
            label,
            semibold(13.),
            if premium && cooldown > 0 {
                ink.gamma_multiply(0.5)
            } else {
                ink
            },
        );
        if !premium {
            let lock = assets::load_adaptive_mask(
                ui.ctx(),
                "story-stealth-lock",
                resource!("dialogs/dialogs_lock_on"),
            );
            paint_icon(
                ui.painter(),
                &lock,
                Rect::from_center_size(label.right_center() + vec2(13., 0.), Vec2::splat(24.)),
                ink,
            );
        }
    }
    let click = !d.requested
        && response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked();
    (close, click)
}

pub(super) fn show(root: &mut egui::Ui, app: &mut RAyugramApp) {
    let state = &app.story_view.stealth;
    let Some(d) = &state.dialog else { return };
    let t = d.target;
    if !t.matches(app.account.id, app.auth_generation)
        || !app
            .stories
            .iter()
            .any(|e| e.chat_id == t.peer && e.unread(t.id) && !e.counts().live)
    {
        close(app);
        return;
    }
    if state.active(app) {
        enter(app, true);
        return;
    }
    let premium = settings_store::is_premium(app);
    let left = state.mode(app).cooldown_until - server_time();
    let response = join::dialog(root, "story-stealth-premium")
        .frame(egui::Frame::new().fill(color("windowBg")).corner_radius(6.))
        .show(root.ctx(), |ui| draw(ui, d, premium, left));
    if response.should_close() || response.inner.0 {
        close(app);
    } else if response.inner.1 {
        if !premium {
            close(app);
            app.open_settings(crate::ui::SettingsPage::Premium);
            app.store_settings.stories_preview();
        } else if left > 0 {
            close(app);
            let msg = tr(
                "lng_stealth_mode_cooldown_tip",
                "Подождите, пока режим инкогнито снова станет доступен.",
            );
            app.status_notice = Some((msg.replace("**", ""), Instant::now()));
        } else if let Some(dialog) = &mut app.story_view.stealth.dialog {
            if app.worker.is_none() {
                dialog.error = Some("Нет соединения с Telegram.".into());
                return;
            }
            dialog.error = None;
            dialog.requested = true;
            app.send(Command::ActivateStoryStealth(t));
        }
    }
}

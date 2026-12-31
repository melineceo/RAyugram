//! Settings::Chatbots. The preview, current selection and server state are
//! deliberately distinct. Looking at a result must never connect that bot.
use super::{Query, RAyugramApp, Request, audience, header, load_or_retry, request, show_error};
use crate::{
    telegram::store_settings::{Audience, BusinessBot, Recipient},
    ui::{
        appearance::{self, divider_bar, no_icon_settings_row, paint_left_elided},
        calls::join,
        theme::{color, semibold},
        widgets,
    },
};
use eframe::egui::{self, Align2, FontId, Rect, Sense, Vec2, vec2};
use grammers_tl_types::types::BusinessBotRights;
use std::{
    sync::LazyLock,
    time::{Duration, Instant},
};
mod permissions;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub struct Draft {
    initialized: bool,
    search: String,
    changed: Option<Instant>,
    focus: bool,
    original: Option<BusinessBot>,
    selected: Option<Recipient>,
    audience: Audience,
    audience_ui: audience::Draft,
    rights: permissions::Rights,
    preview_id: Option<i64>,
    confirm_leave: Option<bool>,
    leaving: Option<bool>,
    accepted: bool,
    toast: Option<Instant>,
}

fn username(input: &str) -> Option<&str> {
    static LINK: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"^(?:https://)?(?:[a-zA-Z0-9.]+/)?([a-zA-Z0-9_.]+)").unwrap()
    });
    let text = input.trim();
    let name = if let Some(username) = text.strip_prefix('@') {
        username
    } else {
        LINK.captures(text)?.get(1)?.as_str()
    };
    (!name.is_empty()
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.')))
    .then_some(name)
}

impl Draft {
    fn load(&mut self, original: Option<&BusinessBot>) {
        self.initialized = true;
        self.focus = original.is_none();
        self.original = original.cloned();
        self.selected = original.map(|b| b.peer.clone());
        self.audience = original.map(|b| b.audience.clone()).unwrap_or_default();
        self.audience_ui = Default::default();
        self.rights = permissions::Rights::new(original.map(|b| &b.rights));
    }
    fn change(&self) -> Option<Request> {
        if !self.initialized {
            return None;
        }
        let Some(peer) = &self.selected else {
            return self.original.clone().map(|bot| Request::SaveBusinessBot {
                bot,
                disconnect: true,
            });
        };
        let rights = self.rights.value();
        let audience = &self.audience;
        if self.original.as_ref().is_some_and(|b| {
            b.peer.id == peer.id
                && b.rights == rights
                && b.audience.all_except == audience.all_except
                && b.audience.categories == audience.categories
                && b.audience.users == audience.users
                && (audience.all_except || b.audience.excluded == audience.excluded)
        }) {
            return None;
        }
        Some(Request::SaveBusinessBot {
            bot: BusinessBot {
                peer: peer.clone(),
                audience: audience.clone(),
                rights,
            },
            disconnect: false,
        })
    }

    // true means the parent should defer the navigation. Only the chosen bot
    // may be saved. Cancellation, empty search and an unchanged visit are reads.
    pub(super) fn before_close(&mut self, app: &mut RAyugramApp, close: bool) -> bool {
        if self.accepted {
            return false;
        }
        if self.leaving.is_some() || self.confirm_leave.is_some() {
            return true;
        }
        if self.selected.is_none() && self.preview_id.is_some() && username(&self.search).is_some()
        {
            self.confirm_leave = Some(close);
            return true;
        }
        self.save(app, close)
    }
    fn save(&mut self, app: &mut RAyugramApp, close: bool) -> bool {
        let Some(change) = self.change() else {
            return false;
        };
        if !self.audience.valid() {
            app.store_settings.error.insert(
                Query::SaveBusinessBot,
                "Выберите чаты, доступные боту".into(),
            );
            return true;
        }
        request(app, Query::SaveBusinessBot, change);
        self.leaving = Some(close);
        true
    }

    pub(super) fn overlay(&mut self, root: &mut egui::Ui, app: &mut RAyugramApp) -> Option<bool> {
        self.audience_ui
            .overlay(root, app, &mut self.audience, true);
        self.rights.warning(root, app);
        if let Some(close) = self.confirm_leave {
            let mut done = false;
            let mut cancel = false;
            let shown = join::dialog(root, "business-bot-leave").show(root.ctx(), |ui| {
                let width = (root.max_rect().width() - 24.).clamp(212., 320.);
                let label = "Вы не добавили бота для управления аккаунтом. Всё равно выйти?";
                let mut job = egui::text::LayoutJob::simple(
                    label.into(),
                    FontId::proportional(14.),
                    color("windowFg"),
                    width - 48.,
                );
                job.sections[0].format.line_height = Some(22.);
                let body = ui.fonts_mut(|f| f.layout_job(job));
                let r = ui
                    .allocate_exact_size(vec2(width, 110. + body.size().y), Sense::hover())
                    .0;
                join::heading(ui, r, "Бот не добавлен");
                ui.painter()
                    .galley(r.min + vec2(24., 48.), body, color("windowFg"));
                (done, cancel) = join::footer(ui, r, "Выйти", true);
            });
            if cancel || done || shown.should_close() {
                self.confirm_leave = None;
            }
            if done && !self.save(app, close) {
                self.accepted = true;
                return Some(close);
            }
        }
        if let Some(close) = self.leaving
            && !app
                .store_settings
                .pending
                .contains_key(&Query::SaveBusinessBot)
        {
            self.leaving = None;
            if !app
                .store_settings
                .error
                .contains_key(&Query::SaveBusinessBot)
            {
                self.accepted = true;
                return Some(close);
            }
        }
        if let Some(delay) = self
            .toast
            .and_then(|at| Duration::from_millis(2000).checked_sub(at.elapsed()))
            && let Some(peer) = &self.selected
        {
            let painter = root.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::unique("business-bot-added"),
            ));
            let text = format!("{} теперь управляет Вашим аккаунтом.", peer.title);
            let g = painter.layout(text, FontId::proportional(13.), egui::Color32::WHITE, 290.);
            let rect = Rect::from_center_size(root.max_rect().center(), g.size() + vec2(48., 18.));
            painter.rect_filled(rect, 8, egui::Color32::from_black_alpha(210));
            crate::ui::paint_icon(
                &painter,
                &crate::ui::controls::check_icon(root),
                Rect::from_center_size(rect.left_center() + vec2(18., 0.), Vec2::splat(15.)),
                egui::Color32::WHITE,
            );
            painter.galley(rect.min + vec2(34., 9.), g, egui::Color32::WHITE);
            root.ctx().request_repaint_after(delay);
        }
        None
    }
}

pub(super) fn show(ui: &mut egui::Ui, app: &mut RAyugramApp, draft: &mut Draft) {
    header::show(
        ui,
        &mut app.store_settings.business_header,
        header::Art::Bots,
        "Подключите бота, который будет\nотвечать на сообщения от Вашего имени.",
    );
    let Some(connected) = &app.store_settings.business_bots else {
        load_or_retry(ui, app, Query::BusinessBots, Request::BusinessBots);
        return;
    };
    if !draft.initialized {
        draft.load(connected.first());
    }
    let busy = app
        .store_settings
        .pending
        .contains_key(&Query::SaveBusinessBot);
    if busy {
        ui.vertical_centered(|ui| {
            ui.add_space(12.);
            ui.spinner();
            ui.add_space(12.);
        });
        return;
    }
    if connected.len() > 1 {
        let mut select = None;
        for bot in connected {
            if no_icon_settings_row(ui, &bot.peer.title, bot.peer.username.as_deref(), true)
                .clicked()
            {
                select = Some(bot);
            }
        }
        if let Some(bot) = select {
            draft.load(Some(bot));
        }
    }
    let preview = if let Some(peer) = &draft.selected {
        result(ui, app, peer, false);
        ui.add_space(9.);
        Some(peer.clone())
    } else {
        choose(ui, app, draft)
    };
    draft.preview_id = preview.as_ref().map(|p| p.id);
    about(
        ui,
        "Выберите бота, который будет автоматически обрабатывать Ваши чаты.",
    );
    audience::show(ui, app, &mut draft.audience_ui, &mut draft.audience, true);
    about(
        ui,
        "Выберите чаты или категории чатов, к которым бот будет иметь доступ.",
    );
    if let Some(peer) = preview {
        draft.rights.show(ui, &peer);
    } else {
        let (bottom, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.), Sense::hover());
        ui.painter().rect_filled(
            bottom,
            egui::CornerRadius {
                sw: 6,
                se: 6,
                ..Default::default()
            },
            color("boxDividerBg"),
        );
    }
    if draft.selected.is_some() {
        divider_bar(ui);
        ui.add_space(6.);
        let row = ui
            .allocate_response(vec2(ui.available_width(), 40.), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if row.hovered() {
            ui.painter()
                .rect_filled(row.rect, 0., color("windowBgOver"));
        }
        let icon = crate::ui::assets::load_adaptive_mask(
            ui.ctx(),
            "business-bot-delete",
            crate::ui::channel_tools::resource!("info/info_delete"),
        );
        crate::ui::paint_icon(
            ui.painter(),
            &icon,
            Rect::from_center_size(row.rect.left_center() + vec2(32., 0.), Vec2::splat(32.)),
            color("attentionButtonFg"),
        );
        ui.painter().text(
            row.rect.left_center() + vec2(60., 0.),
            Align2::LEFT_CENTER,
            "Удалить бота",
            FontId::proportional(14.),
            color("attentionButtonFg"),
        );
        if row.clicked() {
            draft.selected = None;
            draft.search.clear();
            draft.preview_id = None;
            draft.focus = true;
            draft.audience = Default::default();
            draft.audience_ui = Default::default();
            draft.rights = Default::default();
            draft.toast = None;
        }
    }
    show_error(ui, app, Query::SaveBusinessBot);
}

fn about(ui: &mut egui::Ui, text: &str) {
    let w = ui.available_width();
    let mut job = egui::text::LayoutJob::simple(
        text.into(),
        FontId::proportional(13.),
        color("windowSubTextFg"),
        w - 44.,
    );
    job.sections[0].format.line_height = Some(18.);
    let g = ui.fonts_mut(|f| f.layout_job(job));
    let r = ui
        .allocate_exact_size(vec2(w, g.size().y + 19.), Sense::hover())
        .0;
    appearance::paint_divider(ui, r);
    ui.painter()
        .galley(r.min + vec2(22., 8.), g, color("windowSubTextFg"));
}

fn choose(ui: &mut egui::Ui, app: &mut RAyugramApp, draft: &mut Draft) -> Option<Recipient> {
    let previous = draft.search.clone();
    let rect = ui
        .allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover())
        .0;
    let response = ui.place(
        rect.shrink2(vec2(22., 0.)),
        egui::TextEdit::singleline(&mut draft.search)
            .frame(egui::Frame::NONE)
            .align(Align2::LEFT_CENTER)
            .margin(0.)
            .desired_width(f32::INFINITY)
            .hint_text(egui::RichText::new("Ссылка или @имя бота").color(color("placeholderFg")))
            .font(FontId::proportional(13.))
            .char_limit(128),
    );
    if std::mem::take(&mut draft.focus) {
        response.request_focus();
    }
    appearance::input_menu::show(&response, &mut draft.search, 128);
    let query = Query::FindBusinessBot;
    if draft.search != previous {
        draft.changed = (draft
            .search
            .encode_utf16()
            .count()
            .abs_diff(previous.encode_utf16().count())
            == 1)
            .then(Instant::now);
        if username(&previous) != username(&draft.search) {
            // Unlink the token immediately. Late errors are as stale as late hits.
            app.store_settings.pending.remove(&query);
            app.store_settings.error.remove(&query);
            draft.rights = Default::default();
        }
    }
    let search = username(&draft.search)?;
    if let Some((_, peers, unsupported)) = app
        .store_settings
        .business_bot_search
        .as_ref()
        .filter(|(loaded, _, _)| loaded == search)
    {
        if peers.is_empty() {
            let r = ui
                .allocate_exact_size(vec2(ui.available_width(), 56.), Sense::hover())
                .0;
            let label = if *unsupported {
                "Этот бот пока не поддерживает режим секретаря."
            } else {
                "Бот не найден"
            };
            let g = ui.painter().layout(
                label.into(),
                FontId::proportional(13.),
                color("windowSubTextFg"),
                r.width() - 32.,
            );
            ui.painter()
                .galley(r.center() - 0.5 * g.size(), g, color("windowSubTextFg"));
        }
        for peer in peers {
            if result(ui, app, peer, true) {
                draft.selected = Some(peer.clone());
                draft.toast = Some(Instant::now());
            }
        }
        ui.add_space(9.);
        return draft.selected.clone().or_else(|| peers.first().cloned());
    }
    let delay = draft.changed.map_or(Duration::ZERO, |t| {
        Duration::from_millis(400).saturating_sub(t.elapsed())
    });
    if delay.is_zero() {
        if app.store_settings.error.contains_key(&query) {
            load_or_retry(ui, app, query, Request::FindBusinessBot(search.to_owned()));
        } else {
            request(app, query, Request::FindBusinessBot(search.to_owned()));
        }
    } else {
        ui.ctx().request_repaint_after(delay);
    }
    None
}

fn result(ui: &mut egui::Ui, app: &RAyugramApp, peer: &Recipient, add: bool) -> bool {
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::hover());
    if !ui.is_rect_visible(r) {
        return false;
    }
    if hit.hovered() {
        ui.painter().rect_filled(r, 0., color("windowBgOver"));
    }
    app.request_avatar(peer.id);
    widgets::avatar(
        ui,
        Rect::from_center_size(r.left_center() + vec2(37., 0.), Vec2::splat(42.)),
        app.avatar_for(peer.id),
        &peer.title,
        peer.id,
    );
    let mut right = r.right() - 14.;
    let mut clicked = false;
    if add {
        let font = semibold(13.);
        let label = ui
            .painter()
            .layout_no_wrap("Добавить".into(), font, egui::Color32::WHITE);
        let rect = Rect::from_center_size(
            r.right_center() - vec2(22. + label.size().x / 2., 0.),
            vec2(label.size().x + 16., 26.),
        );
        let button = ui
            .interact(rect, ui.scope_id().with(("add", peer.id)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(
            rect,
            13.,
            color(if button.hovered() {
                "activeButtonBgOver"
            } else {
                "activeButtonBg"
            }),
        );
        ui.painter().galley(
            rect.center() - label.size() * 0.5,
            label,
            egui::Color32::WHITE,
        );
        clicked = button.clicked();
        right = rect.left() - 8.;
    }
    paint_left_elided(
        ui,
        r.translate(vec2(0., -10.)),
        &peer.title,
        semibold(13.),
        color("windowFg"),
        r.left() + 74.,
        right,
    );
    if let Some(user) = peer.username.as_deref() {
        paint_left_elided(
            ui,
            r.translate(vec2(0., 11.)),
            &format!("@{user}"),
            FontId::proportional(13.),
            color("windowSubTextFg"),
            r.left() + 74.,
            right,
        );
    }
    clicked
}

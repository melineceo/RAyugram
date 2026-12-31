//! choose_send_as.cpp and defaultChooseSendAs in chat_helpers.style.
use super::{Access, App, Row, access, api, selected};
use crate::{
    telegram::settings_security::labels::{counted, tr},
    ui::{
        appearance, assets, ayu_settings,
        calls::join,
        channel_settings, paint_icon, power, profile_badges, scroll,
        theme::{color, semibold},
        widgets,
    },
};
use eframe::egui::{self, Align2, CursorIcon, FontId, Rect, Sense, Vec2, pos2, vec2};
use std::time::Instant;

pub(super) enum Decision {
    Keep,
    Close,
    Premium,
    Choose(i64),
}

fn title() -> &'static str {
    tr("lng_send_as_title", "Написать от имени…")
}

fn name<'a>(app: &'a App, row: &'a Row) -> &'a str {
    app.display_text(if row.author.id() == app.account.id {
        &app.account.name
    } else {
        &row.title
    })
}

fn picture(ui: &mut egui::Ui, app: &App, row: &Row, rect: Rect) {
    let id = row.author.id();
    if !app.ayu.streamer_mode {
        app.request_avatar(id);
        widgets::avatar(ui, rect, app.avatar_for(id), name(app, row), id);
    } else {
        ui.painter()
            .circle_filled(rect.center(), rect.width() / 2., color("windowSubTextFg"));
    }
}

pub(crate) fn button(ui: &mut egui::Ui, app: &mut App, chat: i64, rect: Rect) {
    let Some(row) = selected(app, chat) else {
        return;
    };
    let response = ui
        .interact(rect, ui.scope_id().with(("send-as", chat)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), title()));
    picture(
        ui,
        app,
        row,
        Rect::from_center_size(rect.center(), Vec2::splat(28.)),
    );
    if response.clicked() {
        app.channel_tools.send_as.chooser = access(app, chat).map(|pair| pair.0);
    }
}

fn status(app: &App, row: &Row) -> String {
    if app.ayu.streamer_mode {
        return "…".into();
    }
    match row.kind {
        api::Kind::Personal => tr("lng_group_call_join_as_personal", "личный аккаунт").into(),
        api::Kind::Anonymous => tr("lng_send_as_anonymous_admin", "анонимный администратор").into(),
        api::Kind::Channel(count) => {
            let n = count.or_else(|| {
                app.chats
                    .iter()
                    .chain(&app.archived_chats)
                    .find(|c| c.id == row.author.id())
                    .and_then(|c| c.members_count)
            });
            n.map_or_else(
                || tr("lng_channel_status", "канал").to_owned(),
                |n| {
                    counted(
                        "lng_chat_status_subscribers",
                        n.max(0) as usize,
                        [
                            "{count} подписчик",
                            "{count} подписчика",
                            "{count} подписчиков",
                        ],
                    )
                },
            )
        }
    }
}

fn label(ui: &egui::Ui, app: &App, row: &Row, bounds: Rect, checked: bool) {
    let own = row.author.id() == app.account.id && !app.ayu.streamer_mode;
    let locked = row.premium_required && !app.account.premium;
    let status = own.then(|| ayu_settings::profile_status(app)).flatten();
    let star = own && app.account.premium && !app.ayu.hide_premium_statuses;
    let badge = own.then(|| profile_badges::current(app)).flatten();
    let width = if locked {
        18.
    } else {
        22. * (usize::from(star || status.is_some()) + usize::from(badge.is_some())) as f32
    };
    let pos = bounds.min + vec2(73., 18.);
    let fg = color(if checked { "lightButtonFg" } else { "windowFg" });
    let (text, w) = appearance::elided_text(
        ui,
        name(app, row),
        semibold(13.),
        fg,
        bounds.right() - pos.x - width - 14.,
    );
    ui.painter()
        .text(pos, Align2::LEFT_CENTER, text, semibold(13.), fg);
    let mut center = pos + vec2(w + 12., 0.);
    let tint = color("dialogsVerifiedIconBg");
    if locked {
        let icon = assets::load_adaptive_mask(
            ui.ctx(),
            "author-premium-lock",
            super::super::resource!("emoji/premium_lock"),
        );
        paint_icon(
            ui.painter(),
            &icon,
            Rect::from_center_size(center, Vec2::splat(18.)),
            color("windowSubTextFg"),
        );
        return;
    }
    if let Some(document) = status {
        app.emoji_panel.media.paint_inline_preview(
            ui,
            document,
            Rect::from_center_size(center, Vec2::splat(20.)),
            power::effective(ui.ctx()).emoji_status,
            tint,
        );
        center.x += 22.;
    } else if star {
        let star = assets::load_adaptive_mask(
            ui.ctx(),
            "drawer-premium",
            super::super::resource!("dialogs/dialogs_premium"),
        );
        paint_icon(
            ui.painter(),
            &star,
            Rect::from_center_size(center, vec2(18., 16.)),
            tint,
        );
        center.x += 22.;
    }
    if let Some(badge) = badge {
        profile_badges::draw(
            ui,
            app,
            &badge,
            Rect::from_center_size(center, Vec2::splat(18.)),
            tint,
        );
    }
}

fn item(ui: &mut egui::Ui, app: &App, row: &Row, bounds: Rect, checked: bool, busy: bool) -> bool {
    if !ui.is_rect_visible(bounds) {
        return false;
    }
    let id = row.author.id();
    let response = ui.interact(
        bounds,
        ui.scope_id().with(("send-as-peer", id)),
        if busy { Sense::hover() } else { Sense::click() },
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, !busy, checked, name(app, row))
    });
    if !busy && response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        ui.painter().rect_filled(bounds, 0., color("windowBgOver"));
    }
    let center = bounds.left_center() + vec2(43., 0.);
    if checked {
        ui.painter()
            .circle_stroke(center, 19., (2., color("activeButtonBg")));
    }
    picture(
        ui,
        app,
        row,
        Rect::from_center_size(center, Vec2::splat(if checked { 30. } else { 38. })),
    );
    label(ui, app, row, bounds, checked);
    let fg = color("windowSubTextFg");
    let font = FontId::proportional(13.);
    let (text, _) = appearance::elided_text(
        ui,
        &status(app, row),
        font.clone(),
        fg,
        bounds.width() - 87.,
    );
    ui.painter().text(
        bounds.min + vec2(73., 37.),
        Align2::LEFT_CENTER,
        text,
        font,
        fg,
    );
    !busy && !checked && response.clicked()
}

fn premium_notice(ui: &egui::Ui, bounds: Rect, until: Instant) -> bool {
    let Some(left) = until.checked_duration_since(Instant::now()) else {
        return false;
    };
    ui.ctx().request_repaint_after(left);
    let link = tr("lng_send_as_premium_required_link", "Telegram Premium");
    let message = tr(
        "lng_send_as_premium_required",
        "Оформите {link}, чтобы оставлять комментарии от имени своих каналов в группах.",
    );
    let (before, after) = message.split_once("{link}").unwrap_or((message, ""));
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = bounds.width() - 56.;
    for (part, font, fg) in [
        (before, FontId::proportional(13.), "toastFg"),
        (link, semibold(13.), "mediaviewTextLinkFg"),
        (after, FontId::proportional(13.), "toastFg"),
    ] {
        job.append(
            part,
            0.,
            egui::TextFormat {
                font_id: font,
                color: color(fg),
                line_height: Some(18.),
                ..Default::default()
            },
        );
    }
    let run = ui.painter().layout_job(job);
    let toast = Rect::from_center_size(bounds.center(), run.size() + vec2(26., 20.));
    ui.painter().rect_filled(toast, 8., color("toastBg"));
    ui.painter()
        .galley(toast.min + vec2(13., 10.), run, color("toastFg"));
    ui.interact(toast, ui.scope_id().with("premium-author"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .clicked()
}

pub(super) fn show(root: &egui::Ui, app: &App, key: Access) -> Decision {
    let chat = key.room.chat;
    let state = &app.channel_tools.send_as;
    let Some(list) = state.lists.get(&chat) else {
        return Decision::Close;
    };
    let Some(current) = selected(app, chat) else {
        return Decision::Close;
    };
    let busy = list.pending.is_some_and(|(_, chosen)| chosen.is_some());
    let mut result = Decision::Keep;
    let available = crate::ui::window::body_rect(root);
    let modal = join::dialog(root, "message-send-as").show(root.ctx(), |ui| {
        let width = 330f32.min(available.width() - 12.).max(220.);
        let about = tr(
            "lng_group_call_join_as_about",
            "Выберите, хотите ли Вы участвовать от своего имени или от имени канала.",
        );
        let mut job = egui::text::LayoutJob::simple(
            about.into(),
            FontId::proportional(13.),
            color("windowFg"),
            width - 48.,
        );
        job.sections[0].format.line_height = Some(18.);
        let about = ui.painter().layout_job(job);
        let top = 58. + about.size().y.max(36.);
        let height = (56. * list.rows.len() as f32).min((available.height() - top - 88.).max(56.));
        let (rect, _) = ui.allocate_exact_size(vec2(width, top + height + 64.), Sense::hover());
        join::heading(ui, rect, title());
        ui.painter()
            .galley(rect.min + vec2(24., 48.), about, color("windowFg"));
        let rows = Rect::from_min_size(rect.min + vec2(0., top), vec2(width, height));
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rows));
        inner.spacing_mut().item_spacing = Vec2::ZERO;
        scroll::vertical(&mut inner, ("send-as", key.room), false)
            .max_height(height)
            .show(&mut inner, |ui| {
                for row in &list.rows {
                    let (r, _) = ui.allocate_exact_size(vec2(width, 56.), Sense::hover());
                    if item(ui, app, row, r, current.author == row.author, busy) {
                        result = Decision::Choose(row.author.id());
                    }
                }
            });
        let bar = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 54.), rect.max);
        if channel_settings::modal_footer_button(
            ui,
            bar,
            rect.right() - 10.,
            tr("lng_box_done", "Готово"),
            !busy,
        )
        .0
        {
            result = Decision::Close;
        }
        if !busy
            && let Some(until) = state.premium_until
            && premium_notice(ui, rect, until)
        {
            result = Decision::Premium;
        }
    });
    if !busy && modal.should_close() {
        Decision::Close
    } else {
        result
    }
}

use eframe::egui::{self, Align2, FontId, Rect, Sense, Vec2, vec2};

use super::super::{
    appearance::{divider_bar, divider_text, no_icon_settings_row, subsection_title},
    theme::{color, semibold},
};
use super::artwork::{Cover, StarFill, draw_cover, draw_source_star, masks};
use super::{Flow, Query, RAyugramApp, Request, balance, load_or_retry, request, show_error};
use crate::telegram::store_settings::{Subscription, Transaction};

mod star_actions;

pub(in crate::ui) fn begin_reaction_topup(app:&mut RAyugramApp,amount:i64,available:i64)->bool {
    let store=&app.store_settings;
    if store.bot_invoice.source.is_some() || store.stars_actions.has_modal()
        || store.pending.contains_key(&Query::SubmitStarsPayment)
        || store.pending.contains_key(&Query::StarsPayment){
        return false;
    }
    star_actions::open_topup(app);
    app.store_settings.required_stars=Some(amount);
    app.store_settings.balance=Some(available.to_string());
    true
}

pub(in crate::ui) fn show_reaction_topup(root:&egui::Ui,app:&mut RAyugramApp)->bool {
    star_actions::show_modal(root,app);
    let keep=app.store_settings.stars_actions.has_modal();
    if !keep {app.store_settings.required_stars=None;}
    keep
}
mod bot;
mod receipt;
pub(in crate::ui) use receipt::prize_table;
pub(in crate::ui) fn prize_value(ui:&mut egui::Ui, amount: &str) {
    credit_line(ui, amount, color("boxTextFgGood"), false);
}
pub(in crate::ui) fn receipt_ok(ui: &mut egui::Ui) -> bool {
    blue_button_sized(ui, crate::telegram::settings_security::labels::tr("lng_box_ok", "ОК"), ui.available_width()-44., 42., false, true).clicked()
}
pub(in crate::ui) use receipt::terms as credits_terms;
pub(in crate::ui) use bot::{open_invoice, show_invoice};
#[cfg(windows)]
pub(in crate::ui) use bot::{invoice_viewport,open_mini_invoice};
pub(super) use bot::BotInvoice;
pub(in crate::ui) use star_actions::topup;
pub(in crate::ui) use star_actions::{open_channel_programs, program_cover, program_duration, program_row, program_list, program_dialog};
pub(super) use star_actions::{Actions, close, go_back, title, uses_cover};

pub fn stars(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    if star_actions::subpage(ui, app) {
        return;
    }
    balance(app);
    draw_cover(
        ui,
        Cover::Stars,
        "Звёзды Telegram",
        "Звёзды Telegram нужны для оплаты контента и услуг в мини-приложениях.",
        &[],
        app.store_settings.stars_actions.has_modal()
            || app.store_settings.open_subscription.is_some()
            || app.store_settings.transaction.is_some(),
    );
    let available = app.store_settings.bot_invoice.source.is_none();
    ui.vertical_centered(|ui| {
        if blue_button(ui, "Пополнить баланс", 240., true, available).clicked() {
            star_actions::open_topup(app);
        }
        ui.add_space(10.);
        if let Some(balance) = &app.store_settings.balance {
            let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 23.), Sense::hover());
            let font = FontId::proportional(12.);
            let text =
                ui.painter()
                    .layout_no_wrap("Ваш баланс:".into(), font.clone(), color("windowFg"));
            let amount = ui
                .painter()
                .layout_no_wrap(balance.clone(), font, color("windowBoldFg"));
            let left = line.center().x - (text.size().x + amount.size().x + 24.) / 2.;
            ui.painter().galley(
                egui::pos2(left, line.center().y - text.size().y / 2.),
                text.clone(),
                color("windowFg"),
            );
            amount_at(
                ui,
                egui::pos2(left + text.size().x + 4., line.center().y),
                amount,
                true,
            );
        } else {
            ui.allocate_ui(vec2(24., 23.), |ui| {
                ui.spinner();
            });
        }
        ui.add_space(12.);
    });
    divider_bar(ui);
    ui.add_space(4.);
    for (action, title, icon) in [
        (
            star_actions::Action::Revenue,
            "Открыть статистику",
            masks!("menu/stats"),
        ),
        (
            star_actions::Action::Gift,
            "Подарить звёзды друзьям",
            masks!("settings/gift"),
        ),
        (
            star_actions::Action::Programs,
            "Заработать звёзды с мини-приложениями",
            masks!("settings/earn"),
        ),
    ] {
        let enabled = available || !matches!(action, star_actions::Action::Gift);
        let row = ui.add_enabled_ui(enabled, |ui| row_response(ui, 36.)).inner;
        let icon = super::super::assets::load_adaptive_mask(ui.ctx(), title, icon);
        super::super::paint_icon(
            ui.painter(),
            &icon,
            Rect::from_center_size(row.rect.left_center() + vec2(32., 0.), Vec2::splat(24.)),
            color("windowBoldFg"),
        );
        ui.painter().text(
            row.rect.left_center() + vec2(62., 0.),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(14.),
            color("windowFg"),
        );
        if row.clicked() {
            star_actions::activate(app, action);
        }
    }
    ui.add_space(4.);
    subscriptions(ui, app);
    history(ui, app);
    if let Some(subscription) = app.store_settings.open_subscription.clone() {
        subscription_details(ui, app, &subscription);
    }
    if let Some(transaction) = app.store_settings.transaction.clone() {
        transaction_details(ui, app, &transaction);
    }
    if available {
        star_actions::show_modal(ui, app);
    }
}

fn paint_credit(ui: &egui::Ui, at: egui::Pos2) {
    draw_source_star(
        ui,
        Rect::from_center_size(at, Vec2::splat(15.)),
        "credits-amount",
        StarFill::Credits,
    );
}

fn amount_at(
    ui: &egui::Ui,
    at: egui::Pos2,
    amount: std::sync::Arc<egui::Galley>,
    star_first: bool,
) {
    let text_origin = if star_first { at + vec2(20., 0.) } else { at };
    let star_x = if star_first {
        at.x + 7.5
    } else {
        at.x + amount.size().x + 10.
    };
    let text_ink = amount
        .job
        .sections
        .first()
        .map_or(color("windowFg"), |section| section.format.color);
    let top = text_origin - vec2(0., amount.size().y * 0.5);
    ui.painter().galley(top, amount, text_ink);
    paint_credit(ui, egui::pos2(star_x, at.y));
}

fn blue_button(
    ui: &mut egui::Ui,
    title: &str,
    width: f32,
    plus: bool,
    enabled: bool,
) -> egui::Response {
    blue_button_sized(ui, title, width, 40., plus, enabled)
}

fn blue_button_sized(
    ui: &mut egui::Ui,
    title: &str,
    width: f32,
    height: f32,
    plus: bool,
    enabled: bool,
) -> egui::Response {
    let response = ui
        .add_enabled_ui(enabled, |ui| {
            ui.allocate_response(vec2(width.min(ui.available_width()), height), Sense::click())
        })
        .inner;
    let rect = response.rect;
    let painter = ui.painter();
    let background = if !enabled {
        color("activeButtonBg").gamma_multiply(0.58)
    } else if response.is_pointer_button_down_on() {
        color("activeButtonBgRipple")
    } else if response.hovered() || response.has_focus() {
        color("activeButtonBgOver")
    } else {
        color("activeButtonBg")
    };
    painter.rect_filled(rect, 4, background);
    let fg = if enabled {
        color("activeButtonFg")
    } else {
        color("windowSubTextFg")
    };
    let font = semibold(13.);
    let galley = painter.layout_no_wrap(title.to_owned(), font, fg);
    let origin = rect.center() - galley.size() / 2. + vec2(if plus { 12. } else { 0. }, 0.);
    if plus {
        let center = egui::pos2(origin.x - 17., rect.center().y);
        painter.circle_filled(center, 8., fg);
        let stroke = egui::Stroke::new(1.4, color("activeButtonBg"));
        painter.line_segment([center - vec2(4., 0.), center + vec2(4., 0.)], stroke);
        painter.line_segment([center - vec2(0., 4.), center + vec2(0., 4.)], stroke);
    }
    painter.galley(origin, galley, fg);
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

fn row_response(ui: &mut egui::Ui, height: f32) -> egui::Response {
    let row = ui.allocate_response(vec2(ui.available_width(), height), Sense::click());
    if ui.is_rect_visible(row.rect) && (row.hovered() || row.has_focus()) {
        let ink = if row.is_pointer_button_down_on() {
            "windowBgRipple"
        } else {
            "windowBgOver"
        };
        ui.painter().rect_filled(row.rect, 0, color(ink));
    }
    row.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn subscriptions(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    let Some(subscriptions) = &app.store_settings.subscriptions else {
        load_or_retry(
            ui,
            app,
            Query::Subscriptions,
            Request::Subscriptions {
                offset: String::new(),
            },
        );
        return;
    };
    if !subscriptions.rows.is_empty() {
        divider_bar(ui);
        ui.add_space(6.);
        subsection_title(ui, "Мои подписки");
    }
    let now = chrono::Utc::now().timestamp();
    for subscription in &subscriptions.rows {
        let expired = i64::from(subscription.until) <= now;
        let status = if expired {
            "истекла"
        } else if subscription.bot_canceled || subscription.canceled {
            "отменена"
        } else {
            "действует до"
        };
        let date = format!("{status} {}", date_text(subscription.until, true));
        let value = if expired || subscription.canceled || subscription.bot_canceled {
            LedgerValue::Status(status)
        } else if subscription.missing_balance {
            LedgerValue::Status("недостаточно звёзд")
        } else {
            LedgerValue::Amount(subscription.amount.to_string(), color("windowSubTextFg"))
        };
        if ledger_row(
            ui,
            app,
            Some(subscription.peer),
            None,
            None,
            &subscription.title,
            &subscription.product,
            &date,
            value,
        )
        .clicked()
        {
            app.store_settings.open_subscription = Some(subscription.clone());
        }
    }
    if let Some(offset) = subscriptions.next.clone()
        && more(ui, app, Query::Subscriptions)
    {
        request(app, Query::Subscriptions, Request::Subscriptions { offset });
    }
    show_error(ui, app, Query::Subscriptions);
}

enum LedgerValue<'a> {
    Status(&'a str),
    Amount(String, egui::Color32),
}

pub(in crate::ui) fn revenue_row(ui:&mut egui::Ui,app:&mut RAyugramApp,tx:&Transaction,actor:Option<&crate::model::Chat>)->egui::Response {
    let cover = tx.cover.as_ref().and_then(|_| receipt::texture(ui, app, tx));
    let tint=color(if tx.outgoing {"attentionButtonFg"} else {"boxTextFgGood"});
    let response=ledger_row(ui, app, tx.peer, actor, cover.as_ref(), &tx.title, &tx.description, &date_text(tx.date,false),LedgerValue::Amount(tx.amount.clone(),tint));
    if ui.is_rect_visible(response.rect) && cover.is_none()
        && matches!(tx.cover, Some(crate::telegram::store_settings::ReceiptCover::Thumbnail(_))) {
        receipt::load(app,tx);
    }
    response
}

fn ledger_row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    peer: Option<i64>,
    actor: Option<&crate::model::Chat>,
    cover: Option<&egui::TextureHandle>,
    title: &str,
    subtitle: &str,
    date: &str,
    value: LedgerValue<'_>,
) -> egui::Response {
    let row = row_response(ui, 72.);
    let rect = row.rect;
    if !ui.is_rect_visible(rect) {
        return row;
    }
    let avatar_rect = Rect::from_center_size(rect.left_center() + vec2(39., -1.), Vec2::splat(42.));
    if let Some(texture) = cover {
        receipt::paint(ui, texture, avatar_rect);
    } else if let Some(chat) = actor {
        crate::ui::widgets::chat_avatar(ui, app, avatar_rect, chat);
    } else if let Some(id) = peer {
        app.request_avatar(id);
        super::super::widgets::avatar(ui, avatar_rect, app.avatar_for(id), title, id);
    } else {
        ui.painter()
            .circle_filled(avatar_rect.center(), 21., color("windowBgActive"));
        draw_source_star(
            ui,
            Rect::from_center_size(avatar_rect.center(), Vec2::splat(22.)),
            "credits-service-avatar",
            StarFill::White,
        );
    }

    let font = FontId::proportional(13.);
    let right = rect.right() - 25.;
    let right_width = match value {
        LedgerValue::Amount(amount, ink) => {
            let amount = ui.painter().layout_no_wrap(amount, font.clone(), ink);
            let width = amount.size().x + 18.;
            amount_at(
                ui,
                egui::pos2(right - width, rect.center().y - 2.),
                amount,
                false,
            );
            width
        }
        LedgerValue::Status(status) => ui
            .painter()
            .text(
                egui::pos2(right + 2., rect.center().y + 7.),
                Align2::RIGHT_CENTER,
                status,
                font.clone(),
                color("attentionButtonFg"),
            )
            .width(),
    };
    let x = rect.left() + 70.;
    let width = (right - right_width - x - 8.).max(32.);
    let y = rect.top() + if subtitle.is_empty() { 13. } else { 9. };
    ledger_line(
        ui,
        x,
        y,
        width,
        app.display_text(title),
        semibold(13.),
        color("windowBoldFg"),
    );
    if !subtitle.is_empty() {
        ledger_line(
            ui,
            x,
            y + 20.,
            width,
            app.display_text(subtitle),
            font.clone(),
            color("windowFg"),
        );
    }
    ledger_line(
        ui,
        x,
        y + if subtitle.is_empty() { 20. } else { 40. },
        width,
        date,
        font,
        color("windowSubTextFg"),
    );
    row
}

fn ledger_line(
    ui: &egui::Ui,
    x: f32,
    y: f32,
    width: f32,
    text: &str,
    font: FontId,
    ink: egui::Color32,
) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, ink);
    job.wrap.max_width = width;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    ui.painter()
        .galley(egui::pos2(x, y), ui.painter().layout_job(job), ink);
}

pub(super) fn person_row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    id: i64,
    title: &str,
    subtitle: &str,
    value: Option<&str>,
    subtitle_color: egui::Color32,
) -> egui::Response {
    let response = row_response(ui, 56.);
    let rect = response.rect;
    if ui.is_rect_visible(rect) {
        app.request_avatar(id);
        let avatar = Rect::from_center_size(rect.left_center() + vec2(34., 0.), Vec2::splat(40.));
        super::super::widgets::avatar(ui, avatar, app.avatar_for(id), title, id);
        let width = (rect.width() - if value.is_some() { 152. } else { 95. }).max(50.);
        ledger_line(
            ui,
            rect.left() + 67.,
            rect.top() + 9.,
            width,
            app.display_text(title),
            semibold(14.),
            color("windowBoldFg"),
        );
        ledger_line(
            ui,
            rect.left() + 67.,
            rect.top() + 29.,
            width,
            app.display_text(subtitle),
            FontId::proportional(13.),
            subtitle_color,
        );
        if let Some(value) = value {
            ui.painter().text(
                rect.right_center() - vec2(20., 0.),
                Align2::RIGHT_CENTER,
                value,
                semibold(13.),
                color("windowSubTextFg"),
            );
        }
    }
    response
}

fn history(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    let filter = app.store_settings.filter;
    divider_bar(ui);
    let (tabs, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
    let mut x = tabs.left() + 16.;
    let mut wanted = filter;
    for (label, flow) in [
        ("Все операции", Flow::All),
        ("Зачисления", Flow::In),
        ("Списания", Flow::Out),
    ] {
        let ink = color(if flow == filter {
            "windowActiveTextFg"
        } else {
            "windowSubTextFg"
        });
        let text = ui
            .painter()
            .layout_no_wrap(label.into(), semibold(13.), ink);
        let slot = Rect::from_min_size(
            egui::pos2(x, tabs.top()),
            vec2(text.size().x + 8., tabs.height()),
        );
        let response = ui
            .interact(slot, ui.scope_id().with(label), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.hovered() {
            ui.painter().rect_filled(slot, 0, color("windowBgOver"));
        }
        let position = slot.center() - text.size() / 2.;
        ui.painter().galley(position, text, ink);
        if flow == filter {
            ui.painter().rect_filled(
                Rect::from_min_size(slot.left_bottom() - vec2(0., 2.), vec2(slot.width(), 2.)),
                1,
                color("windowBgActive"),
            );
        }
        if response.clicked() {
            wanted = flow;
        }
        x = slot.right() + 5.;
    }
    ui.painter().hline(
        tabs.x_range(),
        tabs.bottom(),
        egui::Stroke::new(1., color("shadowFg")),
    );
    if wanted != filter {
        app.store_settings.filter = wanted;
        app.store_settings.history = None;
        app.store_settings.pending.remove(&Query::History);
        app.store_settings.error.remove(&Query::History);
    }
    let Some(history) = &app.store_settings.history else {
        load_or_retry(
            ui,
            app,
            Query::History,
            Request::History {
                offset: String::new(),
                filter: wanted,
            },
        );
        return;
    };
    let mut missing = Vec::new();
    for (index, row) in history.rows.iter().enumerate() {
        let tint = if row.outgoing {
            color("attentionButtonFg")
        } else {
            color("boxTextFgGood")
        };
        let cover = row.cover.as_ref().and_then(|_| receipt::texture(ui, app, row));
        let response = ledger_row(
            ui,
            app,
            row.peer,
            None,
            cover.as_ref(),
            &row.title,
            &row.description,
            &date_text(row.date, false),
            LedgerValue::Amount(row.amount.clone(), tint),
        );
        // Prefetch only Telegram thumbnails on screen. External artwork waits
        // until the user explicitly opens a receipt.
        if ui.is_rect_visible(response.rect) && cover.is_none()
            && matches!(row.cover, Some(crate::telegram::store_settings::ReceiptCover::Thumbnail(_)))
        {
            missing.push(index);
        }
        if response.clicked() {
            app.store_settings.transaction = Some(row.clone());
        }
    }
    if history.rows.is_empty() {
        divider_text(ui, "Операций пока нет");
    }
    if let Some(offset) = history.next.clone()
        && more(ui, app, Query::History)
    {
        request(
            app,
            Query::History,
            Request::History {
                offset,
                filter: wanted,
            },
        );
    }
    for index in missing {
        if app.store_settings.pending.keys().filter(|q| matches!(q, Query::ReceiptArtwork(_))).count() >= 2 {
            break;
        }
        if let Some(tx) = app.store_settings.history.as_ref().and_then(|h| h.rows.get(index)).cloned() {
            receipt::load(app, &tx);
        }
    }
    show_error(ui, app, Query::History);
}

fn more(ui: &mut egui::Ui, app: &RAyugramApp, query: Query) -> bool {
    no_icon_settings_row(
        ui,
        "Показать ещё",
        None,
        !app.store_settings.pending.contains_key(&query),
    )
    .clicked()
}

pub(in crate::ui) fn date_text(timestamp: i32, day_only: bool) -> String {
    use chrono::{Datelike, Timelike};
    let Some(date) = crate::telegram::clock::local_time(i64::from(timestamp)) else {
        return String::new();
    };
    let short = [
        "янв", "фев", "мар", "апр", "мая", "июн", "июл", "авг", "сент", "окт", "нояб", "дек",
    ];
    let full = [
        "января",
        "февраля",
        "марта",
        "апреля",
        "мая",
        "июня",
        "июля",
        "августа",
        "сентября",
        "октября",
        "ноября",
        "декабря",
    ];
    if day_only {
        format!("{} {}", date.day(), full[date.month0() as usize])
    } else {
        format!(
            "{} {} в {}:{:02}",
            date.day(),
            short[date.month0() as usize],
            date.hour(),
            date.minute()
        )
    }
}

fn details_modal<R>(
    ui: &egui::Ui,
    id: &'static str,
    body: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::ModalResponse<R> {
    let screen = ui.ctx().content_rect();
    let width = (screen.width() - 24.).clamp(1., 364.);
    let id = egui::Id::unique(id);
    egui::Modal::new(id)
        .area(if ui.ctx().viewport_id()==egui::ViewportId::ROOT {centered_modal_area(id)}
            else {egui::Modal::default_area(id).anchor(Align2::CENTER_CENTER,vec2(0.,-1.))})
        .backdrop_color(color("layerBg"))
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6))
        .show(ui.ctx(), |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.;
            body(ui)
        })
}

fn centered_modal_area(id: egui::Id) -> egui::Area {
    // The desktop content is centered below its 24 px caption.
    let offset = if cfg!(windows) { 12. } else { 0. };
    egui::Modal::default_area(id).anchor(Align2::CENTER_CENTER, vec2(0., offset))
}

fn credit_line(ui: &mut egui::Ui, text: &str, ink: egui::Color32, star_first: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.), Sense::hover());
    let amount = ui
        .painter()
        .layout_no_wrap(text.to_owned(), FontId::proportional(13.), ink);
    let x = rect.center().x - (amount.size().x + 18.) / 2.;
    amount_at(ui, egui::pos2(x, rect.center().y), amount, star_first);
}

fn details_table(
    ui: &mut egui::Ui,
    id: &'static str,
    rows: &[(&str, &str)],
    copy_row: Option<usize>,
) {
    ui.add_space(12.);
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(23, 0))
        .show(ui, |ui| {
            let width = ui.available_width();
            egui::Grid::new(egui::Id::unique(id))
                .spacing([0., 0.])
                .show(ui, |ui| {
                    for (index, (field, value)) in rows.iter().enumerate() {
                        egui::Frame::new()
                            .fill(color("windowBgOver"))
                            .inner_margin(egui::Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.set_width(79.);
                                ui.label(egui::RichText::new(*field).size(12.));
                            });
                        egui::Frame::new()
                            .stroke(egui::Stroke::new(0.5, color("windowBgOver")))
                            .inner_margin(egui::Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.set_width((width - 129.).max(72.));
                                let can_copy = copy_row == Some(index);
                                let response = ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(*value)
                                            .size(if can_copy { 11. } else { 12. })
                                            .color(color(if can_copy {
                                                "windowActiveTextFg"
                                            } else {
                                                "windowFg"
                                            })),
                                    )
                                    .wrap()
                                    .sense(if can_copy {
                                        Sense::click()
                                    } else {
                                        Sense::hover()
                                    }),
                                );
                                if can_copy && response.on_hover_text("Скопировать ID").clicked()
                                {
                                    ui.ctx().copy_text((*value).to_owned());
                                }
                            });
                        ui.end_row();
                    }
                });
        });
}

fn details_avatar(ui: &mut egui::Ui, app: &RAyugramApp, name: &str, peer: Option<i64>) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 84.), Sense::hover());
    let avatar = Rect::from_center_size(rect.center() + vec2(0., 4.), Vec2::splat(60.));
    if let Some(peer) = peer {
        app.request_avatar(peer);
        super::super::widgets::avatar(ui, avatar, app.avatar_for(peer), name, peer);
        paint_credit(ui, avatar.right_bottom() - vec2(9., 9.));
    } else {
        draw_source_star(ui, avatar, "credits-detail-icon", StarFill::Credits);
    }
}

fn transaction_details(ui: &egui::Ui, app: &mut RAyugramApp, tx: &Transaction) -> bool {
    receipt_details(ui, app, tx, None)
}

pub(in crate::ui) fn receipt_details(ui: &egui::Ui, app: &mut RAyugramApp, tx: &Transaction, post_owner: Option<i64>) -> bool {
    if let Some((id, sticker)) = &tx.gift {
        let query = Query::GiftArtwork(*id);
        if !app.store_settings.gift_images.contains_key(id)
            && !app.store_settings.error.contains_key(&query)
            && !app.store_settings.pending.contains_key(&query)
        {
            request(
                app,
                query,
                Request::GiftArtwork {
                    id: *id,
                    document: (**sticker).clone(),
                },
            );
        }
    }
    receipt::load(app, tx);
    let modal = details_modal(ui, "settings-stars-transaction", |ui| {
        if let Some((id, _)) = &tx.gift
            && let Some(pixels) = app.store_settings.gift_images.get(id)
        {
            let (area, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 144.), Sense::hover());
            let key = egui::Id::unique(("credits-gift-art", app.account.id, id));
            let texture = ui
                .data(|data| data.get_temp::<egui::TextureHandle>(key))
                .unwrap_or_else(|| {
                    let texture = crate::ui::assets::load_image(
                        ui.ctx(),
                        "credits-gift-art",
                        (**pixels).clone(),
                    );
                    ui.data_mut(|data| data.insert_temp(key, texture.clone()));
                    texture
                });
            let size = texture.size_vec2();
            let artwork = Rect::from_center_size(
                area.center() - vec2(0., 8.),
                size * (112. / size.x.max(size.y)),
            );
            crate::ui::paint_icon(ui.painter(), &texture, artwork, egui::Color32::WHITE);
        } else {
            receipt::cover(ui, app, tx);
        }
        ui.vertical_centered(|ui| {
            ui.label(
                egui::RichText::new(if tx.description.is_empty() || tx.description == "Покупка в приложении" {
                    &tx.title
                } else {
                    &tx.description
                })
                .font(semibold(16.)),
            );
        });
        ui.add_space(4.);
        credit_line(
            ui,
            &tx.amount,
            color(if tx.outgoing {
                "attentionButtonFg"
            } else {
                "boxTextFgGood"
            }),
            false,
        );
        receipt::table(ui, app, tx, post_owner);
        if !tx.detail.is_empty() && tx.detail != tx.description {
            divider_text(ui, &tx.detail);
        }
        ui.vertical_centered(|ui| {
            ui.add_space(12.);
            if let Some(url) = &tx.url {
                ui.hyperlink_to("Открыть чек", url);
            }
            receipt::terms(ui);
            ui.add_space(15.);
            if receipt_ok(ui) {
                ui.close();
            }
            ui.add_space(22.);
        });
    });
    let closed = modal.should_close();
    if closed {
        app.store_settings.receipt_copied_at = None;
        if post_owner.is_none() { app.store_settings.transaction = None; }
    }
    closed
}

fn subscription_details(ui: &egui::Ui, app: &mut RAyugramApp, subscription: &Subscription) {
    let expired = i64::from(subscription.until) <= chrono::Utc::now().timestamp();
    let pending = app
        .store_settings
        .pending
        .contains_key(&Query::SubscriptionChange);
    let modal = details_modal(ui, "settings-stars-subscription", |ui| {
        details_avatar(ui, app, &subscription.title, Some(subscription.peer));
        let name = if subscription.product.is_empty() {
            &subscription.title
        } else {
            &subscription.product
        };
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new(name).font(semibold(16.)));
        });
        let period = match subscription.period {
            2_592_000 => format!("{} в месяц", subscription.amount),
            86_400 => format!("{} в день", subscription.amount),
            seconds if seconds > 0 && seconds % 86_400 == 0 => {
                format!("{} за {} дн.", subscription.amount, seconds / 86_400)
            }
            _ => subscription.amount.to_string(),
        };
        credit_line(ui, &period, color("windowSubTextFg"), true);
        let date = date_text(subscription.until, false);
        let start = date_text(
            subscription.until.saturating_sub(subscription.period),
            false,
        );
        let person = app.display_text(&subscription.title);
        let mut rows = vec![("Получатель", person)];
        if !subscription.product.is_empty() {
            rows.push(("Подписка", &subscription.product));
        }
        if subscription.period > 0 {
            rows.push(("Оформлена", &start));
        }
        rows.push((
            if expired {
                "Истекла"
            } else {
                "Действует до"
            },
            &date,
        ));
        details_table(ui, "credits-subscription-table", &rows, None);
        let rejoin = subscription
            .invoice_slug
            .as_ref()
            .map(|slug| format!("tg://invoice?slug={slug}"))
            .or_else(|| {
                subscription
                    .invite_hash
                    .as_ref()
                    .map(|invite| format!("tg://join?invite={invite}"))
            });
        let label = if expired && rejoin.is_some() && !subscription.bot_canceled {
            "Подписаться снова"
        } else if !expired && !subscription.bot_canceled {
            if subscription.canceled {
                "Возобновить продление"
            } else {
                "Отменить продление"
            }
        } else {
            "ОК"
        };
        show_error(ui, app, Query::SubscriptionChange);
        super::show_desktop_error(ui, app);
        ui.vertical_centered(|ui| {
            ui.add_space(14.);
            ui.weak(format!(
                "При отмене продления подписка будет действовать до {}.",
                date_text(subscription.until, true)
            ));
            if subscription.missing_balance && ui.link("Пополнить баланс").clicked()
            {
                app.store_settings.required_stars = Some(subscription.amount);
                app.open_settings(super::SettingsPage::Topup);
                ui.close();
            }
            ui.add_space(14.);
            if blue_button(ui, label, ui.available_width() - 44., false, !pending).clicked() {
                if label == "ОК" {
                    ui.close();
                } else if expired {
                    if let Some(url) = rejoin {
                        super::open_telegram(ui, app, &url);
                    }
                } else {
                    request(
                        app,
                        Query::SubscriptionChange,
                        Request::SetSubscription {
                            id: subscription.id.clone(),
                            canceled: !subscription.canceled,
                        },
                    );
                }
            }
            ui.add_space(21.);
        });
    });
    if modal.should_close() {
        app.store_settings.open_subscription = None;
    }
}

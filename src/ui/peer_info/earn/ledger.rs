use super::*;
use settings_store::operation_date;

fn caption(tab: Tab, bot: bool, only: bool) -> &'static str {
    match tab {
        Tab::Ton if only => tr("lng_channel_earn_history_title", "История операций"),
        Tab::Ton => tr("lng_channel_earn_currency_history", "Операции в TON"),
        Tab::Stars(_) if !bot => tr("lng_channel_earn_credits_history", "Операции в звёздах"),
        Tab::Stars(Flow::All) => tr("lng_credits_summary_history_tab_full", "Все операции"),
        Tab::Stars(Flow::In) => tr("lng_credits_summary_history_tab_in", "Поступления"),
        Tab::Stars(Flow::Out) => tr("lng_credits_summary_history_tab_out", "Расходы"),
    }
}
fn tabs(ui: &mut egui::Ui, r: &Report, active: &mut usize) {
    if r.ledgers.len() == 1 {
        let head = item(ui, 30.);
        section(
            ui,
            head.translate(vec2(0., 7.)),
            caption(r.ledgers[0].tab, r.bot, true),
        );
        return;
    }
    let rect = item(ui, 46.);
    let left = rect.left() + 10.;
    let w = (rect.width() - 20.) / r.ledgers.len() as f32;
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1., color("shadowFg")),
    );
    for (i, ledger) in r.ledgers.iter().enumerate() {
        let cell = Rect::from_min_size(
            pos2(left + w * i as f32, rect.top()),
            vec2(w, rect.height()),
        );
        let hit = hover(ui, cell, ("tab", i), true);
        if hit.clicked() || hit.secondary_clicked() {
            *active = i;
        }
        let selected = i == *active;
        let fg = color(if selected {
            "windowActiveTextFg"
        } else {
            "windowSubTextFg"
        });
        let (title, width) = appearance::elided_text(
            ui,
            caption(ledger.tab, r.bot, false),
            semibold(13.),
            fg,
            w - 8.,
        );
        ui.painter().text(
            cell.center(),
            Align2::CENTER_CENTER,
            title,
            semibold(13.),
            fg,
        );
        if selected {
            ui.painter().rect_filled(
                Rect::from_center_size(cell.center_bottom() - vec2(0., 1.5), vec2(width + 4., 3.)),
                1.5,
                fg,
            );
        }
    }
}
pub(super) fn rows(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    r: &Report,
    active: &mut usize,
    pending: Option<Pending>,
    actions: &mut Vec<Action>,
) -> Option<(Tab, usize)> {
    *active = (*active).min(r.ledgers.len().saturating_sub(1));
    tabs(ui, r, active);
    let ledger = r.ledgers.get(*active)?;
    let mut choice = None;
    for (index, row) in ledger.rows.iter().enumerate() {
        let clicked = match ledger.tab {
            Tab::Stars(_) => {
                settings_store::revenue_row(ui, app, &row.tx, row.actor.as_deref()).clicked()
            }
            Tab::Ton => ton_row(ui, row, index),
        };
        if clicked {
            choice = Some((ledger.tab, index));
        }
    }
    if let Some(offset) = &ledger.next {
        let waiting = pending == Some(Pending::Next(ledger.tab));
        let area = item(ui, 42.);
        if waiting {
            egui::Spinner::new()
                .size(18.)
                .paint_at(ui, Rect::from_center_size(area.center(), Vec2::splat(18.)));
        } else {
            let hit = hover(ui, area, "more", pending.is_none());
            ui.painter().text(
                area.center(),
                Align2::CENTER_CENTER,
                tr("lng_channels_your_more", "Показать ещё"),
                semibold(13.),
                color("windowActiveTextFg"),
            );
            if hit.clicked() {
                actions.push(Action::Earnings(Query::More {
                    tab: ledger.tab,
                    offset: offset.clone(),
                }));
            }
        }
    }
    ui.add_space(11.);
    choice
}

fn ton_title(r: &Record) -> &'static str {
    if r.refund {
        tr("lng_channel_earn_history_return", "Возврат")
    } else if r.amount < 0 {
        tr("lng_channel_earn_history_out", "Вывод средств")
    } else {
        tr("lng_channel_earn_history_in", "Вознаграждение за рекламу")
    }
}
fn ton_date(r: &Record) -> String {
    if r.failed {
        format!(
            "{} — {}",
            operation_date(r.tx.date, false),
            tr("lng_channel_earn_history_out_failed", "Не выполнено")
        )
    } else if let Some((a, b)) = r.period {
        format!("{} — {}", operation_date(a, true), operation_date(b, true))
    } else if r.pending {
        tr("lng_channel_earn_history_pending", "В обработке").into()
    } else {
        operation_date(r.tx.date, false)
    }
}
fn ton_row(ui: &mut egui::Ui, r: &Record, index: usize) -> bool {
    let row = item(ui, if r.tx.partner.is_empty() { 56. } else { 72. });
    if !ui.is_rect_visible(row) {
        return false;
    }
    let hit = hover(ui, row, ("ton-row", index), true);
    let fg = color(if r.amount < 0 {
        "attentionButtonFg"
    } else {
        "boxTextFgGood"
    });
    let right = row.right_center() - vec2(24., 0.);
    let value = number(r.amount, Unit::Ton, true);
    let bounds = ui
        .painter()
        .text(right, Align2::RIGHT_CENTER, value, semibold(14.), fg);
    currency_icon(ui, Unit::Ton, bounds.left_center() - vec2(10., 0.), 14., fg);
    let mut y = row.top() + 17.;
    let date = ton_date(r);
    for (s, font, ink) in [
        (ton_title(r), semibold(13.), color("windowBoldFg")),
        (
            r.tx.partner.as_str(),
            FontId::proportional(13.),
            color("windowFg"),
        ),
        (
            date.as_str(),
            FontId::proportional(13.),
            color("windowSubTextFg"),
        ),
    ] {
        if !s.is_empty() {
            appearance::paint_left_elided(
                ui,
                Rect::from_center_size(pos2(row.left(), y), Vec2::splat(2.)),
                s,
                font,
                ink,
                row.left() + 24.,
                bounds.left() - 24.,
            );
            y += 19.;
        }
    }
    hit.clicked()
}

pub(super) fn ton_receipt(root: &egui::Ui, app: &mut RAyugramApp, chat: &Chat, r: &Record) -> bool {
    about::modal(root, "earn-ton-receipt", |ui| {
        let area = item(ui, 92.);
        let close = Rect::from_center_size(area.right_top() + vec2(-24., 24.), Vec2::splat(36.));
        let hit = hover(ui, close, "close-ton", true);
        if let Some(icon) = app.assets.menu.get(&assets::MenuIcon::Close) {
            assets::paint_icon(
                ui.painter(),
                icon,
                Rect::from_center_size(close.center(), Vec2::splat(18.)),
                color("menuIconFg"),
            );
        }
        if hit.clicked() {
            ui.close();
        }
        let ink = color(if r.amount >= 0 {
            "boxTextFgGood"
        } else {
            "attentionButtonFg"
        });
        let bounds = ui.painter().text(
            area.center() + vec2(10., 6.),
            Align2::CENTER_CENTER,
            number(r.amount, Unit::Ton, true),
            semibold(22.),
            ink,
        );
        currency_icon(
            ui,
            Unit::Ton,
            bounds.left_center() - vec2(15., 0.),
            22.,
            ink,
        );
        ui.painter().text(
            area.center_bottom() - vec2(0., 12.),
            Align2::CENTER_CENTER,
            ton_date(r),
            FontId::proportional(13.),
            color("windowSubTextFg"),
        );
        let title = item(ui, 30.);
        ui.painter().text(
            title.center(),
            Align2::CENTER_CENTER,
            if r.amount >= 0 && !r.refund {
                tr(
                    "lng_channel_earn_history_in_about",
                    "Вознаграждение за рекламу в канале",
                )
            } else {
                ton_title(r)
            },
            semibold(14.),
            color("windowBoldFg"),
        );
        let who = item(ui, 40.);
        let actor = if r.amount >= 0 && !r.refund {
            chat.title.as_str()
        } else {
            &r.tx.partner
        };
        ui.painter().text(
            who.center(),
            Align2::CENTER_CENTER,
            app.display_text(actor),
            FontId::proportional(13.),
            color("boxTextFg"),
        );
        if let Some(url) = &r.tx.url {
            let hit = about::done(
                ui,
                &tr(
                    "lng_channel_earn_history_out_button",
                    "Показать в блокчейне",
                )
                .to_uppercase(),
            );
            let mut notice = None;
            withdraw::link(ui, &hit, url, &mut notice);
            if let Some(msg) = notice {
                app.status_notice = Some((msg, Instant::now()));
            }
        } else if about::done(ui, "ОК").clicked() {
            ui.close();
        }
    })
}

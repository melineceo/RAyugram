use super::*;
use crate::telegram::{clock::server_time, peer_info::earn::Unavailable};
use crate::ui::channel_tools::resource;
use zeroize::Zeroizing;

// No password or URL is placed in a serialized app setting or a text log.
pub(super) struct Form {
    pub payout: Payout,
    hint: Option<String>,
    password: Zeroizing<String>,
    focus: bool,
    pub error: Option<String>,
}
impl Form {
    pub(super) fn new(payout: Payout, hint: Option<String>) -> Self {
        Self {
            payout,
            hint,
            password: Zeroizing::default(),
            focus: true,
            error: None,
        }
    }
}

pub(super) fn maximum(b: &Book, limits: Limits) -> i64 {
    (b.status.available / SCALE).clamp(0, i128::from(limits.maximum).max(0)) as i64
}
fn remaining(until: Option<i32>, now: i64) -> Option<String> {
    let until = i64::from(until?);
    if until <= now {
        return None;
    }
    let left = (until - now - 1).max(0);
    let hours = left / 3600;
    let min = left % 3600 / 60;
    let sec = left % 60;
    Some(if hours > 0 {
        format!("{hours:02}:{min:02}:{sec:02}")
    } else {
        format!("{min:02}:{sec:02}")
    })
}

fn header(ui: &mut egui::Ui, b: &Book) {
    let title = if b.status.unit == Unit::Stars {
        tr("lng_bot_earn_balance_title", "Доступно")
    } else {
        tr("lng_channel_earn_balance_title", "Доступно к получению")
    };
    let r = item(ui, 42.);
    section(ui, r, title);
    let amount = b.status.available;
    let r = item(ui, 60.);
    let value = number(amount, b.status.unit, false);
    let font = semibold(22.);
    let text = ui
        .painter()
        .layout_no_wrap(value, font, color("windowBoldFg"));
    let at = pos2(
        (r.center().x - (35. + text.size().x) * 0.5).round(),
        r.top() + 10.,
    );
    currency_icon(
        ui,
        b.status.unit,
        at + vec2(14., 0.),
        28.,
        color("windowActiveTextFg"),
    );
    ui.painter().galley(
        at + vec2(35., -text.size().y * 0.5),
        text,
        color("windowBoldFg"),
    );
    ui.painter().text(
        r.center_top() + vec2(0., 39.),
        Align2::CENTER_CENTER,
        usd(amount as f64 / SCALE as f64, b.rate),
        FontId::proportional(13.),
        color("windowSubTextFg"),
    );
}
pub(super) fn ton(
    ui: &mut egui::Ui,
    b: &Book,
    limits: Limits,
    busy: bool,
    actions: &mut Vec<Action>,
) -> bool {
    header(ui, b);
    let rect = item(ui, 34.).shrink2(vec2(24., 0.));
    if about::button(
        ui,
        "collect",
        rect,
        &tr("lng_channel_earn_balance_button", "Получить").to_uppercase(),
        limits.ton && !busy,
    )
    .clicked()
    {
        actions.push(Action::Earnings(Query::Withdraw(Withdrawal::Check(
            Payout::Ton,
        ))));
    }
    ui.add_space(12.);
    about::hint(
        ui,
        if limits.ton {
            tr(
                "lng_channel_earn_balance_about",
                "Получите вознаграждение через платформу Fragment, которую рекламодатели используют для оплаты рекламы. {link}",
            )
        } else {
            tr(
                "lng_channel_earn_balance_about_temp",
                "Скоро Вы сможете получить вознаграждение через платформу Fragment. {link}",
            )
        },
    )
}

fn input(ui: &mut egui::Ui, field: &mut String, max: i64, enabled: bool) -> egui::Response {
    let r = item(ui, 50.).shrink2(vec2(24., 0.));
    let title = tr(
        "lng_bot_earn_out_ph_max",
        "Укажите количество для вывода (макс. {amount})",
    )
    .replace("{amount}", &max.to_string());
    let before = field.clone();
    let input = r.shrink2(vec2(0., 11.)).translate(vec2(0., 5.));
    // The row is allocated above. A new child must not advance the
    // parent's cursor a second time when the edit receives focus.
    let mut edit = ui.new_child(
        egui::UiBuilder::new().max_rect(Rect::from_min_max(input.min + vec2(23., 0.), input.max)),
    );
    let hit = edit.add_enabled(
        enabled,
        egui::TextEdit::singleline(field)
            .font(FontId::proportional(14.))
            .margin(egui::Margin::symmetric(0, 3))
            .desired_width(f32::INFINITY)
            .char_limit(19)
            .frame(egui::Frame::NONE),
    );
    if (enabled && appearance::input_menu::show(&hit, field, 19)) || hit.changed() {
        field.retain(|c| c.is_ascii_digit());
        if !field.is_empty() && !field.parse::<i64>().is_ok_and(|n| n <= max) {
            *field = before;
        }
    }
    let focused = hit.has_focus();
    let fg = color(if focused {
        "windowActiveTextFg"
    } else {
        "windowSubTextFg"
    });
    let line = r.bottom() - 1.;
    ui.painter().hline(
        r.x_range(),
        line,
        Stroke::new(
            if focused { 2. } else { 1. },
            if focused { fg } else { color("shadowFg") },
        ),
    );
    currency_icon(ui, Unit::Stars, r.min + vec2(9., 29.), 18., fg);
    let caption = Rect::from_center_size(r.center_top() + vec2(0., 11.), vec2(r.width(), 18.));
    appearance::paint_left_elided(
        ui,
        caption,
        &title,
        FontId::proportional(12.),
        fg,
        r.left(),
        r.right(),
    );
    hit
}

pub(super) fn link(ui: &mut egui::Ui, hit: &Response, url: &str, notice: &mut Option<String>) {
    if hit.clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
    }
    egui::Popup::context_menu(hit)
        .gap(5.)
        .frame(crate::ui::history_menu::history_popup_frame())
        .show(|ui| {
            ui.set_width(176.);
            let row = crate::ui::chats::menu_row_with_padding(
                ui,
                None,
                "Копировать ссылку",
                color("windowFg"),
                13.,
            );
            if row.clicked() || row.secondary_clicked() {
                ui.ctx().copy_text(url.to_owned());
                *notice = Some("Ссылка скопирована".into());
                ui.close();
            }
        });
}

pub(super) fn stars(
    ui: &mut egui::Ui,
    b: &Book,
    r: &Report,
    field: &mut String,
    busy: bool,
    actions: &mut Vec<Action>,
    notice: &mut Option<String>,
) {
    header(ui, b);
    let max = maximum(b, r.limits);
    if b.status.enabled || r.ads_url.is_some() {
        let hit = input(ui, field, max, !busy);
        let n = field.parse::<i64>().unwrap_or_default().clamp(0, max);
        let timer = remaining(b.status.next, server_time());
        let enabled = b.status.enabled && timer.is_none() && n > 0 && !busy;
        let full = item(ui, 46.).shrink2(vec2(24., 0.));
        let buttons = Rect::from_min_max(full.min + vec2(0., 12.), full.max);
        let split = r.ads_url.is_some();
        let first = if split {
            Rect::from_min_max(
                buttons.min,
                buttons.right_bottom() - vec2(buttons.width() / 2. + 6., 0.),
            )
        } else {
            buttons
        };
        let all = i128::from(n) * SCALE >= b.status.available;
        let label = if all {
            tr("lng_bot_earn_balance_button_all", "Вывести все звёзды").to_string()
        } else {
            counted(
                "lng_bot_earn_balance_button",
                n as usize,
                ["Вывести {emoji} {count}"; 3],
            )
        };
        let click = about::button(
            ui,
            "withdraw",
            first,
            if timer.is_some() { "" } else { &label },
            enabled,
        );
        if let Some(timer) = timer {
            let center = first.center();
            let fg = color("activeButtonFg");
            ui.painter().text(
                center - vec2(0., 7.),
                Align2::CENTER_CENTER,
                tr("lng_bot_earn_balance_button_locked", "Вывести"),
                semibold(10.),
                fg,
            );
            let rect = ui.painter().text(
                center + vec2(7., 7.),
                Align2::CENTER_CENTER,
                timer,
                semibold(10.),
                fg,
            );
            let icon =
                assets::load_adaptive_mask(ui.ctx(), "withdraw-lock", resource!("chat/mini_lock"));
            assets::paint_icon(
                ui.painter(),
                &icon,
                Rect::from_center_size(rect.left_center() - vec2(8., 0.), Vec2::splat(12.)),
                fg,
            );
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(1));
        }
        if let Some(url) = &r.ads_url {
            let rect = Rect::from_min_max(pos2(first.right() + 12., buttons.top()), buttons.max);
            let ads = about::button(
                ui,
                "buy-ads",
                rect,
                tr("lng_bot_earn_balance_button_buy_ads", "Купить рекламу"),
                true,
            );
            let icon = assets::load_adaptive_mask(
                ui.ctx(),
                "withdraw-url",
                resource!("inline_button_url"),
            );
            assets::paint_icon(
                ui.painter(),
                &icon,
                Rect::from_center_size(rect.right_top() + vec2(-10., 9.), Vec2::splat(10.)),
                color("activeButtonFg"),
            );
            link(ui, &ads, url, notice);
        }
        if enabled && click.clicked() {
            if n < r.limits.minimum {
                let amount = counted(
                    "lng_bot_earn_credits_out_minimal_link",
                    r.limits.minimum as usize,
                    ["{count} звезду", "{count} звезды", "{count} звёзд"],
                );
                *notice = Some(
                    tr(
                        "lng_bot_earn_credits_out_minimal",
                        "Нельзя вывести меньше чем {link}.",
                    )
                    .replace("{link}", &amount),
                );
                hit.request_focus();
            } else {
                actions.push(Action::Earnings(Query::Withdraw(Withdrawal::Check(
                    Payout::Stars(n),
                ))));
            }
        }
    }
    ui.add_space(18.);
    if about::hint(
        ui,
        tr(
            "lng_bot_earn_learn_credits_out_about",
            "Вы можете обменять звёзды на вознаграждение с помощью Fragment или оплатить ими рекламу своего бота. {link}",
        ),
    ) {
        ui.ctx().open_url(egui::OpenUrl::new_tab(tr(
            "lng_bot_earn_balance_about_url",
            "https://telegram.org/tos/stars",
        )));
    }
}

fn text(ui: &mut egui::Ui, caption: &str, title: bool) {
    let fg = color("boxTextFg");
    let job = ui.painter().layout(
        caption.replace("**", ""),
        if title {
            semibold(16.)
        } else {
            FontId::proportional(14.)
        },
        fg,
        ui.available_width() - 48.,
    );
    let row = item(ui, job.size().y + 12.);
    ui.painter().galley(row.min + vec2(24., 6.), job, fg);
}
fn footer(ui: &mut egui::Ui, action: &str, enabled: bool, cancel: bool) -> bool {
    let r = item(ui, 54.);
    let mut end = r.right() - 10.;
    let mut confirmed = false;
    for (title, ok) in [(action, true), ("Отмена", false)] {
        if !ok && !cancel {
            break;
        }
        let fg = color(if !ok || enabled {
            "windowActiveTextFg"
        } else {
            "windowSubTextFg"
        });
        let label = ui
            .painter()
            .layout_no_wrap(title.to_owned(), semibold(14.), fg);
        let width = (label.size().x + 28.).min((end - r.left()).max(1.));
        let at = pos2(end - width / 2., r.center().y);
        let rect = Rect::from_center_size(at, vec2(width, 34.));
        let hit = hover(ui, rect, ("earn-dialog", ok), !ok || enabled);
        ui.painter().galley(at - label.size() / 2., label, fg);
        if hit.clicked() {
            if ok {
                confirmed = true
            } else {
                ui.close();
            }
        }
        end -= width + 8.;
    }
    confirmed
}
pub(super) fn password(
    root: &egui::Ui,
    form: &mut Form,
    busy: bool,
    query: &mut Option<Query>,
) -> bool {
    about::modal(root, "earn-password", |ui| {
        let ton = form.payout == Payout::Ton;
        ui.add_space(12.);
        text(
            ui,
            if ton {
                tr(
                    "lng_channel_earn_balance_password_title",
                    "Двухэтапная аутентификация",
                )
            } else {
                tr(
                    "lng_bot_earn_balance_password_title",
                    "Двухэтапная аутентификация",
                )
            },
            true,
        );
        text(
            ui,
            if ton {
                tr(
                    "lng_channel_earn_balance_password_description",
                    "Введите пароль для получения вознаграждения.",
                )
            } else {
                tr(
                    "lng_bot_earn_balance_password_description",
                    "Введите пароль для вывода звёзд.",
                )
            },
            false,
        );
        let rect = item(ui, 46.).shrink2(vec2(24., 5.));
        let hit = ui
            .scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                ui.add_enabled(
                    !busy,
                    egui::TextEdit::singleline(&mut *form.password)
                        .password(true)
                        .hint_text("Пароль")
                        .desired_width(f32::INFINITY)
                        .font(FontId::proportional(14.))
                        .char_limit(256)
                        .frame(egui::Frame::NONE),
                )
            })
            .inner;
        if std::mem::take(&mut form.focus) {
            hit.request_focus();
        }
        if hit.changed() {
            form.error = None;
        }
        ui.painter().hline(
            rect.x_range(),
            rect.bottom(),
            Stroke::new(
                2.,
                color(if form.error.is_some() {
                    "attentionButtonFg"
                } else {
                    "windowActiveTextFg"
                }),
            ),
        );
        if let Some(err) = form.error.as_deref() {
            text(ui, err, false)
        } else if let Some(hint) = form.hint.as_deref().filter(|s| !s.is_empty()) {
            text(ui, &format!("Подсказка: {hint}"), false);
        }
        let enabled = !busy && !form.password.is_empty();
        let submit = footer(ui, tr("lng_passcode_submit", "Подтвердить"), enabled, true);
        if enabled && (submit || hit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
        {
            *query = Some(Query::Withdraw(Withdrawal::Confirm(
                form.payout,
                std::mem::take(&mut form.password),
            )));
            form.focus = true;
        }
    })
}
pub(super) fn blocked(root: &egui::Ui, app: &mut RAyugramApp, reason: Unavailable) -> bool {
    about::modal(root, "earn-unavailable", |ui| {
        ui.add_space(10.);
        text(
            ui,
            tr("lng_rights_transfer_check", "Проверка безопасности"),
            true,
        );
        text(
            ui,
            tr(
                "lng_channel_earn_out_check_password_about",
                "Вывод средств возможен, если Вы выполнили следующие условия.",
            ),
            false,
        );
        text(
            ui,
            tr(
                "lng_rights_transfer_check_password",
                "• Облачный пароль установлен более 7 дней назад.",
            ),
            false,
        );
        text(
            ui,
            tr(
                "lng_rights_transfer_check_session",
                "• Вы вошли в аккаунт с этого устройства более 24 часов назад.",
            ),
            false,
        );
        if reason == Unavailable::Later {
            text(
                ui,
                tr("lng_rights_transfer_check_later", "Попробуйте позже."),
                false,
            );
            if footer(ui, "ОК", true, false) {
                ui.close();
            }
        } else if footer(
            ui,
            tr("lng_rights_transfer_set_password", "Установить пароль"),
            true,
            true,
        ) {
            app.peer_info = Default::default();
            crate::ui::settings_privacy::Overview::open_cloud_password(app);
            ui.close();
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn withdrawal_clock_matches_last_second() {
        assert_eq!(remaining(None, 5000), None);
        assert_eq!(remaining(Some(5000), 5000), None);
        assert_eq!(remaining(Some(5001), 5000).as_deref(), Some("00:00"));
        assert_eq!(remaining(Some(8662), 5000).as_deref(), Some("01:01:01"));
        assert_eq!(remaining(Some(5100), 5000).as_deref(), Some("01:39"));
    }
}

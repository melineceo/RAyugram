//! Metrics and interaction model from ui/boxes/collectible_info_box.{cpp,style}.
use super::*;
use crate::ui::{dialog_quick::animation, paint_icon, settings_privacy::security::form};
use chrono::Datelike;

const ICON: &[u8] = include_bytes!(
    "../../../../.upstream/AyuGramDesktop/Telegram/Resources/animations/collectible_username.tgs"
);
const TON: &[u8] = include_bytes!(
    "../../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/chat/mini_ton_bold.svg"
);

pub(in crate::ui::peer_info) fn date(timestamp: i32, now: chrono::DateTime<Local>) -> String {
    let Some(day) = crate::telegram::clock::local_time(i64::from(timestamp)) else {
        return String::new();
    };
    format!("{} в {}", calendar_day(day, now), day.format("%-H:%M"))
}

pub(in crate::ui::peer_info) fn calendar_day(
    day: chrono::DateTime<Local>,
    now: chrono::DateTime<Local>,
) -> String {
    let year = if now.year() != day.year()
        && (now.year() * 12 + now.month() as i32 - day.year() * 12 - day.month() as i32).abs() > 3
    {
        format!(" {}", day.year())
    } else {
        String::new()
    };
    let month = crate::model::short_month(day.month() as i32).unwrap_or_default();
    format!("{} {month}{year}", day.day())
}

fn crypto(currency: &str, amount: i64) -> String {
    if currency != "TON" {
        return format!("{{{currency}:{amount}}}");
    }
    // Nanotons, at least two and up to nine fractional digits. No float rounding.
    let digits = amount.unsigned_abs();
    let mut minor = format!("{:09}", digits % 1_000_000_000);
    while minor.len() > 2 && minor.ends_with('0') {
        minor.pop();
    }
    format!(
        "{}{},{}",
        if amount < 0 { "−" } else { "" },
        digits / 1_000_000_000,
        minor
    )
}

fn fiat(currency: &str, amount: i64) -> String {
    let price = crate::telegram::store_settings::bot_payments::price(currency, amount);
    let symbol = match currency {
        "USD" => "$",
        "EUR" => "€",
        "GBP" => "£",
        "JPY" => "¥",
        "RUB" => return price.replace(" RUB", " ₽"),
        _ => return price,
    };
    format!(
        "{symbol}{}",
        price
            .split_once(' ')
            .map_or(price.as_str(), |(v, _)| v)
            .replace(',', ".")
    )
}

fn fragment_url(link: &str) -> bool {
    reqwest::Url::parse(link).is_ok_and(|url| {
        url.scheme() == "https"
            && url.host_str() == Some("fragment.com")
            && url.username().is_empty()
            && url.password().is_none()
            && url.port().is_none()
    })
}

fn text_style(font: FontId, fg: Color32, height: f32) -> egui::TextFormat {
    egui::TextFormat {
        font_id: font,
        color: fg,
        line_height: Some(height),
        ..Default::default()
    }
}

fn heading(ui: &egui::Ui, name: &str, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.halign = egui::Align::Center;
    job.wrap.max_width = width;
    job.append(
        &format!("@{name}"),
        0.,
        text_style(semibold(16.), color("windowActiveTextFg"), 22.),
    );
    job.append(
        " — коллекционное имя пользователя, принадлежащее",
        0.,
        text_style(semibold(16.), color("boxTitleFg"), 22.),
    );
    ui.painter().layout_job(job)
}

fn details(
    ui: &egui::Ui,
    data: &CollectibleInfo,
    width: f32,
) -> (std::sync::Arc<egui::Galley>, Option<Pos2>) {
    let mut job = egui::text::LayoutJob::default();
    job.halign = egui::Align::Center;
    job.wrap.max_width = width;
    let fg = color("windowFg");
    let normal = text_style(FontId::proportional(13.), fg, 18.);
    let bold = text_style(semibold(13.), fg, 18.);
    job.append("Это имя приобретено на платформе ", 0., normal.clone());
    job.append("Fragment", 0., bold.clone());
    job.append(
        &format!(" {} за ", date(data.purchase_date, Local::now())),
        0.,
        normal.clone(),
    );
    let ton = data.crypto_currency == "TON";
    let first = job.text.chars().count();
    job.append(
        &crypto(&data.crypto_currency, data.crypto_amount),
        if ton { 18. } else { 0. },
        bold,
    );
    job.append(
        &format!(" ({})", fiat(&data.currency, data.amount)),
        0.,
        normal,
    );
    let galley = ui.painter().layout_job(job);
    let mut glyphs = galley.rows.iter().flat_map(|row| {
        row.glyphs
            .iter()
            .map(move |g| pos2(row.pos.x + g.pos.x - 9., row.pos.y + 10.))
    });
    let icon = if ton { glyphs.nth(first) } else { None };
    drop(glyphs);
    (galley, icon)
}

fn button(ui: &egui::Ui, area: Rect, title: &str, active: bool) -> bool {
    let hit = ui
        .interact(area, ui.scope_id().with(title), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let fill = match (active, hit.is_pointer_button_down_on(), hit.hovered()) {
        (true, true, _) => "activeButtonBgRipple",
        (true, _, true) => "activeButtonBgOver",
        (true, _, _) => "activeButtonBg",
        (false, true, _) => "lightButtonBgRipple",
        (false, _, true) => "lightButtonBgOver",
        (false, _, _) => "lightButtonBg",
    };
    ui.painter().rect_filled(area, 6., color(fill));
    ui.painter().text(
        area.center(),
        Align2::CENTER_CENTER,
        title,
        semibold(13.),
        color(if active {
            "activeButtonFg"
        } else {
            "lightButtonFg"
        }),
    );
    hit.clicked()
}

pub(super) fn show(
    root: &egui::Ui,
    app: &mut RAyugramApp,
    chat: &Chat,
    name: &str,
    data: &CollectibleInfo,
    since: Instant,
) -> bool {
    let body = crate::ui::window::body_rect(root);
    let width = (body.width() - 20.).clamp(160., 364.);
    let inner = width - 48.;
    let header = heading(root, name, inner);
    let (description, currency) = details(root, data, inner);
    let more = fragment_url(&data.url);
    let height = 132.
        + header.size().y
        + 68.
        + description.size().y
        + 24.
        + if more { 36. } else { 0. }
        + 60.;
    let mut close = false;
    let modal = decorations::dialog_frame(
        root,
        "profile-collectible-username",
        height,
        |ui, width, available| {
            egui::ScrollArea::vertical()
                .max_height(available)
                .show(ui, |ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                    close = form::close_button(ui, r);
                    let center = r.center_top() + vec2(0., 68.);
                    ui.painter()
                        .circle_filled(center, 36., color("activeButtonBg"));
                    animation::draw_asset(
                        ui.painter(),
                        ICON,
                        Rect::from_center_size(center, Vec2::splat(64.)),
                        since.elapsed().as_secs_f64(),
                        None,
                        color("activeButtonFg"),
                    );
                    let top = r.center_top() + vec2(0., 132.);
                    ui.painter()
                        .galley(top, header.clone(), color("boxTitleFg"));
                    let mut left = name.chars().count() + 1;
                    for (index, row) in header.rows.iter().enumerate() {
                        if left == 0 {
                            break;
                        }
                        let count = left.min(row.glyphs.len());
                        if count == 0 {
                            break;
                        }
                        let last = &row.glyphs[count - 1];
                        let at = top + row.pos.to_vec2();
                        let rect = Rect::from_min_size(
                            at,
                            vec2(last.pos.x + last.advance_width, row.size.y),
                        );
                        let hit = ui
                            .interact(
                                rect,
                                ui.scope_id().with(("collectible-copy", index)),
                                Sense::click(),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if hit.hovered() {
                            ui.painter().hline(
                                rect.x_range(),
                                rect.bottom() - 1.,
                                Stroke::new(1., color("windowActiveTextFg")),
                            );
                        }
                        if hit.clicked() {
                            copy(app, name, false);
                        }
                        left -= count;
                    }
                    let owner = top + vec2(0., header.size().y + 32.);
                    let title = ellipsize(
                        ui,
                        app.chat_display_title(chat),
                        FontId::proportional(13.),
                        inner - 50.,
                    );
                    let pill = Rect::from_center_size(owner, vec2(measure(ui, &title) + 50., 32.));
                    ui.painter().rect_filled(pill, 16., color("contactsBgOver"));
                    let avatar = Rect::from_min_size(pill.min, Vec2::splat(32.));
                    widgets::avatar(ui, avatar, app.avatar_for(chat.id), &title, chat.id);
                    ui.painter().text(
                        pill.left_center() + vec2(38., 0.),
                        Align2::LEFT_CENTER,
                        title,
                        FontId::proportional(13.),
                        color("windowFg"),
                    );
                    let at = owner + vec2(0., 36.);
                    ui.painter()
                        .galley(at, description.clone(), color("windowFg"));
                    if let Some(offset) = currency {
                        let mask = assets::load_svg_mask(ui.ctx(), "chat/mini_ton_bold", TON, 32);
                        paint_icon(
                            ui.painter(),
                            &mask,
                            Rect::from_center_size(at + offset.to_vec2(), Vec2::splat(16.)),
                            color("currencyFg"),
                        );
                    }
                    let button_rect = |bottom: f32| {
                        Rect::from_min_size(r.left_bottom() + vec2(24., -bottom), vec2(inner, 36.))
                    };
                    if more && button(ui, button_rect(96.), "Подробнее", true) {
                        rich_text::TextLink::External(data.url.clone()).open(app);
                    }
                    if button(ui, button_rect(48.), "Копировать ссылку", false) {
                        copy(app, name, true);
                    }
                });
        },
    );
    close || modal.should_close()
}

#[test]
fn collectible_values_keep_minor_units_and_validate_the_destination() {
    assert_eq!(fiat("USD", 7471), "$74.71");
    assert_eq!(fiat("RUB", 10), "0,10 ₽");
    assert_eq!(crypto("TON", 104_000_000_000), "104,00");
    assert_eq!(crypto("TON", 10_100_000_000), "10,10");
    assert_eq!(crypto("TON", 1), "0,000000001");
    assert_eq!(crypto("TON", 0), "0,00");
    assert_eq!(crypto("OTHER", 45), "{OTHER:45}");
    assert!(fragment_url("https://fragment.com/username/example"));
    for url in [
        "https://fragment.com.example.org/name",
        "http://fragment.com",
        "https://fragment.com@localhost",
        "file:///file",
        "",
    ] {
        assert!(!fragment_url(url));
    }
}

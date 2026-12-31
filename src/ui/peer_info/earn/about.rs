use super::*;
use crate::ui::channel_tools::resource;

pub(super) fn intro(ui: &mut egui::Ui, bot: bool) -> bool {
    let caption = if bot {
        tr(
            "lng_channel_earn_about_bot",
            "Telegram делится с Вами 50% доходов от рекламы в Вашем боте. {link}",
        )
    } else {
        tr(
            "lng_channel_earn_about",
            "Telegram делится с Вами 50% доходов от рекламы в Вашем канале. {link}",
        )
    };
    hint(ui, caption)
}

// The only link is the "More" run. Clicking the rest of the description
// must not open an external URL.
pub(super) fn hint(ui: &mut egui::Ui, caption: &str) -> bool {
    let more = tr("lng_channel_earn_about_link", "Подробнее {emoji}").replace("{emoji}", "›");
    let (before, after) = caption.split_once("{link}").unwrap_or((caption, ""));
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = (ui.available_width() - 44.).max(40.);
    let fg = color("windowSubTextFg");
    let link = color("windowActiveTextFg");
    for (text, ink) in [(before, fg), (more.as_str(), link), (after, fg)] {
        job.append(
            &text.replace("**", ""),
            0.,
            egui::TextFormat {
                font_id: FontId::proportional(13.),
                line_height: Some(18.),
                color: ink,
                ..Default::default()
            },
        );
    }
    let text = ui.painter().layout_job(job);
    let rect = item(ui, text.size().y + 24.);
    ui.painter().rect_filled(rect, 0., color("windowBgOver"));
    let origin = rect.min + vec2(22., 10.);
    let mut clicked = false;
    let first = before.replace("**", "").chars().count();
    let last = first + more.chars().count();
    let mut n = 0;
    for (i, row) in text.rows.iter().enumerate() {
        let a = n.max(first);
        let b = (n + row.glyphs.len()).min(last);
        if b > a {
            let x0 = row.x_offset(egui::text::CharIndex(a - n));
            let x1 = row.x_offset(egui::text::CharIndex(b - n));
            let r = Rect::from_min_size(
                origin + row.pos.to_vec2() + vec2(x0, 0.),
                vec2(x1 - x0, 18.),
            );
            let hit = ui
                .interact(r, ui.auto_id_with(i), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if hit.hovered() {
                ui.painter()
                    .hline(r.x_range(), r.bottom() - 2., Stroke::new(1., link));
            }
            clicked |= hit.clicked();
        }
        n += row.glyphs.len() + usize::from(row.ends_with_newline);
    }
    ui.painter().galley(origin, text, fg);
    clicked
}

pub(super) fn modal(root: &egui::Ui, id: &'static str, show: impl FnOnce(&mut egui::Ui)) -> bool {
    let body = crate::ui::window::body_rect(root);
    let id = egui::Id::unique(id);
    let m = egui::Modal::new(id)
        .area(
            egui::Modal::default_area(id)
                .constrain_to(body)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO),
        )
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(root.ctx(), |ui| {
            ui.set_width((body.width() - 24.).clamp(156., 364.));
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let out = scroll::vertical(ui, id.with("body"), false)
                .min_scrolled_height(32.)
                .max_height((body.height() - 40.).max(96.))
                .auto_shrink([false, true])
                .show(ui, show);
            scroll::overlay(ui, &out, scroll::Kind::Dialogs);
        });
    !m.should_close()
}

pub(super) fn button(
    ui: &mut egui::Ui,
    id: &'static str,
    rect: Rect,
    title: &str,
    enabled: bool,
) -> Response {
    let response = ui.interact(
        rect,
        ui.make_persistent_id(id),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let selected = enabled && response.hovered();
    let bg = color(if !enabled {
        "windowSubTextFg"
    } else if selected {
        "activeButtonBgOver"
    } else {
        "activeButtonBg"
    });
    ui.painter().rect_filled(rect, 4., bg);
    let fg = color("activeButtonFg");
    let label = appearance::elided_text(
        ui,
        &title.replace("{emoji}", "    "),
        semibold(13.),
        fg,
        rect.width() - 12.,
    )
    .0;
    let bounds = ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        &label,
        semibold(13.),
        fg,
    );
    if let Some((left, _)) = label.split_once("    ") {
        let x = ui
            .painter()
            .layout_no_wrap(left.to_owned(), semibold(13.), fg)
            .size()
            .x;
        settings_store::artwork::white_credits(ui, bounds.left_center() + vec2(x + 7., 0.));
    }
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}
pub(super) fn done(ui: &mut egui::Ui, title: &str) -> Response {
    let r = item(ui, 72.).shrink2(vec2(16., 15.));
    button(ui, "close-rewards", r, title, true)
}

fn title(ui: &mut egui::Ui, s: &str) {
    let r = item(ui, 34.);
    let text = appearance::elided_text(ui, s, semibold(16.), color("boxTextFg"), r.width() - 20.).0;
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        text,
        semibold(16.),
        color("boxTextFg"),
    );
}
pub(super) fn show(root: &egui::Ui, bot: bool) -> bool {
    modal(root, "earn-info", |ui| {
        let r = item(ui, 106.);
        let center = r.center() + vec2(0., 4.);
        ui.painter()
            .circle_filled(center, 39., color("activeButtonBg"));
        let image =
            assets::load_adaptive_mask(ui.ctx(), "earn-about", resource!("sponsored/large_earn"));
        assets::paint_icon(
            ui.painter(),
            &image,
            Rect::from_center_size(center, Vec2::splat(56.)),
            color("activeButtonFg"),
        );
        title(
            ui,
            if bot {
                tr("lng_channel_earn_bot_learn_title", "Монетизация бота")
            } else {
                tr("lng_channel_earn_learn_title", "Монетизация канала")
            },
        );
        ui.add_space(12.);
        for (label, about, icon) in [
            (
                tr("lng_channel_earn_learn_in_subtitle", "Telegram Ads"),
                if bot {
                    tr(
                        "lng_channel_earn_learn_bot_in_about",
                        "Telegram может показывать рекламу в Вашем боте.",
                    )
                } else {
                    tr(
                        "lng_channel_earn_learn_in_about",
                        "Telegram может показывать рекламу в Вашем канале.",
                    )
                },
                resource!("sponsored/channel"),
            ),
            (
                tr(
                    "lng_channel_earn_learn_split_subtitle",
                    "Доходы делятся поровну",
                ),
                tr(
                    "lng_channel_earn_learn_split_about",
                    "Вы можете получать 50% дохода от рекламы в TON.",
                ),
                resource!("sponsored/revenue_split"),
            ),
            (
                tr("lng_channel_earn_learn_out_subtitle", "Вывод средств"),
                tr(
                    "lng_channel_earn_learn_out_about",
                    "Вы можете получить свои TON в любое время.",
                ),
                resource!("sponsored/withdrawals"),
            ),
        ] {
            let fg = color("boxTextFg");
            let body = ui.painter().layout(
                about.to_owned(),
                FontId::proportional(13.),
                fg,
                (ui.available_width() - 84.).max(50.),
            );
            let r = item(ui, 34. + body.size().y);
            let image = assets::load_adaptive_mask(ui.ctx(), label, icon);
            assets::paint_icon(
                ui.painter(),
                &image,
                Rect::from_center_size(r.min + vec2(32., 15.), Vec2::splat(24.)),
                fg,
            );
            ui.painter().text(
                r.min + vec2(60., 0.),
                Align2::LEFT_TOP,
                label,
                semibold(13.),
                fg,
            );
            ui.painter().galley(r.min + vec2(60., 21.), body, fg);
        }
        let ton = tr(
            "lng_channel_earn_learn_coin_title",
            "Что такое {emoji} TON?",
        )
        .replace("{emoji}", "    ");
        title(ui, &ton);
        let space = ton.split("    ").next().unwrap_or_default();
        let w = |s: &str| {
            ui.painter()
                .layout_no_wrap(s.to_owned(), semibold(16.), Color32::WHITE)
                .size()
                .x
        };
        let point = pos2(
            ui.max_rect().center().x - w(&ton) * 0.5 + w(space) + 8.,
            ui.next_widget_position().y - 17.,
        );
        currency_icon(ui, Unit::Ton, point, 16., color("windowActiveTextFg"));
        let about = tr(
            "lng_channel_earn_learn_coin_about",
            "TON — блокчейн-платформа и криптовалюта, которую Telegram использует благодаря высокой скорости и низким комиссиям. {link}",
        );
        if hint(ui, about)
            || ui
                .interact(
                    Rect::from_center_size(point, Vec2::splat(18.)),
                    ui.make_persistent_id("ton-more"),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
        {
            ui.ctx().open_url(egui::OpenUrl::new_tab(
                "https://telegram.org/blog/monetization-for-channels",
            ));
        }
        if done(ui, tr("lng_channel_earn_learn_close", "Понятно")).clicked() {
            ui.close();
        }
    })
}

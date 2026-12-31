use super::*;
use crate::ui::{appearance::elided_text, settings_store::artwork};

pub(super) fn label(
    ui: &egui::Ui,
    pos: Pos2,
    text: impl ToString,
    font: FontId,
    fg: Color32,
) -> Rect {
    ui.painter().text(pos, Align2::LEFT_CENTER, text, font, fg)
}
pub(super) fn icon(
    ui: &egui::Ui,
    center: Pos2,
    size: f32,
    key: &'static str,
    masks: [&[u8]; 3],
    fg: Color32,
) {
    let tex = assets::load_adaptive_mask(ui.ctx(), key, masks);
    assets::paint_icon(
        ui.painter(),
        &tex,
        Rect::from_center_size(center, Vec2::splat(size)),
        fg,
    );
}
pub(super) fn row_hit(
    ui: &egui::Ui,
    r: Rect,
    key: impl std::hash::Hash + std::fmt::Debug,
) -> egui::Response {
    let hit = ui
        .interact(r, ui.make_persistent_id(key), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.hovered() || hit.is_pointer_button_down_on() {
        ui.painter().rect_filled(
            r,
            0.,
            color(if hit.is_pointer_button_down_on() {
                "windowBgRipple"
            } else {
                "windowBgOver"
            }),
        );
    }
    hit
}
pub(super) fn section(ui: &mut egui::Ui, title: &str) {
    let r = item(ui, 45.);
    label(
        ui,
        r.min + vec2(22., 23.),
        title,
        semibold(14.),
        color("windowActiveTextFg"),
    );
}
pub(super) fn divider(ui: &mut egui::Ui) {
    let r = item(ui, 8.);
    ui.painter().rect_filled(r, 0., color("boxDividerBg"));
}
fn overview(ui: &mut egui::Ui, d: &Overview, group: bool) {
    let top = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 116.));
    ui.painter().rect_filled(top, 0., color("boxDividerBg"));
    ui.add_space(7.);
    boost::paint_limit(
        ui,
        boosts::meter(d.level, d.count, d.current, d.next, d.mine),
        22.,
    );
    ui.add_space(21.);
    let r = item(ui, 144.);
    label(
        ui,
        r.min + vec2(22., 23.),
        tr("lng_stats_overview_title", "Общая"),
        semibold(14.),
        color("windowActiveTextFg"),
    );
    let names = [
        tr("lng_boosts_level", "Уровень"),
        tr("lng_boosts_existing", "Голосов собрано"),
        if group {
            tr("lng_boosts_premium_members", "Premium-участники")
        } else {
            tr("lng_boosts_premium_audience", "Premium-подписчики")
        },
        tr("lng_boosts_next_level", "До следующего уровня"),
    ];
    let col = (r.width() - 12.) / 2.;
    for (i, n) in [d.level, d.count, d.premium, (d.next - d.count).max(0)]
        .into_iter()
        .enumerate()
    {
        let p = r.min + vec2(22. + (i / 2) as f32 * col, 49. + (i % 2) as f32 * 50.);
        let text = crate::model::compact_count(n as u32);
        let text = if i == 2 && n > 0 {
            format!("≈{text}")
        } else {
            text
        };
        let value = label(ui, p, text, semibold(14.), color("windowFg"));
        let fg = color("windowSubTextFg");
        if i == 2 && d.percentage > 0. {
            label(
                ui,
                value.right_center() + vec2(5., 1.),
                format!("{}%", (d.percentage * 10.).round() / 10.),
                FontId::proportional(11.),
                fg,
            );
        }
        let font = FontId::proportional(11.);
        label(
            ui,
            p + vec2(0., 19.),
            elided_text(ui, names[i], font.clone(), fg, col - 16.).0,
            font,
            fg,
        );
    }
    divider(ui);
}

fn tabs(ui: &mut egui::Ui, d: &Overview, tab: &mut usize) {
    let titles = [
        counted(
            "lng_giveaway_quantity",
            d.lists[0].total,
            ["{count} голос", "{count} голоса", "{count} голосов"],
        ),
        counted(
            "lng_boosts_list_tab_gifts",
            d.lists[1].total,
            ["{count} подарок", "{count} подарка", "{count} подарков"],
        ),
    ];
    if d.lists.iter().any(|l| l.total == 0) {
        *tab = usize::from(d.lists[0].total == 0);
        section(ui, &titles[*tab]);
        return;
    }
    let bar = item(ui, 39.);
    let mut x = bar.left() + 9.;
    ui.painter().hline(
        bar.x_range(),
        bar.bottom() - 0.5,
        Stroke::new(1., color("shadowFg")),
    );
    for (i, text) in titles.into_iter().enumerate() {
        let font = semibold(13.);
        let w = ui
            .painter()
            .layout_no_wrap(text.clone(), font.clone(), Color32::WHITE)
            .size()
            .x;
        let r = Rect::from_min_size(egui::pos2(x, bar.top() + 5.), vec2(w + 18., 34.));
        let hit = ui
            .interact(r, ui.make_persistent_id(("boost-tab", i)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if hit.clicked() || hit.secondary_clicked() {
            *tab = i;
            ui.ctx().request_repaint();
        }
        let fg = color(if *tab == i {
            "windowActiveTextFg"
        } else {
            "windowSubTextFg"
        });
        label(ui, r.left_center() + vec2(9., 0.), text, font, fg);
        if *tab == i {
            ui.painter().rect_filled(
                Rect::from_min_size(r.left_bottom() + vec2(6., -3.), vec2(w + 6., 3.)),
                1.5,
                fg,
            );
        }
        x = r.right();
    }
}

pub(super) fn badge(ui: &egui::Ui, p: Pos2, n: i32) {
    let font = FontId::proportional(10.);
    let text = n.to_string();
    let width = ui
        .painter()
        .layout_no_wrap(text.clone(), font.clone(), Color32::WHITE)
        .size()
        .x
        + 22.;
    let r = Rect::from_min_size(p - vec2(0., 8.), vec2(width, 16.));
    ui.painter().rect_filled(r, 8., color("premiumButtonBg2"));
    icon(
        ui,
        p + vec2(9., 0.),
        16.,
        "boost-count",
        resource!("boosts/boost_mini2"),
        Color32::WHITE,
    );
    label(ui, p + vec2(16., 0.), text, font, Color32::WHITE);
}

fn gift_badge(ui: &egui::Ui, r: Rect, giveaway: bool) -> f32 {
    let (key, masks, fg, title) = if giveaway {
        (
            "boost-prize",
            resource!("boosts/mini_giveaway"),
            color("historyPeer4UserpicBg2"),
            tr("lng_gift_link_reason_giveaway", "Розыгрыш"),
        )
    } else {
        (
            "boost-gift",
            resource!("boosts/mini_gift"),
            color("historyPeer8UserpicBg2"),
            tr("lng_gift_link_label_gift", "Подарок"),
        )
    };
    let font = semibold(12.);
    let w = ui
        .painter()
        .layout_no_wrap(title.into(), font.clone(), fg)
        .size()
        .x
        + 30.;
    let chip = Rect::from_min_size(r.right_top() + vec2(-12. - w, 5.), vec2(w, 20.));
    ui.painter().rect_filled(chip, 10., fg.gamma_multiply(0.2));
    icon(ui, chip.left_center() + vec2(12., 0.), 16., key, masks, fg);
    label(ui, chip.left_center() + vec2(22., 0.), title, font, fg);
    chip.left() - 4.
}

pub(super) fn userpic(ui: &egui::Ui, center: Pos2, index: i64) {
    // Ui::EmptyUserpic uses a vertical gradient, including the special rows.
    let (a, b) = crate::ui::theme::avatar_gradient(index);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center, a.lerp_to_gamma(b, 0.5));
    for k in 0..48 {
        let p = egui::Vec2::angled(std::f32::consts::TAU * k as f32 / 48.);
        mesh.colored_vertex(center + p * 21., a.lerp_to_gamma(b, (1. + p.y) / 2.));
        mesh.add_triangle(0, 1 + k, 1 + (k + 1) % 48);
    }
    ui.painter().add(mesh);
}

pub(super) fn gift_pic(ui: &egui::Ui, p: Pos2, index: i64, stars: bool, specific: bool) {
    userpic(ui, p, if stars { 1 } else { index });
    if stars {
        artwork::white_credits(ui, p);
    } else if specific {
        icon(
            ui,
            p + vec2(1., 0.),
            24.,
            "boost-specific",
            resource!("limits/groups"),
            Color32::WHITE,
        );
    } else {
        icon(
            ui,
            p - vec2(0., 1.),
            24.,
            "boost-prepaid",
            resource!("boosts/filled_gift"),
            Color32::WHITE,
        );
    }
}

pub(super) fn date(ts: i32) -> String {
    let Some(d) = crate::telegram::clock::local_time(ts.into()) else {
        return String::new();
    };
    let month = crate::model::short_month(d.month() as i32).unwrap_or("");
    let mut s = format!("{} {month}", d.day());
    let today = Local::now();
    let months = (d.year() - today.year()) * 12 + d.month() as i32 - today.month() as i32;
    if d.year() != today.year() && months.abs() > 3 {
        s.push_str(&format!(" {}", d.year()));
    }
    s
}
pub(super) fn name(row: &Row) -> String {
    if let Some(Peer::User(u)) = row.user.as_deref() {
        return u.full_name();
    }
    let b = &row.boost;
    if let Some(stars) = b.stars.filter(|n| *n > 0) {
        giveaway::stars("lng_giveaway_prizes_additional_credits_amount", stars)
    } else if b.user_id.is_some() {
        tr("lng_deleted", "Удалённый аккаунт").into()
    } else if b.unclaimed {
        tr("lng_boosts_list_unclaimed", "Не получено").into()
    } else {
        tr("lng_boosts_list_pending", "Доступно").into()
    }
}

fn entry(ui: &mut egui::Ui, app: &App, row: &Row, tab: usize) -> bool {
    let r = item(ui, 52.);
    if !ui.is_rect_visible(r) {
        return false;
    }
    let b = &row.boost;
    let hit = row_hit(ui, r, ("boost", tab, &b.id));
    let p = r.min + vec2(39., 25.);
    let stars = b.stars.unwrap_or_default() > 0;
    let private = app.ayu.streamer_mode && b.user_id.is_some();
    let title = if private {
        "•••••".into()
    } else {
        name(row)
    };
    if let Some(id) = b.user_id {
        if !private {
            app.request_avatar(id);
        }
        widgets::avatar(
            ui,
            Rect::from_center_size(p, Vec2::splat(42.)),
            if private { None } else { app.avatar_for(id) },
            &title,
            id,
        );
    } else if stars {
        gift_pic(ui, p, 1, true, false);
    } else {
        userpic(ui, p, if b.unclaimed { 3 } else { 4 });
        if b.unclaimed {
            icon(
                ui,
                p,
                24.,
                "boost-unclaimed",
                resource!("boosts/boost_unclaimed"),
                Color32::WHITE,
            );
        } else {
            icon(
                ui,
                p,
                24.,
                "boost-unknown",
                resource!("boosts/boost_unknown"),
                Color32::WHITE,
            );
        }
    }
    let status = if b.user_id.is_some() || stars {
        tr("lng_boosts_list_status", "действует до {date}").replace("{date}", &date(b.expires))
    } else {
        format!(
            "{} • {}",
            counted("lng_months_tiny", row.months() as usize, ["{count}м"; 3]),
            date(b.date)
        )
    };
    let edge = if (b.gift || b.giveaway) && !stars {
        gift_badge(ui, r, b.giveaway)
    } else {
        r.right() - 12.
    };
    let multiple = b.multiplier.filter(|n| *n > 0);
    let start = r.min + vec2(70., 16.);
    let max = edge - start.x - if multiple.is_some() { 44. } else { 0. };
    let fg = color("windowFg");
    let name = label(
        ui,
        start,
        elided_text(ui, &title, semibold(13.), fg, max).0,
        semibold(13.),
        fg,
    );
    if let Some(n) = multiple {
        badge(ui, name.right_center() + vec2(4., -1.), n);
    }
    let font = FontId::proportional(12.);
    let grey = color("windowSubTextFg");
    label(
        ui,
        start + vec2(0., 20.),
        elided_text(ui, &status, font.clone(), grey, r.width() - 84.).0,
        font,
        grey,
    );
    hit.clicked()
}

fn prepaid_rows(ui: &mut egui::Ui, rows: &[Prepaid], click: &mut Option<Click>) {
    if rows.is_empty() {
        return;
    }
    section(
        ui,
        tr("lng_boosts_prepaid_giveaway_title", "Оплаченные розыгрыши"),
    );
    for row in rows {
        let r = item(ui, 52.);
        if row_hit(ui, r, ("prepaid", row.id)).clicked() {
            *click = Some(Click::Create(Some(*row)));
        }
        gift_pic(ui, r.min + vec2(39., 25.), row.id, row.stars > 0, false);
        let n = row.count.max(0) as usize;
        let (title, subtitle) = if row.stars > 0 {
            (
                tr("lng_boosts_prepaid_giveaway_single", "Оплаченный розыгрыш").to_owned(),
                counted(
                    "lng_boosts_prepaid_giveaway_credits_status",
                    n,
                    [
                        "{amount} для {count} победителя",
                        "{amount} для {count} победителей",
                        "{amount} для {count} победителей",
                    ],
                )
                .replace(
                    "{amount}",
                    &giveaway::stars("lng_prize_credits_amount", row.stars),
                ),
            )
        } else {
            (
                counted(
                    "lng_boosts_prepaid_giveaway_quantity",
                    n,
                    ["{count} Telegram Premium"; 3],
                ),
                counted(
                    "lng_boosts_prepaid_giveaway_moths",
                    row.months.max(0) as usize,
                    [
                        "Подписки на {count} месяц",
                        "Подписки на {count} месяца",
                        "Подписки на {count} месяцев",
                    ],
                ),
            )
        };
        let name = label(
            ui,
            r.min + vec2(70., 16.),
            title,
            semibold(13.),
            color("windowFg"),
        );
        badge(ui, name.right_center() + vec2(4., 0.), row.boosts);
        label(
            ui,
            r.min + vec2(70., 36.),
            subtitle,
            FontId::proportional(12.),
            color("windowSubTextFg"),
        );
    }
    ui.add_space(6.);
    hint(
        ui,
        tr(
            "lng_boosts_prepaid_giveaway_title_subtext",
            "Выберите уже оплаченный розыгрыш, чтобы настроить его.",
        ),
    );
    ui.add_space(6.);
}
pub(super) fn body(
    ui: &mut egui::Ui,
    app: &mut App,
    d: &Overview,
    tab: &mut usize,
    group: bool,
    busy: bool,
) -> Option<Click> {
    let mut click = None;
    overview(ui, d, group);
    prepaid_rows(ui, &d.prepaid, &mut click);
    if d.lists.iter().any(|l| l.total > 0) {
        tabs(ui, d, tab);
        ui.add_space(7.);
        let list = &d.lists[*tab];
        for (i, row) in list.rows.iter().enumerate() {
            if entry(ui, app, row, *tab) && !busy {
                click = Some(Click::Row(i));
            }
        }
        if list.next.is_some() && list.remaining() > 0 {
            let text = counted(
                if *tab == 0 {
                    "lng_boosts_show_more_boosts"
                } else {
                    "lng_boosts_show_more_gifts"
                },
                list.remaining(),
                [
                    "Показать ещё {count} голос",
                    "Показать ещё {count} голоса",
                    "Показать ещё {count} голосов",
                ],
            );
            let r = item(ui, 42.);
            if busy {
                egui::Spinner::new()
                    .size(18.)
                    .paint_at(ui, Rect::from_center_size(r.center(), Vec2::splat(18.)));
            } else {
                if row_hit(ui, r, "load-boosts").clicked() {
                    click = Some(Click::Load);
                }
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    text,
                    semibold(13.),
                    color("windowActiveTextFg"),
                );
            }
        }
        ui.add_space(9.);
        hint(
            ui,
            if group {
                tr(
                    "lng_boosts_list_subtext_group",
                    "Голоса этих пользователей сейчас отданы Вашей группе.",
                )
            } else {
                tr(
                    "lng_boosts_list_subtext",
                    "Голоса этих пользователей сейчас отданы Вашему каналу.",
                )
            },
        );
    }
    if !d.link.is_empty() {
        section(ui, tr("lng_boosts_link_title", "Ссылка для голосования"));
        let field = item(ui, 42.).shrink2(vec2(22., 0.));
        let hit = ui
            .interact(field, ui.make_persistent_id("boost-link"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(
            field,
            4.,
            color(if hit.is_pointer_button_down_on() {
                "windowBgOver"
            } else {
                "boxDividerBg"
            }),
        );
        let text = elided_text(
            ui,
            d.link.trim_start_matches("https://"),
            FontId::proportional(13.),
            color("windowFg"),
            field.width() - 20.,
        )
        .0;
        ui.painter().text(
            field.center(),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(13.),
            color("windowFg"),
        );
        if hit.clicked() {
            click = Some(Click::Copy);
        }
        ui.add_space(12.);
        match direct::buttons(ui) {
            Some(direct::Link::Copy) => click = Some(Click::Copy),
            Some(direct::Link::Share) => click = Some(Click::Share),
            _ => (),
        }
        ui.add_space(18.);
        hint(
            ui,
            if group {
                tr(
                    "lng_boosts_link_subtext_group",
                    "Поделитесь этой ссылкой с участниками группы, чтобы собрать больше голосов.",
                )
            } else {
                tr(
                    "lng_boosts_link_subtext",
                    "Поделитесь этой ссылкой с подписчиками, чтобы собрать больше голосов.",
                )
            },
        );
    }
    if d.limits.purchase {
        ui.add_space(6.);
        let r = item(ui, 34.);
        if row_hit(ui, r, "get-boosts").clicked() && !busy {
            click = Some(Click::Create(None));
        }
        let fg = color("windowActiveTextFg");
        icon(
            ui,
            r.left_center() + vec2(32., 0.),
            24.,
            "boost-get-premium",
            resource!("menu/gift_premium"),
            fg,
        );
        label(
            ui,
            r.left_center() + vec2(62., 0.),
            tr("lng_boosts_get_boosts", "Голоса в обмен на подарки"),
            FontId::proportional(14.),
            fg,
        );
        ui.add_space(6.);
        hint(
            ui,
            if group {
                tr(
                    "lng_boosts_get_boosts_subtext_group",
                    "Подарите Telegram Premium участникам группы — и получите больше голосов.",
                )
            } else {
                tr(
                    "lng_boosts_get_boosts_subtext",
                    "Подарите Telegram Premium своим подписчикам — и получите больше голосов.",
                )
            },
        );
    }
    ui.add_space(6.);
    click
}

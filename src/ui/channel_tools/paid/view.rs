//! Geometry from ui/effects/premium.style and payments_reaction_box.cpp.
use super::*;
use crate::ui::{assets, channel_tools::resource, controls, paint_icon};

const WIDTH: f32 = 364.;
const GOLD: &str = "creditsBg3";
fn dots(maximum: i32) -> Vec<(f64, i32)> {
    let limit = maximum.max(2);
    let mut points = vec![(0., 1)];
    match limit {
        2..=40 => {}
        41..=300 => points.push((0.25, 10)),
        301..=600 => points.extend([(0.125, 10), (0.5, 100)]),
        601..=1900 => points.extend([(0.125, 10), (1. / 3., 100)]),
        1901..=10000 => points.extend([(0.125, 10), (1. / 3., 100), (2. / 3., 1000)]),
        _ => points.extend([(0.1, 10), (1. / 6., 100), (1. / 3., 1000)]),
    }
    points.push((1., limit));
    points
}
pub(super) fn value(max: i32, f: f64) -> i32 {
    if max <= 1 {
        return 1;
    }
    let f = f.clamp(0., 1.);
    for pair in dots(max).windows(2) {
        let (a, left) = pair[0];
        let (b, right) = pair[1];
        if f <= b {
            return (left as f64 + (right - left) as f64 * (f - a) / (b - a)).round() as i32;
        }
    }
    max
}
pub(super) fn ratio(max: i32, v: i32) -> f64 {
    if max <= 1 {
        return 0.;
    }
    let v = v.clamp(1, max);
    for pair in dots(max).windows(2) {
        let (a, left) = pair[0];
        let (b, right) = pair[1];
        if v <= right {
            return a + (b - a) * f64::from(v - left) / f64::from(right - left);
        }
    }
    1.
}
fn fmt(value: i64) -> String {
    let raw = value.to_string();
    let mut out = String::new();
    for (i, c) in raw.chars().enumerate() {
        if i > 0 && (raw.len() - i) % 3 == 0 {
            out.push('\u{202f}')
        }
        out.push(c);
    }
    out
}
pub(super) enum Choice {
    Stay,
    Close,
    Pay,
    Profile(usize),
}

fn hit(ui: &egui::Ui, rect: Rect, tag: impl std::hash::Hash + std::fmt::Debug) -> egui::Response {
    ui.interact(rect, ui.scope_id().with(tag), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}
fn dot(ui: &egui::Ui, c: Pos2, r: f32, bg: Color32) {
    ui.painter().circle_filled(c, r, bg);
}
fn panel(ui: &egui::Ui, rect: Rect, r: u8, bg: Color32) {
    ui.painter().rect_filled(rect, r, bg);
}
fn white_star(ui: &egui::Ui, p: Pos2, s: f32) {
    settings_store::premium_star(ui, Rect::from_center_size(p, vec2(s, s)), true);
}
fn sparkles(ui: &egui::Ui, zone: Rect, gold: Color32, n: usize) {
    if !crate::ui::power::effective(ui.ctx()).interface {
        return;
    }
    let now = ui.input(|i| i.time) as f32;
    let p = ui.painter().with_clip_rect(zone.intersect(ui.clip_rect()));
    for k in 1..=n {
        let phase = (now * 0.31 + (k * 31 % 53) as f32 / 53.).fract();
        let x = ((k * 17 % 67) as f32 / 67. + now * 0.016).fract();
        let y = 1. - phase;
        let at = zone.min + vec2(zone.width() * x, zone.height() * y);
        let opacity = (phase * std::f32::consts::PI).sin();
        let ink = if k % 3 == 1 { Color32::WHITE } else { gold };
        let ink = ink.gamma_multiply(opacity * 0.8);
        let d = if k % 5 == 0 { 1.8 } else { 0.8 };
        p.circle_filled(at, d * 0.64, ink);
        if d > 1. {
            p.line_segment([at - vec2(0., d), at + vec2(0., d)], Stroke::new(1., ink));
            p.line_segment([at - vec2(d, 0.), at + vec2(d, 0.)], Stroke::new(1., ink));
        }
    }
    ui.ctx().request_repaint_after(Duration::from_millis(40));
}

fn slider(ui: &egui::Ui, area: Rect, d: &mut Chooser) {
    let track = Rect::from_min_max(
        area.min + vec2(24., 106.),
        pos2(area.right() - 24., area.top() + 122.),
    );
    let hit = ui
        .interact(
            track.expand2(vec2(0., 4.)),
            ui.scope_id().with("amount"),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if (hit.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()) || hit.clicked())
        && let Some(p) = hit.interact_pointer_pos()
    {
        let fraction = (p.x - track.left() - 8.) / (track.width() - 16.).max(1.);
        let next = value(d.options.maximum, f64::from(fraction));
        d.moved |= next != d.amount;
        d.amount = next;
    }
    let x = track.left() + 8. + (track.width() - 16.) * ratio(d.options.maximum, d.amount) as f32;
    let gold = color(GOLD);
    let thumb = pos2(x, track.center().y);
    panel(ui, track, 8, color("windowBgOver"));
    let filled = Rect::from_min_max(track.min, pos2(x + 8., track.bottom()));
    panel(ui, filled, 8, gold);
    ui.painter()
        .rect_stroke(track, 8, Stroke::new(2., gold), egui::StrokeKind::Inside);
    sparkles(ui, track.shrink(2.), gold, 57);
    dot(ui, thumb, 8., gold);
    dot(ui, thumb, 6., color("windowBgOver"));
    let number = ui.painter().layout_no_wrap(
        fmt(d.amount as i64),
        FontId::proportional(16.),
        Color32::WHITE,
    );
    let w = number.size().x + 44.;
    let cx = x.clamp(
        track.left() + w * 0.5,
        (track.right() - w * 0.5).max(track.left() + w * 0.5),
    );
    let b = Rect::from_center_size(pos2(cx, area.top() + 74.), vec2(w, 32.));
    let bx = x.clamp(b.left() + 11., b.right() - 11.);
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            pos2(bx - 9., b.bottom() - 3.),
            pos2(x, b.bottom() + 6.),
            pos2(bx + 9., b.bottom() - 3.),
        ],
        gold,
        Stroke::NONE,
    ));
    panel(ui, b, 16, gold);
    sparkles(ui, b.expand(12.), gold, 25);
    white_star(ui, b.left_center() + vec2(19., 0.), 18.);
    ui.painter().galley(
        b.left_center() + vec2(32., -number.size().y / 2.),
        number,
        Color32::WHITE,
    );
}

fn label(
    ui: &egui::Ui,
    text: &str,
    width: f32,
    align: egui::Align,
    ink: Color32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width;
    job.halign = align;
    for (index, part) in text.split("**").enumerate() {
        if !part.is_empty() {
            let font = if index % 2 == 1 {
                semibold(13.)
            } else {
                FontId::proportional(13.)
            };
            job.append(
                &part.replace("*\u{2060}", "*"),
                0.,
                egui::TextFormat {
                    font_id: font,
                    color: ink,
                    line_height: Some(18.),
                    ..Default::default()
                },
            );
        }
    }
    ui.painter().layout_job(job)
}

fn name(d: &Chooser, app: &App, id: i64) -> String {
    if id == 0 {
        return tr("lng_paid_react_anonymous", "Аноним").into();
    }
    if id == app.account.id {
        return app
            .account
            .name
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .into();
    }
    if let Some(peer) = d
        .options
        .people
        .iter()
        .find(|p| p.id().bot_api_dialog_id() == Some(id))
    {
        return match peer {
            grammers_client::peer::Peer::User(user) => user
                .first_name()
                .map(str::to_owned)
                .unwrap_or_else(|| user.full_name()),
            _ => peer.name().unwrap_or_default().to_owned(),
        };
    }
    app.chats
        .iter()
        .chain(&app.archived_chats)
        .find(|c| c.id == id)
        .map(|c| c.title.clone())
        .unwrap_or_else(|| tr("lng_deleted", "Удалённый аккаунт").into())
}
fn avatar(ui: &mut egui::Ui, app: &App, id: i64, label: &str, rect: Rect) {
    if id != 0 {
        widgets::avatar(ui, rect, app.avatar_for(id), label, id);
        return;
    }
    // EmptyUserpic::PaintHiddenAuthor
    let side = rect.width();
    let r = side * 0.5;
    let mut mesh = egui::Mesh::default();
    for j in 0..=32 {
        let angle = j as f32 * std::f32::consts::TAU / 32.;
        let point = rect.center() + r * vec2(angle.cos(), angle.sin());
        let fg = color("premiumButtonBg2")
            .lerp_to_gamma(color("premiumButtonBg3"), (point.y - rect.top()) / side);
        mesh.colored_vertex(point, fg);
        if j >= 2 {
            mesh.add_triangle(0, j - 1, j)
        }
    }
    ui.painter().add(mesh);
    let mask =
        assets::load_adaptive_mask(ui.ctx(), "react-hidden", resource!("dialogs/avatar_hidden"));
    let size = mask.size_vec2() / ui.ctx().pixels_per_point().ceil().clamp(1., 3.);
    paint_icon(
        ui.painter(),
        &mask,
        Rect::from_center_size(rect.center(), size * (side / 46.)),
        color("premiumButtonFg"),
    );
}

fn sender_menu(response: &egui::Response, app: &App, d: &mut Chooser) {
    egui::Popup::menu(response)
        .at_pointer_fixed()
        .width(240.)
        .frame(crate::ui::history_menu::history_popup_frame())
        .style(crate::ui::history_menu::menu_style)
        .show(|ui| {
            ui.set_width(240.);
            ui.spacing_mut().item_spacing.y = 0.;
            egui::ScrollArea::vertical()
                .max_height(345.)
                .show(ui, |ui| {
                    for sender in &d.options.send_as {
                        let enabled = !sender.premium_required || app.account.premium;
                        let label = if sender.id == app.account.id {
                            app.account.name.clone()
                        } else {
                            name(d, app, sender.id)
                        };
                        let (r, hit) = ui.allocate_exact_size(
                            vec2(240., 40.),
                            if enabled {
                                Sense::click()
                            } else {
                                Sense::hover()
                            },
                        );
                        if enabled && hit.hovered() {
                            panel(ui, r, 0, color("windowBgOver"))
                        }
                        avatar(
                            ui,
                            app,
                            sender.id,
                            &label,
                            Rect::from_center_size(
                                r.left_center() + vec2(28., 0.),
                                Vec2::splat(28.),
                            ),
                        );
                        let ink = color(if enabled {
                            "windowFg"
                        } else {
                            "windowSubTextFg"
                        });
                        let font = FontId::proportional(13.);
                        let (label, _) = crate::ui::appearance::elided_text(
                            ui,
                            &label,
                            font.clone(),
                            ink,
                            r.width() - 86.,
                        );
                        ui.painter().text(
                            r.left_center() + vec2(52., 0.),
                            Align2::LEFT_CENTER,
                            label,
                            font,
                            ink,
                        );
                        let pos = r.right_center() - vec2(21., 0.);
                        if sender.id == d.shown {
                            ui.painter().add(egui::Shape::line(
                                vec![pos - vec2(6., 0.), pos + vec2(-2., 4.), pos + vec2(6., -4.)],
                                Stroke::new(1.7, color("windowActiveTextFg")),
                            ));
                        } else if !enabled {
                            settings_store::premium_star(
                                ui,
                                Rect::from_center_size(pos, Vec2::splat(16.)),
                                false,
                            );
                        }
                        if enabled
                            && hit
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                        {
                            d.named = sender.id;
                            d.shown = sender.id;
                            ui.close()
                        }
                    }
                });
        });
}

fn leaders(ui: &mut egui::Ui, box_rect: Rect, app: &App, d: &mut Chooser, offset: f32) -> Choice {
    let rows = d.top();
    if rows.is_empty() {
        return Choice::Stay;
    }
    let top = box_rect.center_top() + vec2(0., offset);
    let title = ui.painter().layout_no_wrap(
        tr("lng_paid_react_top_title", "Лидеры").into(),
        semibold(13.),
        color("windowActiveTextFg"),
    );
    let badge = Rect::from_center_size(top + vec2(0., 246.), vec2(title.size().x + 26., 27.));
    panel(
        ui,
        badge,
        14,
        color("windowActiveTextFg").gamma_multiply(0.13),
    );
    ui.painter().galley(
        badge.center() - title.size() * 0.5,
        title,
        color("windowActiveTextFg"),
    );
    let cell = (box_rect.width() / 4.).floor();
    let mut choice = Choice::Stay;
    let n = rows.len();
    for (i, (id, count, mine)) in rows.into_iter().enumerate() {
        let header = top + vec2(((i as f32 + 0.5 - n as f32 * 0.5) * cell).floor(), 279.);
        let face = Rect::from_center_size(header + vec2(0., 21.), Vec2::splat(42.));
        let entry = Rect::from_center_size(header + vec2(0., 32.), vec2(cell, 65.));
        let label = name(d, app, id);
        avatar(ui, app, id, &label, face);
        let amount =
            ui.painter()
                .layout_no_wrap(fmt(i64::from(count)), semibold(11.), Color32::WHITE);
        let mark =
            Rect::from_center_size(header + vec2(0., 39.5), vec2(amount.size().x + 23., 15.));
        panel(ui, mark, 8, color(GOLD));
        white_star(ui, mark.left_center() + vec2(9., 0.), 11.);
        ui.painter().galley(
            mark.left_center() + vec2(17., -amount.size().y * 0.5),
            amount,
            Color32::WHITE,
        );
        let ink = color("windowFg");
        let font = FontId::proportional(13.);
        let (shown, _) =
            crate::ui::appearance::elided_text(ui, &label, font.clone(), ink, cell - 12.);
        ui.painter().text(
            header + vec2(0., 56.),
            Align2::CENTER_CENTER,
            shown,
            font,
            ink,
        );
        if id != 0 {
            if mine && d.options.send_as.len() > 1 {
                let p = header + vec2(19., 4.);
                dot(ui, p, 8., color("activeButtonBg"));
                ui.painter().add(egui::Shape::line(
                    vec![p - vec2(3., 1.), p + vec2(0., 2.), p + vec2(3., -1.)],
                    Stroke::new(1.4, color("activeButtonFg")),
                ));
                let response = hit(ui, entry, "select-sender");
                sender_menu(&response, app, d);
            } else if !mine
                && let Some(pos) = d
                    .options
                    .people
                    .iter()
                    .position(|p| p.id().bot_api_dialog_id() == Some(id))
                && hit(ui, entry, ("leader", i)).clicked()
            {
                choice = Choice::Profile(pos)
            }
        }
    }
    choice
}

fn agreement(ui: &egui::Ui, width: f32) -> (std::sync::Arc<egui::Galley>, std::ops::Range<usize>) {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width;
    let text = tr(
        "lng_paid_react_agree",
        "Отправляя звёзды, Вы принимаете {link} их покупки и использования.",
    );
    let link = tr("lng_paid_react_agree_link", "условия");
    let (first, last) = text.split_once("{link}").unwrap_or((text, ""));
    for (part, ink) in [
        (first, "windowSubTextFg"),
        (link, "windowActiveTextFg"),
        (last, "windowSubTextFg"),
    ] {
        job.append(
            part,
            0.,
            egui::TextFormat {
                font_id: FontId::proportional(13.),
                line_height: Some(18.),
                color: color(ink),
                ..Default::default()
            },
        );
    }
    let from = first.chars().count();
    (
        ui.painter().layout_job(job),
        from..from + link.chars().count(),
    )
}

fn terms(
    ui: &egui::Ui,
    rect: Rect,
    g: std::sync::Arc<egui::Galley>,
    range: std::ops::Range<usize>,
) {
    panel(ui, rect, 0, color("boxDividerBg"));
    let pos = rect.min + vec2(22., 10.);
    let mut pressed = false;
    for i in range {
        let start = g.pos_from_cursor(egui::text::CCursor::new(i));
        let end = g.pos_from_cursor(egui::text::CCursor::new(i + 1));
        let bounds = if start.top() == end.top() {
            start.union(end)
        } else {
            Rect::from_min_max(start.min, pos2(rect.width() - 44., start.bottom()))
        };
        pressed |= hit(ui, bounds.translate(pos.to_vec2()), ("terms", i)).clicked();
    }
    ui.painter().galley(pos, g, color("windowSubTextFg"));
    if pressed {
        ui.ctx()
            .open_url(egui::OpenUrl::new_tab("https://telegram.org/tos/stars"))
    }
}

fn pay(ui: &egui::Ui, area: Rect, d: &Chooser) -> bool {
    let button = Rect::from_min_max(
        area.left_bottom() + vec2(22., -64.),
        area.right_bottom() - vec2(22., 22.),
    );
    let response = hit(ui, button, "send");
    panel(
        ui,
        button,
        21,
        color(if response.is_pointer_button_down_on() {
            "activeButtonBgRipple"
        } else if response.hovered() {
            "activeButtonBgOver"
        } else {
            "activeButtonBg"
        }),
    );
    let ink = color("activeButtonFg");
    let (a, b) = tr("lng_paid_react_send", "Отправить {price}")
        .split_once("{price}")
        .unwrap_or(("Отправить ", ""));
    let left = ui.painter().layout_no_wrap(a.into(), semibold(14.), ink);
    let right = ui.painter().layout_no_wrap(
        format!("{}{b}", fmt(i64::from(d.amount))),
        semibold(14.),
        ink,
    );
    let x = button.center().x - (left.size().x + right.size().x + 21.) * 0.5;
    let y = button.center().y;
    let middle = x + left.size().x;
    ui.painter()
        .galley(pos2(x, y - left.size().y * 0.5), left, ink);
    white_star(ui, pos2(middle + 9., y), 16.);
    ui.painter()
        .galley(pos2(middle + 21., y - right.size().y * 0.5), right, ink);
    response.clicked()
}

pub(super) fn show(root: &egui::Ui, app: &App, d: &mut Chooser) -> Choice {
    let screen = crate::ui::window::body_rect(root);
    let width = WIDTH.min(screen.width() - 8.).max(200.);
    let n = d.mine() as usize;
    let about = if n != 0 {
        counted(
            "lng_paid_react_already",
            n,
            [
                "Вы отправили **{count} звезду** в поддержку этой публикации.",
                "Вы отправили **{count} звезды** в поддержку этой публикации.",
                "Вы отправили **{count} звёзд** в поддержку этой публикации.",
            ],
        )
    } else {
        tr(
            "lng_paid_react_about",
            "Выберите количество **звёзд** для отправки {channel} в поддержку этой публикации.",
        )
        .replace(
            "{channel}",
            &format!("**{}**", d.channel.replace('*', "*\u{2060}")),
        )
    };
    let desc = label(
        root,
        &about,
        width - 44.,
        egui::Align::Center,
        color("boxTextFg"),
    );
    let shift = desc.size().y.max(36.) - 36.;
    let delta = shift + if d.top().is_empty() { 0. } else { 144. };
    let (agreement, link) = agreement(root, width - 44.);
    let hint_height = agreement.size().y.max(36.) + 24.;
    let height = 339. + hint_height + delta;
    let visible_height = height.min((screen.height() - 12.).max(90.));
    let id = egui::Id::unique(("star-reaction", d.key));
    let mut result = Choice::Stay;
    let response = egui::Modal::new(id)
        .area(
            egui::Modal::default_area(id)
                .default_size(vec2(width, visible_height))
                .constrain_to(screen)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO),
        )
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(root.ctx(), |ui| {
            ui.set_width(width);
            ui.set_height(visible_height);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            egui::ScrollArea::vertical()
                .max_height(visible_height)
                .show(ui, |ui| {
                    let (area, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                    ui.painter().text(
                        area.min + vec2(20., 20.),
                        Align2::LEFT_CENTER,
                        tr("lng_credits_summary_balance", "Баланс"),
                        FontId::proportional(13.),
                        color("windowFg"),
                    );
                    settings_store::affiliate_star(
                        ui,
                        Rect::from_center_size(area.min + vec2(28., 38.), Vec2::splat(16.)),
                    );
                    let balance = if app.channel_tools.paid.reserved() > 0 {
                        fmt(d.available(app))
                    } else {
                        d.options.balance.clone()
                    };
                    ui.painter().text(
                        area.min + vec2(40., 38.),
                        Align2::LEFT_CENTER,
                        balance,
                        semibold(14.),
                        color("windowFg"),
                    );
                    slider(ui, area, d);
                    ui.painter().text(
                        area.center_top() + vec2(0., 157.),
                        Align2::CENTER_CENTER,
                        tr("lng_paid_react_title", "Звёздная реакция"),
                        semibold(16.),
                        color("boxTextFg"),
                    );
                    ui.painter().galley(
                        area.center_top() + vec2(0., 170.),
                        desc,
                        color("boxTextFg"),
                    );
                    result = leaders(ui, area, app, d, shift);
                    let text = ui.painter().layout_no_wrap(
                        tr(
                            "lng_paid_react_show_in_top",
                            "Показывать меня среди лидеров",
                        )
                        .into(),
                        FontId::proportional(13.),
                        color("windowFg"),
                    );
                    let row = Rect::from_center_size(
                        area.center_top() + vec2(0., 233. + delta),
                        vec2(text.size().x + 34., 40.),
                    );
                    let check = hit(ui, row, "privacy");
                    if check.clicked() {
                        d.shown = if d.shown == 0 { d.named } else { 0 }
                    }
                    controls::check_with_id(
                        ui,
                        check.id,
                        Rect::from_center_size(row.left_center() + vec2(11., 0.), Vec2::splat(22.)),
                        d.shown != 0,
                        check.hovered(),
                    );
                    ui.painter().galley(
                        row.left_center() + vec2(34., -text.size().y / 2.),
                        text,
                        color("windowFg"),
                    );
                    terms(
                        ui,
                        Rect::from_min_size(
                            area.min + vec2(0., 253. + delta),
                            vec2(width, hint_height),
                        ),
                        agreement,
                        link,
                    );
                    if pay(ui, area, d) {
                        result = Choice::Pay
                    }
                    let cross = Rect::from_center_size(
                        area.right_top() + vec2(-24., 24.),
                        Vec2::splat(48.),
                    );
                    let close = hit(ui, cross, "close");
                    let ink = color(if close.hovered() {
                        "boxTitleCloseFgOver"
                    } else {
                        "boxTitleCloseFg"
                    });
                    for s in [-1., 1.] {
                        ui.painter().line_segment(
                            [
                                cross.center() - vec2(6., 6. * s),
                                cross.center() + vec2(6., 6. * s),
                            ],
                            Stroke::new(1.5, ink),
                        );
                    }
                    if close.clicked() {
                        result = Choice::Close
                    }
                });
        });
    if response.should_close() {
        Choice::Close
    } else {
        result
    }
}

pub(super) fn toast(root: &egui::Ui, b: &Batch) -> bool {
    let now = Instant::now();
    let left = b.deadline.saturating_duration_since(now);
    if left.is_zero() {
        return false;
    }
    let k = b.count as usize;
    let title = if b.shown == 0 {
        counted(
            "lng_paid_react_toast_anonymous",
            k,
            [
                "Звезда отправлена анонимно!",
                "Звёзды отправлены анонимно!",
                "Звёзды отправлены анонимно!",
            ],
        )
    } else {
        counted(
            "lng_paid_react_toast",
            k,
            [
                "Звезда отправлена!",
                "Звёзды отправлены!",
                "Звёзды отправлены!",
            ],
        )
    };
    let desc = counted(
        "lng_paid_react_toast_text",
        k,
        [
            "Вы отправили **{count} звезду**.",
            "Вы отправили **{count} звезды**.",
            "Вы отправили **{count} звёзд**.",
        ],
    );
    let mut undo = false;
    let screen = crate::ui::window::body_rect(root);
    let id = egui::Id::unique(("paid-reaction-undo", b.key));
    egui::Area::new(id)
        .order(egui::Order::Foreground)
        .constrain_to(screen)
        .anchor(Align2::CENTER_BOTTOM, vec2(0., -68.))
        .movable(false)
        .show(root.ctx(), |ui| {
            let ink = color("toastFg");
            let undo_text = ui.painter().layout_no_wrap(
                tr("lng_paid_react_undo", "Отменить").into(),
                semibold(13.),
                color("windowActiveTextFg"),
            );
            let skip = 62. + undo_text.size().x;
            let text = label(
                ui,
                &format!("**{title}**\n{desc}"),
                (380f32.min(screen.width() - 8.) - skip).max(70.),
                egui::Align::Min,
                ink,
            );
            let (r, _) = ui.allocate_exact_size(text.size() + vec2(skip, 25.), Sense::hover());
            panel(ui, r, 8, color("toastBg"));
            ui.painter().galley(r.min + vec2(19., 13.), text, ink);
            let action =
                Rect::from_min_max(pos2(r.right() - undo_text.size().x - 36., r.top()), r.max);
            let response = hit(ui, action, "undo");
            ui.painter().galley(
                action.center() - undo_text.size() * 0.5,
                undo_text,
                color("windowActiveTextFg"),
            );
            undo = response.clicked();
            let at = action.left_center() - vec2(8., 0.);
            let fraction = (left.as_secs_f32() / UNDO.as_secs_f32()).min(1.);
            let points = (0..=40)
                .map(|i| {
                    let a = std::f32::consts::TAU * (i as f32 * fraction / 40. - 0.25);
                    at + vec2(a.cos(), a.sin()) * 8.
                })
                .collect();
            ui.painter()
                .add(egui::Shape::line(points, Stroke::new(1.5, ink)));
            ui.painter().text(
                at,
                Align2::CENTER_CENTER,
                left.as_secs_f32().ceil().to_string(),
                semibold(10.),
                ink,
            );
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        });
    undo
}

//! UI::AboutCocoonBox, with the logos and button artwork from the desktop client.
use super::RAyugramApp as App;
use crate::ui::{
    appearance,
    assets::{self, paint_icon},
    calls::join,
    peer_info, power, rich_text, scroll,
    theme::{color, semibold},
};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};
use std::{sync::Arc, time::Duration};

const START: Color32 = Color32::from_rgb(0x68, 0xc9, 0xff);
const END: Color32 = Color32::from_rgb(0xcb, 0x57, 0xff);
const MENTION: &str = "tg://resolve?domain=cocoon";
const DOMAIN: &str = "https://cocoon.org";
const DIRECT: &str = "https://t.me/cocoon?direct";

fn artwork(ui: &Ui) -> [egui::TextureHandle; 3] {
    let key = egui::Id::unique("about-cocoon-art");
    if let Some(loaded) = ui.data(|d| d.get_temp(key)) {
        return loaded;
    }
    let logo = image::load_from_memory(include_bytes!(
        "../../../.upstream/AyuGramDesktop/Telegram/Resources/art/cocoon.webp"
    ))
    .expect("vendored cocoon.webp")
    .to_rgba8();
    let loaded = [
        assets::load_image(ui.ctx(), "about-cocoon", logo),
        assets::load_mask(
            ui.ctx(),
            "about-cocoon-close",
            include_bytes!(
                "../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/box_button_close.png"
            ),
        ),
        assets::load_svg_mask(
            ui.ctx(),
            "about-cocoon-done",
            include_bytes!(
                "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/limits/filled_understood.svg"
            ),
            20,
        ),
    ];
    ui.data_mut(|d| d.insert_temp(key, loaded.clone()));
    loaded
}

// RadialInside, 50 four-point stars with a 12-colour palette. Keep one small
// mesh for the cover. No animation frame requests when the effect is paused.
fn particles(ui: &Ui, rect: Rect) {
    let animating = power::effective(ui.ctx()).interface;
    let elapsed = if animating {
        ui.ctx().request_repaint_after(Duration::from_millis(16));
        ui.input(|i| i.time as f32)
    } else {
        0.
    };
    let mut seed = 0x15ad8efbu32;
    let mut unit = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 24) as f32 / 255.
    };
    let mut mesh = egui::Mesh::default();
    for _ in 0..50 {
        let mut point = vec2(unit() - 0.5, unit() - 0.5);
        let size = 4. * (0.3 + 0.7 * unit());
        let angle = (unit() * 2. + (unit() - 0.5) * elapsed) * std::f32::consts::PI;
        let alpha = 0.3 + unit() * 0.7;
        let velocity =
            -Vec2::angled(unit() * std::f32::consts::TAU) * ((0.3 + unit() * 0.5) * 0.05);
        let ink = START
            .lerp_to_gamma(END, (unit() * 11.).round() / 11.)
            .linear_multiply(alpha);
        let edge = |x: f32, v: f32| {
            if v > 0. {
                (0.6 - x) / v
            } else if v < 0. {
                (-0.6 - x) / v
            } else {
                f32::INFINITY
            }
        };
        let first = edge(point.x, velocity.x).min(edge(point.y, velocity.y));
        if elapsed > first {
            let cycle = 0.6 / velocity.abs().max_elem();
            point = velocity * ((elapsed - first) % cycle);
        } else {
            point += velocity * elapsed;
        }
        let at = rect.center() + point * rect.size();
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(at, ink);
        for i in 0..8 {
            let radius = if i % 2 == 0 { size } else { size * 0.4 };
            mesh.colored_vertex(
                at + Vec2::angled(angle + i as f32 * std::f32::consts::FRAC_PI_4) * radius,
                ink,
            );
            mesh.add_triangle(base, base + 1 + i, base + 1 + (i + 1) % 8);
        }
    }
    ui.painter().add(mesh);
}

fn cover(ui: &mut Ui, top: Rect, logo: &egui::TextureHandle) {
    peer_info::gradient(
        ui,
        top,
        Color32::from_rgb(9, 22, 67),
        Color32::from_rgb(6, 17, 41),
    );
    let painter = ui.painter_at(top);
    let icon = Rect::from_center_size(top.center_top() + vec2(0., 80.), Vec2::splat(96.));
    particles(ui, icon.expand(38.));
    painter.image(
        logo.id(),
        icon,
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        Color32::WHITE,
    );
    let mut text = painter.layout_no_wrap("Cocoon".into(), semibold(36.), Color32::WHITE);
    let width = text.size().x.max(1.);
    for row in &mut Arc::make_mut(&mut text).rows {
        for v in &mut Arc::make_mut(&mut row.row).visuals.mesh.vertices {
            v.color = START.lerp_to_gamma(END, (v.pos.x / width).clamp(0., 1.));
        }
    }
    let left = top.center_top() + vec2(0., 164.) - text.size() / 2.;
    painter.galley(left, text, Color32::WHITE);
    for (i, label) in [
        "Платформа Cocoon (Confidential",
        "Compute Open Network) безопасно и",
        "эффективно выполняет задачи ИИ.",
    ]
    .iter()
    .enumerate()
    {
        let mut job = egui::text::LayoutJob::default();
        for (n, part) in label.split(' ').enumerate() {
            let bold = matches!(
                part,
                "Cocoon" | "(Confidential" | "Compute" | "Open" | "Network)"
            );
            job.append(
                &format!("{}{part}", if n == 0 { "" } else { " " }),
                0.,
                egui::TextFormat::simple(
                    if bold {
                        semibold(13.)
                    } else {
                        FontId::proportional(13.)
                    },
                    if bold {
                        Color32::WHITE
                    } else {
                        Color32::from_rgb(184, 201, 239)
                    },
                ),
            );
        }
        let line = painter.layout_job(job);
        let left = top.center_top() + vec2(0., 206. + i as f32 * 18.) - line.size() / 2.;
        painter.galley(left, line, Color32::WHITE);
    }
}

fn link(ui: &mut Ui, at: Pos2, label: &str, address: &'static str, size: f32) -> bool {
    let fg = color("windowActiveTextFg");
    let r = ui.painter().text(
        at,
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(size),
        fg,
    );
    let hit = ui
        .interact(r, ui.scope_id().with(address), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.hovered() {
        ui.painter().hline(r.x_range(), r.bottom() - 2., (1., fg));
    }
    appearance::copy_link_menu(&hit, address);
    hit.clicked()
}

fn body(ui: &mut Ui, r: Rect) -> Option<&'static str> {
    macro_rules! icon {
        ($id:literal) => {
            include_bytes!(concat!(
                "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/",
                $id,
                ".png"
            ))
            .as_slice()
        };
    }
    let mut open = None;
    let fg = color("windowSubTextFg");
    let label = |at: Pos2, s: &str| {
        ui.painter()
            .text(at, Align2::LEFT_CENTER, s, FontId::proportional(13.), fg)
    };
    for (i, (name, pic)) in [
        ("Конфиденциальность", icon!("lock")),
        ("Эффективность", icon!("stats")),
        ("Доступность", icon!("gift_premium")),
    ]
    .into_iter()
    .enumerate()
    {
        let at = r.min + vec2(70., 290. + 70. * i as f32);
        paint_icon(
            ui.painter(),
            &appearance::source_texture(ui, pic),
            Rect::from_center_size(at + vec2(-31., 10.), Vec2::splat(24.)),
            color("windowBoldFg"),
        );
        ui.painter().text(
            at,
            Align2::LEFT_CENTER,
            name,
            semibold(13.),
            color("windowFg"),
        );
    }
    let pos = |y| r.min + vec2(70., y);
    label(pos(310.), "У третьих лиц нет доступа к данным");
    let mention = label(pos(328.), "внутри ").right_center();
    let w = ui
        .painter()
        .layout_no_wrap("@cocoon".into(), FontId::proportional(13.), fg)
        .size()
        .x;
    label(mention + vec2(w, 0.), ", включая переводы.");
    label(pos(380.), "Благодаря Cocoon стоимость встроенного");
    label(pos(398.), "перевода в Telegram снизилась в 6 раз.");
    label(pos(450.), "Любой разработчик может использовать");
    label(pos(468.), "Cocoon для решения задач ИИ. Подробнее");
    let domain = label(pos(486.), "на ").right_center();
    let w = ui
        .painter()
        .layout_no_wrap("cocoon.org".into(), FontId::proportional(13.), fg)
        .size()
        .x;
    label(domain + vec2(w, 0.), ".");
    if link(ui, mention, "@cocoon", MENTION, 13.) {
        open = Some(MENTION);
    }
    if link(ui, domain, "cocoon.org", DOMAIN, 13.) {
        open = Some(DOMAIN);
    }
    ui.painter().hline(
        r.left() + 24. ..=r.right() - 24.,
        r.top() + 505.,
        (1., color("shadowFg")),
    );
    let font = FontId::proportional(12.);
    ui.painter().text(
        r.center_top() + vec2(0., 526.),
        Align2::CENTER_CENTER,
        "Хотите интегрировать Cocoon в свои проекты?",
        font.clone(),
        fg,
    );
    let direct = "t.me/cocoon?direct";
    let prefix = "Напишите в ";
    let width = ui
        .painter()
        .layout_no_wrap(format!("{prefix}{direct}"), font.clone(), fg)
        .size()
        .x;
    let at = ui
        .painter()
        .text(
            r.center_top() + vec2(-width / 2., 544.),
            Align2::LEFT_CENTER,
            prefix,
            font,
            fg,
        )
        .right_center();
    if link(ui, at, direct, DIRECT, 12.) {
        open = Some(DIRECT);
    }
    open
}
pub(super) fn show(root: &Ui, app: &mut App) -> bool {
    let mut closed = false;
    let mut open = None;
    let modal = join::dialog(root, "about-cocoon").show(root.ctx(), |ui| {
        let [logo, cross, done] = artwork(ui);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        ui.set_width(364.);
        let height = (root.max_rect().height() - 108.).clamp(90., 564.);
        ui.set_height(height + 66.);
        let top = ui.next_widget_position();
        let area = scroll::vertical(ui, "cocoon-about-scroll", false)
            .min_scrolled_height(height)
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let (r, _) = ui.allocate_exact_size(vec2(364., 564.), Sense::hover());
                cover(ui, Rect::from_min_size(r.min, vec2(364., 267.)), &logo);
                open = body(ui, r);
            });
        scroll::overlay(ui, &area, scroll::Kind::History);
        let c = top + vec2(340., 24.);
        let close = ui
            .interact(
                Rect::from_center_size(c, Vec2::splat(48.)),
                ui.scope_id().with("close"),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if close.hovered() {
            ui.painter().circle_filled(c, 16., color("shadowFg"));
        }
        paint_icon(
            ui.painter(),
            &cross,
            Rect::from_center_size(c, Vec2::splat(24.)),
            Color32::WHITE,
        );
        let (buttons, _) = ui.allocate_exact_size(vec2(364., 66.), Sense::hover());
        let rect = Rect::from_min_size(buttons.min + vec2(24., 0.), vec2(316., 42.));
        let hit = ui
            .interact(rect, ui.scope_id().with("ok"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(
            rect,
            4.,
            color(if hit.is_pointer_button_down_on() {
                "activeButtonBgRipple"
            } else if hit.hovered() {
                "activeButtonBgOver"
            } else {
                "activeButtonBg"
            }),
        );
        paint_icon(
            ui.painter(),
            &done,
            Rect::from_center_size(rect.center() - vec2(11., 1.), Vec2::splat(20.)),
            color("windowFgActive"),
        );
        ui.painter().text(
            rect.center() + vec2(2., 0.),
            Align2::LEFT_CENTER,
            "ОК",
            semibold(13.),
            color("windowFgActive"),
        );
        closed = close.clicked() || hit.clicked();
    });
    if let Some(url) = open {
        let link = if url == MENTION {
            rich_text::TextLink::Protocol(url.into())
        } else {
            rich_text::TextLink::External(url.into())
        };
        closed |= link.open(app);
    }
    closed || modal.should_close()
}

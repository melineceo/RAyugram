//! Geometry and gestures of the in-window round video player. The decoder
//! lives in voice::round so changing column or chat never restarts playback.
use super::*;
use egui::{Id, PointerButton};
use std::time::{Duration, Instant};

const MARGIN: f32 = 12.;
const SIZE: f32 = 128. + 2. * MARGIN;
const SLIDE: f32 = 0.24;

type Key = (i64, i32);

fn owner(ui: &egui::Ui) -> Id {
    Id::unique(("round-video-player", ui.ctx().viewport_id()))
}

pub(super) fn in_history(ui: &egui::Ui, key: Key) {
    let id = owner(ui).with(("visible", key));
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|d| d.insert_temp(id, pass));
}

pub(in crate::ui::chats) fn history(ui: &egui::Ui) {
    let id = owner(ui).with("history");
    let pass = ui.ctx().cumulative_pass_nr();
    let area = ui.available_rect_before_wrap().intersect(ui.clip_rect());
    ui.data_mut(|d| d.insert_temp(id, (pass, area)));
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Anchor {
    column: u8,
    corner: u8,
    point: Pos2,
}

fn anchors(columns: [Rect; 3]) -> Vec<Anchor> {
    let mut points = Vec::with_capacity(12);
    for (i, r) in columns.into_iter().enumerate() {
        if r.width() < SIZE || r.height() < SIZE {
            continue;
        }
        for corner in 0..4 {
            let point = pos2(
                if corner & 1 == 1 {
                    r.right() - SIZE
                } else {
                    r.left()
                },
                if corner & 2 == 2 {
                    r.bottom() - SIZE
                } else {
                    r.top()
                },
            );
            points.push(Anchor {
                column: i as u8,
                corner,
                point,
            });
        }
    }
    points
}

fn nearest(points: &[Anchor], pos: Pos2) -> Anchor {
    points
        .iter()
        .copied()
        .min_by(|a, b| {
            let d = |p: Anchor| (p.point.x - pos.x).abs() + (p.point.y - pos.y).abs();
            d(*a).total_cmp(&d(*b))
        })
        .unwrap()
}

fn opacity(bounds: Rect, point: Pos2) -> f32 {
    let r = Rect::from_min_size(point, Vec2::splat(SIZE)).intersect(bounds);
    (r.width().min(r.height()) / SIZE).clamp(0., 1.)
}

fn hidden(bounds: Rect, point: Pos2) -> Pos2 {
    let middle = point + Vec2::splat(SIZE / 2.);
    let l = (middle.x - bounds.left()).abs();
    let r = (middle.x - bounds.right()).abs();
    let t = (middle.y - bounds.top()).abs();
    let b = (middle.y - bounds.bottom()).abs();
    if l < r && l < t && l < b {
        pos2(bounds.left() - SIZE, point.y)
    } else if r < t && r < b {
        pos2(bounds.right(), point.y)
    } else if t < b {
        pos2(point.x, bounds.top() - SIZE)
    } else {
        pos2(point.x, bounds.bottom())
    }
}

#[derive(Default, Clone, Copy)]
struct Motion {
    drag: Option<Vec2>,
    dock: Option<(f64, Pos2)>,
    shown: f32,
}

pub(in crate::ui::chats) fn show(
    ui: &egui::Ui,
    app: &mut RAyugramApp,
    bounds: Rect,
    center: Rect,
    list_end: f32,
    rail: f32,
) {
    let Some(player) = app.voice.round.as_ref() else {
        return;
    };
    let Some(texture) = player.texture().filter(|_| !player.waiting()) else {
        return;
    };
    let key = player.key;
    let base = owner(ui);
    let id = base.with(("float", key, app.auth_generation));
    // Avoid painting through a modal or receiving clicks beneath it.
    if app.ayu.streamer_mode
        || app.extras.rendering_shot
        || app.passcode.locked()
        || !ui.is_enabled()
        || app.peer_info.chat.is_some()
        || app.show_menu
        || app.show_settings
        || app.forwarding.selecting()
        || ui.memory(|m| m.top_modal_layer().is_some())
    {
        ui.data_mut(|d| d.remove::<Motion>(id));
        return;
    }
    let pass = ui.ctx().cumulative_pass_nr();
    let (on_screen, history, mut state) = ui.data(|d| {
        (
            d.get_temp::<u64>(base.with(("visible", key))) == Some(pass),
            d.get_temp::<(u64, Rect)>(base.with("history"))
                .filter(|(p, _)| *p == pass),
            d.get_temp::<Motion>(id).unwrap_or_default(),
        )
    });
    let animate = ui.style().animation_time > 0.;
    let (dt, now, mouse) = ui.input(|i| (i.stable_dt, i.time, i.pointer.latest_pos()));
    state.shown = (state.shown
        + (if on_screen { -1. } else { 1. }) * if animate { dt / SLIDE } else { 1. })
    .clamp(0., 1.);
    if on_screen {
        state.drag = None;
        state.dock = None;
    }
    ui.data_mut(|d| d.insert_temp(id, state));
    if state.shown <= 0. {
        return;
    }
    if state.shown < 1. {
        ui.ctx().request_repaint();
    }
    let list = Rect::from_min_max(
        bounds.min + vec2(rail, 54.),
        pos2(list_end, bounds.bottom()),
    );
    let right = Rect::from_min_max(center.right_top() + vec2(0., 56.), bounds.max);
    let pane = history.map(|(_, rect)| rect).unwrap_or(center);
    let points = anchors([list, pane, right]);
    if points.is_empty() {
        return;
    }
    let prefs = app.settings.music;
    let target = points
        .iter()
        .min_by_key(|a| {
            (
                a.column.abs_diff(prefs.float_column.min(2)),
                a.corner != prefs.float_corner.min(3),
            )
        })
        .unwrap()
        .point;
    let ease = |v: f32| (1. - (1. - v).powi(2)).sqrt();
    let slide = if on_screen {
        state.shown
    } else {
        ease(state.shown)
    };
    let mut position = hidden(bounds, target).lerp(target, slide);
    let mut alpha = slide * slide;
    if let (Some(offset), Some(mouse)) = (state.drag, mouse) {
        position = mouse - offset;
        alpha = opacity(bounds, position);
    } else if let Some((start, from)) = state.dock {
        let f = if animate {
            ((now - start) as f32 / SLIDE).clamp(0., 1.)
        } else {
            1.
        };
        if f < 1. {
            position = from.lerp(position, ease(f));
            alpha *= opacity(bounds, position);
            ui.ctx().request_repaint();
        } else {
            state.dock = None;
        }
    }
    let hit = egui::Area::new(id.with("widget"))
        .order(egui::Order::Middle)
        .default_size(Vec2::splat(SIZE))
        .movable(false)
        .fade_in(false)
        .constrain(false)
        .fixed_pos(position)
        .show(ui.ctx(), |ui| {
            ui.set_clip_rect(bounds);
            ui.set_opacity(alpha);
            let (rect, hit) = ui.allocate_exact_size(Vec2::splat(SIZE), Sense::click_and_drag());
            let inner = rect.shrink(MARGIN);
            ui.painter().add(egui::Shape::Rect(
                egui::epaint::RectShape::filled(inner.expand(2.), 66., palette_color("shadowFg"))
                    .with_blur_width(10.),
            ));
            video_circle(ui.painter(), texture, inner);
            ring(ui, inner, player, false);
            hit.on_hover_cursor(egui::CursorIcon::PointingHand)
        })
        .inner;
    if hit.drag_started() {
        state.dock = None;
        state.drag = Some(
            ui.input(|i| i.pointer.press_origin())
                .unwrap_or(hit.rect.center())
                - hit.rect.min,
        );
    }
    if hit.drag_stopped() && state.drag.take().is_some() {
        let dock = nearest(&points, position);
        app.settings.music.float_corner = dock.corner;
        app.settings.music.float_column = dock.column;
        app.settings_save_after = Some(Instant::now() + Duration::from_millis(500));
        if opacity(bounds, position) < 0.5 {
            app.voice.round = None;
        } else {
            state.dock = Some((now, position));
        }
        ui.ctx().request_repaint();
    } else if hit.clicked_by(PointerButton::Primary)
        || hit.clicked_by(PointerButton::Secondary)
        || hit.clicked_by(PointerButton::Middle)
    {
        round::perform(app, key, round::Action::Toggle);
        if hit.double_clicked() {
            app.open_search_message(key.0, key.1);
        }
    } else if !ui.input(|i| i.pointer.any_down()) {
        state.drag = None;
    }
    ui.data_mut(|d| d.insert_temp(id, state));
}

#[test]
fn docks_to_visible_columns_and_discards_only_beyond_half() {
    let bounds = Rect::from_min_max(pos2(0., 24.), pos2(960., 1048.));
    let points = anchors([
        Rect::from_min_max(pos2(72., 78.), pos2(332., 1048.)),
        Rect::from_min_max(pos2(333., 113.), pos2(960., 1001.)),
        Rect::NOTHING,
    ]);
    assert_eq!(points.len(), 8);
    let end = nearest(&points, pos2(715., 135.));
    assert_eq!(
        end,
        Anchor {
            column: 1,
            corner: 1,
            point: pos2(808., 113.)
        }
    );
    assert_eq!(hidden(bounds, end.point), pos2(960., 113.));
    assert_eq!(nearest(&points, pos2(102., 700.)).column, 0);
    assert_eq!(nearest(&points, pos2(331., 789.)).corner, 2);
    assert_eq!(opacity(bounds, pos2(884., 100.)), 0.5);
    assert!(opacity(bounds, pos2(-77., 45.)) < 0.5);
    assert!(opacity(bounds, pos2(876., 1011.)) < 0.5);
    assert_eq!(opacity(bounds, pos2(100., -900.)), 0.);
}

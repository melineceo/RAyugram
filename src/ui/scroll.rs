use crate::ui::theme::color as palette_color;
use std::time::Duration;

use eframe::egui::{self, Rect, ScrollArea, Sense, Ui, scroll_area::ScrollAreaOutput};

use super::style::metrics;

// A QScrollArea line is 20 logical pixels. Apply the platform's scroll
// distance only while egui converts lines into pixels. Wheel-driven pickers
// such as the birthday drum read the original notches, not a scaled delta.
#[cfg(windows)]
pub(crate) fn system_wheel(ctx: &egui::Context, events: &mut [egui::Event]) -> Option<f32> {
    wheel_lines(ctx, events, system_lines)
}

#[cfg(windows)]
fn system_lines() -> u32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETWHEELSCROLLLINES, SystemParametersInfoW,
    };
    let mut lines = 3_u32;
    // SAFETY: the GET operation writes exactly one UINT to the local buffer.
    let ok = unsafe {
        SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, (&raw mut lines).cast(), 0)
    };
    if ok != 0 { lines } else { 3 }
}

pub(super) fn wheel_step(view_height: f32) -> f32 {
    #[cfg(windows)]
    let lines = system_lines();
    #[cfg(not(windows))]
    let lines = 3_u32;
    (20. * lines as f32).min(view_height)
}

#[cfg(any(windows, test))]
pub(crate) fn restore_wheel_speed(ctx: &egui::Context, previous: &mut Option<f32>) {
    if let Some(speed) = previous.take() {
        ctx.options_mut(|o| o.input_options.line_scroll_speed = speed);
    }
}

#[cfg(any(windows, test))]
fn wheel_lines(
    ctx: &egui::Context,
    events: &mut [egui::Event],
    read: impl FnOnce() -> u32,
) -> Option<f32> {
    use egui::{Event, MouseWheelUnit as Unit};
    let mut vertical = false;
    for event in events.iter() {
        if let Event::MouseWheel {
            unit: Unit::Line,
            delta,
            modifiers,
            ..
        } = event
        {
            if delta.x != 0. || modifiers.any() {
                return None;
            }
            vertical |= delta.y != 0.;
        }
    }
    if !vertical {
        return None;
    }
    let lines = read();
    if lines == u32::MAX {
        for event in events {
            if let Event::MouseWheel { unit, .. } = event
                && *unit == Unit::Line
            {
                *unit = Unit::Page;
            }
        }
        return None;
    }
    Some(ctx.options_mut(|o| {
        std::mem::replace(&mut o.input_options.line_scroll_speed, 20. * lines as f32)
    }))
}

#[test]
fn wheel_obeys_system_lines_and_preserves_pixel_scroll_and_zoom() {
    use egui::{Event, Modifiers, MouseWheelUnit as Unit};
    let ctx = egui::Context::default();
    let speed = || ctx.options(|o| o.input_options.line_scroll_speed);
    let original = speed();
    let adjusted = |unit, modifiers, lines| {
        let mut events = [Event::MouseWheel {
            unit,
            delta: egui::vec2(0., -1.),
            modifiers,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        }];
        let mut previous = wheel_lines(&ctx, &mut events, || lines);
        let current = speed();
        restore_wheel_speed(&ctx, &mut previous);
        assert_eq!(speed(), original);
        let Event::MouseWheel { unit, delta, .. } = events[0] else {
            unreachable!()
        };
        assert_eq!(delta.y, -1., "date pickers must still advance one row");
        (unit, current)
    };
    assert_eq!(adjusted(Unit::Line, Modifiers::NONE, 3), (Unit::Line, 60.));
    assert_eq!(adjusted(Unit::Line, Modifiers::NONE, 0), (Unit::Line, 0.));
    assert_eq!(
        adjusted(Unit::Line, Modifiers::NONE, u32::MAX),
        (Unit::Page, original)
    );
    assert_eq!(
        adjusted(Unit::Point, Modifiers::NONE, 3),
        (Unit::Point, original)
    );
    assert_eq!(
        adjusted(Unit::Line, Modifiers::CTRL, 3),
        (Unit::Line, original)
    );
}

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Dialogs,
    /// Dialogs::Widget uses ElasticScroll, unlike the adjacent FiltersMenu.
    ChatList,
    FolderRail,
    History,
    Emoji,
}

#[derive(Clone, Copy, Default)]
struct Activity {
    previous_offset: Option<f32>,
    inside: bool,
    over_track: bool,
    visible_until: f64,
    drag: Option<(f32, f32)>,
}

/// Clear the motion, thumb drag and any queued thumb position together.
pub(super) fn reset(ui: &Ui, salt: impl egui::AsIdSalt) {
    let id = ui.make_persistent_id(egui::IdSalt::new(&salt));
    ui.data_mut(|data| {
        data.remove::<egui::scroll_area::State>(id);
        data.remove::<Activity>(id.with("overlay"));
        data.remove::<f32>(id.with("bar-offset"));
    });
}

pub(super) fn vertical(ui: &Ui, salt: impl egui::AsIdSalt, stick_to_bottom: bool) -> ScrollArea {
    let id = ui.make_persistent_id(egui::IdSalt::new(&salt));
    let pending = ui.data_mut(|data| data.remove_temp::<f32>(id.with("bar-offset")));
    let area = ScrollArea::vertical()
        .id_salt(salt)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .animated(super::power::effective(ui.ctx()).interface)
        .stick_to_bottom(stick_to_bottom && pending.is_none());
    match pending {
        Some(offset) => area.vertical_scroll_offset(offset),
        None => area,
    }
}

struct Geometry {
    hit: Rect,
    track: Rect,
    thumb: Rect,
    max_offset: f32,
    elastic: bool,
}

impl Geometry {
    // lib_ui/ui/widgets/scroll_area.cpp, ScrollBar::recountSize and updateBar.
    fn new(
        view: Rect,
        content_height: f32,
        offset: f32,
        width: f32,
        inset_x: f32,
        elastic: bool,
    ) -> Option<Self> {
        let hit = Rect::from_min_max(
            egui::pos2(
                view.right() - width,
                view.top() + metrics::SCROLL_AREA_DELTA_T,
            ),
            egui::pos2(view.right(), view.bottom() - metrics::SCROLL_AREA_DELTA_B),
        );
        let max_offset = content_height - view.height();
        let track = hit.shrink2(egui::vec2(inset_x, 0.0));
        let (required, minimum) = if elastic {
            // ElasticScrollBar::refreshGeometry caps the minimum to half of
            // the track on small panels. The classic ScrollArea does not.
            (
                track.width() * 2.,
                metrics::ELASTIC_SCROLL_BAR_MIN.min((track.height() * 0.5).floor()),
            )
        } else {
            (
                metrics::SCROLL_AREA_MIN_HEIGHT,
                metrics::SCROLL_AREA_MIN_HEIGHT,
            )
        };
        if max_offset <= 0.0 || track.height() < required {
            return None;
        }
        let height = (track.height() * view.height() / content_height)
            .floor()
            .max(minimum);
        let top = track.top()
            + ((track.height() - height) * (offset / max_offset).clamp(0.0, 1.0)).floor();
        let thumb = Rect::from_min_size(
            egui::pos2(track.left(), top),
            egui::vec2(track.width(), height),
        );
        Some(Self {
            hit,
            track,
            thumb,
            max_offset,
            elastic,
        })
    }

    fn track_offset(&self, pointer_y: f32) -> f32 {
        if self.elastic {
            let travel = (self.track.height() - self.thumb.height()).max(1.);
            let top = pointer_y - self.track.top() - (self.thumb.height() * 0.5).floor();
            return (top.clamp(0., travel) * self.max_offset / travel).floor();
        }
        let start = self.hit.top() + metrics::SCROLL_AREA_DELTA_T;
        let length =
            self.hit.height() - metrics::SCROLL_AREA_DELTA_T - metrics::SCROLL_AREA_DELTA_B;
        (((pointer_y - start) / length.max(1.0)).clamp(0.0, 1.0) * self.max_offset).floor()
    }
}

pub(super) fn overlay<R>(ui: &Ui, area: &ScrollAreaOutput<R>, kind: Kind) {
    overlay_with_top_inset(ui, area, kind, 0.0);
}

pub(super) fn overlay_with_top_inset<R>(
    ui: &Ui,
    area: &ScrollAreaOutput<R>,
    kind: Kind,
    inset: f32,
) {
    let (width, radius, track, track_over, handle, handle_over) = match kind {
        // chat_helpers.style emojiScroll (defaultSolidScroll) keeps a
        // three-pixel thumb visible even while the mouse is outside it.
        Kind::Emoji => (
            7.,
            1.5,
            palette_color("scrollBg"),
            palette_color("scrollBgOver"),
            palette_color("scrollBarBg"),
            palette_color("scrollBarBgOver"),
        ),
        Kind::Dialogs | Kind::ChatList | Kind::FolderRail => (
            metrics::SCROLL_AREA_WIDTH,
            metrics::SCROLL_AREA_ROUND,
            palette_color("scrollBg"),
            palette_color("scrollBgOver"),
            palette_color("scrollBarBg"),
            palette_color("scrollBarBgOver"),
        ),
        Kind::History => (
            metrics::HISTORY_SCROLL_WIDTH,
            metrics::HISTORY_SCROLL_ROUND,
            palette_color("historyScrollBg"),
            palette_color("historyScrollBgOver"),
            palette_color("historyScrollBarBg"),
            palette_color("historyScrollBarBgOver"),
        ),
    };
    let id = area.id.with("overlay");
    let offset = area.state.clamped_offset().y;
    let inset = inset.clamp(0.0, area.inner_rect.height().max(0.0));
    let mut view = area.inner_rect;
    view.min.y += inset;
    let solid = matches!(kind, Kind::Emoji);
    let inset_x = if solid {
        2.
    } else {
        metrics::SCROLL_AREA_DELTA_X
    };
    let Some(geometry) = Geometry::new(
        view,
        area.content_size.y - inset,
        offset,
        width,
        inset_x,
        matches!(kind, Kind::ChatList),
    ) else {
        ui.data_mut(|data| data.remove::<Activity>(id));
        return;
    };
    let mut activity = ui
        .data(|data| data.get_temp::<Activity>(id))
        .unwrap_or_default();
    // Only menu actions participate in Up/Down traversal. In particular
    // the thumb must not become a hidden last item after the Create row.
    let sense = if egui::containers::menu::is_in_menu(ui) {
        Sense::CLICK | Sense::DRAG
    } else {
        Sense::click_and_drag()
    };
    let response = ui.interact(geometry.hit, id, sense);
    // Both Qt bars accept the three mouse buttons. An entire click may
    // arrive in one frame, so check the click as well as the held button.
    use egui::PointerButton::{Middle, Primary, Secondary};
    let multi = matches!(kind, Kind::ChatList | Kind::FolderRail);
    // Response::clicked_by reads from Context. Never call it while the
    // input state is already locked, including on a single-frame click.
    let held = response.is_pointer_button_down_on();
    let buttons = [Primary, Secondary, Middle].map(|button| {
        (
            button,
            (button == Primary || multi) && (held || response.clicked_by(button)),
        )
    });
    let (now, pointer, pressed, down) = ui.input(|i| {
        let pressed = buttons
            .into_iter()
            .any(|(b, hit)| hit && i.pointer.button_pressed(b));
        (
            i.time,
            i.pointer.interact_pos(),
            pressed,
            i.pointer.primary_down()
                || (multi && (i.pointer.secondary_down() || i.pointer.button_down(Middle))),
        )
    });
    let inside = ui.rect_contains_pointer(area.inner_rect);
    let over = response.contains_pointer();
    let over_thumb = over && pointer.is_some_and(|p| geometry.thumb.contains(p));
    if pressed && let Some(pos) = pointer {
        let start = if over_thumb {
            offset
        } else {
            geometry.track_offset(pos.y)
        };
        activity.drag = Some((pos.y, start));
    }
    if let (Some((origin_y, start)), Some(pos)) = (activity.drag, pointer) {
        let span = if geometry.elastic {
            geometry.track.height()
        } else {
            view.height()
        };
        let distance = (span - geometry.thumb.height()).max(1.0);
        let target = (start + (pos.y - origin_y) * geometry.max_offset / distance)
            .round()
            .clamp(0.0, geometry.max_offset);
        if (target - offset).abs() >= 0.5 {
            ui.data_mut(|data| data.insert_temp(area.id.with("bar-offset"), target));
            ui.ctx().request_repaint();
        }
    }
    let was_dragging = activity.drag.is_some();
    if !down {
        activity.drag = None;
    }
    let dragging = activity.drag.is_some();
    let moved = activity
        .previous_offset
        .is_some_and(|old| (old - offset).abs() >= 0.5);
    if !inside && activity.inside {
        activity.visible_until = now;
    } else if moved
        || inside && (!activity.inside || activity.over_track && !over || was_dragging && !dragging)
    {
        activity.visible_until = now + metrics::SCROLL_AREA_HIDING_MS as f64 / 1000.0;
    }
    activity.inside = inside;
    activity.over_track = over;
    activity.previous_offset = Some(offset);
    let ctx = ui.ctx();
    let visible = solid || over || dragging || now < activity.visible_until;
    if !solid && !over && !dragging && now < activity.visible_until {
        ctx.request_repaint_after(Duration::from_secs_f64(activity.visible_until - now));
    }
    let seconds =
        super::power::interface_duration(ctx, metrics::SCROLL_AREA_DURATION_MS as f32 / 1000.0);
    let opacity = ctx.animate_bool_with_time(id.with("visible"), visible, seconds);
    let track_hover = ctx.animate_bool_with_time(id.with("track"), over || dragging, seconds);
    let thumb_hover =
        ctx.animate_bool_with_time(id.with("handle"), over_thumb || dragging, seconds);
    if opacity > 0.0 {
        let painter = ui.painter().with_clip_rect(view);
        painter.rect_filled(
            geometry.track,
            radius,
            track
                .lerp_to_gamma(track_over, track_hover)
                .gamma_multiply(opacity),
        );
        painter.rect_filled(
            geometry.thumb,
            radius,
            handle
                .lerp_to_gamma(handle_over, thumb_hover)
                .gamma_multiply(opacity),
        );
    }
    ui.data_mut(|data| data.insert_temp(id, activity));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, epaint::Shape};

    #[test]
    fn list_actually_moves_sixty_pixels_for_three_system_lines() {
        let ctx = Context::default();
        let (view, _, _) = frame(&ctx, Kind::Emoji, 0., vec![]);
        let point = view.center();
        let (_, start, _) = frame(&ctx, Kind::Emoji, 0.2, vec![Event::PointerMoved(point)]);
        let mut events = vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0., -1.),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        }];
        let mut before = wheel_lines(&ctx, &mut events, || 3);
        frame(&ctx, Kind::Emoji, 0.3, events);
        restore_wheel_speed(&ctx, &mut before);
        let mut end = start;
        for step in 1..=40 {
            end = frame(&ctx, Kind::Emoji, 0.3 + step as f64 / 60., vec![]).1;
        }
        assert!(
            (end - start - 60.).abs() < 1.,
            "actual delta {}",
            end - start
        );
    }

    fn frame(ctx: &Context, kind: Kind, time: f64, events: Vec<Event>) -> (Rect, f32, bool) {
        let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 250.0));
        let mut view = Rect::NOTHING;
        let mut offset = 0.0;
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ui| {
                let width = ui.available_width();
                let area =
                    vertical(ui, "test-list", matches!(kind, Kind::History)).show(ui, |ui| {
                        ui.allocate_space(egui::vec2(width, 1000.0));
                    });
                view = area.inner_rect;
                assert_eq!(view.width(), width);
                offset = area.state.clamped_offset().y;
                overlay(ui, &area, kind);
            },
        );
        output.textures_delta.clear();
        let drawn = output.shapes.iter().any(|shape| {
            let Shape::Rect(r) = &shape.shape else {
                return false;
            };
            let (width, inset) = match kind {
                Kind::Emoji => (3., 2.),
                Kind::History => (
                    metrics::HISTORY_SCROLL_WIDTH - 2. * metrics::SCROLL_AREA_DELTA_X,
                    metrics::SCROLL_AREA_DELTA_X,
                ),
                Kind::Dialogs | Kind::ChatList | Kind::FolderRail => (
                    metrics::SCROLL_AREA_WIDTH - 2. * metrics::SCROLL_AREA_DELTA_X,
                    metrics::SCROLL_AREA_DELTA_X,
                ),
            };
            r.rect.width() == width
                && r.rect.right() == view.right() - inset
                && r.rect.height() < view.height() * 0.5
        });
        (view, offset, drawn)
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn long_chat_list_centres_the_elastic_thumb_and_rail_keeps_classic_geometry() {
        let rect = Rect::from_min_size(egui::pos2(73., 78.), egui::vec2(260., 970.));
        let list = Geometry::new(rect, 792. * 62., 0., 10., 3., true).unwrap();
        assert_eq!(list.track.size(), egui::vec2(4., 964.));
        assert_eq!(list.thumb.height(), 40.);
        assert_eq!(list.track_offset(95.), 0.);
        assert_eq!(list.track_offset(1031.), list.max_offset);
        let mid = list.track_offset(526.);
        assert_eq!(mid, (425. * list.max_offset / 924.).floor());
        let at_mid = Geometry::new(rect, 792. * 62., mid, 10., 3., true).unwrap();
        assert!((at_mid.thumb.center().y - 526.).abs() <= 1.);
        let tiny = Rect::from_min_size(Pos2::ZERO, egui::vec2(100., 62.));
        assert_eq!(
            Geometry::new(tiny, 2000., 0., 10., 3., true)
                .unwrap()
                .thumb
                .height(),
            28.
        );
        let rail = Geometry::new(rect, 1050., 0., 10., 3., false).unwrap();
        assert_eq!(rail.track_offset(86.), 0.);
        assert_eq!(rail.track_offset(1001.), 76.);
        assert!(Geometry::new(rect, 900., 0., 10., 3., false).is_none());
    }

    #[test]
    fn list_and_rail_track_clicks_support_all_mouse_buttons_without_pressing_rows() {
        use egui::PointerButton::*;
        for kind in [Kind::ChatList, Kind::FolderRail] {
            for key in [Primary, Secondary, Middle] {
                let ctx = Context::default();
                let mut row_pressed = false;
                let mut offset = 0.;
                let pos = egui::pos2(67., 200.);
                let click = |pressed| Event::PointerButton {
                    pos,
                    button: key,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                for (i, events) in [
                    vec![],
                    vec![Event::PointerMoved(pos)],
                    vec![click(true)],
                    vec![click(false)],
                    vec![],
                ]
                .into_iter()
                .enumerate()
                {
                    let mut output = ctx.run_ui(
                        RawInput {
                            screen_rect: Some(Rect::from_min_size(
                                Pos2::ZERO,
                                egui::vec2(72., 250.),
                            )),
                            time: Some(i as f64 / 60.),
                            events,
                            ..Default::default()
                        },
                        |ui| {
                            let out = vertical(ui, "list-with-rows", false).show(ui, |ui| {
                                let (_, r) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), 1500.),
                                    Sense::click_and_drag(),
                                );
                                row_pressed |= r.clicked_by(key)
                                    || r.dragged_by(key)
                                    || r.is_pointer_button_down_on();
                            });
                            offset = out.state.clamped_offset().y;
                            overlay(ui, &out, kind);
                        },
                    );
                    output.textures_delta.clear();
                }
                assert!(!row_pressed, "{key:?} reached a row");
                assert!(
                    offset > 900. && offset < 1200.,
                    "{key:?} offset was {offset}"
                );
            }
        }
    }

    #[test]
    fn only_solid_emoji_bar_stays_visible_and_all_kinds_keep_position_after_drag() {
        for kind in [
            Kind::Dialogs,
            Kind::History,
            Kind::Emoji,
            Kind::ChatList,
            Kind::FolderRail,
        ] {
            let ctx = Context::default();
            let (view, _, _) = frame(&ctx, kind, 0.0, vec![]);
            let (_, initial, _) = frame(&ctx, kind, 0.1, vec![]);
            let max_offset = 1000.0 - view.height();
            let at_bottom = matches!(kind, Kind::History);
            assert!((initial - if at_bottom { max_offset } else { 0.0 }).abs() < 1.0);
            let center = view.center();
            frame(&ctx, kind, 0.2, vec![Event::PointerMoved(center)]);
            assert!(frame(&ctx, kind, 0.4, vec![]).2);
            frame(&ctx, kind, 1.5, vec![]);
            assert_eq!(
                frame(&ctx, kind, 1.8, vec![]).2,
                matches!(kind, Kind::Emoji)
            );
            let x = view.right() - 5.0;
            let thumb_y = if at_bottom {
                view.bottom() - 12.0
            } else {
                view.top() + 12.0
            };
            let thumb = egui::pos2(x, thumb_y);
            frame(&ctx, kind, 2.0, vec![Event::PointerMoved(thumb)]);
            frame(&ctx, kind, 2.1, vec![button(thumb, true)]);
            let dragged = egui::pos2(x, center.y);
            frame(&ctx, kind, 2.2, vec![Event::PointerMoved(dragged)]);
            frame(&ctx, kind, 2.3, vec![button(dragged, false)]);
            let (_, moved, _) = frame(&ctx, kind, 2.4, vec![]);
            assert!(
                moved > max_offset * 0.2 && moved < max_offset * 0.8,
                "drag offset {moved}"
            );
            let upper = egui::pos2(x, view.top() + 8.0);
            frame(
                &ctx,
                kind,
                2.5,
                vec![Event::PointerMoved(upper), button(upper, true)],
            );
            frame(&ctx, kind, 2.6, vec![button(upper, false)]);
            let (_, near_top, _) = frame(&ctx, kind, 2.7, vec![]);
            assert!(
                near_top < max_offset * 0.05,
                "track click offset {near_top}"
            );
            let wheel = Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -40.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: Modifiers::NONE,
            };
            frame(&ctx, kind, 2.8, vec![Event::PointerMoved(center), wheel]);
            assert!(frame(&ctx, kind, 2.9, vec![]).1 > near_top);
            let bottom = egui::pos2(x, view.bottom() - 5.0);
            frame(&ctx, kind, 3.0, vec![Event::PointerMoved(bottom)]);
            frame(
                &ctx,
                kind,
                3.1,
                vec![button(bottom, true), button(bottom, false)],
            );
            assert!(frame(&ctx, kind, 3.2, vec![]).1 > max_offset * 0.95);
        }
    }
}

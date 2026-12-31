//! Transient profile menus use the work area of the monitor containing the click.
//! In embedded views the owning context is the only available surface.
use crate::ui::{history_menu, notifications::overlay::displays};
use eframe::egui::{
    self, Id, Popup, Pos2, Rect, Response, Ui, Vec2, ViewportBuilder, ViewportId, vec2,
};
use std::time::{Duration, Instant};

const MARGIN: f32 = 5.;

fn place(at: Pos2, size: Vec2, work: Rect) -> Pos2 {
    let mut origin = at - vec2(0., MARGIN);
    if origin.x + size.x - MARGIN > work.right() {
        origin.x = at.x - size.x;
    }
    if origin.y + size.y - MARGIN > work.bottom() {
        origin.y = at.y - size.y + MARGIN;
    }
    let first = work.min - Vec2::splat(MARGIN);
    let last = work.max + Vec2::splat(MARGIN) - size;
    origin.clamp(first, last.max(first))
}

#[derive(Clone, Copy)]
struct Panel {
    origin: Pos2,
    owner: Pos2,
    start: Instant,
    focused: bool,
}

pub(in crate::ui) fn visible(response: &Response, id: Id) -> bool {
    response.secondary_clicked() || Popup::is_id_open(&response.ctx, id)
}

pub(in crate::ui) fn menu<T>(
    response: &Response,
    id: Id,
    width: f32,
    rows: usize,
    mut body: impl FnMut(&mut Ui) -> Option<T>,
) -> Option<T> {
    let ctx = &response.ctx;
    if !visible(response, id) || rows == 0 {
        return None;
    }
    let size = vec2(width + 2. * MARGIN, rows as f32 * 34. + 4. * MARGIN);
    let anchor = id.with(("popup-anchor", ctx.viewport_id()));
    let opening = response.secondary_clicked();
    let owner = ctx.input(|i| i.viewport().inner_rect.map(|r| r.min));
    let mut panel = ctx
        .data_mut(|d| d.remove_temp::<Option<Panel>>(anchor))
        .flatten();
    if opening {
        panel = None;
        if cfg!(windows)
            && !ctx.embed_viewports()
            && let Some(owner) = owner
            && let Some(pos) = response.interact_pointer_pos()
            && !ctx
                .content_rect()
                .contains_rect(Rect::from_min_size(pos - vec2(0., MARGIN), size))
        {
            let point = owner + pos.to_vec2();
            if let Some(screen) = displays(ctx).iter().find(|s| s.work.contains(point)) {
                panel = Some(Panel {
                    origin: place(point, size, screen.work),
                    owner,
                    start: Instant::now(),
                    focused: false,
                });
            }
        }
    }
    let Some(mut panel) = panel else {
        return Popup::context_menu(response)
            .id(id)
            .gap(5.)
            .frame(history_menu::history_popup_frame())
            .show(|ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let result = body(ui);
                if result.is_some() {
                    ui.close();
                }
                result
            })
            .and_then(|r| r.inner);
    };
    if !opening
        && (owner != Some(panel.owner)
            || ctx.input(|i| i.pointer.any_pressed() || i.smooth_scroll_delta != Vec2::ZERO)
            || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)))
    {
        Popup::close_id(ctx, id);
        return None;
    }
    Popup::open_id(ctx, id);
    let window = ViewportId::from_hash_of(anchor);
    let builder = ViewportBuilder::default()
        .with_title("RAyugram")
        .with_decorations(false)
        .with_resizable(false)
        .with_taskbar(false)
        .with_transparent(true)
        .with_position(panel.origin)
        .with_inner_size(size)
        .with_active(true)
        .with_visible(true);
    let mut close = false;
    let mut focus_parent = false;
    let result = ctx.show_viewport_immediate(window, builder, |ui, _| {
        let (focused, escape) = ui.input(|i| {
            (
                i.focused,
                i.key_pressed(egui::Key::Escape) || i.viewport().close_requested(),
            )
        });
        if opening {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if !opening
            && !focused
            && (panel.focused || panel.start.elapsed() > Duration::from_millis(500))
        {
            close = true;
        }
        if escape {
            close = true;
            focus_parent = true;
        }
        panel.focused |= focused;
        if !panel.focused {
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        }
        let outer = Rect::from_min_size(
            ui.max_rect().min + Vec2::splat(MARGIN),
            size - Vec2::splat(MARGIN * 2.),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(outer));
        history_menu::history_popup_frame()
            .show(&mut child, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                body(ui)
            })
            .inner
    });
    if close || result.is_some() {
        Popup::close_id(ctx, id);
        if focus_parent || result.is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        ctx.request_repaint();
    } else {
        ctx.data_mut(|d| d.insert_temp(anchor, Some(panel)));
    }
    result
}

#[test]
fn menu_at_window_edge_flips_only_at_monitor_edge() {
    let work = Rect::from_min_size(Pos2::ZERO, vec2(1920., 1048.));
    let size = vec2(198., 122.);
    assert_eq!(
        place(egui::pos2(443., 446.), size, work),
        egui::pos2(443., 441.)
    );
    assert_eq!(
        place(egui::pos2(1900., 1030.), size, work),
        egui::pos2(1702., 913.)
    );
    let left = work.translate(vec2(-1920., 0.));
    assert_eq!(
        place(egui::pos2(-450., 12.), size, left),
        egui::pos2(-450., 7.)
    );
}

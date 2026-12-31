use super::*;
use crate::ui::{
    assets::{load_adaptive_mask, paint_icon},
    chats, power,
};

pub(super) struct Drag {
    start: usize,
    before: HashSet<i32>,
    select: bool,
}
impl Drag {
    fn new(state: &State, index: usize) -> Self {
        Self {
            start: index,
            before: state.selected.clone(),
            select: !state.selected.contains(&state.rows[index].id),
        }
    }
    fn selection(&self, rows: &[Story], end: usize) -> HashSet<i32> {
        let mut result = self.before.clone();
        for i in 0..=self.start.abs_diff(end) {
            let index = if self.start > end {
                self.start - i
            } else {
                self.start + i
            };
            let Some(row) = rows.get(index) else { continue };
            if self.select {
                if result.len() == 100 {
                    break;
                }
                result.insert(row.id);
            } else {
                result.remove(&row.id);
            }
        }
        result
    }
}

// Info::Media::Section::countGrid / Stories::Provider, in logical pixels.
struct Layout {
    columns: usize,
    left: f32,
    tile: Vec2,
}
impl Layout {
    fn new(width: f32) -> Self {
        let columns = (((width - 4.) / 84.).floor() as usize).max(1);
        let w = (((width - 4.) / columns as f32).floor() - 2.).max(1.);
        Self {
            columns,
            left: ((width - (w + 2.) * columns as f32 + 2.) / 2.).floor(),
            tile: vec2(w, (w * 1.46).round()),
        }
    }
    fn rect(&self, origin: egui::Pos2, i: usize) -> Rect {
        Rect::from_min_size(
            origin
                + vec2(
                    self.left + (i % self.columns) as f32 * (self.tile.x + 2.),
                    7. + (i / self.columns) as f32 * (self.tile.y + 2.),
                ),
            self.tile,
        )
    }
    fn height(&self, total: usize) -> f32 {
        15. + total.div_ceil(self.columns) as f32 * (self.tile.y + 2.)
    }
    fn index(&self, relative: Vec2, n: usize) -> usize {
        let x = (((relative.x - self.left) / (self.tile.x + 2.)).floor() as usize)
            .min(self.columns - 1);
        let y = (((relative.y - 7.) / (self.tile.y + 2.)).floor() as usize).min(n / self.columns);
        (y * self.columns + x).min(n - 1)
    }
    fn visible(&self, r: Rect, clip: Rect, n: usize) -> std::ops::Range<usize> {
        let row = |y: f32| ((y - r.top() - 7.) / (self.tile.y + 2.)).floor() as usize;
        let start = row(clip.top()).saturating_sub(1) * self.columns;
        let end = (row(clip.bottom()) + 2) * self.columns;
        start.min(n)..end.min(n)
    }
}

pub(super) fn show(
    ui: &mut egui::Ui,
    app: &App,
    state: &mut State,
    busy: bool,
    event: &mut Event,
) -> std::ops::Range<usize> {
    let w = ui.available_width();
    let layout = Layout::new(w);
    let n = state.rows.len();
    let (area, _) = ui.allocate_exact_size(vec2(w, layout.height(n)), Sense::hover());
    let visible = layout.visible(area, ui.clip_rect(), n);
    if let Some((start, end)) = state.albums.drag {
        let (pos, held, aborted) = ui.input(|input| {
            (
                input.pointer.interact_pos(),
                input.pointer.primary_down(),
                input.key_pressed(egui::Key::Escape),
            )
        });
        let target = pos.map(|p| layout.index(p - area.min, n)).unwrap_or(end);
        if aborted || busy {
            state.albums.drag = None;
        } else if held {
            state.albums.drag = Some((start, target));
        } else {
            if pos.is_some_and(|p| area.contains(p)) && start != target {
                *event = Event::Album(albums::Op::Move(start, target));
            }
            state.albums.drag = None;
        }
    }
    if let Some(drag) = &state.drag {
        let (pos, held, escape) = ui.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
                i.key_pressed(egui::Key::Escape),
            )
        });
        if let Some(pos) = pos {
            state.selected = drag.selection(&state.rows, layout.index(pos - area.min, n));
            let clip = ui.clip_rect();
            if held && (pos.y < clip.top() || pos.y > clip.bottom()) {
                ui.scroll_to_rect(Rect::from_center_size(pos, vec2(1., 12.)), None);
                ui.ctx().request_repaint();
            }
        }
        if escape {
            state.selected = drag.before.clone();
        }
        if !held || escape {
            state.drag = None;
        }
    }
    for i in visible.clone() {
        let r = layout.rect(area.min, i);
        if !ui.is_rect_visible(r) {
            continue;
        }
        let row = &state.rows[i];
        let id = ui.scope_id().with(("archive-story", row.id));
        let hit = ui
            .interact(r, id, Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if hit.clicked() {
            *event = Event::Open(row.id);
        }
        if hit.drag_started_by(egui::PointerButton::Primary) {
            if !busy
                && state.rights.edit
                && state.album.is_some_and(|id| id > 0)
                && state.selected.is_empty()
            {
                state.albums.drag = Some((i, i));
            } else {
                state.drag = Some(Drag::new(state, i));
            }
        }
        tile(ui, r, state, row, id);
        if !state.picking {
            menu::context(&hit, app, state, row.id, busy, event);
        }
        if state.albums.drag.is_some_and(|(_, to)| to == i) {
            ui.painter().rect_stroke(
                r,
                0.,
                (2., color("activeButtonBg")),
                egui::StrokeKind::Inside,
            );
        }
    }
    visible
}

fn cover_uv(view: Vec2, image: Vec2) -> Rect {
    let scale = (view.x / image.x).max(view.y / image.y);
    Rect::from_center_size(pos2(0.5, 0.5), view / (image * scale))
}

fn tile(ui: &egui::Ui, r: Rect, state: &State, row: &Story, id: egui::Id) {
    let painter = ui.painter_at(r);
    if let Some(texture) = state.covers.get(&row.id) {
        painter.image(
            texture.id(),
            r,
            cover_uv(r.size(), texture.size_vec2()),
            egui::Color32::WHITE,
        );
    } else {
        painter.rect_filled(r, 0., color("windowBgOver"));
    }
    if !row.profile && state.rights.edit {
        let mark = load_adaptive_mask(
            ui.ctx(),
            "story-archive-hidden",
            resource!("chat/mini_gift_hidden"),
        );
        painter.circle_filled(r.center(), 14., color("msgDateImgBg"));
        paint_icon(
            &painter,
            &mark,
            Rect::from_center_size(r.center(), Vec2::splat(20.)),
            color("msgDateImgFg"),
        );
    }
    let selected = state.selected.contains(&row.id);
    let selecting = state.picking || !state.selected.is_empty();
    if state.album == Some(0)
        && state
            .top
            .as_ref()
            .is_some_and(|pins| pins.contains(&row.id))
    {
        let r = Rect::from_min_size(r.right_top() - vec2(20., 0.), Vec2::splat(20.));
        let shadow = load_adaptive_mask(
            ui.ctx(),
            "album-pinned-shadow",
            resource!("dialogs/dialogs_pinned_shadow"),
        );
        let pin = load_adaptive_mask(
            ui.ctx(),
            "album-pinned",
            resource!("dialogs/dialogs_pinned"),
        );
        paint_icon(&painter, &shadow, r, color("windowShadowFg"));
        paint_icon(
            &painter,
            &pin,
            r,
            color(if selected {
                "historyFileThumbIconFgSelected"
            } else {
                "historyFileThumbIconFg"
            }),
        );
    }
    if !selecting && let Some(seconds) = row.duration {
        stamp(ui, &painter, r, seconds);
    }
    let time = power::interface_duration(ui.ctx(), 0.12);
    let opacity = ui
        .ctx()
        .animate_bool_with_time(id.with("visible"), selecting, time);
    let active = ui
        .ctx()
        .animate_bool_with_time(id.with("selected"), selected, time);
    if opacity <= 0. {
        return;
    }
    if active > 0. {
        painter.rect_filled(
            r,
            0.,
            color("overviewPhotoSelectOverlay").gamma_multiply(active),
        );
    }
    let center = r.max - Vec2::splat(19.5);
    let fill = color("overviewCheckBg").lerp_to_gamma(color("overviewCheckBgActive"), active);
    painter.circle(
        center,
        13.5,
        fill.gamma_multiply(opacity),
        (2., color("overviewCheckBorder").gamma_multiply(opacity)),
    );
    if active > 0. {
        let check = load_adaptive_mask(
            ui.ctx(),
            "story-archive-checked",
            resource!("overview_photo_check"),
        );
        paint_icon(
            &painter,
            &check,
            Rect::from_min_size(center - vec2(10.5, 6.5), vec2(20., 14.)),
            color("overviewCheckBorder").gamma_multiply(active),
        );
    }
}
fn stamp(ui: &egui::Ui, p: &egui::Painter, tile: Rect, seconds: i32) {
    let text = if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    };
    let ink = color("msgDateImgFg");
    let galley = p.layout_no_wrap(text, FontId::proportional(13.), ink);
    let full = 26. + chats::pixel_text_width(&galley, ui.ctx().pixels_per_point());
    let show = full <= tile.width() - 6.;
    let r = Rect::from_min_size(
        tile.left_bottom() + vec2(3., -21.),
        vec2(if show { full } else { 20. }, 18.),
    );
    p.rect_filled(r, 4., color("msgDateImgBg"));
    let play = load_adaptive_mask(
        ui.ctx(),
        "story-archive-play",
        resource!("overview_video_play"),
    );
    paint_icon(
        p,
        &play,
        Rect::from_min_size(r.min + vec2(6., 3.), vec2(8., 12.)),
        color("historyFileThumbIconFg"),
    );
    if show {
        p.galley(
            pos2(r.left() + 20., r.center().y - galley.size().y / 2.),
            galley,
            ink,
        );
    }
}

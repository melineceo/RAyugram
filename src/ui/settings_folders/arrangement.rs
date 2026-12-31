//! Settings::SetupRecommendedSection and order changes shared by both folder strips.
use super::*;
use crate::telegram::{filters::ChatFilter, settings_folders::Recommendation};
use crate::ui::dialog_quick::folder_limit;

#[derive(Default)]
pub(super) struct State {
    recommended: Vec<Recommendation>,
    refresh_after: Option<Instant>,
    loading: Option<u64>,
    adding: Option<(u64, usize)>,
    reorder: Option<(u64, Vec<i32>, Vec<i32>)>,
}

impl State {
    pub(super) fn owns(&self, token: u64) -> bool {
        self.loading == Some(token)
            || self.adding.is_some_and(|(id, _)| id == token)
            || self.reorder.as_ref().is_some_and(|(id, _, _)| *id == token)
    }
}

fn send(app: &RAyugramApp, token: u64, request: FolderRequest) {
    app.send(Command::SaveFolder {
        account: app.account.id,
        generation: app.auth_generation,
        token,
        request,
    });
}

fn order(list: &[ChatFilter]) -> Vec<i32> {
    list.iter().map(|f| f.id).collect()
}

fn sort(list: &mut [ChatFilter], ids: &[i32]) {
    list.sort_by_key(|f| ids.iter().position(|&id| id == f.id));
}

pub(super) fn receive(app: &mut RAyugramApp, token: u64, result: Result<Outcome, String>) {
    let state = &mut app.folder_options.arrangement;
    if state.loading == Some(token) {
        state.loading = None;
        let delay = if let Ok(Outcome::Recommended(list)) = result {
            state.recommended = list;
            7200
        } else {
            10800
        };
        state.refresh_after = Some(Instant::now() + Duration::from_secs(delay));
        return;
    }
    if let Some((id, index)) = state.adding
        && id == token
    {
        state.adding = None;
        if result.is_ok() && index < state.recommended.len() {
            state.recommended.remove(index);
        }
    } else if let Some((_, before, after)) = state.reorder.take()
        && result.is_err()
        && order(&app.filters) == after
    {
        // Do not overwrite a newer updateDialogFilterOrder.
        sort(&mut app.filters, &before);
    }
    if let Err(err) = result {
        app.global_error = Some(err);
    }
}

pub(super) fn suggestions(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    const TITLE: &str = "Рекомендованные папки";
    let hidden = |ui: &egui::Ui| {
        let anchor = Rect::from_min_size(ui.next_widget_position(), Vec2::ZERO);
        crate::ui::settings_search::highlight(ui, TITLE, anchor);
    };
    if app.ayu.streamer_mode || app.account.id == 0 {
        hidden(ui);
        return;
    }
    let state = &app.folder_options.arrangement;
    if state.loading.is_none()
        && state.adding.is_none()
        && state.refresh_after.is_none_or(|t| t <= Instant::now())
    {
        let token = app.next_request_id();
        app.folder_options.arrangement.loading = Some(token);
        send(app, token, FolderRequest::Recommended);
    }
    if app
        .filters
        .iter()
        .filter(|f| f.id != 0 && !app.folder_actions.removed(f.id))
        .count()
        >= folder_limit(app)
    {
        hidden(ui);
        return;
    }
    let state = &app.folder_options.arrangement;
    let mut shown = false;
    let mut add = None;
    for (index, entry) in state.recommended.iter().enumerate() {
        let filter = &entry.filter;
        if app.filters.iter().any(|f| f.same_suggestion(filter)) {
            continue;
        }
        if !shown {
            ui.add_space(6.);
            divide(ui);
            ui.add_space(6.);
            subsection_title(ui, TITLE);
            shown = true;
        }
        let (rect, _) = row(ui, 58., Sense::hover());
        if let Some(icon) = sidebar::filter_mask(ui.ctx(), filter) {
            paint_icon(
                ui.painter(),
                &icon,
                Rect::from_center_size(rect.left_center() + vec2(30., -3.), Vec2::splat(80. / 3.)),
                color("activeButtonBg"),
            );
        }
        let button =
            ui.painter()
                .layout_no_wrap("Добавить".into(), semibold(13.), color("activeButtonFg"));
        let size = vec2(button.size().x + 32., 26.);
        let at = Rect::from_min_size(rect.right_center() - vec2(18. + size.x, 13.), size);
        let enabled = state.adding.is_none();
        let hit = ui.interact(
            at,
            ui.scope_id().with(("recommend", index)),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, "Добавить"));
        let bg = color(if enabled && hit.hovered() {
            "activeButtonBgOver"
        } else {
            "activeButtonBg"
        });
        ui.painter()
            .rect_filled(at, 13., bg.gamma_multiply(if enabled { 1. } else { 0.5 }));
        ui.painter().galley(
            at.center() - button.size() / 2.,
            button,
            color("activeButtonFg"),
        );
        crate::ui::rich_text::folder::row(ui,app,filter,rect.left_center()+vec2(60.,-11.),
            at.left()-8.,color("contactsNameFg"));
        paint_left_elided(ui,rect.translate(vec2(0.,10.)),&entry.description,
            FontId::proportional(13.),color("contactsStatusFg"),rect.left()+60.,at.left()-8.);
        if enabled && hit.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            add = Some((index, entry.clone()));
        }
    }
    if !shown {
        hidden(ui);
    }
    if let Some((index, entry)) = add {
        let token = app.next_request_id();
        app.folder_options.arrangement.adding = Some((token, index));
        send(app, token, FolderRequest::AddRecommended(entry));
    }
}

fn moved(
    before: &[i32],
    source: i32,
    target: i32,
    limit: usize,
    premium: bool,
    hide_all: bool,
) -> Option<Vec<i32>> {
    // The hidden All Chats id is a real server entry; keep its position.
    let positions: Vec<_> = before
        .iter()
        .enumerate()
        .take(limit.saturating_add(1))
        .filter_map(|(i, &id)| (id != 0 || (premium && !hide_all)).then_some(i))
        .collect();
    let a = positions.iter().position(|&i| before[i] == source)?;
    let b = positions.iter().position(|&i| before[i] == target)?;
    if a == b {
        return None;
    }
    let mut items: Vec<_> = positions.iter().map(|&i| before[i]).collect();
    let item = items.remove(a);
    items.insert(b, item);
    let mut result = before.to_vec();
    for (pos, id) in positions.into_iter().zip(items) {
        result[pos] = id;
    }
    if !premium
        && !hide_all
        && let Some(i) = result.iter().position(|&id| id == 0)
    {
        result[..=i].rotate_right(1);
    }
    Some(result)
}

pub(in crate::ui) fn apply(app: &mut RAyugramApp, movement: Option<(i32, i32)>) {
    let Some((source, target)) = movement else {
        return;
    };
    if !enabled(app) {
        return;
    }
    let before = order(&app.filters);
    let Some(after) = moved(
        &before,
        source,
        target,
        folder_limit(app),
        app.account.premium,
        app.ayu.hide_all_chats_folder,
    ) else {
        return;
    };
    let token = app.next_request_id();
    sort(&mut app.filters, &after);
    app.folder_options.arrangement.reorder = Some((token, before.clone(), after.clone()));
    send(app, token, FolderRequest::Reorder { before, after });
}

fn enabled(app: &RAyugramApp) -> bool {
    !app.ayu.streamer_mode
        && app.account.id != 0
        && app.folder_options.arrangement.reorder.is_none()
}

type Index = egui::layers::ShapeIdx;
struct Tile {
    id: i32,
    area: Rect,
    range: std::ops::Range<usize>,
}

#[derive(Clone)]
struct Drag {
    id: i32,
    offset: f32,
    before: Vec<i32>,
    shapes: Vec<egui::epaint::ClippedShape>,
    area: Rect,
}

pub(in crate::ui) struct Strip {
    horizontal: bool,
    start: Option<Index>,
    tiles: Vec<Tile>,
    dragging: Option<(usize, bool, bool)>,
}

impl Strip {
    pub(in crate::ui) fn new(ui: &egui::Ui, horizontal: bool) -> Self {
        let start = ui
            .input(|i| i.pointer.primary_down() || i.pointer.primary_released())
            .then(|| crate::ui::dialog_quick::paint_start(ui));
        Self {
            horizontal,
            start,
            tiles: vec![],
            dragging: None,
        }
    }

    pub(in crate::ui) fn item(&mut self, ui: &egui::Ui, id: i32, hit: &egui::Response) {
        let Some(start) = self.start else {
            return;
        };
        let end = crate::ui::dialog_quick::paint_start(ui);
        self.start = Some(end);
        let primary = egui::PointerButton::Primary;
        if hit.dragged_by(primary) || hit.drag_stopped_by(primary) {
            self.dragging = Some((
                self.tiles.len(),
                hit.drag_started_by(primary),
                hit.drag_stopped_by(primary),
            ));
        }
        self.tiles.push(Tile {
            id,
            area: hit.rect,
            range: start.0..end.0,
        });
    }

    pub(in crate::ui) fn finish(&self, ui: &egui::Ui, app: &RAyugramApp) -> Option<(i32, i32)> {
        let (from, begin, done) = self.dragging?;
        if !enabled(app) {
            return None;
        }
        let current = self.tiles.get(from)?;
        let horizontal = self.horizontal;
        let axis = |p: Pos2| if horizontal { p.x } else { p.y };
        let shift = |d: f32| if horizontal { vec2(d, 0.) } else { vec2(0., d) };
        let limit = folder_limit(app);
        let can_move = |id: i32| {
            (id != 0 || app.account.premium)
                && app
                    .filters
                    .iter()
                    .take(limit.saturating_add(1))
                    .any(|f| f.id == id)
        };
        if !can_move(current.id) {
            return None;
        }
        let key = ui.scope_id().with(("move-folder", horizontal));
        let layer = ui.layer_id();
        if begin {
            let origin = ui.input(|i| i.pointer.press_origin())?;
            // Cache just the pressed tile so it remains visible when the
            // scroll area clips its original position during edge scrolling.
            let shapes = ui.ctx().graphics(|g| {
                g.get(layer).map(|list| {
                    list.all_entries()
                        .skip(current.range.start)
                        .take(current.range.len())
                        .cloned()
                        .collect()
                })
            })?;
            let state = Drag {
                id: current.id,
                offset: axis(origin) - axis(current.area.min),
                before: order(&app.filters),
                shapes,
                area: current.area,
            };
            ui.data_mut(|d| d.insert_temp(key, state));
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            ui.data_mut(|d| d.remove::<Drag>(key));
            return None;
        }
        let drag = ui.data_mut(|d| {
            let current = d.get_temp::<Drag>(key);
            if done {
                d.remove::<Drag>(key);
            }
            current
        })?;
        if drag.id != current.id || drag.before != order(&app.filters) {
            return None;
        }
        let pointer = axis(ui.input(|i| i.pointer.interact_pos())?);
        let extent = axis(current.area.max) - axis(current.area.min);
        let lo = self.tiles.iter().find(|t| can_move(t.id))?;
        let hi = self.tiles.iter().rev().find(|t| can_move(t.id))?;
        let position = (pointer - drag.offset).clamp(
            axis(lo.area.min),
            (axis(hi.area.max) - extent).max(axis(lo.area.min)),
        );
        let mut target = from;
        for (i, tile) in self.tiles.iter().enumerate() {
            if i > from && position + extent > axis(tile.area.center()) && can_move(tile.id) {
                target = i;
            }
            if i < from && position < axis(tile.area.center()) && can_move(tile.id) {
                target = target.min(i);
            }
        }
        if done {
            return (from != target).then_some((drag.id, self.tiles[target].id));
        }
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        let clip = ui.clip_rect();
        if pointer < axis(clip.min) + 15. || pointer > axis(clip.max) - 15. {
            ui.scroll_with_delta(shift(if pointer < axis(clip.center()) {
                8.
            } else {
                -8.
            }));
            ui.ctx().request_repaint();
        }
        let floating = position - axis(drag.area.min);
        let bg = color(if horizontal { "dialogsBg" } else { "sideBarBg" });
        ui.ctx().graphics_mut(|g| {
            let Some(list) = g.get_mut(layer) else {
                return;
            };
            for i in from.min(target)..=from.max(target) {
                let transform = egui::emath::TSTransform::from_translation(shift(if i < from {
                    extent
                } else {
                    -extent
                }));
                for idx in self.tiles[i].range.clone() {
                    list.mutate_shape(egui::layers::ShapeIdx(idx), |shape| {
                        if i == from {
                            shape.shape = egui::Shape::Noop;
                        } else {
                            shape.transform(transform);
                            shape.clip_rect = shape.clip_rect.intersect(clip);
                        }
                    });
                }
            }
            let translated = drag.area.translate(shift(floating));
            list.add(clip, egui::Shape::rect_filled(translated, 0., bg));
            for mut s in drag.shapes {
                s.transform(egui::emath::TSTransform::from_translation(shift(floating)));
                list.add(clip.intersect(translated), s.shape);
            }
        });
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folder_drag_left_release_right_click_and_rollback_on_both_strips() {
        use egui::{Event, Layout, PointerButton};
        for horizontal in [true, false] {
            let ctx = egui::Context::default();
            let mut app = RAyugramApp::isolated(&ctx);
            app.account.id = 32;
            app.filters = (0..4)
                .map(|i| {
                    let mut f = ChatFilter::default_filter();
                    f.id = i;
                    f
                })
                .collect();
            let (worker, mut events) = crate::telegram::TelegramHandle::capture();
            app.worker = Some(worker);
            let frame = |app: &mut RAyugramApp, events: Vec<Event>| {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(620., 620.))),
                        events,
                        ..Default::default()
                    },
                    |root| {
                        let layout = if horizontal {
                            Layout::left_to_right(egui::Align::Min)
                        } else {
                            Layout::top_down(egui::Align::Min)
                        };
                        root.with_layout(layout, |ui| {
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            let mut strip = Strip::new(ui, horizontal);
                            for f in &app.filters {
                                let (area, hit) = ui
                                    .allocate_exact_size(Vec2::splat(62.), Sense::click_and_drag());
                                ui.painter().rect_filled(area, 0., color("sideBarBg"));
                                strip.item(ui, f.id, &hit);
                            }
                            let movement = strip.finish(ui, app);
                            apply(app, movement);
                        });
                    },
                );
                output.textures_delta.clear();
            };
            let point = |n: f32| {
                if horizontal {
                    egui::pos2(n, 22.)
                } else {
                    egui::pos2(22., n)
                }
            };
            let drag = |app: &mut RAyugramApp, button: PointerButton| {
                let click = |n, pressed| Event::PointerButton {
                    button,
                    pos: point(n),
                    pressed,
                    modifiers: Default::default(),
                };
                frame(app, vec![]);
                frame(app, vec![Event::PointerMoved(point(90.)), click(90., true)]);
                frame(app, vec![Event::PointerMoved(point(165.))]);
                frame(app, vec![Event::PointerMoved(point(210.))]);
                frame(app, vec![click(210., false)]);
            };
            drag(&mut app, PointerButton::Secondary);
            assert!(events.try_recv().is_err());
            for synced in [false, true] {
                drag(&mut app, PointerButton::Primary);
                let Command::SaveFolder {
                    token,
                    request: FolderRequest::Reorder { before, after },
                    ..
                } = events.try_recv().unwrap()
                else {
                    panic!()
                };
                assert_eq!(before, [0, 1, 2, 3]);
                assert_eq!(after, [0, 2, 3, 1]);
                assert_eq!(order(&app.filters), after);
                if synced {
                    app.filters.swap(1, 2);
                }
                receive(&mut app, token, Err("test".into()));
                assert_eq!(
                    order(&app.filters),
                    if synced { vec![0, 3, 2, 1] } else { before }
                );
            }
        }
    }

    #[test]
    fn folder_movement_preserves_limits_and_hidden_all_chats() {
        let ids = [0, 9, 5, 2, 8];
        assert_eq!(
            moved(&ids, 9, 2, 3, false, false),
            Some(vec![0, 5, 2, 9, 8])
        );
        assert_eq!(
            moved(&ids, 2, 9, 3, false, false),
            Some(vec![0, 2, 9, 5, 8])
        );
        assert_eq!(moved(&ids, 0, 9, 3, true, false), Some(vec![9, 0, 5, 2, 8]));
        for (a, b) in [(0, 9), (9, 0), (2, 8), (8, 2), (5, 5), (9, 99)] {
            assert!(moved(&ids, a, b, 3, false, false).is_none());
        }
        assert_eq!(
            moved(&[9, 0, 5, 2, 8], 2, 9, 4, true, true),
            Some(vec![2, 0, 9, 5, 8])
        );
    }
}

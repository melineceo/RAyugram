use super::*;
use crate::media::presentation::format_file_size;
use crate::ui::{
    assets::{MenuIcon, paint_icon},
    chats,
};
use std::ops::Range;

pub(super) const HEIGHT: f32 = 49.;
macro_rules! icon {
    ($ui:expr,$path:literal) => {
        assets::load_adaptive_mask($ui.ctx(), concat!("profile-song-", $path), resource!($path))
    };
}
fn entry(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    icon: MenuIcon,
    label: &str,
    event: Event,
    actions: &mut Vec<Action>,
) {
    let selected = chats::menu_row_with_padding(
        ui,
        app.assets.menu.get(&icon),
        label,
        color("windowFg"),
        14.,
    );
    if selected.clicked() || selected.secondary_clicked() {
        actions.push(Action::Track(event));
        ui.close();
    }
}
fn menu(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    id: i64,
    mine: bool,
    loaded: bool,
    saved: bool,
    actions: &mut Vec<Action>,
) {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    ui.set_width(if loaded {
        209.
    } else if mine {
        172.
    } else {
        188.
    });
    if loaded {
        entry(
            ui,
            app,
            MenuIcon::Folder,
            "Показать в папке",
            Event::Reveal(id),
            actions,
        );
    }
    if mine {
        entry(
            ui,
            app,
            MenuIcon::Download,
            "Сохранить как...",
            Event::SaveAs(id),
            actions,
        );
    } else {
        use music::save::Destination;
        if let Some(target) = music::save::destinations(ui, app, saved, false) {
            actions.push(Action::Track(match target {
                Destination::Profile => Event::Add(id),
                Destination::Saved => Event::Save(id),
                Destination::Downloads => Event::SaveAs(id),
            }));
        }
    }
    entry(
        ui,
        app,
        MenuIcon::Forward,
        "Переслать",
        Event::Forward(id),
        actions,
    );
    if mine {
        entry(
            ui,
            app,
            MenuIcon::Delete,
            "Удалить",
            Event::Delete(id),
            actions,
        );
    }
}
fn progress(p: &egui::Painter, at: Pos2, r: f32, value: f32) {
    let angles = (0..=40)
        .map(|index| std::f32::consts::TAU * (value.clamp(0.02, 1.) * index as f32 / 40. - 0.25));
    p.add(egui::Shape::line(
        angles.map(|angle| at + Vec2::angled(angle) * r).collect(),
        Stroke::new(1.5, Color32::WHITE),
    ));
}
// OverviewFileLayout is also used for shared music and round/voice rows.
pub(in crate::ui::peer_info) fn playback_icon(
    ui: &egui::Ui,
    p: &egui::Painter,
    center: Pos2,
    cover: Option<&egui::TextureHandle>,
    fill: Color32,
    state: Option<(bool, Option<f32>)>,
) {
    if let Some(image) = cover {
        chats::paint_rounded_texture(
            p,
            image,
            Rect::from_center_size(center, Vec2::splat(36.)),
            18.into(),
        );
        p.circle_filled(center, 18., Color32::from_black_alpha(102));
    } else {
        p.circle_filled(center, 18., fill);
    }
    let (tex, size) = match state {
        Some((_, Some(value))) => {
            progress(p, center, 16., value);
            (icon!(ui, "player/playlist_cancel"), vec2(12., 12.))
        }
        Some((true, None)) => (icon!(ui, "player/playlist_pause"), vec2(12., 14.)),
        _ => (icon!(ui, "player/playlist_play"), vec2(18., 16.)),
    };
    paint_icon(
        p,
        &tex,
        Rect::from_center_size(center, size),
        color(if cover.is_some() {
            "historyFileThumbIconFg"
        } else {
            "historyFileInIconFg"
        }),
    );
}
pub(in crate::ui::peer_info) fn transfer_icon(
    ui: &egui::Ui,
    p: &egui::Painter,
    badge: Pos2,
    bg: Color32,
    active: Option<&crate::storage::downloads::Row>,
    size: u64,
) {
    p.circle_filled(badge, 10.5, color("windowBg"));
    p.circle_filled(badge, 9.5, bg);
    let (glyph, size) = if let Some(file) = active {
        progress(p, badge, 7.5, file.received() as f32 / size.max(1) as f32);
        (icon!(ui, "history_audio_cancel"), Vec2::splat(12.))
    } else {
        (icon!(ui, "history_audio_download"), Vec2::splat(12.))
    };
    paint_icon(
        p,
        &glyph,
        Rect::from_center_size(badge, size),
        color("historyFileInIconFg"),
    );
}
pub(in crate::ui::peer_info) fn title(
    p: &egui::Painter,
    at: Pos2,
    doc: &Document,
    max_width: f32,
) -> Rect {
    crate::ui::extras::music::track_title(p, at, doc, max_width, false)
}
pub(in crate::ui::peer_info) use crate::ui::chats::files::time as duration;
fn item(bounds: Rect, index: usize) -> Rect {
    Rect::from_min_size(
        bounds.min + vec2(0., index as f32 * HEIGHT),
        vec2(bounds.width(), HEIGHT),
    )
}
// ListSection gives the reorderable column two extra insets of
// infoMediaLeft + stickersReorderIcon.width(). The outer inset is blank.
const INSET: f32 = 3. + 20.;
fn handle(r: Rect) -> Rect {
    Rect::from_min_size(
        pos2(r.right() - 2. * INSET, r.top() + 14.),
        Vec2::splat(20.),
    )
}
fn drag_area(r: Rect) -> Rect {
    r.with_min_x(handle(r).left() - 18.)
        .with_max_x(r.right() - INSET)
}
fn shifted(index: usize, from: usize, to: usize) -> usize {
    if index == from {
        to
    } else if index > from && index <= to {
        index - 1
    } else if index < from && index >= to {
        index + 1
    } else {
        index
    }
}
#[derive(Clone, Copy)]
struct Drag {
    from: usize,
    to: usize,
    origin: Pos2,
    grab_y: f32,
    moving: bool,
}

fn reorder_drag(
    ui: &mut egui::Ui,
    key: egui::Id,
    bounds: Rect,
    docs: &[Document],
    first: usize,
    hits: &[egui::Response],
    actions: &mut Vec<Action>,
) -> Option<(usize, usize, f32)> {
    let (pressed, down, released, cancel, at) = ui.input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.pointer.primary_released(),
            !i.focused || i.key_pressed(egui::Key::Escape),
            i.pointer.latest_pos(),
        )
    });
    let mut drag = ui.data(|d| d.get_temp::<Drag>(key));
    if pressed {
        drag = hits
            .iter()
            .position(|hit| hit.is_pointer_button_down_on())
            .and_then(|offset| {
                let from = first + offset;
                let row = item(bounds, from);
                let origin = ui.input(|i| i.pointer.press_origin())?;
                drag_area(row).contains(origin).then_some(Drag {
                    from,
                    to: from,
                    origin,
                    grab_y: origin.y - row.top(),
                    moving: false,
                })
            });
    }
    let mut drag = drag?;
    if cancel
        || (!down && !released)
        || at.is_none()
        || drag.from >= docs.len()
        || drag.to >= docs.len()
    {
        ui.data_mut(|d| d.remove::<Drag>(key));
        return None;
    }
    let at = at?;
    let delta = at - drag.origin;
    drag.moving |= delta.x.abs() + delta.y.abs() > 10.;
    if drag.moving && bounds.with_max_x(bounds.right() - INSET).contains(at) {
        drag.to = (((at.y - bounds.top()) / HEIGHT).floor() as usize).min(docs.len() - 1);
    }
    if released {
        ui.data_mut(|d| d.remove::<Drag>(key));
        if drag.moving && drag.to != drag.from {
            actions.push(Action::Track(Event::Move(docs[drag.from].id(), drag.to)));
        }
    } else {
        ui.data_mut(|d| d.insert_temp(key, drag));
        ui.ctx().set_cursor_icon(egui::CursorIcon::Move);
        let edge = ui.clip_rect();
        if drag.moving && (at.y < edge.top() + 16. || at.y > edge.bottom() - 16.) {
            ui.scroll_with_delta(vec2(0., if at.y < edge.center().y { 9. } else { -9. }));
            ui.ctx().request_repaint();
        }
    }
    drag.moving
        .then_some((drag.from, drag.to, at.y - drag.grab_y))
}
pub(super) fn paint(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    bounds: Rect,
    range: Range<usize>,
    source: Surface,
    actions: &mut Vec<Action>,
) {
    let list = &app.peer_info.playlist;
    let mine = chat.id == app.account.id && (source == Surface::Panel || app.peer_info.mine);
    let reorder = mine && source == Surface::Profile;
    let docs = source.tracks(app);
    let saved = source.saved(app);
    let music = &app.extras.music;
    let root = ui.scope_id().with(("playlist-row", chat.id, list.revision));
    if source == Surface::Panel && music.history_queue() {
        // Info::Media::Provider::fillSections walks the shared history newest
        // first. The player itself advances in chronological order.
        for i in range {
            let Some(post) = music.post(docs.len() - 1 - i) else {
                continue;
            };
            super::super::media::audio::paint(
                ui,
                app,
                chat,
                post,
                None,
                false,
                item(bounds, i),
                root,
                actions,
            );
        }
        return;
    }
    let pending = if reorder { list.pending_move() } else { None };
    // Invert the pending move to look up the document in the committed list.
    let document = |slot: usize| &docs[pending.map_or(slot, |(from, to)| shifted(slot, to, from))];
    let enabled = reorder && list.pending.is_none();
    let first = range.start;
    let hits: Vec<_> = range
        .clone()
        .map(|i| {
            let row = item(bounds, i);
            let area = if reorder {
                row.with_max_x(row.right() - INSET)
            } else {
                row
            };
            ui.interact(
                area,
                root.with(document(i).id()),
                if enabled {
                    Sense::click_and_drag()
                } else {
                    Sense::click()
                },
            )
        })
        .collect();
    let key = root.with("drag");
    let dragging = if enabled {
        reorder_drag(ui, key, bounds, docs, first, &hits, actions)
    } else {
        if reorder {
            ui.data_mut(|d| d.remove::<Drag>(key));
        }
        None
    };
    let slide = crate::ui::power::interface_duration(ui.ctx(), 0.15);
    let (from, to, y) = dragging.unwrap_or((usize::MAX, usize::MAX, 0.));
    for i in range.filter(|i| *i != from).chain(dragging.map(|d| d.0)) {
        let doc = document(i);
        let Document::Document(data) = doc else {
            continue;
        };
        let Some(audio) = api::metadata(doc) else {
            continue;
        };
        let id = data.id;
        let row_id = root.with(id);
        let original = item(bounds, i);
        let r = if reorder {
            // Animate in content coordinates so scrolling never lags behind the pointer.
            let top = if i == from {
                let last = (bounds.height() - HEIGHT).max(0.);
                (y - bounds.top()).clamp(0., last)
            } else {
                shifted(i, from, to) as f32 * HEIGHT
            };
            let offset = ui.ctx().animate_value_with_time(
                row_id.with("position"),
                top,
                if i == from { 0. } else { slide },
            );
            original.translate(vec2(0., offset - i as f32 * HEIGHT))
        } else {
            original
        };
        if !ui.is_rect_visible(r) {
            continue;
        }
        if music.needs_cover(doc) {
            actions.push(Action::Music(music::Action::Art(
                doc.clone(),
                crate::telegram::extras::CoverPolicy::Profile,
            )));
        }
        let tile = Rect::from_min_size(r.min + vec2(17., 7.), Vec2::splat(36.));
        let center = tile.center();
        let badge = center + vec2(13., 13.);
        let record = file(app, chat.id, id);
        let loaded = record.is_some_and(|row| !row.active());
        let active = record.filter(|row| row.active());
        let hit = hits.get(i.wrapping_sub(first));
        let at = hit.and_then(|hit| hit.interact_pointer_pos().or_else(|| hit.hover_pos()));
        let by = |area: Rect| at.is_some_and(|at| area.contains(at));
        let corner = !loaded && by(Rect::from_center_size(badge, Vec2::splat(20.)));
        let over_play = by(tile) && !corner;
        let panel = source == Surface::Panel;
        let p = ui.painter_at(r);
        if i == from
            || (panel && hit.is_some_and(|hit| hit.hovered() || hit.is_pointer_button_down_on()))
        {
            p.rect_filled(
                r,
                0.,
                color(
                    if panel && hit.is_some_and(|hit| hit.is_pointer_button_down_on()) {
                        "windowBgRipple"
                    } else {
                        "windowBgOver"
                    },
                ),
            );
        }
        let left = r.min + vec2(63., 16.);
        let width = (r.right() - left.x - 17. - if reorder { 2. * INSET } else { 0. }).max(1.);
        let name = title(&p, left, doc, width);
        if dragging.is_none()
            && let Some(hit) = hit
        {
            if enabled && by(drag_area(original)) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Move);
            } else if corner || over_play || (by(name) && active.is_none()) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                if hit.clicked() && !egui::Popup::is_any_open(ui.ctx()) {
                    actions.push(Action::Track(if corner {
                        Event::Download(id)
                    } else {
                        Event::Play(id)
                    }));
                }
            }
            if let Some(popup) = crate::ui::appearance::context_at_pointer(hit) {
                popup
                    .gap(0.)
                    .frame(history_menu::history_popup_frame())
                    .show(|ui| menu(ui, app, id, mine, loaded, saved.contains(&id), actions));
            }
        }
        let bg = color(if panel {
            "mediaPlayerActiveFg"
        } else {
            "msgFileInBg"
        });
        let fill = if !panel && over_play {
            color("msgFileInBgOver")
        } else {
            bg
        };
        let state = music.profile_state(chat.id, id);
        playback_icon(ui, &p, center, music.art(id), fill, state);
        if active.is_some()
            || state.is_some_and(|(playing, fraction)| playing || fraction.is_some())
        {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(80));
        }
        if !loaded {
            transfer_icon(
                ui,
                &p,
                badge,
                if corner { color("msgFileInBgOver") } else { bg },
                active,
                data.size.max(1) as u64,
            );
        }
        let bytes = data.size.max(0) as u64;
        let status = if let Some((at, total)) = state.and_then(|_| music.played_time()) {
            format!("{} / {}", duration(at), duration(total))
        } else if let Some(file) = active {
            chats::files::progress(file.received(), file.total.max(bytes))
        } else if loaded {
            duration(audio.duration)
        } else {
            format!("{}, {}", duration(audio.duration), format_file_size(bytes))
        };
        let (line, _) =
            crate::ui::widgets::pixel_line(&p, &status, FontId::proportional(13.), width, 1);
        p.galley(r.min + vec2(63., 25.), line, color("mediaInFg"));
        if reorder {
            paint_icon(
                &p,
                &icon!(ui, "stickers_reorder"),
                handle(r),
                color("menuIconFg"),
            );
        }
    }
}

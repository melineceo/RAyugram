use super::*;
use crate::ui::{assets::load_adaptive_mask, channel_tools::resource, paint_icon};
use std::time::Duration;

pub(in crate::ui::emoji_panel) fn columns(width: f32) -> usize {
    ((width - 14.) / GRID_CELL).round().max(1.) as usize
}
pub(in crate::ui::emoji_panel) fn size(width: f32) -> Vec2 {
    let x = ((width - 12.) / columns(width) as f32).floor();
    vec2(x, (x - 2.).max(1.))
}

pub(in crate::ui::emoji_panel) fn tile(
    ui: &mut egui::Ui,
    media: &mut Library,
    row: Rect,
    id: Id,
    i: usize,
    status: Option<(Choice, &Item)>,
    selection: &mut Selection,
) {
    tinted_tile(
        ui,
        media,
        row,
        id,
        i,
        status,
        selection,
        palette_color("windowActiveTextFg"),
    );
}

fn tinted_tile(
    ui: &mut egui::Ui,
    media: &mut Library,
    row: Rect,
    id: Id,
    i: usize,
    status: Option<(Choice, &Item)>,
    selection: &mut Selection,
    tint: Color32,
) {
    let cell = size(row.width());
    let left = ((row.width() - cell.x * columns(row.width()) as f32) / 2.).floor() + 2.;
    let tile = Rect::from_min_size(row.min + vec2(left + i as f32 * cell.x, 0.), cell);
    let hit = ui
        .interact(tile, id.with(status.map(|s| s.0)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.hovered() || hit.has_focus() {
        ui.painter().rect_filled(
            Rect::from_center_size(tile.center(), AREA),
            PANEL_RADIUS,
            palette_color("windowBgOver"),
        );
    }
    // Data::FrameSizeFromTag(Large) = AdjustCustomEmojiSize(24) = 27.
    let art = Rect::from_center_size(tile.center(), Vec2::splat(27.));
    if let Some((choice, item)) = status {
        if !media.paint_status(ui, item, art, power::effective(ui.ctx()).emoji_panel, tint) {
            ui.painter()
                .rect_filled(art, 4., palette_color("windowBgOver"));
        }
        if hit.secondary_clicked() {
            *selection =
                Selection::Menu(hit.interact_pointer_pos().unwrap_or(tile.center()), choice);
        }
    } else {
        let icon = load_adaptive_mask(
            ui.ctx(),
            "status-reset",
            resource!("emoji/stickers_premium"),
        );
        let art = Rect::from_center_size(tile.center(), Vec2::splat(32.));
        paint_icon(ui.painter(), &icon, art, tint);
    }
    if hit.clicked() {
        *selection = Selection::Set(status.map(|s| s.0), None);
    }
}

fn tabs(
    ui: &mut egui::Ui,
    rect: Rect,
    selected: Option<usize>,
    media: &mut Library,
    packs: &[IconPack],
    gifts: bool,
    tint: Option<Color32>,
) -> Option<usize> {
    let mut jump = None;
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    child.shrink_clip_rect(rect);
    egui::ScrollArea::horizontal()
        .id_salt("status-tabs")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(&mut child, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.add_space(3.);
                let first = 1 + usize::from(gifts);
                for index in 0..(first + packs.len()) {
                    let (slot, hit) =
                        ui.allocate_exact_size(vec2(30., rect.height()), Sense::click());
                    if !ui.is_rect_visible(slot) {
                        continue;
                    }
                    let art = Rect::from_center_size(slot.center(), Vec2::splat(24.));
                    let active = selected == Some(index);
                    if active || hit.hovered() {
                        ui.painter().rect_filled(
                            Rect::from_center_size(slot.center(), Vec2::splat(28.)),
                            8.,
                            palette_color(if active {
                                "windowBgRipple"
                            } else {
                                "windowBgOver"
                            }),
                        );
                    }
                    let title = if index < first {
                        let (key, bytes, title) = if index == 0 {
                            ("emoji-recent", resource!("emoji/emoji_recent"), "Недавние")
                        } else {
                            (
                                "emoji-status-gifts",
                                resource!("menu/unique"),
                                "Коллекционные подарки",
                            )
                        };
                        let icon = load_adaptive_mask(ui.ctx(), key, bytes);
                        paint_icon(
                            ui.painter(),
                            &icon,
                            art,
                            palette_color(if active { "windowFg" } else { "emojiIconFg" }),
                        );
                        title
                    } else {
                        let p = &packs[index - first];
                        let shelf = Shelf::Set(p.set.id, p.set.access_hash);
                        let cover = p
                            .cover
                            .clone()
                            .or_else(|| media.items(shelf).and_then(|v| v.first().cloned()));
                        if let Some(item) = cover {
                            media.paint_status(
                                ui,
                                &item,
                                art,
                                power::effective(ui.ctx()).emoji_panel,
                                tint.unwrap_or_else(|| palette_color("windowFg")),
                            );
                        } else {
                            media.request(shelf);
                        }
                        p.set.title.as_str()
                    };
                    if hit
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(title)
                        .clicked()
                    {
                        jump = Some(index);
                    }
                }
            });
        });
    jump
}

fn header(ui: &mut egui::Ui, width: f32, title: &str) {
    let (row, _) = ui.allocate_exact_size(vec2(width, HEADER_HEIGHT), Sense::hover());
    if ui.is_rect_visible(row) {
        crate::ui::appearance::paint_left_elided(
            ui,
            row,
            title,
            semibold(13.),
            palette_color("emojiPanHeaderFg"),
            row.left() + 15.,
            row.right() - 15.,
        );
    }
}

fn statuses(
    ui: &mut egui::Ui,
    width: f32,
    media: &mut Library,
    values: &[(Choice, Item)],
    reset: bool,
    selection: &mut Selection,
) {
    let cols = columns(width);
    let n = values.len() + usize::from(reset);
    let base = ui.scope_id().with(("status-items", reset));
    for row in 0..n.div_ceil(cols) {
        let (r, _) = ui.allocate_exact_size(vec2(width, size(width).y), Sense::hover());
        if !ui.is_rect_visible(r) {
            continue;
        }
        for i in 0..cols.min(n - row * cols) {
            let k = row * cols + i;
            let entry = k
                .checked_sub(usize::from(reset))
                .and_then(|index| values.get(index))
                .map(|(choice, item)| (*choice, item));
            tile(ui, media, r, base.with(k), i, entry, selection);
        }
    }
}

fn pack(
    ui: &mut egui::Ui,
    width: f32,
    media: &mut Library,
    p: &IconPack,
    selection: &mut Selection,
    peer: Option<&PeerGrid<'_>>,
) {
    header(ui, width, &p.set.title);
    let key = Shelf::Set(p.set.id, p.set.access_hash);
    let cols = columns(width);
    let blocked = peer
        .filter(|p| p.status && !p.excluded.is_empty())
        .map(|p| p.excluded);
    let allowed = |item: &&Item| blocked.is_none_or(|set| !set.contains(&item.doc.id()));
    let count = media.items(key).map_or_else(
        || p.set.count.clamp(1, 2000) as usize,
        |items| {
            if blocked.is_some() {
                items.iter().filter(allowed).count()
            } else {
                items.len()
            }
        },
    );
    let tint = peer.map_or_else(|| palette_color("windowActiveTextFg"), |p| p.tint);
    let height = size(width).y;
    // Reserve the true section height even for unloaded packs so tab jumps
    // remain stable when earlier requests complete.
    let (area, _) = ui.allocate_exact_size(
        vec2(width, height * count.div_ceil(cols) as f32),
        Sense::hover(),
    );
    if !ui.is_rect_visible(area) {
        return;
    }
    let start = ((ui.clip_rect().top() - area.top()) / height)
        .floor()
        .max(0.) as usize;
    let end = (((ui.clip_rect().bottom() - area.top()) / height)
        .ceil()
        .max(0.) as usize)
        .min(count.div_ceil(cols));
    let id = ui.scope_id().with(("status-pack", key));
    for row in start..end {
        let Some(items) = media.items(key) else {
            media.request(key);
            break;
        };
        let visible = if blocked.is_none() {
            items[row * cols..(row * cols + cols).min(count)].to_vec()
        } else {
            items
                .iter()
                .filter(allowed)
                .skip(row * cols)
                .take(cols)
                .cloned()
                .collect()
        };
        let r = Rect::from_min_size(
            area.min + vec2(0., row as f32 * height),
            vec2(width, height),
        );
        for (i, item) in visible.iter().enumerate() {
            tinted_tile(
                ui,
                media,
                r,
                id.with((row, i)),
                i,
                Some((Choice::document(item.doc.id()), item)),
                selection,
                tint,
            );
        }
    }
}

pub(super) fn show(
    ui: &mut egui::Ui,
    panel: &mut EmojiPanelState,
    picker: &mut Picker,
    area: Rect,
    selection: &mut Selection,
) {
    let catalog = &panel.status.catalog;
    let media = &mut panel.media;
    let width = area.width();
    let bar = Rect::from_min_size(area.min, vec2(width, 36.));
    let gifts = !catalog.gifts.is_empty();
    let jump = tabs(
        ui,
        bar,
        (!picker.search.active()).then_some(picker.tab),
        media,
        &panel.packs,
        gifts,
        None,
    );
    if let Some(index) = jump {
        picker.tab = index;
        picker.search = Default::default();
    }
    let body = Rect::from_min_max(bar.left_bottom() + vec2(0., 1.), area.max);
    let mut list = ui.new_child(egui::UiBuilder::new().max_rect(body));
    list.shrink_clip_rect(body);
    list.spacing_mut().item_spacing = Vec2::ZERO;
    let mut more = false;
    egui::ScrollArea::vertical()
        .id_salt("status-body")
        .max_height(body.height())
        .auto_shrink([false, false])
        .show(&mut list, |ui| {
            let mut active = 0;
            let mut section = |ui: &mut egui::Ui, index: usize| {
                let pos = ui.next_widget_position();
                if jump == Some(index) {
                    ui.scroll_to_rect(
                        Rect::from_min_size(pos, Vec2::splat(1.)),
                        Some(egui::Align::Min),
                    );
                }
                if pos.y <= ui.clip_rect().top() + 1. {
                    active = index;
                }
            };
            section(ui, 0);
            let (search_row, _) = ui.allocate_exact_size(vec2(width, 49.), Sense::hover());
            // searchMargin(1, 11, 2, 5) in defaultEmojiPan. The avatar control
            // already adds 8px horizontally and 9px above the input.
            let mut field =
                Rect::from_min_max(search_row.min + vec2(1., 2.), search_row.max - vec2(1., 0.));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(search_row));
            if picker.focus && !child.is_sizing_pass() {
                let id = child.scope_id().with("avatar-query");
                child.memory_mut(|m| m.request_focus(id));
                picker.focus = false;
            }
            let search = &mut picker.search;
            let changed =
                avatar::photo_search(&mut child, search, &catalog.groups, media, &mut field);
            if changed {
                ui.scroll_to_rect(search_row, Some(egui::Align::Min));
            }
            avatar::update_avatar_search(
                ui,
                search,
                &panel.words,
                &catalog.groups,
                &panel.packs,
                media,
                changed,
                Some(&catalog.recent),
            );
            if search.active() {
                avatar::status_results(ui, media, width, selection, search);
                if let Some(e) = &search.search_error
                    && search.search.is_empty()
                {
                    ui.label(e);
                }
                more = search.pack.is_none() && ui.next_widget_position().y <= body.bottom() + 80.;
            } else {
                statuses(ui, width, media, &catalog.recent, true, selection);
                if let Some(error) = &panel.status.error {
                    ui.vertical_centered(|ui| {
                        ui.label(error);
                        if ui.link("Повторить").clicked() {
                            *selection = Selection::Retry;
                        }
                    });
                } else if catalog.recent.is_empty() && panel.status.loading {
                    ui.vertical_centered(|ui| {
                        ui.spinner();
                    });
                }
                if gifts {
                    section(ui, 1);
                    header(ui, width, "Коллекционные подарки");
                    statuses(ui, width, media, &catalog.gifts, false, selection);
                }
                for (index, p) in panel.packs.iter().enumerate() {
                    section(ui, index + 1 + usize::from(gifts));
                    pack(ui, width, media, p, selection, None);
                }
            }
            if jump.is_none() {
                picker.tab = active;
            }
        });
    if more
        && let (Some(query), Some(offset)) = (
            picker.search.requested.as_mut(),
            picker.search.search_next.take(),
        )
    {
        query.offset = offset;
        if let Some(results) = &mut picker.search.avatar {
            results.loading = Some(Instant::now());
        }
        media.commands.push(Command::SearchComposerEmoji {
            query: query.clone(),
        });
    }
    if !media.commands.is_empty() {
        ui.ctx().request_repaint_after(Duration::from_millis(16));
    }
}

// EditPeerColorBox and EmojiStatusPanel use the same compact selector.
// The first cell clears the field. The status menu is channel-only.
pub(in crate::ui) struct PeerGrid<'a> {
    pub items: &'a [Item],
    pub status: bool,
    pub excluded: &'a std::collections::HashSet<i64>,
    pub tint: Color32,
}

pub(in crate::ui) fn background(
    ui: &mut egui::Ui,
    panel: &mut EmojiPanelState,
    area: Rect,
) -> Option<Option<i64>> {
    match peer_grid(ui, panel, area, None) {
        Selection::Set(choice, _) => Some(choice.map(|c| c.document)),
        _ => None,
    }
}

pub(in crate::ui) fn peer_grid(
    ui: &mut egui::Ui,
    panel: &mut EmojiPanelState,
    area: Rect,
    peer: Option<PeerGrid<'_>>,
) -> Selection {
    let status = peer.as_ref().is_some_and(|p| p.status);
    let tint = peer
        .as_ref()
        .map_or_else(|| palette_color("windowActiveTextFg"), |p| p.tint);
    let packs = if status {
        panel.request_catalog(true);
        panel
            .packs
            .iter()
            .filter(|p| p.set.channel_emoji_status && !p.set.archived)
            .cloned()
            .collect()
    } else {
        panel.background_packs()
    };
    let media = &mut panel.media;
    media.mark_inline_grid_visible();
    if peer.is_none() {
        media.request(Shelf::Background);
    }
    let tab_id = ui.scope_id().with("background-pack");
    let selected = ui.ctx().data(|d| d.get_temp::<usize>(tab_id)).unwrap_or(0);
    let bar = Rect::from_min_max(area.left_bottom() - vec2(0., 36.), area.max);
    let jump = tabs(
        ui,
        bar,
        Some(selected),
        media,
        &packs,
        false,
        peer.as_ref().map(|p| p.tint),
    );
    let body = Rect::from_min_max(area.min, bar.right_top());
    let mut list = ui.new_child(egui::UiBuilder::new().max_rect(body));
    list.shrink_clip_rect(body);
    list.spacing_mut().item_spacing = Vec2::ZERO;
    let mut action = Selection::None;
    let mut active = 0;
    let width = area.width();
    let cell = size(width);
    let n = columns(width);
    egui::ScrollArea::vertical()
        .id_salt("background-grid")
        .max_height(body.height())
        .auto_shrink([false, false])
        .show(&mut list, |ui| {
            let mut section = |ui: &mut egui::Ui, index: usize| {
                let pos = ui.next_widget_position();
                if pos.y <= ui.clip_rect().top() + 1. {
                    active = index;
                }
                if jump == Some(index) {
                    ui.scroll_to_rect(
                        Rect::from_min_size(pos, Vec2::splat(1.)),
                        Some(egui::Align::Min),
                    );
                }
            };
            section(ui, 0);
            ui.add_space(6.);
            let items = |media: &Library| {
                if let Some(peer) = &peer {
                    Some(peer.items.len())
                } else {
                    media.items(Shelf::Background).map(|items| items.len())
                }
            };
            if let Some(count) = items(media) {
                let total = count + 1;
                let id = ui.scope_id().with("default-patterns");
                for row in 0..total.div_ceil(n) {
                    let (r, _) = ui.allocate_exact_size(vec2(width, cell.y), Sense::hover());
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    for i in 0..n.min(total - row * n) {
                        let index = row * n + i;
                        if index == 0 {
                            let p = r.left_center()
                                + vec2(
                                    ((width - n as f32 * cell.x) / 2.).floor() + 2. + cell.x / 2.,
                                    0.,
                                );
                            let rect = Rect::from_center_size(p, cell);
                            let hit = ui
                                .interact(rect, id.with("clear"), Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if hit.hovered() {
                                ui.painter().rect_filled(
                                    Rect::from_center_size(p, AREA),
                                    PANEL_RADIUS,
                                    palette_color("windowBgOver"),
                                );
                            }
                            ui.painter().circle_filled(p, 10., tint);
                            ui.painter().rect_filled(
                                Rect::from_center_size(p, vec2(12., 4.)),
                                0.,
                                palette_color("windowBg"),
                            );
                            if hit.clicked() {
                                action = Selection::Set(None, None);
                            }
                        } else {
                            let item = if let Some(peer) = &peer {
                                peer.items.get(index - 1)
                            } else {
                                media
                                    .items(Shelf::Background)
                                    .and_then(|v| v.get(index - 1))
                            }
                            .cloned();
                            if let Some(item) = item {
                                tinted_tile(
                                    ui,
                                    media,
                                    r,
                                    id.with(index),
                                    i,
                                    Some((Choice::document(item.doc.id()), &item)),
                                    &mut action,
                                    tint,
                                );
                            }
                        }
                    }
                }
            } else if media.failed(Shelf::Background) {
                ui.vertical_centered(|ui| {
                    if ui.link("Повторить").clicked() {
                        media.invalidate(Shelf::Background);
                    }
                });
            } else {
                ui.vertical_centered(|ui| {
                    ui.spinner();
                });
            }
            for (index, pack_data) in packs.iter().enumerate() {
                section(ui, index + 1);
                pack(ui, width, media, pack_data, &mut action, peer.as_ref());
            }
        });
    ui.ctx()
        .data_mut(|d| d.insert_temp(tab_id, jump.unwrap_or(active)));
    match action {
        Selection::Menu(..) if !status => Selection::None,
        other => other,
    }
}

#[test]
fn status_cells_fit_nine_per_row_and_scroll_in_35_px_steps() {
    assert_eq!(columns(345.), 9);
    assert_eq!(size(345.), vec2(37., 35.));
}

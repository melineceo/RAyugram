use super::*;
use crate::{
    telegram::channel_settings::archive::albums::{self as api, Album, Catalog, Edit, List, Saved},
    ui::{
        assets::{MenuIcon, load_adaptive_mask},
        chats::{self, MenuClick},
    },
};
mod editor;
#[cfg(test)]
mod tests;
pub(super) use editor::show as editor;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Op {
    Tab(i32),
    New,
    Rename(i32),
    Delete(i32),
    Items(i32),
    Share(i32),
    Reorder,
    ApplyOrder,
    Move(usize, usize),
}

#[derive(Default)]
pub(super) struct Browser {
    catalog: Option<Catalog>,
    name: Option<Name>,
    pub(super) picker: Option<Box<Picker>>,
    delete: Option<i32>,
    order: Option<Vec<Album>>,
    tab_drag: Option<i32>,
    pub(super) drag: Option<(usize, usize)>,
    pending: bool,
    limit: bool,
    scroll: crate::ui::subtabs::Scroll,
}
struct Name {
    id: i32,
    text: String,
    error: bool,
    focus: bool,
}
pub(super) struct Picker {
    id: i32,
    pub(super) grid: State,
    initial: HashSet<i32>,
    error: Option<String>,
}
impl Picker {
    fn append(&mut self, batch: &Batch) {
        for row in &batch.rows {
            if row.albums.contains(&self.id) && self.initial.insert(row.id) {
                self.grid.selected.insert(row.id);
            }
        }
        self.grid.append(batch);
        self.error = None;
    }
    fn changes(&self) -> Option<Edit> {
        let mut add: Vec<_> = self
            .grid
            .selected
            .difference(&self.initial)
            .copied()
            .collect();
        let mut remove: Vec<_> = self
            .initial
            .difference(&self.grid.selected)
            .copied()
            .collect();
        add.sort_unstable();
        remove.sort_unstable();
        (!add.is_empty() || !remove.is_empty()).then_some(Edit::Items {
            id: self.id,
            add,
            remove,
        })
    }
}
impl Browser {
    pub(super) fn modal(&self) -> bool {
        self.name.is_some() || self.picker.is_some() || self.delete.is_some() || self.limit
    }
    fn get(&self, id: i32) -> Option<&Album> {
        self.catalog.as_ref()?.albums.iter().find(|a| a.id == id)
    }
    fn link(&self, id: i32) -> Option<String> {
        self.get(id)?;
        let username = self
            .catalog
            .as_ref()?
            .username
            .as_deref()?
            .trim_start_matches('@');
        (!username.is_empty()).then(|| format!("https://t.me/{username}/a/{id}"))
    }
}

impl State {
    pub(in crate::ui::channel_settings) fn received_archive(&mut self, page: &Batch) {
        if let Some(picker) = self.albums.picker.as_mut() {
            picker.append(page);
        } else if self.album.is_none() {
            self.append(page);
        }
    }
    pub(in crate::ui::channel_settings) fn publications(&mut self, list: &List) {
        if self.album != Some(list.album) {
            return;
        }
        if let Some(catalog) = &list.catalog {
            self.albums.catalog = Some(catalog.clone());
        }
        self.append(&list.page);
        if list.album != 0 && self.albums.get(list.album).is_none() {
            self.album = Some(0);
            self.reload = true;
        }
    }
    pub(in crate::ui::channel_settings) fn failed_edit(&mut self, error: &str) -> bool {
        if self.albums.pending {
            self.albums.pending = false;
            if error.contains("ALBUMS_TOO_MANY") {
                self.albums.name = None;
                self.albums.limit = true;
            }
            return true;
        }
        if let Some(picker) = &mut self.albums.picker {
            picker.error = Some(error.to_owned());
            return true;
        }
        false
    }
    pub(in crate::ui::channel_settings) fn saved(&mut self, result: &Saved) {
        self.albums.pending = false;
        self.albums.name = None;
        self.albums.picker = None;
        self.albums.delete = None;
        self.albums.order = None;
        self.albums.tab_drag = None;
        match &result.edit {
            Edit::Create(_) => self.album = Some(result.album.as_ref().map_or(0, |a| a.id)),
            Edit::Delete(id) if self.album == Some(*id) => self.album = Some(0),
            _ => {}
        }
        self.reload = true;
    }
}
fn save(app: &mut App, panel: &mut Panel, edit: Edit) {
    let state = &panel.archive;
    let (account, generation) = state.session;
    if !state.rights.edit
        || (account, generation) != (app.account.id, app.auth_generation)
        || panel.pending.is_some()
    {
        return;
    }
    super::super::send(
        app,
        panel,
        Request::EditAlbum {
            edit,
            account,
            generation,
        },
    );
    panel.archive.albums.pending = panel.pending.is_some();
}
pub(super) fn perform(app: &mut App, panel: &mut Panel, op: Op) {
    let state = &mut panel.archive;
    let Some(album) = state.album else {
        return;
    };
    if panel.pending.is_some() || state.session != (app.account.id, app.auth_generation) {
        return;
    }
    match op {
        Op::Tab(id) => {
            if album != id && (id == 0 || state.albums.get(id).is_some()) {
                state.album = Some(id);
                state.reload = true;
            }
        }
        Op::Share(id) => {
            if let Some(url) = state.albums.link(id) {
                crate::ui::forwarding::share_link(app, url);
            }
        }
        _ if !state.rights.edit => {}
        Op::New => {
            if state.albums.catalog.as_ref().is_some_and(|c| c.can_add) {
                state.albums.name = Some(Name {
                    id: 0,
                    text: String::new(),
                    focus: true,
                    error: false,
                });
            }
        }
        Op::Rename(id) => {
            if let Some(album) = state.albums.get(id) {
                state.albums.name = Some(Name {
                    id,
                    text: album.title.clone(),
                    focus: true,
                    error: false,
                });
            }
        }
        Op::Delete(id) => {
            if state.albums.get(id).is_some() {
                state.albums.delete = Some(id);
            }
        }
        Op::Items(id) => {
            if state.albums.get(id).is_none() {
                return;
            }
            let mut grid = State::new(state.session);
            grid.picking = true;
            state.albums.picker = Some(Box::new(Picker {
                id,
                grid,
                initial: HashSet::new(),
                error: None,
            }));
            super::super::send(app, panel, Request::Stories(0));
        }
        Op::Reorder => {
            state.albums.order = state.albums.catalog.as_ref().map(|c| c.albums.clone());
        }
        Op::ApplyOrder => {
            if let Some(order) = &state.albums.order {
                if state
                    .albums
                    .catalog
                    .as_ref()
                    .is_some_and(|c| c.albums == *order)
                {
                    state.albums.order = None;
                } else {
                    let order = order.iter().map(|a| a.id).collect();
                    save(app, panel, Edit::Reorder(order));
                }
            }
        }
        Op::Move(from, to) => {
            if album == 0 || from == to || from >= state.rows.len() || to >= state.rows.len() {
                return;
            }
            let mut order = state.rows.iter().map(|row| row.id).collect::<Vec<_>>();
            let item = order.remove(from);
            order.insert(to, item);
            save(app, panel, Edit::Arrange { id: album, order });
        }
    }
}

fn context(hit: &egui::Response, id: i32, app: &App, edit: bool, b: &Browser, event: &mut Event) {
    if id <= 0 || (!edit && b.link(id).is_none()) {
        return;
    }
    egui::Popup::context_menu(hit)
        .align(egui::RectAlign::RIGHT_START)
        .gap(5.)
        .style(history_menu::menu_style)
        .frame(history_menu::history_popup_frame())
        .show(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let reorder = crate::ui::assets::load_svg_mask(
                ui.ctx(),
                "album-reorder",
                include_bytes!(
                    "../../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/reorder.svg"
                ),
                (24. * ui.ctx().pixels_per_point()).round() as u32,
            );
            let add = load_adaptive_mask(
                ui.ctx(),
                "archive-save-menu",
                resource!("menu/stories_save"),
            );
            let share = load_adaptive_mask(ui.ctx(), "album-share", resource!("menu/share"));
            let mut rows = vec![];
            if b.order.is_some() {
                rows.push((
                    Op::ApplyOrder,
                    tr("lng_gift_collection_reorder_exit", "Применить порядок"),
                    Some(&reorder),
                ));
            } else {
                if edit {
                    rows.push((
                        Op::Items(id),
                        tr("lng_stories_album_add_button", "Добавить истории"),
                        Some(&add),
                    ));
                }
                if b.link(id).is_some() {
                    rows.push((
                        Op::Share(id),
                        tr("lng_stories_album_share", "Поделиться альбомом"),
                        Some(&share),
                    ));
                }
                if edit {
                    rows.push((
                        Op::Rename(id),
                        tr("lng_stories_album_edit", "Изменить название"),
                        app.assets.menu.get(&MenuIcon::Edit),
                    ));
                    rows.push((
                        Op::Reorder,
                        tr("lng_gift_collection_reorder", "Изменить порядок"),
                        Some(&reorder),
                    ));
                    rows.push((
                        Op::Delete(id),
                        tr("lng_stories_album_delete", "Удалить альбом"),
                        app.assets.menu.get(&MenuIcon::Delete),
                    ));
                }
            }
            let w = rows
                .iter()
                .map(|(_, label, _)| {
                    chats::pixel_text_width(
                        &ui.painter().layout_no_wrap(
                            (*label).into(),
                            FontId::proportional(13.),
                            color("windowFg"),
                        ),
                        ui.ctx().pixels_per_point(),
                    ) + 71.
                })
                .fold(161., f32::max);
            ui.set_width(w);
            for (op, label, icon) in rows {
                let ink = color(if matches!(op, Op::Delete(_)) {
                    "attentionButtonFg"
                } else {
                    "windowFg"
                });
                if chats::menu_row(ui, icon, label, ink).menu_click() {
                    *event = Event::Album(op);
                    ui.close();
                }
            }
        });
}

pub(super) fn tabs(ui: &mut egui::Ui, app: &App, state: &mut State, busy: bool, event: &mut Event) {
    let Some(catalog) = state.albums.catalog.as_ref() else {
        return;
    };
    let can_add = catalog.can_add && state.rights.edit;
    let albums = state.albums.order.as_ref().unwrap_or(&catalog.albums);
    if albums.is_empty() && !can_add {
        return;
    }
    let mut tabs = Vec::with_capacity(albums.len() + 2);
    if !albums.is_empty() {
        tabs.push((0, tr("lng_stories_album_all", "Все истории").to_owned()));
        tabs.extend(albums.iter().map(|row| (row.id, row.title.clone())));
    }
    if can_add {
        tabs.push((
            -1,
            format!("+{}", tr("lng_stories_album_add", "Добавить альбом")),
        ));
    }
    let mut total = 38.;
    let tabs = tabs
        .into_iter()
        .map(|(id, text)| {
            let g = ui.painter().layout_no_wrap(
                text,
                semibold(13.),
                color(if Some(id) == state.album {
                    "windowBoldFg"
                } else {
                    "windowSubTextFg"
                }),
            );
            let width = chats::pixel_text_width(&g, ui.ctx().pixels_per_point()) + 16.;
            total += width + 2.;
            (id, g, width)
        })
        .collect::<Vec<_>>();
    ui.add_space(5.);
    let (r, hover) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover());
    let p = ui.painter_at(r);
    let (mut x, excess) = state.albums.scroll.layout(ui, &hover, total);
    let mut hovered = None;
    let reordering = state.albums.order.is_some();
    for (id, g, w) in tabs {
        let rect = Rect::from_center_size(pos2(x + w / 2., r.center().y), vec2(w, 22.));
        x += w + 2.;
        if !r.intersects(rect) {
            continue;
        }
        let hit = ui
            .interact(
                rect.intersect(r),
                ui.scope_id().with(("story-tab", id)),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(if reordering {
                egui::CursorIcon::Grab
            } else {
                egui::CursorIcon::PointingHand
            });
        if rect.contains(ui.input(|i| i.pointer.hover_pos().unwrap_or_default())) && id > 0 {
            hovered = Some(id);
        }
        if Some(id) == state.album || hit.is_pointer_button_down_on() {
            p.rect_filled(rect, 11., color("windowBgRipple"));
        }
        p.galley(rect.center() - g.size() / 2., g, color("windowSubTextFg"));
        if busy {
            continue;
        }
        if hit.clicked() && !reordering {
            if id >= 0 && state.album != Some(id) {
                state.albums.scroll.reveal(ui, r, rect, excess);
            }
            *event = Event::Album(if id < 0 { Op::New } else { Op::Tab(id) });
        }
        if hit.drag_started_by(egui::PointerButton::Primary) && id > 0 && reordering {
            state.albums.tab_drag = Some(id);
        }
        if !reordering {
            state.albums.scroll.drag(&hit, excess);
        }
        context(&hit, id, app, state.rights.edit, &state.albums, event);
    }
    state.albums.scroll.fade(ui, r, excess);
    if let (Some(a), Some(b), Some(order)) =
        (state.albums.tab_drag, hovered, &mut state.albums.order)
        && a != b
        && let (Some(from), Some(to)) = (
            order.iter().position(|s| s.id == a),
            order.iter().position(|s| s.id == b),
        )
    {
        let item = order.remove(from);
        order.insert(to, item);
    }
    if !ui.input(|i| i.pointer.primary_down()) {
        state.albums.tab_drag = None;
    }
}
fn button(ui: &mut egui::Ui, rect: Rect, text: &str, add: bool) -> bool {
    let hit = ui
        .interact(rect, ui.scope_id().with("album-apply"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let ink = color("windowFgActive");
    ui.painter().rect_filled(
        rect,
        rect.height() / 2.,
        color(if hit.hovered() {
            "activeButtonBgOver"
        } else {
            "activeButtonBg"
        }),
    );
    let g = ui
        .painter()
        .layout_no_wrap(text.to_owned(), semibold(13.), ink);
    let mut pos = rect.center() - g.size() / 2.;
    if add {
        pos.x += 10.;
        let plus = load_adaptive_mask(ui.ctx(), "album-add", resource!("settings/plus"));
        crate::ui::assets::paint_icon(
            ui.painter(),
            &plus,
            Rect::from_center_size(pos2(pos.x - 11., rect.center().y), Vec2::splat(24.)),
            ink,
        );
    }
    ui.painter().galley(pos, g, ink);
    hit.clicked()
}
pub(super) fn empty(ui: &mut egui::Ui, id: i32, event: &mut Event) {
    let add = tr("lng_stories_album_add_button", "Добавить истории");
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 162.), Sense::hover());
    ui.painter().text(
        r.center_top() + vec2(0., 35.),
        Align2::CENTER_CENTER,
        tr("lng_stories_album_empty_title", "Организуйте свои истории"),
        semibold(16.),
        color("boxTitleFg"),
    );
    ui.painter().text(
        r.center_top() + vec2(0., 63.),
        Align2::CENTER_CENTER,
        tr(
            "lng_stories_album_empty_text",
            "Добавьте истории в этот альбом.",
        ),
        FontId::proportional(13.),
        color("windowSubTextFg"),
    );
    let w = ui
        .painter()
        .layout_no_wrap(add.into(), semibold(13.), color("windowFgActive"))
        .size()
        .x
        + 116.;
    if button(
        ui,
        Rect::from_center_size(
            r.center_top() + vec2(0., 117.),
            vec2(w.min(r.width() - 20.), 42.),
        ),
        add,
        true,
    ) {
        *event = Event::Album(Op::Items(id));
    }
}

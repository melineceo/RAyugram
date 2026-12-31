//! The status selector has the same pack search as the picture editor, but a
//! different recent list, animated cells, collectible gifts and a duration menu.
//! It never inserts text in the composer or sends a sticker.
use super::*;
use crate::{
    app::RAyugramApp as App,
    telegram::emoji_status::{Action, Catalog, Choice, ResultPage},
    ui::{SettingsPage, calls::join, peer_info, power, theme::semibold},
};
use egui::{Align2, FontId, Id, vec2};
use std::time::Instant;

mod grid;
pub(in crate::ui) use grid::{PeerGrid, background, peer_grid};
pub(in crate::ui) mod undo;
pub(super) use grid::{columns, size, tile};

#[derive(Default)]
pub(super) struct State {
    catalog: Catalog,
    loaded: Option<Instant>,
    error: Option<String>,
    loading: bool,
    saving: bool,
    undo: Option<undo::Undo>,
    picker: Option<Picker>,
    custom: Option<(Choice, i32)>,
}

struct Picker {
    anchor: Rect,
    menu: bool,
    focus: bool,
    hidden: bool,
    leave_since: Option<Instant>,
    search: EmojiSearch,
    tab: usize,
    context: Option<(Pos2, Choice)>,
}

impl State {
    pub(super) fn catalog_changed(&mut self) {
        if let Some(picker) = &mut self.picker {
            picker.search.avatar = None;
        }
    }
    pub(super) fn search_response(
        &mut self,
        query: &IconQuery,
        answer: &Result<IconSearch, String>,
    ) {
        if let Some(picker) = &mut self.picker
            && picker.search.requested.as_ref() == Some(query)
        {
            picker.search.receive(query, answer.clone());
        }
    }
}

pub(crate) fn receive(app: &mut App, result: ResultPage) {
    let state = &mut app.emoji_panel.status;
    let saved = matches!(&result,ResultPage::Saved(_));
    let current = match result {
        ResultPage::Catalog(result) => {
            state.loading = false;
            match result {
                Ok(catalog) => {
                    app.emoji_panel.media.register_status_groups(&catalog.groups);
                    state.catalog = catalog;
                    state.loaded = Some(Instant::now());
                    state.catalog_changed();
                }
                Err(error) => state.error = Some(error),
            }
            return;
        }
        ResultPage::Saved(result) => {
            state.saving = false;
            match result {
                Ok(now) => now,
                Err(e) => {
                    state.undo=None;
                    app.global_error = Some(e);
                    return;
                }
            }
        }
        ResultPage::Changed(now) => now,
    };
    state.undo=state.undo.and_then(|u|u.update(current,saved));
    state.loaded = None;
    if let Some(profile) = &mut app.profile {
        profile.emoji_status = current;
    } else {
        app.request_profile();
    }
}

fn command(app: &App, action: Action) {
    app.send(Command::EmojiStatus {
        account: app.account.id,
        generation: app.auth_generation,
        action,
    });
}

fn load(app: &mut App) {
    if app.emoji_panel.status.loading {
        return;
    }
    app.emoji_panel.status.loading = true;
    app.emoji_panel.status.error = None;
    let active = app.profile.as_ref().and_then(|profile| profile.emoji_status);
    command(app, Action::Load(active));
}

/// Called only for the user's premium icon or emoji status, never for verified accounts.
pub(in crate::ui) fn button(ui: &egui::Ui, app: &mut App, anchor: Rect, menu: bool) {
    if app.account.id == 0
        || app.ayu.streamer_mode
        || app.worker.is_none()
        || app.emoji_panel.status.saving
    {
        return;
    }
    let response = ui
        .interact(anchor, ui.scope_id().with("emoji-status"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if !response.clicked() {
        return;
    }
    let state = &mut app.emoji_panel.status;
    if let Some(previous) = state.picker.as_mut().filter(|p| p.menu == menu) {
        previous.hidden = !previous.hidden;
        previous.anchor = anchor;
        previous.focus = true;
        previous.context = None;
        previous.leave_since = None;
    } else {
        state.picker = Some(Picker {
            anchor,
            menu,
            focus: true,
            hidden: false,
            leave_since: None,
            search: Default::default(),
            tab: 0,
            context: None,
        });
    }
    if state.picker.as_ref().is_some_and(|p| !p.hidden) {
        if state.loaded.is_none_or(|t| t.elapsed().as_secs() >= 60) {
            load(app);
        }
        app.emoji_panel.request_catalog(true);
    }
    ui.ctx().request_repaint();
}

#[derive(Default)]
pub(in crate::ui) enum Selection {
    #[default]
    None,
    Set(Option<Choice>, Option<i32>),
    Menu(Pos2, Choice),
    Custom(Choice),
    Retry,
    Close,
}

pub(in crate::ui) fn period_menu(root: &egui::Ui, point: Pos2, choice: Choice) -> Selection {
    let id = Id::unique("status-period-menu");
    let rect = super::super::window::body_rect(root);
    let width = 214_f32.min(rect.width());
    let height = 181.;
    let anchor = egui::pos2(
        (point.x + 5.).min(rect.right() - width).max(rect.left()),
        if point.y + height > rect.bottom() {
            (point.y - height).max(rect.top())
        } else {
            point.y
        },
    );
    let mut result = Selection::None;
    let area = egui::Area::new(id)
        .order(egui::Order::Foreground)
        .movable(false)
        .fixed_pos(anchor)
        .default_size(vec2(width, height))
        .constrain_to(rect);
    let shown = egui::Modal::new(id)
        .area(area)
        .frame(crate::ui::chats::popup_frame().inner_margin(egui::Margin::symmetric(0, 8)))
        .backdrop_color(Color32::TRANSPARENT)
        .show(root.ctx(), |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let durations = [
                ("Установить статус на 1 час", 3600),
                ("Установить статус на 8 часов", 28800),
                ("Установить статус на 1 день", 86400),
                ("Установить статус на 1 нед.", 604800),
                ("Настроить", 0),
            ];
            for (label, time) in durations {
                let (row, hit) = ui.allocate_exact_size(vec2(width, 33.), Sense::click());
                if hit.hovered() || hit.has_focus() {
                    ui.painter()
                        .rect_filled(row, 0., palette_color("menuBgOver"));
                }
                ui.painter().text(
                    row.left_center() + vec2(17., 0.),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(13.),
                    palette_color("windowFg"),
                );
                if hit.clicked() {
                    result = if time == 0 {
                        Selection::Custom(choice)
                    } else {
                        Selection::Set(Some(choice), Some(time))
                    };
                }
            }
        });
    if shown.should_close() || shown.backdrop_response.secondary_clicked() {
        Selection::Close
    } else {
        result
    }
}

fn custom(root: &egui::Ui, choice: Choice, period: &mut i32) -> Selection {
    let mut result = Selection::None;
    let modal = join::dialog(root, "status-custom-period").show(root.ctx(), |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let (r, _) = ui.allocate_exact_size(vec2(320., 302.), Sense::hover());
        join::heading(ui, r, "Установить статус на…");
        let mut wheel = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(
            r.min + vec2(24., 49.),
            vec2(272., 200.),
        )));
        peer_info::duration_wheel(&mut wheel, period);
        let (save, cancel) = join::footer(ui, r, "Установить статус", true);
        if save || ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
        {
            result = Selection::Set(Some(choice), Some(*period));
        }
        if cancel {
            result = Selection::Close;
        }
    });
    if modal.should_close() {
        Selection::Close
    } else {
        result
    }
}

fn panel_rect(viewport: Rect, anchor: Rect) -> Rect {
    // TabbedPanel::moveTopRight / statusEmojiPan. 278 list + 36 footer + padding.
    let margin = 10.;
    let width = PANEL_WIDTH.min((viewport.width() - 2. * margin).max(1.));
    let h = (PANEL_MIN_HEIGHT + FOOTER_HEIGHT + 8.).min((viewport.height() - 2. * margin).max(1.));
    let x = (anchor.left() + anchor.width() * 3. - margin - width)
        .max(viewport.left() + margin)
        .min(viewport.right() - margin - width);
    let y = (anchor.bottom() + 1.)
        .min(viewport.bottom() - margin - h)
        .max(viewport.top() + margin);
    Rect::from_min_size(egui::pos2(x.round(), y.round()), vec2(width, h))
}

pub(in crate::ui) fn overlay(root: &egui::Ui, app: &mut App) {
    if (!app.show_menu && !app.show_settings) || app.ayu.streamer_mode {
        app.emoji_panel.status.picker = None;
        app.emoji_panel.status.custom = None;
    }
    if let Some((choice, mut period)) = app.emoji_panel.status.custom.take() {
        match custom(root, choice, &mut period) {
            Selection::Set(c, t) => commit(app, c, t),
            Selection::None => app.emoji_panel.status.custom = Some((choice, period)),
            _ => {}
        }
        return;
    }
    let Some(mut picker) = app.emoji_panel.status.picker.take() else {
        app.emoji_panel.media.status_picker_visible(false);
        return;
    };
    if (picker.menu && !app.show_menu)
        || (!picker.menu
            && (!app.show_settings
                || app.settings_page != SettingsPage::Main
                || app.settings_search_active))
    {
        app.emoji_panel.media.status_picker_visible(false);
        return;
    }
    if picker.hidden {
        app.emoji_panel.status.picker = Some(picker);
        app.emoji_panel.media.status_picker_visible(false);
        return;
    }
    let area = panel_rect(super::super::window::body_rect(root), picker.anchor);
    let id = Id::unique(("status-selector", app.account.id));
    let mut selection = Selection::None;
    let on_menu = picker.context.is_some();
    // TabbedPanel::leaveEventHook. The time menu is a different layer, so
    // moving the cursor to its last item must not dismiss the selector.
    let (focused, pointer) = root.input(|i| (i.focused, i.pointer.hover_pos()));
    let inside = pointer.is_some_and(|p| area.expand(10.).contains(p) || picker.anchor.contains(p));
    let auto_hide = if on_menu || inside {
        picker.leave_since = None;
        false
    } else {
        let since = *picker.leave_since.get_or_insert_with(Instant::now);
        let delay = std::time::Duration::from_millis(300).saturating_sub(since.elapsed());
        if !delay.is_zero() {
            root.ctx().request_repaint_after(delay);
        }
        delay.is_zero()
    };
    if !on_menu {
        // The status search in TabbedSelector owns Escape and keeps its
        // query. The separate period menu and custom time dialog use Escape.
        root.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    }
    app.emoji_panel.media.status_picker_visible(true);
    let shown = egui::Modal::new(id)
        .area(
            egui::Area::new(id)
                .order(egui::Order::Foreground)
                .fixed_pos(area.min)
                .default_size(area.size())
                .movable(false),
        )
        .backdrop_color(Color32::TRANSPARENT)
        .frame(
            egui::Frame::new()
                .corner_radius(PANEL_RADIUS)
                .fill(palette_color("windowBg")),
        )
        .show(root.ctx(), |ui| {
            ui.set_min_size(area.size());
            ui.shrink_clip_rect(area);
            grid::show(ui, &mut app.emoji_panel, &mut picker, area, &mut selection);
        });
    if on_menu {
        if let Some((at, item)) = picker.context {
            selection = period_menu(root, at, item);
            if matches!(selection, Selection::Close) {
                picker.context = None;
                selection = Selection::None;
            }
        }
    } else if auto_hide || !focused || shown.should_close() || shown.backdrop_response.secondary_clicked() {
        selection = Selection::Close;
    }
    match selection {
        Selection::Set(c, t) => commit(app, c, t),
        Selection::Close => {
            picker.hidden = true;
            picker.context = None;
            app.emoji_panel.status.picker = Some(picker);
        }
        Selection::Custom(c) if !app.account.premium => commit(app, Some(c), None),
        Selection::Custom(c) => app.emoji_panel.status.custom = Some((c, 900)),
        _ => {
            if let Selection::Menu(at, c) = selection {
                picker.context = Some((at, c));
            }
            if matches!(selection, Selection::Retry) {
                load(app);
            }
            app.emoji_panel.status.picker = Some(picker);
            return;
        }
    }
    app.emoji_panel.media.status_picker_visible(false);
    root.ctx().request_repaint();
}

pub(in crate::ui) fn from_menu(app:&mut App,choice:Option<Choice>){
    if app.emoji_panel.status.saving || !app.account.premium || app.account.id<=0 || app.worker.is_none(){return;}
    let undo=app.profile.as_ref().map(|p|undo::Undo::begin(p.emoji_status,choice));
    commit(app,choice,None);
    app.emoji_panel.status.undo=undo;
}

pub(super) fn commit(app: &mut App, choice: Option<Choice>, period: Option<i32>) {
    if app.emoji_panel.status.saving || app.account.id == 0 || app.worker.is_none() {
        return;
    }
    if choice.is_some() && !app.account.premium {
        app.show_menu = false;
        app.open_settings(SettingsPage::Premium);
        app.store_settings.emoji_status_preview();
        return;
    }
    let until = period.map(|seconds| {
        (chrono::Utc::now().timestamp() + i64::from(seconds)).min(i64::from(i32::MAX)) as i32
    });
    app.emoji_panel.status.undo=None;
    app.emoji_panel.status.saving = true;
    command(app, Action::Set { choice, until });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aligns_status_below_icon_and_clamps_at_drawer_edge() {
        let viewport = Rect::from_min_max(egui::pos2(1., 25.), egui::pos2(1251., 671.));
        let anchor = |x, y| Rect::from_center_size(egui::pos2(x, y), Vec2::splat(20.));
        let main = panel_rect(viewport, anchor(697., 129.));
        assert_eq!(main.min, egui::pos2(392., 140.));
        assert_eq!(main.size(), vec2(345., 322.));
        assert_eq!(panel_rect(viewport, anchor(157., 118.)).left(), 11.);
        let small = Rect::from_min_size(Pos2::ZERO, vec2(324., 253.));
        assert!(small.contains_rect(panel_rect(small, anchor(303., 230.))));
    }
}

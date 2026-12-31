//! Archive in the channel's info layer. Keep cover traffic separate from
//! page and action requests so that scrolling cannot swallow their replies.
use super::Panel;
use crate::{
    app::RAyugramApp as App,
    telegram::{
        Command,
        channel_settings::{
            Page, Request,
            archive::{Action, Batch, Changed, Rights, Story, Update},
        },
        channel_tools::{Page as ToolPage, Request as ToolRequest},
        settings_security::labels::{counted, tr},
    },
    ui::{
        ayu_settings,
        channel_tools::resource,
        history_menu, message_report, scroll,
        theme::{color, semibold},
    },
};
use eframe::egui::{self, Align2, FontId, Rect, Sense, Vec2, pos2, vec2};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};
mod albums;
mod grid;
mod menu;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct State {
    session: (i64, u64),
    /// None for the history menu, Some(false) for the profile layer, Some(true) for its side panel.
    pub(super) profile: Option<bool>,
    pub(super) own: bool,
    pub(super) inline: bool,
    pub(super) album: Option<i32>,
    albums: albums::Browser,
    picking: bool,
    rows: Vec<Story>,
    next: Option<i32>,
    top: Option<Vec<i32>>,
    rights: Rights,
    selected: HashSet<i32>,
    drag: Option<grid::Drag>,
    covers: HashMap<i32, egui::TextureHandle>,
    loading: HashMap<u64, i32>,
    failed: HashMap<i32, Instant>,
    confirm: Option<Update>,
    pub(super) report: Option<message_report::Report>,
    pub(super) changing: bool,
    pub(super) reload: bool,
}

impl State {
    pub(super) fn new(session: (i64, u64)) -> Self {
        Self {
            session,
            ..Default::default()
        }
    }
    pub(super) fn append(&mut self, batch: &Batch) {
        let mut known: HashSet<_> = self.rows.iter().map(|s| s.id).collect();
        self.rows
            .extend(batch.rows.iter().filter(|s| known.insert(s.id)).cloned());
        if let Some(top) = &batch.top {
            self.top = Some(top.clone());
        }
        self.sort();
        self.next = batch.next;
        self.rights = batch.rights;
    }
    fn sort(&mut self) {
        match self.album {
            None => self.rows.sort_unstable_by_key(|s| std::cmp::Reverse(s.id)),
            Some(0) => {
                let pins = self.top.as_deref().unwrap_or_default();
                self.rows.sort_unstable_by_key(|row| {
                    (
                        pins.iter()
                            .position(|&id| id == row.id)
                            .unwrap_or(usize::MAX),
                        std::cmp::Reverse(row.id),
                    )
                });
            }
            Some(_) => {} // Order is defined by the administrator.
        }
    }
    pub(super) fn page(&self, offset: i32) -> Request {
        match self.album {
            Some(album) => Request::Publications { album, offset },
            None => Request::Stories(offset),
        }
    }
    fn reset_page(&mut self) {
        self.clear_selection();
        self.rows.clear();
        self.top = None;
        self.next = None;
        self.reload = false;
        self.covers.clear();
        self.failed.clear();
        self.albums.drag = None;
    }
    pub(super) fn sync_count(&self,profile:&mut crate::ui::peer_info::State,peer:i64,change:&Update) {
        let deleted=if change.action==Action::Delete {-(change.ids.len() as i32)}else{0};
        let delta=self.rows.iter().filter(|r|change.ids.contains(&r.id)).map(|r|match change.action{
            Action::Delete=>-i32::from(r.profile),
            Action::Profile(value)=>i32::from(value)-i32::from(r.profile),
            Action::Top(_)=>0,
        }).sum();
        crate::ui::peer_info::sync_story_count(profile,peer,deleted,delta);
    }
    pub(super) fn apply(&mut self, change: &Changed) {
        let ids = &change.update.ids;
        match change.update.action {
            Action::Delete => {
                self.rows.retain(|row| !ids.contains(&row.id));
                // Keep request tokens until receive_cover consumes their replies.
                // It checks for a surviving row before publishing any texture.
                for id in ids {self.covers.remove(id);self.failed.remove(id);}
            },
            Action::Profile(profile) => {
                for row in &mut self.rows {
                    if ids.contains(&row.id) {
                        row.profile = profile;
                    }
                }
            }
            Action::Top(_) => self.top = change.top.clone(),
        }
        if matches!(
            change.update.action,
            Action::Delete | Action::Profile(false)
        ) && let Some(top) = &mut self.top
        {
            top.retain(|id| !ids.contains(id));
        }
        if self.album == Some(0) {
            self.rows.retain(|s| s.profile);
            self.sort();
        }
        self.changing = false;
        self.clear_selection();
    }
    fn clear_selection(&mut self) {
        self.selected.clear();
        self.drag = None;
    }
    fn toggle(&mut self, id: i32) {
        if !self.selected.remove(&id)
            && (self.picking || self.selected.len() < 100)
            && self.rows.iter().any(|row| row.id == id)
        {
            self.selected.insert(id);
        }
    }
    pub(super) fn receive_cover(
        &mut self,
        ctx: &egui::Context,
        token: u64,
        result: &Result<ToolPage, String>,
    ) -> bool {
        let Some(id) = self.loading.remove(&token) else {
            return self
                .albums
                .picker
                .as_mut()
                .is_some_and(|p| p.grid.receive_cover(ctx, token, result));
        };
        if self.rows.iter().any(|s| s.id == id) {
            if let Ok(ToolPage::Settings(Page::ArchiveCover(image))) = result {
                self.covers.insert(
                    id,
                    ctx.load_texture(
                        format!("channel-story-{token}"),
                        image.clone(),
                        egui::TextureOptions::LINEAR,
                    ),
                );
                self.failed.remove(&id);
            } else {
                self.failed.insert(id, Instant::now());
            }
        }
        true
    }
    fn preload(&mut self, app: &mut App, chat: i64, range: std::ops::Range<usize>) {
        let wanted = &self.rows[range];
        self.covers
            .retain(|id, _| wanted.iter().any(|s| s.id == *id));
        self.failed
            .retain(|_, when| when.elapsed() < Duration::from_secs(30));
        if app.worker.is_none() {
            return;
        }
        for row in wanted {
            if self.loading.len() >= 2 {
                break;
            }
            if self.covers.contains_key(&row.id)
                || self.loading.values().any(|n| *n == row.id)
                || self.failed.contains_key(&row.id)
            {
                continue;
            }
            let token = app.next_request_id();
            self.loading.insert(token, row.id);
            app.send(Command::ChannelTools {
                chat,
                token,
                request: ToolRequest::Settings(
                    Request::ArchiveCover(row.clone()),
                    super::compose_target(app, chat),
                ),
            });
        }
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
enum Event {
    #[default]
    None,
    Close,
    Back,
    Album(albums::Op),
    Retry,
    Open(i32),
    Select(i32),
    Clear,
    Forward(i32),
    Report(i32),
    Change(Option<i32>, Action),
}
fn submit(app: &mut App, panel: &mut Panel, update: Update) {
    let (account, generation) = panel.archive.session;
    if panel.pending.is_some() || (account, generation) != (app.account.id, app.auth_generation) {
        return;
    }
    super::send(
        app,
        panel,
        Request::ChangeStories {
            update,
            account,
            generation,
        },
    );
    panel.archive.changing = panel.pending.is_some();
}
fn dispatch(app: &mut App, panel: &mut Panel, event: Event) -> bool {
    let state = &mut panel.archive;
    if state.session != (app.account.id, app.auth_generation) {
        return false;
    }
    match event {
        Event::None => {}
        Event::Close => {
            match state.profile {
                Some(true) => app.profile_side.toggle = true,
                Some(false) => app.peer_info = Default::default(),
                None => {}
            }
            return false;
        }
        Event::Back => return false,
        Event::Album(op) => albums::perform(app, panel, op),
        Event::Retry => {
            let next = state.next.unwrap_or(0);
            let request = state.page(next);
            super::send(app, panel, request);
        }
        Event::Open(id) if state.selected.is_empty() => {
            let dates=state.rows.iter().map(|s|(s.id,s.date)).collect::<Vec<_>>();
            let pins=state.rows.iter().take_while(|s| state.top.as_ref().is_some_and(|top|top.contains(&s.id))).count();
            crate::ui::stories::open_grouped_archive(app,panel.chat,id,dates,pins,&state.covers);
        }
        Event::Open(id) | Event::Select(id) => state.toggle(id),
        Event::Clear => state.clear_selection(),
        Event::Forward(id) => {
            if state.selected.is_empty()
                && let Some(story) = state
                    .rows
                    .iter()
                    .find(|r| r.id == id)
                    .and_then(|s| s.share(crate::telegram::clock::server_time()))
            {
                crate::ui::forwarding::share_story(app,panel.chat,story,false);
            }
        }
        Event::Report(id) => {
            if !state.own && state.rows.iter().any(|r| r.id == id) {
                state.report = message_report::Report::story(app, panel.chat, id);
            }
        }
        Event::Change(one, action) if panel.pending.is_none() => {
            let target = menu::Target::new(state, one);
            if target.actions().contains(&action) {
                let update = Update {
                    ids: target.ids,
                    action,
                };
                if matches!(action, Action::Top(_)) {
                    submit(app, panel, update);
                } else {
                    state.confirm = Some(update);
                }
            }
        }
        Event::Change(..) => {}
    }
    true
}

fn content(
    ui: &mut egui::Ui,
    app: &App,
    state: &mut State,
    busy: bool,
    error: Option<&str>,
    event: &mut Event,
) -> std::ops::Range<usize> {
    let width = ui.available_width();
    let mut visible = 0..0;
    if state.album.is_some() {
        albums::tabs(ui, app, state, busy, event);
    } else {
        about(ui, state.own);
    }
    if !state.rows.is_empty() {
        visible = grid::show(ui, app, state, busy, event);
    }
    if let Some(error) = error {
        ui.vertical_centered(|ui| {
            ui.add_space(10.);
            ui.label(egui::RichText::new(error).color(color("attentionButtonFg")));
            if ui.link("Повторить").clicked() {
                *event = Event::Retry;
            }
            ui.add_space(10.);
        });
    } else if state.rows.is_empty()
        && !busy
        && state.next.is_none()
        && state.album.is_some_and(|id| id > 0)
        && state.rights.edit
    {
        albums::empty(ui, state.album.unwrap(), event);
    } else if state.rows.is_empty() {
        let text = if busy || state.next.is_some() {
            tr("lng_contacts_loading", "Загрузка…")
        } else if state.own {
            tr("lng_stories_empty", "Здесь будут Ваши истории.")
        } else {
            tr(
                "lng_stories_empty_channel",
                "Здесь будут показаны истории канала.",
            )
        };
        let (r, _) = ui.allocate_exact_size(vec2(width, 75.), Sense::hover());
        ui.painter().text(
            r.center() - vec2(0., 4.),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(14.),
            color("windowSubTextFg"),
        );
    }
    visible
}

fn child_layer(root: &mut egui::Ui, app: &mut App, panel: &mut Panel, id: egui::Id) -> bool {
    let body = crate::ui::window::body_rect(root);
    let state = &mut panel.archive;
    if let Some(update) = state.confirm.clone() {
        match menu::confirm(root, body, id.with("confirm"), &update) {
            Some(true) => {
                state.confirm = None;
                submit(app, panel, update);
            }
            Some(false) => state.confirm = None,
            None => {}
        }
        return true;
    }
    if state.report.is_some() {
        message_report::panel(root, app, &mut state.report, body);
        return true;
    }
    if state.albums.modal() {
        albums::editor(root, app, panel, body, id);
        return true;
    }
    false
}

fn reload(app: &mut App, panel: &mut Panel) {
    if panel.archive.reload && panel.pending.is_none() {
        panel.archive.reset_page();
        let request = panel.archive.page(0);
        super::send(app, panel, request);
    }
}

fn drive(
    app: &mut App,
    panel: &mut Panel,
    event: Event,
    visible: std::ops::Range<usize>,
    more: bool,
) -> bool {
    panel.archive.preload(app, panel.chat, visible);
    if !dispatch(app, panel, event) {
        return false;
    }
    if more
        && event == Event::None
        && panel.error.is_none()
        && panel.pending.is_none()
        && let Some(offset) = panel.archive.next
    {
        let request = panel.archive.page(offset);
        super::send(app, panel, request);
    }
    true
}

pub(super) fn inline(ui: &mut egui::Ui, app: &mut App, panel: &mut Panel) -> bool {
    if panel.archive.session != (app.account.id, app.auth_generation) {
        return false;
    }
    reload(app, panel);
    let mut event = Event::None;
    let visible = content(
        ui,
        app,
        &mut panel.archive,
        panel.pending.is_some(),
        panel.error.as_deref(),
        &mut event,
    );
    let more = ui.cursor().min.y <= ui.clip_rect().bottom() + ui.clip_rect().height();
    drive(app, panel, event, visible, more)
}

pub(super) fn inline_child(root: &mut egui::Ui, app: &mut App, panel: &mut Panel) -> bool {
    let id = egui::Id::unique(("profile-stories-dialog", panel.archive.session, panel.chat));
    child_layer(root, app, panel, id)
}

pub(super) fn show(root: &mut egui::Ui, app: &mut App, panel: &mut Panel) -> bool {
    if panel.archive.session != (app.account.id, app.auth_generation)
        || app.ayu.disable_stories
        || app.ayu.streamer_mode
    {
        return false;
    }
    if crate::ui::stories::is_open(app) || app.forwarding.selecting() {
        return true;
    }
    reload(app, panel);
    let side = panel.archive.profile == Some(true);
    let chat = panel.chat;
    let body = crate::ui::window::body_rect(root);
    let (width, margin) = ayu_settings::layer_size(body, 392.);
    let top = if margin > 0. { margin + 1. } else { 0. };
    let max = (body.height()
        - if panel.archive.profile.is_some() || panel.archive.own {
            top
        } else {
            2. * top
        })
    .max(145.);
    let (width, max) = if side {
        (root.available_width(), root.available_height().max(145.))
    } else {
        (width, max)
    };
    let id = egui::Id::unique(("channel-story-archive", panel.archive.session, chat));
    let mut event = Event::None;
    let mut visible = 0..0;
    let mut more = false;
    let child = panel.archive.confirm.is_some()
        || panel.archive.report.is_some()
        || panel.archive.albums.modal();
    let had_popup = egui::Popup::is_any_open(root.ctx());
    let busy = panel.pending.is_some();
    let state = &mut panel.archive;
    let mut draw = |ui: &mut egui::Ui| {
        ui.set_width(width);
        ui.set_max_height(max);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        menu::header(ui, state, busy, &mut event);
        let output = scroll::vertical(ui, id.with(("content", state.album)), false)
            .min_scrolled_height(52.)
            .max_height(max - 56.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                visible = content(ui, app, state, busy, panel.error.as_deref(), &mut event);
            });
        scroll::overlay(ui, &output, scroll::Kind::Dialogs);
        more = output.state.clamped_offset().y + 2. * output.inner_rect.height()
            >= output.content_size.y;
    };
    if side {
        draw(root);
        // With focus in the history, Escape belongs to the history.
        // Keep selection, menus and child layers ahead of that handler.
        if !state.selected.is_empty()
            && !child
            && !had_popup
            && root.is_enabled()
            && root.memory(|m| m.top_modal_layer().is_none())
            && root.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            event = Event::Clear;
        }
    } else {
        let modal = egui::Modal::new(id)
            .area(
                egui::Modal::default_area(id)
                    .constrain_to(body)
                    .default_size(vec2(width, max))
                    .anchor(Align2::CENTER_TOP, vec2(0., top)),
            )
            .frame(egui::Frame::new().fill(color("windowBg")).corner_radius(6.))
            .backdrop_color(color("layerBg"))
            .show(root.ctx(), draw);
        if !child && !had_popup && modal.should_close() {
            event = if modal.backdrop_response.clicked() {
                Event::Close
            } else {
                Event::Back
            };
        }
    }
    if child_layer(root, app, panel, id) {
        return true;
    }
    drive(app, panel, event, visible, more)
}

fn about(ui: &mut egui::Ui, own: bool) {
    let text = if own {
        tr(
            "lng_stories_archive_about",
            "Истории из архива будут видны только Вам, если Вы не опубликуете их в своём профиле.",
        )
    } else {
        tr(
            "lng_stories_channel_archive_about",
            "Истории из архива видны только администраторам, если не опубликовать их в профиле канала.",
        )
    };
    let width = ui.available_width();
    let mut job = egui::text::LayoutJob::simple(
        text.into(),
        FontId::proportional(13.),
        color("windowSubTextFg"),
        (width - 44.).max(1.),
    );
    job.halign = egui::Align::Center;
    job.sections[0].format.line_height = Some(18.);
    let lines = ui.painter().layout_job(job);
    let (r, _) = ui.allocate_exact_size(vec2(width, lines.size().y + 23.), Sense::hover());
    ui.painter().rect_filled(r, 0., color("boxDividerBg"));
    ui.painter().galley(
        pos2(r.center().x, r.top() + 12.),
        lines,
        color("windowSubTextFg"),
    );
}

pub(super) fn notice(update: &Update) -> Option<String> {
    menu::notice(update)
}

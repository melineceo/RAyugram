use std::time::{Duration, Instant};
use std::{collections::HashMap, sync::Arc};
mod caption;
mod compose;
mod layout;
mod menu;
mod navigation;
use navigation::begin;
pub(crate) use navigation::refresh_sources;
mod playback;
mod prompt;
mod save;
pub(in crate::ui) mod source_menu;
mod stealth;
pub(crate) use stealth::received as stealth_received;
pub(crate) use save::saved;
mod views;
mod visuals;
use layout::Layout;

use crate::{
    app::RAyugramApp,
    model::ARCHIVE_ROW_ID,
    telegram::{
        Command,
        stories::{Action, Content, StoryMedia, Target},
    },
};
use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Vec2};

#[cfg(windows)]
pub(super) mod video;

#[derive(Default)]
pub(crate) struct Viewer {
    pub expanded: bool,
    pub owner: isize,
    #[cfg(windows)]
    pub(in crate::ui) window: Option<super::media_view::window::State>,
    days: HashMap<i32, chrono::NaiveDate>,
    pinned: usize,
    queue: Vec<(i64, i32)>,
    sources: navigation::Sources,
    index: usize,
    token: u64,
    ask: bool,
    archive: bool,
    temporary_ghost: bool,
    stealth: stealth::State,
    content: Option<Content>,
    error: Option<String>,
    texture: Option<egui::TextureHandle>,
    elapsed: f32,
    last_tick: Option<Instant>,
    was_running: bool,
    pressed: bool,
    paused: bool,
    marked: bool,
    caption: caption::State,
    saving: save::State,
    audience: views::Audience,
    pub(in crate::ui) viewer_card: bool,
    actions: bool,
    pub(in crate::ui) report: Option<super::message_report::Report>,
    confirm_delete: bool,
    pending: Option<(i64, i32, Action)>,
    volume: playback::Volume,
    composer: compose::State,
    account_session: Option<(i64, u64)>,
    covers: HashMap<(i64, i32), Cover>,
    drafts: HashMap<(i64, i32), String>,
    writing: HashMap<(i64, i32), String>,
    liking: HashMap<(i64, i32), bool>,
    write_error: Option<((i64, i32), String)>,
    #[cfg(windows)]
    clip: Option<playback::Clip>,
}
enum Cover {
    Pending(u64),
    Image(Arc<egui::ColorImage>),
    Ready(egui::TextureHandle),
    Failed(Instant),
}

fn target(app: &mut RAyugramApp, (peer, id): (i64, i32)) -> Target {
    Target {
        account: app.account.id,
        generation: app.auth_generation,
        peer,
        id,
        token: app.next_request_id(),
    }
}

impl Viewer {
    pub(crate) fn matches(&self, target: Target) -> bool {
        self.account_session == Some((target.account, target.generation))
            && self.queue.get(self.index) == Some(&(target.peer, target.id))
    }
    fn day_range(&self) -> std::ops::Range<usize> {
        let count = self.queue.len();
        let index = self.index;
        if index < self.pinned {
            return 0..self.pinned.min(count);
        }
        let same =
            |i: usize| self.days.get(&self.queue[i].1) == self.days.get(&self.queue[index].1);
        let mut first = index;
        let mut end = index + 1;
        while first > self.pinned && same(first - 1) {
            first -= 1;
        }
        while end < count && same(end) {
            end += 1;
        }
        first..end
    }

    pub fn receive_cover(
        &mut self,
        peer: i64,
        id: i32,
        token: u64,
        result: Result<Arc<egui::ColorImage>, String>,
    ) {
        let key = (peer, id);
        if matches!(self.covers.get(&key),Some(Cover::Pending(t)) if *t==token) {
            self.covers.insert(
                key,
                match result {
                    Ok(i) => Cover::Image(i),
                    Err(_) => Cover::Failed(Instant::now()),
                },
            );
        }
    }
    pub fn write_result(
        &mut self,
        peer: i64,
        id: i32,
        like: Option<bool>,
        result: Result<(), String>,
    ) {
        let key = (peer, id);
        if let Some(value) = like {
            if self.liking.get(&key) != Some(&value) {
                return;
            }
            self.liking.remove(&key);
            if result.is_ok()
                && self.queue.get(self.index) == Some(&key)
                && let Some(c) = self.content.as_mut()
            {
                if c.liked != value {
                    let count = c.reactions.unwrap_or_default();
                    c.reactions = Some(if value {
                        count.saturating_add(1)
                    } else {
                        (count - 1).max(0)
                    });
                }
                c.liked = value;
            }
        } else {
            let Some(sent) = self.writing.remove(&key) else {
                return;
            };
            if result.is_ok() {
                self.composer.sent(key);
            }
            if result.is_ok() && self.drafts.get(&key) == Some(&sent) {
                self.drafts.remove(&key);
            }
        }
        self.write_error = result.err().map(|e| (key, e));
    }
    pub fn replied(&mut self, peer: i64, id: i32, result: Result<(), String>) {
        self.write_result(peer, id, None, result);
    }
    pub fn liked(&mut self, peer: i64, id: i32, value: bool, result: Result<(), String>) {
        self.write_result(peer, id, Some(value), result);
    }
    pub fn receive(&mut self, token: u64, result: Result<Content, String>) {
        if token != self.token || self.queue.is_empty() {
            return;
        }
        match result {
            Ok(content) => self.content = Some(content),
            Err(error) => self.error = Some(error),
        }
    }

    fn clear_media(&mut self) {
        #[cfg(windows)]
        {
            self.clip = None;
            self.volume = Default::default();
        }
        self.composer.leave();
        self.texture = None;
        self.content = None;
        self.error = None;
        self.elapsed = 0.0;
        self.last_tick = None;
        self.was_running = false;
        self.pressed = false;
        self.paused = false;
        self.marked = false;
        self.actions = false;
        self.report = None;
        self.caption = Default::default();
        self.saving.notice = None;
        self.audience = Default::default();
        self.viewer_card = false;
        self.confirm_delete = false;
        self.token = self.token.wrapping_add(1);
    }
}

pub(crate) fn close(app: &mut RAyugramApp) {
    if app.story_view.viewer_card {
        super::peer_info::end_story_card(app);
    }
    if app.forwarding.story_viewer() {
        app.forwarding.close_picker();
    }
    app.story_view.stealth.cancel();
    let active = !app.story_view.queue.is_empty();
    app.story_view.clear_media();
    #[cfg(windows)]
    {
        app.story_view.window = None;
    }
    app.story_view.owner = 0;
    app.story_view.days.clear();
    app.story_view.pinned = 0;
    app.story_view.queue.clear();
    app.story_view.sources = Default::default();
    app.story_view.covers.clear();
    app.story_view.ask = false;
    app.story_view.archive = false;
    if active {
        app.send(Command::CloseStory);
    }
    if std::mem::take(&mut app.story_view.temporary_ghost)
        && app.story_view.account_session == Some((app.account.id, app.auth_generation))
    {
        app.set_ghost_mode(false);
    }
}
pub(crate) fn is_open(app: &RAyugramApp) -> bool {
    !app.story_view.queue.is_empty() || app.story_view.stealth.visible()
}
pub(crate) fn showing_media(app: &RAyugramApp) -> bool {
    !app.story_view.queue.is_empty() && !app.story_view.ask
}

pub(super) fn recent_covers(ui: &egui::Ui, app: &mut RAyugramApp, rect: egui::Rect, ids: &[i32]) {
    if !ui.is_rect_visible(rect) || showing_media(app) {
        return;
    }
    let mut center = rect.right_center() - egui::vec2(32., 0.);
    for &id in ids.iter().rev().take(3) {
        let key = (app.account.id, id);
        visuals::ensure_cover(ui, app, key);
        if let Some(Cover::Ready(texture)) = app.story_view.covers.get(&key) {
            let photo = egui::Rect::from_center_size(center, egui::Vec2::splat(20.));
            ui.painter()
                .circle_filled(center, 11., crate::ui::theme::color("windowBg"));
            crate::ui::chats::paint_rounded_texture(
                ui.painter(),
                texture,
                photo,
                egui::CornerRadius::same(10),
            );
        }
        center.x -= 16.;
    }
}

pub(crate) fn open(app: &mut RAyugramApp, id: i64) {
    begin(app, id, id == ARCHIVE_ROW_ID);
}

pub(crate) fn open_from_strip(app: &mut RAyugramApp, id: i64) {
    begin(app, id, true);
}

pub(super) fn open_archive(app: &mut RAyugramApp, peer: i64, id: i32, ids: Vec<i32>) {
    open_grouped_archive(
        app,
        peer,
        id,
        ids.into_iter().map(|id| (id, 0)).collect(),
        0,
        &HashMap::new(),
    );
}

pub(super) fn open_grouped_archive(
    app: &mut RAyugramApp,
    peer: i64,
    id: i32,
    dates: Vec<(i32, i32)>,
    pinned: usize,
    covers: &HashMap<i32, egui::TextureHandle>,
) {
    if app.ayu.disable_stories || app.ayu.streamer_mode {
        return;
    }
    let Some(index) = dates.iter().position(|(story, _)| *story == id) else {
        return;
    };
    let queue = dates.iter().map(|(id, _)| (peer, *id)).collect();
    start(app, queue, index, true);
    app.story_view.pinned = pinned.min(dates.len());
    app.story_view.days = dates
        .into_iter()
        .filter(|(_, date)| *date > 0)
        .filter_map(|(id, date)| {
            crate::telegram::clock::local_time(i64::from(date)).map(|v| (id, v.date_naive()))
        })
        .collect();
    if let Some(texture) = covers.get(&id) {
        app.story_view
            .covers
            .insert((peer, id), Cover::Ready(texture.clone()));
    }
}

fn start(app: &mut RAyugramApp, queue: Vec<(i64, i32)>, index: usize, archive: bool) {
    if is_open(app) {
        close(app);
    }
    let session = (app.account.id, app.auth_generation);
    if app.story_view.account_session != Some(session) {
        app.story_view.drafts.clear();
        app.story_view.writing.clear();
        app.story_view.liking.clear();
        app.story_view.write_error = None;
        app.story_view.composer = Default::default();
        app.story_view.saving = Default::default();
        app.story_view.account_session = Some(session);
    }
    let ghost = app.ayu.ghost_profile(app.account.id as u64);
    let ask = ghost.suggest_ghost_mode_before_viewing_story()
        && ghost.send_read_stories()
        && !ghost.send_read_stories_locked()
        && !ghost.is_ghost_mode_active();
    app.story_view.queue = queue;
    app.story_view.archive = archive;
    app.story_view.index = index;
    app.story_view.ask = ask;
    if !ask {
        load(app);
    }
}

fn load(app: &mut RAyugramApp) {
    request_media(app, true);
}

fn request_media(app: &mut RAyugramApp, stream: bool) {
    if app.forwarding.story_viewer() {
        app.forwarding.close_picker();
    }
    let key = app.story_view.queue[app.story_view.index];
    let target = target(app, key);
    let view = &mut app.story_view;
    view.clear_media();
    view.token = target.token;
    let archive = view.archive;
    if !archive {
        view.sources.remember(key);
    }
    app.send(Command::ViewStory {
        target,
        archive,
        stream,
    });
}

fn move_by(app: &mut RAyugramApp, delta: isize) {
    let view = &mut app.story_view;
    let next = view.index.checked_add_signed(delta);
    if let Some(next) = next.filter(|i| *i < view.queue.len()) {
        let (peer, _) = view.queue[next];
        view.index = if peer != view.queue[view.index].0 {
            app.stories
                .iter()
                .find(|entry| entry.chat_id == peer)
                .and_then(|entry| view.sources.landing(&view.queue, entry))
                .unwrap_or(next)
        } else {
            next
        };
        load(app);
    } else if delta > 0 {
        close(app);
    } else {
        load(app);
    }
}

fn mark(app: &mut RAyugramApp) {
    let view = &mut app.story_view;
    if view.marked || view.content.is_none() || view.error.is_some() {
        return;
    }
    let (peer, id) = view.queue[view.index];
    view.marked = true;
    if !view.archive
        && peer != app.account.id
        && app.stories.iter().any(|s| s.chat_id == peer && s.unread(id))
        && app
            .ayu
            .ghost_profile(app.account.id as u64)
            .send_read_stories()
    {
        if app.story_view.stealth.expired(app) {
            return;
        }
        app.send(Command::ReadStory {
            stealth_until: app.story_view.stealth.read_deadline(app),
            account: app.account.id,
            generation: app.auth_generation,
            peer,
            max_id: id,
        });
    }
}

pub(crate) fn show(ui: &mut egui::Ui, app: &mut RAyugramApp) -> bool {
    if !is_open(app) {
        return false;
    }
    if app.ayu.disable_stories || app.ayu.streamer_mode || app.story_view.stealth.expired(app) {
        close(app);
        return false;
    }
    if !app.story_view.viewer_card
        && app.story_view.report.is_none()
        && !app.forwarding.story_viewer()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        if app.story_view.audience.open {
            app.story_view.audience.open = false;
        } else if app.story_view.actions || app.story_view.confirm_delete {
            app.story_view.close_menu(ui);
            app.story_view.confirm_delete = false;
        } else if app.story_view.composer.escape(ui.ctx()) {
        } else if app.story_view.caption.full {
            app.story_view.caption.full = false;
        } else {
            close(app);
            return true;
        }
    }
    let rect = ui.available_rect_before_wrap();
    if app.story_view.stealth.visible() {
        stealth::show(ui, app);
        return true;
    }
    if app.story_view.ask {
        prompt::ghost(ui, app);
        return true;
    }
    ui.painter()
        .rect_filled(rect, 0., super::theme::color("mediaviewBg"));
    let (peer, id) = app.story_view.queue[app.story_view.index];
    let source = app.stories.iter().find(|entry| entry.chat_id == peer);
    let (title, ids, current) = if app.story_view.archive {
        let v = &app.story_view;
        let who = if peer == app.account.id {
            "Моя история".to_string()
        } else {
            source
                .map(|s| s.title.clone())
                .or_else(|| {
                    app.chats
                        .iter()
                        .chain(&app.archived_chats)
                        .find(|c| c.id == peer)
                        .map(|c| c.title.clone())
                })
                .unwrap_or_default()
        };
        let group = v.day_range();
        (
            format!("{} · {}/{}", who, v.index + 1, v.queue.len()),
            v.queue[group.clone()]
                .iter()
                .map(|k| k.1)
                .collect::<Vec<_>>(),
            v.index - group.start,
        )
    } else {
        let Some(source) = source else {
            move_by(app, 1);
            ui.ctx().request_repaint();
            return true;
        };
        let ids = source.story_ids();
        let Some(index) = ids.iter().position(|&s| s == id) else {
            move_by(app, 1);
            ui.ctx().request_repaint();
            return true;
        };
        (
            if source.is_self {
                "Моя история".into()
            } else {
                source.title.clone()
            },
            ids,
            index,
        )
    };
    let geometry = Layout::new(rect);
    let card = geometry.card;
    // Outside clicks close only a full-screen overlay. In a normal window
    // the same surface is used for dragging between monitors.
    let backdrop = ui.interact(rect, ui.scope_id().with("story-backdrop"), Sense::click());
    let mut jump = visuals::siblings(ui, app, geometry);
    if !matches!(
        app.story_view.content.as_ref().map(|c| &c.media),
        Some(StoryMedia::Photo(_))
    ) {
        visuals::ensure_cover(ui, app, (peer, id));
    }
    let composing = compose::show(ui, app, geometry.field, (peer, id));
    let header_avatar =
        Rect::from_min_size(geometry.header.min + egui::vec2(12., 4.), Vec2::splat(28.));
    let can_view_stats = super::channel_tools::statistics::can_view_story(app, peer);
    let view = &mut app.story_view;
    let mut delta = 0;
    let mut dismiss = false;
    let mut retry = false;
    let dialog = view.actions
        || view.audience.open
        || view.viewer_card
        || view.report.is_some()
        || view.confirm_delete
        || view.composer.modal();
    let overlay = dialog || view.caption.full;
    let click_area = Rect::from_min_max(
        egui::pos2(card.left(), geometry.header.bottom().max(card.top())),
        card.max,
    );
    let interact = ui.interact(
        click_area,
        ui.scope_id().with("story-navigation"),
        if view.error.is_some() { Sense::hover() } else { Sense::click_and_drag() },
    );
    // Desktop pauses while the story is held. Only the side controls move
    // between stories. A click on the picture is not a next/previous command.
    let held =
        view.error.is_none() && interact.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()) && !overlay;
    if held {
        view.pressed = true;
    } else if std::mem::take(&mut view.pressed) {
        if view.error.is_none() {
            view.paused = false;
        }
    }
    let paused = view.paused
        || overlay
        || composing
        || view.pending.is_some()
        || held
        || !ui.input(|i| i.viewport().focused.unwrap_or(true));
    let progress = view.playback(ui, paused, app.settings.media_playback, card);
    // A failed streaming source may still be viewable as a complete local
    // file. Retry once, retaining the user's pause. This never writes a
    // Downloads entry or opens the save dialog.
    if view.error.is_some()
        && !overlay
        && !composing
        && view.pending.is_none()
        && matches!(view.content.as_ref().map(|v| &v.media), Some(StoryMedia::Video(s)) if s.is_stream())
    {
        let was_paused = view.paused;
        let marked = view.marked;
        request_media(app, false);
        app.story_view.paused = was_paused;
        app.story_view.marked = marked;
        ui.ctx().request_repaint();
        return true;
    }
    let caption_link = caption::show(
        ui,
        geometry,
        view.token,
        &mut view.caption,
        view.content.as_ref().map(|c| &c.caption),
        &app.emoji_panel.media,
        !dialog,
        composing,
    );
    if let Some(error) = &view.error {
        retry = retry_panel(ui, card, error, !overlay);
    }
    let usable = (card.width() - 16.).max(1.);
    let gap = 4_f32.min(usable / (2. * ids.len() as f32));
    let width = (usable - gap * (ids.len() - 1) as f32) / ids.len() as f32;
    for i in 0..ids.len() {
        let start = geometry.slider.min + egui::vec2(8. + (width + gap) * i as f32, 7.);
        let track = Rect::from_min_size(start, egui::vec2(width, 2.));
        ui.painter()
            .rect_filled(track, 1., Color32::from_white_alpha(96));
        let fraction = if i < current {
            1.
        } else if i == current {
            progress
        } else {
            0.
        };
        if fraction > 0. {
            ui.painter().rect_filled(
                Rect::from_min_size(start, egui::vec2(width * fraction, 2.)),
                1.,
                Color32::WHITE,
            );
        }
    }
    let header = geometry.header;
    let title_pos = header.min + egui::vec2(50., 0.);
    let mut job = egui::text::LayoutJob::simple_singleline(
        title.clone(),
        super::theme::semibold(13.),
        Color32::WHITE,
    );
    let video = view
        .content
        .as_ref()
        .is_some_and(|c| matches!(c.media, StoryMedia::Video(_)));
    job.wrap.max_width = (header.width() - if video { 150. } else { 62. }).max(22.);
    job.wrap.max_rows = 1;
    let galley = ui.painter().layout_job(job);
    let right = header.right() - if video { 94. } else { 12. };
    let hot = Rect::from_min_max(
        header.min,
        Pos2::new(right.max(header.left() + 1.), header.bottom()),
    );
    let open_author = ui
        .interact(hot, ui.scope_id().with("story-header"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
        && !overlay;
    let label_painter = ui.painter().with_clip_rect(hot);
    label_painter.galley(title_pos, galley, Color32::WHITE);
    if let Some(content) = &view.content {
        let mut label = visuals::relative_date(content.date, chrono::Utc::now().timestamp());
        if content.edited {
            label.push_str(" · ");
            label.push_str(crate::telegram::settings_security::labels::tr(
                "lng_edited",
                "изменено",
            ));
        }
        let mut job = egui::text::LayoutJob::simple_singleline(
            label,
            egui::FontId::proportional(13.),
            Color32::from_white_alpha(204),
        );
        job.wrap.max_rows = 1;
        job.wrap.max_width = (right - title_pos.x).max(1.);
        label_painter.galley(
            title_pos + egui::vec2(0., 17.),
            label_painter.layout_job(job),
            Color32::WHITE,
        );
    }
    use visuals::{Symbol, control};
    let play_pos = egui::pos2(header.right() - 74., header.top() + 20.);
    if video
        && control(
            ui,
            play_pos,
            Vec2::splat(40.),
            if view.paused || held {
                Symbol::Play
            } else {
                Symbol::Pause
            },
            if view.paused || held {
                "Продолжить"
            } else {
                "Пауза"
            },
        )
        && !overlay
        || (!held && !composing && !overlay && ui.input(|i| i.key_pressed(egui::Key::Space)))
    {
        view.paused = !view.paused;
    }
    let sound = view.has_audio();
    if video
        && view.volume.show(
            ui,
            egui::pos2(header.right() - 30., play_pos.y),
            sound,
            &mut app.settings.media_playback,
            overlay,
        )
    {
        app.settings_save_after = Some(Instant::now() + Duration::from_millis(500));
    }
    if view.owner == 0
        && control(
            ui,
            rect.right_top() + egui::vec2(-22., 16.),
            egui::vec2(44., 32.),
            Symbol::Close,
            "Закрыть",
        )
    {
        dismiss = true;
    }
    for (step, x, icon, key) in [
        (
            -1,
            card.left() - 32.,
            Symbol::Previous,
            egui::Key::ArrowLeft,
        ),
        (1, card.right() + 32., Symbol::Next, egui::Key::ArrowRight),
    ] {
        let exists = if step < 0 {
            view.index > 0
        } else {
            view.index + 1 < view.queue.len()
        };
        if exists
            && x >= rect.left() + 12.
            && x <= rect.right() - 12.
            && control(
                ui,
                egui::pos2(x, rect.center().y),
                egui::vec2(64., (rect.height() - 94.).max(30.)),
                icon,
                if step < 0 {
                    "Предыдущая история"
                } else {
                    "Следующая история"
                },
            )
        {
            delta = step;
        }
        if !composing && !overlay && ui.input(|i| i.key_pressed(key)) {
            delta = step;
        }
    }
    let mut action = None;
    let mut download = false;
    let mut report = false;
    let mut stats = None;
    let own = peer == app.account.id;
    if view.confirm_delete {
        if let Some(confirm) = menu::confirm_delete(ui) {
            view.confirm_delete = false;
            if confirm && view.content.as_ref().is_some_and(|c| own || c.can_delete) {
                action = Some(Action::Delete);
            }
        }
    } else if !view.viewer_card
        && !view.audience.open
        && let Some(item) = view.menu(ui, rect, geometry, own, can_view_stats, composing)
    {
        use menu::Item;
        match item {
            Item::Copy(_) => {
                if let Some(frame) = view.copy_image() {
                    ui.ctx().copy_image(frame.clone());
                }
            }
            Item::Profile(value) => action = Some(Action::InProfile(value)),
            Item::Share => view.composer.forward = true,
            Item::Save => download = true,
            Item::Delete => view.confirm_delete = true,
            Item::Report => report = true,
            Item::Stats => {
                stats = view
                    .content
                    .as_ref()
                    .map(|c| (c.date, c.caption.text.clone()))
            }
        }
    }
    if !overlay
        && !view.actions
        && backdrop.clicked()
        && ui.input(|i| i.viewport().fullscreen.unwrap_or(false))
        && backdrop.interact_pointer_pos().is_some_and(|p| {
            p.y > rect.top() + 32. && (p.x < card.left() - 64. || p.x > card.right() + 64.)
        })
    {
        dismiss = true;
    }
    if overlay
        || view.caption.full
        || caption_link.is_some()
        || view.actions
        || view.confirm_delete
        || view.composer.forward
        || report
        || stats.is_some()
    {
        delta = 0;
        jump = None;
    }
    let viewed = view.elapsed > 0.2 && view.error.is_none();
    if progress >= 1.
        && !view.caption.full
        && caption_link.is_none()
        && delta == 0
        && !paused
        && !view.actions
        && !view.confirm_delete
        && !view.composer.forward
        && !report
        && stats.is_none()
    {
        delta = 1;
    }
    if let Some(action) = action {
        view.pending = Some((peer, id, action));
        app.send(Command::ManageStory {
            account: app.account.id,
            generation: app.auth_generation,
            peer,
            story: id,
            action,
        });
    }
    if open_author {
        super::peer_info::open_story_card(app, peer);
        return true;
    }
    if let Some(link) = caption_link {
        if link.open(app) || app.extras.confirm_url.is_some() {
            close(app);
        }
        return true;
    }
    if let Some((date, title)) = stats {
        close(app);
        super::channel_tools::statistics::open_story(app, peer, id, date, title);
        return true;
    }
    if report {
        app.story_view.report = super::message_report::Report::story(app, peer, id);
    }
    if let Some(current) = app.story_view.report.take() {
        let mut holder = Some(current);
        super::message_report::panel(ui, app, &mut holder, rect);
        app.story_view.report = holder;
    }
    if download {
        save::begin(app, (peer, id), true);
    }
    super::media_view::saved::Notice::show(ui, rect, &mut app.story_view.saving.notice);
    // Qt's popup takes the entire click, including a press outside the menu.
    if app.story_view.actions || app.story_view.audience.open {
        super::media_view::menu::shield(ui, rect);
    }
    let avatar_name = if peer == app.account.id {
        &app.account.name
    } else {
        title.split_once(" · ").map_or(&title[..], |v| v.0)
    };
    visuals::avatar(ui, app, peer, avatar_name, header_avatar);
    views::menu(ui, app, (peer, id));
    if !is_open(app) {
        return true;
    }
    if app.story_view.viewer_card {
        super::peer_info::show_story_card(ui, app);
    }
    // Skipping directly to another author only consumes the current story
    // when it is the last segment (Controller::jumpFor).
    let skipped_last = jump.is_some_and(|index| {
        let view = &app.story_view;
        index > view.index && view.queue[view.index + 1].0 != peer
    });
    if viewed || delta > 0 || skipped_last {
        mark(app);
    }
    if app.story_view.composer.forward && !dismiss {
        if !app.forwarding.story_viewer()
            && let Some(item) = app
                .story_view
                .content
                .as_ref()
                .and_then(Content::shareable)
                .cloned()
        {
            super::forwarding::share_story(app, peer, item, true);
        }
        if app.forwarding.story_viewer() {
            super::forwarding::show_in_viewer(ui, app);
        }
        app.story_view.composer.forward = app.forwarding.story_viewer();
        delta = 0;
        jump = None;
    }
    if dismiss {
        close(app);
    } else if let Some(index) = jump.filter(|_| !overlay && !app.story_view.caption.full) {
        app.story_view.index = index;
        load(app);
    } else if retry {
        let (paused, marked) = (app.story_view.paused, app.story_view.marked);
        request_media(app, false);
        app.story_view.paused = paused;
        app.story_view.marked = marked;
    } else if delta != 0 {
        move_by(app, delta);
    }
    ui.ctx().request_repaint_after(Duration::from_millis(70));
    true
}

// Use the story message layout for playback failures. A native decoder
// error may be several lines long, especially on a small portrait card.
fn retry_panel(ui: &egui::Ui, card: Rect, error: &str, enabled: bool) -> bool {
    use super::theme::{color, semibold};
    let p = ui.painter_at(card);
    let width = (card.width() - 32.).max(1.);
    let mut job = egui::text::LayoutJob::default();
    job.halign = egui::Align::Center;
    job.wrap.max_width = width;
    job.wrap.max_rows = ((card.height() - 154.) / 21.).floor().clamp(1., 8.) as usize;
    job.append(
        error,
        0.,
        egui::TextFormat {
            font_id: egui::FontId::proportional(14.),
            line_height: Some(21.),
            color: color("mediaviewControlFg"),
            ..Default::default()
        },
    );
    let label = p.layout_job(job);
    let y = (card.center().y - 0.5 * (label.size().y + 18. + 42. - 24.)).round();
    p.rect_filled(card, 8., color("layerBg"));
    let top = egui::pos2(card.center().x, y);
    let button_y = top.y + label.size().y + 18. + 21.;
    p.galley(top, label, Color32::WHITE);
    let font = semibold(13.);
    let action = "Повторить";
    let size = p
        .layout_no_wrap(action.to_owned(), font.clone(), Color32::WHITE)
        .size();
    let r = Rect::from_center_size(
        egui::pos2(card.center().x, button_y),
        egui::vec2((size.x.ceil() + 102.).min(width), 42.),
    );
    let hit = ui.interact(
        r,
        ui.scope_id().with("story-retry"),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let over = enabled && hit.hovered();
    let fill = if enabled && hit.is_pointer_button_down_on() {
        "activeButtonBgRipple"
    } else if over {
        "activeButtonBgOver"
    } else {
        "activeButtonBg"
    };
    p.rect_filled(r, 21., color(fill));
    p.text(
        r.center(),
        Align2::CENTER_CENTER,
        action,
        font,
        color(if over {
            "activeButtonFgOver"
        } else {
            "activeButtonFg"
        }),
    );
    enabled
        && hit
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
}

#[cfg(test)]
mod tests;

pub(crate) fn managed(
    app: &mut RAyugramApp,
    peer: i64,
    id: i32,
    action: Action,
    result: Result<(), String>,
) {
    let view = &mut app.story_view;
    if view.pending == Some((peer, id, action)) {
        view.pending = None;
    }
    if let Err(message) = result {
        app.global_error = Some(message);
        return;
    }
    super::channel_settings::story_changed(app, peer, id, action);
    let view = &mut app.story_view;
    let current = view.queue.get(view.index) == Some(&(peer, id));
    match action {
        Action::InProfile(pinned) if current => {
            if let Some(content) = &mut view.content {
                content.in_profile = pinned;
            }
            app.status_notice = Some((
                if pinned {
                    "История сохранена в профиле"
                } else {
                    "История убрана из профиля"
                }
                .into(),
                Instant::now(),
            ));
        }
        Action::HideSource(hidden) => {
            if let Some(source) = app.stories.iter_mut().find(|entry| entry.chat_id == peer) {
                let remove = peer == 777000
                    || matches!(&source.peer, grammers_client::peer::Peer::User(user) if matches!(&user.raw, grammers_tl_types::enums::User::User(user) if !user.contact && !user.bot));
                if hidden && remove {
                    source.in_strip = false;
                } else {
                    source.hidden = hidden;
                    use crate::telegram::settings_security::labels::tr;
                    let text = if hidden {
                        tr("lng_stories_hidden_to_contacts","Истории {user} перемещены в архив.")
                    } else {
                        tr("lng_stories_shown_in_chats","Истории {user} возвращены из архива.")
                    };
                    app.status_notice = Some((text.replace("**","").replace("{user}", &source.title), Instant::now()));
                }
            }
            app.refresh_story_counts();
        }
        Action::Delete => {
            if let Some(source) = app.stories.iter_mut().find(|entry| entry.chat_id == peer) {
                source.update(&grammers_tl_types::types::StoryItemDeleted { id }.into());
            }
            app.stories.retain(|entry| entry.counts().total > 0);
            if let Some(position) = view.queue.iter().position(|key| *key == (peer, id)) {
                if position < view.pinned {
                    view.pinned -= 1;
                }
                view.covers.remove(&(peer, id));
                view.days.remove(&id);
                if view.queue.len() == 1 {
                    close(app);
                } else {
                    view.queue.remove(position);
                    if current {
                        view.index = position.min(view.queue.len() - 1);
                        load(app);
                    } else if position < view.index {
                        view.index -= 1;
                    }
                }
            }
            app.refresh_story_counts();
        }
        _ => {}
    }
}

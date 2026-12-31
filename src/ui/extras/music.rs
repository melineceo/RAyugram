use super::*;
use crate::telegram::extras::CoverPolicy;
use crate::telegram::peer_info::music::metadata;
use crate::ui::shortcuts::MediaKey;
use grammers_tl_types::enums::Document;
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
mod controls;
mod history;
pub(in crate::ui) mod save;
pub(in crate::ui) use history::{from_message, from_panel};
mod queue;
pub(in crate::ui) use controls::bar;
pub(crate) use queue::Preferences;
type Cover = (egui::TextureHandle, Option<Color32>);
#[derive(Default)]
pub(crate) struct Music {
    pub(crate) token: u64,
    covers: VecDeque<(i64, Option<Cover>)>,
    loading: BTreeMap<u64, (i64, CoverPolicy)>,
    cache_misses: VecDeque<i64>,
    queue: queue::Queue,
    history: Option<history::History>,
    next_page: Option<i32>,
    page_token: Option<u64>,
    origin: Option<Chat>,
    progress: Arc<AtomicU64>,
    cancel: Option<tokio::sync::watch::Sender<()>>,
    volume_open: Option<Instant>,
    order_menu: controls::OrderMenu,
    peek: controls::Peek,
    library: save::Cache,
    saved: std::collections::HashSet<i64>,
    #[cfg(windows)]
    song_speed: crate::ui::media_view::SpeedMenu,
    #[cfg(windows)]
    note_speed: crate::ui::media_view::SpeedMenu,
    #[cfg(windows)]
    player: Option<crate::ui::stories::video::Player>,
    seeking: Option<(egui::ViewportId, f32)>,
    pending: bool,
    playing: bool,
}
/// Menus follow their own window. The queue, transfer requests and output
/// device belong to the active session.
#[derive(Default)]
pub(crate) struct Menus {
    volume_open: Option<Instant>,
    order_menu: controls::OrderMenu,
    peek: controls::Peek,
    #[cfg(windows)]
    song_speed: crate::ui::media_view::SpeedMenu,
    #[cfg(windows)]
    note_speed: crate::ui::media_view::SpeedMenu,
}
impl Menus {
    pub(crate) fn exchange(&mut self, music: &mut Music) {
        use std::mem::swap;
        swap(&mut self.volume_open, &mut music.volume_open);
        swap(&mut self.order_menu, &mut music.order_menu);
        swap(&mut self.peek, &mut music.peek);
        #[cfg(windows)]
        {
            swap(&mut self.song_speed, &mut music.song_speed);
            swap(&mut self.note_speed, &mut music.note_speed);
        }
    }
}
impl Music {
    fn speed_open(&self) -> bool {
        #[cfg(windows)]
        {
            self.song_speed.is_open()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
    pub(in crate::ui) fn rows(&self) -> &[Document] {
        self.queue.rows()
    }
    pub(in crate::ui) fn active_index(&self) -> usize {
        self.queue.selected()
    }
    pub(in crate::ui) fn cursor(&self) -> Option<i32> {
        self.next_page
    }
    pub(in crate::ui) fn saved(&self) -> &std::collections::HashSet<i64> {
        &self.saved
    }
    pub(in crate::ui) fn close_panel(&mut self) {
        self.peek = Default::default();
    }
    pub(in crate::ui) fn active(&self) -> bool {
        self.queue.current().is_some()
    }
    pub(in crate::ui) fn profile_state(&self, peer: i64, id: i64) -> Option<(bool, Option<f32>)> {
        if self.history_queue() || self.queue.peer != peer {
            return None;
        }
        self.track_state(id)
    }
    /// Only query the player for the row matching the active queue and document.
    pub(in crate::ui) fn played_time(&self) -> Option<(i32, i32)> {
        #[cfg(windows)]
        {
            let (seconds, total) = self.player.as_ref()?.position().ok()?;
            let now = self.seeking.map_or(seconds, |(_, pos)| pos * total);
            Some((now.clamp(0., total.max(0.)) as i32, total.max(0.) as i32))
        }
        #[cfg(not(windows))]
        {
            None
        }
    }
    pub(in crate::ui) fn track_state(&self, id: i64) -> Option<(bool, Option<f32>)> {
        let d = self.queue.current().filter(|d| d.id() == id)?;
        let fraction = if let Document::Document(d) = d {
            self.progress.load(Ordering::Relaxed) as f32 / d.size.max(1) as f32
        } else {
            0.
        };
        Some((self.playing, self.pending.then_some(fraction.clamp(0., 1.))))
    }
    pub(crate) fn pause(&mut self) {
        self.seeking = None;
        if self.pending {
            self.stop();
            return;
        }
        #[cfg(windows)]
        if self.playing
            && let Some(p) = &self.player
            && p.playing(false).is_ok()
        {
            self.playing = false;
        }
    }
    fn stop(&mut self) {
        self.seeking = None;
        self.pending = false;
        self.playing = false;
        self.token = 0;
        self.cancel = None;
        self.queue = Default::default();
        self.history = None;
        self.next_page = None;
        self.page_token = None;
        self.origin = None;
        self.volume_open = None;
        self.peek = Default::default();
        self.order_menu = Default::default();
        self.saved.clear();
        #[cfg(windows)]
        {
            self.note_speed = Default::default();
            self.song_speed = Default::default();
        }
        #[cfg(windows)]
        {
            self.player = None;
        }
    }
    pub(super) fn failed(&mut self) {
        self.stop();
    }
    pub(crate) fn owns_page(&self, peer: i64, token: u64) -> bool {
        self.queue.peer == peer && self.page_token == Some(token)
    }
    pub(crate) fn page(
        &mut self,
        result: Result<crate::telegram::peer_info::Page, String>,
    ) -> Result<(), String> {
        use crate::telegram::peer_info::{Page, music::input};
        self.page_token = None;
        if self.history.is_some() {
            return self.replace_slice(result?);
        }
        let offset = self.next_page.take();
        let Page::Playlist(page) = result? else {
            return Err("Не удалось продолжить плейлист".into());
        };
        self.next_page = page.next.filter(|n| Some(*n) > offset);
        if let Some(saved) = page.saved {
            self.saved = saved;
        }
        self.queue.extend(
            page.tracks
                .into_iter()
                .filter(|d| input(d).is_some())
                .collect(),
        );
        Ok(())
    }
    #[cfg(test)]
    pub(crate) fn owns(&self, token: u64) -> bool {
        token != 0 && (self.token == token || self.loading.contains_key(&token))
    }
    pub(in crate::ui) fn art(&self, id: i64) -> Option<&egui::TextureHandle> {
        self.artwork(id).map(|cover| &cover.0)
    }
    fn artwork(&self, id: i64) -> Option<&Cover> {
        self.covers.iter().find(|(d, _)| *d == id)?.1.as_ref()
    }
    pub(in crate::ui) fn needs_cover(&self, doc: &Document) -> bool {
        let id = doc.id();
        self.loading.len() < 4
            && !self.loading.values().any(|(d, _)| *d == id)
            && !self.covers.iter().any(|(d, _)| *d == id)
            && matches!(doc,Document::Document(d) if d.thumbs.as_ref().is_some_and(|v|!v.is_empty()))
    }
    fn profile_art(&self, doc: &Document, allowed: bool) -> Option<Action> {
        if !self.needs_cover(doc) {
            return None;
        }
        let policy = if allowed {
            CoverPolicy::Profile
        } else if self.cache_misses.contains(&doc.id()) {
            return None;
        } else {
            CoverPolicy::CacheOnly
        };
        Some(Action::Art(doc.clone(), policy))
    }
    pub(super) fn received_cover(
        &mut self,
        ctx: &egui::Context,
        token: u64,
        id: i64,
        image: Option<egui::ColorImage>,
    ) {
        let Some(&(pending, policy)) = self.loading.get(&token) else {
            return;
        };
        if token == 0 || pending != id {
            return;
        }
        self.loading.remove(&token);
        self.cache_misses.retain(|&key| key != id);
        // A miss must not trigger disk reads on every repaint or prevent the
        // playlist from loading this thumbnail when it becomes visible.
        if policy == CoverPolicy::CacheOnly && image.is_none() {
            self.cache_misses.push_front(id);
            self.cache_misses.truncate(72);
            return;
        }
        self.cover(ctx, id, image);
    }
    fn cover(&mut self, ctx: &egui::Context, id: i64, image: Option<egui::ColorImage>) {
        let value = image.map(|img| {
            let color = palette(&img.pixels);
            (
                ctx.load_texture(format!("saved-audio-cover-{id}"), img, Default::default()),
                color,
            )
        });
        self.covers.retain(|(key, _)| *key != id);
        self.covers.push_back((id, value));
        while self.covers.len() > 72 {
            self.covers.pop_front();
        }
    }
    #[cfg(windows)]
    pub(super) fn play(
        &mut self,
        id: i64,
        file: std::sync::Arc<crate::telegram::stories::VideoFile>,
        hwnd: isize,
        prefs: Preferences,
    ) -> anyhow::Result<()> {
        if self.queue.current().map(|d| d.id()) != Some(id) || !self.pending {
            return Ok(());
        }
        let hint = self
            .queue
            .current()
            .and_then(metadata)
            .map(|a| f64::from(a.duration));
        let p = crate::ui::stories::video::Player::new(file, hwnd)?.with_duration_hint(hint);
        p.set_volume(prefs.level())?;
        p.set_muted(prefs.muted)?;
        let rate = prefs.song_rate(hint.unwrap_or_default() as i32);
        if rate != 1. {
            p.set_rate(rate)?;
        }
        p.playing(true)?;
        self.cancel = None;
        self.player = Some(p);
        self.playing = true;
        self.pending = false;
        Ok(())
    }
}
#[derive(Clone, Debug)]
pub(in crate::ui) enum Action {
    Refresh,
    Save((i64, i32), i64, save::Destination),
    Art(Document, CoverPolicy),
    Playlist,
    Color,
}
pub(in crate::ui) fn apply(app: &mut App, action: Action) {
    match action {
        Action::Refresh => save::refresh(app),
        Action::Save(key, id, dest) => save::save(app, key, id, dest),
        Action::Color => {
            app.update_ayu_settings(|s| s.adaptive_cover_color = !s.adaptive_cover_color)
        }
        Action::Playlist => crate::ui::peer_info::open_playlist(app),
        Action::Art(doc, policy) => {
            let id = doc.id();
            if !app.extras.music.needs_cover(&doc) {
                return;
            }
            let token = app.next_request_id();
            app.extras.music.loading.insert(token, (id, policy));
            request(app, Request::Cover(token, doc, policy));
        }
    }
}
pub(in crate::ui) fn update_queue(
    m: &mut Music,
    peer: i64,
    tracks: &[Document],
    next: Option<i32>,
    saved: &std::collections::HashSet<i64>,
) {
    if m.history.is_some() || m.queue.peer != peer || !m.active() {
        return;
    }
    if next.is_some()
        && tracks.len() < m.queue.len()
        && !tracks.iter().any(|d| m.track_state(d.id()).is_some())
    {
        return;
    }
    m.saved.clone_from(saved);
    m.next_page = next;
    m.page_token = None;
    if !m.queue.replace(tracks) {
        m.stop();
    }
}

pub(in crate::ui) fn source(app: &App, id: i64) -> Option<Chat> {
    app.extras
        .music
        .origin
        .as_ref()
        .filter(|c| c.id == id)
        .cloned()
}
pub(in crate::ui) fn select(app: &mut App, peer: i64, id: i64) {
    let music = &mut app.extras.music;
    if music.history_queue()
        || music.queue.peer != peer
        || app.voice.recording.is_some()
        || app.ayu.streamer_mode
    {
        return;
    }
    if music.track_state(id).is_some() {
        let key = if music.pending {
            MediaKey::Stop
        } else {
            MediaKey::PlayPause
        };
        shortcut(app, key);
    } else if music.queue.select(id) {
        download(app);
    }
}

pub(in crate::ui) fn start(
    app: &mut App,
    chat: &Chat,
    tracks: Vec<Document>,
    next: Option<i32>,
    id: i64,
) {
    if app.voice.recording.is_some() || app.ayu.streamer_mode {
        return;
    }
    app.voice.stop_notes();
    if app.extras.music.profile_state(chat.id, id).is_some() {
        let key = if app.extras.music.pending {
            MediaKey::Stop
        } else {
            MediaKey::PlayPause
        };
        shortcut(app, key);
        return;
    }
    let queue = queue::Queue::new(chat.id, tracks, id);
    if queue.current().is_none() {
        return;
    }
    app.voice.stop_review_playback();
    app.extras.music.peek = Default::default();
    app.extras.music.saved = crate::ui::peer_info::audio_saved(app, chat.id);
    app.extras.music.origin = Some(chat.clone());
    app.extras.music.history = None;
    app.extras.music.queue = queue;
    app.extras.music.next_page = next;
    app.extras.music.page_token = None;
    download(app);
}

// Request only the next set of metadata near the end of the queue.
// The panel may already have been closed or switched to another peer.
fn prefetch(app: &mut App) {
    extend_queue(app, false);
}
pub(in crate::ui) fn extend_queue(app: &mut App, visible_tail: bool) {
    let music = &app.extras.music;
    let Some(offset) = music.next_page else {
        return;
    };
    if music.page_token.is_some()
        || !visible_tail && !music.queue.near_tail(app.settings.music)
        || !visible_tail && !music.playing && !music.pending
    {
        return;
    }
    let chat = music.queue.peer;
    let token = app.next_request_id();
    app.extras.music.page_token = Some(token);
    let request = crate::telegram::peer_info::Request::Playlist(
        crate::telegram::peer_info::music::Query::List(offset),
    );
    app.send(Command::PeerProfilePage {
        account: app.account.id,
        chat,
        token,
        request,
    });
}
fn download(app: &mut App) {
    history::prefetch(app);
    let Some(doc) = app.extras.music.queue.current().cloned() else {
        return;
    };
    if metadata(&doc).is_none() {
        app.extras.music.stop();
        return;
    }
    let token = app.next_request_id();
    let m = &mut app.extras.music;
    #[cfg(windows)]
    {
        m.player = None;
    }
    let (send, cancel) = tokio::sync::watch::channel(());
    m.cancel = Some(send);
    m.seeking = None;
    m.playing = false;
    m.pending = true;
    m.progress = Arc::new(AtomicU64::new(0));
    m.token = token;
    let loading = crate::telegram::extras::MusicLoad {
        progress: m.progress.clone(),
        cancel,
    };
    request(app, Request::Music(token, doc, loading));
}
pub(in crate::ui) fn shortcut(app: &mut App, key: MediaKey) -> bool {
    let m = &mut app.extras.music;
    if !m.active() {
        return false;
    }
    if key == MediaKey::Stop {
        m.stop();
        return true;
    }
    if matches!(key, MediaKey::Previous | MediaKey::Next) {
        if !m
            .queue
            .step(key == MediaKey::Next, false, app.settings.music)
        {
            return false;
        }
        download(app);
        return true;
    }
    if m.pending {
        if matches!(key, MediaKey::Pause | MediaKey::PlayPause) {
            m.stop();
        }
        return true;
    }
    #[cfg(windows)]
    if let Some(player) = &m.player {
        let next = match key {
            MediaKey::Play => true,
            MediaKey::Pause => false,
            _ => !m.playing,
        };
        if next != m.playing {
            let operation = if next {
                player
                    .set_volume(app.settings.music.level())
                    .and_then(|_| player.set_muted(app.settings.music.muted))
                    .and_then(|_| player.rewind_if_ended())
                    .and_then(|_| player.playing(true))
            } else {
                player.playing(false)
            };
            match operation {
                Ok(()) => m.playing = next,
                Err(e) => app.global_error = Some(e.to_string()),
            }
        }
    }
    true
}
/// Both list and player use FormatSongName. A track with no performer has
/// a semibold title in the list, but regular text in the upper player.
pub(in crate::ui) fn track_title(
    p: &egui::Painter,
    at: egui::Pos2,
    doc: &Document,
    max_width: f32,
    player: bool,
) -> Rect {
    let text = crate::telegram::peer_info::music::title(doc);
    let n = metadata(doc)
        .and_then(|m| m.performer.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty() && text.starts_with(s))
        .map_or(if player { 0 } else { text.len() }, str::len);
    paint_label(p, at, &text[..n], &text[n..], max_width)
}

fn paint_label(p: &egui::Painter, at: egui::Pos2, lead: &str, tail: &str, max_width: f32) -> Rect {
    let fg = color("windowFg");
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = max_width.max(1.);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    if !lead.is_empty() {
        job.append(
            lead,
            0.,
            egui::TextFormat::simple(crate::ui::theme::semibold(13.), fg),
        );
    }
    if !tail.is_empty() {
        job.append(
            tail,
            0.,
            egui::TextFormat::simple(egui::FontId::proportional(13.), fg),
        );
    }
    let name = p.layout_job(job);
    let rect = Rect::from_min_size(at - egui::vec2(0., name.size().y / 2.), name.size());
    p.galley(rect.min, name, fg);
    rect
}

pub(in crate::ui) fn button(ui: &mut egui::Ui, app: &App, doc: &Document) -> Option<Action> {
    let Document::Document(data) = doc else {
        return None;
    };
    let (title, performer) = crate::telegram::peer_info::music::composed_name(doc)?;
    let m = &app.extras.music;
    // Several profile cards can be visible in detached windows at the same
    // time. Use the document key, never a shared "last shown" card.
    let art = m.artwork(data.id);
    let edge = app.peer_info.music_edge();
    // Ayu::MusicButton measures the Open Sans line at 100% scale as
    // 18+18 with one physical pixel between the two baselines.
    let (row, b) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 53.), egui::Sense::click());
    let cover = Rect::from_min_size(row.min + Vec2::new(12., 8.), Vec2::splat(37.));
    let adaptive = app.ayu.adaptive_cover_color;
    let tint = art.and_then(|(_, color)| *color).filter(|_| adaptive);
    if let Some(base) = tint {
        cover_gradient(ui, row, base);
    } else {
        let base = edge.map_or_else(
            || color("shadowFg"),
            |edge| {
                let [r, g, b] =
                    [edge.r(), edge.g(), edge.b()].map(|c| (c as f32 * 0.84).round() as u8);
                Color32::from_rgb(r, g, b)
            },
        );
        ui.painter().rect_filled(row, 0., base);
        if b.is_pointer_button_down_on() {
            ui.painter().rect_filled(row, 0., color("windowBgRipple"));
        }
    }
    if let Some((image, _)) = art {
        super::super::chats::paint_rounded_texture(ui.painter(), image, cover, 4.into());
    } else {
        let ink = color("windowBoldFg");
        let scale = if ui.visuals().dark_mode { 0.5 } else { 1.5 };
        let [r, g, b] = [ink.r(), ink.g(), ink.b()].map(|n| (n as f32 * scale).round() as u8);
        ui.painter()
            .rect_filled(cover, 4, Color32::from_rgb(r, g, b));
        let icon = ui
            .data_mut(|d| d.get_temp::<egui::TextureHandle>(egui::Id::unique("no-music-cover")))
            .unwrap_or_else(|| {
                let t = assets::load_svg_mask(
                    ui.ctx(),
                    "no-music-cover",
                    include_bytes!(
                        "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/ayu/nocover.svg"
                    ),
                    48,
                );
                ui.data_mut(|d| d.insert_temp(egui::Id::unique("no-music-cover"), t.clone()));
                t
            });
        super::super::paint_icon(ui.painter(), &icon, cover, Color32::WHITE);
    }
    for (i, line) in [title, performer].into_iter().enumerate() {
        let font = if i == 0 {
            crate::ui::theme::semibold(13.)
        } else {
            egui::FontId::proportional(13.)
        };
        let (text, _) = crate::ui::appearance::elided_text(
            ui,
            line,
            font.clone(),
            color("windowBoldFg"),
            (row.width() - 12. - 24. - cover.width()).max(0.),
        );
        let ink = if tint.is_some() {
            Color32::from_white_alpha(if i == 0 { 255 } else { 153 })
        } else if edge.is_some() {
            color("groupCallMembersFg")
        } else {
            color("windowBoldFg")
        };
        ui.painter_at(row).text(
            cover.right_top() + Vec2::new(12., i as f32 * 19.),
            egui::Align2::LEFT_TOP,
            text,
            font,
            ink,
        );
    }
    let mut action = b.clicked().then_some(Action::Playlist);
    if let Some(popup) = crate::ui::appearance::context_at_pointer(&b) {
        popup
            .gap(0.)
            .frame(history_menu::history_popup_frame())
            .show(|ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.set_width(252.);
                let icon = assets::load_adaptive_mask(
                    ui.ctx(),
                    "ayu-cover-palette",
                    resource!("menu/palette"),
                );
                let choice = super::super::chats::menu_row(
                    ui,
                    Some(&icon),
                    if adaptive {
                        "Отключить адаптивный цвет"
                    } else {
                        "Включить адаптивный цвет"
                    },
                    color("windowFg"),
                );
                if choice.clicked() || choice.secondary_clicked() {
                    action = Some(Action::Color);
                    ui.close();
                }
            });
    }
    action.or_else(|| {
        m.profile_art(
            doc,
            super::super::auto_download::profile_cover(app, data.size),
        )
    })
}
// AyuMusicButton uses a radial gradient centered at the upper right,
// with radius twice the button width and 1.5x lightness at the far end.
fn cover_gradient(ui: &egui::Ui, row: Rect, base: Color32) {
    if !row.is_positive() || !ui.is_rect_visible(row) {
        return;
    }
    let rgb = [base.r(), base.g(), base.b()].map(|v| v as f32 / 255.);
    let light = (rgb.into_iter().fold(1., f32::min) + rgb.into_iter().fold(0., f32::max)) / 2.;
    let end = (light * 1.5).min(1.);
    let factor = end.min(1. - end) / light.min(1. - light).max(f32::EPSILON);
    let mut mesh = egui::Mesh::default();
    for y in 0..=3 {
        for x in 0..=12 {
            let pos =
                row.min + Vec2::new(x as f32 * row.width() / 12., y as f32 * row.height() / 3.);
            let t = (pos.distance(row.right_top()) / (2. * row.width())).min(1.);
            let [r, g, b] =
                rgb.map(|v| ((v + (end + (v - light) * factor - v) * t) * 255.).round() as u8);
            mesh.colored_vertex(pos, Color32::from_rgb(r, g, b));
            if x > 0 && y > 0 {
                let i = y * 13 + x;
                mesh.add_triangle(i - 14, i - 13, i);
                mesh.add_triangle(i - 14, i, i - 1);
            }
        }
    }
    ui.painter().add(mesh);
}
fn contrast(rgb: [f32; 3]) -> f32 {
    let [r, g, b] = rgb.map(|v| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    1.05 / (0.05 + 0.2126 * r + 0.7152 * g + 0.0722 * b)
}
mod swatches;
fn palette(pixels: &[Color32]) -> Option<Color32> {
    let (mut rgb, light) = swatches::choose(pixels)?;
    let c = contrast(rgb);
    let adjusted = (light
        * if c > 15. {
            2.
        } else if c < 10. {
            0.5
        } else {
            1.
        })
    .min(1.);
    let ratio = adjusted.min(1. - adjusted) / light.min(1. - light);
    let mut adjusted_rgb = rgb.map(|v| ((adjusted + (v - light) * ratio) * 255.).round() as u8);
    rgb = adjusted_rgb.map(|v| f32::from(v) / 255.);
    if contrast(rgb) < 3. {
        adjusted_rgb = adjusted_rgb.map(|v| (f32::from(v) * 0.7) as u8);
    }
    let [r, g, b] = adjusted_rgb;
    Some(Color32::from_rgb(r, g, b))
}
#[test]
fn adaptive_color_excludes_black_and_prefers_dark_vibrant() {
    assert!(palette(&[Color32::BLACK]).is_none());
    let c = palette(&[Color32::GRAY, Color32::GRAY, Color32::from_rgb(0, 30, 140)]).unwrap();
    assert!(c.b() > c.g() && c.g() > c.r());
}

#[test]
fn cover_context_menu_toggles_without_starting_playback() {
    use egui::{Event, PointerButton, Pos2, Shape};
    use grammers_tl_types::types as t;
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    app.account.id = 42;
    app.ayu.adaptive_cover_color = true;
    app.extras.music.cover(
        &ctx,
        8,
        Some(egui::ColorImage::filled(
            [16, 16],
            Color32::from_rgb(10, 30, 90),
        )),
    );
    let doc = t::Document {
        id: 8,
        access_hash: 0,
        file_reference: vec![],
        date: 0,
        mime_type: "audio/mpeg".into(),
        size: 80,
        thumbs: None,
        video_thumbs: None,
        dc_id: 4,
        attributes: vec![
            t::DocumentAttributeAudio {
                voice: false,
                duration: 8,
                title: Some("Song".into()),
                performer: Some("Artist".into()),
                waveform: None,
            }
            .into(),
        ],
    }
    .into();
    let draw = |app: &mut App, events| {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(802., 656.))),
                events,
                ..Default::default()
            },
            |ui| {
                ui.set_width(392.);
                if let Some(action) = button(ui, app, &doc) {
                    assert!(matches!(action, Action::Color));
                    apply(app, action);
                }
            },
        );
        out.textures_delta.clear();
        out.shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                Shape::Text(t) => Some((t.galley.job.text.clone(), t.pos + Vec2::new(6., 7.))),
                _ => None,
            })
            .collect::<BTreeMap<_, _>>()
    };
    let click = |app: &mut App, pos, button| {
        for pressed in [true, false] {
            draw(
                app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
    };
    let lines = draw(&mut app, vec![]);
    assert!(lines["Song"].y < lines["Artist"].y);
    for (label, expected) in [
        ("Отключить адаптивный цвет", false),
        ("Включить адаптивный цвет", true),
    ] {
        draw(&mut app, vec![]);
        click(&mut app, lines["Song"], PointerButton::Secondary);
        draw(&mut app, vec![]);
        let menu = draw(&mut app, vec![]);
        assert!(
            (menu[label].x - lines["Song"].x - 65.).abs() < 3.,
            "{menu:?}"
        );
        click(
            &mut app,
            menu[label],
            if expected {
                PointerButton::Secondary
            } else {
                PointerButton::Primary
            },
        );
        assert_eq!(app.ayu.adaptive_cover_color, expected);
        assert!(!app.extras.music.pending && !app.extras.music.playing);
    }
}

#[cfg(all(test, windows))]
mod playback_tests;

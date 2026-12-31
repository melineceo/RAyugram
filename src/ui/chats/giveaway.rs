//! Giveaway messages share the standard bubble, selection, menu, metadata,
//! reactions and comments. Coordinates here are relative to the media part.
use super::MainAction;
use crate::{
    app::RAyugramApp as App,
    model::{Chat, ChatKind, Message},
    telegram::{
        Command,
        channel_tools::{Page, Request as Tool},
        giveaway::{self as data, Artwork, Giveaway, Reply, Request, number, stars},
        settings_security::labels::tr,
    },
    ui::{
        assets,
        theme::{color, semibold},
        widgets,
    },
};
use chrono::Datelike;
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Galley, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2,
};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

mod details;
pub(super) mod prize;
pub(in crate::ui) use details::{GiftDisplay, gift_box};
#[cfg(test)]
mod tests;
pub(in crate::ui) const WIDTH: f32 = 292.;
type Key = (i64, i32);

// Keep the animated texture shared. Only one white mask per artwork is
// resident on the GPU, and only after the user selects a giveaway.
struct Picture {
    image: assets::MediaContent,
    alpha: Vec<Box<[u8]>>,
    overlay: std::cell::RefCell<Option<(egui::TextureId, egui::TextureHandle)>>,
}

impl Picture {
    fn new(ctx: &egui::Context, data: crate::media::DecodedMedia, key: Key) -> Option<Self> {
        let alpha = data
            .frames
            .iter()
            .map(|frame| frame.as_raw().chunks_exact(4).map(|px| px[3]).collect())
            .collect();
        let image = assets::media_content(ctx, data, key.0, key.1)?;
        Some(Self {
            image,
            alpha,
            overlay: Default::default(),
        })
    }

    fn paint(&self, ui: &egui::Ui, app: &App, key: Key, rect: Rect, selected: bool) {
        let image = &self.image;
        let now = Instant::now();
        let mut starts = app.channel_tools.giveaways.play.borrow_mut();
        if starts.len() > 1024 {
            starts.clear()
        }
        let start = starts.entry(key).or_insert(now);
        let elapsed = now.saturating_duration_since(*start);
        let motion =
            crate::ui::power::effective(ui.ctx()).chat_stickers && !app.extras.rendering_shot;
        let texture = if motion && elapsed < image.duration {
            let (texture, tick) = image.frame_at(elapsed, true, false);
            if let Some(tick) = tick {
                ui.ctx().request_repaint_after(tick);
            }
            texture
        } else {
            image.frames.last().expect("nonempty sticker")
        };
        assets::paint_icon(ui.painter(), texture, rect, Color32::WHITE);
        if selected {
            self.paint_selection(ui, texture, rect);
        }
    }

    fn paint_selection(&self, ui: &egui::Ui, texture: &egui::TextureHandle, rect: Rect) {
        let mut overlay = self.overlay.borrow_mut();
        if overlay.as_ref().is_none_or(|(id, _)| *id != texture.id()) {
            let Some(index) = self
                .image
                .frames
                .iter()
                .position(|f| f.id() == texture.id())
            else {
                return;
            };
            let mask = egui::ColorImage::new(
                texture.size(),
                self.alpha[index]
                    .iter()
                    .copied()
                    .map(Color32::from_white_alpha)
                    .collect(),
            );
            if let Some((id, handle)) = overlay.as_mut() {
                handle.set(mask, egui::TextureOptions::LINEAR);
                *id = texture.id();
            } else {
                *overlay = Some((
                    texture.id(),
                    ui.ctx()
                        .load_texture("giveaway-selection", mask, egui::TextureOptions::LINEAR),
                ));
            }
        }
        if let Some((_, mask)) = overlay.as_ref() {
            assets::paint_icon(ui.painter(), mask, rect, color("msgStickerOverlay"));
        }
    }
}

#[derive(Default)]
pub(in crate::ui) struct State {
    pictures: HashMap<Artwork, Picture>,
    play: std::cell::RefCell<HashMap<Key, Instant>>,
    peers: HashMap<i64, Chat>,
    pending: HashMap<u64, (Key, Request)>,
    picture_retry: HashMap<Artwork, Instant>,
    peer_retry: HashMap<Key, Instant>,
    selected: Option<(Key, u64, Option<i64>)>,
    dialog: Option<details::Dialog>,
    examples: Option<Vec<Chat>>,
    examples_open: bool,
}

impl State {
    fn busy_gift(&self) -> bool {
        self.pending.values().any(|(_, r)| {
            matches!(
                r,
                Request::Check(_) | Request::Apply(_) | Request::OpenPrize(..)
            )
        })
    }
}
pub(in crate::ui) fn is_open(app: &App) -> bool {
    app.channel_tools.giveaways.dialog.is_some()
}

pub(in crate::ui) fn dialog(root: &egui::Ui, app: &mut App) {
    if let Some(dialog) = app.channel_tools.giveaways.dialog.take()
        && details::show(root, app, &dialog)
    {
        app.channel_tools.giveaways.dialog = Some(dialog);
    } else {
        app.channel_tools.giveaways.examples_open = false;
    }
}

fn source(app: &App, key: Key, event: Option<i64>) -> Option<&Giveaway> {
    if let Some(id) = event {
        return crate::ui::channel_tools::log::giveaway(app, key, id);
    }
    if app.selected_chat != Some(key.0) && app.discussion(key.0).is_none() {
        return None;
    }
    app.message(key.0, key.1)?.giveaway.as_deref()
}

pub(super) fn request(app: &mut App, key: Key, request: Request) {
    request_from(app, key, request, None);
}

fn request_from(app: &mut App, key: Key, request: Request, event: Option<i64>) {
    if let Request::OpenPrize(id, expected) = &request
        && (*id != key.1 || prize::current(app, key, *expected).is_none())
    {
        return;
    }
    let state = &app.channel_tools.giveaways;
    let now = Instant::now();
    let waiting = state
        .pending
        .values()
        .any(|(k, req)| match (&request, req) {
            (Request::Examples, Request::Examples) => true,
            (Request::Picture(a), Request::Picture(b)) => a == b,
            (Request::Participants(..), Request::Participants(..)) => k == &key,
            (Request::Info(_), Request::Info(_)) => k == &key,
            (
                Request::Check(_) | Request::Apply(_) | Request::OpenPrize(..),
                Request::Check(_) | Request::Apply(_) | Request::OpenPrize(..),
            ) => true,
            _ => false,
        });
    if waiting || key.1 <= 0 {
        return;
    }
    let token = app.next_request_id();
    let state = &mut app.channel_tools.giveaways;
    if matches!(request, Request::Info(_) | Request::OpenPrize(..)) {
        state.selected = Some((key, token, event));
    }
    state.picture_retry.retain(|_, until| *until > now);
    state.peer_retry.retain(|_, until| *until > now);
    state.pending.insert(token, (key, request.clone()));
    app.send(Command::ChannelTools {
        chat: key.0,
        token,
        request: Tool::Giveaway(request),
    });
}

pub(in crate::ui) fn receive(app: &mut App, chat: i64, token: u64, result: Result<Page, String>) {
    let state = &mut app.channel_tools.giveaways;
    let Some((key, req)) = state.pending.remove(&token) else {
        return;
    };
    if key.0 != chat {
        return;
    }
    let now = Instant::now();
    let retry = now + Duration::from_secs(30);
    match req {
        Request::Picture(art) => {
            if let Ok(Page::Giveaway(Reply::Picture(bytes))) = result
                && let Some(content) = Picture::new(&app.context, Arc::unwrap_or_clone(bytes), key)
            {
                state.pictures.insert(art, content);
            } else {
                state.picture_retry.insert(art, retry);
            }
        }
        Request::Participants(_, ids) => {
            if let Ok(Page::Giveaway(Reply::Participants(peers))) = result {
                if state.peers.len() > 512 {
                    state.peers.clear()
                }
                for peer in peers {
                    state.peers.insert(peer.id, peer);
                }
            }
            if ids.iter().any(|id| !state.peers.contains_key(id)) {
                state.peer_retry.insert(key, retry);
            }
            crate::ui::channel_tools::log::participants_loaded(app, chat);
        }
        Request::Check(slug) | Request::Apply(slug) => {
            let Some(dialog) = state.dialog.as_mut().filter(|v| v.key == key) else {
                return;
            };
            dialog.error = None;
            match result {
                Ok(Page::Giveaway(Reply::Gift(gift))) if gift.slug == slug => {
                    dialog.gift = Some(gift)
                }
                Ok(Page::Giveaway(Reply::Applied)) => {
                    if let Some(gift) = dialog.gift.as_mut().filter(|v| v.slug == slug) {
                        gift.used = Some(crate::telegram::clock::server_time() as i32);
                    }
                    app.request_profile();
                }
                Err(error) => {
                    dialog.error = Some(
                        if let Some(date) = error
                            .split_once("PREMIUM_SUB_ACTIVE_UNTIL_")
                            .and_then(|(_, v)| v.split(|c: char| !c.is_ascii_digit()).next())
                            .and_then(|d| d.parse().ok())
                        {
                            tr(
                                "lng_gift_link_already_about",
                                "Вы сможете активировать ссылку после {date} или {link} другу.",
                            )
                            .replace("{date}", &compact_date(date))
                            .replace(
                                "{link}",
                                tr("lng_gift_link_already_link", "отправить ссылку"),
                            )
                        } else {
                            error.replace(&slug, "…")
                        },
                    );
                }
                _ => {}
            }
        }
        Request::Examples => {
            if let Ok(Page::Giveaway(Reply::Examples(bots))) = result {
                state.examples = Some(bots);
            } else if state.examples_open {
                state.examples_open = false;
                app.status_notice =
                    Some((tr("lng_connection_failed", "Ошибка соединения").into(), now));
            }
        }
        Request::OpenPrize(_, expected) => {
            if state
                .selected
                .take_if(|(k, t, _)| *k == key && *t == token)
                .is_some()
            {
                prize::receive(app, key, expected, result);
            }
        }
        Request::Info(_) => {
            let Some((_, _, event)) = state.selected.take_if(|(k, t, _)| *k == key && *t == token)
            else {
                return;
            };
            if source(app, key, event).is_none() {
                return;
            }
            if let Ok(Page::Giveaway(Reply::Info(info))) = result {
                app.channel_tools.giveaways.dialog = Some(details::Dialog {
                    key,
                    origin: details::Origin::Post(event, info),
                    gift: None,
                    error: None,
                });
            } else {
                app.status_notice = Some((
                    tr(
                        "lng_confirm_phone_link_invalid",
                        "Ссылка недействительна или устарела.",
                    )
                    .into(),
                    now,
                ));
            }
        }
    }
}

pub(in crate::ui) fn mini(ui: &egui::Ui, origin: Pos2, fg: Color32) -> f32 {
    let texture = assets::load_adaptive_mask(
        ui.ctx(),
        "dialogs-giveaway",
        crate::ui::channel_tools::resource!("boosts/mini_giveaway"),
    );
    assets::paint_icon(
        ui.painter(),
        &texture,
        Rect::from_min_size(origin + vec2(0., 1.), Vec2::splat(16.)),
        fg,
    );
    19.
}

fn peer(app: &App, id: i64) -> Option<&Chat> {
    app.channel_tools
        .giveaways
        .peers
        .get(&id)
        .or_else(|| {
            app.chats
                .iter()
                .chain(&app.archived_chats)
                .find(|c| c.id == id)
        })
        .or_else(|| app.folder_peers.get(&id))
}
fn peer_name(app: &App, id: i64) -> Option<&str> {
    peer(app, id).map(|c| app.chat_display_title(c))
}

// PeerBubbleListPart and ViewButton both use the reply paint cache.
fn reply_ink(
    app: &App,
    peer_id: i64,
    declared: Option<&crate::model::PeerNameColor>,
    outgoing: bool,
    selected: bool,
) -> Color32 {
    if outgoing {
        return color(if selected {
            "msgOutReplyBarSelColor"
        } else {
            "msgOutReplyBarColor"
        });
    }
    app.name_color.history_color(declared, peer_id, selected)
}

pub(super) fn button_ink(
    app: &App,
    chat: &Chat,
    message: &Message,
    outgoing: bool,
    selected: bool,
) -> Color32 {
    let id = super::displayed_sender(chat, message).0.unwrap_or(chat.id);
    let declared = message
        .sender_name_color
        .as_ref()
        .filter(|_| message.sender_id == Some(id))
        .or_else(|| {
            if id == chat.id {
                chat.name_color.as_ref()
            } else {
                peer(app, id).and_then(|p| p.name_color.as_ref())
            }
        });
    reply_ink(app, id, declared, outgoing, selected)
}

fn fill(app: &App, ink: Color32, hit: Option<&egui::Response>) -> Color32 {
    let alpha = match hit {
        Some(h) if h.is_pointer_button_down_on() => 0.30,
        Some(h) if h.hovered() => 0.20,
        _ if app.ayu.simple_quotes_and_replies => 0.,
        _ => 30. / 255.,
    };
    ink.gamma_multiply(alpha)
}

// Message and profile names must not be interpreted as Telegram template markup.
fn literal(text: &str) -> String {
    text.replace('*', "*\u{2060}").replace('{', "{\u{2060}")
}
fn format_job(s: &str, font: f32, line: f32, fg: Color32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    for (i, chunk) in s.split("**").enumerate() {
        if chunk.is_empty() {
            continue;
        }
        let face = if i % 2 == 1 {
            semibold(font)
        } else {
            FontId::proportional(font)
        };
        let clean = chunk.replace("*\u{2060}", "*").replace("{\u{2060}", "{");
        job.append(
            &clean,
            0.,
            egui::TextFormat {
                font_id: face,
                color: fg,
                line_height: Some(line),
                ..Default::default()
            },
        );
    }
    job
}

pub(in crate::ui) fn compact_date(timestamp: i32) -> String {
    let Some(date) = crate::telegram::clock::local_time(timestamp.into()) else {
        return String::new();
    };
    let month = [
        "янв", "фев", "мар", "апр", "май", "июн", "июл", "авг", "сен", "окт", "ноя", "дек",
    ][date.month0() as usize];
    format!("{} {month} в {}", date.day(), date.format("%-H:%M"))
}

fn participants(g: &Giveaway, app: &App) -> String {
    let group = g
        .channels
        .iter()
        .any(|&id| peer(app, id).is_some_and(|c| c.kind == ChatKind::Group));
    let mixed = group
        && g.channels
            .iter()
            .any(|&id| peer(app, id).is_some_and(|c| c.kind == ChatKind::Channel));
    let n = g.channels.len() as i64;
    let (key, single, plural) = match (g.only_new, group, mixed) {
        (true, _, true) => (
            "lng_prizes_participants_new_mixed",
            "Все, кто присоединился к группе после начала розыгрыша.",
            "Все, кто присоединился к группам и каналам после начала розыгрыша.",
        ),
        (true, true, _) => (
            "lng_prizes_participants_new_group",
            "Все, кто присоединился к группе после начала розыгрыша.",
            "Все, кто присоединился к группам после начала розыгрыша.",
        ),
        (true, _, _) => (
            "lng_prizes_participants_new",
            "Все, кто подписался на канал после начала розыгрыша.",
            "Все, кто подписался на каналы после начала розыгрыша.",
        ),
        (false, _, true) => (
            "lng_prizes_participants_all_mixed",
            "Все участники группы.",
            "Все, кто присоединился к группам и каналам.",
        ),
        (false, true, _) => (
            "lng_prizes_participants_all_group",
            "Все участники группы.",
            "Все участники групп.",
        ),
        (false, _, _) => (
            "lng_prizes_participants_all",
            "Все подписчики канала.",
            "Все подписчики каналов.",
        ),
    };
    number(key, n, single, plural, plural)
}

fn countries(app: &App, iso: &[String]) -> String {
    let mut list = String::new();
    for (index, code) in iso.iter().enumerate() {
        let name = app
            .login
            .phone_input
            .countries
            .iter()
            .find(|v| v.iso.eq_ignore_ascii_case(code))
            .map(|c| c.name.as_str())
            .unwrap_or(code);
        let flag = code
            .bytes()
            .filter(u8::is_ascii_alphabetic)
            .take(2)
            .filter_map(|v| char::from_u32(0x1f1e6 + u32::from(v.to_ascii_uppercase() - b'A')))
            .collect::<String>();
        let country = format!("{flag}\u{a0}{name}");
        if index == 0 {
            list = country;
            continue;
        }
        let pattern = if index + 1 == iso.len() {
            tr("lng_prizes_countries_and_last", "{countries} и {country}")
        } else {
            tr("lng_prizes_countries_and_one", "{countries}, {country}")
        };
        list = pattern
            .replace("{countries}", &list)
            .replace("{country}", &country);
    }
    tr("lng_prizes_countries", "Страны: {countries}").replace("{countries}", &list)
}

struct Chip {
    id: i64,
    rect: Rect,
    text: Arc<Galley>,
}
pub(in crate::ui) struct Card {
    pub(in crate::ui) height: f32,
    width: f32,
    lines: Vec<(Pos2, Arc<Galley>)>,
    divider: Option<(f32, f32)>,
    chips: Vec<Chip>,
    missing: Vec<i64>,
    link: Vec<Rect>,
    button: Rect,
    fg: Color32,
    font: f32,
}
impl Card {
    fn line(&mut self, ui: &egui::Ui, text: &str, top: f32, bottom: f32) {
        let job = format_job(
            text,
            self.font,
            (self.font * 18. / 13.).round(),
            color("windowFg"),
        );
        self.row(ui, job, top, bottom);
    }
    fn heading(&mut self, ui: &egui::Ui, text: &str, top: f32) {
        self.line(ui, &format!("**{text}**"), top, 4.);
    }
    fn row(&mut self, ui: &egui::Ui, mut job: egui::text::LayoutJob, top: f32, bottom: f32) {
        job.wrap.max_width = (self.width - 22.).max(1.);
        job.halign = Align::Center;
        // MediaGenericTextPart uses CountOptimalTextSize for centred lines. Keep the
        // same number of rows and find the narrowest integral width that fits them.
        let mut galley = ui.painter().layout_job(job);
        if galley.rows.len() > 1 && !galley.text().contains('\n') {
            // Count space at the *start* of the next word as lib_ui does;
            // epaint tests it before registering a break opportunity.
            let mut measured = (*galley.job).clone();
            let max = measured.wrap.max_width;
            let space = ui.fonts_mut(|f| f.glyph_width(&measured.sections[0].format.font_id, ' '));
            measured.wrap.max_width = f32::INFINITY;
            let full = ui.painter().layout_job(measured.clone());
            let gaps = full
                .rows
                .first()
                .map_or(0, |r| r.glyphs.len().saturating_sub(1));
            if gaps != 0 {
                let advance = super::pixel_text_width(&full, ui.ctx().pixels_per_point());
                let adjustment = ((advance - full.size().x) / gaps as f32).clamp(-0.5, 0.5);
                for section in &mut measured.sections {
                    section.format.extra_letter_spacing += adjustment;
                }
            }
            measured.wrap.max_width = max + space;
            galley = ui.painter().layout_job(measured);
            let (mut low, mut high) = (160, max.floor() as i32);
            let height = galley.size().y;
            while high - low > 1 {
                let mid = (low + high) / 2;
                let mut candidate = (*galley.job).clone();
                candidate.wrap.max_width = mid as f32 + space;
                let layout = ui.painter().layout_job(candidate);
                if layout.size().y > height {
                    low = mid;
                } else {
                    high = mid;
                    galley = layout;
                }
            }
        }
        self.height += top;
        let at = pos2((self.width / 2.).floor(), self.height);
        self.height += galley.size().y + bottom;
        self.lines.push((at, crate::ui::theme::pixel_text(galley)));
    }
    fn chips(&mut self, ui: &egui::Ui, app: &App, ids: &[i64]) {
        let available = (self.width - 22.).max(1.);
        let mut row = 0;
        let mut used = 0.;
        let center = |chips: &mut [Chip], used: f32| {
            let x = ((self.width - used) / 2.).floor();
            for chip in chips {
                chip.rect = chip.rect.translate(vec2(x, 0.))
            }
        };
        for &id in ids {
            let Some(name) = peer_name(app, id) else {
                self.missing.push(id);
                continue;
            };
            let mut job = egui::text::LayoutJob::simple_singleline(
                app.display_text(name).to_owned(),
                semibold(self.font),
                Color32::PLACEHOLDER,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width((available - 49.).max(1.));
            let text = ui.painter().layout_job(job);
            let width = (text.size().x.ceil() + 49.).min(available);
            if used > 0. && used + 8. + width > available {
                center(&mut self.chips[row..], used);
                self.height += 40.;
                row = self.chips.len();
                used = 0.;
            }
            if used > 0. {
                used += 8.;
            }
            let rect = Rect::from_min_size(pos2(used, self.height), vec2(width, 32.));
            self.chips.push(Chip { id, rect, text });
            used += width;
        }
        if used > 0. {
            center(&mut self.chips[row..], used);
            self.height += 40.;
        }
        if let Some(id) = ids.first()
            && peer(app, *id).is_none()
            && !self.missing.contains(id)
        {
            self.missing.push(*id)
        }
    }

    pub(in crate::ui) fn layout(
        ui: &egui::Ui,
        app: &App,
        g: &Giveaway,
        width: f32,
        font: f32,
        fg: Color32,
    ) -> Self {
        let mut card = Self {
            height: if g.results.is_some() { 149. } else { 152. },
            width,
            lines: Vec::new(),
            divider: None,
            chips: Vec::new(),
            missing: Vec::new(),
            link: Vec::new(),
            button: Rect::NOTHING,
            fg,
            font,
        };
        let n = i64::from(g.quantity);
        card.heading(ui, &g.title(), 16.);
        if let Some(result) = &g.results {
            let text = number(
                "lng_prizes_results_about",
                n,
                "Telegram случайным образом выбрал **{count}** победителя {link}.",
                "Telegram случайным образом выбрал **{count}** победителей {link}.",
                "Telegram случайным образом выбрал **{count}** победителей {link}.",
            );
            let label = tr("lng_prizes_results_link", "розыгрыша");
            let (first, last) = text.split_once("{link}").unwrap_or((&text, ""));
            let mut job = format_job(first, font, 18., color("windowFg"));
            let start = job.text.chars().count();
            if text.contains("{link}") {
                job.append(
                    label,
                    0.,
                    egui::TextFormat {
                        font_id: FontId::proportional(font),
                        color: color("windowActiveTextFg"),
                        line_height: Some(18.),
                        ..Default::default()
                    },
                );
            }
            let end = job.text.chars().count();
            let rest = format_job(last, font, 18., color("windowFg"));
            for s in rest.sections {
                job.append(
                    &rest.text[usize::from(s.byte_range.start)..usize::from(s.byte_range.end)],
                    0.,
                    s.format,
                );
            }
            card.row(ui, job, 0., 0.);
            if let Some((at, galley)) = card.lines.last() {
                let mut i = 0;
                for row in &galley.rows {
                    let mut hit = Rect::NOTHING;
                    for glyph in &row.glyphs {
                        if (start..end).contains(&i) {
                            hit = hit.union(Rect::from_min_size(
                                *at + row.pos.to_vec2() + vec2(glyph.pos.x, 0.),
                                vec2(glyph.advance_width, row.size.y),
                            ));
                        }
                        i += 1;
                    }
                    if hit.is_positive() {
                        card.link.push(hit);
                    }
                    if row.ends_with_newline {
                        i += 1
                    }
                }
            }
            let title = if n == 1 {
                tr("lng_prizes_results_winner", "Победитель")
            } else {
                tr("lng_prizes_results_winners", "Победители")
            };
            card.heading(ui, title, 16.);
            card.chips(ui, app, &result.winners);
            if let Some(&id) = g.channels.first()
                && peer(app, id).is_none()
            {
                card.missing.push(id);
            }
            let more = n - result.winners.len() as i64;
            if more > 0 {
                let more = number(
                    "lng_prizes_results_more",
                    more,
                    "и ещё {count}!",
                    "и ещё {count}!",
                    "и ещё {count}!",
                );
                card.heading(ui, &more, 6.);
            }
            let text = if g.stars > 0 {
                if n == 1 {
                    number(
                        "lng_prizes_credits_results_one",
                        g.stars,
                        "Победитель получил {count} звезду.",
                        "Победитель получил {count} звезды.",
                        "Победитель получил {count} звёзд.",
                    )
                } else {
                    number(
                        "lng_prizes_credits_results_all",
                        g.stars,
                        "Всего победители получили {count} звезду.",
                        "Всего победители получили {count} звезды.",
                        "Всего победители получили {count} звёзд.",
                    )
                }
            } else if result.unclaimed != 0 {
                tr(
                    "lng_prizes_results_some",
                    "Некоторых победителей выбрать не удалось.",
                )
                .into()
            } else if n == 1 {
                tr(
                    "lng_prizes_results_one",
                    "Победитель получил подарочную ссылку в личном сообщении.",
                )
                .into()
            } else {
                tr(
                    "lng_prizes_results_all",
                    "Победители получили подарочные ссылки в личных сообщениях.",
                )
                .into()
            };
            card.line(ui, &text, 0., 16.);
        } else {
            if !g.extra.is_empty() {
                let pattern = "**{count}** x {prize}";
                let text = number("lng_prizes_additional", n, pattern, pattern, pattern)
                    .replace("{prize}", &literal(&g.extra));
                card.line(ui, &text, 0., 0.);
                let label = tr("lng_prizes_additional_with", "и");
                let job = format_job(label, font, 18., color("windowSubTextFg"));
                card.row(ui, job, 2., 2.);
                if let Some((pos, galley)) = card.lines.last() {
                    card.divider = Some((pos.y + 9., galley.size().x / 2. + 8.))
                }
            }
            let prize = if g.stars > 0 {
                let amount = stars("lng_prizes_credits_about_amount", g.stars);
                if n == 1 {
                    tr(
                        "lng_prizes_credits_about_single",
                        "**{amount}** получит **1** победитель.",
                    )
                    .replace("{amount}", &amount)
                } else {
                    number(
                        "lng_prizes_credits_about",
                        n,
                        "**{amount}** получит {count} победитель.",
                        "**{amount}** получат {count} победителя.",
                        "**{amount}** получат {count} победителей.",
                    )
                    .replace("{amount}", &amount)
                }
            } else {
                number(
                    "lng_prizes_about",
                    n,
                    "**{count}** подписка Telegram Premium {duration}.",
                    "**{count}** подписки Telegram Premium {duration}.",
                    "**{count}** подписок Telegram Premium {duration}.",
                )
                .replace("{duration}", &format!("**{}**", g.duration()))
            };
            card.line(ui, &prize, 0., 0.);
            card.heading(ui, tr("lng_prizes_participants", "Участники"), 16.);
            card.line(ui, &participants(g, app), 0., 6.);
            card.chips(ui, app, &g.channels);
            if !g.countries.is_empty() {
                card.line(ui, &countries(app, &g.countries), 0., 0.);
            }
            card.heading(
                ui,
                tr("lng_prizes_date", "Дата объявления победителей"),
                if g.countries.is_empty() { 6. } else { 16. },
            );
            card.line(ui, &compact_date(g.until), 0., 16.);
        }
        card.button = Rect::from_min_size(pos2(10., card.height), vec2((width - 20.).max(1.), 33.));
        card.height += 33.;
        card
    }
    pub(super) fn show(
        &self,
        ui: &mut egui::Ui,
        app: &App,
        chat: &Chat,
        message: &Message,
        g: &Giveaway,
        top: f32,
        choice: &super::selection::Row,
        actions: &mut Vec<MainAction>,
    ) {
        let origin = pos2(ui.next_widget_position().x - 11., top);
        self.paint(
            ui,
            app,
            (chat.id, message.id),
            origin,
            super::outgoing_layout(chat, message),
            message.local_deleted,
            g,
            choice,
            actions,
        );
    }

    pub(in crate::ui) fn show_log(
        &self,
        ui: &mut egui::Ui,
        app: &mut App,
        key: Key,
        event: i64,
        origin: Pos2,
        g: &Giveaway,
    ) -> bool {
        use crate::telegram::directory::{Destination, PeerTarget};
        let mut actions = Vec::new();
        self.paint(
            ui,
            app,
            key,
            origin,
            false,
            false,
            g,
            &super::selection::Row::default(),
            &mut actions,
        );
        for action in actions {
            match action {
                MainAction::Giveaway(k, req) => request_from(app, k, req, Some(event)),
                MainAction::OpenReactionProfile(id) => {
                    app.open_peer_link(PeerTarget::Id(id), Destination::Profile)
                }
                // Log entries are separate from history, even for an
                // original post in the same channel.
                MainAction::OpenSavedOriginal(chat, msg)
                | MainAction::FollowReply {
                    chat, target: msg, ..
                } => {
                    app.open_saved_original(chat, msg);
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn paint(
        &self,
        ui: &mut egui::Ui,
        app: &App,
        key: Key,
        origin: Pos2,
        outgoing: bool,
        deleted: bool,
        g: &Giveaway,
        choice: &super::selection::Row,
        actions: &mut Vec<MainAction>,
    ) {
        let area = Rect::from_min_size(origin, vec2(self.width, self.height));
        if !ui.is_rect_visible(area) {
            return;
        }
        let shift = origin.to_vec2();
        let state = &app.channel_tools.giveaways;
        let interactive = !choice.active && !app.extras.rendering_shot;
        let enabled = interactive && !deleted && key.1 > 0;
        let now = Instant::now();
        if !self.missing.is_empty()
            && !deleted
            && key.1 > 0
            && !state.peer_retry.get(&key).is_some_and(|&t| t > now)
        {
            actions.push(MainAction::Giveaway(
                key,
                Request::Participants(key.1, self.missing.clone()),
            ));
        }
        let art = g.artwork();
        if let Some(picture) = state.pictures.get(&art) {
            let (size, y) = if art == Artwork::Party {
                (112., 23.)
            } else {
                (140., -2.)
            };
            let rect = Rect::from_center_size(
                origin + vec2(self.width / 2., y + size / 2.),
                Vec2::splat(size),
            );
            picture.paint(ui, app, key, rect, choice.selected);
            let label = if g.stars > 0 {
                g.stars.to_string()
            } else {
                tr("lng_prizes_badge", "×{amount}").replace("{amount}", &g.quantity.to_string())
            };
            let text = ui
                .painter()
                .layout_no_wrap(label, semibold(12.), Color32::WHITE);
            let extra = if g.stars > 0 { 16. } else { 0. };
            let badge = Rect::from_center_size(
                origin + vec2(self.width / 2., 128.),
                vec2(text.size().x + 12. + extra, 20.),
            );
            let bg = if g.stars > 0 {
                "creditsBg3"
            } else if choice.selected {
                if outgoing {
                    "msgFileOutBgSelected"
                } else {
                    "msgFileInBgSelected"
                }
            } else if outgoing {
                "msgFileOutBg"
            } else {
                "msgFileInBg"
            };
            ui.painter().rect_filled(badge.shrink(1.), 10., color(bg));
            if choice.selected && g.stars > 0 {
                ui.painter()
                    .rect_filled(badge.shrink(1.), 10., color("msgStickerOverlay"));
            }
            let outline = match (outgoing, choice.selected) {
                (true, true) => "msgOutBgSelected",
                (false, true) => "msgInBgSelected",
                (true, false) => "msgOutBg",
                (false, false) => "msgInBg",
            };
            ui.painter().rect_stroke(
                badge,
                10.,
                Stroke::new(2., color(outline)),
                egui::StrokeKind::Inside,
            );
            if g.stars > 0 {
                ui.painter().text(
                    badge.left_center() + vec2(6., 0.),
                    Align2::LEFT_CENTER,
                    "★",
                    semibold(13.),
                    Color32::WHITE,
                );
            }
            ui.painter().galley(
                badge.center() + vec2(extra / 2., 0.) - text.size() / 2.,
                text,
                Color32::WHITE,
            );
        } else if !state.picture_retry.get(&art).is_some_and(|&t| t > now) {
            actions.push(MainAction::Giveaway(key, Request::Picture(art)));
        }
        for (pos, line) in &self.lines {
            ui.painter()
                .galley(*pos + shift, line.clone(), color("windowFg"));
        }
        if let Some((y, skip)) = self.divider {
            let x = area.center().x;
            let stroke = Stroke::new(1., color("windowSubTextFg").gamma_multiply(0.5));
            ui.painter()
                .hline(area.left() + 22. ..=x - skip, area.top() + y, stroke);
            ui.painter()
                .hline(x + skip..=area.right() - 22., area.top() + y, stroke);
        }
        let base = ui.scope_id().with(("giveaway", key));
        for chip in &self.chips {
            let r = chip.rect.translate(shift);
            let fg = reply_ink(
                app,
                chip.id,
                peer(app, chip.id).and_then(|c| c.name_color.as_ref()),
                outgoing,
                choice.selected,
            );
            let hit = interactive.then(|| {
                ui.interact(r, base.with(chip.id), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
            });
            ui.painter()
                .rect_filled(r, 16., fill(app, fg, hit.as_ref()));
            let avatar = Rect::from_min_size(r.min, Vec2::splat(32.));
            app.request_avatar(chip.id);
            widgets::avatar(
                ui,
                avatar,
                app.avatar_for(chip.id),
                &chip.text.job.text,
                chip.id,
            );
            ui.painter().galley_with_override_text_color(
                pos2(r.left() + 37., r.center().y - chip.text.size().y / 2.),
                chip.text.clone(),
                fg,
            );
            if hit.is_some_and(|h| h.clicked()) {
                actions.push(MainAction::OpenReactionProfile(chip.id));
            }
        }
        if let Some(result) = &g.results
            && enabled
        {
            for (i, r) in self.link.iter().enumerate() {
                let r = r.translate(shift);
                let response = ui
                    .interact(r, base.with(("link", i)), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if response.hovered() {
                    ui.painter().hline(
                        r.x_range(),
                        r.bottom() - 1.,
                        Stroke::new(1., color("windowActiveTextFg")),
                    );
                }
                if response.clicked() {
                    actions.push(MainAction::reply_link(
                        key.0,
                        key.1,
                        g.channels.first().copied().unwrap_or(key.0),
                        result.launch,
                    ));
                }
            }
        }
        let button = self.button.translate(shift);
        let hit = enabled.then(|| {
            ui.interact(button, base.with("info"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
        });
        ui.painter()
            .rect_filled(button, 5., fill(app, self.fg, hit.as_ref()));
        let label = crate::ui::theme::pixel_text(ui.painter().layout_no_wrap(
            tr("lng_prizes_how_works", "Подробнее").to_uppercase(), semibold(self.font), self.fg,
        ));
        // ViewButton::draw uses integer division for the 33px button's
        // top padding, including the odd pixel below the text.
        let skip = (button.size() - label.size()) / 2.;
        ui.painter().galley(
            button.min + vec2(skip.x.round(), skip.y.floor()), label, self.fg,
        );
        if hit.is_some_and(|h| h.clicked()) {
            actions.push(MainAction::Giveaway(key, Request::Info(key.1)));
        }
    }
}

impl State {
    pub(in crate::ui) fn expects(&self, token: u64) -> bool {
        self.pending.contains_key(&token)
    }
}

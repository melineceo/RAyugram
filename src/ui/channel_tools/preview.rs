//! History-independent thumbnails. A deleted message or welcome template
//! can have exactly the same id as an unrelated item in normal history.
use crate::{
    app::RAyugramApp as App,
    model::{MediaKind, MediaPreview, Message},
    telegram::{
        self, Command,
        channel_tools::{Page, Request},
        stickers::{Item, packs::Reference},
    },
    text::entities::TextWithEntities,
    ui::{
        assets::{self, MenuIcon},
        chats, emoji_panel, media_view, spoiler,
        theme::{color, semibold},
    },
};
use eframe::egui::{self, Align2, Color32, CursorIcon, Id, Rect, Sense, TextureHandle, Vec2, vec2};
use grammers_client::media::Media;
use std::collections::{HashMap, HashSet, VecDeque};

type Key = (i64, bool);
const VISIBLE_DOWNLOADS: usize = 3;
const CACHE_SIZE: usize = 24;

#[derive(Default)]
pub(super) struct View {
    pending: HashMap<u64, Key>,
    images: VecDeque<(Key, Option<TextureHandle>)>,
    revealed: HashSet<Id>,
}
impl View {
    pub(super) fn reset(&mut self) {
        *self = Self::default()
    }
    pub(super) fn expects(&self, token: u64) -> bool {
        self.pending.contains_key(&token)
    }
    pub(super) fn receive(&mut self, app: &mut App, token: u64, result: Result<Page, String>) {
        self.finish(&app.context, app.ayu.streamer_mode, token, result);
    }
    pub(super) fn finish(
        &mut self,
        ctx: &egui::Context,
        hidden: bool,
        token: u64,
        result: Result<Page, String>,
    ) {
        let Some(key) = self.pending.remove(&token) else {
            return;
        };
        if hidden {
            return;
        }
        let image = match result {
            Ok(Page::Preview(im)) => Some(assets::load_image(
                ctx,
                "channel-preview",
                std::sync::Arc::unwrap_or_clone(im),
            )),
            _ => None,
        };
        self.images.push_front((key, image));
        self.images.truncate(CACHE_SIZE);
        ctx.request_repaint();
    }
    pub(super) fn get(
        &mut self,
        app: &mut App,
        chat: i64,
        key: Key,
        source: &Media,
    ) -> Option<&TextureHandle> {
        if let Some(i) = self.images.iter().position(|(k, _)| key == *k) {
            let entry = self.images.remove(i)?;
            self.images.push_front(entry);
            return self.images.front()?.1.as_ref();
        }
        if self.pending.len() < VISIBLE_DOWNLOADS
            && app.worker.is_some()
            && !self.pending.values().any(|k| *k == key)
        {
            let token = app.next_request_id();
            self.pending.insert(token, key);
            app.send(Command::ChannelTools {
                chat,
                token,
                request: Request::Preview(Box::new(source.clone())),
            });
        }
        None
    }
}

pub(super) struct Attachment {
    meta: MediaPreview,
    pub(super) size: Vec2,
}
impl Attachment {
    pub(super) fn new(app: &App, source: &Media, max: f32) -> Option<Self> {
        if app.ayu.streamer_mode {
            return None;
        }
        let meta = telegram::media_preview(source)?;
        if meta.ttl_seconds.is_some() {
            return None;
        }
        let size = chats::media_display_size(max, app, 0, &meta, 0, 90.);
        Some(Self { size, meta })
    }
    pub(super) fn sticker(&self) -> bool {
        self.meta.kind == MediaKind::Sticker
    }
    fn file(&self) -> bool {
        matches!(self.meta.kind, MediaKind::Audio | MediaKind::Document)
    }
    fn draw_file(&self, ui: &egui::Ui, app: &App, rect: Rect) {
        let center = rect.left_center() + vec2(22., 0.);
        let ink = color("msgInServiceFg");
        ui.painter().circle_filled(center, 22., ink);
        assets::paint_icon(
            ui.painter(),
            &app.assets.menu[&MenuIcon::File],
            Rect::from_center_size(center, Vec2::splat(20.)),
            color("historyFileThumbIconFg"),
        );
        let name = self
            .meta
            .file_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(self.meta.kind.label());
        let name = chats::ellipsize(ui, name, semibold(13.), (rect.width() - 55.).max(1.));
        ui.painter().text(
            center + vec2(33., -11.),
            Align2::LEFT_CENTER,
            name,
            semibold(13.),
            color("windowFg"),
        );
        if let Some(n) = self.meta.file_size {
            ui.painter().text(
                center + vec2(33., 11.),
                Align2::LEFT_CENTER,
                crate::media::presentation::format_file_size(n),
                egui::FontId::proportional(13.),
                color("msgInDateFg"),
            );
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint(
        &self,
        ui: &mut egui::Ui,
        app: &mut App,
        cache: &mut View,
        id: Id,
        rect: Rect,
        chat: i64,
        source: &Media,
        text: &TextWithEntities,
        date: i32,
        protected: bool,
        selecting: bool,
    ) -> Option<egui::Response> {
        if !ui.is_rect_visible(rect) || app.ayu.streamer_mode {
            return None;
        }
        let hit = ui
            .interact(rect, id, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let meta = &self.meta;
        let corners = egui::CornerRadius::same(if meta.round {
            (rect.width() * 0.5) as u8
        } else if self.sticker() {
            0
        } else {
            6
        });
        let hidden = meta.spoiler && !cache.revealed.contains(&id);
        if hidden {
            spoiler::image(
                ui.painter(),
                rect,
                corners,
                id,
                meta.blurred_thumbnail.as_deref(),
                1.,
            );
        } else if self.file() {
            self.draw_file(ui, app, rect);
        } else {
            let key = (meta.id, matches!(source, Media::Photo(_)));
            if let Some(texture) = cache.get(app, chat, key, source) {
                chats::paint_rounded_texture(ui.painter(), texture, rect, corners);
            } else if let Some(im) = meta.blurred_thumbnail.as_deref() {
                let texture = spoiler::inline_texture(ui.ctx(), id, im);
                chats::paint_rounded_texture(ui.painter(), &texture, rect, corners);
            } else if cache.images.iter().any(|(k, _)| k == &key) {
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    meta.kind.label(),
                    semibold(13.),
                    color("msgInServiceFg"),
                );
            } else {
                egui::Spinner::new()
                    .paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(28.)));
            }
            if meta.kind == MediaKind::Video {
                assets::paint_icon(
                    ui.painter(),
                    &app.assets.video_play_bg,
                    Rect::from_center_size(rect.center(), Vec2::splat(60.)),
                    Color32::from_black_alpha(127),
                );
                assets::paint_icon(
                    ui.painter(),
                    &app.assets.video_play,
                    Rect::from_center_size(rect.center(), Vec2::splat(36.)),
                    Color32::WHITE,
                );
                if let Some(duration) = meta.duration {
                    let seconds = duration.max(0.).round() as u64;
                    chats::media_badge(
                        ui,
                        if meta.round {
                            rect.left_bottom() + vec2(4., -4.)
                        } else {
                            rect.left_top() + Vec2::splat(4.)
                        },
                        if meta.round {
                            Align2::LEFT_BOTTOM
                        } else {
                            Align2::LEFT_TOP
                        },
                        format!("{:02}:{:02}", seconds / 60, seconds % 60),
                    );
                }
            } else if meta.kind == MediaKind::Gif {
                chats::media_badge(
                    ui,
                    rect.left_top() + Vec2::splat(4.),
                    Align2::LEFT_TOP,
                    "GIF".into(),
                );
            }
        }
        if hit.clicked() && !selecting {
            if hidden {
                cache.revealed.insert(id);
                spoiler::reveal(ui.ctx(), id);
            } else if let Some(geo) = &meta.geo {
                ui.ctx().open_url(egui::OpenUrl::new_tab(geo.map_url()));
            } else if let Media::Sticker(sticker) = source {
                if let Some(reference) = sticker
                    .document
                    .raw
                    .document
                    .clone()
                    .and_then(Item::from_raw)
                    .and_then(|s| Reference::from_item(&s))
                {
                    emoji_panel::packs::open(app, reference, None);
                }
            } else {
                let message = Message {
                    id: 0,
                    media: Some(meta.clone()),
                    no_forwards: protected,
                    edit_forbidden: true,
                    timestamp: i64::from(date),
                    text: text.text.clone(),
                    formatted: text.clone(),
                    ..Default::default()
                };
                media_view::open_detached(app, chat, message, source.clone());
            }
        }
        Some(hit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{telegram::TelegramHandle, text::entities::TextWithEntities};
    use eframe::egui::{Event, Modifiers, PointerButton, Pos2};
    use grammers_tl_types::types as t;
    fn photo(id: i64, protected: bool, ttl: Option<i32>) -> Media {
        let raw = t::MessageMediaPhoto {
            photo: Some(
                t::Photo {
                    id,
                    date: 1710000000,
                    has_stickers: false,
                    dc_id: 2,
                    access_hash: 13,
                    file_reference: vec![1],
                    sizes: vec![
                        t::PhotoSize {
                            r#type: "m".into(),
                            w: 300,
                            h: 180,
                            size: 3000,
                        }
                        .into(),
                    ],
                    video_sizes: None,
                }
                .into(),
            ),
            spoiler: protected,
            ttl_seconds: ttl,
            live_photo: false,
            video: None,
        };
        Media::from_raw(raw.into()).unwrap()
    }

    #[test]
    fn hidden_media_waits_for_reveal_and_never_requests_a_history_id() {
        let chat = -5552877549;
        let ctx = egui::Context::default();
        let mut app = App::isolated(&ctx);
        app.chats.push(crate::app::test_dialog(chat));
        app.selected_chat = Some(chat);
        let (worker, mut rx) = TelegramHandle::capture();
        app.worker = Some(worker);
        let raw = photo(15, true, None);
        let mut v = View::default();
        assert!(Attachment::new(&app, &photo(17, false, Some(1)), 380.).is_none());
        app.ayu.streamer_mode = true;
        assert!(Attachment::new(&app, &raw, 380.).is_none());
        app.ayu.streamer_mode = false;
        let picture = Attachment::new(&app, &raw, 380.).unwrap();
        let pos = egui::pos2(112., 95.);
        let frame = |app: &mut App, v: &mut View, events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(500., 500.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    picture.paint(
                        ui,
                        app,
                        v,
                        Id::unique("image"),
                        Rect::from_min_size(egui::pos2(10., 10.), picture.size),
                        chat,
                        &raw,
                        &TextWithEntities::plain("Подпись"),
                        1710000000,
                        true,
                        false,
                    );
                },
            );
            out.textures_delta.clear();
        };
        frame(&mut app, &mut v, vec![Event::PointerMoved(pos)]);
        assert!(rx.try_recv().is_err());
        let click = |app: &mut App, v: &mut View| {
            for pressed in [true, false] {
                frame(
                    app,
                    v,
                    vec![Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Modifiers::NONE,
                    }],
                );
            }
            frame(app, v, vec![]);
        };
        click(&mut app, &mut v);
        let Command::ChannelTools {
            request: Request::Preview(_),
            token,
            ..
        } = rx.try_recv().unwrap()
        else {
            panic!("expected thumbnail")
        };
        assert!(v.expects(token) && rx.try_recv().is_err());
        v.receive(
            &mut app,
            token,
            Ok(Page::Preview(std::sync::Arc::new(image::RgbaImage::new(
                64, 64,
            )))),
        );
        click(&mut app, &mut v);
        let Command::LoadViewerMedia {
            detached: Some(file),
            message: 0,
            media: 15,
            cacheable: false,
            ..
        } = rx.try_recv().unwrap()
        else {
            panic!("not a detached viewer")
        };
        assert_eq!(telegram::media_preview(&file).unwrap().id, 15);
        assert!(rx.try_recv().is_err());
        assert!(!app.media_viewer.as_ref().unwrap().can_copy(&app));
        assert!(app.histories.is_empty());
    }
    #[test]
    fn thumbnails_bound_concurrent_requests_and_discard_stale_replies() {
        let ctx = egui::Context::default();
        let mut app = App::isolated(&ctx);
        let (worker, mut rx) = TelegramHandle::capture();
        app.worker = Some(worker);
        let mut cache = View::default();
        for id in 1..50 {
            cache.get(&mut app, -77, (id, true), &photo(id, false, None));
        }
        assert_eq!(cache.pending.len(), VISIBLE_DOWNLOADS);
        let Command::ChannelTools { token, .. } = rx.try_recv().unwrap() else {
            panic!("expected preview")
        };
        cache.reset();
        cache.receive(
            &mut app,
            token,
            Ok(Page::Preview(std::sync::Arc::new(image::RgbaImage::new(
                64, 64,
            )))),
        );
        assert!(cache.images.is_empty());
    }
}

use crate::ui::theme::color as palette_color;
use crate::{
    app::RAyugramApp,
    model::CHAT_PREVIEW_SIDE,
    telegram::{
        Command,
        saved::{Cursor, Item, Page, Request, Source},
    },
    ui::{theme::semibold, widgets},
};
use eframe::egui::{self, Align, Align2, FontId, Rect, Sense, Vec2};
use std::collections::HashSet;

#[derive(Default)]
pub struct State {
    pub open: bool,
    pub side: bool,
    sources: Vec<Source>,
    more_sources: Option<Cursor>,
    sources_loaded: bool,
    source: Option<i64>,
    items: Vec<Item>,
    before: Option<i32>,
    history_loaded: bool,
    pending: Option<u64>,
    error: Option<String>,
    anchor: Option<i32>,
}

impl State {
    pub fn media_id(&self, id: i32) -> Option<i64> {
        if !self.open {
            return None;
        }
        self.items
            .iter()
            .find(|m| m.id == id)?
            .attachment
            .as_ref()
            .map(|m| m.id)
    }
    pub fn apply(&mut self, request: u64, result: Result<Page, String>) {
        if self.pending != Some(request) || !self.open {
            return;
        }
        self.pending = None;
        match result {
            Ok(Page::Sources { rows, next }) if self.source.is_none() => {
                let mut known = self.sources.iter().map(|s| s.id).collect::<HashSet<_>>();
                self.sources
                    .extend(rows.into_iter().filter(|s| known.insert(s.id)));
                self.more_sources = next;
                self.sources_loaded = true;
            }
            Ok(Page::History { source, rows, next }) if self.source == Some(source) => {
                let mut known = self.items.iter().map(|m| m.id).collect::<HashSet<_>>();
                if self.history_loaded {
                    self.anchor = self.items.first().map(|m| m.id);
                }
                self.items
                    .extend(rows.into_iter().filter(|m| known.insert(m.id)));
                self.items.sort_by_key(|m| m.id);
                self.before = next;
                self.history_loaded = true;
            }
            Err(e) => self.error = Some(e),
            _ => {}
        }
    }
    fn select(&mut self, id: Option<i64>) {
        self.source = id;
        self.pending = None;
        self.error = None;
        self.items.clear();
        self.before = None;
        self.history_loaded = false;
        self.anchor = None;
    }
}
pub(crate) fn open(app: &mut RAyugramApp) {
    app.saved = State {
        open: true,
        ..Default::default()
    };
}

pub(crate) fn toggle_side(app: &mut RAyugramApp) {
    if app.saved.open && app.saved.side {
        app.saved = State::default();
    } else {
        open(app);
        app.saved.side = true;
    }
}
pub fn show(ui: &mut egui::Ui, app: &mut RAyugramApp, chat_id: i64) -> bool {
    if !app.saved.open || chat_id != app.account.id {
        return false;
    }
    let mut state = std::mem::take(&mut app.saved);
    let mut request = None;
    let mut jump = None;
    let mut selected = None;
    let mut back = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    let source = state.sources.iter().find(|s| Some(s.id) == state.source);
    egui::Panel::top("saved-source-header")
        .exact_size(54.0)
        .frame(egui::Frame::new().fill(palette_color("windowBg")))
        .show(ui, |ui| {
            let bar = ui.available_rect_before_wrap();
            let button = Rect::from_min_size(bar.min, Vec2::new(60., 54.));
            if widgets::info_back(ui, button, ui.scope_id().with("saved-back")).clicked() {
                back = true;
            }
            let title = source.map_or("Избранное", |s| app.display_text(&s.title));
            let (title, _) = super::appearance::elided_text(
                ui,
                title,
                semibold(14.),
                palette_color("windowBoldFg"),
                bar.right() - button.right() - 16.,
            );
            let x = button.right();
            if source.is_some() {
                ui.painter().text(
                    egui::pos2(x, bar.center().y),
                    Align2::LEFT_CENTER,
                    title,
                    semibold(14.),
                    palette_color("windowBoldFg"),
                );
            } else {
                ui.painter().text(
                    egui::pos2(x, bar.top() + 8.),
                    Align2::LEFT_TOP,
                    title,
                    semibold(14.),
                    palette_color("windowBoldFg"),
                );
                let count = state.sources.len();
                let subtitle = if count == 0 && !state.sources_loaded {
                    "Загрузка…".into()
                } else {
                    format!(
                        "{count} {}",
                        super::chats::plural_ru(count as i32, "чат", "чата", "чатов")
                    )
                };
                ui.painter().text(
                    egui::pos2(x, bar.top() + 28.),
                    Align2::LEFT_TOP,
                    subtitle,
                    FontId::proportional(13.),
                    palette_color("windowSubTextFg"),
                );
            }
        });
    if back {
        if state.source.is_some() {
            state.select(None);
        } else {
            state.open = false;
        }
        app.saved = state;
        return true;
    }
    if state.pending.is_some() {
        ui.spinner();
    }
    if let Some(error) = &state.error {
        ui.colored_label(ui.visuals().error_fg_color, error);
        if ui.button("Повторить").clicked() {
            request = source
                .map(|s| Request::History {
                    source: s.id,
                    peer: s.peer.clone(),
                    before: state.before.unwrap_or_default(),
                })
                .or_else(|| Some(Request::Sources(state.more_sources.clone())));
        }
    }
    if let Some(source) = source {
        if !state.history_loaded && state.pending.is_none() && state.error.is_none() {
            request = Some(Request::History {
                source: source.id,
                peer: source.peer.clone(),
                before: 0,
            });
        }
        let area = crate::ui::scroll::vertical(ui, ("saved-source-history", source.id), true).show(
            ui,
            |ui| {
                if let Some(before) = state.before
                    && ui
                        .add_enabled(
                            state.pending.is_none(),
                            egui::Button::new("Загрузить более ранние сообщения"),
                        )
                        .clicked()
                {
                    request = Some(Request::History {
                        source: source.id,
                        peer: source.peer.clone(),
                        before,
                    });
                }
                if state.history_loaded && state.items.is_empty() {
                    ui.label("В этом чате нет сохранённых сообщений.");
                }
                for item in &state.items {
                    ui.add_space(4.0);
                    let response = egui::Frame::new()
                        .fill(palette_color("windowBg"))
                        .corner_radius(10)
                        .inner_margin(8)
                        .show(ui, |ui| {
                            ui.set_max_width((ui.available_width() - 24.0).clamp(60.0, 420.0));
                            if let Some(sender) = &item.sender {
                                ui.label(
                                    egui::RichText::new(app.display_text(sender))
                                        .font(semibold(13.0)),
                                );
                            }
                            if let Some(media) = item.attachment.as_ref().filter(|m| {
                                !app.ayu.streamer_mode
                                    && !m.spoiler
                                    && m.ttl_seconds.is_none()
                                    && matches!(
                                        m.kind,
                                        crate::model::MediaKind::Photo
                                            | crate::model::MediaKind::Gif
                                            | crate::model::MediaKind::Video
                                            | crate::model::MediaKind::Sticker
                                    )
                            }) {
                                let size = Vec2::new(
                                    media.width.max(1) as f32,
                                    media.height.max(1) as f32,
                                );
                                let scale = (ui.available_width().min(430.0) / size.x)
                                    .min(430.0 / size.y)
                                    .min(1.0);
                                let (rect, _) =
                                    ui.allocate_exact_size(size * scale, Sense::hover());
                                if ui.is_rect_visible(rect) {
                                    let key = (chat_id, item.id);
                                    if let Some(content) = app.media_content.get(&key) {
                                        let (texture, delay) = content.current_frame();
                                        egui::Image::new(texture)
                                            .corner_radius(8)
                                            .paint_at(ui, rect);
                                        if let Some(delay) = delay {
                                            ui.ctx().request_repaint_after(delay);
                                        }
                                        app.touch_media(key);
                                    } else {
                                        ui.painter().text(
                                            rect.center(),
                                            Align2::CENTER_CENTER,
                                            media.kind.label(),
                                            FontId::proportional(13.0),
                                            palette_color("windowSubTextFg"),
                                        );
                                        if !app.failed_media.contains(&key) {
                                            app.load_media(chat_id, item.id, media.id);
                                        }
                                    }
                                }
                            } else if let Some(media) = &item.media {
                                ui.horizontal(|ui| {
                                    if !app.ayu.streamer_mode
                                        && let Some(thumb) = &item.thumbnail
                                    {
                                        let id =
                                            ui.scope_id().with(("saved-thumb", chat_id, item.id));
                                        let cached =
                                            ui.data(|d| d.get_temp::<egui::TextureHandle>(id));
                                        let texture = cached.unwrap_or_else(|| {
                                            let texture = ui.ctx().load_texture(
                                                "saved-thumbnail",
                                                egui::ColorImage::from_rgba_unmultiplied(
                                                    [CHAT_PREVIEW_SIDE; 2],
                                                    &thumb.pixels,
                                                ),
                                                egui::TextureOptions::LINEAR,
                                            );
                                            ui.data_mut(|d| d.insert_temp(id, texture.clone()));
                                            texture
                                        });
                                        ui.add(
                                            egui::Image::new(&texture)
                                                .fit_to_exact_size(Vec2::splat(20.0)),
                                        );
                                    }
                                    ui.label(app.display_text(media.trim_matches(&['[', ']'][..])));
                                });
                            }
                            if !item.body.text.is_empty() {
                                let masked = crate::text::entities::TextWithEntities::plain("…");
                                let body = if app.ayu.streamer_mode {
                                    &masked
                                } else {
                                    &item.body
                                };
                                let galley = crate::ui::rich_text::galley(
                                    ui,
                                    body,
                                    palette_color("windowFg"),
                                    ui.available_width(),
                                    false,
                                    13.0 * f32::from(app.appearance.text_scale_percent) / 100.0,
                                );
                                let (rect, _) =
                                    ui.allocate_exact_size(galley.size(), Sense::hover());
                                super::spoiler::cover(ui.painter(),rect.min,&galley,body,palette_color("windowSubTextFg"),None);
                                ui.painter()
                                    .galley(rect.min, galley, palette_color("windowFg"));
                            }
                            ui.label(
                                egui::RichText::new(crate::model::format_message_time(i64::from(
                                    item.date,
                                )))
                                .size(11.0)
                                .color(palette_color("windowSubTextFg")),
                            );
                        })
                        .response;
                    if state.anchor == Some(item.id) {
                        ui.scroll_to_rect(response.rect, Some(Align::TOP));
                        state.anchor = None;
                    }
                    if ui
                        .interact(
                            response.rect,
                            egui::Id::unique(("open-saved-item", chat_id, item.id)),
                            Sense::click(),
                        )
                        .on_hover_text("Показать в Избранном")
                        .clicked()
                    {
                        jump = Some(item.id);
                    }
                }
            },
        );
        crate::ui::scroll::overlay(ui, &area, crate::ui::scroll::Kind::History);
    } else {
        if !state.sources_loaded && state.pending.is_none() && state.error.is_none() {
            request = Some(Request::Sources(None));
        }
        let area = crate::ui::scroll::vertical(ui, "saved-sources", false).show(ui, |ui| {
            if state.sources_loaded && state.sources.is_empty() {
                ui.label("Нет сохранённых чатов.");
            }
            for row in &state.sources {
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 60.0), Sense::click());
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                if response.hovered() {
                    ui.painter()
                        .rect_filled(rect, 0.0, palette_color("dialogsBgOver"));
                }
                let title = app.display_text(&row.title);
                if !app.ayu.streamer_mode {
                    app.request_avatar(row.id);
                }
                let avatar =
                    Rect::from_min_size(rect.min + Vec2::new(10.0, 8.0), Vec2::splat(44.0));
                widgets::avatar(
                    ui,
                    avatar,
                    if app.ayu.streamer_mode {
                        None
                    } else if row.id == app.account.id {
                        Some(&app.assets.saved)
                    } else {
                        app.avatars.get(&row.id)
                    },
                    title,
                    row.id,
                );
                let date =
                    crate::model::format_list_time(i64::from(row.date), chrono::Local::now());
                let available = (rect.width() - 150.0).max(10.0);
                let (title, _) = crate::ui::appearance::elided_text(
                    ui,
                    title,
                    semibold(14.0),
                    palette_color("windowFg"),
                    available,
                );
                ui.painter().text(
                    rect.min + Vec2::new(66.0, 8.0),
                    Align2::LEFT_TOP,
                    title,
                    semibold(14.0),
                    palette_color("windowFg"),
                );
                ui.painter().text(
                    rect.right_top() + Vec2::new(-10.0, 9.0),
                    Align2::RIGHT_TOP,
                    date,
                    FontId::proportional(12.0),
                    palette_color("windowSubTextFg"),
                );
                let (preview, _) = crate::ui::appearance::elided_text(
                    ui,
                    app.display_text(&row.preview),
                    FontId::proportional(13.0),
                    palette_color("windowSubTextFg"),
                    (rect.width() - 100.0).max(10.0),
                );
                ui.painter().text(
                    rect.min + Vec2::new(66.0, 32.0),
                    Align2::LEFT_TOP,
                    preview,
                    FontId::proportional(13.0),
                    palette_color("windowSubTextFg"),
                );
                if row.pinned {
                    crate::ui::paint_icon(
                        ui.painter(),
                        &app.assets.pinned,
                        Rect::from_min_size(
                            rect.right_bottom() - Vec2::new(25.0, 24.0),
                            Vec2::splat(14.0),
                        ),
                        palette_color("windowSubTextFg"),
                    );
                }
                if response.clicked() {
                    selected = Some(row.id);
                }
            }
            if let Some(next) = &state.more_sources
                && ui
                    .add_enabled(state.pending.is_none(), egui::Button::new("Загрузить ещё"))
                    .clicked()
            {
                request = Some(Request::Sources(Some(next.clone())));
            }
        });
        crate::ui::scroll::overlay(ui, &area, crate::ui::scroll::Kind::History);
    }
    if let Some(id) = selected {
        state.select(Some(id));
    }
    if let Some(request) = request {
        let id = app.next_request_id();
        state.pending = Some(id);
        state.error = None;
        app.send(Command::SavedPage {
            account: app.account.id,
            generation: app.auth_generation,
            id,
            request,
        });
    }
    if let Some(id) = jump {
        state = State::default();
        app.open_search_message(chat_id, id);
    }
    app.saved = state;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(id: i32) -> Item {
        Item {
            id,
            date: id,
            sender: None,
            body: crate::text::entities::TextWithEntities::plain(format!("Заметка {id}")),
            media: None,
            attachment: None,
            raw_media: None,
            thumbnail: None,
        }
    }
    fn source(id: i64) -> Source {
        Source {
            deleted: false,
            id,
            title: id.to_string(),
            peer: grammers_tl_types::enums::InputPeer::PeerSelf,
            pinned: false,
            top_message: 0,
            unread: false,
            short_title: None,
            date: 0,
            preview: String::new(),
            avatar_peer: None,
        }
    }
    #[test]
    fn saved_item_click_opens_its_parent_history_without_merging_pages() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.account.id = 42;
        app.selected_chat = Some(42);
        app.saved = State {
            open: true,
            sources: vec![source(77)],
            source: Some(77),
            history_loaded: true,
            items: vec![item(10)],
            ..Default::default()
        };
        let mut frame = |events: Vec<egui::Event>| {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(520.0, 600.0),
                )),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw, |ui| {
                show(ui, &mut app, 42);
            });
            output.textures_delta.clear();
        };
        frame(vec![]);
        frame(vec![]);
        let point = ctx
            .read_response(egui::Id::unique(("open-saved-item", 42i64, 10i32)))
            .unwrap()
            .rect
            .center();
        for pressed in [true, false] {
            frame(vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        assert!(!app.saved.open);
        assert_eq!(app.selected_chat, Some(42));
        assert!(app.message(77, 10).is_none() && app.message(42, 10).is_none());
        assert!(app.loading_messages.contains(&42));
    }

    #[test]
    fn saved_pages_keep_sources_separate_and_ignore_overlapping_results() {
        let mut s = State {
            open: true,
            pending: Some(1),
            ..Default::default()
        };
        s.apply(
            1,
            Ok(Page::Sources {
                rows: vec![source(11), source(11), source(12)],
                next: None,
            }),
        );
        assert_eq!(s.sources.len(), 2);
        s.select(Some(11));
        s.pending = Some(2);
        s.apply(
            2,
            Ok(Page::History {
                source: 11,
                rows: vec![item(8), item(7)],
                next: Some(7),
            }),
        );
        s.pending = Some(3);
        s.apply(
            3,
            Ok(Page::History {
                source: 11,
                rows: vec![item(7), item(5)],
                next: None,
            }),
        );
        assert_eq!(
            s.items.iter().map(|i| i.id).collect::<Vec<_>>(),
            vec![5, 7, 8]
        );
        assert_eq!(s.anchor, Some(7));
        s.select(Some(12));
        s.pending = Some(4);
        s.apply(
            3,
            Ok(Page::History {
                source: 11,
                rows: vec![item(9)],
                next: None,
            }),
        );
        assert!(s.items.is_empty());
        assert_eq!(s.pending, Some(4));
        s.apply(4, Err("Ошибка сети".into()));
        assert!(s.error.is_some() && s.pending.is_none());
        s.select(None);
        assert!(s.items.is_empty() && s.sources_loaded && s.sources.len() == 2);
    }
}

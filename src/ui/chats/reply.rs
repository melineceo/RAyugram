use std::{borrow::Cow, time::Duration};

use eframe::egui::{self, Align2, FontId, Rect, Sense, Vec2, pos2, vec2};

use super::{MainAction, RAyugramApp, palette_color, semibold};
use crate::{
    model::{Chat, ChatKind, MediaKind, MediaPreview, Message, ReplyTo},
    text::entities::TextWithEntities,
    ui::{assets, rich_text, theme},
};

const PREVIEW_SIDE: f32 = 32.;
const PREVIEW_LEFT: f32 = 3. + 7.; // outline and historyReplyPreviewMargin.left()
const REPLY_MARGIN: f32 = 2.;
const LINE: f32 = 18.;
const REPLY_BODY: f32 = 2. + LINE + LINE + 2.;
pub(in crate::ui) const LOG_HEIGHT: f32 = REPLY_BODY + 2. * REPLY_MARGIN;
const PREVIEW_RIGHT: f32 = 4.;
const TEXT_LEFT: f32 = 11.;
const BUTTON_HEIGHT: f32 = 20.;
const BUTTON_LINGER: f64 = 0.3;

pub(in crate::ui) struct LogTarget<'a> {
    pub title: &'a str,
    pub text: Cow<'a, TextWithEntities>,
    pub color: egui::Color32,
    pub palette: Option<&'a crate::model::PeerNameColor>,
    pub own: bool,
    pub pattern: Option<i64>,
    pub giveaway: bool,
}

pub(super) struct Preview<'a> {
    log_target: Option<LogTarget<'a>>,
    reply: &'a ReplyTo,
    source: i64,
    original: Option<&'a Message>,
    image: Option<&'a MediaPreview>,
    request: bool,
    missing: bool,
}

impl<'a> Preview<'a> {
    pub(super) fn new(app: &'a RAyugramApp, chat: &Chat, message: &'a Message) -> Option<Self> {
        Some(Self::for_target(app, chat, message.reply_to.as_ref()?))
    }

    fn for_target(app: &'a RAyugramApp, chat: &Chat, reply: &'a ReplyTo) -> Self {
        let source = reply.peer_id.unwrap_or(chat.id);
        let key = (source, reply.message_id);
        let cached = app.reply_previews.get(&key);
        let fetched = cached.and_then(Option::as_ref);
        let original = app
            .message(source, reply.message_id)
            .or_else(|| fetched.map(|item| &item.message));
        let image = original.and_then(|message| image_for(message, app.ayu.streamer_mode));
        let request = cached.is_none() && !app.loading_replies.contains(&key) && original.is_none();
        Self {
            log_target: None,
            reply,
            source,
            original,
            image,
            request,
            missing: cached.is_some(),
        }
    }

    fn source_chat<'b>(&self, app: &'b RAyugramApp, chat: &'b Chat) -> Option<&'b Chat> {
        if self.source == chat.id {
            Some(chat)
        } else {
            app.chats
                .iter()
                .chain(&app.archived_chats)
                .find(|peer| peer.id == self.source)
        }
    }

    fn title<'b>(&'b self, app: &'b RAyugramApp, source_chat: Option<&'b Chat>) -> &'b str {
        self.log_target
            .as_ref()
            .map(|t| t.title)
            .or_else(|| {
                self.original
                    .and_then(|original| {
                        source_chat
                            .and_then(|source| super::sender_title(app, source, original))
                            .or(original.sender.as_deref())
                    })
                    .or_else(|| {
                        source_chat
                            .filter(|source| source.broadcast)
                            .map(|source| app.chat_display_title(source))
                    })
            })
            .unwrap_or("Ответ на сообщение")
    }

    fn body<'b>(&'b self, app: &'b RAyugramApp) -> Cow<'b, TextWithEntities> {
        self.reply.quote_text.as_deref().map_or_else(
            || {
                if let Some(target) = &self.log_target {
                    return Cow::Borrowed(target.text.as_ref());
                }
                self.original.map_or_else(
                    || {
                        Cow::Owned(TextWithEntities::plain(if self.missing {
                            "Сообщение недоступно"
                        } else {
                            "Загрузка сообщения…"
                        }))
                    },
                    |original| preview_body(app, original),
                )
            },
            |quote| {
                Cow::Owned(if app.ayu.streamer_mode {
                    TextWithEntities::plain(app.display_text(quote))
                } else {
                    TextWithEntities {
                        text: quote.to_owned(),
                        entities: self.reply.quote_entities.clone(),
                    }
                })
            },
        )
    }

    fn quoted(&self) -> bool {
        self.reply.manual_quote
            && self
                .reply
                .quote_text
                .as_ref()
                .is_some_and(|s| !s.is_empty())
    }

    fn giveaway(&self, app: &RAyugramApp) -> bool {
        !app.ayu.streamer_mode
            && self.reply.quote_text.is_none()
            && (self.original.is_some_and(|m| m.giveaway.is_some())
                || self
                    .log_target
                    .as_ref()
                    .is_some_and(|target| target.giveaway))
    }

    // Reply::updateName / st::historyReplyPadding. Only the signature text
    // is limited to maxSignatureSize. Long sender names may need more room.
    pub(super) fn optimal_width(
        &self,
        ui: &egui::Ui,
        app: &RAyugramApp,
        chat: &Chat,
        message: &Message,
    ) -> f32 {
        let fg = palette_color("windowFg");
        let measure = |s: &str| {
            theme::label_width(&ui.painter().layout_no_wrap(
                s.replace(['\r', '\n'], " "),
                semibold(13.),
                fg,
            ))
        };
        let body = self.body(app);
        let text = measure_body(ui, &body, fg);
        let body = if text.elided {
            MAX_SIGNATURE
        } else {
            theme::label_width(&text).min(MAX_SIGNATURE)
        } + if self.giveaway(app) { 19. } else { 0. };
        let name = if self.original.is_none() && self.missing {
            0.
        } else {
            let title = self.title(app, self.source_chat(app, chat));
            measure(app.display_text(title))
                + 30.
                + original_forward_name(app, message, self.original)
                    .map_or(0., |author| 17. + measure(author))
                + if self.quoted() {
                    quote_icon(ui).1.x
                } else {
                    0.
                }
        };
        let left = if self.image.is_some() {
            PREVIEW_LEFT + PREVIEW_SIDE + PREVIEW_RIGHT
        } else {
            TEXT_LEFT
        };
        (left + name.max(body) + 6.).ceil()
    }

    pub(super) fn height(&self) -> f32 {
        LOG_HEIGHT
    }

    pub(super) fn show(
        &self,
        ui: &mut egui::Ui,
        app: &RAyugramApp,
        chat: &Chat,
        message: &Message,
        width: f32,
        actions: &mut Vec<MainAction>,
    ) {
        // Reply::height includes both outer margins, instead of a generic
        // item gap. Restore the previous layout before rendering the body.
        let gap = ui.spacing().item_spacing.y;
        if ui.min_rect().height() > 0. {
            ui.add_space(-gap);
        }
        ui.spacing_mut().item_spacing.y = 0.;
        ui.add_space(REPLY_MARGIN);
        self.render(ui, app, chat, Some(message), width, None, actions);
        ui.add_space(REPLY_MARGIN);
        ui.spacing_mut().item_spacing.y = gap;
    }

    fn render(
        &self,
        ui: &mut egui::Ui,
        app: &RAyugramApp,
        chat: &Chat,
        message: Option<&Message>,
        width: f32,
        service_selected: Option<bool>,
        actions: &mut Vec<MainAction>,
    ) {
        let (rect, response) =
            ui.allocate_exact_size(vec2(width.max(1.), REPLY_BODY), Sense::click());
        if !ui.is_rect_visible(rect) {
            return;
        }
        if self.request {
            actions.push(MainAction::LoadReply(self.source, self.reply.message_id));
        }
        let source_chat = self.source_chat(app, chat);
        let title = self.title(app, source_chat);
        let outgoing = message.is_some_and(|m| super::outgoing_layout(chat, m));
        let (accent, palette, own, pattern) = if let Some(target) = &self.log_target {
            (target.color, target.palette, target.own, target.pattern)
        } else {
            let sender = self.original.and_then(|m| m.sender_id);
            let own = sender == Some(app.account.id)
                || self
                    .original
                    .is_some_and(|m| m.outgoing && sender.is_none())
                    && source_chat.is_some_and(|c| !c.broadcast);
            let palette = self
                .original
                .and_then(|m| m.sender_name_color.as_ref())
                .or_else(|| {
                    source_chat
                        .filter(|c| sender == Some(c.id) || (sender.is_none() && c.broadcast))
                        .and_then(|c| c.name_color.as_ref())
                });
            let accent = if outgoing {
                palette_color("msgOutReplyBarColor")
            } else if let Some((original, source)) = self.original.zip(source_chat) {
                super::sender_name_color(app, source, original)
            } else {
                palette
                    .and_then(|p| {
                        app.name_color
                            .peer_color(p, crate::ui::name_color::is_dark())
                    })
                    .unwrap_or_else(|| palette_color("msgInServiceFg"))
            };
            (
                accent,
                palette,
                own,
                self.original.and_then(|m| m.sender_background_emoji),
            )
        };
        let pattern = pattern
            .or_else(|| {
                own.then(|| app.name_color.account_background_emoji())
                    .flatten()
            })
            .filter(|_| !app.ayu.streamer_mode && !app.ayu.simple_quotes_and_replies);
        if let Some(id) = pattern {
            actions.push(MainAction::VisibleInlineEmoji(id));
        }
        let quote = self.quoted();
        let colors = app.name_color.reply_colors(palette, own);
        let painter = ui.painter_at(rect);
        let service = service_selected.is_some();
        let accent = if let Some(selected) = service_selected {
            painter.rect_filled(
                rect,
                5.,
                palette_color(if selected {
                    "msgServiceBgSelected"
                } else {
                    "msgServiceBg"
                }),
            );
            palette_color("msgImgReplyBarColor")
        } else {
            accent
        };
        super::web_page::paint_reply_style(
            &painter,
            app,
            rect,
            accent,
            outgoing || service,
            &colors,
            pattern,
            quote,
            service,
        );
        let icon_skip = if quote {
            let (icon, size) = quote_icon(ui);
            assets::paint_icon(
                &painter,
                &icon,
                Rect::from_min_size(rect.right_top() + vec2(-4. - size.x, 4.), size),
                accent,
            );
            size.x
        } else {
            0.
        };
        let mut left = rect.left() + TEXT_LEFT;
        if let Some(image) = self
            .image
            .filter(|_| width > PREVIEW_LEFT + PREVIEW_SIDE + PREVIEW_RIGHT)
        {
            let tile =
                Rect::from_min_size(rect.min + vec2(PREVIEW_LEFT, 4.), Vec2::splat(PREVIEW_SIDE));
            paint_thumbnail(
                ui,
                app,
                self.source,
                self.reply.message_id,
                image,
                tile,
                actions,
            );
            left = tile.right() + PREVIEW_RIGHT;
        }
        let text_width = (rect.right() - left - 6.).max(0.);
        let top = rect.top() + 2.;
        let author = message.and_then(|m| original_forward_name(app, m, self.original));
        paint_title(
            ui,
            &painter,
            pos2(left, top),
            (text_width - icon_skip).max(0.),
            app.display_text(title),
            author,
            accent,
        );
        let body = self.body(app);
        let body_ink = palette_color(if service { "msgServiceFg" } else { "windowFg" });
        let mut text_width = text_width;
        if self.giveaway(app) {
            let skip = super::giveaway::mini(ui, pos2(left, top + LINE), body_ink);
            left += skip;
            text_width = (text_width - skip).max(0.);
        }
        let line = draw_body(ui, &body, body_ink, text_width);
        crate::ui::spoiler::cover(
            &painter,
            pos2(left, top + LINE),
            &line,
            &body,
            body_ink,
            None,
        );
        painter.galley(pos2(left, top + LINE), line, body_ink);
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            let topic = self.original.and_then(|original| original.forum_topic_id);
            actions.push(match topic {
                Some(topic)
                    if source_chat.is_some_and(|source| source.forum || source.community) =>
                {
                    MainAction::OpenForumMessage(self.source, topic, self.reply.message_id)
                }
                _ => MainAction::reply_link(
                    chat.id,
                    message.map_or(0, |m| m.id),
                    self.source,
                    self.reply.message_id,
                ),
            });
        }
    }
}

const MAX_SIGNATURE: f32 = 144.;

fn measure_body(
    ui: &egui::Ui,
    body: &TextWithEntities,
    ink: egui::Color32,
) -> std::sync::Arc<egui::Galley> {
    // Small, single-row runs are measured before eliding. Otherwise a
    // fractional glyph advance can make a line elide inside its own width.
    // Keep the one-line bound when the original is long.
    let limit = if body.text.len() <= 384 {
        f32::INFINITY
    } else {
        MAX_SIGNATURE
    };
    rich_text::preview_galley(ui, body, ink, limit)
}

fn draw_body(
    ui: &egui::Ui,
    body: &TextWithEntities,
    ink: egui::Color32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    if body.text.len() <= 384 {
        let text = measure_body(ui, body, ink);
        if theme::label_width(&text) <= width {
            return theme::pixel_text(text);
        }
    }
    theme::pixel_text(rich_text::preview_galley(ui, body, ink, width))
}

// UnwrappedMedia::countCurrentSize and drawSurrounding. The date can
// share the space beside a sticker with its reply. A narrow viewport
// moves the panel above the media and keeps it on the sender's side.
pub(super) struct Surrounding {
    pub width: f32,
    media: Rect,
    panel: Rect,
    height: f32,
}

impl Surrounding {
    pub(super) fn new(
        media: Vec2,
        available: f32,
        preferred: f32,
        date: Vec2,
        right: bool,
    ) -> Self {
        const GAP: f32 = 6.;
        // UnwrappedMedia::surroundingInfo retains topicButtonSkip when
        // the panel is the first item, even if there is no topic button.
        const TOP: f32 = 3.;
        let surrounding = TOP + REPLY_BODY;
        let extra = GAP + preferred.max(date.x);
        let width = (media.x + extra).min(available).max(media.x);
        let above = media.x + extra.min(GAP + super::bubble::MSG_MIN_WIDTH / 2.) > width;
        let panel_width = if above {
            (width - GAP).min(extra)
        } else {
            width - media.x - GAP
        }
        .max(1.);
        let height = if above {
            media.y + surrounding + super::MSG_MARGIN_BOTTOM
        } else {
            media
                .y
                .max(surrounding + if date.y > 0. { date.y + 4. } else { 0. })
        };
        let panel_x = if above {
            if right { width - panel_width } else { 0. }
        } else if right {
            0.
        } else {
            media.x + GAP
        };
        let media_x = if right { width - media.x } else { 0. };
        let media_y = if above || !right {
            height - media.y
        } else {
            0.
        };
        Self {
            width,
            height,
            panel: Rect::from_min_size(pos2(panel_x, TOP), vec2(panel_width, REPLY_BODY)),
            media: Rect::from_min_size(pos2(media_x, media_y), media),
        }
    }

    pub(super) fn show(
        &self,
        ui: &mut egui::Ui,
        app: &RAyugramApp,
        chat: &Chat,
        message: &Message,
        preview: &Preview<'_>,
        selected: bool,
        actions: &mut Vec<MainAction>,
    ) -> (Rect, egui::Ui) {
        let (all, _) = ui.allocate_exact_size(vec2(self.width, self.height), Sense::hover());
        let panel = self.panel.translate(all.min.to_vec2());
        let child = |ui: &mut egui::Ui, rect| {
            ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            )
        };
        preview.render(
            &mut child(ui, panel),
            app,
            chat,
            Some(message),
            panel.width(),
            Some(selected),
            actions,
        );
        (panel, child(ui, self.media.translate(all.min.to_vec2())))
    }
}

fn quote_icon(ui: &egui::Ui) -> (egui::TextureHandle, Vec2) {
    let icon = assets::load_adaptive_mask(
        ui.ctx(),
        "history-mini-quote",
        crate::ui::channel_tools::resource!("chat/mini_quote"),
    );
    let size = icon.size_vec2() / ui.ctx().pixels_per_point().ceil().clamp(1., 3.);
    (icon, size)
}

// historyReplyTop/Bottom and historyReplyPadding in ui/chat/chat.style.
// The log holds a reference only. Never insert the deleted parent message
// into the normal history or the reply cache just to render its quote.
fn log_patterns() -> egui::Id {
    egui::Id::unique("admin-log-reply-patterns")
}

pub(super) fn take_log_patterns(ctx: &egui::Context) -> Vec<i64> {
    ctx.data_mut(|d| d.remove_temp(log_patterns()))
        .unwrap_or_default()
}

pub(in crate::ui) fn log_preview(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    chat: &Chat,
    reply: &ReplyTo,
    width: f32,
    target: Option<LogTarget<'_>>,
) -> bool {
    let mut actions = Vec::new();
    let local = target.is_some();
    if let Some(target) = target {
        // Deleted originals stay in the journal. Do not fetch a live reply or
        // let a colliding message id escape to normal history navigation.
        Preview {
            log_target: Some(target),
            source: chat.id,
            reply,
            original: None,
            image: None,
            request: false,
            missing: false,
        }
        .render(ui, app, chat, None, width, None, &mut actions);
    } else {
        Preview::for_target(app, chat, reply).render(
            ui,
            app,
            chat,
            None,
            width,
            None,
            &mut actions,
        );
    }
    let mut opened = false;
    for action in actions {
        match action {
            MainAction::VisibleInlineEmoji(id) => {
                ui.ctx().data_mut(|d| {
                    d.get_temp_mut_or_default::<Vec<i64>>(log_patterns())
                        .push(id)
                });
            }
            MainAction::OpenSavedOriginal(..) if local => opened = true,
            _ if local => {}
            MainAction::LoadReply(peer, id) => app.load_reply(peer, id),
            MainAction::LoadMedia(peer, id, asset) => app.load_media(peer, id, asset),
            MainAction::TouchMedia(peer, id) => app.touch_media((peer, id)),
            MainAction::OpenForumMessage(peer, topic, id) => {
                app.open_forum_message(peer, topic, id);
                opened = true;
            }
            MainAction::OpenSavedOriginal(peer, id) => {
                app.open_saved_original(peer, id);
                opened = true;
            }
            _ => {}
        }
    }
    opened
}

pub(super) fn paint_background(
    painter: &egui::Painter,
    rect: Rect,
    filled: bool,
    accent: egui::Color32,
) {
    if filled {
        painter.rect_filled(rect, 4., accent.gamma_multiply(0.13));
    }
    painter.rect_filled(
        Rect::from_min_size(
            rect.min + vec2(if filled { 0. } else { 1. }, 0.),
            vec2(2., rect.height()),
        ),
        egui::CornerRadius {
            nw: 4,
            sw: 4,
            ..Default::default()
        },
        accent,
    );
}

fn original_forward_name<'a>(
    app: &'a RAyugramApp,
    message: &Message,
    original: Option<&'a Message>,
) -> Option<&'a str> {
    let original = original?;
    let forward = original.forwarded_from.as_ref()?;
    if message.forwarded_from.is_some()
        || forward.peer_id == original.sender_id && forward.peer_id.is_some()
    {
        return None;
    }
    forward
        .peer_id
        .and_then(|id| super::forward_peer_name(app, id))
        .or(forward.name.as_deref())
        .filter(|name| !name.is_empty())
        .map(|name| app.display_text(name))
}

#[cfg(test)]
#[test]
fn decorated_reply_geometry_navigation_and_local_log_bounds() {
    use egui::{Event, Modifiers, PointerButton, RawInput};
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let mut chat = crate::app::test_dialog(-1000000000042);
    chat.kind = ChatKind::Channel;
    chat.broadcast = true;
    let mut original = super::tests::text_message(42);
    original.outgoing = false;
    original.sender_id = None;
    original.sender_background_emoji = Some(12);
    original.sender_name_color = Some(crate::model::PeerNameColor::Palette(9));
    app.reply_previews.insert(
        (chat.id, 42),
        Some(crate::model::ReplyPreview { message: original }),
    );
    let mut message = super::tests::text_message(43);
    message.reply_to = Some(ReplyTo {
        message_id: 42,
        peer_id: None,
        top_message_id: None,
        manual_quote: true,
        quote_text: Some("Приз".into()),
        quote_entities: Vec::new(),
    });
    app.ayu.simple_quotes_and_replies = false;
    app.ayu.streamer_mode = false;
    let frame = |app: &mut RAyugramApp, author: bool, local: bool, events| {
        let mut actions = Vec::new();
        let mut navigated = false;
        let mut out = ctx.run_ui(RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(960., 1048.))),
            events, ..Default::default()
        }, |ui| {
            let mut inner = ui.new_child(egui::UiBuilder::new()
                .id_salt("reply_geometry")
                .max_rect(Rect::from_min_size(pos2(59., 150.), vec2(391., 150.)))
                .layout(egui::Layout::top_down(egui::Align::Min)));
            inner.spacing_mut().item_spacing.y = 5.;
            if local {
                navigated = log_preview(&mut inner, app, &chat, message.reply_to.as_ref().unwrap(), 391., Some(LogTarget {
                    title: "Канал", text: Cow::Owned(TextWithEntities::plain("Приз")),
                    color: egui::Color32::BLUE, palette: None, own: false, pattern: Some(13), giveaway: false,
                }));
            } else {
                if author { inner.allocate_space(vec2(60., 18.)); }
                let preview = Preview::new(app, &chat, &message).unwrap();
                preview.show(&mut inner, app, &chat, &message, 391., &mut actions);
                assert_eq!(inner.next_widget_position().y, 150. + if author { 18. } else { 0. } + 44.);
                assert_eq!(inner.spacing().item_spacing.y, 5.);
                navigated = actions.iter().any(|a| matches!(a,
                    MainAction::FollowReply { chat: peer, origin: 43, target: 42 } if *peer == chat.id));
            }
        });
        out.textures_delta.clear();
        let mut visible = take_log_patterns(&ctx);
        visible.extend(actions.into_iter().filter_map(|a| match a {
            MainAction::VisibleInlineEmoji(id) => Some(id),
            _ => None,
        }));
        (navigated, visible)
    };
    assert_eq!(frame(&mut app, false, false, vec![]), (false, vec![12]));
    let click = |button| {
        let pos = pos2(152., 182.);
        let key = |pressed| Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        };
        vec![Event::PointerMoved(pos), key(true), key(false)]
    };
    for local in [false, true] {
        let expected = if local { 13 } else { 12 };
        frame(&mut app, true, local, vec![]);
        assert_eq!(
            frame(&mut app, true, local, click(PointerButton::Secondary)),
            (false, vec![expected])
        );
        assert_eq!(
            frame(&mut app, true, local, click(PointerButton::Primary)),
            (true, vec![expected])
        );
    }
    app.ayu.simple_quotes_and_replies = true;
    assert!(frame(&mut app, false, false, vec![]).1.is_empty());
    app.ayu.simple_quotes_and_replies = false;
    app.ayu.streamer_mode = true;
    assert!(frame(&mut app, false, true, vec![]).1.is_empty());
}

#[cfg(test)]
#[test]
fn corner_reply_stays_clickable_when_pointer_leaves_the_bubble() {
    use egui::{Event, Modifiers, PointerButton, RawInput};

    let context = egui::Context::default();
    let mut app = RAyugramApp::isolated(&context);
    let mut chat = crate::app::test_dialog(42);
    chat.kind = ChatKind::Group;
    let message = super::tests::text_message(12);
    let bubble = Rect::from_min_size(pos2(30., 100.), vec2(240., 80.));
    let id = egui::Id::unique(("corner-reply", chat.id)).with(message.id);
    let frame = |app: &RAyugramApp, time, events| {
        let mut actions = Vec::new();
        let mut output = context.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400., 300.))),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ui| corner_button(ui, app, &chat, &message, bubble, false, &mut actions),
        );
        output.textures_delta.clear();
        actions
    };
    frame(&app, 0., vec![]);
    assert!(context.read_response(id).is_none());
    frame(&app, 0.1, vec![Event::PointerMoved(bubble.center())]);
    frame(&app, 0.25, vec![]);
    let button = context
        .read_response(id)
        .expect("hover button")
        .rect
        .center();
    assert!(button.y < bubble.top());
    let button_event = |pressed| Event::PointerButton {
        pos: button,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(
        &app,
        0.3,
        vec![Event::PointerMoved(button), button_event(true)],
    );
    let actions = frame(&app, 0.35, vec![button_event(false)]);
    assert!(matches!(actions.as_slice(), [MainAction::Reply(42, 12)]));
    app.appearance.corner_reply = false;
    frame(&app, 0.4, vec![Event::PointerMoved(bubble.center())]);
    frame(&app, 0.5, vec![]);
    assert!(context.read_response(id).is_none());
}

fn paint_title(
    ui: &egui::Ui,
    painter: &egui::Painter,
    start: egui::Pos2,
    width: f32,
    title: &str,
    author: Option<&str>,
    ink: egui::Color32,
) {
    let font = semibold(13.);
    let title_width = if author.is_some() {
        width * 0.72
    } else {
        width
    };
    let mut job = egui::text::LayoutJob::simple(
        title.replace(['\r', '\n'], " "),
        font.clone(),
        ink,
        title_width,
    );
    job.wrap.max_rows = 1;
    let line = theme::pixel_text(painter.layout_job(job));
    let author_left = start.x + line.size().x + 17.;
    painter.galley(start, line, ink);
    if let Some(author) = author
        && start.x + width - author_left >= 12.
    {
        let icon = assets::load_adaptive_mask(
            ui.ctx(),
            "reply-forward",
            crate::ui::channel_tools::resource!("mini_forward"),
        );
        assets::paint_icon(
            painter,
            &icon,
            Rect::from_min_size(pos2(author_left - 14., start.y + 3.), Vec2::splat(12.)),
            ink,
        );
        let remaining = start.x + width - author_left;
        let mut job =
            egui::text::LayoutJob::simple(author.replace(['\r', '\n'], " "), font, ink, remaining);
        job.wrap.max_rows = 1;
        painter.galley(pos2(author_left, start.y), painter.layout_job(job), ink);
    }
}

pub(super) fn preview_body<'a>(
    app: &'a RAyugramApp,
    message: &'a Message,
) -> Cow<'a, TextWithEntities> {
    if app.ayu.streamer_mode {
        return Cow::Owned(TextWithEntities::plain(app.display_text(&message.text)));
    }
    if !message.formatted.text.is_empty() {
        return Cow::Borrowed(&message.formatted);
    }
    Cow::Owned(TextWithEntities::plain(message.media.as_ref().map_or(
        message.text.as_str(),
        |media| {
            media
                .file_name
                .as_deref()
                .unwrap_or_else(|| media.kind.label())
        },
    )))
}

pub(super) fn image_for(message: &Message, concealed: bool) -> Option<&MediaPreview> {
    if concealed {
        return None;
    }
    message.preview_media().filter(|image| {
        !image.spoiler
            && image.ttl_seconds.is_none()
            && image.width > 0
            && image.height > 0
            && matches!(
                image.kind,
                MediaKind::Photo | MediaKind::Video | MediaKind::Gif | MediaKind::Sticker
            )
    })
}

pub(super) fn paint_thumbnail(
    ui: &egui::Ui,
    app: &RAyugramApp,
    peer: i64,
    message: i32,
    media: &MediaPreview,
    rect: Rect,
    actions: &mut Vec<MainAction>,
) {
    let key = (peer, message);
    if let Some(content) = app.media_content.get(&key) {
        let (texture, _) = content.frame(false);
        super::paint_rounded_texture(
            &ui.painter_at(rect),
            texture,
            rect,
            egui::CornerRadius::same(3),
        );
        actions.push(MainAction::TouchMedia(peer, message));
    } else {
        if !app.ayu.streamer_mode
            && !media.spoiler
            && media.ttl_seconds.is_none()
            && let Some(bitmap) = media.blurred_thumbnail.as_deref()
        {
            let id = egui::Id::unique(("web-page-thumb", app.account.id, peer, message, media.id));
            let texture = crate::ui::spoiler::inline_texture(ui.ctx(), id, bitmap);
            super::paint_rounded_texture(
                &ui.painter_at(rect),
                &texture,
                rect,
                egui::CornerRadius::same(3),
            );
        }
        if !app.loading_media.contains(&key) && !app.failed_media.contains(&key) {
            actions.push(MainAction::LoadMedia(peer, message, media.id));
        }
    }
}

#[derive(Clone, Copy)]
struct CornerHover {
    message: i32,
    rect: Rect,
    seen: f64,
}

pub(super) fn corner_button(
    ui: &egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    message: &Message,
    bubble: Rect,
    outgoing: bool,
    actions: &mut Vec<MainAction>,
) {
    if !app.appearance.corner_reply
        || chat.kind != ChatKind::Group
        || outgoing
        || message.id <= 0
        || message.is_service
        || message.local_deleted
        || !app.can_publish(chat)
        || !app.forum_writable(chat.id)
        || app
            .filter_dialogs
            .get(&chat.id)
            .and_then(|dialog| dialog.channel_menu)
            .is_some_and(|rights| !rights.joined)
        || ui.input(|input| input.pointer.is_decidedly_dragging())
        || egui::Popup::is_any_open(ui.ctx())
    {
        return;
    }
    let key = egui::Id::unique(("corner-reply", chat.id));
    let id = key.with(message.id);
    let now = ui.input(|input| input.time);
    let previous = ui.data(|data| data.get_temp::<CornerHover>(key));
    let active = previous.filter(|hover| hover.message == message.id);
    let width = ui
        .painter()
        .layout_no_wrap(
            "Ответить".into(),
            FontId::proportional(13.),
            palette_color("msgInDateFg"),
        )
        .size()
        .x
        + 12.;
    // history_view_message.cpp uses reactionCornerCenter.x + reactionCornerSize.width / 2.
    let center = pos2(bubble.right() + 25. - width, bubble.top() - 2.);
    let rect = Rect::from_center_size(center, vec2(width, BUTTON_HEIGHT));
    if !ui.is_rect_visible(rect) {
        return;
    }
    let over_other_button = previous.is_some_and(|hover| {
        hover.message != message.id
            && now - hover.seen <= BUTTON_LINGER
            && ui.rect_contains_pointer(hover.rect)
    });
    let held = !over_other_button
        && (ui.rect_contains_pointer(bubble)
            || active.is_some_and(|hover| {
                now - hover.seen <= BUTTON_LINGER && ui.rect_contains_pointer(rect)
            }));
    if held {
        ui.data_mut(|data| {
            data.insert_temp(
                key,
                CornerHover {
                    message: message.id,
                    rect,
                    seen: now,
                },
            )
        });
    }
    let visible = held || active.is_some_and(|hover| now - hover.seen <= BUTTON_LINGER);
    if !held && let Some(hover) = active {
        ui.ctx().request_repaint_after(Duration::from_secs_f64(
            (hover.seen + BUTTON_LINGER - now).max(0.),
        ));
    }
    let opacity = ui.ctx().animate_bool_with_time(
        id,
        visible,
        crate::ui::power::interface_duration(ui.ctx(), 0.12),
    );
    if opacity <= 0. {
        return;
    }
    let response = visible.then(|| {
        ui.interact(rect, id, Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
    });
    let mut painter = ui.painter().clone();
    painter.multiply_opacity(opacity);
    painter.rect_filled(rect.expand(1.), 11., palette_color("shadowFg"));
    painter.rect_filled(
        rect,
        10.,
        palette_color(
            if response
                .as_ref()
                .is_some_and(egui::Response::is_pointer_button_down_on)
            {
                "windowBgOver"
            } else {
                "windowBg"
            },
        ),
    );
    painter.text(
        center,
        Align2::CENTER_CENTER,
        "Ответить",
        FontId::proportional(13.),
        palette_color("msgInDateFg"),
    );
    if response.is_some_and(|hit| hit.clicked()) {
        actions.push(MainAction::Reply(chat.id, message.id));
    }
}

#[cfg(test)]
#[test]
fn surrounding_replies_follow_media_direction_and_move_above_only_in_narrow_windows() {
    let media = Vec2::splat(112.);
    let date = vec2(71., 22.);
    let out = Surrounding::new(media, 555., 100., date, true);
    assert_eq!(out.width, 218.);
    assert_eq!(
        out.panel,
        Rect::from_min_size(pos2(0., 3.), vec2(100., 40.))
    );
    assert_eq!(out.media.left(), out.panel.right() + 6.);
    assert_eq!(out.height, 112.);
    let incoming = Surrounding::new(media, 198., 161., date, false);
    assert_eq!(incoming.panel.left(), 118.);
    assert_eq!(incoming.panel.width(), 80.);
    assert_eq!(incoming.height, 112.);
    for right in [true, false] {
        let small = Surrounding::new(media, 197., 161., date, right);
        assert_eq!(small.height, 157.);
        assert_eq!(small.media.top(), small.panel.bottom() + 2.);
        if right {
            assert_eq!(small.media.right(), small.panel.right());
        } else {
            assert_eq!(small.media.left(), small.panel.left());
        }
    }
    let tiny = Surrounding::new(Vec2::splat(38.), 320., 100., date, false);
    assert_eq!(tiny.height, 3. + 40. + 4. + date.y);
    assert_eq!(tiny.media.bottom(), tiny.height);
}

#[cfg(test)]
#[test]
fn measured_preview_fits_its_integer_width_and_truncates_only_when_needed() {
    let ctx = egui::Context::default();
    crate::ui::install_theme(&ctx);
    let mut out = ctx.run_ui(Default::default(), |ui| {
        let ink = egui::Color32::WHITE;
        for phrase in ["текст на русском", "номер 123", "04.10", "отчёт за май"]
        {
            let body = TextWithEntities::plain(phrase);
            let natural = measure_body(ui, &body, ink);
            let width = theme::label_width(&natural);
            let shown = draw_body(ui, &body, ink, width);
            assert!(!shown.elided);
            assert_eq!(shown.size().x, width);
            assert!(draw_body(ui, &body, ink, width * 0.45).elided);
        }
        let long = TextWithEntities::plain(&"строка с текстом ".repeat(1000));
        assert!(measure_body(ui, &long, ink).elided);
        assert_eq!(draw_body(ui, &long, ink, 62.).rows.len(), 1);
    });
    out.textures_delta.clear();
}

#[cfg(test)]
#[test]
fn large_custom_emoji_reply_uses_measured_text_and_both_mouse_buttons() {
    use crate::text::{
        entities::{Entity, EntityKind},
        offsets::Utf16Range,
    };
    use egui::{Event, Modifiers, PointerButton, RawInput, containers::Popup};
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    app.appearance.large_emoji = true;
    app.ayu.streamer_mode = false;
    let mut chat = crate::app::test_dialog(42);
    chat.kind = ChatKind::Private;
    let mut original = super::tests::text_message(6);
    original.sender = Some("Аня".into());
    original.text = "Проверка".into();
    original.formatted = TextWithEntities::plain(&original.text);
    app.histories
        .entry(chat.id)
        .or_default()
        .messages
        .push_back(original);
    let mut message = super::tests::text_message(7);
    message.text = "🐱".into();
    message.formatted = TextWithEntities::plain(&message.text);
    message.formatted.entities.push(Entity::new(
        EntityKind::CustomEmoji { document_id: 100 },
        Utf16Range::new(0, 2),
    ));
    message.reply_to = Some(ReplyTo {
        message_id: 6,
        peer_id: None,
        top_message_id: None,
        manual_quote: false,
        quote_text: None,
        quote_entities: Vec::new(),
    });
    let frame = |events| {
        let mut actions = Vec::new();
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(626., 600.))),
                events,
                ..Default::default()
            },
            |ui| {
                super::message_bubble(
                    ui,
                    &app,
                    &chat,
                    &message,
                    false,
                    false,
                    None,
                    false,
                    &mut actions,
                );
            },
        );
        out.textures_delta.clear();
        let body = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "Проверка" => Some(t.pos),
                _ => None,
            })
            .unwrap();
        let hit = ctx
            .read_response(egui::Id::unique(("message-menu", chat.id, message.id)))
            .unwrap();
        assert!(hit.rect.contains(body));
        assert!(
            hit.rect.width() >= 189. && hit.rect.width() < 280.,
            "{:?}",
            hit.rect
        );
        assert_eq!(hit.rect.height(), 112.);
        let opened = Popup::is_id_open(&ctx, Popup::default_response_id(&hit));
        let jumped = actions.iter().any(|a| {
            matches!(
                a,
                MainAction::FollowReply {
                    chat: 42,
                    origin: 7,
                    target: 6
                }
            )
        });
        (body + vec2(10., 5.), jumped, opened)
    };
    let (pos, _, _) = frame(vec![]);
    let click = |button| {
        let key = |pressed| Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        };
        vec![Event::PointerMoved(pos), key(true), key(false)]
    };
    assert_eq!(frame(click(PointerButton::Primary)), (pos, true, false));
    assert_eq!(frame(click(PointerButton::Secondary)), (pos, false, true));
}

#[cfg(test)]
#[test]
fn replying_to_our_message_uses_the_account_name_instead_of_the_saved_dialog() {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    app.ayu.streamer_mode = false;
    app.account.id = 101;
    app.account.name = "My name".into();
    let mut saved = crate::app::test_dialog(101);
    saved.kind = ChatKind::Saved;
    saved.title = "Избранное".into();
    app.chats.push(saved);
    let mut chat = crate::app::test_dialog(42);
    chat.kind = ChatKind::Private;
    let mut original = super::tests::text_message(6);
    original.sender_id = Some(app.account.id);
    original.sender = Some("Old name".into());
    app.histories
        .entry(chat.id)
        .or_default()
        .messages
        .push_back(original);
    let reply = ReplyTo {
        message_id: 6,
        peer_id: None,
        top_message_id: None,
        manual_quote: false,
        quote_text: None,
        quote_entities: Vec::new(),
    };
    let title = |app: &RAyugramApp| {
        let preview = Preview::for_target(app, &chat, &reply);
        preview.title(app, preview.source_chat(app, &chat)).to_owned()
    };
    assert_eq!(title(&app), "My name");
    app.ayu.streamer_mode = true;
    assert_eq!(title(&app), "…");
}

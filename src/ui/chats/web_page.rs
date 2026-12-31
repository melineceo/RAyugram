//! HistoryView::WebPage, ui/chat/chat.style and HistoryView::Photo.
//! Keep the layout for both measurement and hit testing in logical pixels.
use super::{Chat, MainAction, Message, RAyugramApp, paint_icon, palette_color, semibold};
use crate::{
    model::{MediaKind, MediaPreview, WebPageContent, WebPagePreview},
    text::{entities::EntityKind, offsets::Utf16Map},
    ui::{
        assets,
        channel_tools::resource,
        rich_text::{self, TextColors, TextLink},
    },
};
use eframe::egui::{self, Color32, FontId, Galley, Id, Rect, Sense, Vec2, pos2, vec2};
use std::sync::Arc;

#[cfg(test)]
mod tests;
pub(super) mod video;

const LEFT: f32 = 10.;
const RIGHT: f32 = 7.;
const TOP: f32 = 5.;
const BOTTOM: f32 = 7.;
const PHOTO_DELTA: f32 = 8.;
const MEDIA_SKIP: f32 = 5.;
const LINES: usize = 5;
const ENLARGE: f32 = 36.;
const ENLARGE_SKIP: f32 = 4.;

pub(super) struct Card<'a> {
    pub above: bool,
    pub width: f32,
    pub height: f32,
    content: &'a WebPageContent,
    text: Vec<Arc<Galley>>,
    image: Option<Rect>,
    compact: bool,
    accent: Color32,
}

fn append_text(ui: &egui::Ui, job: &mut egui::text::LayoutJob, text: &str, format: &egui::TextFormat) {
    use crate::ui::font_picker::BOX_DRAWING;
    let drawing = |c: char| matches!(c, '\u{2500}'..='\u{254b}');
    if !text.contains(drawing)
        || !ui.fonts(|f| f.definitions().font_data.contains_key(BOX_DRAWING))
    {
        job.append(text, 0., format.clone());
        return;
    }
    let mut symbols = format.clone();
    symbols.font_id.family = egui::FontFamily::Name(BOX_DRAWING.into());
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let special = drawing(first);
        let end = rest.find(|c| drawing(c) != special).unwrap_or(rest.len());
        let style = if special { &symbols } else { format };
        job.append(&rest[..end], 0., style.clone());
        rest = &rest[end..];
    }
}

fn paragraph(
    ui: &egui::Ui,
    text: &str,
    width: f32,
    lines: usize,
    font: FontId,
    ink: Color32,
    line: f32,
) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width.max(1.);
    job.wrap.max_rows = lines;
    job.wrap.break_anywhere = lines == 1;
    let mut format = egui::TextFormat::simple(font, ink);
    format.line_height = Some(line);
    append_text(ui, &mut job, text, &format);
    let layout = ui.painter().layout_job(job);
    if !layout.elided || lines == 1 {
        return layout;
    }
    // Preserve the word breaks on the complete lines. drawElided fills
    // the last line right up to the ellipsis, even in the middle of a URL.
    let mut rest = text.chars();
    let mut visible = String::with_capacity(text.len() + lines);
    for row in layout.rows.iter().take(lines - 1) {
        visible.extend(rest.by_ref().take(row.char_count_including_newline().0));
        if !row.ends_with_newline {
            visible.push('\n');
        }
    }
    visible.extend(rest);
    let mut job = egui::text::LayoutJob::default();
    job.wrap = layout.job.wrap.clone();
    job.wrap.break_anywhere = true;
    append_text(ui, &mut job, &visible, &format);
    ui.painter().layout_job(job)
}

fn id(chat: i64, message: i32) -> Id {
    Id::unique(("message-web-page", chat, message))
}

/// A page can finish between the history request and subscription to
/// updates. Retry the Telegram message once, only if the card is visible.
pub(super) fn refresh_pending(
    ui: &egui::Ui,
    app: &RAyugramApp,
    chat: i64,
    message: i32,
    page: &WebPagePreview,
) {
    let Some(until) = page.pending_until else {
        return;
    };
    if message <= 0 {
        return;
    }
    let due = i64::from(until) + 1 - crate::telegram::clock::server_time();
    if due > 0 {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(due as u64));
        return;
    }
    let key = Id::unique(("pending-web-page", app.account.id, page.id, until));
    if ui.data_mut(|d| {
        if d.get_temp::<bool>(key).is_some() {
            return false;
        }
        d.insert_temp(key, true);
        true
    }) {
        app.send(crate::telegram::Command::RefreshWebPage {
            chat_id: chat,
            message_id: message,
            page_id: page.id,
        });
    }
}

pub(super) fn url_at(
    ctx: &egui::Context,
    chat: i64,
    message: &Message,
    pos: egui::Pos2,
) -> Option<String> {
    let response = ctx.read_response(id(chat, message.id))?;
    let url = &message.web_page.as_ref()?.data.as_ref()?.url;
    (response.interact_rect.contains(pos) && video_at(ctx, chat, message, pos).is_none()
        && rich_text::safe_external_url(url)).then(|| url.clone())
}

pub(super) fn video_at(ctx: &egui::Context, chat: i64, message: &Message, pos: egui::Pos2) -> Option<i64> {
    let media = message.web_page.as_ref()?.data.as_ref()?.image.as_ref()?;
    let card = id(chat, message.id);
    let response = ctx.read_response(card)?;
    let bounds = ctx.data(|data| data.get_temp::<Rect>(card.with(("video", media.id))))?;
    (response.interact_rect.contains(pos) && bounds.contains(pos)
        && !message.web_page.as_ref()?.compact() && video::playable(media)).then_some(media.id)
}

fn simplify(url: &str) -> String {
    let url = url.trim_end_matches('/').to_lowercase();
    url.strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(&url)
        .to_owned()
}

fn destination(message: &Message, url: &str) -> Option<TextLink> {
    if !rich_text::safe_external_url(url) {
        return None;
    }
    let simplified = simplify(url);
    let map = Utf16Map::new(&message.formatted.text);
    let visible = message.formatted.entities.iter().any(|entity| {
        matches!(entity.kind, EntityKind::Url)
            && map
                .slice(entity.range)
                .is_ok_and(|text| simplify(text) == simplified)
    });
    if let Some(link) = rich_text::internal(url) {
        return Some(link);
    }
    if crate::ui::protocol::handles(url) {
        return Some(TextLink::Protocol(url.into()));
    }
    if visible {
        Some(TextLink::External(url.into()))
    } else {
        Some(TextLink::HiddenUrl(url.into()))
    }
}

impl<'a> Card<'a> {
    pub(super) fn layout(
        ui: &egui::Ui,
        page: &'a WebPagePreview,
        colors: &TextColors,
        font: f32,
        maximum: f32,
        min_width: f32,
    ) -> Option<Self> {
        let content = page.data.as_ref()?;
        let compact = page.compact();
        let line = (18. * font / 13.).round();
        let max_inner = (maximum - LEFT - RIGHT).max(1.);
        let ratio = content
            .image
            .as_ref()
            .map_or(1., |p| p.width.max(1) as f32 / p.height.max(1) as f32);
        let mut thumb = if compact { line * LINES as f32 } else { 0. };
        let mut text = Vec::with_capacity(3);
        let (text_height, photo_width) = loop {
            let photo_width = if compact {
                (ratio * thumb)
                    .floor()
                    .clamp(1., thumb)
                    .min((max_inner - PHOTO_DELTA - line).max(1.))
            } else {
                0.
            };
            let available = if compact {
                max_inner - PHOTO_DELTA - photo_width.max(line)
            } else {
                max_inner
            };
            text.clear();
            let mut rows = 0;
            for (label, limit, face, ink) in [
                (content.site.as_str(), 1, semibold(font), colors.quote),
                (
                    content.title.as_str(),
                    2,
                    semibold(font),
                    if content.site.is_empty() {
                        colors.quote
                    } else {
                        colors.text
                    },
                ),
                (
                    content.description.as_str(),
                    LINES,
                    FontId::proportional(font),
                    colors.text,
                ),
            ] {
                if label.is_empty() || rows >= LINES {
                    continue;
                }
                let block = paragraph(
                    ui,
                    label,
                    available,
                    limit.min(LINES - rows),
                    face,
                    ink,
                    line,
                );
                rows += block.rows.len();
                text.push(block);
            }
            let h = rows as f32 * line;
            if thumb <= line || h >= thumb {
                break (h, photo_width);
            }
            thumb -= line;
        };
        let mut width = text
            .iter()
            .map(|g| {
                if g.elided || g.rows.iter().rev().skip(1).any(|r| !r.ends_with_newline) {
                    max_inner
                } else {
                    g.size().x.ceil()
                }
            })
            .fold(0., f32::max);
        if compact {
            width += PHOTO_DELTA + photo_width.max(line);
        } else if let Some(photo) = &content.image {
            width = width.max((photo.width as f32).max(160.));
        }
        let width = (width + LEFT + RIGHT).max(min_width).min(maximum);
        let inner = (width - LEFT - RIGHT).max(1.);
    let image = content.image.as_ref().map(|media| {
            if compact {
                Rect::from_min_size(
                    pos2(width - RIGHT - photo_width, TOP),
                    vec2(photo_width, thumb),
                )
            } else {
                let y = TOP + text_height + if text_height > 0. { MEDIA_SKIP } else { 0. };
                let size = if video::playable(media) {
                    video::size(media, inner, min_width)
                } else {
                    vec2(inner, (inner / ratio).floor().clamp(1., 430.))
                };
                Rect::from_min_size(pos2(LEFT, y), size)
            }
        });
        let height =
            image.map_or(TOP + text_height, |r| r.bottom().max(TOP + text_height)) + BOTTOM;
        Some(Self {
            above: page.above,
            width,
            height,
            content,
            text,
            image,
            compact,
            accent: colors.quote,
        })
    }

    /// DraftOptions shares the same layout, but has no message key and
    /// must not initiate playback or a history media download.
    pub(super) fn draft(&self, ui:&mut egui::Ui, app:&RAyugramApp, page_id:i64) {
        let (rect,_)=ui.allocate_exact_size(vec2(self.width,self.height),Sense::hover());
        let painter=ui.painter_at(rect);
        let colors=app.name_color.reply_colors(None,true);
        paint_quote_style(&painter,app,rect,self.accent,true,&colors,app.name_color.account_background_emoji());
        let mut at=rect.min+vec2(LEFT,TOP);
        for block in &self.text {
            painter.galley(at,block.clone(),Color32::WHITE);
            at.y+=block.size().y;
        }
        if let (Some(slot),Some(media))=(self.image,&self.content.image) {
            let tile=slot.translate(rect.min.to_vec2());
            draft_image(ui,app,page_id,media,tile);
            if self.content.video_poster&&!self.compact{video::poster(ui,app,&self.content.site,media,tile);}
        }
    }

    fn enlarge(&self, photo: Rect) -> Option<Rect> {
        let side = ENLARGE + 2. * ENLARGE_SKIP;
        (!self.compact && !self.content.video_poster && !self.text.is_empty()
            && !self.content.image.as_ref().is_some_and(video::playable)
            && photo.width() >= side && photo.height() >= side)
            .then(|| {
                Rect::from_min_size(
                    photo.right_top() + vec2(-ENLARGE - ENLARGE_SKIP, ENLARGE_SKIP),
                    Vec2::splat(ENLARGE),
                )
            })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn show(
        &self,
        ui: &mut egui::Ui,
        app: &RAyugramApp,
        chat: &Chat,
        message: &Message,
        selected: bool,
        selection_active: bool,
        actions: &mut Vec<MainAction>,
    ) {
        let (rect, _) = ui.allocate_exact_size(vec2(self.width, self.height), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }
        let interactive = !app.extras.rendering_shot && !selection_active;
        let response = ui.interact(
            rect,
            id(chat.id, message.id),
            if interactive {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let painter = ui.painter_at(rect);
        let outgoing = super::outgoing_layout(chat, message);
        let accent = if selected && outgoing {
            palette_color("msgOutReplyBarSelColor")
        } else {
            self.accent
        };
        paint_background(&painter, app, message, rect, accent, outgoing, actions);
        let mut at = rect.min + vec2(LEFT, TOP);
        for block in &self.text {
            painter.galley(at, block.clone(), Color32::WHITE);
            at.y += block.size().y;
        }
        let mut enlarge = None;
        let mut player = None;
        if let (Some(slot), Some(media)) = (self.image, &self.content.image) {
            let photo = slot.translate(rect.min.to_vec2());
            if ui.is_rect_visible(photo) {
                if video::playable(media) && !self.compact {
                    player = Some(photo);
                    ui.data_mut(|d| d.insert_temp(response.id.with(("video", media.id)), photo));
                    video::paint(ui, app, chat, message, media, photo, actions);
                } else {
                    super::reply::paint_thumbnail(ui, app, chat.id, message.id, media, photo, actions);
                    if self.content.video_poster && !self.compact {
                        video::poster(ui, app, &self.content.site, media, photo);
                    }
                }
                if selected {
                    painter.rect_filled(photo, 3., palette_color("msgSelectOverlay"));
                }
                if !message.local_deleted
                    && let Some(button) = self.enlarge(photo)
                {
                    enlarge = Some(button);
                    let hover = response.hover_pos().is_some_and(|p| button.contains(p));
                    let bg = if selected {
                        palette_color("msgDateImgBgSelected")
                    } else if hover {
                        palette_color("msgDateImgBgOver")
                    } else {
                        palette_color("msgDateImgBg")
                    };
                    painter.rect_filled(button, 8., bg);
                    let icon = assets::load_adaptive_mask(
                        ui.ctx(),
                        "web-page-enlarge",
                        resource!("chat/link_photo_enlarge"),
                    );
                    paint_icon(
                        &painter,
                        &icon,
                        Rect::from_center_size(button.center(), Vec2::splat(24.)),
                        palette_color("historyFileThumbRadialFg"),
                    );
                }
            }
        }
        if interactive {
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() {
                if response.interact_pointer_pos().is_some_and(|pos| {
                    enlarge.is_some_and(|r| r.contains(pos))
                        || player.is_some_and(|r| r.contains(pos))
                        || self.text.is_empty() && self.image.is_some() && !self.content.video_poster
                }) && !message.local_deleted
                {
                    actions.push(MainAction::OpenMedia(chat.id, message.id));
                } else if let Some(link) = destination(message, &self.content.url) {
                    actions.push(MainAction::OpenTextLink(link));
                }
            }
        }
    }
}

fn paint_background(
    painter: &egui::Painter,
    app: &RAyugramApp,
    message: &Message,
    rect: Rect,
    accent: Color32,
    outgoing: bool,
    actions: &mut Vec<MainAction>,
) {
    let simple = app.ayu.simple_quotes_and_replies;
    let own = message.sender_id == Some(app.account.id) || outgoing && message.sender_id.is_none();
    let colors = app
        .name_color
        .reply_colors(message.sender_name_color.as_ref(), own);
    let emoji=message.sender_background_emoji.or_else(||own.then(||app.name_color.account_background_emoji()).flatten());
    if !simple && let Some(id)=emoji{actions.push(MainAction::VisibleInlineEmoji(id));}
    paint_quote_style(painter,app,rect,accent,outgoing,&colors,emoji);
}

pub(in crate::ui) fn paint_quote_style(
    painter: &egui::Painter,
    app: &RAyugramApp,
    rect: Rect,
    accent: Color32,
    outgoing: bool,
    colors: &[Color32],
    emoji: Option<i64>,
) {
    paint_reply_style(painter, app, rect, accent, outgoing, colors, emoji, false, false);
}

pub(super) fn paint_reply_style(
    painter: &egui::Painter,
    app: &RAyugramApp,
    rect: Rect,
    accent: Color32,
    outgoing: bool,
    colors: &[Color32],
    emoji: Option<i64>,
    quote: bool,
    service: bool,
) {
    let simple = app.ayu.simple_quotes_and_replies;
    let stripe = Rect::from_min_size(rect.min, vec2(3., rect.height()));
    let radius = egui::CornerRadius {
        nw: 5,
        sw: 5,
        ..Default::default()
    };
    if !simple && !service {
        painter
            .with_clip_rect(Rect::from_min_max(
                pos2(stripe.right(), rect.top()),
                rect.max,
            ))
            .rect_filled(rect, 5., accent.gamma_multiply(0.12));
    }
    let outline = |index: usize| {
        if outgoing || colors.len() <= 1 {
            let opacity = if colors.len() == 2 {
                [0.9, 0.5, 0.]
            } else {
                [0.9, 0.3, 0.6]
            };
            accent.gamma_multiply(opacity[index])
        } else {
            colors[index]
        }
    };
    if colors.len() <= 1 || simple {
        painter
            .with_clip_rect(stripe)
            .rect_filled(rect, radius, outline(0));
    } else {
        // lib_ui Text::FillQuotePaintCache uses Source composition, so the
        // diagonal bands replace each other. Painting one on top of the
        // previous band would make the translucent outgoing pattern solid.
        let order: &[usize] = if colors.len() == 2 {
            &[0, 1]
        } else {
            &[0, 2, 1]
        };
        let mut mesh = egui::Mesh::default();
        let mut y = stripe.top() + 2.0; // historyQuoteStyle.outlineShift
        let edge = |y: f32| {
            [
                pos2(
                    stripe.left(),
                    y.clamp(stripe.top() + 2.5, stripe.bottom() - 2.5),
                ),
                pos2(
                    stripe.right(),
                    (y - 3.).clamp(stripe.top(), stripe.bottom()),
                ),
            ]
        };
        for &index in order.iter().cycle() {
            if y >= stripe.bottom() + 3. {
                break;
            }
            let [a, b] = edge(y);
            let [d, c] = edge(y + 6.);
            let base = mesh.vertices.len() as u32;
            for p in [a, b, c, d] {
                mesh.colored_vertex(p, outline(index));
            }
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base, base + 2, base + 3);
            y += 6.;
        }
        painter.add(egui::Shape::mesh(mesh));
    }
    if simple {
        return;
    }
    let Some(texture) = emoji.and_then(|id| app.emoji_panel.media.background_frame(id)) else {
        return;
    };
    // FillBackgroundEmoji leaves room for the quote mark in manual quotes.
    let right = rect.right_top() - vec2(if quote { 12. } else { 0. }, 0.);
    for (x, y, size, opacity) in [
        (28., 4., 20., 0.32),
        (51., 15., 16., 0.32),
        (64., -2., 12., 0.28),
        (87., 11., 16., 0.24),
        (125., -2., 20., 0.16),
        (28., 31., 16., 0.24),
        (72., 33., 20., 0.20),
        (46., 52., 16., 0.24),
        (24., 55., 20., 0.18),
    ] {
        if y < rect.height() {
            let cell = Rect::from_min_size(right + vec2(-x, y), Vec2::splat(size));
            paint_icon(painter, texture, cell, accent.gamma_multiply(opacity));
        }
    }
}

pub(in crate::ui) fn draft_image(ui:&egui::Ui,app:&RAyugramApp,page:i64,media:&MediaPreview,tile:Rect)->bool {
    if app.ayu.streamer_mode || media.spoiler {return false;}
    let Some(bitmap)=media.blurred_thumbnail.as_deref() else{return false;};
    let id=egui::Id::unique(("web-page-draft",app.account.id,page,media.id));
    let texture=crate::ui::spoiler::inline_texture(ui.ctx(),id,bitmap);
    super::paint_rounded_texture(&ui.painter_at(tile),&texture,tile,egui::CornerRadius::same(3));
    true
}

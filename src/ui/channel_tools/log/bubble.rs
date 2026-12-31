use super::*;
use crate::{
    telegram::{
        channel_tools::log::{Part, Person},
        directory::{Destination, PeerTarget},
        settings_security::labels::counted,
    },
    ui::{
        bubble::{self, AyuBubbleSettings},
        chats::{self, bot_keyboard},
        rich_text,
    },
};
use egui::{Color32, Galley, Pos2};
use std::sync::Arc;

pub(super) fn profile(app: &mut App, person: &Person) {
    if app.ayu.streamer_mode {
        return;
    }
    let peer = if person.id > 0 {
        PeerTarget::User {
            id: person.id,
            access_hash: person.hash,
        }
    } else {
        PeerTarget::Id(person.id)
    };
    app.open_peer_link(peer, Destination::Profile);
}

fn style(app: &App) -> AyuBubbleSettings {
    AyuBubbleSettings::new(
        app.ayu.message_bubble_radius as u8,
        app.ayu.wide_multiplier as f32,
        app.ayu.remove_message_tail,
    )
}
fn accent(app: &App, author: &Person) -> Color32 {
    let dark = crate::ui::name_color::is_dark();
    if author.is_self
        && let Some(value) = app.name_color.account_name_color(dark)
    {
        return value;
    }
    app.name_color.history_color(author.color.as_ref(), author.id, false)
}

// InnerWidget::enumerateUserpics pins one avatar per visible run. Use
// the bottom of the complete row (including its inline keyboard).
#[derive(Default)]
pub(super) struct Userpics(Option<f32>);

impl Userpics {
    fn rect(
        &mut self,
        left: f32,
        top: f32,
        bottom: f32,
        next: bool,
        visible_bottom: f32,
    ) -> Option<Rect> {
        let first = *self.0.get_or_insert(top);
        if !next {
            self.0 = None;
        }
        if next && bottom < visible_bottom {
            return None;
        }
        let bottom = (bottom - 2.).min(visible_bottom - 10.).max(first + 33.);
        Some(Rect::from_min_size(
            pos2(left + 14., bottom - 33.),
            Vec2::splat(33.),
        ))
    }
}

#[test]
fn journal_avatar_sticks_to_viewport_but_not_above_sender_block() {
    let mut photos = Userpics::default();
    assert_eq!(photos.rect(333., 40., 78., true, 200.), None);
    assert_eq!(
        photos.rect(333., 78., 270., true, 200.).unwrap().bottom(),
        190.
    );
    photos = Userpics::default();
    assert_eq!(
        photos.rect(333., 178., 220., false, 200.).unwrap().top(),
        178.
    );
    assert_eq!(
        photos.rect(333., 230., 414., false, 600.).unwrap().bottom(),
        412.
    );
}

pub(super) struct Bubble {
    size: Vec2,
    keyboard_height: f32,
    prev: bool,
    next: bool,
    author: Option<Arc<Galley>>,
    header: headers::Header,
    text: Option<Arc<Galley>>,
    original: Option<(Arc<Galley>, Arc<Galley>)>,
    time: Arc<Galley>,
    more: Option<Arc<Galley>>,
    media: Option<super::super::preview::Attachment>,
    giveaway: Option<Box<chats::giveaway::Card>>,
    fields: Option<Box<forms::Fields>>,
}

impl Bubble {
    pub(super) fn measure(
        ui: &egui::Ui,
        app: &App,
        event: &Event,
        part: &Part,
        headers: &headers::State,
        time: &str,
        width: f32,
        prev: bool,
        next: bool,
        reveals: &HashSet<(i64, bool)>,
        extra: Option<usize>,
    ) -> Self {
        let max = (width - 56. - 56.)
            .min(style(app).max_bubble_width())
            .max(90.)
            - 22.;
        let hidden = app.ayu.streamer_mode;
        let prize = part.giveaway.as_deref().filter(|_| !hidden);
        let max = if prize.is_some() {
            max.min(chats::giveaway::WIDTH - 22.)
        } else {
            max
        };
        let time = rich_text::advances::layout(
            ui,
            egui::text::LayoutJob::simple_singleline(
                time.to_owned(),
                FontId::proportional(13.),
                color("msgInDateFg"),
            ),
        );
        let mut w = time.size().x;
        let mut h = 16.;
        let header = if prev || hidden {
            headers::Header::default()
        } else {
            headers.header(ui, app, part, max)
        };
        let author = (!prev).then(|| {
            let mut job = egui::text::LayoutJob::simple_singleline(
                app.display_text(&part.author.name).to_owned(),
                semibold(13.),
                accent(app, &part.author),
            );
            job.wrap.max_width = (max - header.rank_width()).max(12.);
            job.wrap.max_rows = 1;
            let g = ui.painter().layout_job(job);
            w = w
                .max(g.size().x + header.rank_width())
                .max(header.topic_width());
            h += 18. + header.topic_height();
            g
        });
        if !hidden && part.reply.is_some() {
            h += chats::reply::LOG_HEIGHT;
        }
        let giveaway = prize.map(|g| {
            // AdminLog always keeps its author line, even when the same
            // post hides it in the broadcast history. Reserve the button
            // and the bottom info row instead of a second timestamp line.
            let card = chats::giveaway::Card::layout(
                ui,
                app,
                g,
                max + 22.,
                13.,
                accent(app, &part.author),
            );
            w = max;
            h += 5. + card.height + (28. - 8.);
            Box::new(card)
        });
        let media = part
            .media
            .as_ref()
            .filter(|_| giveaway.is_none() && !hidden)
            .and_then(|source| super::super::preview::Attachment::new(app, source, max));
        if let Some(attachment) = &media {
            h += attachment.size.y + 4.;
            w = w.max(attachment.size.x);
        }
        let text = (!part.text.text.is_empty() || hidden).then(|| {
            let g = if hidden {
                ui.painter().layout_no_wrap(
                    "…".into(),
                    FontId::proportional(13.),
                    color("windowFg"),
                )
            } else {
                rich_text::log_galley(ui, &part.text, max, reveals.contains(&(event.id, false)))
            };
            h += g.size().y;
            w = w.max(g.size().x);
            g
        });
        let fields = part.form.as_deref().filter(|_| !hidden).map(|form| {
            let layout =
                forms::Fields::layout(ui, form, w, max, reveals.contains(&(event.id, false)));
            w = w.max(layout.width);
            h += layout.height;
            Box::new(layout)
        });
        let original = part
            .original
            .as_ref()
            .filter(|_| !hidden)
            .map(|(title, body)| {
                let title = ui.painter().layout(
                    (*title).to_owned(),
                    semibold(13.),
                    color("msgInServiceFg"),
                    max - 12.,
                );
                let value = rich_text::galley(
                    ui,
                    body,
                    color("windowFg"),
                    max - 12.,
                    reveals.contains(&(event.id, true)),
                    13.,
                );
                w = w.max(12. + title.size().x.max(value.size().x));
                h += 12. + title.size().y + value.size().y;
                (title, value)
            });
        let last = text
            .as_ref()
            .and_then(|g| g.rows.last())
            .map_or(0., |r| r.rect().width());
        // Element::skipBlockWidth = msgDateSpace + infoWidth - msgDateDelta.x().
        let inline = last + 12. + time.size().x - 2.;
        if fields.is_some() {
            if original.is_some() {
                h += 14.;
            }
        } else if giveaway.is_none() || text.is_some() || original.is_some() {
            if original.is_some() || text.is_none() || inline > max {
                h += 14.;
            } else {
                w = w.max(inline);
            }
        }
        let more = extra.map(|n| {
            let label = counted(
                "lng_admin_log_expand_more",
                n,
                [
                    "Показать ещё {count} сообщение",
                    "Показать ещё {count} сообщения",
                    "Показать ещё {count} сообщений",
                ],
            );
            let g = ui
                .painter()
                .layout(label, semibold(13.), color("windowFg"), max);
            w = w.max(g.size().x);
            g
        });
        // A collapsed deletion group replaces the last keyboard with
        // "Show more". Include its real height exactly once, like a button row.
        let keyboard_height = if more.is_some() {
            38.
        } else if !hidden
            && let Some(k) = part
                .keyboard
                .as_deref()
                .and_then(bot_keyboard::inline_markup)
        {
            if text.is_some() {
                w = w.max(bot_keyboard::natural_width(ui, k) - 22.);
            }
            bot_keyboard::height(k)
        } else {
            0.
        };
        Self {
            keyboard_height,
            size: vec2(w.ceil().min(max) + 22., h.ceil()),
            prev,
            next,
            author,
            header,
            text,
            original,
            time,
            more,
            media,
            giveaway,
            fields,
        }
    }
    pub(super) fn height(&self) -> f32 {
        self.size.y + self.keyboard_height + if self.prev { 2. } else { 8. }
    }
    pub(super) fn paint(
        &self,
        ui: &mut egui::Ui,
        app: &mut App,
        action: &Event,
        original: Option<&Event>,
        part: &Part,
        origin: Pos2,
        photos: &mut Userpics,
        reveals: &mut HashSet<(i64, bool)>,
        selection: &mut super::selection::Selection,
        dates: &mut date::Index,
        target: &mut Option<moderation::Target>,
        headers: &mut headers::State,
        chat: &Chat,
        cache: &mut super::super::preview::View,
    ) -> (bool, bool) {
        let event = action.id;
        let item = dates.item(event, date::Kind::Message);
        let id = ui.scope_id().with(("recent-entry", item));
        let pos = origin + vec2(56., if self.prev { 0. } else { 6. });
        let area = Rect::from_min_size(pos, self.size);
        let next = self.next || self.keyboard_height > 0.;
        let hidden = app.ayu.streamer_mode;
        let mut reveal = false;
        let mut toggle = false;
        let style = style(app);
        let bg = color("msgInBg");
        ui.painter()
            .rect_filled(area, chats::bubble_radii(false, self.prev, next, style), bg);
        if !style.remove_tail && !next {
            let size = vec2(bubble::BUBBLE_TAIL_WIDTH, bubble::BUBBLE_TAIL_HEIGHT);
            ui.painter().image(
                app.assets.bubble_tail.id(),
                Rect::from_min_size(area.left_bottom() - size, size),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                bg,
            );
        }
        // Register the body first. The author, links, selection and media
        // have their own, more specific hit regions on top of this one.
        if !hidden
            && !part.protected
            && !part.text.text.is_empty()
            && (reveals.contains(&(event, false)) || !rich_text::hidden_spoilers(&part.text))
        {
            let background = ui.interact(area, id.with("body"), Sense::click());
            super::selection::context(&background, app, &part.text, None, None, false);
        }
        if !hidden
            && let Some(pic) = photos.rect(
                origin.x,
                pos.y,
                origin.y + self.height(),
                self.next,
                ui.clip_rect().bottom(),
            )
        {
            app.request_avatar(part.author.id);
            widgets::avatar(
                ui,
                pic,
                app.avatar_for(part.author.id),
                &part.author.name,
                part.author.id,
            );
            let hit = ui
                .interact(pic, id.with("pic"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if hit.secondary_clicked() {
                *target = moderation::Target::person(&hit, &part.author, Some(part), true);
            } else if hit.clicked() || hit.middle_clicked() {
                profile(app, &part.author);
            }
        }
        let mut at = pos + vec2(11., 8.);
        if let Some(name) = &self.author {
            ui.painter()
                .galley(at, name.clone(), color("msgInServiceFg"));
            if !hidden {
                let hit = ui
                    .interact(
                        Rect::from_min_size(at, name.size()),
                        id.with("author"),
                        Sense::click(),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand);
                if hit.secondary_clicked() {
                    *target = moderation::Target::person(&hit, &part.author, Some(part), false);
                } else if hit.clicked() || hit.middle_clicked() {
                    profile(app, &part.author);
                }
            }
            self.header
                .paint(ui, app, id, at, area.width() - 22., headers, &part.author);
            at.y += 18. + self.header.topic_height();
        }
        if !hidden && let Some(reply) = &part.reply {
            let rect = Rect::from_min_size(
                at + vec2(0., 2.),
                vec2(area.width() - 22., chats::reply::LOG_HEIGHT - 4.),
            );
            let mut pane = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(id.with("reply"))
                    .max_rect(rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            let local = original.and_then(|e| e.part.as_ref()).map(|item| {
                use std::borrow::Cow;
                let text = match (item.giveaway.as_deref(), &item.media) {
                    (Some(prize), _) => Cow::Owned(crate::text::entities::TextWithEntities::plain(
                        prize.title(),
                    )),
                    (_, Some(media)) if item.text.text.is_empty() => {
                        Cow::Owned(crate::text::entities::TextWithEntities::plain(
                            crate::telegram::dialog_attachment(media).0,
                        ))
                    }
                    _ => Cow::Borrowed(&item.text),
                };
                chats::reply::LogTarget {
                    title: &item.author.name,
                    text,
                    color: accent(app, &item.author),
                    palette: item.author.color.as_ref(),
                    own: item.author.is_self,
                    pattern: item.author.background_emoji,
                    giveaway: item.giveaway.is_some(),
                }
            });
            if chats::reply::log_preview(&mut pane, app, chat, reply, rect.width(), local) {
                if let Some(target) = original {
                    headers.jump_to = Some(target.id);
                } else {
                    headers.jumped = true;
                }
            }
            at.y += chats::reply::LOG_HEIGHT;
        }
        if let (Some(card), Some(g)) = (&self.giveaway, part.giveaway.as_deref())
            && !hidden
        {
            let origin = pos2(area.left(), at.y + 5.);
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(id.with("prize"))
                    .max_rect(area),
            );
            if card.show_log(
                &mut child,
                app,
                (chat.id, part.message_id.unwrap_or_default()),
                event,
                origin,
                g,
            ) {
                headers.jumped = true;
            }
            at.y = origin.y + card.height + 20.;
        }
        if let (Some(media), Some(source)) = (&self.media, &part.media)
            && !hidden
        {
            let rect = Rect::from_min_size(at + vec2(0., 2.), media.size);
            media.paint(
                ui,
                app,
                cache,
                id.with("attachment"),
                rect,
                chat.id,
                source,
                &part.text,
                part.sent.unwrap_or(action.date),
                part.protected,
                false,
            );
            at.y += media.size.y + 4.;
        }
        if let Some(g) = &self.text {
            if hidden {
                ui.painter().galley(at, g.clone(), color("windowFg"));
            } else {
                reveal |= selection.paint(
                    ui,
                    app,
                    id,
                    at,
                    &part.text,
                    g,
                    (event, false),
                    reveals,
                    part.protected,
                    target,
                );
            }
            at.y += g.size().y;
        }
        if !hidden && let Some(fields) = &self.fields {
            fields.paint(ui, at, area.width() - 22.);
            at.y += fields.height;
        }
        if let Some((title, old)) = &self.original
            && let Some((_, value)) = &part.original
            && !hidden
        {
            at.y += 6.;
            let block = Rect::from_min_size(
                at,
                vec2(area.width() - 22., title.size().y + old.size().y + 6.),
            );
            let fg = color("msgInServiceFg");
            ui.painter()
                .rect_filled(block, 4., fg.linear_multiply(0.12));
            ui.painter()
                .rect_filled(Rect::from_min_size(at, vec2(2., block.height())), 1., fg);
            ui.painter().galley(at + vec2(9., 3.), title.clone(), fg);
            reveal |= selection.paint(
                ui,
                app,
                id.with("old"),
                at + vec2(9., 3. + title.size().y),
                value,
                old,
                (event, true),
                reveals,
                part.protected,
                target,
            );
        }
        let stamp = area.right_bottom() - self.time.size() - vec2(9., 3.);
        if !hidden {
            dates.show(
                ui,
                Rect::from_min_size(stamp, self.time.size()),
                item,
                action.date,
                part.sent,
            );
        }
        ui.painter()
            .galley(stamp, self.time.clone(), color("msgInDateFg"));
        if let Some(label) = &self.more {
            let rect =
                Rect::from_min_size(area.left_bottom() + vec2(0., 2.), vec2(area.width(), 36.));
            let hit = ui
                .interact(rect, id.with("more"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            ui.painter().rect_filled(
                rect,
                8.,
                color(if hit.hovered() {
                    "windowBgOver"
                } else {
                    "msgServiceBg"
                }),
            );
            ui.painter().galley(
                rect.center() - label.size() / 2.,
                label.clone(),
                color("windowFg"),
            );
            toggle = hit.clicked();
        } else if !hidden && let Some(keyboard) = &part.keyboard {
            bot_keyboard::paint_snapshot(
                ui,
                app,
                chat,
                id.with("keyboard"),
                keyboard,
                area,
                super::selection::button_context,
            );
        }
        (toggle, reveal)
    }
}

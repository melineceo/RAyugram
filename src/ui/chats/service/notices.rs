//! Clickable parts of service text. HistoryItem::preparePinnedText uses
//! independent links for the actor and the original, and none for the clock.
use super::super::{
    MainAction, inline_reactions::InlineReactions, message_context_menu, service_width,
};
use super::{Layout, MARGIN};
use crate::{
    app::RAyugramApp as App,
    model::{Chat, ChatKind, Message, format_message_time},
    telegram::{
        giveaway::{self, Notice},
        settings_security::labels::tr,
    },
};
use eframe::egui::{self, Sense, vec2};
use std::ops::Range;

#[cfg(test)]
mod tests;

#[derive(Copy, Clone, PartialEq, Debug)]
enum Link {
    Author(i64),
    Post(i64, i32),
}

impl Link {
    fn action(self, chat: i64, origin: i32) -> MainAction {
        match self {
            Link::Author(peer) => MainAction::OpenReactionProfile(peer),
            Link::Post(peer, id) => MainAction::reply_link(chat, origin, peer, id),
        }
    }
}

#[derive(Default)]
struct Label {
    text: String,
    links: Vec<(Range<usize>, Link)>,
}
impl Label {
    // Expand the translation exactly once. A name can itself contain
    // another field marker or repeat the title of the referenced post.
    fn format(template: &str, author: (&str, i64), item: (&str, Option<Link>)) -> Self {
        let mut out = Self::default();
        let mut tail = template;
        while let Some((prefix, rest)) = tail.split_once('{') {
            out.text.push_str(prefix);
            let Some((field, rest)) = rest.split_once('}') else {
                out.text.push('{');
                tail = rest;
                break;
            };
            tail = rest;
            let (label, link) = match field {
                "from" => (author.0, Some(Link::Author(author.1))),
                "text" | "media" => item,
                _ => continue,
            };
            if let Some(link) = link
                && !label.is_empty()
            {
                let start = out.text.encode_utf16().count();
                out.links
                    .push((start..start + label.encode_utf16().count(), link));
            }
            out.text.push_str(label);
        }
        out.text.push_str(tail);
        out
    }

    fn build(app: &App, chat: &Chat, m: &Message, actions: &mut Vec<MainAction>) -> Option<Self> {
        if app.ayu.streamer_mode {
            return None;
        }
        let author = (
            m.sender
                .as_deref()
                .filter(|name| !name.is_empty())
                .unwrap_or(&chat.title),
            m.sender_id.unwrap_or(chat.id),
        );
        match m.notice? {
            Notice::Launch(stars) => {
                let template = giveaway::launch("{from}", chat.kind == ChatKind::Group, stars);
                Some(Self::format(&template, author, ("", None)))
            }
            Notice::Results | Notice::Prize(_) => None,
            Notice::Pin => {
                let key = m
                    .reply_to
                    .as_ref()
                    .filter(|r| r.message_id > 0)
                    .map(|r| (r.peer_id.unwrap_or(chat.id), r.message_id));
                let mut link = key.map(|(peer, id)| Link::Post(peer, id));
                let (title, media) = if let Some(key) = key
                    && let Some(original) = app
                        .message(key.0, key.1)
                        .or_else(|| app.reply_previews.get(&key)?.as_ref().map(|p| &p.message))
                    && !original.local_deleted
                    && !app.extras.hidden(key.0, key.1)
                {
                    original.pinned_notice_label()
                } else if let Some(key) = key
                    && !m.local_deleted
                    && !app.reply_previews.contains_key(&key)
                    && app.message(key.0, key.1).is_none()
                    && !app.extras.hidden(key.0, key.1)
                {
                    if !app.loading_replies.contains(&key) {
                        actions.push(MainAction::LoadReply(key.0, key.1));
                    }
                    (tr("lng_contacts_loading", "Загрузка...").to_owned(), true)
                } else {
                    link = None;
                    (
                        tr("lng_deleted_message", "Удалённое сообщение").to_owned(),
                        true,
                    )
                };
                let template = if media {
                    tr("lng_action_pinned_media", "{from} закрепил(а) {media}")
                } else {
                    tr("lng_action_pinned_message", "{from} закрепил(а) «{text}»")
                };
                Some(Self::format(template, author, (&title, link)))
            }
        }
    }
}

/// Service::countGeometry excludes both side margins and includes reactions.
pub(in crate::ui::chats) fn show_notice(
    ui: &mut egui::Ui,
    app: &App,
    chat: &Chat,
    m: &Message,
    wide: bool,
    actions: &mut Vec<MainAction>,
) {
    const SKIP: f32 = 5.; // mediaInBubbleSkip
    if let Some(Notice::Prize(prize)) = m.notice
        && !app.ayu.streamer_mode
    {
        super::super::giveaway::prize::show(ui, app, chat, m, wide, prize, actions);
        return;
    }
    let label = Label::build(app, chat, m, actions);
    let text = app.display_text(label.as_ref().map_or(&m.text, |l| &l.text));
    let time = (!text.is_empty() && m.timestamp > 0).then(|| format_message_time(m.timestamp));
    let width = service_width(ui.available_width(), wide);
    let layout = Layout::new(ui, text, time.as_deref(), width);
    let reactions = InlineReactions::new(ui, app, chat, m);
    let inner = (width - MARGIN[0] - MARGIN[2]).max(1.);
    let extra = if reactions.is_empty() {
        0.
    } else {
        SKIP + reactions.height(inner, 0., 0.)
    };
    let height = layout.height() + extra;
    let (area, _) =
        ui.allocate_exact_size(vec2(width, MARGIN[1] + height + MARGIN[3]), Sense::hover());
    let top = area.top() + MARGIN[1];
    let center = area.center().x;
    let rect = Layout::hit_rect(area.left(), top, width, height);
    layout.paint(ui.painter(), center, top);
    if m.local_deleted || m.id <= 0 || app.extras.rendering_shot {
        return;
    }
    let response = ui.interact(
        rect,
        ui.scope_id().with(("service-notice", chat.id, m.id)),
        Sense::click(),
    );
    if response.hovered()
        && let Some(label) = label
        && let Some(pos) = response.hover_pos()
        && let Some(at) = layout.character(center, top, pos)
        && let Some((range, link)) = label.links.iter().find(|(range, _)| range.contains(&at))
    {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        layout.underline(ui.painter(), center, top, range);
        if response.clicked() {
            actions.push(link.action(chat.id, m.id));
        }
    }
    if extra > 0. {
        reactions.paint_outside(
            ui,
            app,
            chat,
            m,
            rect.with_min_y(top + layout.height() + SKIP),
            actions,
        );
    }
    message_context_menu(&response, app, chat, m, actions);
}

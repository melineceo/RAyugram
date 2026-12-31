//! Message::paintFromName, validateFromNameText and ensureFromNameStatusLink.
//! Saved Messages may have three different peers: the sender, the original
//! author and the chat we saved from. The displayed name, color and action
//! all refer to the same author. Never disclose a hidden forward.
use super::*;
use crate::model::AuthorStatus;
use egui::vec2;
use std::sync::Arc;

const ICON: f32 = 18.;

fn dialog<'a>(app: &'a RAyugramApp, chat: &'a Chat, id: i64) -> Option<&'a Chat> {
    if id == chat.id {
        return Some(chat);
    }
    app.chats
        .iter()
        .chain(&app.archived_chats)
        .find(|c| c.id == id)
}

pub(super) fn color(app: &RAyugramApp, chat: &Chat, message: &Message, selected: bool) -> Color32 {
    let sender = displayed_sender(chat, message).0;
    let id = sender
        .or_else(|| chat.broadcast.then_some(chat.id))
        .unwrap_or_default();
    if id == app.account.id
        && id != 0
        && let Some(color) = app
            .name_color
            .account_name_color(crate::ui::name_color::is_dark())
    {
        return color;
    }
    let direct = id != 0 && message.sender_id == Some(id);
    let declared = message
        .sender_name_color
        .as_ref()
        .filter(|_| direct || (sender.is_none() && chat.broadcast))
        .or_else(|| {
            app.saved_authors
                .get(&id)
                .and_then(|author| author.color.as_ref())
        })
        .or_else(|| {
            if id == chat.id {
                chat.name_color.as_ref()
            } else if !direct && id != 0 {
                dialog(app, chat, id)?.name_color.as_ref()
            } else {
                None
            }
        });
    app.name_color.history_color(declared, id, selected)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Badge<'a> {
    document: Option<i64>,
    collectible: Option<&'a str>,
}

fn badge<'a>(
    app: &'a RAyugramApp,
    chat: &'a Chat,
    message: &'a Message,
    now: i64,
) -> Option<Badge<'a>> {
    if app.ayu.hide_premium_statuses || app.ayu.streamer_mode {
        return None;
    }
    let id = displayed_sender(chat, message).0?;
    if id == 0 || (id < 0 && id == chat.id) {
        return None;
    }
    let direct = message.sender_id == Some(id);
    let saved = app.saved_authors.get(&id);
    let status = message
        .sender_status
        .as_deref()
        .filter(|_| direct)
        .or_else(|| saved.and_then(|a| a.status.as_deref()));
    let (premium, icon, slug) = if let Some(AuthorStatus {
        premium,
        icon,
        collectible,
    }) = status
    {
        (*premium, *icon, collectible.as_deref())
    } else if id == app.account.id {
        (
            app.account.premium,
            app.profile
                .as_ref()
                .and_then(|p| p.emoji_status)
                .map(|(s, expires)| (s.document, expires)),
            None,
        )
    } else if !direct && saved.is_none() {
        let data = dialog(app, chat, id)?.marks;
        (data.premium, data.status, None)
    } else {
        return None;
    };
    let document = icon
        .filter(|(doc, until)| *doc != 0 && until.is_none_or(|t| i64::from(t) > now))
        .map(|s| s.0);
    (premium || id < 0 && document.is_some()).then_some(Badge {
        document,
        collectible: if document.is_some() { slug } else { None },
    })
}

pub(super) struct Header<'a> {
    text: Arc<egui::Galley>,
    badge: Option<Badge<'a>>,
    ink: Color32,
}

impl<'a> Header<'a> {
    pub(super) fn layout(
        ui: &egui::Ui,
        app: &'a RAyugramApp,
        chat: &'a Chat,
        message: &'a Message,
        name: &str,
        size: f32,
        ink: Color32,
        width: f32,
    ) -> Self {
        let badge = (width > ICON)
            .then(|| badge(app, chat, message, chrono::Utc::now().timestamp()))
            .flatten();
        let text = message_author_galley(
            ui,
            name,
            size,
            ink,
            if badge.is_some() { width - ICON } else { width },
        );
        Self { text, badge, ink }
    }

    pub(super) fn width(&self, available: f32) -> f32 {
        if self.text.elided {
            available
        } else {
            self.text.size().x + if self.badge.is_some() { ICON } else { 0. }
        }
    }

    pub(super) fn show(
        &self,
        ui: &mut egui::Ui,
        app: &RAyugramApp,
        chat: &Chat,
        message: &Message,
        action: &mut Vec<MainAction>,
    ) {
        let pos = ui.next_widget_position();
        show_message_author(ui, chat, message, self.text.clone(), action);
        let Some(badge) = self.badge else {
            return;
        };
        let start = pos + vec2(self.text.size().x, 0.);
        let mut rect = Rect::from_min_size(start, vec2(ICON, 16.));
        if !ui.is_rect_visible(rect.expand(4.)) {
            return;
        }
        let tint = Color32::from_rgba_unmultiplied(self.ink.r(), self.ink.g(), self.ink.b(), 115);
        if let Some(doc) = badge.document {
            // AdjustCustomEmojiSize(18) == 20, skip = -1.
            rect = Rect::from_min_size(start + vec2(2., -1.), Vec2::splat(20.));
            action.push(MainAction::VisibleInlineEmoji(doc));
            app.emoji_panel.media.paint_inline_preview(
                ui,
                doc,
                rect,
                crate::ui::power::effective(ui.ctx()).emoji_status,
                tint,
            );
        } else {
            let texture = crate::ui::appearance::source_texture(
                ui,
                include_bytes!(
                    "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_premium.png"
                ),
            );
            paint_icon(ui.painter(), &texture, rect, tint);
        }
        let hit = ui
            .interact(
                rect,
                ui.scope_id()
                    .with(("from-name-status", chat.id, message.id)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if hit.clicked() {
            action.push(MainAction::AuthorStatus(
                chat.id,
                badge.collectible.map(str::to_owned),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::{history_test_message, test_dialog},
        model::{MessageAuthor, PeerNameColor},
        telegram::{Command, TelegramHandle},
    };
    use egui::{Event, Modifiers, PointerButton, RawInput, pos2};
    const ORIGINAL: i64 = -1_000_000_000_049;
    fn setup() -> (RAyugramApp, Chat, Message) {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.ayu.streamer_mode = false;
        app.ayu.hide_premium_statuses = false;
        app.account.id = 31;
        let chat = Chat::saved(&app.account);
        app.chats.push(chat.clone());
        let mut message = history_test_message(3);
        message.sender_id = Some(31);
        message.sender_name_color = Some(PeerNameColor::Palette(1));
        message.forwarded_from = Some(
            serde_json::from_value(serde_json::json!({
                "peer_id": ORIGINAL,"name":"Автор","message_id":8
            }))
            .unwrap(),
        );
        app.saved_authors.insert(
            ORIGINAL,
            MessageAuthor {
                name: "Автор".into(),
                color: Some(PeerNameColor::Palette(3)),
                status: Some(Arc::new(AuthorStatus {
                    premium: false,
                    icon: Some((122, None)),
                    collectible: Some("Example-17".into()),
                })),
            },
        );
        (app, chat, message)
    }
    #[test]
    fn saved_author_keeps_original_color_and_never_borrows_sender_status() {
        let (mut app, chat, mut item) = setup();
        for selected in [true, false] {
            let get = |app: &RAyugramApp| color(app, &chat, &item, selected);
            assert_eq!(
                get(&app),
                app.name_color
                    .history_color(Some(&PeerNameColor::Palette(3)), ORIGINAL, selected)
            );
        }
        app.saved_authors.get_mut(&ORIGINAL).unwrap().color = None;
        assert_eq!(
            color(&app, &chat, &item, false),
            palette_color(crate::ui::name_color::BASIC[0])
        );
        assert_eq!(badge(&app, &chat, &item, 100).unwrap().document, Some(122));
        app.ayu.hide_premium_statuses = true;
        assert_eq!(badge(&app, &chat, &item, 100), None);
        app.ayu.hide_premium_statuses = false;
        app.ayu.streamer_mode = true;
        assert_eq!(badge(&app, &chat, &item, 100), None);
        app.ayu.streamer_mode = false;
        item.sender_status = Some(Arc::new(AuthorStatus {
            premium: true,
            icon: Some((23, Some(105))),
            collectible: Some("Other-1".into()),
        }));
        item.forwarded_from.as_mut().unwrap().peer_id = None;
        assert_eq!(badge(&app, &chat, &item, 100), None);
        item.forwarded_from = None;
        assert_eq!(badge(&app, &chat, &item, 100).unwrap().document, Some(23));
        assert_eq!(
            badge(&app, &chat, &item, 105),
            Some(Badge {
                document: None,
                collectible: None
            })
        );
        item.sender_id = Some(ORIGINAL);
        let mut own = test_dialog(ORIGINAL);
        own.kind = ChatKind::Channel;
        assert_eq!(badge(&app, &own, &item, 100), None);
    }
    fn frame(
        app: &RAyugramApp,
        chat: &Chat,
        item: &Message,
        events: Vec<Event>,
    ) -> (Pos2, Vec<MainAction>) {
        let mut result = None;
        let mut out = app.context.run_ui(
            RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(550., 190.))),
                ..Default::default()
            },
            |ui| {
                let mut actions = Vec::new();
                let mut inner = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("author-test")
                        .max_rect(Rect::from_min_size(pos2(14., 16.), vec2(408., 90.)))
                        .layout(Layout::top_down(Align::Min)),
                );
                inner.spacing_mut().item_spacing = Vec2::ZERO;
                let header =
                    Header::layout(&inner, app, chat, item, "Автор", 13., Color32::WHITE, 408.);
                assert_eq!(header.width(408.), header.text.size().x + ICON);
                let position = inner.next_widget_position() + vec2(header.text.size().x + 8., 8.);
                header.show(&mut inner, app, chat, item, &mut actions);
                assert_eq!(inner.next_widget_position().y, 34.);
                result = Some((position, actions));
            },
        );
        out.textures_delta.clear();
        result.unwrap()
    }
    #[test]
    fn clicking_the_collectible_resolves_only_its_slug_in_the_current_chat() {
        let (mut app, chat, item) = setup();
        let (pos, _) = frame(&app, &chat, &item, vec![]);
        let click = |button| {
            let event = |pressed| Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            };
            vec![Event::PointerMoved(pos), event(true), event(false)]
        };
        let (_, right) = frame(&app, &chat, &item, click(PointerButton::Secondary));
        assert!(
            !right
                .iter()
                .any(|a| matches!(a, MainAction::AuthorStatus(..) | MainAction::OpenAuthor(_)))
        );
        let (_, left) = frame(&app, &chat, &item, click(PointerButton::Primary));
        assert!(
            left.iter()
                .any(|a| matches!(a, MainAction::VisibleInlineEmoji(122)))
        );
        let (id, slug) = left
            .into_iter()
            .find_map(|a| {
                if let MainAction::AuthorStatus(id, s) = a {
                    Some((id, s))
                } else {
                    None
                }
            })
            .unwrap();
        let (worker, mut rx) = TelegramHandle::capture();
        app.worker = Some(worker);
        crate::ui::peer_info::author_status(&mut app, id, slug);
        let Command::PeerProfilePage {
            account,
            chat,
            token,
            request: crate::telegram::peer_info::Request::Gift { slug: request, status_owner: None },
        } = rx.try_recv().unwrap()
        else {
            panic!()
        };
        assert_eq!((account, chat, request.as_str()), (31, 31, "Example-17"));
        assert!(app.peer_info.awaiting(token));
        assert!(rx.try_recv().is_err());
    }
}

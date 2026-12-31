//! The contact picker accepts one destination. It does not change the
//! composer's draft, and selecting a topic is not confirmation of a send.
use super::*;
use crate::telegram::forwarding::links::{self, Target, Thread};

pub(super) struct Share {
    owner: (i64, u64),
    item: Attachment,
    selected: Option<Recipient>,
}

struct Recipient {
    chat: Chat,
    topic: Option<i32>,
    direct: Option<saved::Source>,
}

impl Share {
    pub fn new(app: &App, item: Attachment) -> Self {
        Self {
            owner: (app.account.id, app.auth_generation),
            item,
            selected: None,
        }
    }
    pub fn confirming(&self) -> bool {
        self.selected.is_some()
    }

    fn allowed(&self, app: &App, recipient: &Recipient) -> bool {
        let id = recipient.chat.id;
        if self.owner != (app.account.id, app.auth_generation)
            || app.ayu.streamer_mode
            || app.sending.contains(&id)
            || app
                .forwarding
                .pending
                .values()
                .any(|job| job.destinations.contains(&id))
        {
            return false;
        }
        if id == app.account.id {
            return id > 0 && recipient.topic.is_none() && recipient.direct.is_none();
        }
        let chat = app
            .chats
            .iter()
            .chain(&app.archived_chats)
            .find(|c| c.id == id)
            .unwrap_or(&recipient.chat);
        if !recipients::acceptable(app, chat)
            || chat.community
            || chat.forum != recipient.topic.is_some()
            || chat.direct_messages != recipient.direct.is_some()
        {
            return false;
        }
        if let Some(dialog) = app.filter_dialogs.get(&id) {
            let restrictions = if let Some(rights) = dialog.channel_menu {
                if !rights.joined && !rights.manage_direct {
                    return false;
                }
                rights.attachments
            } else {
                dialog.private_attachments
            };
            if match self.item {
                Attachment::Contact(_) => restrictions.other,
                Attachment::Story(_) => restrictions.photos || restrictions.videos,
                Attachment::Music(_) => restrictions.music,
            } {
                return false;
            }
        }
        true
    }

    pub fn choose(
        &mut self,
        app: &mut App,
        id: i64,
        chat: Option<Chat>,
        topic: Option<i32>,
        direct: Option<saved::Source>,
        error: &mut Option<String>,
    ) -> bool {
        let Some(chat) = chat
            .filter(|c| c.id == id)
            .or_else(|| (id > 0 && id == app.account.id).then(|| Chat::saved(&app.account)))
        else {
            return false;
        };
        let target = Recipient {
            chat,
            topic,
            direct,
        };
        if !self.allowed(app, &target) {
            *error = Some(
                tr(
                    "lng_forward_share_cant",
                    "В этот чат нельзя отправлять сообщения.",
                )
                .into(),
            );
            return false;
        }
        self.selected = Some(target);
        id == app.account.id && self.send(app, error)
    }

    pub fn confirm(&mut self, root: &egui::Ui, app: &mut App, error: &mut Option<String>) -> bool {
        let Some(target) = &self.selected else {
            return false;
        };
        if self.owner != (app.account.id, app.auth_generation) {
            return true;
        }
        let title = if target.chat.kind == ChatKind::Private {
            target.chat.title.clone()
        } else {
            format!("«{}»", target.chat.title)
        };
        let question = match self.item {
            Attachment::Contact(_) => tr(
                "lng_forward_share_contact",
                "Поделиться контактом с {recipient}?",
            )
            .replace("{recipient}", &title),
            Attachment::Music(_) => format!("Переслать аудиофайл в {title}?"),
            Attachment::Story(_) => format!("Переслать историю в {title}?"),
        };
        let mut send = false;
        let mut cancel = false;
        let modal = join::dialog(root, "share-profile-confirm").show(root.ctx(), |ui| {
            let w = (crate::ui::window::body_rect(root).width() - 20.).clamp(200., 320.);
            let mut layout = egui::text::LayoutJob::simple(
                question,
                FontId::proportional(14.),
                color("boxTextFg"),
                w - 48.,
            );
            layout.sections[0].format.line_height = Some(22.);
            let galley = ui.painter().layout_job(layout);
            let (r, _) = ui.allocate_exact_size(vec2(w, galley.size().y + 88.), Sense::hover());
            ui.painter()
                .galley(r.min + vec2(24., 18.), galley, color("boxTextFg"));
            (send, cancel) = join::footer(ui, r, tr("lng_forward_send", "Отправить"), true);
        });
        if cancel || modal.should_close() {
            self.selected = None;
            return false;
        }
        if send || root.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
            return self.send(app, error);
        }
        false
    }

    fn send(&mut self, app: &mut App, error: &mut Option<String>) -> bool {
        let Some(target) = self.selected.take() else {
            return false;
        };
        if app.worker.is_none() || !self.allowed(app, &target) {
            *error = Some("Сейчас нельзя отправить сообщение.".into());
            return false;
        }
        let id = target.chat.id;
        let token = app.next_request_id();
        let ghost = app.ayu.ghost_profile(app.account.id as u64).reduce();
        let thread = if let Some(ref row) = target.direct {
            Thread::Inbox(row.peer.clone())
        } else if let Some(topic) = target.topic {
            Thread::Topic(topic)
        } else {
            Thread::Chat
        };
        let request = links::Share {
            author: None,
            account: self.owner.0,
            generation: self.owner.1,
            token,
            targets: vec![Target {
                chat: id,
                thread,
                silent: ghost.send_without_sound || app.silent_posts(id),
            }],
            attachment: Some(self.item.clone()),
            text: Default::default(),
            schedule: ghost
                .use_scheduled_messages
                .then(|| (chrono::Utc::now().timestamp() + 12) as i32),
            repeat: None,
        };
        app.forwarding.pending.insert(
            token,
            Pending {
                destinations: vec![id],
                action: PendingAction::Link,
            },
        );
        app.send(Command::ShareLink(Box::new(request)));
        app.after_action();
        if id != app.account.id {
            app.peer_info = Default::default();
            if !app
                .chats
                .iter()
                .chain(&app.archived_chats)
                .any(|c| c.id == id)
            {
                app.select_discovered_chat(target.chat);
            } else {
                app.select_chat(id);
            }
            if let Some(topic) = target.topic {
                app.select_forum_topic(id, topic);
            }
            if let Some(row) = target.direct {
                if app.direct_topics.chat != Some(id) {
                    app.direct_topics = Default::default();
                    app.direct_topics.chat = Some(id);
                }
                let peer = row.id;
                if !app.direct_topics.rows.iter().any(|p| p.id == peer) {
                    app.direct_topics.rows.push(row);
                }
                app.select_direct_topic(id, Some(peer));
            }
        }
        true
    }
}

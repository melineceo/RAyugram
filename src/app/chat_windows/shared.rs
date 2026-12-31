//! Shared media has a different identity from an open history. In particular,
//! opening a gallery must never move a composer or mark a chat as read.
use super::*;
use crate::telegram::peer_info::Category;

pub(super) const MAX_WIDTH: f32 = 419.;

pub(super) struct Section {
    pub(super) chat: Chat,
    pub(super) kind: Category,
}

impl Section {
    pub(super) fn title(&self, app: &RAyugramApp) -> String {
        let title = ui::peer_info::shared_title(self.kind);
        if app.settings.window_title.hide_chat_name || app.ayu.streamer_mode {
            return title.to_owned();
        }
        let peer = app
            .chats
            .iter()
            .chain(&app.archived_chats)
            .find(|c| c.id == self.chat.id)
            .unwrap_or(&self.chat);
        format!("{} @ {title}", app.chat_display_title(peer))
    }
}

impl RAyugramApp {
    /// A plain click focuses a matching detached section before considering
    /// inline navigation. Ctrl and middle click also allow a new viewport.
    pub(crate) fn show_shared_media(
        &mut self,
        chat: &Chat,
        kind: Category,
        separate: bool,
    ) -> bool {
        let owner = (self.account.id, self.auth_generation);
        if owner.0 == 0
            || self.passcode.locked()
            || self.signing_out
            || chat.id == 0
            || chat.id == owner.0
        {
            return false;
        }
        let id = egui::ViewportId::from_hash_of(("shared-media", owner, chat.id, kind as u8));
        if let Some(window) = self
            .chat_windows
            .entries
            .iter_mut()
            .find(|w| w.owner == owner && w.id == id && w.shared.is_some())
        {
            window.focus = true;
        } else if separate {
            self.chat_windows.entries.push(Window {
                owner,
                id,
                focus: true,
                pane: Box::default(),
                archive: None,
                direct: None,
                shared: Some(Box::new(Section {
                    chat: chat.clone(),
                    kind,
                })),
                #[cfg(windows)]
                hwnd: 0,
            });
        } else {
            return false;
        }
        self.context.request_repaint();
        true
    }
    pub(super) fn reopen_shared(&mut self, section: Section) -> bool {
        self.show_shared_media(&section.chat, section.kind, true)
    }
    /// Shared media search can return a message outside the history slice.
    /// Do not splice it into the history or disturb its paging anchors.
    pub(crate) fn message_for_action(&self, chat: i64, id: i32) -> Option<&Message> {
        let owner = (self.account.id, self.auth_generation);
        self.message(chat, id)
            .or_else(|| self.peer_info.media_message(chat, id))
            .or_else(|| self.profile_side.media_message(chat, id))
            .or_else(|| {
                self.chat_windows
                    .entries
                    .iter()
                    .filter(|w| w.owner == owner)
                    .find_map(|w| {
                        w.pane
                            .peer_info
                            .media_message(chat, id)
                            .or_else(|| w.pane.profile_side.media_message(chat, id))
                    })
            })
            .or_else(|| self.extras.music.source_message(chat,id))
            .or_else(|| self.voice.source(owner,chat,id))
    }

    pub(in crate::app) fn clear_removed_media(&mut self, chat: Option<i64>, ids: &[i32]) {
        if ids.is_empty() {
            return;
        }
        let ids: std::collections::HashSet<_> = ids.iter().copied().collect();
        self.extras.music.deleted(chat,&ids);
        let visit = |app: &mut Self| {
            app.peer_info.remove_media(chat, &ids);
            app.profile_side.remove_media(chat, &ids);
        };
        visit(self);
        self.for_each_child(visit);
    }

    pub(in crate::app) fn child_media_id(&self, chat: i64, message: i32) -> Option<i64> {
        let owner = (self.account.id, self.auth_generation);
        self.chat_windows
            .entries
            .iter()
            .filter(|w| w.owner == owner)
            .find_map(|w| {
                w.pane
                    .peer_info
                    .media_id(chat, message)
                    .or_else(|| w.pane.profile_side.media_id(chat, message))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_kind_is_part_of_the_window_identity_and_the_history_stays_open() {
        let mut app = super::super::tests::app();
        let chat = test_dialog(51);
        app.selected_chat = Some(51);
        app.set_composer_draft(51, "test".to_owned());
        assert!(!app.show_shared_media(&chat, Category::Links, false));
        assert!(app.show_shared_media(&chat, Category::Links, true));
        assert!(app.show_shared_media(&chat, Category::Files, true));
        assert_eq!(app.chat_windows.entries.len(), 2);
        let first = app.chat_windows.entries[0].id;
        assert_ne!(first, app.chat_windows.entries[1].id);
        app.chat_windows.entries[0].focus = false;
        assert!(app.show_shared_media(&chat, Category::Links, false));
        assert!(app.chat_windows.entries[0].focus);
        assert_eq!(app.chat_windows.entries.len(), 2);
        assert_eq!(app.chat_windows.other_chats().count(), 0);
        let section = app.chat_windows.entries.remove(0).shared.unwrap();
        app.remember_closed(51, Closed::Shared(section));
        assert!(app.reopen_peer_window());
        assert_eq!(app.chat_windows.entries[1].id, first);
        assert_eq!(app.selected_chat, Some(51));
        assert_eq!(app.composer_draft(51), "test");
    }

    #[test]
    fn direct_message_windows_share_the_parent_channel_name() {
        let mut app = super::super::tests::app();
        let mut chat = test_dialog(-1_000_000_000_017);
        chat.direct_messages = true;
        chat.title = "Канал Messages".to_owned();
        app.direct_channels.insert(
            chat.id,
            crate::telegram::LinkedChannel {
                id: -1_000_000_000_018,
                title: "Канал".to_owned(),
                manage_direct: Some(true),
            },
        );
        app.settings.window_title.hide_chat_name = false;
        app.settings.window_title.hide_total_unread = true;
        app.selected_chat = Some(chat.id);
        app.chats.push(chat.clone());
        let section = Section {
            chat,
            kind: Category::Files,
        };
        assert_eq!(section.title(&app), "Канал @ Файлы");
        assert_eq!(app.window_title(), "Канал");
        app.ayu.streamer_mode = true;
        assert_eq!(section.title(&app), "Файлы");
        assert_eq!(app.window_title(), "RAyugram");
    }

    #[test]
    fn media_window_respects_title_privacy_and_auth_generation() {
        let mut app = super::super::tests::app();
        assert!(!app.show_shared_media(&test_dialog(app.account.id), Category::Photos, true));
        assert!(app.show_shared_media(&test_dialog(51), Category::Links, true));
        let section = app.chat_windows.entries.pop().unwrap().shared.unwrap();
        app.settings.window_title.hide_chat_name = false;
        assert_eq!(section.title(&app), "51 @ Общие ссылки");
        app.settings.window_title.hide_chat_name = true;
        assert_eq!(section.title(&app), "Общие ссылки");
        app.remember_closed(51, Closed::Shared(section));
        app.auth_generation += 1;
        assert!(!app.reopen_peer_window());
        assert!(app.chat_windows.entries.is_empty());
    }
}

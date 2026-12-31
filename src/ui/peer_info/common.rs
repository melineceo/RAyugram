//! Info::CommonGroups. The page cursor is independent of the members tab.
use super::*;
use crate::ui::{chats, peer_list_badges::Badges};

#[derive(Default)]
pub(super) struct List {
    pub pending: Option<u64>,
    rows: Vec<Chat>,
    visited: std::collections::HashSet<i64>,
    next: Option<i64>,
    error: Option<String>,
    filter: String,
}

impl List {
    pub fn searching(&self) -> bool {
        self.rows.len() > 20
    }
    pub fn more(&self) -> bool {
        self.pending.is_none() && self.next.is_some() && self.error.is_none()
    }

    pub fn begin(&mut self, token: u64) -> bool {
        if self.pending.is_some() {
            return false;
        }
        self.pending = Some(token);
        self.error = None;
        true
    }
    pub fn receive(&mut self, result: Result<Page, String>) {
        self.pending = None;
        match result {
            Ok(Page::CommonGroups(peers, next)) => {
                self.visited.insert(self.next.unwrap_or_default());
                for peer in peers {
                    let chat = crate::telegram::discovery_chat(&peer, title(&peer));
                    if chat.id != 0 && !self.rows.iter().any(|row| row.id == chat.id) {
                        self.rows.push(chat);
                    }
                }
                self.next = next.filter(|id| !self.visited.contains(id));
            }
            Err(e) => self.error = Some(e),
            _ => self.error = Some("Не удалось загрузить общие группы".into()),
        }
    }
    pub fn search(&mut self, ui: &mut egui::Ui) {
        media::search_field(ui, &mut self.filter, false, "common-groups-search");
    }
}

pub(super) fn load(app: &mut RAyugramApp, id: i64) {
    let list = &app.peer_info.common;
    if list.pending.is_none() && (list.visited.is_empty() || list.next.is_some()) {
        request(app, id, Request::CommonGroups(list.next.unwrap_or(0)));
    }
}
pub(super) fn open(app: &mut RAyugramApp, id: i64) {
    if let Some(chat) = app
        .peer_info
        .common
        .rows
        .iter()
        .find(|c| c.id == id)
        .cloned()
    {
        app.peer_info = State::default();
        app.select_discovered_chat(chat);
    }
}
pub(super) fn page(ui: &mut egui::Ui, app: &RAyugramApp, actions: &mut Vec<Action>) {
    let list = &app.peer_info.common;
    let query = list.filter.to_lowercase();
    ui.add_space(2.);
    let mut found = false;
    for chat in &list.rows {
        let title = app.display_text(app.chat_display_title(chat));
        if !query.is_empty()
            && !query.split_whitespace().all(|term| {
                title
                    .to_lowercase()
                    .split_whitespace()
                    .any(|word| word.starts_with(term))
            })
        {
            continue;
        }
        found = true;
        let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 52.), Sense::click());
        if !ui.is_rect_visible(r) {
            continue;
        }
        let hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
        if hit.hovered() {
            ui.painter().rect_filled(r, 0., color("windowBgOver"));
        }
        chats::paint_search_avatar(ui, app, chat, r.left_center() + vec2(36., 0.), 40.);
        Badges::for_peer(app, chat.id, Some(chat), None).paint(
            ui,
            app,
            title,
            Rect::from_min_max(r.min + vec2(71., 16.), r.max - vec2(16., 16.)),
            color("windowFg"),
            hit.hovered(),
        );
        if hit.clicked() {
            actions.push(Action::OpenCommon(chat.id));
        }
    }
    if let Some(error) = &list.error {
        error_row(ui, error, Action::LoadMore, actions);
    } else if list.pending.is_some() {
        spinner(ui);
    } else if !found && !list.more() {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 78.), Sense::hover());
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            if query.is_empty() {
                "Нет общих групп"
            } else {
                "Ничего не найдено"
            },
            FontId::proportional(13.),
            color("windowSubTextFg"),
        );
    }
    ui.add_space(8.);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cursor_is_scoped_paginated_and_retryable() {
        let mut list = List::default();
        assert!(list.begin(1));
        assert!(!list.begin(2));
        list.receive(Ok(Page::CommonGroups(vec![], Some(75))));
        assert!(list.more());
        assert!(list.begin(3));
        list.receive(Err("offline".into()));
        assert!(!list.more());
        assert_eq!(list.next, Some(75));
        assert!(list.begin(4));
        list.receive(Ok(Page::CommonGroups(vec![], Some(75))));
        assert!(!list.more());
    }
}

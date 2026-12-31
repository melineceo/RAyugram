//! The same account can have several composable histories open. The chosen
//! identity is read from that history's channelFull, including discussion groups.
use crate::{
    app::RAyugramApp as App,
    model::Chat,
    telegram::{
        Command,
        channel_tools::{
            Page, Request,
            send_as::{self as api, Author, DefaultAuthor, Room, Row},
        },
    },
};
use eframe::egui;
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

mod view;
pub(crate) use view::button;
#[cfg(test)]
mod tests;

const REFRESH: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Access {
    room: Room,
    fallback: DefaultAuthor,
    premium: bool,
}

struct List {
    access: Access,
    last: Instant,
    pending: Option<(u64, Option<i64>)>,
    rows: Vec<Row>,
}

impl List {
    fn selected(&self, default: Option<i64>) -> Option<&Row> {
        if self.rows.len() < 2 {
            return None;
        }
        let room = self.access.room;
        let id = default.unwrap_or(match self.access.fallback {
            DefaultAuthor::Personal => room.account,
            DefaultAuthor::Anonymous => room.chat,
        });
        self.rows
            .iter()
            .find(|r| r.author.id() == id)
            .or_else(|| self.rows.first())
    }
}

#[derive(Default)]
pub(super) struct State {
    lists: HashMap<i64, List>,
    chooser: Option<Access>,
    premium_until: Option<Instant>,
}

impl State {
    pub(super) fn open(&self) -> bool {
        self.chooser.is_some()
    }

    pub(super) fn reconnect(&mut self, in_flight: &mut HashSet<(i64, u64)>) {
        for (&chat, list) in &self.lists {
            if let Some((token, _)) = list.pending {
                in_flight.remove(&(chat, token));
            }
        }
        *self = Self::default();
    }

    pub(super) fn expects(&self, chat: i64, token: u64) -> bool {
        self.lists
            .get(&chat)
            .and_then(|l| l.pending)
            .is_some_and(|p| p.0 == token)
    }

    fn close(&mut self) {
        self.chooser = None;
        self.premium_until = None;
    }

    fn refresh(&mut self, access: Access, now: Instant) -> bool {
        let chat = access.room.chat;
        self.lists.retain(|&id, l| {
            id == chat || l.pending.is_some() || now.saturating_duration_since(l.last) < REFRESH
        });
        if let Some(list) = self.lists.get_mut(&chat).filter(|l| l.access == access) {
            if list.pending.is_some()
                || self.chooser == Some(access)
                || now.saturating_duration_since(list.last) < REFRESH
            {
                return false;
            }
            list.last = now;
        } else {
            self.lists.insert(
                chat,
                List {
                    access,
                    last: now,
                    pending: None,
                    rows: vec![],
                },
            );
            if self.chooser.is_some_and(|old| old.room.chat == chat) {
                self.close();
            }
        }
        true
    }
}

fn access(app: &App, chat: i64) -> Option<(Access, Option<i64>)> {
    if chat >= 0 || app.account.id <= 0 || app.signing_out || !app.forum_writable(chat) {
        return None;
    }
    let default = if let Some(thread) = app.discussion(chat) {
        let target = thread.target.as_ref().filter(|t| t.writable)?;
        target.default_send_as
    } else {
        if app.selected_chat != Some(chat) || app.channel_tools.detail_chat != Some(chat) {
            return None;
        }
        app.channel_tools.details.as_ref()?.default_send_as
    };
    let fallback = super::menu_rights(app, chat)?.send_as?;
    Some((
        Access {
            room: Room {
                account: app.account.id,
                generation: app.auth_generation,
                chat,
            },
            fallback,
            premium: app.account.premium,
        },
        default,
    ))
}

fn selected(app: &App, chat: i64) -> Option<&Row> {
    let (access, default) = access(app, chat)?;
    app.channel_tools
        .send_as
        .lists
        .get(&chat)
        .filter(|l| l.access == access)?
        .selected(default)
}

/// Snapshot at submission time. Nothing is inherited from a different pane,
/// the parent of a linked discussion, or the previous login.
pub(crate) fn author(app: &App, chat: i64) -> Option<Author> {
    selected(app, chat).map(|row| row.author)
}

pub(crate) fn prepare(app: &mut App, chat: &Chat, editing: bool) -> bool {
    if editing || chat.direct_messages || chat.marks.inaccessible {
        return false;
    }
    let Some((access, _)) = access(app, chat.id) else {
        return false;
    };
    if app.worker.is_some() && !app.connecting && !app.connection_failed {
        if app.channel_tools.send_as.refresh(access, Instant::now()) {
            request(app, access, None);
        }
        if let Some(list) = app.channel_tools.send_as.lists.get(&chat.id)
            && list.pending.is_none()
            && !app.channel_tools.send_as.open()
        {
            app.context
                .request_repaint_after(REFRESH.saturating_sub(list.last.elapsed()));
        }
    }
    selected(app, chat.id).is_some()
}

fn request(app: &mut App, access: Access, choose: Option<i64>) {
    let token = app.next_request_id();
    let chat = access.room.chat;
    let Some(list) = app
        .channel_tools
        .send_as
        .lists
        .get_mut(&chat)
        .filter(|l| l.access == access && l.pending.is_none())
    else {
        return;
    };
    list.pending = Some((token, choose));
    app.send(Command::ChannelTools {
        chat,
        token,
        request: Request::SendAs(api::Request {
            room: access.room,
            choose,
            premium: access.premium,
        }),
    });
}

pub(super) fn receive(app: &mut App, chat: i64, token: u64, result: Result<Page, String>) {
    let state = &mut app.channel_tools.send_as;
    if !state.expects(chat, token) {
        return;
    }
    let Some(list) = state.lists.get_mut(&chat) else {
        return;
    };
    let Some((_, chosen)) = list.pending.take() else {
        return;
    };
    let key = list.access;
    if (key.room.account, key.room.generation) != (app.account.id, app.auth_generation)
        || app.signing_out
    {
        state.lists.remove(&chat);
        if state.chooser == Some(key) {
            state.close();
        }
        return;
    }
    let page = match result {
        Ok(Page::SendAs(reply)) if reply.room == key.room && reply.saved == chosen => reply,
        Err(reason) if chosen.is_some() && state.chooser == Some(key) => {
            app.status_notice = Some((reason, Instant::now()));
            return;
        }
        _ => return,
    };
    list.rows = page.rows;
    if let Some(id) = chosen {
        if state.chooser == Some(key) {
            state.close();
        }
        if app.channel_tools.detail_chat == Some(chat)
            && let Some(detail) = &mut app.channel_tools.details
        {
            detail.default_send_as = Some(id);
        }
        if let Some(thread) = app.channel_tools.discussion.as_mut()
            && let Some(target) = thread.target.as_mut().filter(|t| t.chat.id == chat)
        {
            target.default_send_as = Some(id);
        }
    }
    app.context.request_repaint();
}

fn choose(app: &mut App, key: Access, id: i64) {
    let chat = key.room.chat;
    if app.channel_tools.send_as.chooser != Some(key)
        || access(app, chat).is_none_or(|(actual, _)| actual != key)
        || selected(app, chat).is_none_or(|r| r.author.id() == id)
    {
        return;
    }
    let state = &mut app.channel_tools.send_as;
    let Some(row) = state
        .lists
        .get(&chat)
        .filter(|l| l.pending.is_none())
        .and_then(|l| l.rows.iter().find(|r| r.author.id() == id))
    else {
        return;
    };
    if row.premium_required && !key.premium {
        state.premium_until = Some(Instant::now() + Duration::from_secs(5));
    } else if app.worker.is_some() && !app.connecting && !app.connection_failed {
        request(app, key, Some(id));
    }
}

pub(super) fn dialog(root: &mut egui::Ui, app: &mut App) -> bool {
    let Some(key) = app.channel_tools.send_as.chooser else {
        return false;
    };
    let chat = key.room.chat;
    if access(app, chat).is_none_or(|(actual, _)| actual != key) || selected(app, chat).is_none() {
        app.channel_tools.send_as.close();
        return false;
    }
    match view::show(root, app, key) {
        view::Decision::Keep => {}
        view::Decision::Close => app.channel_tools.send_as.close(),
        view::Decision::Premium => {
            app.channel_tools.send_as.close();
            app.open_settings(crate::ui::SettingsPage::Premium);
        }
        view::Decision::Choose(id) => choose(app, key, id),
    }
    true
}

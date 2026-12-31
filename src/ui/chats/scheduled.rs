//! A separate view, like history_view_scheduled_section.cpp. Views own
//! their input and popups. Telegram's history and update stream are shared.
mod actions;
pub(in crate::ui) use actions::article_date;
mod display;
use super::RAyugramApp as App;
use crate::telegram::{
    Command,
    scheduled::{Body, Change, Completion, Date, Request, Rows, Target},
};
use crate::ui::forwarding::{Options, schedule};
pub(super) use actions::{edit, menu};
use eframe::egui::{self, Ui};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

const TTL: Duration = Duration::from_secs(60);
#[derive(Default)]
struct Entry {
    loaded: Option<Instant>,
    read: Option<(u64, Instant)>,
    rows: Option<Arc<Rows>>,
    error: Option<String>,
}
#[derive(Default)]
pub(crate) struct Cache {
    entries: HashMap<i64, Entry>,
    writes: HashMap<i64, Write>,
}
struct Write {
    token: u64,
    draft: Option<((i64, Option<i32>), String, Option<i32>)>,
}
pub(crate) fn message(app: &App, chat: i64, key: i32) -> Option<&crate::model::Message> {
    app.scheduled_cache
        .entries
        .get(&chat)?
        .rows
        .as_deref()?
        .messages
        .iter()
        .find(|m| m.id == key)
}
pub(in crate::ui) fn forms(app: &App, chat: i64) -> (bool, bool) {
    if !can_open(app, chat) || !app.scheduled.active(chat) || busy(app, chat) {
        return (false, false);
    }
    app.chats
        .iter()
        .chain(&app.archived_chats)
        .find(|c| c.id == chat)
        .map(|c| {
            super::attach_menu::forms(
                c,
                app.account.premium,
                crate::ui::send_files::restrictions(app, chat),
            )
        })
        .unwrap_or_default()
}
#[derive(Default)]
pub(crate) struct State {
    pub(in crate::ui) requested: Option<i64>,
    view: Option<View>,
    subscribed: Option<Target>,
    drafts: HashMap<(i64, Option<i32>), String>,
    pending: HashMap<i64, u64>,
}
struct View {
    target: Target,
    topic: Option<i32>,
    prompt: Option<actions::Prompt>,
    saved_edit: Option<(i64, crate::model::Message, crate::app::ComposeMode)>,
    saved_before: Option<crate::text::composer::DraftEmoji>,
    saved_reply: Option<crate::telegram::reply::Details>,
    saved_field: crate::ui::chats::field::State,
    saved_input: egui::text_edit::TextEditState,
}
impl State {
    pub(crate) fn active(&self, chat: i64) -> bool {
        self.view.as_ref().is_some_and(|v| v.target.chat == chat)
    }
    fn key(&self, chat: i64) -> Option<(i64, Option<i32>)> {
        self.view
            .as_ref()
            .filter(|v| v.target.chat == chat)
            .map(|v| (chat, v.topic))
    }
    pub(crate) fn draft(&self, chat: i64) -> Option<&str> {
        let key = self.key(chat)?;
        Some(
            self.drafts
                .get(&key)
                .map(String::as_str)
                .unwrap_or_default(),
        )
    }
    pub(crate) fn draft_mut(&mut self, chat: i64) -> Option<&mut String> {
        let key = self.key(chat)?;
        Some(self.drafts.entry(key).or_default())
    }
    pub(crate) fn editing(&self) -> bool {
        self.view.as_ref().is_some_and(|v| v.prompt.is_some())
    }
}
fn target(app: &App, chat: i64) -> Target {
    Target {
        account: app.account.id,
        generation: app.auth_generation,
        chat,
    }
}
fn can_open(app: &App, chat: i64) -> bool {
    app.account.id > 0
        && !app.signing_out
        && !app.chat_search_active
        && app.selected_chat == Some(chat)
        && app.forum_writable(chat)
        && app.channel_tools.discussion.is_none()
        && app
            .chats
            .iter()
            .chain(&app.archived_chats)
            .find(|c| c.id == chat)
            .is_some_and(|c| app.can_publish(c) && !c.direct_messages && !c.community)
}
pub(in crate::ui) fn shortcut(app: &mut App) -> bool {
    let Some(chat) = app.selected_chat else {
        return false;
    };
    if !can_open(app, chat)
        || app.voice.has_draft()
        || app.sending.contains(&chat)
        || app.pending_schedule.is_some()
    {
        return false;
    }
    if app.scheduled.active(chat) {
        return true;
    }
    leave(app);
    app.close_emoji_panel();
    let field = super::compose_field_id(chat);
    let saved_input = egui::text_edit::TextEditState::load(&app.context, field).unwrap_or_default();
    egui::text_edit::TextEditState::default().store(&app.context, field);
    app.context.data_mut(|d| d.remove::<bool>(field.with("compose-ime")));
    app.scheduled.view = Some(View {
        saved_input,
        target: target(app, chat),
        topic: app.composer_topic(chat),
        prompt: None,
        saved_before: app.before_edit.take(),
        saved_reply: app.reply_data.take(),
        saved_edit: app.compose_message.take(),
        saved_field: std::mem::take(&mut app.field_editor),
    });
    read(app, chat);
    app.context.request_repaint();
    true
}
pub(crate) fn leave(app: &mut App) {
    app.scheduled.subscribed = None;
    if app.scheduled.view.is_some() {
        app.cancel_compose();
    }
    if let Some(view) = app.scheduled.view.take() {
        app.before_edit = view.saved_before;
        app.reply_data = view.saved_reply;
        app.close_emoji_panel();
        app.compose_message = view.saved_edit;
        app.field_editor = view.saved_field;
        let field = super::compose_field_id(view.target.chat);
        view.saved_input.store(&app.context, field);
        app.context.data_mut(|d| d.remove::<bool>(field.with("compose-ime")));
        app.pending_schedule = None;
        app.context.request_repaint();
    }
}
pub(crate) fn invalidate(app: &mut App, changed: Target) {
    if changed != target(app, changed.chat) {
        return;
    }
    if let Some(entry) = app.scheduled_cache.entries.get_mut(&changed.chat) {
        entry.loaded = None;
        entry.read = None;
    }
    app.context.request_repaint();
}
pub(crate) fn modified(app: &mut App, chat: i64) {
    invalidate(app, target(app, chat));
}
fn read(app: &mut App, chat: i64) {
    if app.worker.is_none() || !can_open(app, chat) {
        return;
    }
    let right_now = Instant::now();
    // AyuGram requests a snapshot when subscribing to a history. While the
    // same view remains open Telegram pushes changes. The one minute limit
    // guards new subscriptions, it is not a polling interval.
    let current = target(app, chat);
    let same_view = app.scheduled.subscribed.replace(current) == Some(current);
    let old = app.scheduled_cache.entries.get(&chat);
    if old.is_some_and(|e| {
        e.read
            .is_some_and(|(_, t)| right_now.duration_since(t) < TTL)
            || e.loaded.is_some_and(|t| same_view || right_now.duration_since(t) < TTL)
    }) {
        return;
    }
    app.scheduled_cache.entries.retain(|&c, e| {
        c == chat
            || e.read
                .map(|(_, t)| t)
                .or(e.loaded)
                .is_some_and(|t| right_now.duration_since(t) < TTL * 2)
    });
    let token = app.next_request_id();
    let entry = app.scheduled_cache.entries.entry(chat).or_default();
    entry.read = Some((token, right_now));
    entry.error = None;
    app.send(Command::Scheduled(Request {
        target: target(app, chat),
        token,
        change: Change::Read,
    }));
}
pub(in crate::ui) fn toggle_visible(app: &mut App, chat: i64) -> bool {
    if app.scheduled.active(chat) || !can_open(app, chat) {
        return false;
    }
    read(app, chat);
    app.scheduled_cache
        .entries
        .get(&chat)
        .and_then(|e| e.rows.as_deref())
        .is_some_and(|r| !r.messages.is_empty())
}
pub(crate) fn receive(app: &mut App, reply: Completion) {
    let chat = reply.target.chat;
    if target(app, chat) != reply.target {
        return;
    }
    if app
        .scheduled_cache
        .writes
        .get(&chat)
        .is_some_and(|w| w.token == reply.token)
    {
        let write = app.scheduled_cache.writes.remove(&chat).unwrap();
        let clear = |a: &mut App| {
            if a.scheduled.pending.get(&chat) != Some(&write.token) {
                return;
            }
            a.scheduled.pending.remove(&chat);
            if reply.result.is_err() {
                return;
            }
            if let Some((key, text, edit)) = &write.draft
                && a.scheduled.drafts.get(key) == Some(text)
            {
                if let Some(id) = edit {
                    if a.scheduled.key(chat) == Some(*key)
                        && a.compose_message
                            .as_ref()
                            .is_some_and(|(c, m, _)| *c == chat && m.id == *id)
                    {
                        a.cancel_compose();
                    }
                } else {
                    a.scheduled.drafts.remove(key);
                    a.composer_emoji
                        .remove(&(chat, Some(-key.1.unwrap_or(0).max(0) - 1)));
                }
            }
        };
        clear(app);
        app.for_each_child(clear);
        if let Err(error) = reply.result {
            app.global_error = Some(error);
        }
        modified(app, chat);
        return;
    }
    let Some(e) = app.scheduled_cache.entries.get_mut(&chat) else {
        return;
    };
    if !e.read.is_some_and(|(token, _)| token == reply.token) {
        return;
    }
    e.read = None;
    e.loaded = Some(Instant::now());
    match reply.result {
        Ok(Some(next)) => {
            e.rows = Some(Arc::new(next));
            e.error = None;
        }
        Ok(None) => e.loaded = None,
        Err(err) => e.error = Some(err),
    }
    app.context.request_repaint();
}

pub(super) fn busy(app: &App, chat: i64) -> bool {
    app.scheduled.active(chat) && app.scheduled_cache.writes.contains_key(&chat)
}
fn submit(app: &mut App, chat: i64, change: Change) -> bool {
    if !app.scheduled.active(chat)
        || !can_open(app, chat)
        || busy(app, chat)
        || app.worker.is_none()
    {
        return false;
    }
    let token = app.next_request_id();
    let draft = match &change {
        Change::Post { body, .. } if matches!(**body, Body::Text(..)) => app
            .scheduled
            .key(chat)
            .map(|k| (k, app.composer_draft(chat).to_owned(), None)),
        Change::Edit { text: Some(_), .. } => app.compose_message.as_ref().and_then(|(_, m, _)| {
            app.scheduled
                .key(chat)
                .map(|k| (k, app.composer_draft(chat).to_owned(), Some(m.id)))
        }),
        _ => None,
    };
    app.scheduled.pending.insert(chat, token);
    app.scheduled_cache
        .writes
        .insert(chat, Write { token, draft });
    app.send(Command::Scheduled(Request {
        target: target(app, chat),
        token,
        change,
    }));
    true
}
pub(in crate::ui) fn date(app: &App, chat: i64, opts: Options) -> Option<Date> {
    let at = opts.schedule?;
    let date = Date {
        at,
        repeat: opts.repeat,
        silent: crate::ui::send_files::options(app, chat, opts).0,
    };
    date.valid(chrono::Utc::now().timestamp()).then_some(date)
}
pub(in crate::ui) fn publish(app: &mut App, chat: i64, body: Body, opts: Options) -> bool {
    if matches!(&body, Body::Poll(_)) && !forms(app, chat).0
        || matches!(&body, Body::Checklist(_)) && !forms(app, chat).1
    {
        return false;
    }
    let Some(date) = date(app, chat, opts) else {
        return false;
    };
    let Some((_, topic)) = app.scheduled.key(chat) else {
        return false;
    };
    submit(
        app,
        chat,
        Change::Post {
            author: crate::ui::channel_tools::send_as::author(app, chat),
            date,
            topic,
            body: Box::new(body),
        },
    )
}
pub(in crate::ui) fn send_text(app: &mut App, chat: i64, draft: String, opts: Options) {
    let text = draft.trim();
    if text.is_empty() {
        return;
    }
    let body = app
        .composer_emoji
        .get(&(chat, app.composer_format_topic(chat)))
        .map_or_else(
            || crate::text::composer::parse_outgoing(text),
            |s| s.outgoing(text),
        );
    let preview = super::draft_page::outgoing(app, chat, &body);
    publish(app, chat, Body::Text(body, preview), opts);
}
pub(super) fn show(
    ui: &mut Ui,
    app: &mut App,
    chat: &crate::model::Chat,
    attach: super::AttachCallbacks,
    action: &mut Vec<super::MainAction>,
) -> bool {
    let Some(view) = app.scheduled.view.as_ref() else {
        return false;
    };
    if view.target != target(app, chat.id)
        || !can_open(app, chat.id)
        || view.topic != app.composer_topic(chat.id)
    {
        leave(app);
        return false;
    }
    read(app, chat.id);
    display::show(ui, app, chat, attach, action);
    true
}
pub(super) fn dialogs(ui: &Ui, app: &mut App) {
    actions::dialogs(ui, app);
}

pub(super) fn paint_send(ui: &Ui, button: &egui::Response, enabled: bool) {
    use crate::ui::{assets, channel_tools::resource, theme::color};
    let icon = assets::load_adaptive_mask(
        ui.ctx(),
        "compose-schedule",
        resource!("chat/input_schedule"),
    );
    let r = egui::Rect::from_min_size(button.rect.min + egui::vec2(7., 8.), egui::Vec2::splat(30.));
    ui.painter().circle_filled(
        r.center(),
        15.,
        color(if !enabled {
            "menuIconFg"
        } else if button.hovered() {
            "historySendIconFgOver"
        } else {
            "historySendIconFg"
        }),
    );
    crate::ui::paint_icon(ui.painter(), &icon, r, color("historyComposeAreaBg"));
}

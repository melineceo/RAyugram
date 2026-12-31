//! Context commands for the All tab and individual channel senders.
//! The sender tab must never fall back to a whole-chat action.
use super::*;
use crate::{
    telegram::{
        direct_actions::{Action, Effect, Target},
        store_settings::bot_payments::label,
    },
    ui::{assets::MenuIcon, calls::join, channel_tools, chats::entry_menu, history_menu},
};

#[derive(Clone, Default)]
pub(super) struct Actions {
    access: std::collections::HashMap<i64, Option<bool>>,
    pending: std::collections::HashMap<u64, (i64, Action)>,
    confirm: Option<(i64, u64, Target, Action)>,
}

impl State {
    pub(crate) fn awaiting(&self, token: u64) -> bool {
        self.actions.pending.contains_key(&token)
    }

    pub(crate) fn sender(&self, chat: i64) -> Option<&Source> {
        (self.chat == Some(chat) && !self.denied).then_some(())?;
        let id = self.selected?;
        self.rows.iter().find(|r| r.id == id)
    }
}

fn resolve(app: &RAyugramApp, chat: i64, sender: i64) -> Option<Target> {
    let state = &app.direct_topics;
    if state.chat != Some(chat)
        || app.selected_chat != Some(chat)
        || state.denied
        || app.signing_out
        || app.passcode.locked()
        || app.account.id == sender
    {
        return None;
    }
    let channel = app.linked_channel(chat)?;
    if channel.manage_direct != Some(true) {
        return None;
    }
    let row = state
        .rows
        .iter()
        .find(|r| r.id == sender && r.top_message > 0)?;
    Some(Target {
        inbox: chat,
        broadcast: channel.id,
        id: sender,
        peer: row.peer.clone(),
        top: row.top_message,
    })
}

fn current(app: &RAyugramApp, target: &Target) -> bool {
    resolve(app, target.inbox, target.id).is_some_and(|now| {
        now.broadcast == target.broadcast && now.top == target.top && now.peer == target.peer
    })
}

pub(crate) fn submit(app: &mut RAyugramApp, target: Target, action: Action) {
    if app.worker.is_none()
        || !current(app, &target)
        || app
            .direct_topics
            .actions
            .pending
            .values()
            .any(|&(id, what)| {
                id == target.id && (action == Action::Inspect || what != Action::Inspect)
            })
    {
        return;
    }
    let token = app.next_request_id();
    app.direct_topics
        .actions
        .pending
        .insert(token, (target.id, action));
    app.send(Command::DirectAction {
        account: app.account.id,
        generation: app.auth_generation,
        token,
        target,
        action,
    });
}

pub(crate) fn receive(
    app: &mut RAyugramApp,
    token: u64,
    target: Target,
    result: Result<Effect, String>,
) -> Option<Effect> {
    let id = target.id;
    let (expected, action) = app.direct_topics.actions.pending.remove(&token)?;
    if expected != id || !current(app, &target) {
        return None;
    }
    match result {
        Ok(Effect::Access(value)) if matches!(action, Action::Inspect | Action::Restrict(_)) => {
            Some(Effect::Access(value))
        }
        Ok(Effect::Unread(value)) if action == Action::Unread(value) => Some(Effect::Unread(value)),
        Ok(Effect::Removed) if action == Action::Remove => Some(Effect::Removed),
        Err(error) => {
            // An unsuccessful lookup grants no permission. Recheck on the next menu.
            app.direct_topics.actions.access.insert(id, None);
            if action != Action::Inspect {
                app.status_notice = Some((error, Instant::now()));
            }
            None
        }
        _ => None,
    }
}

pub(crate) fn apply_effect(app: &mut RAyugramApp, target: &Target, effect: Effect) {
    let chat = target.inbox;
    let id = target.id;
    if !current(app, target) {
        return;
    }
    match effect {
        Effect::Access(value) => {
            app.direct_topics.actions.access.insert(id, value);
        }
        Effect::Unread(value) => {
            if let Some(row) = app.direct_topics.rows.iter_mut().find(|row| row.id == id) {
                row.unread = value;
            }
        }
        Effect::Removed => {
            // Only the parent pane may switch to All. A sender window closes
            // when its row disappears, without redirecting a sibling.
            if app.detached_inbox().is_none() {
                match app.direct_topics.selected {
                    Some(sender) if sender == id => app.select_direct_topic(chat, None),
                    None => app.refresh_cleared_history(chat),
                    _ => {}
                }
            }
            app.direct_topics.rows.retain(|row| row.id != id);
            app.direct_topics.actions.access.remove(&id);
            app.direct_topics
                .actions
                .pending
                .retain(|_, (peer, _)| *peer != id);
            if let Some(count) = app.direct_topics.count.as_mut() {
                *count = count.saturating_sub(1);
            }
        }
    }
}

fn popup_id(app: &RAyugramApp, r: &egui::Response, chat: i64, sender: Option<i64>) -> egui::Id {
    egui::Id::unique((
        "direct-tab-menu",
        r.ctx.viewport_id(),
        app.account.id,
        app.auth_generation,
        chat,
        sender,
    ))
}

pub(super) fn wants(app: &RAyugramApp, r: &egui::Response, chat: i64, sender: Option<i64>) -> bool {
    r.secondary_clicked() || egui::Popup::is_id_open(&r.ctx, popup_id(app, r, chat, sender))
}

pub(super) fn show(app: &mut RAyugramApp, chat: &Chat, r: &egui::Response, sender: Option<i64>) {
    let id = popup_id(app, r, chat.id, sender);
    if app.direct_topics.denied
        || app.direct_topics.chat != Some(chat.id)
        || app.direct_channel_admin(chat.id) != Some(true)
    {
        return;
    }
    let Some(sender) = sender else {
        entry_menu::popup_at(r, id, 260., 160., |ui| {
            if entry_menu::new_window(ui, app) {
                app.open_direct_window(chat.id, None);
            }
            history_menu::all_direct_actions(ui, app, chat);
        });
        return;
    };
    let Some(target) = resolve(app, chat.id, sender) else {
        return;
    };
    if r.secondary_clicked() {
        submit(app, target.clone(), Action::Inspect);
    }
    let Some(row) = app.direct_topics.rows.iter().find(|row| row.id == sender) else {
        return;
    };
    let unread = row.unread;
    let can_ban = channel_tools::menu_rights(app, target.broadcast)
        .is_some_and(|rights| rights.manage_direct && rights.restrict_participants);
    let banned = app
        .direct_topics
        .actions
        .access
        .get(&sender)
        .copied()
        .unwrap_or(can_ban.then_some(false));
    let show_profile =
        app.settings.experimental.profile_in_menu && !matches!(sender, 489000 | 1271266957);
    let own = history_menu::can_remove_own(app, chat);
    let height = 24.
        + 34.
            * (3 + usize::from(show_profile) + usize::from(banned.is_some()) + usize::from(own))
                as f32;
    entry_menu::popup_at(r, id, 259., height, |ui| {
        if entry_menu::new_window(ui, app) {
            app.open_direct_window(chat.id, Some(sender));
            return;
        }
        if show_profile
            && entry_menu::button(
                ui,
                app,
                MenuIcon::Profile,
                if sender > 0 {
                    "Показать профиль"
                } else {
                    "Описание канала"
                },
                false,
            )
        {
            profile(app, sender);
        }
        if history_menu::direct_mark(ui, unread) {
            submit(app, target.clone(), Action::Unread(!unread));
        }
        if let Some(blocked) = banned
            && history_menu::direct_ban(ui, blocked)
        {
            if blocked {
                submit(app, target.clone(), Action::Restrict(false));
            } else {
                app.direct_topics.actions.confirm = Some((
                    app.account.id,
                    app.auth_generation,
                    target.clone(),
                    Action::Restrict(true),
                ));
            }
        }
        if own {
            history_menu::remove_own(ui, app, chat);
        }
        if entry_menu::button(ui, app, MenuIcon::Delete, "Удалить чат", true) {
            app.direct_topics.actions.confirm =
                Some((app.account.id, app.auth_generation, target, Action::Remove));
        }
    });
}

pub(crate) fn profile(app: &mut RAyugramApp, id: i64) {
    use crate::telegram::directory::PeerTarget;
    let target = app
        .direct_topics
        .rows
        .iter()
        .find(|row| row.id == id)
        .and_then(|row| match &row.peer {
            InputPeer::User(p) if p.user_id == id => Some(PeerTarget::User {
                id,
                access_hash: p.access_hash,
            }),
            _ => None,
        })
        .unwrap_or(PeerTarget::Id(id));
    app.open_peer_link(target, crate::telegram::directory::Destination::Profile);
}

pub(crate) fn confirmation(root: &egui::Ui, app: &mut RAyugramApp) {
    let Some((account, generation, target, action)) = app.direct_topics.actions.confirm.take()
    else {
        return;
    };
    if (account, generation) != (app.account.id, app.auth_generation) || !current(app, &target) {
        return;
    }
    let Some(sender) = app.direct_topics.rows.iter().find(|r| r.id == target.id) else {
        return;
    };
    let name = app.display_text(&sender.title);
    let (prompt, accept, delete) = match action {
        Action::Remove => (
            label(
                "lng_sure_delete_history",
                0,
                "Вы уверены, что хотите удалить всю историю сообщений с {contact}?\n\nЭто действие нельзя отменить.",
                &[("contact", name)],
            ),
            "Удалить",
            true,
        ),
        Action::Restrict(true) => (
            label(
                "lng_profile_sure_kick_channel",
                0,
                "Удалить {user} из канала?",
                &[("user", name)],
            ),
            "Удалить",
            false,
        ),
        _ => return,
    };
    let mut accept_action = false;
    let mut cancel = false;
    let modal = join::dialog(root, "direct-topic-confirm").show(root.ctx(), |ui| {
        ui.set_width(320.);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if delete {
            let (area, _) = ui.allocate_exact_size(Vec2::new(320., 72.), Sense::hover());
            let photo = Rect::from_min_size(area.min + Vec2::new(24., 16.), Vec2::splat(48.));
            if !app.ayu.streamer_mode {
                paint_avatar(ui, app, sender, photo);
            }
            ui.painter().text(
                area.min + Vec2::new(84., 40.),
                Align2::LEFT_CENTER,
                "Удалить чат",
                semibold(16.),
                color("windowFg"),
            );
        }
        history_menu::confirmation_text(ui, &prompt);
        let can_send = !app.sending.contains(&target.inbox);
        let (clicked, dismiss, _) = history_menu::footer(ui, accept, delete, true, false, can_send);
        cancel = dismiss;
        accept_action = can_send
            && (clicked
                || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)));
    });
    if cancel || modal.should_close() {
        return;
    }
    if accept_action {
        submit(app, target, action);
    } else {
        app.direct_topics.actions.confirm = Some((account, generation, target, action));
    }
}

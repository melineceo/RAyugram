//! Window::ToggleMessagePinned, HidePinnedBar and UnpinAllMessages have
//! distinct side effects. Bind a prompt to the action originally requested,
//! even when the peer's rights or top message change while it is visible.
use super::{App, Instant, Query, egui};
use crate::{
    telegram::settings_security::labels::{counted, tr},
    ui::{calls::join, chats::selection},
};
use std::borrow::Cow;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Confirm {
    Selected {
        chat: i64,
        account: i64,
        generation: u64,
        ids: Vec<i32>,
    },
    One {
        chat: i64,
        id: i32,
    },
    All {
        chat: i64,
        latest: i32,
        count: usize,
    },
    Hide {
        chat: i64,
        latest: i32,
    },
}

impl Confirm {
    fn chat(&self) -> i64 {
        match self {
            Self::One { chat, .. }
            | Self::All { chat, .. }
            | Self::Hide { chat, .. }
            | Self::Selected { chat, .. } => *chat,
        }
    }
    fn label(&self) -> (Cow<'static, str>, &'static str, usize) {
        let unpin = tr("lng_pinned_unpin", "Открепить");
        match self {
            Self::Selected { ids, .. } if ids.len() > 1 => (
                counted("lng_pinned_unpin_many_sure", ids.len(), [
                    "Открепить {count} сообщение?",
                    "Открепить {count} сообщения?",
                    "Открепить {count} сообщений?",
                ]).into(), unpin, 1,
            ),
            Self::One { .. } | Self::Selected { .. } =>
                (tr("lng_pinned_unpin_sure","Открепить это сообщение?").into(), unpin, 1),
            Self::All { .. } => ("Открепить все сообщения?".into(), unpin, 1),
            Self::Hide { .. } => (
                "Скрыть панель закреплённых сообщений? Она появится снова, когда будет закреплено новое сообщение.".into(),
                "Скрыть", 3,
            ),
        }
    }
}

pub(in crate::ui) fn can_manage(app: &App, chat: i64) -> bool {
    chat == app.account.id
        || super::super::can_pin_private(app, chat)
        || super::super::menu_rights(app, chat).is_some_and(|r| r.pin_messages)
}

pub(super) fn hidden(app: &App, chat: i64, latest: i32) -> bool {
    !can_manage(app, chat)
        && latest > 0
        && app
            .settings
            .hidden_pins
            .get(&app.account.id)
            .and_then(|pins| pins.get(&chat))
            == Some(&latest)
}

pub(in crate::ui) fn request_pin(app: &mut App, chat: i64, id: i32) {
    if app.selected_chat != Some(chat) || app.discussion(chat).is_some() || !can_manage(app, chat) {
        return;
    }
    let Some(m) = app
        .channel_tools
        .pins
        .cached(chat, id)
        .or_else(|| app.message(chat, id))
    else {
        return;
    };
    if m.pinned {
        app.channel_tools.pins.confirm = Some(Confirm::One { chat, id });
    } else if !app.channel_tools.pins.contains(chat, id) {
        app.set_message_pinned(chat, id, true);
    }
}

// Window::MessagesToUnpin filters the selection, not the full list of pins.
pub(in crate::ui) fn can_unpin_selected(app: &App, chat: i64, m: &crate::model::Message) -> bool {
    m.pinned
        && m.id > 0
        && !m.is_service
        && !m.local_deleted
        && m.call.is_none()
        && app.selected_chat == Some(chat)
        && app.account.id > 0
        && app.discussion(chat).is_none()
        && !app.channel_tools.pins.clearing()
        && !app.pending_message_actions.contains(&(chat, m.id))
        && can_manage(app, chat)
}
fn eligible(app: &App, chat: i64) -> Vec<i32> {
    selection::ids(&app.context, chat)
        .into_iter()
        .filter(|&id| {
            app.message(chat, id)
                .is_some_and(|m| can_unpin_selected(app, chat, m))
        })
        .collect()
}
pub(in crate::ui) fn ask_selected(app: &mut App, chat: i64) {
    let ids = eligible(app, chat);
    if ids.is_empty() || app.channel_tools.pins.chat != chat || app.channel_tools.pins.confirming()
    {
        return;
    }
    app.channel_tools.pins.confirm = Some(Confirm::Selected {
        chat,
        account: app.account.id,
        generation: app.auth_generation,
        ids,
    });
}

pub(in crate::ui) fn ask_all(app: &mut App, chat: i64) {
    let state = &app.channel_tools.pins;
    let latest = state.latest;
    if state.chat != chat
        || app.selected_chat != Some(chat)
        || app.discussion(chat).is_some()
        || latest <= 0
        || state.clearing.is_some()
    {
        return;
    }
    let what = if !can_manage(app, chat) {
        Confirm::Hide { chat, latest }
    } else if state.panel && state.count > 0 {
        Confirm::All {
            chat,
            latest,
            count: state.count,
        }
    } else if state.count == 1 {
        Confirm::One { chat, id: latest }
    } else {
        return;
    };
    app.channel_tools.pins.confirm = Some(what);
}

pub(super) fn accept(app: &mut App, what: Confirm) {
    let chat = what.chat();
    if app.selected_chat != Some(chat) || app.discussion(chat).is_some() {
        return;
    }
    let state = &app.channel_tools.pins;
    let can = can_manage(app, chat);
    match what {
        Confirm::Selected {
            account,
            generation,
            ids,
            ..
        } if can
            && state.chat == chat
            && account == app.account.id
            && generation == app.auth_generation
            && app.worker.is_some()
            && !ids.is_empty()
            && eligible(app, chat) == ids =>
        {
            super::send(
                app,
                chat,
                Query::UnpinSelected {
                    account,
                    generation,
                    ids,
                },
            );
            selection::clear(&app.context, chat);
        }
        Confirm::One { id, .. } if can => app.set_message_pinned(chat, id, false),
        Confirm::All { latest, count, .. }
            if can && state.active(chat) && state.latest == latest && state.count == count =>
        {
            super::send(app, chat, Query::UnpinAll { latest, count });
        }
        Confirm::Hide { latest, .. }
            if !can && app.account.id != 0 && state.chat == chat && state.latest == latest =>
        {
            app.settings
                .hidden_pins
                .entry(app.account.id)
                .or_default()
                .insert(chat, latest);
            app.settings_save_after = Some(Instant::now() + std::time::Duration::from_millis(500));
            if state.panel {
                super::close(app);
            }
        }
        _ => {}
    }
    app.context.request_repaint();
}

pub(in crate::ui) fn dialog(root: &mut egui::Ui, app: &mut App) -> bool {
    let Some(what) = app.channel_tools.pins.confirm.as_ref() else {
        return false;
    };
    if app.selected_chat != Some(what.chat()) || app.discussion(what.chat()).is_some() {
        app.channel_tools.pins.confirm = None;
        return false;
    }
    let (question, action, lines) = what.label();
    let modal = join::dialog(root, "confirm-unpin").show(root.ctx(), |ui| {
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(320., 84. + 22. * lines as f32),
            egui::Sense::hover(),
        );
        join::wrap(
            ui,
            rect.min + egui::vec2(24., 21.),
            &question,
            14.,
            272.,
            22.,
        );
        let (ok, cancel) = join::footer(ui, rect, action, true);
        (
            ok || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)),
            cancel,
        )
    });
    let (confirm, cancel) = modal.inner;
    if confirm || cancel || modal.should_close() {
        let what = app.channel_tools.pins.confirm.take();
        if confirm
            && !cancel
            && let Some(what) = what
        {
            accept(app, what);
        }
    }
    true
}

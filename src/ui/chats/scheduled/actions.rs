//! Scheduled history has its own identifiers and a separate context menu.
//! Never pass a queue key to a normal history operation.
use super::*;
use crate::model::{Chat, Message};
use crate::telegram::scheduled::{Id, Info};
use crate::ui::{
    assets::{self, MenuIcon},
    calls::join,
    channel_tools::resource,
    chats::{self as ch, MenuClick},
    history_menu,
    language::key_text,
    theme::color,
};
use eframe::egui;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Which {
    Now,
    Move,
    Copy,
    Edit,
    Delete,
}
#[derive(Clone)]
struct Pick {
    target: Target,
    id: i32,
    which: Which,
}
pub(super) enum Prompt {
    Confirm { keys: Vec<i32>, now: bool },
    Move { key: i32, when: schedule::When },
}
fn permits(which: Which, m: &Message, i: Info) -> bool {
    if Id::local(m.id).is_none() {
        return false;
    }
    let can_send = !m.is_service && !i.paid;
    match which {
        Which::Now => can_send,
        Which::Move => can_send && !i.processing,
        Which::Copy => !m.no_forwards && !m.text.is_empty(),
        Which::Edit => {
            can_send
                && !i.processing
                && !i.rich
                && !m.edit_forbidden
                && !m.is_dice
                && !m.text.is_empty()
                && m.grouped_id.is_none()
        }
        Which::Delete => !m.is_service,
    }
}
fn item(app: &App, chat: i64, key: i32) -> Option<(&Message, Info)> {
    let rows = app.scheduled_cache.entries.get(&chat)?.rows.as_deref()?;
    let msg = rows.messages.iter().find(|m| m.id == key)?;
    if app
        .scheduled
        .key(chat)?
        .1
        .is_some_and(|t| msg.forum_topic_id.unwrap_or(crate::telegram::forum::GENERAL) != t)
    {
        return None;
    }
    Some((msg, *rows.info.get(&key)?))
}
fn items(app: &App, chat: i64, key: i32, which: Which) -> Option<Vec<i32>> {
    let (m, info) = item(app, chat, key)?;
    if !permits(which, m, info) {
        return None;
    }
    let Some(group) = m
        .grouped_id
        .filter(|&g| g != 0 && matches!(which, Which::Now | Which::Delete))
    else {
        return Some(vec![key]);
    };
    let rows = app.scheduled_cache.entries.get(&chat)?.rows.as_deref()?;
    rows.messages
        .iter()
        .filter(|m| m.grouped_id == Some(group))
        .map(|m| {
            let (m, info) = item(app, chat, m.id)?;
            permits(which, m, info).then_some(m.id)
        })
        .collect()
}

fn slot(ctx: &egui::Context) -> egui::Id {
    egui::Id::unique(("scheduled-choice", ctx.viewport_id()))
}
pub(in crate::ui::chats) fn menu(response: &egui::Response, app: &App, chat: &Chat, msg: &Message) {
    // The bubble is a hover container. Its children (text, files and
    // album cells) own the actual click, just as in ordinary history.
    let opening = response.container_secondary_clicked();
    if busy(app, chat.id)
        || (!opening && !egui::Popup::is_id_open(&response.ctx, egui::Popup::default_response_id(response)))
    {
        return;
    }
    let Some((_, info)) = item(app, chat.id, msg.id) else {
        return;
    };
    let now =
        assets::load_adaptive_mask(&response.ctx, "scheduled-send-now", resource!("menu/send"));
    let move_to = assets::load_adaptive_mask(
        &response.ctx,
        "scheduled-move",
        resource!("menu/reschedule"),
    );
    let row = [
        (
            Which::Now,
            Some(&now),
            key_text("lng_context_send_now_msg", "Отправить сейчас"),
        ),
        (
            Which::Move,
            Some(&move_to),
            key_text("lng_context_reschedule", "Изменить время"),
        ),
        (
            Which::Copy,
            app.assets.menu.get(&MenuIcon::Copy),
            key_text("lng_context_copy_text", "Копировать текст"),
        ),
        (
            Which::Edit,
            app.assets.menu.get(&MenuIcon::Edit),
            key_text("lng_context_edit_msg", "Изменить"),
        ),
        (
            Which::Delete,
            app.assets.menu.get(&MenuIcon::Delete),
            key_text("lng_context_delete_msg", "Удалить"),
        ),
    ];
    let rows = row
        .iter()
        .filter(|(w, _, _)| permits(*w, msg, info) && items(app, chat.id, msg.id, *w).is_some())
        .collect::<Vec<_>>();
    if rows.is_empty() {
        return;
    }
    let popup = egui::Popup::menu(response)
        .open_memory(if opening {
            Some(egui::SetOpenCommand::Bool(true))
        } else if response.container_clicked() {
            Some(egui::SetOpenCommand::Bool(false))
        } else {
            None
        })
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    let labels = rows.iter().map(|r| r.2.as_ref()).collect::<Vec<_>>();
    let layout = ch::context_layout::Layout::new(ch::context_layout::natural(response, labels), None);
    layout.place(response, popup, opening)
        .frame(history_menu::history_popup_frame())
        .style(history_menu::menu_style)
        .show(|ui| {
            ui.set_width(layout.menu);
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            for &(which, icon, ref name) in rows {
                if ch::menu_row(ui, icon, name, color("windowFg")).menu_click() {
                    let action = Pick {
                        target: target(app, chat.id),
                        id: msg.id,
                        which,
                    };
                    let key = slot(ui.ctx());
                    ui.ctx().data_mut(|d| d.insert_temp(key, action));
                    ui.close();
                    break;
                }
            }
        });
}
fn choose(app: &mut App, pick: Pick) -> Option<Prompt> {
    let chat = pick.target.chat;
    if pick.target != target(app, chat) || !can_open(app, chat) || busy(app, chat) {
        return None;
    }
    let keys = items(app, chat, pick.id, pick.which)?;
    let (message, info) = item(app, chat, pick.id)?;
    match pick.which {
        Which::Now | Which::Delete => Some(Prompt::Confirm {
            keys,
            now: pick.which == Which::Now,
        }),
        Which::Move => {
            let mut when = schedule::When::new(app, &[chat]);
            when.at(message.timestamp, info.repeat, info.silent);
            Some(Prompt::Move { key: pick.id, when })
        }
        Which::Copy => {
            app.context.copy_text(message.text.clone());
            None
        }
        Which::Edit => {
            app.begin_scheduled_edit(chat, message.clone());
            app.context
                .memory_mut(|m| m.request_focus(ch::compose_field_id(chat)));
            None
        }
    }
}
pub(in crate::ui) fn article_date(app:&App,chat:i64,key:i32)->Option<Date>{
    let (m,info)=item(app,chat,key)?;
    if !permits(Which::Edit,m,info)||m.media.is_some(){return None;}
    Some(Date{at:i32::try_from(m.timestamp).ok()?,repeat:info.repeat,silent:info.silent})
}
pub(in crate::ui::chats) fn edit(app: &mut App, chat: i64, draft: &str) {
    let Some((c, m, crate::app::ComposeMode::Edit)) = &app.compose_message else {
        return;
    };
    if *c != chat || draft.trim().is_empty() {
        return;
    }
    let Some((current, info)) = item(app, chat, m.id) else {
        return;
    };
    if !permits(Which::Edit, current, info)
        || m.text != current.text
        || m.edit_date != current.edit_date
    {
        return;
    }
    let Some(id) = Id::local(m.id) else {
        return;
    };
    let Ok(at) = i32::try_from(current.timestamp) else {
        return;
    };
    let date = Date {
        at,
        repeat: info.repeat,
        silent: info.silent,
    };
    let text = app
        .composer_emoji
        .get(&(chat, app.composer_format_topic(chat)))
        .map_or_else(
            || crate::text::composer::parse_outgoing(draft.trim()),
            |s| s.outgoing(draft.trim()),
        );
    if text == current.formatted {
        app.cancel_compose();
        return;
    }
    submit(
        app,
        chat,
        Change::Edit {
            id,
            date,
            text: Some(text),
        },
    );
}

fn confirm(root: &Ui, app: &mut App, chat: i64, keys: &[i32], now: bool) -> bool {
    let which = if now { Which::Now } else { Which::Delete };
    if !keys
        .first()
        .is_some_and(|&k| items(app, chat, k, which).as_deref() == Some(keys))
    {
        return false;
    }
    let question = if now {
        key_text("lng_scheduled_send_now", "Отправить сообщение сейчас?")
    } else {
        key_text("lng_selected_delete_sure_this", "Удалить это сообщение?")
    };
    let label = if now {
        "Отправить"
    } else {
        "Удалить"
    };
    let response = join::dialog(root, "confirm-scheduled").show(root.ctx(), |ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(320., 110.), egui::Sense::hover());
        join::wrap(ui, r.min + egui::vec2(24., 18.), &question, 14., 272., 22.);
        join::footer(ui, r, label, true)
    });
    if response.should_close() || response.inner.1 {
        return false;
    }
    if response.inner.0 {
        let Some(ids) = keys
            .iter()
            .copied()
            .map(Id::local)
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        submit(
            app,
            chat,
            if now {
                Change::Now(ids)
            } else {
                Change::Delete(ids)
            },
        );
        return false;
    }
    true
}
pub(super) fn dialogs(root: &Ui, app: &mut App) {
    let key = slot(root.ctx());
    let choice = root.ctx().data_mut(|d| {
        let p = d.get_temp::<Pick>(key);
        d.remove::<Pick>(key);
        p
    });
    let Some(view) = app.scheduled.view.as_mut() else {
        return;
    };
    let target_view = view.target;
    let chat = target_view.chat;
    let prompt = view.prompt.take();
    if !can_open(app, chat) || target(app, chat) != target_view || busy(app, chat) {
        return;
    }
    let Some(mut prompt) = prompt.or_else(|| choice.and_then(|p| choose(app, p))) else {
        return;
    };
    match &mut prompt {
        Prompt::Confirm { keys, now } => {
            if !confirm(root, app, chat, keys, *now) {
                return;
            }
        }
        Prompt::Move { key, when } => {
            if items(app, chat, *key, Which::Move).is_none() {
                return;
            }
            match when.show(root, app) {
                schedule::Decision::Stay => {}
                schedule::Decision::Cancel => return,
                schedule::Decision::Send(opts) => {
                    if let (Some(id), Some(date)) = (Id::local(*key), date(app, chat, opts)) {
                        submit(
                            app,
                            chat,
                            Change::Edit {
                                id,
                                date,
                                text: None,
                            },
                        );
                    }
                    return;
                }
            }
        }
    }
    if let Some(view) = app.scheduled.view.as_mut() {
        view.prompt = Some(prompt);
    }
}

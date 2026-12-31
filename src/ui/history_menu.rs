pub(crate) mod export;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use eframe::egui::{self, Rect, Response, Vec2};
use grammers_session::types::{PeerId, PeerKind};

use super::{
    assets::{self, MenuIcon},
    chats::{menu_row, popup_frame, MenuClick},
    theme::{color, semibold},
};
use crate::{
    app::RAyugramApp,
    model::{Chat, ChatKind},
    telegram::{
        Command,
        history_menu::{Reply, Request},
        wallpapers::ContentProtection,
    },
};

macro_rules! native_icon {
    ($ui:expr, $name:literal) => {{
        macro_rules! mask {
            ($variant:literal) => {
                include_bytes!(concat!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/",
                    $name,
                    $variant,
                    ".png"
                ))
            };
        }
        assets::load_adaptive_mask(
            $ui.ctx(),
            concat!("history-menu-", $name),
            [mask!(""), mask!("@2x"), mask!("@3x")],
        )
    }};
}

#[derive(Default)]
pub struct State {
    pending: Option<Pending>,
    dialog: Option<(i64, Dialog)>,
    list_source: Option<(i64,u64,i64)>,
    pub deleted: Option<i64>,
    pub(crate) appearance: super::saved_appearance::State,
    appearance_request: Option<(i64, u64, bool)>,
    protection_enabled_at: HashMap<i64, Instant>,
}

struct Pending {
    chat: i64,
    token: u64,
}

enum Dialog {
    Block(String),
    Person(super::peer_info::block::Confirmation),
    DisableSharing,
    RequestSharing(String),
    DeleteOwn,
    ClearHistory {
        everyone: bool,
        last: i32,
    },
    ClearSaved {
        delete: bool,
        last: i32,
    },
    EditDialog {
        clear: bool,
        group: bool,
        revoke: Option<bool>,
    },
    ClearLocal,
    Leave{channel:bool,title:String,profile:bool},
}

pub(super) fn send(app: &mut RAyugramApp, chat: i64, request: Request) {
    if app.worker.is_none() {
        return;
    }
    let appearance = match &request {
        Request::ChatAppearance { dark, .. } | Request::SetChatAppearance { dark, .. } => Some(*dark),
        _ => None,
    };
    let busy = if appearance.is_some() {
        app.history_menu.appearance_request.is_some()
    } else {
        app.history_menu.pending.is_some()
    };
    if busy {
        return;
    }
    let token = app.next_request_id();
    if let Some(dark) = appearance {
        app.history_menu.appearance_request = Some((chat, token, dark));
    } else {
        app.history_menu.pending = Some(Pending {
            chat,
            token,
        });
    }
    app.send(Command::HistoryMenu {
        chat,
        token,
        request,
    });
}

pub(super) fn appearance_pending(app: &RAyugramApp) -> bool {
    app.history_menu.appearance_request.is_some()
}

impl State {
    pub(crate) fn awaiting(&self, token: u64) -> bool {
        self.pending.as_ref().is_some_and(|p| p.token == token)
            || self.appearance_request.is_some_and(|(_, t, _)| t == token)
    }
}

pub(super) fn busy(app: &RAyugramApp) -> bool {
    app.history_menu.pending.is_some()
}

pub fn receive(app: &mut RAyugramApp, chat: i64, token: u64, result: Result<Reply, String>) {
    if app.export_panel.as_ref().is_some_and(|panel| panel.awaits(chat, token)) {
        export::receive(app, result);
        return;
    }
    if let Some((peer, id, dark)) = app.history_menu.appearance_request
        && (peer, id) == (chat, token)
    {
        app.history_menu.appearance_request = None;
        match result {
            Ok(Reply::ChatAppearance(data, catalog, applied)) => {
                app.history_menu.appearance.receive(
                    &app.context,
                    chat,
                    data,
                    catalog,
                    applied,
                    dark,
                    app.selected_chat == Some(chat),
                )
            }
            Err(error) => {
                if app.selected_chat == Some(chat) {
                    let open = app.history_menu.appearance.is_open(chat);
                    app.history_menu.appearance.set_error(chat, error.clone());
                    if open {
                        app.status_notice = Some((error, Instant::now()));
                    }
                }
            }
            Ok(_) => {}
        }
        return;
    }
    if !app
        .history_menu
        .pending
        .as_ref()
        .is_some_and(|pending| pending.chat == chat && pending.token == token)
    {
        return;
    }
    app.history_menu.pending = None;
    let message = match result {
        Ok(Reply::ChatAppearance(..)) => return,
        Ok(Reply::ProfileBlocked{blocked,error}) => {
            super::settings_privacy::Overview::blocked_changed(app, chat, blocked);
            if let Some(error)=error {error} else if blocked && app.peer_info.chat==Some(chat) {
                if let Some(person)=app.peer_info.result.as_ref().and_then(|r|r.as_ref().ok()).and_then(|i|i.block.as_ref()) {
                    let text=crate::telegram::settings_security::labels::tr("lng_new_contact_block_done","{user} заблокирован(а)")
                        .replace("{user}",app.display_text(&person.name));
                    app.peer_info.contact_notice=Some((Instant::now(),text));
                }
                return;
            } else {return;}
        }
        Ok(Reply::Blocked(active)) => {
            super::settings_privacy::Overview::blocked_changed(app,chat,active);
            return;
        }
        Ok(Reply::Ttl(period)) => {
            super::peer_info::ttl_updated(app, chat, period);
            let channel = app.chats.iter().chain(&app.archived_chats)
                .find(|peer| peer.id == chat).is_some_and(|peer| peer.broadcast);
            super::peer_info::ttl_notice(period, channel)
        }
        Ok(Reply::FolderMembership { add, updated }) => {
            // Apply the exact filter acknowledged by Telegram. Do not recreate
            // a folder that was deleted while the request was in flight.
            if let Some(filter) = app.filters.iter_mut().find(|f| f.id == updated.id) {
                *filter = *updated;
                app.rebuild_filter();
            }
            app.refresh_chats();
            if add { "Чат добавлен в папку".into() } else { "Чат убран из папки".into() }
        }
        Ok(Reply::ContentProtection(protection, enabled)) => {
            app.history_menu
                .appearance
                .update_protection(chat, protection);
            if app
                .history_menu
                .appearance_request
                .is_some_and(|(peer, _, _)| peer == chat)
            {
                app.history_menu
                    .appearance
                    .invalidate(chat, app.selected_chat == Some(chat));
            }
            if protection == ContentProtection::Off {
                app.history_menu.protection_enabled_at.remove(&chat);
            } else if enabled {
                app.history_menu
                    .protection_enabled_at
                    .insert(chat, Instant::now());
            }
            app.refresh_chat(chat);
            return;
        }
        Ok(Reply::ChecklistEdited(message)) => {
            app.insert_message(chat, *message);
            return;
        }
        Ok(Reply::Jump(Some(id))) => {
            if app.selected_chat == Some(chat) {
                app.open_search_message(chat, id);
            }
            return;
        }
        Ok(Reply::Jump(None)) => "История пуста".into(),
        Ok(Reply::Exported(_)) => return,
        Ok(Reply::Deleted(count)) => {
            app.refresh_chat(chat);
            format!("Удалено сообщений: {count}")
        }
        Ok(Reply::HistoryCleared) => {
            if chat == app.account.id {
                app.saved = Default::default();
            }
            super::channel_tools::invalidate_details(app, chat);
            app.refresh_cleared_history(chat);
            app.send(Command::RefreshDialog(chat));
            "История очищена".into()
        }
        Ok(Reply::DialogDeleted) => {
            if chat == app.account.id {
                app.saved = Default::default();
            }
            app.refresh_cleared_history(chat);
            if app.selected_chat == Some(chat) {
                app.close_chat();
            }
            app.chats.retain(|entry| entry.id != chat);
            app.archived_chats.retain(|entry| entry.id != chat);
            app.filter_dialogs.remove(&chat);
            app.drafts.remove(&chat);
            app.filter_dirty = true;
            app.refresh_chats();
            "Чат удалён".into()
        }
        Ok(Reply::Left) => {
            if app.peer_info.chat==Some(chat){app.peer_info=Default::default();}
            super::channel_tools::invalidate_details(app,chat);
            if app.selected_chat == Some(chat) {
                app.close_chat();
            }
            app.chats.retain(|entry| entry.id != chat);
            app.archived_chats.retain(|entry| entry.id != chat);
            app.refresh_chats();
            "Вы вышли из чата".into()
        }
        Err(error) => error,
    };
    app.status_notice = Some((message, Instant::now()));
}

pub fn show(ui: &egui::Ui, app: &mut RAyugramApp, chat: &Chat, button: &Response) {
    let discussion = app.discussion(chat.id).is_some();
    let width = (if discussion {
        let font = egui::FontId::proportional(13.);
        let label_width = ["Проголосовать", "Создать опрос", "Создать список"]
            .into_iter()
            .map(|label| ui.painter().layout_no_wrap(label.into(), font.clone(), color("windowFg")).size().x)
            .fold(0., f32::max);
        (label_width.ceil() + 75.).max(166.)
    } else if chat.kind == ChatKind::Saved {
        // The native menu grows to the longest label including the icon and
        // trailing padding. Keep full labels when the system font is wider.
        let font = egui::FontId::proportional(13.);
        let label_width = [
            "Экспорт истории чата",
            "Очистить историю",
            "Установить обои",
        ]
        .into_iter()
        .map(|label| {
            ui.painter()
                .layout_no_wrap(label.into(), font.clone(), color("windowFg"))
                .size()
                .x
        })
        .fold(0., f32::max);
        (label_width.ceil() + 71.).max(208.)
    } else {
        260.0
    })
    .min(ui.ctx().content_rect().width());
    // info/info.style topBarMenuPosition anchors the visible panel to the header.
    let anchor = button.rect.right_top() + Vec2::new(-6.0, 45.0);
    egui::Popup::menu(button)
        .open_memory(
            (button.clicked() || button.secondary_clicked())
                .then_some(egui::SetOpenCommand::Toggle),
        )
        .anchor(anchor)
        .align(egui::RectAlign::BOTTOM_END)
        .width(width)
        .style(menu_style)
        .frame(history_popup_frame())
        .show(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let chat_id = chat.id;
            let saved = chat.kind == ChatKind::Saved;
            let private = chat.kind == ChatKind::Private;
            let grouped = matches!(chat.kind, ChatKind::Group | ChatKind::Channel);
            let service = private && matches!(chat_id, 489000 | 1271266957);
            if !discussion && !saved && !chat.forum && app.can_change_notify(chat_id) {
                notifications(ui, app, chat);
                super::chats::entry_menu::divider(ui);
            }
            let filters = app.ayu.filters_enabled && (grouped || chat.bot);
            if filters || app.ayu.save_deleted_messages {
                let button = row(ui, app, MenuIcon::AyuActions, "AyuGram", false);
                arrow(ui, button.rect);
                submenu(ui, &button, |ui| {
                    ui.set_width(if filters { 272.0 } else { 208.0 });
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    if filters {
                        let icon = native_icon!(ui, "add_to_folder");
                        if menu_row(ui, Some(&icon), "Фильтры сообщений", color("windowFg"))
                            .clicked()
                        {
                            app.open_settings(super::SettingsPage::AyuFilters);
                            app.ayu_filter_ui.for_chat(chat_id, app.display_text(&chat.title).to_owned());
                            ui.close();
                        }
                    }
                    let revealed = app.ayu_filter_ui.sharing.contains(&chat_id);
                    let has_hidden = filters
                        && app.visible_history(chat_id).is_some_and(|h| {
                            !app.ayu_filters
                                .hidden(&app.ayu, chat, &h.messages)
                                .is_empty()
                        });
                    if revealed || has_hidden {
                        let icon = if revealed {
                            native_icon!(ui, "caption_hide")
                        } else {
                            native_icon!(ui, "caption_show")
                        };
                        if menu_row(
                            ui,
                            Some(&icon),
                            if revealed {
                                "Скрыть отфильтрованные сообщения"
                            } else {
                                "Показать отфильтрованные сообщения"
                            },
                            color("windowFg"),
                        )
                        .clicked()
                        {
                            if revealed {
                                app.ayu_filter_ui.sharing.remove(&chat_id);
                            } else {
                                app.ayu_filter_ui.sharing.insert(chat_id);
                            }
                            ui.close();
                        }
                    }
                    if app.ayu.save_deleted_messages {
                        let active = app.history_menu.deleted == Some(chat_id);
                        if row(
                            ui,
                            app,
                            MenuIcon::Archive,
                            if active {
                                "Показать все сообщения"
                            } else {
                                "Посмотреть удалёнки"
                            },
                            false,
                        )
                        .clicked()
                        {
                            app.history_menu.deleted = (!active).then_some(chat_id);
                            ui.close();
                        }
                        if filters || revealed {
                            separator(ui);
                        }
                        if row(ui, app, MenuIcon::Clear, "Очистить удалёнки", true).clicked()
                        {
                            app.history_menu.dialog = Some((chat_id, Dialog::ClearLocal));
                            ui.close();
                        }
                    }
                });
            }
            if discussion {
                use super::channel_settings::{self, Mode};
                let rights = super::channel_tools::menu_rights(app, chat_id).unwrap_or_default();
                let writable = app.discussion(chat_id).and_then(|thread| thread.target.as_ref()).is_some_and(|target| target.writable);
                let premium = app.ayu.local_premium || app.profile.as_ref().map_or(app.account.premium, |profile| profile.premium);
                for (visible, icon, title, mode) in [
                    (rights.boost, MenuIcon::Boosts, "Проголосовать", Mode::Boost),
                    (writable && rights.poll, MenuIcon::Poll, "Создать опрос", Mode::Poll),
                    (writable && rights.poll && premium, MenuIcon::Checklist, "Создать список", Mode::Checklist),
                ] {
                    if visible && row(ui, app, icon, title, false).clicked() {
                        channel_settings::open(app, chat, mode);
                        ui.close();
                    }
                }
                return;
            }
            let (info_icon, info) = entry_info(chat);
            if !saved && !service && row(ui, app, info_icon, info, false).clicked() {
                super::peer_info::open(app, chat_id);
                ui.close();
            }
            if row(ui, app, MenuIcon::FirstMessage, "В начало", false).clicked() {
                send(app, chat_id, Request::Jump);
                ui.close();
            }
            let rights = super::channel_tools::menu_rights(app, chat_id);
            let linked = super::channel_tools::linked(app, chat_id).cloned();
            if !chat.broadcast
                && chat.kind == ChatKind::Group
                && let Some(peer) = &linked
                && row(ui, app, MenuIcon::Channel, "Открыть канал", false).clicked()
            {
                app.open_discovered_peer(peer);
                ui.close();
            }
            if let Some(rights) = rights {
                use super::channel_settings::{self, Mode};
                for (visible, icon, title, mode) in [
                    (
                        rights.manage,
                        MenuIcon::Manage,
                        if chat.broadcast {
                            "Управление каналом"
                        } else {
                            "Управление группой"
                        },
                        Mode::Manage,
                    ),
                    (
                        rights.stories && !app.ayu.disable_stories && !app.ayu.streamer_mode,
                        MenuIcon::StoriesArchive,
                        "Архив историй",
                        Mode::Stories,
                    ),
                    (rights.boost, MenuIcon::Boosts, "Проголосовать", Mode::Boost),
                ] {
                    if visible && row(ui, app, icon, title, false).menu_click() {
                        channel_settings::open(app, chat, mode);
                        ui.close();
                    }
                }
            }
            use super::channel_settings::{self, Mode};
            let allow_group_poll = rights.is_some_and(|rights| rights.poll);
            let can_create_in_private = private && !service && (!chat.bot || chat.top_message > 0);
            if (saved || allow_group_poll || (can_create_in_private && chat.bot))
                && row(ui, app, MenuIcon::Poll, "Создать опрос", false).clicked()
            {
                channel_settings::open(app, chat, Mode::Poll);
                ui.close();
            }
            let premium = app.ayu.local_premium
                || app
                    .profile
                    .as_ref()
                    .map_or(app.account.premium, |profile| profile.premium);
            if premium
                && (saved || can_create_in_private || (allow_group_poll && !chat.broadcast))
                && row(ui, app, MenuIcon::Checklist, "Создать список", false).clicked()
            {
                channel_settings::open(app, chat, Mode::Checklist);
                ui.close();
            }
            private_chat_actions(ui, app, chat, saved, private, service);
            if chat.broadcast {
                if let Some(peer) = linked
                    && row(
                        ui,
                        app,
                        MenuIcon::Discussion,
                        "Просмотреть обсуждение",
                        false,
                    )
                    .clicked()
                {
                    app.open_discovered_peer(&peer);
                    ui.close();
                }
                let inbox_peer = rights
                    .is_some_and(|rights| rights.manage_direct)
                    .then(|| super::channel_tools::direct(app, chat_id).cloned())
                    .flatten();
                let inbox_id = app.managed_direct_inbox(chat_id);
                if (inbox_peer.is_some() || inbox_id.is_some())
                    && row(ui, app, MenuIcon::DirectMessages, "Сообщения каналу", false).clicked()
                {
                    if let Some(peer) = inbox_peer {
                        app.open_discovered_peer(&peer);
                    } else if let Some(inbox) = inbox_id {
                        app.select_chat(inbox);
                    }
                    ui.close();
                }
            }
            if !service
                && can_export(app, chat)
                && row(ui, app, MenuIcon::Export, "Экспорт истории чата", false).menu_click()
            {
                export(app, chat, ui.ctx().clone());
                ui.close();
            }
            if grouped
                && !rights.is_some_and(|rights| rights.creator)
                && row(ui, app, MenuIcon::Report, "Пожаловаться", false).clicked()
            {
                open_report(app, chat_id);
                ui.close();
            }
            remove_actions(ui,app,chat);
        });
}

pub(super) fn can_remove_own(app:&RAyugramApp, chat:&Chat) -> bool {
    chat.kind==ChatKind::Group && super::channel_tools::menu_rights(app,chat.id).is_some_and(|r|r.joined)
}

pub(super) fn remove_own(ui:&mut egui::Ui, app:&mut RAyugramApp, chat:&Chat) {
    if can_remove_own(app,chat) && row(ui,app,MenuIcon::TimedDelete,"Удалить свои сообщения",false).menu_click() {
        app.history_menu.dialog = Some((chat.id,Dialog::DeleteOwn));
        ui.close();
    }
}

pub(super) fn all_direct_actions(ui:&mut egui::Ui,app:&mut RAyugramApp,chat:&Chat) {
    if show_entry_info(app,chat) {
        let (icon,label)=entry_info(chat);
        if row(ui,app,icon,label,false).menu_click() {
            super::peer_info::open(app,chat.id);
            ui.close();
        }
    }
    if can_notify(app,chat) { notifications(ui,app,chat); }
    remove_actions(ui,app,chat);
}

pub(super) fn direct_mark(ui:&mut egui::Ui, unread:bool)->bool {
    let (icon,text)=if unread {
        (native_icon!(ui,"read"),"Пометить как прочитанное")
    } else {
        (native_icon!(ui,"unread"),"Пометить как непрочитанное")
    };
    let clicked=super::chats::menu_row_with_padding(ui,Some(&icon),text,color("windowFg"),10.).menu_click();
    if clicked {ui.close();}
    clicked
}

pub(super) fn direct_ban(ui:&mut egui::Ui, banned:bool)->bool {
    let (icon,text)=if banned {
        (native_icon!(ui,"unblock"),"Разблокировать в канале")
    } else {
        (native_icon!(ui,"block"),"Заблокировать в канале")
    };
    let clicked=menu_row(ui,Some(&icon),text,color("windowFg")).menu_click();
    if clicked {ui.close();}
    clicked
}

fn remove_actions(ui:&mut egui::Ui,app:&mut RAyugramApp,chat:&Chat) {
    let rights=super::channel_tools::menu_rights(app,chat.id);
    let chat_id = chat.id;
    let saved = chat.kind == ChatKind::Saved;
    let private = chat.kind == ChatKind::Private;
    let grouped = matches!(chat.kind, ChatKind::Group | ChatKind::Channel);
    let basic_group = chat.kind == ChatKind::Group
        && PeerId::from_bot_api_dialog_id(chat_id)
            .is_some_and(|peer| peer.kind() == PeerKind::Chat);
    let service = private && matches!(chat_id, 489000 | 1271266957);
    if !basic_group
        && let Some(everyone) = rights.and_then(|rights| rights.clear_history)
        && row(ui, app, MenuIcon::Clear, "Очистить историю", false).menu_click()
    {
        app.history_menu.dialog = Some((
            chat_id,
            Dialog::ClearHistory {
                everyone,
                last: chat.top_message,
            },
        ));
        ui.close();
    }
    let revoke = (private && !chat.bot && !service && chat_id != 777000).then_some(false);
    if (private || basic_group)
        && row(ui, app, MenuIcon::Clear, "Очистить историю", false).menu_click()
    {
        app.history_menu.dialog = Some((
            chat_id,
            Dialog::EditDialog {
                clear: true,
                group: basic_group,
                revoke,
            },
        ));
        ui.close();
    }
    if saved {
        for (delete, icon, label) in [
            (false, MenuIcon::Clear, "Очистить историю"),
            (true, MenuIcon::Delete, "Удалить чат"),
        ] {
            if row(ui, app, icon, label, delete).menu_click() {
                app.history_menu.dialog = Some((
                    chat_id,
                    Dialog::ClearSaved {
                        delete,
                        last: chat.top_message,
                    },
                ));
                ui.close();
            }
        }
    }
    remove_own(ui,app,chat);
    if (private || basic_group)
        && row(
            ui,
            app,
            MenuIcon::Delete,
            if basic_group {
                "Удалить и покинуть"
            } else {
                "Удалить чат"
            },
            true,
        )
        .menu_click()
    {
        app.history_menu.dialog = Some((
            chat_id,
            Dialog::EditDialog {
                clear: false,
                group: basic_group,
                revoke,
            },
        ));
        ui.close();
    }
    if grouped
        && !basic_group
        && rights.is_some_and(|rights| rights.joined)
        && row(
            ui,
            app,
            MenuIcon::Leave,
            if chat.broadcast {
                "Покинуть канал"
            } else {
                "Покинуть группу"
            },
            true,
        )
        .menu_click()
    {
        confirm_leave(app, chat);
        ui.close();
    }
}

fn block_available(app:&RAyugramApp,chat:&Chat)->bool{
    use crate::telegram::filters::PeerClass;
    chat.kind==ChatKind::Private && chat.id>0 && chat.id!=app.account.id
        && !matches!(chat.id, 489000|1271266957|777000)
        && app.filter_dialogs.get(&chat.id).is_some_and(|d|matches!(d.class,PeerClass::Bot|PeerClass::NonContact))
}

fn can_notify(app:&RAyugramApp,chat:&Chat)->bool {
    chat.kind!=ChatKind::Saved && !chat.forum && app.can_change_notify(chat.id)
}

fn show_entry_info(app:&RAyugramApp,chat:&Chat)->bool {
    app.settings.experimental.profile_in_menu && chat.id!=app.account.id
        && !matches!(chat.kind,ChatKind::Saved|ChatKind::Archive)
        && !matches!(chat.id,489000|1271266957)
}

fn entry_info(chat:&Chat)->(MenuIcon,&'static str){
    match chat.kind {
        ChatKind::Group => (MenuIcon::Info,"Информация о группе"),
        ChatKind::Channel if chat.broadcast => (MenuIcon::Info,"Описание канала"),
        ChatKind::Channel => (MenuIcon::Info,"Информация о группе"),
        _ => (MenuIcon::Profile,"Показать профиль"),
    }
}

pub(super) fn entry_height(app:&RAyugramApp,chat:&Chat)->f32 {
    use super::dialog_quick::{request, Action};
    let mut rows = [Action::Archive,Action::Pin,Action::Read].into_iter()
        .filter(|action|request(app,chat,*action).is_some()).count() + 1;
    rows += usize::from(show_entry_info(app,chat));
    rows += usize::from(can_notify(app,chat));
    rows += usize::from(super::settings_folders::menu::available(app,chat.id));
    rows += usize::from(block_available(app,chat));
    let rights = super::channel_tools::menu_rights(app,chat.id);
    let basic_group = chat.kind == ChatKind::Group
        && PeerId::from_bot_api_dialog_id(chat.id).is_some_and(|id|id.kind()==PeerKind::Chat);
    if basic_group || matches!(chat.kind,ChatKind::Private|ChatKind::Saved) {
        rows+=2;
    } else {
        rows+=usize::from(rights.is_some_and(|r|r.clear_history.is_some()));
        rows+=usize::from(rights.is_some_and(|r|r.joined));
    }
    rows+=usize::from(chat.kind==ChatKind::Group && rights.is_some_and(|r|r.joined));
    24.+rows as f32*34.
}

fn entry_quick(ui:&mut egui::Ui,app:&mut RAyugramApp,peer:&Chat,action:super::dialog_quick::Action) {
    use super::dialog_quick;
    use crate::telegram::dialog_quick::Operation;
    let Some(req)=dialog_quick::request(app,peer,action) else {return;};
    let (icon,text)=match req.op {
        Operation::Archive(true)=>(native_icon!(ui,"archive"),"Архивировать"),
        Operation::Archive(false)=>(native_icon!(ui,"unarchive"),"Вернуть из архива"),
        Operation::Pin{value:true,..}=>(native_icon!(ui,"pin"),"Закрепить"),
        Operation::Pin{value:false,..}=>(native_icon!(ui,"unpin"),"Открепить"),
        Operation::Unread(true)=>(native_icon!(ui,"unread"),"Пометить как непрочитанное"),
        Operation::Unread(false)|Operation::ReadForum=>(native_icon!(ui,"read"),"Пометить как прочитанное"),
        _=>return,
    };
    if super::chats::menu_row_with_padding(ui,Some(&icon),text,color("windowFg"),10.).menu_click() {
        dialog_quick::dispatch(app,req);
        ui.close();
    }
}

pub(super) fn entry_actions(ui:&mut egui::Ui,app:&mut RAyugramApp,chat:&Chat) {
    use super::{dialog_quick::Action,settings_folders::menu};
    entry_quick(ui,app,chat,Action::Archive);
    entry_quick(ui,app,chat,Action::Pin);
    if show_entry_info(app,chat) {
        let (icon,label)=entry_info(chat);
        if row(ui,app,icon,label,false).menu_click() {
            super::peer_info::open(app,chat.id);
            ui.close();
        }
    }
    if can_notify(app,chat){ notifications(ui,app,chat); }
    entry_quick(ui,app,chat,Action::Read);
    if menu::available(app,chat.id) && let Some(choice)=menu::show(ui,app,chat) {
        menu::apply(app,chat.id,choice);
    }
    let had_dialog=app.history_menu.dialog.is_some();
    if block_available(app,chat){
        super::settings_privacy::Overview::prepare_blocked_for_menu(app);
        let blocked=app.ayu_filters.is_blocked(chat.id);
        let (icon,text)=match (chat.bot,blocked){
            (true,false)=>(native_icon!(ui,"block"),"Остановить и блокировать"),
            (true,true)=>(native_icon!(ui,"restart_bot"),"Перезапустить бота"),
            (false,true)=>(native_icon!(ui,"unblock"),"Разблокировать"),
            (false,false)=>(native_icon!(ui,"block"),"Заблокировать"),
        };
        if menu_row(ui,Some(&icon),text,color("windowFg")).menu_click(){
            if blocked || chat.bot {
                send(app,chat.id,Request::Block{blocked:!blocked,bot:chat.bot});
            }else{
                app.history_menu.dialog=Some((chat.id,Dialog::Block(app.chat_display_title(chat).into())));
            }
            ui.close();
        }
    }
    remove_actions(ui,app,chat);
    if !had_dialog && app.history_menu.dialog.as_ref().is_some_and(|(id,_)|*id==chat.id){
        app.history_menu.list_source=Some((app.account.id,app.auth_generation,chat.id));
    }
}

fn notifications(ui: &mut egui::Ui, app: &mut RAyugramApp, peer:&Chat) {
    let chat=peer.id;
    use crate::telegram::channel_tools::Tone;

    let dialog = app.filter_dialogs.get(&chat);
    if app.channel_muted(chat) {
        let button = row(ui, app, MenuIcon::Unmute, "Включить уведомления", false);
        if let Some(remaining) = dialog
            .and_then(|dialog| dialog.mute_until)
            .and_then(mute_remaining)
        {
            ui.painter().text(
                button.rect.right_center() - Vec2::new(17., 0.),
                egui::Align2::RIGHT_CENTER,
                remaining,
                egui::FontId::proportional(13.),
                color(if button.hovered() {
                    "windowSubTextFgOver"
                } else {
                    "windowSubTextFg"
                }),
            );
        }
        if button.menu_click() {
            app.set_channel_muted(chat, false);
            ui.close();
        }
        return;
    }

    let sound_off = dialog.and_then(|dialog| dialog.tone) == Some(Tone::None);
    let label = "Выключить уведомления";
    let button = if sound_off {
        let icon = native_icon!(ui, "silent");
        menu_row(ui, Some(&icon), label, color("windowFg"))
    } else {
        row(ui, app, MenuIcon::Mute, label, false)
    };
    arrow(ui, button.rect);
    submenu(ui, &button, |ui| {
        ui.set_width(230.);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if row(ui, app, MenuIcon::SoundSelect, "Выбрать звук", false).menu_click() {
            super::settings_notifications::open_peer_editor(app,peer,true);
            ui.close();
        }
        let (icon, title, tone) = if sound_off {
            (MenuIcon::SoundOn, "Включить звук", Tone::Default)
        } else {
            (MenuIcon::SoundOff, "Выключить звук", Tone::None)
        };
        if row(ui, app, icon, title, false).menu_click() {
            app.set_chat_tone(chat, tone);
            ui.close();
        }
        if row(ui, app, MenuIcon::MuteFor, "Выключить на время…", false).menu_click()
        {
            super::settings_notifications::open_peer_editor(app,peer,false);
            ui.close();
        }
        if super::chats::menu_row_with_padding(ui, app.assets.menu.get(&MenuIcon::Mute),
            label, color("attentionButtonFg"), 12.).menu_click() {
            app.set_channel_muted(chat, true);
            ui.close();
        }
    });
}

fn mute_remaining(until: i32) -> Option<String> {
    let remaining = i64::from(until) - chrono::Utc::now().timestamp();
    if remaining <= 60 {
        return None;
    }
    // Ui::FormatMuteForTiny uses rounded units and hides a permanent mute.
    let (unit, suffix) = [
        (60, "м", 59 * 60),
        (3600, "ч", 23 * 3600),
        (86400, "д", 6 * 86400),
        (7 * 86400, "н", 21 * 86400),
        (31 * 86400, "мес", 341 * 86400),
        (365 * 86400, "г", 366 * 86400),
    ]
    .into_iter()
    .find_map(|(unit, suffix, limit)| (remaining <= limit).then_some((unit, suffix)))?;
    Some(format!("{}{suffix}", (remaining + unit / 2) / unit))
}

pub(super) fn separator(ui: &mut egui::Ui) {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 11.), egui::Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        egui::Stroke::new(1., color("menuSeparatorFg")),
    );
}

pub fn private_content_protected(app: &RAyugramApp, chat: i64) -> bool {
    app.history_menu
        .appearance
        .peer(chat)
        .is_some_and(|peer| peer.protection != ContentProtection::Off)
}

fn server_premium(app: &RAyugramApp) -> bool {
    app.profile
        .as_ref()
        .map_or(app.account.premium, |profile| profile.premium)
}

fn protection_icon(ui: &egui::Ui, name: &'static str) -> egui::TextureHandle {
    let bytes = match name {
        "share_on" => include_bytes!(
            "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/share_on.svg"
        )
        .as_slice(),
        "download_off" => include_bytes!(
            "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/download_off.svg"
        )
        .as_slice(),
        _ => include_bytes!(
            "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/share_off.svg"
        )
        .as_slice(),
    };
    let size = (24. * ui.ctx().pixels_per_point()).ceil().clamp(24., 72.) as u32;
    let id = egui::Id::unique(("history-content-protection-icon", name, size));
    if let Some(texture) = ui
        .ctx()
        .data(|data| data.get_temp::<egui::TextureHandle>(id))
    {
        return texture;
    }
    let texture = assets::load_svg_mask(ui.ctx(), name, bytes, size);
    ui.ctx()
        .data_mut(|data| data.insert_temp(id, texture.clone()));
    texture
}

fn private_chat_actions(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    chat: &Chat,
    saved: bool,
    private: bool,
    service: bool,
) {
    let id = chat.id;
    let peer = app.history_menu.appearance.peer(id);
    let premium = server_premium(app);
    let appearance_allowed = saved
        || (private
            && !service
            && peer.is_some_and(|peer| !peer.inaccessible && (!peer.requires_premium || premium)));
    if appearance_allowed
        && row(ui, app, MenuIcon::ChatWallpaper, "Установить обои", false).clicked()
    {
        super::saved_appearance::toggle(app, id);
        ui.close();
    }
    let Some(peer) = peer
        .filter(|peer| private && !chat.bot && !service && id % 1000 != 0 && !peer.inaccessible)
    else {
        return;
    };
    let protected = peer.protection != ContentProtection::Off;
    let icon = protection_icon(ui, if protected { "share_on" } else { "share_off" });
    let enabled = app.worker.is_some() && app.history_menu.pending.is_none();
    let label = if protected {
        "Разрешить копирование"
    } else {
        "Запретить копирование"
    };
    let clicked = ui
        .add_enabled_ui(enabled, |ui| {
            menu_row(
                ui,
                Some(&icon),
                label,
                color(if enabled {
                    "windowFg"
                } else {
                    "windowSubTextFg"
                }),
            )
            .clicked()
        })
        .inner;
    if !clicked {
        return;
    }
    ui.close();
    if protected {
        let recently_enabled = app
            .history_menu
            .protection_enabled_at
            .get(&id)
            .is_some_and(|instant| instant.elapsed() < Duration::from_secs(86_400));
        if peer.protection == ContentProtection::Peer && !recently_enabled {
            app.history_menu.dialog = Some((id, Dialog::RequestSharing(chat.title.clone())));
        } else {
            send(app, id, protection_request(false));
        }
    } else {
        let views = app
            .settings
            .content_protection_intro_views
            .entry(app.account.id.to_string())
            .or_default();
        if *views < 3 {
            *views += 1;
            app.settings_save_after = Some(Instant::now() + Duration::from_millis(500));
            app.history_menu.dialog = Some((id, Dialog::DisableSharing));
        } else if premium {
            send(app, id, protection_request(true));
        } else {
            app.open_settings(super::SettingsPage::Premium);
        }
    }
}

fn protection_request(enabled: bool) -> Request {
    Request::SetContentProtection {
        enabled,
        request_msg_id: None,
    }
}

/// Cursor menus must keep their original anchor when the pointer moves onto
/// the popup. Read the response *before* locking egui memory. secondary_clicked
/// consults InputState and would otherwise re-enter the same Context lock.
pub(super) fn context_anchor(r: &egui::Response, popup: egui::Id) -> Option<egui::Pos2> {
    let pressed = r.secondary_clicked();
    if !pressed && !egui::Popup::is_id_open(&r.ctx, popup) {
        return None;
    }
    let cursor = r.interact_pointer_pos().unwrap_or(r.rect.center());
    let key = popup.with("cursor");
    Some(r.ctx.data_mut(|data| {
        if pressed {
            data.insert_temp(key, cursor);
        }
        data.get_temp(key).unwrap_or(cursor)
    }))
}

pub(super) fn history_popup_frame() -> egui::Frame {
    popup_frame().inner_margin(egui::Margin::symmetric(0, 5))
}

pub(super) fn menu_style(style: &mut egui::Style) {
    let frame = history_popup_frame();
    style.spacing.menu_margin = frame.inner_margin;
    style.visuals.menu_corner_radius = frame.corner_radius;
    style.visuals.popup_shadow = frame.shadow;
    style.visuals.window_fill = frame.fill;
    style.visuals.window_stroke = frame.stroke;
}

/// lib_ui/widgets/popup_menu.cpp: the submenu consumes Escape/Left.
/// egui normally propagates Escape from every child to its root popup.
pub(super) fn submenu(ui: &egui::Ui, button: &Response, content: impl FnOnce(&mut egui::Ui)) {
    submenu_with_behavior(ui, button, egui::PopupCloseBehavior::CloseOnClick, content);
}

pub(super) fn submenu_with_behavior(
    ui: &egui::Ui,
    button: &Response,
    close_behavior: egui::PopupCloseBehavior,
    content: impl FnOnce(&mut egui::Ui),
) {
    use egui::containers::menu::{MenuConfig, MenuState, SubMenu};
    let id = SubMenu::id_from_widget_id(button.id);
    let guard = id.with("closed-by-key");
    let pass = ui.ctx().cumulative_pass_nr();
    let open = MenuState::from_ui(ui, |s, _| s.open_item == Some(id));
    if open && MenuState::is_deepest_open_sub_menu(ui.ctx(), id)
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
            || i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft)) {
        MenuState::from_ui(ui, |s, _| s.open_item = None);
        ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        button.request_focus();
        ui.data_mut(|d| d.insert_temp(guard, pass));
        ui.ctx().request_repaint();
        return;
    }
    // The pointer may still be over the very row whose menu just closed.
    // Keep it closed until it is entered again or explicitly selected.
    if !open && button.contains_pointer() && !button.clicked() && !button.secondary_clicked()
        && !ui.input(|i| i.key_pressed(egui::Key::ArrowRight))
        && ui.data(|d| d.get_temp::<u64>(guard).is_some_and(|last|last+1>=pass)) {
        ui.data_mut(|d| d.insert_temp(guard, pass));
        return;
    }
    ui.data_mut(|d| d.remove::<u64>(guard));
    let config = MenuConfig::new().submenu_gap(0.).style(menu_style)
        .close_behavior(close_behavior);
    SubMenu::new().config(config)
        .show(ui, button, content);
}

fn row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    icon: MenuIcon,
    text: &str,
    attention: bool,
) -> Response {
    menu_row(
        ui,
        app.assets.menu.get(&icon),
        text,
        color(if attention {
            "attentionButtonFg"
        } else {
            "windowFg"
        }),
    )
}

pub(super) fn arrow(ui: &egui::Ui, rect: Rect) {
    let texture = native_icon!(ui, "submenu_arrow");
    assets::paint_icon(
        ui.painter(),
        &texture,
        Rect::from_center_size(rect.right_center() - Vec2::new(18., 0.), Vec2::splat(24.)),
        color("windowBoldFg"),
    );
}

pub(super) fn confirm_leave(app: &mut RAyugramApp, chat: &Chat) {
    app.history_menu.dialog = Some((chat.id, Dialog::Leave{
        channel:chat.broadcast,
        title:app.chat_display_title(chat).into(),
        profile:app.peer_info.chat==Some(chat.id)
    }));
}

pub(super) fn confirm_person(app:&mut RAyugramApp,id:i64,form:super::peer_info::block::Confirmation){
    if form.matches(app,id) && app.history_menu.dialog.is_none() {
        app.history_menu.list_source=None;
        app.history_menu.dialog=Some((id,Dialog::Person(form)));
    }
}

pub(super) fn confirming_profile(app:&RAyugramApp,id:i64)->bool{
    matches!(&app.history_menu.dialog,Some((chat,Dialog::Leave{profile:true,..}|Dialog::Person(_))) if *chat==id)
}

pub(super) fn can_export(app: &RAyugramApp, chat: &Chat) -> bool {
    !matches!(chat.id,489000|1271266957)
        && !app.ayu.streamer_mode && !app.passcode.locked()
        && app.direct_topics.peer(chat.id, None).is_none()
        && !private_content_protected(app, chat.id)
        && !app.filter_dialogs.get(&chat.id).is_some_and(|entry| entry.no_forwards)
        && app.histories.get(&chat.id).is_some_and(|history| {
            history.messages.iter().any(|message| !message.is_service && !message.local_deleted)
        })
}

pub(super) fn export(app: &mut RAyugramApp, chat: &Chat, ctx: egui::Context) {
    if !busy(app) && can_export(app, chat) {
        export::open(app, chat, &ctx);
    }
}

pub(super) fn open_report(app: &mut RAyugramApp, chat: i64) {
    super::message_report::open_peer(app, chat);
}

pub fn dialog(root: &egui::Ui, app: &mut RAyugramApp) {
    let Some((chat, mut dialog)) = app.history_menu.dialog.take() else {
        return;
    };
    let source=app.history_menu.list_source.take();
    let same_target=if let Some(key)=source {
        key==(app.account.id,app.auth_generation,chat)
            && app.chats.iter().chain(&app.archived_chats).any(|entry|entry.id==chat)
    }else if let Dialog::Person(form)=&dialog{
        form.matches(app,chat)
    }else if matches!(dialog,Dialog::Leave{profile:true,..}){
        app.peer_info.chat==Some(chat)
    }else{
        app.selected_chat==Some(chat)
    };
    if !same_target{return;}
    let ctx = root.ctx();
    let body = super::window::body_rect(root);
    let id = egui::Id::unique("history-menu-dialog");
    let area = egui::Modal::default_area(id).anchor(
        egui::Align2::CENTER_CENTER,
        body.center() - ctx.content_rect().center(),
    );
    let width = if matches!(dialog, Dialog::DisableSharing) {
        364.0_f32
    } else {
        320.0
    };
    let width = width.min((body.width() - 20.).max(1.));
    let modal = egui::Modal::new(id)
        .area(area)
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            match &mut dialog {
                Dialog::DisableSharing => disable_sharing(ui, server_premium(app), app.history_menu.pending.is_none()),
                Dialog::RequestSharing(name) => {
                    dialog_heading(ui, "Разрешение на копирование");
                    confirmation(
                        ui,
                        &format!("Копирование в чате можно включить только с согласия {name}. Отправить запрос?"),
                        "Отправить запрос",
                        DialogAction::Send(protection_request(false)),
                    )
                }
                Dialog::DeleteOwn => confirmation(
                    ui,
                    "Вы точно хотите удалить все свои сообщения из этой группы?",
                    "Удалить",
                    DialogAction::Send(Request::DeleteOwn),
                ),
                Dialog::ClearHistory { everyone, last } => confirmation(
                    ui,
                    if *everyone {
                        "Очистить историю этого канала для всех подписчиков?"
                    } else {
                        "Очистить историю этой группы у вас?"
                    },
                    "Очистить",
                    DialogAction::Send(Request::ClearHistory {
                        everyone: *everyone,
                        last: *last,
                    }),
                ),
                Dialog::ClearSaved { delete, last } => confirmation(
                    ui,
                    if *delete {
                        "Удалить чат «Избранное» и все сообщения в нём?"
                    } else {
                        "Удалить все сообщения из «Избранного»?"
                    },
                    if *delete {
                        "Удалить"
                    } else {
                        "Очистить"
                    },
                    DialogAction::Send(Request::ClearSaved {
                        delete: *delete,
                        last: *last,
                    }),
                ),
                Dialog::EditDialog {
                    clear,
                    group,
                    revoke,
                } => {
                    let title = if *group {
                        if *clear {
                            "Очистить историю этой группы у вас?"
                        } else {
                            "Удалить чат и выйти из группы?"
                        }
                    } else {
                        "Удалить историю переписки?"
                    };
                    confirmation_text(ui, title);
                    if let Some(revoke) = revoke {
                        ui.horizontal(|ui| {
                            ui.add_space(24.);
                            ui.checkbox(revoke, "Удалить также у собеседника");
                        });
                    }
                    let (accepted, cancelled, _) = footer(
                        ui,
                        if *group && !*clear {
                            "Покинуть"
                        } else {
                            "Удалить"
                        },
                        true,
                        true,
                        false,
                        true,
                    );
                    if accepted {
                        DialogAction::Send(if *clear {
                            Request::ClearHistory {
                                everyone: revoke.unwrap_or(false),
                                last: 0,
                            }
                        } else {
                            Request::DeleteDialog {
                                revoke: revoke.unwrap_or(false),
                            }
                        })
                    } else if cancelled {
                        DialogAction::Close
                    } else {
                        DialogAction::Keep
                    }
                }
                Dialog::Person(form)=>{
                    let (confirm,cancel,report)=form.show(ui,app);
                    if confirm && form.matches(app,chat){DialogAction::Send(Request::ProfileBlock{block:true,report})}
                    else if cancel{DialogAction::Close}else{DialogAction::Keep}
                }
                Dialog::Block(name)=>confirmation(ui,
                    &format!("Вы действительно хотите заблокировать {name}?"),"Заблокировать",
                    DialogAction::Send(Request::Block{blocked:true,bot:false})),
                Dialog::ClearLocal => confirmation(
                    ui,
                    "Очистить локальную историю удалённых сообщений этого чата?",
                    "Очистить",
                    DialogAction::ClearLocal,
                ),
                Dialog::Leave{channel,title,..} => {
                    use crate::telegram::settings_security::labels::tr;
                    let (r,_)=ui.allocate_exact_size(egui::vec2(ui.available_width(),64.),egui::Sense::hover());
                    super::call_log::avatar(ui,app,r.left_center()+egui::vec2(48.,8.),chat,title,48.);
                    super::appearance::paint_left_elided(ui,r.translate(egui::vec2(0.,8.)),title,semibold(16.),color("boxTextFg"),r.left()+86.,r.right()-24.);
                    confirmation(ui,if *channel {
                        tr("lng_sure_leave_channel","Вы действительно хотите покинуть этот канал?")
                    } else {
                        tr("lng_sure_leave_group","Вы действительно хотите покинуть эту группу?")
                    },tr("lng_box_leave","Покинуть"),DialogAction::Send(Request::Leave))
                },
            }
        });

    match modal.inner {
        DialogAction::ClearLocal => app.clear_local_deleted(chat),
        DialogAction::Send(request) => send(app, chat, request),
        DialogAction::Premium => app.open_settings(super::SettingsPage::Premium),
        DialogAction::Close => {}
        DialogAction::Keep if !modal.should_close() => {
            app.history_menu.list_source=source;
            app.history_menu.dialog = Some((chat, dialog));
        }
        DialogAction::Keep => {}
    }
}

enum DialogAction {
    Keep,
    Close,
    ClearLocal,
    Premium,
    Send(Request),
}

pub(super) fn dialog_heading(ui: &mut egui::Ui, title: &str) {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 37.), egui::Sense::hover());
    ui.painter().text(
        rect.left_center() + Vec2::new(24., 5.),
        egui::Align2::LEFT_CENTER,
        title,
        semibold(16.),
        color("boxTitleFg"),
    );
}

fn disable_sharing(ui: &mut egui::Ui, premium: bool, ready: bool) -> DialogAction {
    let (top, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 65.), egui::Sense::hover());
    let close = Rect::from_center_size(top.right_top() + Vec2::new(-24., 24.), Vec2::splat(36.));
    let response = ui.interact(
        close,
        ui.scope_id().with("disable-sharing-close"),
        egui::Sense::click(),
    );
    ui.painter().text(
        close.center(),
        egui::Align2::CENTER_CENTER,
        "×",
        egui::FontId::proportional(25.),
        color(if response.hovered() {
            "boxTitleCloseFgOver"
        } else {
            "boxTitleCloseFg"
        }),
    );
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        return DialogAction::Close;
    }
    let icon = protection_icon(ui, "share_off");
    assets::paint_icon(
        ui.painter(),
        &icon,
        Rect::from_center_size(top.center() + Vec2::new(0., 6.), Vec2::splat(42.)),
        color("windowBgActive"),
    );
    let (title, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.), egui::Sense::hover());
    ui.painter().text(
        title.center(),
        egui::Align2::CENTER_CENTER,
        "Запрет на копирование",
        semibold(20.),
        color("boxTitleFg"),
    );
    for (icon, title, description) in [
        (
            "share_off",
            "Без пересылки",
            "Сообщения отсюда нельзя будет пересылать в другие чаты.",
        ),
        (
            "download_off",
            "Без сохранения",
            "Нельзя будет копировать текст сообщений и сохранять фотографии и видео.",
        ),
    ] {
        let description = text_layout(
            ui,
            description,
            egui::FontId::proportional(13.),
            color("windowSubTextFg"),
            ui.available_width() - 88.,
            18.,
        );
        let (rect, _) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), 41. + description.size().y),
            egui::Sense::hover(),
        );
        let icon = protection_icon(ui, icon);
        assets::paint_icon(
            ui.painter(),
            &icon,
            Rect::from_min_size(rect.min + Vec2::new(26., 13.), Vec2::splat(24.)),
            color("windowBgActive"),
        );
        ui.painter().text(
            rect.min + Vec2::new(61., 11.),
            egui::Align2::LEFT_TOP,
            title,
            semibold(14.),
            color("boxTextFg"),
        );
        ui.painter().galley(
            rect.min + Vec2::new(61., 31.),
            description,
            color("windowSubTextFg"),
        );
    }
    let (footer, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 85.), egui::Sense::hover());
    let rect = Rect::from_min_size(
        footer.min + Vec2::new(28., 16.),
        Vec2::new((footer.width() - 56.).max(1.), 42.),
    );
    let response = ui.interact(
        rect,
        ui.scope_id().with("disable-sharing-confirm"),
        if ready {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    ui.painter().rect_filled(
        rect,
        9.,
        color(if ready && response.is_pointer_button_down_on() {
            "activeButtonBgRipple"
        } else if ready && response.hovered() {
            "activeButtonBgOver"
        } else {
            "activeButtonBg"
        }),
    );
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        if premium {
            "Запретить копирование"
        } else {
            "Доступно с Telegram Premium"
        },
        semibold(14.),
        color(if ready {
            "activeButtonFg"
        } else {
            "windowSubTextFg"
        }),
    );
    if ready
        && response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    {
        if premium {
            DialogAction::Send(protection_request(true))
        } else {
            DialogAction::Premium
        }
    } else {
        DialogAction::Keep
    }
}

pub(super) fn text_layout(
    ui: &egui::Ui,
    text: &str,
    font: egui::FontId,
    fg: egui::Color32,
    width: f32,
    line_height: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text.into(), font, fg, width.max(1.));
    job.sections[0].format.line_height = Some(line_height);
    ui.painter().layout_job(job)
}

fn confirmation(
    ui: &mut egui::Ui,
    message: &str,
    action_label: &str,
    action: DialogAction,
) -> DialogAction {
    confirmation_text(ui, message);
    let (accept, cancel, _) = footer(ui, action_label, true, true, false, true);
    if accept {
        action
    } else if cancel {
        DialogAction::Close
    } else {
        DialogAction::Keep
    }
}

pub(super) fn confirmation_text(ui: &mut egui::Ui, message: &str) {
    let fg = color("boxTextFg");
    let galley = text_layout(
        ui,
        message,
        egui::FontId::proportional(14.),
        fg,
        ui.available_width() - 48.,
        22.,
    );
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 30. + galley.size().y),
        egui::Sense::hover(),
    );
    ui.painter()
        .galley(rect.min + Vec2::new(24., 22.), galley, fg);
}

pub(super) fn reason(ui: &mut egui::Ui, title: &str, enabled: bool) -> Response {
    let fg = color("boxTextFg");
    // AddReportOptionButton reserves the icon, both insets and settingsButtonRightSkip.
    let width = (ui.available_width() - 22. - 16. - 23. - 8.).max(1.);
    let mut label = egui::text::LayoutJob::simple(
        title.into(), egui::FontId::proportional(14.), fg, width,
    );
    label.sections[0].format.line_height = Some(19.);
    // Match the Open Sans advance of Qt's FlatLabel at 100% scale.
    label.sections[0].format.extra_letter_spacing = 0.12;
    let galley = ui.painter().layout_job(label);
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), galley.size().y + 14.),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    if !ui.is_rect_visible(rect) {
        return response;
    }
    if enabled && response.hovered() {
        ui.painter().rect_filled(rect, 0., color("windowBgOver"));
    }
    ui.painter()
        .galley(rect.min + Vec2::new(22., 7.), galley, fg);
    macro_rules! mask {
        ($variant:literal) => {
            include_bytes!(concat!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/settings/premium/arrow",
                $variant,
                ".png"
            ))
        };
    }
    let texture = assets::load_adaptive_mask(
        ui.ctx(),
        "report-option-arrow",
        [mask!(""), mask!("@2x"), mask!("@3x")],
    );
    assets::paint_icon(
        ui.painter(),
        &texture,
        Rect::from_center_size(rect.right_center() - Vec2::new(16., 0.), Vec2::splat(16.)),
        fg,
    );
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

pub(super) fn footer(
    ui: &mut egui::Ui,
    label: &str,
    attention: bool,
    cancel: bool,
    back: bool,
    enabled: bool,
) -> (bool, bool, bool) {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 54.), egui::Sense::hover());
    let right = rect.right() - 10.;
    let (accept, left) = footer_button(ui, rect, right, label, attention, enabled, true);
    let cancel = cancel && footer_button(ui, rect, left - 6., "Отмена", false, true, true).0;
    let back = back && footer_button(ui, rect, rect.left() + 6., "Назад", false, true, false).0;
    (accept, cancel, back)
}

pub(super) fn footer_button(
    ui: &mut egui::Ui,
    footer: Rect,
    edge: f32,
    label: &str,
    attention: bool,
    enabled: bool,
    align_right: bool,
) -> (bool, f32) {
    let fg = color(if !enabled {
        "windowSubTextFg"
    } else if attention {
        "attentionButtonFg"
    } else {
        "lightButtonFg"
    });
    let text = ui.painter().layout_no_wrap(label.into(), semibold(14.), fg);
    let size = Vec2::new(text.size().x + 30., 34.);
    let rect = Rect::from_min_size(
        egui::pos2(
            if align_right { edge - size.x } else { edge },
            footer.top() + 10.,
        ),
        size,
    );
    let response = ui.interact(
        rect,
        ui.scope_id().with(("history-dialog-action", label)),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    if enabled && response.hovered() {
        ui.painter().rect_filled(
            rect,
            4.,
            color(match (attention, response.is_pointer_button_down_on()) {
                (true, true) => "attentionButtonBgRipple",
                (true, false) => "attentionButtonBgOver",
                (false, true) => "lightButtonBgRipple",
                (false, false) => "lightButtonBgOver",
            }),
        );
    }
    ui.painter()
        .galley(rect.center() - text.size() * 0.5, text, fg);
    (
        enabled
            && response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked(),
        rect.left(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_tl_types::types;

    #[test]
    fn entry_context_menu_returns_one_level_at_a_time(){
        use super::super::chats::entry_menu;
        use crate::telegram::filters::test_filter_dialog;
        use egui::{Event,PointerButton,Modifiers,Pos2,Key};
        let ctx=egui::Context::default();
        let mut app=RAyugramApp::isolated(&ctx);
        app.account.id=92;
        let chat=crate::app::test_dialog(42);
        app.chats=vec![chat.clone()];
        let mut detail=test_filter_dialog(42);
        detail.folder_id=Some(0);
        detail.mute_until=None;
        detail.muted=false;
        app.filter_dialogs.insert(42,detail);
        let mut frame=|events| {
            let mut out=ctx.run_ui(egui::RawInput{
                events,screen_rect:Some(Rect::from_min_size(Pos2::ZERO,Vec2::new(800.,500.))),..Default::default()
            },|ui|{
                let (_,row)=ui.allocate_exact_size(Vec2::new(300.,95.),egui::Sense::click());
                if entry_menu::wants(&row,&app,42){entry_menu::dialog(&row,&mut app,&chat);}
            });
            out.textures_delta.clear();
            out
        };
        let click=|pos,button,pressed|Event::PointerButton{pos,button,pressed,modifiers:Modifiers::NONE};
        let key=|key,pressed|Event::Key{key,physical_key:None,pressed,modifiers:Modifiers::NONE,repeat:false};
        let pos=Pos2::new(110.,65.);
        frame(vec![]);
        frame(vec![Event::PointerMoved(pos)]);
        frame(vec![click(pos,PointerButton::Secondary,true)]);
        frame(vec![click(pos,PointerButton::Secondary,false)]);
        let name="Выключить уведомления";
        let item=label(&frame(vec![]),name)+Vec2::new(6.,6.);
        for back in [Key::Escape,Key::ArrowLeft]{
            frame(vec![Event::PointerMoved(item)]);
            frame(vec![click(item,PointerButton::Primary,true)]);
            frame(vec![click(item,PointerButton::Primary,false)]);
            let out=frame(vec![]);
            assert!(find_label(&out,"Выбрать звук").is_some());
            assert_eq!(out.shapes.iter().filter(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==name)).count(),2);
            frame(vec![key(back,true)]);
            frame(vec![key(back,false)]);
            let out=frame(vec![]);
            assert!(find_label(&out,"Выбрать звук").is_none());
            assert!(find_label(&out,name).is_some());
            assert!(egui::Popup::is_any_open(&ctx));
        }
        frame(vec![key(Key::Escape,true)]);
        assert!(!egui::Popup::is_any_open(&ctx));
        assert!(app.history_menu.pending.is_none());
    }

    #[test]
    fn entry_context_menu_cannot_act_on_selected_or_recycled_rows(){
        use super::super::chats::entry_menu;
        use crate::telegram::filters::{test_filter_dialog, PeerClass};
        use crate::telegram::dialog_quick::Operation;
        use egui::PointerButton::{Primary,Secondary};
        for (item,button,action) in [
            ("Архивировать",Primary,Some(Operation::Archive(true))),
            ("Закрепить",Secondary,Some(Operation::Pin{value:true,folder:0})),
            ("Пометить как непрочитанное",Primary,Some(Operation::Unread(true))),
            ("Очистить историю",Secondary,None),
            ("Удалить чат",Primary,None),
            ("Заблокировать",Secondary,None)
        ] {
            let ctx=egui::Context::default();
            let mut app=RAyugramApp::isolated(&ctx);
            app.account.id=92;
            app.selected_chat=Some(88);
            let chat=crate::app::test_dialog(42);
            app.chats=vec![chat.clone(),crate::app::test_dialog(88)];
            let mut detail=test_filter_dialog(42);
            detail.folder_id=Some(0);
            detail.unread_mark=false;
            detail.unread_count=0;
            detail.unread_mentions_count=0;
            detail.class=PeerClass::NonContact;
            app.filter_dialogs.insert(42,detail);
            exercise_context_menu(&ctx,item,button,|row| {
                if entry_menu::wants(row,&app,42) {
                    entry_menu::dialog(row,&mut app,&chat);
                }
            });
            assert_eq!(app.selected_chat,Some(88));
            assert!(app.history_menu.pending.is_none());
            assert_eq!(app.dialog_quick_pending.get(&42).map(|x|x.op),action);
            assert!(!app.dialog_quick_pending.contains_key(&88));
            if action.is_none(){
                assert_eq!(app.history_menu.list_source,Some((92,app.auth_generation,42)));
                draw_dialog(&ctx,&mut app,vec![]);
                assert!(matches!(app.history_menu.dialog,Some((42,_))));
                app.auth_generation+=1;
                draw_dialog(&ctx,&mut app,vec![]);
                assert!(app.history_menu.dialog.is_none());
                assert!(app.history_menu.list_source.is_none());
            }
        }
    }

    fn draw_dialog(
        ctx: &egui::Context,
        app: &mut RAyugramApp,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let screen = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(960., 780.));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            let body = Rect::from_min_max(screen.min + Vec2::new(0., 24.), screen.max);
            let ui = ui.new_child(egui::UiBuilder::new().max_rect(body));
            dialog(&ui, app);
            crate::ui::message_report::show(&ui, app);
        });
        output.textures_delta.clear();
        output
    }

    fn label(output: &egui::FullOutput, text: &str) -> egui::Pos2 {
        find_label(output, text).unwrap_or_else(|| panic!("missing label {text}"))
    }

    fn find_label(output: &egui::FullOutput, text: &str) -> Option<egui::Pos2> {
        output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(shape) if shape.galley.job.text == text => Some(shape.pos),
            _ => None,
        })
    }

    fn draw_menu(ctx: &egui::Context, app: &mut RAyugramApp, chat: &Chat) -> egui::FullOutput {
        draw_menu_frame(ctx, app, chat, vec![])
    }

    fn draw_menu_frame(ctx: &egui::Context, app: &mut RAyugramApp, chat: &Chat, events: Vec<egui::Event>) -> egui::FullOutput {
        let mut output = ctx.run_ui(
            egui::RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(960., 780.))),
                ..Default::default()
            },
            |ui| {
                let button = ui.button("...");
                egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&button));
                show(ui, app, chat, &button);
            },
        );
        output.textures_delta.clear();
        output
    }

    #[test]
    fn export_command_accepts_either_menu_button_and_does_not_start_a_transfer() {
        use egui::{Event, PointerButton};
        for button in [PointerButton::Primary, PointerButton::Secondary] {
            let ctx = egui::Context::default();
            let mut app = RAyugramApp::isolated(&ctx);
            let mut chat = crate::ui::chats::tests::private_chat(42);
            chat.kind = ChatKind::Saved;
            app.histories.entry(chat.id).or_default().messages
                .push_back(crate::ui::chats::tests::text_message(1));
            draw_menu(&ctx, &mut app, &chat);
            let out = draw_menu(&ctx, &mut app, &chat);
            let pos = label(&out, "Экспорт истории чата") + Vec2::splat(6.);
            let click = |pressed| Event::PointerButton {
                pos, button, pressed, modifiers: egui::Modifiers::NONE,
            };
            draw_menu_frame(&ctx, &mut app, &chat, vec![Event::PointerMoved(pos)]);
            draw_menu_frame(&ctx, &mut app, &chat, vec![click(true)]);
            assert!(app.export_panel.is_none());
            draw_menu_frame(&ctx, &mut app, &chat, vec![click(false)]);
            assert!(app.export_panel.is_some(), "export via {button:?}");
            assert!(app.history_menu.pending.is_none());
        }
    }

    #[test]
    fn saved_menu_matches_the_running_ayugram() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let mut chat = crate::ui::chats::tests::private_chat(42);
        chat.kind = ChatKind::Saved;
        app.account.premium = true;
        app.histories
            .entry(chat.id)
            .or_default()
            .messages
            .push_back(crate::ui::chats::tests::text_message(1));
        draw_menu(&ctx, &mut app, &chat);
        let output = draw_menu(&ctx, &mut app, &chat);
        let actions = [
            "AyuGram",
            "В начало",
            "Создать опрос",
            "Создать список",
            "Установить обои",
            "Экспорт истории чата",
            "Очистить историю",
            "Удалить чат",
        ];
        assert!(
            actions
                .windows(2)
                .all(|pair| label(&output, pair[0]).y < label(&output, pair[1]).y)
        );
        assert!(
            output
                .shapes
                .iter()
                .all(|shape| !matches!(&shape.shape, egui::Shape::Text(text)
            if text.galley.job.text == "Источники сообщений"))
        );
        app.account.premium = false;
        let output = draw_menu(&ctx, &mut app, &chat);
        assert!(
            output
                .shapes
                .iter()
                .all(|shape| !matches!(&shape.shape, egui::Shape::Text(text)
            if text.galley.job.text == "Создать список"))
        );
    }

    #[test]
    fn broadcast_menu_keeps_admin_actions_in_order_and_hides_them_for_subscribers() {
        use crate::telegram::{
            channel_tools::MenuRights,
            filters::{FilterDialog, PeerClass},
        };
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let mut chat = crate::ui::chats::tests::private_chat(42);
        chat.kind = ChatKind::Channel;
        chat.broadcast = true;
        app.histories
            .entry(chat.id)
            .or_default()
            .messages
            .push_back(crate::ui::chats::tests::text_message(1));
        let rights = MenuRights {
            joined: true,
            creator: true,
            manage: true,
            stories: true,
            poll: true,
            boost: true,
            clear_history: Some(true),
            ..Default::default()
        };
        app.filter_dialogs.insert(
            chat.id,
            FilterDialog {
                chat_id: chat.id,
                class: PeerClass::Broadcast,
                folder_id: None,
                muted: false,
                silent_posts: None,
                mute_until: None,
                tone: None,
                timer_access: Default::default(),
            history_ttl: 0,
            admin_access: Default::default(),
                channel_menu: Some(rights),
                private_attachments:Default::default(),
                can_post_messages: true,
                notification_exception:true,
                notification_reply:Default::default(),
                no_forwards: false,
                channel_pts: None,
                read_inbox_max_id: 0,
                unread_count: 0,
                forum_badge: None,
                unread_mark: false,
                unread_mentions_count: 0,
                fake_unread_while_opened: false,
            },
        );
        draw_menu(&ctx, &mut app, &chat);
        let output = draw_menu(&ctx, &mut app, &chat);
        let actions = [
            "Описание канала",
            "В начало",
            "Управление каналом",
            "Архив историй",
            "Проголосовать",
            "Создать опрос",
            "Экспорт истории чата",
            "Очистить историю",
            "Покинуть канал",
        ];
        assert!(
            actions
                .windows(2)
                .all(|pair| label(&output, pair[0]).y < label(&output, pair[1]).y)
        );

        app.filter_dialogs.get_mut(&chat.id).unwrap().channel_menu = Some(MenuRights {
            joined: true,
            boost: true,
            ..Default::default()
        });
        let output = draw_menu(&ctx, &mut app, &chat);
        let _ = label(&output, "Пожаловаться");
        assert!(output.shapes.iter().all(|shape| !matches!(&shape.shape, egui::Shape::Text(shape)
            if ["Управление каналом", "Архив историй", "Создать опрос", "Очистить историю"].contains(&shape.galley.job.text.as_str()))));
    }

    #[test]
    fn private_and_basic_group_menus_offer_the_correct_history_actions() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.account.premium = true;
        let mut chat = crate::ui::chats::tests::private_chat(42);
        draw_menu(&ctx, &mut app, &chat);
        let output = draw_menu(&ctx, &mut app, &chat);
        let actions = [
            "Показать профиль",
            "В начало",
            "Создать список",
            "Очистить историю",
            "Удалить чат",
        ];
        assert!(
            actions
                .windows(2)
                .all(|pair| label(&output, pair[0]).y < label(&output, pair[1]).y)
        );
        assert!(find_label(&output, "Создать опрос").is_none());
        assert!(find_label(&output, "Экспорт истории чата").is_none());

        chat.id = -42;
        chat.kind = ChatKind::Group;
        draw_menu(&ctx, &mut app, &chat);
        let output = draw_menu(&ctx, &mut app, &chat);
        assert!(label(&output, "Очистить историю").y < label(&output, "Удалить и покинуть").y);
        assert!(find_label(&output, "Покинуть группу").is_none());
    }

    #[test]
    fn history_menu_dialog_uses_native_width_and_right_aligned_actions() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.selected_chat = Some(42);
        app.history_menu.dialog = Some((42, Dialog::DeleteOwn));
        draw_dialog(&ctx, &mut app, vec![]);
        let output = draw_dialog(&ctx, &mut app, vec![]);
        let area = egui::Id::unique("history-menu-dialog");
        let rect = ctx.memory(|memory| memory.area_rect(area)).unwrap();
        assert_eq!(rect.width(), 320.);
        assert!((rect.center().y - 402.).abs() < 1., "{rect:?}");
        let cancel = label(&output, "Отмена");
        let delete = label(&output, "Удалить");
        assert_eq!(cancel.y, delete.y);
        assert!(cancel.x > rect.center().x - 24. && cancel.x < delete.x);
        let pos = cancel + Vec2::new(15., 8.);
        for pressed in [true, false] {
            draw_dialog(
                &ctx,
                &mut app,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        assert!(app.history_menu.dialog.is_none());
        assert!(app.history_menu.pending.is_none());
    }

    #[test]
    fn report_reasons_are_full_width_rows_with_a_separate_footer() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.selected_chat = Some(42);
        app.message_report = Some(crate::ui::message_report::Report::new(42, vec![], 1));
        let reasons = ["Не нравится", "Спам", "Не нарушает закон, но надо удалить"];
        let stage = types::ReportResultChooseOption {
            title: "Что не так с этой группой?".into(),
            options: reasons
                .iter()
                .enumerate()
                .map(|(i, text)| {
                    types::MessageReportOption {
                        text: (*text).into(),
                        option: vec![i as u8],
                    }
                    .into()
                })
                .collect(),
        };
        crate::ui::message_report::receive(&mut app, 1, Ok(stage.into()));
        draw_dialog(&ctx, &mut app, vec![]);
        let output = draw_dialog(&ctx, &mut app, vec![]);
        let first = label(&output, reasons[0]);
        let second = label(&output, reasons[1]);
        let last = label(&output, reasons[2]);
        let close = label(&output, "Закрыть");
        assert_eq!(first.x, 342.);
        assert_eq!(first.x, second.x);
        assert_eq!(second.y - first.y, 33.);
        assert!(close.x > 540. && close.y > last.y + 38.);
    }
}

/// Drive a real secondary press and release through egui and then choose the
/// requested item, even if the popup is anchored away from the original row.
#[cfg(test)]
pub(super) fn exercise_context_menu(
    ctx: &egui::Context,
    item: &str,
    button: egui::PointerButton,
    mut menu: impl FnMut(&egui::Response),
) {
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Sense, Vec2};
    let click = |pos, button, pressed| Event::PointerButton{pos,button,pressed,modifiers:Modifiers::NONE};
    let pos = Pos2::new(105., 65.);
    let mut frame = |events: Vec<Event>| {
        let mut output = ctx.run_ui(RawInput {
            events, screen_rect: Some(Rect::from_min_size(Pos2::ZERO,Vec2::new(500.,410.))),
            ..Default::default()
        }, |ui| {
            let (_, row) = ui.allocate_exact_size(Vec2::new(300.,95.), Sense::click());
            menu(&row);
        });
        let point = output.shapes.iter().find_map(|item_shape| match &item_shape.shape {
            egui::Shape::Text(t) if t.galley.text()==item => Some(t.pos + t.galley.size()*0.5),
            _=>None,
        });
        output.textures_delta.clear();
        point
    };
    frame(vec![]);
    frame(vec![Event::PointerMoved(pos)]);
    frame(vec![click(pos, PointerButton::Secondary, true)]);
    frame(vec![click(pos, PointerButton::Secondary, false)]);
    assert!(egui::Popup::is_any_open(ctx));
    let target = frame(vec![]).unwrap_or_else(|| panic!("missing action {item}"));
    assert_eq!(frame(vec![Event::PointerMoved(target)]),Some(target));
    frame(vec![click(target,button,true)]);
    frame(vec![click(target,button,false)]);
    frame(vec![]);
    assert!(!egui::Popup::is_any_open(ctx));
}

pub(crate) mod export;

use anyhow::{Context, Result, ensure};
use grammers_client::Client;
use grammers_session::types::{PeerKind, PeerRef};
use grammers_tl_types as tl;

pub(crate) const TTL_DAYS: [i32; 16] = [1, 2, 3, 4, 5, 6, 7, 14, 21, 31, 62, 93, 124, 155, 186, 365];

#[derive(Clone, Copy, Debug)]
pub(crate) struct TimerChange {
    pub account: i64,
    pub generation: u64,
    pub chat: i64,
    pub period: i32,
}

impl TimerChange {
    pub fn valid(self, account: i64, generation: u64, chat: i64) -> bool {
        account > 0 && self.account == account && self.generation == generation
            && self.chat == chat && chat != account && !matches!(chat, 0 | 333000 | 777000 | 489000 | 1271266957)
            && (self.period == 0 || TTL_DAYS.iter().any(|&days| self.period == days * 86_400))
    }
}

#[derive(Clone, Debug)]
pub enum Request {
    Block { blocked: bool, bot: bool },
    ProfileBlock { block: bool, report: bool },
    Jump,
    SetTtl(TimerChange),
    FolderMembership { folder: i32, add: bool, dialog: Box<super::filters::FilterDialog> },
    Export(Box<export::Job>),
    DeleteOwn,
    ClearHistory {
        everyone: bool,
        last: i32,
    },
    ClearSaved {
        delete: bool,
        last: i32,
    },
    DeleteDialog {
        revoke: bool,
    },
    Checklist {
        message: i32,
        change: ChecklistChange,
    },
    ChatAppearance {
        dark: bool,
        catalog: bool,
        suppress_custom: bool,
    },
    SetChatAppearance {
        dark: bool,
        selection: super::wallpapers::ChatSelection,
        suppress_custom: bool,
    },
    SetContentProtection {
        enabled: bool,
        request_msg_id: Option<i32>,
    },
    Leave,
}

#[derive(Clone, Debug)]
pub enum Reply {
    Blocked(bool),
    ProfileBlocked { blocked: bool, error: Option<String> },
    Jump(Option<i32>),
    Ttl(i32),
    FolderMembership { add: bool, updated: Box<super::filters::ChatFilter> },
    Exported(export::Done),
    Deleted(usize),
    HistoryCleared,
    DialogDeleted,
    ChecklistEdited(Box<crate::model::Message>),
    ChatAppearance(super::wallpapers::ChatAppearance, bool, bool),
    ContentProtection(super::wallpapers::ContentProtection, bool),
    Left,
}

#[derive(Clone, Debug)]
pub enum ChecklistChange {
    Complete { task: i32, done: bool },
    Append(String),
}

pub async fn run(client: &Client, peer: PeerRef, account: i64, generation: u64, request: Request) -> Result<Reply> {
    use tl::functions;
    match request {
        Request::ProfileBlock { block, report } => super::peer_info::block::change(client,peer,account,block,report).await,
        Request::Block {blocked,bot} => {
            let id = peer.id.bot_api_dialog_id().context("Пользователь недоступен")?;
            ensure!(id > 0 && id != account && !matches!(id, 489000 | 1271266957 | 777000),
                "Пользователь недоступен");
            super::peer_info::bot::set_blocked(client,peer,blocked,!blocked && bot).await?;
            Ok(Reply::Blocked(blocked))
        }
        Request::SetTtl(change) => {
            let id = peer.id.bot_api_dialog_id().context("Чат недоступен")?;
            ensure!(change.valid(account, generation, id), "Чат недоступен");
            let period = change.period;
            client.invoke(&functions::messages::SetHistoryTtl { peer: peer.into(), period }).await?;
            Ok(Reply::Ttl(period))
        }
        Request::FolderMembership { folder, add, dialog } => {
            let tl::enums::messages::DialogFilters::Filters(filters) = client
                .invoke(&functions::messages::GetDialogFilters {}).await?;
            let mut filter = filters.filters.into_iter().find(|filter| match filter {
                tl::enums::DialogFilter::Filter(item) => item.id == folder,
                tl::enums::DialogFilter::Chatlist(item) => item.id == folder,
                _ => false,
            }).context("Папка больше недоступна")?;
            update_filter_membership(&mut filter, account, peer, &dialog, add)?;
            ensure!(client.invoke(&functions::messages::UpdateDialogFilter { id: folder, filter: Some(filter.clone()) }).await?,
                "Telegram не подтвердил изменение папки");
            Ok(Reply::FolderMembership {
                add,
                updated: Box::new(super::filters::ChatFilter::from_tl(filter, account)),
            })
        }
        Request::Jump => {
            let mut history = client.iter_messages(peer).reverse(true).limit(1);
            Ok(Reply::Jump(
                history.next().await?.map(|message| message.id()),
            ))
        }
        Request::Checklist { message, change } => {
            match change {
                ChecklistChange::Complete { task, done } => {
                    client
                        .invoke(&functions::messages::ToggleTodoCompleted {
                            peer: peer.into(),
                            msg_id: message,
                            completed: if done { vec![task] } else { vec![] },
                            incompleted: if done { vec![] } else { vec![task] },
                        })
                        .await?;
                }
                ChecklistChange::Append(title) => {
                    let current = super::message_actions::get_by_id(client, peer, message)
                        .await?
                        .context("Список больше недоступен")?;
                    let converted = super::convert_message(&current);
                    let list = converted.checklist.context("Список больше недоступен")?;
                    let id = list
                        .items
                        .iter()
                        .map(|task| task.id)
                        .max()
                        .unwrap_or(0)
                        .saturating_add(1);
                    client
                        .invoke(&functions::messages::AppendTodoList {
                            peer: peer.into(),
                            msg_id: message,
                            list: vec![
                                tl::types::TodoItem {
                                    id,
                                    title: tl::types::TextWithEntities {
                                        text: title,
                                        entities: vec![],
                                    }
                                    .into(),
                                }
                                .into(),
                            ],
                        })
                        .await?;
                }
            }
            let updated = super::message_actions::get_by_id(client, peer, message)
                .await?
                .context("Список больше недоступен")?;
            Ok(Reply::ChecklistEdited(Box::new(super::convert_message(
                &updated,
            ))))
        }
        Request::ChatAppearance { dark, catalog, suppress_custom } => Ok(Reply::ChatAppearance(
            super::wallpapers::chat_appearance(client, peer, dark, catalog, suppress_custom).await?,
            catalog,
            false,
        )),
        Request::SetChatAppearance { dark, selection, suppress_custom } => {
            super::wallpapers::set_chat_appearance(client, peer, selection).await?;
            Ok(Reply::ChatAppearance(
                super::wallpapers::chat_appearance(client, peer, dark, true, suppress_custom).await?,
                true,
                true,
            ))
        }
        Request::SetContentProtection {
            enabled,
            request_msg_id,
        } => {
            ensure!(
                peer.id.kind() == PeerKind::User && peer.id.bot_api_dialog_id() != Some(account),
                "Управление копированием доступно в личных чатах с другими пользователями"
            );
            let result = client
                .invoke(&functions::messages::ToggleNoForwards {
                    peer: peer.into(),
                    enabled,
                    request_msg_id,
                })
                .await;
            if let Err(error) = result && !error.is("CHAT_NOT_MODIFIED") {
                return Err(error.into());
            }
            let tl::enums::UserFull::Full(user) = super::wallpapers::full_user(client, peer)
                .await?
                .full_user;
            Ok(Reply::ContentProtection((&user).into(), enabled))
        }
        Request::Export(job) => export::run(client, peer, account, generation, *job)
            .await.map(Reply::Exported),
        Request::ClearHistory { everyone, last } => {
            if matches!(peer.id.kind(), PeerKind::User | PeerKind::Chat) {
                delete_history(client, peer, true, everyone, 0).await?;
                return Ok(Reply::HistoryCleared);
            }
            let last = if last > 0 {
                last
            } else {
                client
                    .iter_messages(peer)
                    .limit(1)
                    .next()
                    .await?
                    .map_or(0, |message| message.id())
            };
            if last > 0 {
                client
                    .invoke(&functions::channels::DeleteHistory {
                        for_everyone: everyone,
                        channel: peer.into(),
                        max_id: last,
                    })
                    .await?;
            }
            Ok(Reply::HistoryCleared)
        }
        Request::ClearSaved { delete, last } => {
            ensure!(
                peer.id.bot_api_dialog_id() == Some(account),
                "Это действие доступно только для «Избранного»"
            );
            let max_id = if delete {
                0
            } else if last > 0 {
                last
            } else {
                client
                    .iter_messages(peer)
                    .limit(1)
                    .next()
                    .await?
                    .map_or(0, |message| message.id())
            };
            if delete || max_id > 0 {
                delete_history(client, peer, !delete, false, max_id).await?;
            }
            Ok(if delete {
                Reply::DialogDeleted
            } else {
                Reply::HistoryCleared
            })
        }
        Request::DeleteDialog { revoke } => {
            match peer.id.kind() {
                PeerKind::Chat => {
                    if let Err(error) = client.delete_dialog(peer).await
                        && !error.is("USER_NOT_PARTICIPANT")
                    {
                        return Err(error.into());
                    }
                }
                PeerKind::User => {}
                _ => anyhow::bail!("Используйте действие выхода из канала или супергруппы"),
            }
            delete_history(client, peer, false, revoke, 0).await?;
            Ok(Reply::DialogDeleted)
        }
        Request::Leave => {
            match peer.id.kind() {
                PeerKind::Channel => {
                    client
                        .invoke(&functions::channels::LeaveChannel {
                            channel: peer.into(),
                        })
                        .await?;
                }
                PeerKind::Chat => {
                    client
                        .invoke(&functions::messages::DeleteChatUser {
                            revoke_history: false,
                            chat_id: peer.id.bare_id_unchecked(),
                            user_id: tl::enums::InputUser::UserSelf,
                        })
                        .await?;
                }
                PeerKind::User => anyhow::bail!("Выйти можно только из группы или канала"),
            }
            Ok(Reply::Left)
        }
        Request::DeleteOwn => {
            ensure!(
                peer.id.kind() != PeerKind::User,
                "Действие доступно в группах"
            );
            let mut history = client.search_messages(peer).sent_by_self();
            let mut ids = Vec::with_capacity(100);
            let mut count = 0;
            while let Some(message) = history.next().await? {
                if message
                    .sender()
                    .is_some_and(|sender| sender.id().bot_api_dialog_id() == Some(account))
                {
                    ids.push(message.id());
                }
                if ids.len() == 100 {
                    client
                        .delete_messages(peer, &ids)
                        .await
                        .with_context(|| format!("До ошибки удалено сообщений: {count}"))?;
                    count += ids.len();
                    ids.clear();
                }
            }
            if !ids.is_empty() {
                client
                    .delete_messages(peer, &ids)
                    .await
                    .with_context(|| format!("До ошибки удалено сообщений: {count}"))?;
                count += ids.len();
            }
            Ok(Reply::Deleted(count))
        }
    }
}

pub(super) fn update_filter_membership(
    filter: &mut tl::enums::DialogFilter,
    account: i64,
    peer: PeerRef,
    dialog: &super::filters::FilterDialog,
    add: bool,
) -> Result<()> {
    use super::filters::{ChatFilter, FilterPeer};
    use tl::enums::DialogFilter;
    let id = peer.id.bot_api_dialog_id().context("Чат больше недоступен")?;
    ensure!(dialog.chat_id == id, "Данные чата изменились");
    let current = ChatFilter::from_tl(filter.clone(), account);
    ensure!(current.id != 0, "Эту папку нельзя изменить из меню чата");
    if current.contains(dialog) == add {
        return Ok(());
    }
    ensure!(add || current.can_remove(dialog), "В папке должен остаться хотя бы один чат или тип чатов");
    let matches = |item: &tl::enums::InputPeer| {
        FilterPeer::from_input(item.clone(), account).is_some_and(|item| item.chat_id == id)
    };
    // ChooseFilterBox::ChangedFilter first drops the opposite exception.
    // Only add an explicit include/exclude if the rules still need overriding.
    let automatic = current.matches_rules(dialog);
    let (include, pinned) = match filter {
        DialogFilter::Filter(folder) => {
            folder.exclude_peers.retain(|item| !matches(item));
            if !add && automatic {
                folder.exclude_peers.push(peer.into());
            }
            (&mut folder.include_peers, &mut folder.pinned_peers)
        }
        DialogFilter::Chatlist(folder) => (&mut folder.include_peers, &mut folder.pinned_peers),
        _ => anyhow::bail!("Эту папку нельзя изменить из меню чата"),
    };
    if add {
        if !automatic && !include.iter().chain(pinned.iter()).any(matches) {
            include.push(peer.into());
        }
    } else {
        include.retain(|item| !matches(item));
        pinned.retain(|item| !matches(item));
    }
    Ok(())
}

async fn delete_history(
    client: &Client,
    peer: PeerRef,
    just_clear: bool,
    revoke: bool,
    max_id: i32,
) -> Result<()> {
    loop {
        let tl::enums::messages::AffectedHistory::History(result) = client
            .invoke(&tl::functions::messages::DeleteHistory {
                just_clear,
                revoke,
                peer: peer.into(),
                max_id,
                min_date: None,
                max_date: None,
            })
            .await?;
        if result.offset == 0 {
            return Ok(());
        }
    }
}


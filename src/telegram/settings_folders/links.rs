use super::*;
use tl::{enums as e, functions::chatlists as api};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invite {
    pub title: String,
    pub url: String,
    pub ids: Vec<i64>,
}

impl From<e::ExportedChatlistInvite> for Invite {
    fn from(e::ExportedChatlistInvite::Invite(i): e::ExportedChatlistInvite) -> Self {
        Self {
            title: i.title,
            url: i.url,
            ids: i.peers.iter().map(crate::telegram::peer_id).collect(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Request {
    Recommended,
    AddRecommended(Recommendation),
    Reorder { before: Vec<i32>, after: Vec<i32> },
    ToggleTags(bool),
    Save(FolderEdit),
    Remove(ChatFilter, Vec<i64>),
    Suggestions(i32),
    Export(FolderEdit, Vec<i64>),
    List(i32),
    Edit(ChatFilter, Invite, Option<String>, Option<Vec<i64>>),
    Revoke(i32, Invite),
}
impl Request {
    pub fn ids(&self) -> Vec<i64> {
        match self {
            Self::Save(d) | Self::Export(d, _) => d.members.keys().copied().collect(),
            _ => Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Outcome {
    Recommended(Vec<Recommendation>),
    Tags(bool),
    Deleted { left: Vec<i64> },
    Suggestions(Vec<i64>),
    Saved,
    Exported(ChatFilter, Result<Invite, String>),
    Links(Vec<Invite>),
    Updated(Invite),
    Removed(String),
}

fn list(filter_id: i32) -> e::InputChatlist {
    tl::types::InputChatlistDialogFilter { filter_id }.into()
}

fn slug(url: &str) -> Result<String, String> {
    url.rsplit_once("/addlist/")
        .map(|(_, s)| s)
        .filter(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        })
        .map(str::to_owned)
        .ok_or_else(|| "Недействительная ссылка на папку.".into())
}

fn link_peers(folder: &ChatFilter, ids: &[i64]) -> Result<Vec<e::InputPeer>, String> {
    if ids.is_empty() {
        return Err("Выберите хотя бы один чат.".into());
    }
    if !folder.exclude_peers.is_empty()
        || matches!(&folder.kind,FilterKind::Rules(r) if *r!=Default::default())
    {
        return Err("Чтобы поделиться папкой, уберите типы чатов и исключения.".into());
    }
    let mut seen = std::collections::HashSet::new();
    ids.iter()
        .filter(|id| seen.insert(**id))
        .map(|&id| {
            folder
                .pinned_peers
                .iter()
                .chain(&folder.include_peers)
                .find(|p| p.chat_id == id && id < 0)
                .map(|p| p.input.clone())
                .ok_or_else(|| "Чат недоступен для приглашения.".into())
        })
        .collect()
}

enum Removal {
    Folder(tl::functions::messages::UpdateDialogFilter),
    WithChats(api::LeaveChatlist),
}

// Only the explicit selection can leave a channel. Re-fetching the filter
// prevents an old dialog from deleting a different folder that reused its id.
fn removal(account: i64, original: &ChatFilter, server: &[e::DialogFilter], ids: &[i64]) -> Result<Removal, String> {
    if original.id <= 0 || !server.iter().any(|raw| ChatFilter::from_tl(raw.clone(), account) == *original) {
        return Err("Папка изменилась на другом устройстве. Откройте редактор заново.".into());
    }
    if ids.is_empty() {
        return Ok(Removal::Folder(tl::functions::messages::UpdateDialogFilter {
            id: original.id, filter: None,
        }));
    }
    if !matches!(original.kind, FilterKind::Chatlist { .. }) {
        return Err("Это не общая папка.".into());
    }
    let peers = link_peers(original, ids)?;
    if peers.len() != ids.len() || !peers.iter().all(|p| matches!(p, e::InputPeer::Channel(_))) {
        return Err("Проверьте список выбранных чатов.".into());
    }
    Ok(Removal::WithChats(api::LeaveChatlist { chatlist: list(original.id), peers }))
}

pub async fn save(
    client: &Client,
    account: i64,
    peers: HashMap<i64, PeerRef>,
    request: Request,
) -> Result<Outcome, String> {
    use crate::telegram::rpc_error;

    let (edit, export) = match request {
        Request::Recommended => {
            let values = client.invoke(&tl::functions::messages::GetSuggestedDialogFilters {})
                .await.map_err(|e|rpc_error(&e))?;
            return Ok(Outcome::Recommended(arrangement::collect(values, account)));
        }
        Request::Reorder { before, after } => {
            let e::messages::DialogFilters::Filters(current) = client
                .invoke(&tl::functions::messages::GetDialogFilters {})
                .await.map_err(|e| rpc_error(&e))?;
            let change = arrangement::reorder(&current.filters, &before, after)?;
            if !client.invoke(&change).await.map_err(|e|rpc_error(&e))? {
                return Err("Telegram не подтвердил изменение порядка папок.".into());
            }
            return Ok(Outcome::Saved);
        }
        Request::AddRecommended(entry) => {
            let e::messages::DialogFilters::Filters(current) = client
                .invoke(&tl::functions::messages::GetDialogFilters {})
                .await.map_err(|e| rpc_error(&e))?;
            let add = entry.prepare(&current.filters, account)?;
            if !client.invoke(&add).await.map_err(|e|rpc_error(&e))? {
                return Err("Telegram не подтвердил добавление папки.".into());
            }
            return Ok(Outcome::Saved);
        }
        Request::ToggleTags(enabled) => {
            let changed = client.invoke(&tl::functions::messages::ToggleDialogFilterTags { enabled })
                .await.map_err(|e| rpc_error(&e))?;
            return if changed {
                Ok(Outcome::Tags(enabled))
            } else {
                Err("Не удалось изменить настройку тегов.".to_owned())
            };
        }
        Request::Suggestions(id) => {
            if id <= 0 {
                return Err("Папка не найдена.".into());
            }
            let suggestions = client.invoke(&api::GetLeaveChatlistSuggestions { chatlist: list(id) })
                .await.map_err(|e| rpc_error(&e))?;
            return Ok(Outcome::Suggestions(suggestions.into_iter().filter_map(|peer| {
                grammers_session::types::PeerId::from(peer).bot_api_dialog_id()
            }).collect()));
        }
        Request::Remove(folder, selected) => {
            let e::messages::DialogFilters::Filters(current) = client
                .invoke(&tl::functions::messages::GetDialogFilters {})
                .await.map_err(|e| rpc_error(&e))?;
            match removal(account, &folder, &current.filters, &selected)? {
                Removal::Folder(request) => {
                    if !client.invoke(&request).await.map_err(|e| rpc_error(&e))? {
                        return Err("Telegram не подтвердил удаление папки.".into());
                    }
                }
                Removal::WithChats(request) => {
                    client.invoke(&request).await.map_err(|e| rpc_error(&e))?;
                }
            }
            return Ok(Outcome::Deleted { left: selected });
        }
        Request::Save(edit) => (edit, None),
        Request::Export(edit, ids) => (edit, Some(ids)),
        Request::List(id) => {
            let e::chatlists::ExportedInvites::Invites(data) = client
                .invoke(&api::GetExportedInvites { chatlist: list(id) })
                .await
                .map_err(|e| rpc_error(&e))?;
            return Ok(Outcome::Links(
                data.invites.into_iter().map(Into::into).collect(),
            ));
        }
        Request::Edit(folder, old, title, selected) => {
            let peers = selected
                .as_deref()
                .map(|ids| link_peers(&folder, ids))
                .transpose()?;
            let invite = client
                .invoke(&api::EditExportedInvite {
                    chatlist: list(folder.id),
                    slug: slug(&old.url)?,
                    title,
                    peers,
                })
                .await
                .map_err(|e| rpc_error(&e))?;
            return Ok(Outcome::Updated(invite.into()));
        }
        Request::Revoke(id, invite) => {
            if client
                .invoke(&api::DeleteExportedInvite {
                    chatlist: list(id),
                    slug: slug(&invite.url)?,
                })
                .await
                .map_err(|e| rpc_error(&e))?
            {
                return Ok(Outcome::Removed(invite.url));
            }
            return Err("Telegram не подтвердил удаление ссылки.".into());
        }
    };
    let e::messages::DialogFilters::Filters(server) = client
        .invoke(&tl::functions::messages::GetDialogFilters {})
        .await
        .map_err(|e| rpc_error(&e))?;
    let request = prepare(account, &peers, &server.filters, edit, false)?;
    let folder = request
        .filter
        .clone()
        .map(|f| ChatFilter::from_tl(f, account));
    let export = folder
        .as_ref()
        .zip(export)
        .map(|(f, ids)| link_peers(f, &ids))
        .transpose()?;
    if !request
        .filter
        .as_ref()
        .is_some_and(|f| server.filters.contains(f))
        && !client.invoke(&request).await.map_err(|e| rpc_error(&e))?
    {
        return Err("Telegram не подтвердил изменение папки.".into());
    }
    let (Some(folder), Some(peers)) = (folder, export) else {
        return Ok(Outcome::Saved);
    };
    // Once UpdateDialogFilter succeeds, retry an export against the same folder id.
    match client
        .invoke(&api::ExportChatlistInvite {
            chatlist: list(folder.id),
            title: String::new(),
            peers,
        })
        .await
    {
        Ok(e::chatlists::ExportedChatlistInvite::Invite(data)) => Ok(Outcome::Exported(
            ChatFilter::from_tl(data.filter, account),
            Ok(data.invite.into()),
        )),
        Err(e) => Ok(Outcome::Exported(folder, Err(rpc_error(&e)))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cannot_publish_users_or_unrelated_chats() {
        let mut f = ChatFilter::default_filter();
        f.include_peers.push(
            FilterPeer::from_input(tl::types::InputPeerChat { chat_id: 80 }.into(), 1).unwrap(),
        );
        assert_eq!(link_peers(&f, &[-80, -80]).unwrap().len(), 1);
        assert!(link_peers(&f, &[-81]).is_err());
        assert!(link_peers(&f, &[1]).is_err());
        assert_eq!(slug("https://t.me/addlist/Ab_C-123").unwrap(), "Ab_C-123");
        assert!(slug("https://t.me/addlist/").is_err());
    }
}

#[test]
fn folder_removal_validates_the_snapshot_and_never_leaves_unselected_channels() {
    use tl::types as t;
    let channel = |id| e::InputPeer::Channel(t::InputPeerChannel { channel_id: id, access_hash: 85 });
    let raw: e::DialogFilter = t::DialogFilterChatlist {
        id: 5, has_my_invites: false, title_noanimate: false, color: None, emoticon: None,
        title: t::TextWithEntities { text: "Test".into(), entities: vec![] }.into(),
        pinned_peers: vec![channel(31)], include_peers: vec![channel(32)],
    }.into();
    let folder = ChatFilter::from_tl(raw.clone(), 8);
    let server = &[raw];
    let key = folder.include_peers[0].chat_id;
    assert!(matches!(removal(8, &folder, server, &[]), Ok(Removal::Folder(r)) if r.id==5 && r.filter.is_none()));
    assert!(matches!(removal(8, &folder, server, &[key]), Ok(Removal::WithChats(r)) if r.peers==vec![channel(32)]));
    assert!(removal(8, &folder, server, &[key,key]).is_err());
    assert!(removal(8, &folder, server, &[-51]).is_err());
    assert!(removal(8, &folder, &[], &[]).is_err());
    let mut changed = folder.clone();
    changed.color = Some(3);
    assert!(removal(8, &changed, server, &[]).is_err());
    assert!(removal(8, &ChatFilter::default_filter(), &[e::DialogFilter::Default], &[]).is_err());
}

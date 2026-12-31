//! Saved stories have an id cursor and a separate pinned prefix. A named
//! album has an offset cursor and an order chosen by administrators.
use super::{
    Batch, Client, Context, PeerKind, PeerRef, Result, Rights, Story, channel_rights,
    channel_tools, e, ensure, f, resolve,
};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Album {
    pub id: i32,
    pub title: String,
}

#[derive(Debug, Clone)]
pub struct Catalog {
    pub albums: Vec<Album>,
    pub username: Option<String>,
    pub can_add: bool,
}
#[derive(Debug, Clone)]
pub struct List {
    pub page: Batch,
    pub catalog: Option<Catalog>,
    pub album: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    Create(String),
    Rename(i32, String),
    Delete(i32),
    Items {
        id: i32,
        add: Vec<i32>,
        remove: Vec<i32>,
    },
    Reorder(Vec<i32>),
    Arrange {
        id: i32,
        order: Vec<i32>,
    },
}
#[derive(Debug, Clone)]
pub struct Saved {
    pub edit: Edit,
    pub album: Option<Album>,
}

pub fn valid_title(text: &str) -> bool {
    (1..=12).contains(&text.trim().encode_utf16().count())
}
fn unique(ids: &[i32]) -> bool {
    let mut seen = HashSet::new();
    ids.iter().all(|&id| id > 0 && seen.insert(id))
}
fn valid(edit: &Edit) -> bool {
    match edit {
        Edit::Create(text) => valid_title(text),
        Edit::Rename(id, text) => *id > 0 && valid_title(text),
        Edit::Delete(id) => *id > 0,
        Edit::Items { id, add, remove } => {
            *id > 0
                && !(add.is_empty() && remove.is_empty())
                && unique(add)
                && unique(remove)
                && !add.iter().any(|x| remove.contains(x))
        }
        Edit::Reorder(order) => !order.is_empty() && unique(order),
        Edit::Arrange { id, order } => *id > 0 && !order.is_empty() && unique(order),
    }
}
fn unpack(raw: e::StoryAlbum) -> Album {
    let e::StoryAlbum::Album(a) = raw;
    Album {
        id: a.album_id,
        title: a.title,
    }
}
async fn albums(client: &Client, peer: PeerRef) -> Result<Vec<Album>> {
    let list = client
        .invoke(&f::stories::GetAlbums {
            peer: peer.into(),
            hash: 0,
        })
        .await?;
    Ok(match list {
        e::stories::Albums::Albums(data) => data
            .albums
            .into_iter()
            .map(unpack)
            .filter(|a| a.id > 0)
            .collect(),
        e::stories::Albums::NotModified => vec![],
    })
}

fn next_offset(stories: &[e::StoryItem], album: i32, offset: i32, top: &[i32]) -> Option<i32> {
    if stories.is_empty() {
        return None;
    }
    if album > 0 {
        return offset.checked_add(i32::try_from(stories.len()).ok()?);
    }
    // A pinned id may predate the entire rest of a page.
    stories
        .iter()
        .rev()
        .map(e::StoryItem::id)
        .find(|id| *id > 0 && !top.contains(id) && (offset == 0 || *id < offset))
        .or_else(|| {
            (offset == 0)
                .then(|| stories.last().map(e::StoryItem::id))
                .flatten()
                .filter(|id| *id > 0)
        })
}

pub(in crate::telegram::channel_settings) async fn read(
    client: &Client,
    peer: PeerRef,
    album: i32,
    offset: i32,
) -> Result<List> {
    ensure!(album >= 0 && offset >= 0, "Недоступный альбом");
    let limit = if offset == 0 { 30 } else { 100 };
    let page = async {
        if album == 0 {
            client
                .invoke(&f::stories::GetPinnedStories {
                    peer: peer.into(),
                    offset_id: offset,
                    limit,
                })
                .await
        } else {
            client
                .invoke(&f::stories::GetAlbumStories {
                    peer: peer.into(),
                    album_id: album,
                    offset,
                    limit,
                })
                .await
        }
    };
    let catalog = async {
        if offset == 0 {
            albums(client, peer).await.map(Some)
        } else {
            Ok(None)
        }
    };
    let (page, catalog) = tokio::join!(page, catalog);
    let e::stories::Stories::Stories(data) = page?;
    let info = data.chats.iter().find_map(|p| match p {
        e::Chat::Channel(c) if !c.min && Some(c.id) == peer.id.bare_id() => {
            Some((Rights::for_channel(c), c.username.clone()))
        }
        _ => None,
    });
    let (rights, username) = if peer.id.kind() == PeerKind::Channel {
        if let Some(info) = info {
            info
        } else {
            let raw = resolve::peer(client, peer).await?;
            let channel = channel_tools::raw_channel(&raw).context("Канал недоступен")?;
            (Rights::for_channel(channel), channel.username.clone())
        }
    } else {
        let name = data.users.iter().find_map(|u| match u {
            e::User::User(u)
                if Some(u.id) == peer.id.bare_id() || (super::is_me(peer) && u.is_self) =>
            {
                u.username.clone()
            }
            _ => None,
        });
        (Rights::for_user(peer), name)
    };
    let catalog = if let Some(albums) = catalog? {
        let can_add = if !rights.edit {
            false
        } else if data.count > 0 {
            true
        } else {
            let archive = client
                .invoke(&f::stories::GetStoriesArchive {
                    peer: peer.into(),
                    offset_id: 0,
                    limit: 1,
                })
                .await;
            matches!(archive,Ok(e::stories::Stories::Stories(s)) if s.count>0)
        };
        Some(Catalog {
            albums,
            username,
            can_add,
        })
    } else {
        None
    };
    let top = if album == 0 {
        Some(data.pinned_to_top.unwrap_or_default())
    } else if offset == 0 && rights.edit {
        super::pins(client, peer).await.ok()
    } else {
        None
    };
    let next = next_offset(
        &data.stories,
        album,
        offset,
        top.as_deref().unwrap_or_default(),
    );
    let rows = data
        .stories
        .into_iter()
        .filter_map(|item| Story::from_raw(item, peer))
        .collect();
    Ok(List {
        page: Batch {
            rows,
            top,
            next,
            rights,
        },
        catalog,
        album,
    })
}

fn fields(
    edit: &Edit,
) -> (
    Option<String>,
    Option<Vec<i32>>,
    Option<Vec<i32>>,
    Option<Vec<i32>>,
) {
    match edit {
        Edit::Rename(_, title) => (Some(title.trim().to_owned()), None, None, None),
        Edit::Items { add, remove, .. } => (
            None,
            (!add.is_empty()).then(|| add.clone()),
            (!remove.is_empty()).then(|| remove.clone()),
            None,
        ),
        Edit::Arrange { order, .. } => (None, None, None, Some(order.clone())),
        _ => unreachable!("only updates have flags"),
    }
}

// Use the current server list for album identity and order checks. An old
// open menu must never drop a concurrently created album during reordering.
fn matches_catalog(edit: &Edit, known: &[Album]) -> bool {
    match edit {
        Edit::Create(_) => true,
        Edit::Reorder(ids) => {
            known.len() == ids.len() && known.iter().all(|row| ids.contains(&row.id))
        }
        Edit::Delete(id)
        | Edit::Rename(id, _)
        | Edit::Items { id, .. }
        | Edit::Arrange { id, .. } => known.iter().any(|row| row.id == *id),
    }
}
pub(in crate::telegram::channel_settings) async fn save(
    client: &Client,
    peer: PeerRef,
    edit: Edit,
) -> Result<Saved> {
    ensure!(valid(&edit), "Проверьте название и выбранные истории");
    let rights = channel_rights(client, peer).await?;
    ensure!(rights.edit, "Нет прав на изменение альбома");
    if !matches!(edit, Edit::Create(_)) {
        ensure!(
            matches_catalog(&edit, &albums(client, peer).await?),
            "Список альбомов изменился. Обновите страницу."
        );
    }
    let album = match &edit {
        Edit::Create(text) => Some(unpack(
            client
                .invoke(&f::stories::CreateAlbum {
                    peer: peer.into(),
                    title: text.trim().to_owned(),
                    stories: vec![],
                })
                .await?,
        )),
        Edit::Delete(id) => {
            ensure!(
                client
                    .invoke(&f::stories::DeleteAlbum {
                        peer: peer.into(),
                        album_id: *id
                    })
                    .await?,
                "Сервер не подтвердил удаление альбома"
            );
            None
        }
        Edit::Reorder(ids) => {
            ensure!(
                client
                    .invoke(&f::stories::ReorderAlbums {
                        peer: peer.into(),
                        order: ids.clone()
                    })
                    .await?,
                "Сервер не подтвердил порядок альбомов"
            );
            None
        }
        Edit::Rename(id, _) | Edit::Items { id, .. } | Edit::Arrange { id, .. } => {
            let (title, add_stories, delete_stories, order) = fields(&edit);
            let album = unpack(
                client
                    .invoke(&f::stories::UpdateAlbum {
                        peer: peer.into(),
                        album_id: *id,
                        title,
                        add_stories,
                        delete_stories,
                        order,
                    })
                    .await?,
            );
            ensure!(album.id == *id, "Получен другой альбом");
            Some(album)
        }
    };
    Ok(Saved { edit, album })
}

#[cfg(test)]
mod tests;

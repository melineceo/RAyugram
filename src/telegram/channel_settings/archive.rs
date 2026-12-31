//! Channel story archives. The gallery and profile share a story, but saving it
//! to the profile and pinning it to the top are two different Telegram actions.
//! See data/data_stories.cpp, info/stories/info_stories_provider.cpp.
use super::{Client, Context, PeerKind, PeerRef, Result, e, ensure, f, t};
use crate::telegram::{channel_tools, resolve};
use std::{collections::HashSet, sync::Arc};

pub mod albums;
#[cfg(test)]
mod tests;

#[derive(Debug, Clone)]
pub struct Story {
    pub id: i32,
    pub date: i32,
    pub duration: Option<i32>,
    pub albums: Vec<i32>,
    pub profile: bool,
    pub own: bool,
    pub forward: Option<(PeerRef, i32)>,
    pub media: Arc<e::MessageMedia>,
}

impl Story {
    pub fn share(&self, now: i64) -> Option<t::InputMediaStory> {
        let (peer, expires) = self.forward?;
        (self.id > 0 && (self.profile || i64::from(expires) > now)).then(|| t::InputMediaStory {
            peer: peer.into(),
            id: self.id,
        })
    }
    fn from_raw(item: e::StoryItem, peer: PeerRef) -> Option<Self> {
        let e::StoryItem::Item(story) = item else {
            return None;
        };
        if story.id <= 0 {
            return None;
        }
        let duration = match &story.media {
            e::MessageMedia::Document(media) => match &media.document {
                Some(e::Document::Document(doc)) => {
                    doc.attributes.iter().find_map(|attr| match attr {
                        e::DocumentAttribute::Video(video) => Some(video.duration.max(0.) as i32),
                        _ => None,
                    })
                }
                _ => None,
            },
            _ => None,
        };
        Some(Self {
            id: story.id,
            date: story.date,
            duration,
            profile: story.pinned,
            own: story.out,
            forward: (story.public && !story.noforwards).then_some((peer, story.expire_date)),
            albums: story.albums.unwrap_or_default(),
            media: Arc::new(story.media),
        })
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Rights {
    pub edit: bool,
    pub delete: bool,
    pub post: bool,
}

fn is_me(peer: PeerRef) -> bool {
    peer.id == grammers_session::types::PeerId::self_user()
}

impl Rights {
    fn for_user(peer: PeerRef) -> Self {
        let me = is_me(peer);
        Self {
            edit: me,
            delete: me,
            post: me,
        }
    }
    pub(in crate::telegram) fn for_channel(channel: &t::Channel) -> Self {
        if channel.left || channel.monoforum {
            return Self::default();
        }
        let admin = channel
            .admin_rights
            .as_ref()
            .map(|e::ChatAdminRights::Rights(r)| r);
        Self {
            edit: channel.creator || admin.is_some_and(|a| a.edit_stories),
            delete: channel.creator || admin.is_some_and(|a| a.delete_stories),
            post: channel.creator || admin.is_some_and(|a| a.post_stories),
        }
    }

    pub fn can_delete(self, story: &Story) -> bool {
        self.delete || (story.own && self.post)
    }
}

#[derive(Debug, Clone)]
pub struct Batch {
    pub rows: Vec<Story>,
    pub next: Option<i32>,
    pub top: Option<Vec<i32>>,
    pub rights: Rights,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Profile(bool),
    Top(bool),
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub ids: Vec<i32>,
    pub action: Action,
}

#[derive(Debug, Clone)]
pub struct Changed {
    pub update: Update,
    pub top: Option<Vec<i32>>,
}

async fn channel_rights(client: &Client, peer: PeerRef) -> Result<Rights> {
    let rights = current_rights(client, peer).await?;
    ensure!(rights.edit, "Нет прав на управление историями");
    Ok(rights)
}
async fn current_rights(client: &Client, peer: PeerRef) -> Result<Rights> {
    if is_me(peer) {
        return Ok(Rights::for_user(peer));
    }
    ensure!(
        peer.id.kind() == PeerKind::Channel,
        "Архив историй недоступен"
    );
    let raw = resolve::peer(client, peer).await?;
    Ok(Rights::for_channel(
        channel_tools::raw_channel(&raw).context("Канал недоступен")?,
    ))
}

async fn pins(client: &Client, peer: PeerRef) -> Result<Vec<i32>> {
    let e::stories::Stories::Stories(loaded) = client
        .invoke(&f::stories::GetPinnedStories {
            peer: peer.into(),
            offset_id: 0,
            limit: 1,
        })
        .await?;
    Ok(loaded.pinned_to_top.unwrap_or_default())
}

fn batch(
    peer: PeerRef,
    page: t::stories::Stories,
    before: i32,
    rights: Rights,
    top: Option<Vec<i32>>,
) -> Batch {
    // The cursor follows the wire slice (including skipped and deleted items).
    // Telegram can return a short non-final page, or overlap the previous one.
    let next = page
        .stories
        .iter()
        .map(e::StoryItem::id)
        .filter(|&id| id > 0 && (before == 0 || id < before))
        .min();
    let rows = page
        .stories
        .into_iter()
        .filter_map(|item| Story::from_raw(item, peer))
        .filter(|story| before == 0 || story.id < before)
        .collect();
    Batch {
        rows,
        next,
        top,
        rights,
    }
}

pub(super) async fn load(client: &Client, peer: PeerRef, before: i32) -> Result<Batch> {
    ensure!(
        (is_me(peer) || peer.id.kind() == PeerKind::Channel) && before >= 0,
        "Архив историй недоступен"
    );
    let request = f::stories::GetStoriesArchive {
        peer: peer.into(),
        offset_id: before,
        limit: if before == 0 { 30 } else { 100 },
    };
    let (page, top) = tokio::join!(client.invoke(&request), async {
        if before == 0 {
            pins(client, peer).await.ok()
        } else {
            None
        }
    });
    let e::stories::Stories::Stories(page) = page?;
    let included = page.chats.iter().find_map(|chat| match chat {
        e::Chat::Channel(raw)
            if !raw.min
                && Some(raw.id) == peer.id.bare_id()
                && peer.id.kind() == PeerKind::Channel =>
        {
            Some(Rights::for_channel(raw))
        }
        _ => None,
    });
    let rights = match included {
        Some(r) if r.edit => r,
        _ => channel_rights(client, peer).await?,
    };
    Ok(batch(peer, page, before, rights, top))
}

fn valid_ids(ids: &[i32]) -> bool {
    let mut seen = HashSet::new();
    (1..=100).contains(&ids.len()) && ids.iter().all(|&id| id > 0 && seen.insert(id))
}

fn plan_pins(current: &[i32], ids: &[i32], pin: bool, limit: usize) -> Result<Vec<i32>> {
    ensure!(valid_ids(ids), "Истории недоступны");
    let mut list = Vec::new();
    if pin {
        list.extend(ids.iter().copied().filter(|id| !current.contains(id)));
        list.sort_unstable_by(|a, b| b.cmp(a));
    }
    list.extend(
        current
            .iter()
            .copied()
            .filter(|id| pin || !ids.contains(id)),
    );
    ensure!(
        !pin || list.len() <= limit,
        "Максимальное число закреплённых историй — {limit}"
    );
    Ok(list)
}

fn validate(rights: Rights, update: &Update, stories: &[Story]) -> Result<()> {
    ensure!(
        (rights.edit || update.action == Action::Delete) && valid_ids(&update.ids),
        "Нет прав на управление историями"
    );
    for id in &update.ids {
        let row = stories
            .iter()
            .find(|story| story.id == *id)
            .context("История удалена или больше недоступна")?;
        match update.action {
            Action::Delete => ensure!(rights.can_delete(row), "Нет прав на удаление истории"),
            Action::Top(_) => ensure!(row.profile, "Истории нет в профиле канала"),
            Action::Profile(_) => {}
        }
    }
    Ok(())
}

fn confirmed(ids: &[i32], accepted: &[i32]) -> bool {
    ids.iter().all(|id| accepted.contains(id))
}

pub(super) async fn update(client: &Client, peer: PeerRef, update: Update) -> Result<Changed> {
    ensure!(valid_ids(&update.ids), "Истории недоступны");
    // The archive may have been left open while the user's rights, the
    // published stories or the set pinned by another administrator changed.
    let rights = current_rights(client, peer).await?;
    let e::stories::Stories::Stories(loaded) = client
        .invoke(&f::stories::GetStoriesById {
            peer: peer.into(),
            id: update.ids.clone(),
        })
        .await?;
    let stories: Vec<_> = loaded
        .stories
        .into_iter()
        .filter_map(|item| Story::from_raw(item, peer))
        .collect();
    validate(rights, &update, &stories)?;
    let ids = &update.ids;
    let mut top = None;
    match update.action {
        Action::Profile(pinned) => {
            // Mixed selection adds only the missing stories.
            let change: Vec<_> = ids
                .iter()
                .copied()
                .filter(|&id| {
                    stories
                        .iter()
                        .any(|story| story.id == id && story.profile != pinned)
                })
                .collect();
            if !change.is_empty() {
                let result = client
                    .invoke(&f::stories::TogglePinned {
                        peer: peer.into(),
                        id: change.clone(),
                        pinned,
                    })
                    .await?;
                ensure!(
                    confirmed(&change, &result),
                    "Список историй изменился. Обновите архив."
                );
            }
        }
        Action::Delete => {
            let result = client
                .invoke(&f::stories::DeleteStories {
                    peer: peer.into(),
                    id: ids.clone(),
                })
                .await?;
            ensure!(
                confirmed(ids, &result),
                "Список историй изменился. Обновите архив."
            );
        }
        Action::Top(pin) => {
            let (current, config) = tokio::join!(pins(client, peer), super::config_numbers(client));
            let current = current?;
            let limit = config
                .get("stories_pinned_to_top_count_max")
                .copied()
                .unwrap_or(3)
                .max(0) as usize;
            let id = plan_pins(&current, ids, pin, limit)?;
            if id != current {
                ensure!(
                    client
                        .invoke(&f::stories::TogglePinnedToTop {
                            peer: peer.into(),
                            id: id.clone()
                        })
                        .await?,
                    "Сервер не подтвердил изменение закреплённых историй"
                );
            }
            top = Some(id);
        }
    }
    Ok(Changed { update, top })
}

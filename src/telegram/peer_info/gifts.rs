//! PeerGifts::InnerWidget, RecentSharedMediaGifts, FillSavedStarGiftMenu.
//! A saved gift's message id belongs to its owner. The public collectible
//! slug is a link, never an authority to edit another person's collection.
use super::{Client, Peer, PeerRef, User, e, t};
use crate::telegram::{channel_settings, peer_id, stickers::Item};
use anyhow::{Result, ensure};
use grammers_session::types::{PeerId, PeerKind};
use grammers_tl_types::functions::payments as api;
use std::sync::Arc;
pub mod market;

/// A public collectible may be opened without visiting the owner's profile.
/// Keep only the owner Telegram attached to this exact slug, not all peers
/// returned for the other attributes of the gift.
#[derive(Clone, Debug)]
pub struct Collectible {
    pub item: t::StarGiftUnique,
    pub owner: Option<Peer>,
    pub status_saved: Option<Box<Gift>>,
}

pub(super) async fn collectible(
    client: &Client,
    peer: PeerRef,
    slug: String,
    status_owner: Option<i64>,
) -> Result<super::Page> {
    let e::payments::UniqueStarGift::Gift(data) = client
        .invoke(&api::GetUniqueStarGift { slug: slug.clone() })
        .await?;
    let e::StarGift::Unique(item) = data.gift else {
        anyhow::bail!("Подарок не найден");
    };
    ensure!(item.slug.eq_ignore_ascii_case(&slug), "Подарок не найден");
    let owner = item.owner_id.as_ref().map(peer_id).and_then(|id| {
        data.users
            .into_iter()
            .map(|raw| Peer::User(User::from_raw(client, raw)))
            .chain(
                data.chats
                    .into_iter()
                    .map(|raw| Peer::from_raw(client, raw)),
            )
            .find(|peer| peer.id().bot_api_dialog_id() == Some(id))
    });
    // A status shown on my profile has no saved message id. Obtain the
    // actual saved record before offering the same price editor as the shelf.
    let status_saved = if peer.id == PeerId::self_user()
        && let Some(me) = status_owner.filter(|id| *id > 0)
        && item.owner_id.as_ref().map(peer_id) == Some(me)
        && !item.burned
    {
        saved_for_status(client, peer, &item, me)
            .await
            .map(Box::new)
    } else {
        None
    };
    Ok(super::Page::Gift(Box::new(Collectible {
        item,
        owner,
        status_saved,
    })))
}

async fn saved_for_status(
    client: &Client,
    peer: PeerRef,
    item: &t::StarGiftUnique,
    me: i64,
) -> Option<Gift> {
    let e::payments::SavedStarGifts::Gifts(data) = client
        .invoke(&api::GetSavedStarGift {
            stargift: vec![
                t::InputSavedStarGiftSlug {
                    slug: item.slug.clone(),
                }
                .into(),
            ],
        })
        .await
        .ok()?;
    if data.gifts.len() != 1 {
        return None;
    }
    let e::SavedStarGift::Gift(raw) = data.gifts.into_iter().next()?;
    let saved = Gift::parse(peer, raw)?;
    let owned = market::Owned::get(&saved, me)?;
    (owned.unique == item.id && owned.slug == item.slug && saved.unique()?.gift_id == item.gift_id)
        .then_some(saved)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub value: bool,
    pub skip: [bool; 6],
    pub collection: i32,
}
impl Filter {
    pub fn toggle(&mut self, i: usize) {
        if i >= self.skip.len() {
            return;
        }
        let s = &mut self.skip;
        s[i] = !s[i];
        if i == 0 && s[0] && s[1] && s[3] {
            s[1] = false;
        } else if i < 4 && s[..4].iter().all(|v| *v) {
            s[0] = false;
        }
        if i >= 4 && s[4] && s[5] {
            s[9 - i] = false;
        }
    }
    fn request(self, peer: PeerRef, offset: String, preview: bool) -> api::GetSavedStarGifts {
        api::GetSavedStarGifts {
            exclude_unlimited: self.skip[0],
            exclude_unupgradable: self.skip[1],
            exclude_upgradable: self.skip[2],
            exclude_unique: self.skip[3],
            exclude_saved: self.skip[4],
            exclude_unsaved: self.skip[5],
            sort_by_value: self.value,
            peer_color_available: false,
            exclude_hosted: false,
            peer: peer.into(),
            collection_id: (self.collection > 0).then_some(self.collection),
            offset,
            limit: if preview { 6 } else { 50 },
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Id {
    User(i32),
    Channel(i64),
}
impl Id {
    fn input(self, peer: PeerRef) -> Result<e::InputSavedStarGift> {
        Ok(match self {
            Self::User(msg_id) if msg_id > 0 && peer.id == PeerId::self_user() => {
                t::InputSavedStarGiftUser { msg_id }.into()
            }
            Self::Channel(saved_id) if saved_id != 0 && peer.id.kind() == PeerKind::Channel => {
                t::InputSavedStarGiftChat {
                    peer: peer.into(),
                    saved_id,
                }
                .into()
            }
            _ => anyhow::bail!("Подарок недоступен"),
        })
    }
}
#[derive(Clone, Debug)]
pub struct Gift {
    pub raw: Arc<t::SavedStarGift>,
    pub id: Option<Id>,
    pub model: Item,
    pub pattern: Option<Item>,
    pub colors: Option<[i32; 3]>,
    pub sender: Option<i64>,
}
impl Gift {
    fn parse(peer: PeerRef, raw: t::SavedStarGift) -> Option<Self> {
        let mut pattern = None;
        let mut colors = None;
        let model = match &raw.gift {
            e::StarGift::Gift(g) => Item::from_raw(g.sticker.clone())?,
            e::StarGift::Unique(g) => {
                let mut model = None;
                for a in &g.attributes {
                    match a {
                        e::StarGiftAttribute::Model(m) => {
                            model = Item::from_raw(m.document.clone())
                        }
                        e::StarGiftAttribute::Pattern(p) => {
                            pattern = Item::from_raw(p.document.clone())
                        }
                        e::StarGiftAttribute::Backdrop(b) => {
                            colors = Some([b.center_color, b.edge_color, b.pattern_color])
                        }
                        _ => {}
                    }
                }
                model?
            }
        };
        let id = if raw.refunded {
            None
        } else if peer.id == PeerId::self_user() {
            raw.msg_id.filter(|v| *v > 0).map(Id::User)
        } else if peer.id.kind() == PeerKind::Channel {
            raw.saved_id.filter(|v| *v != 0).map(Id::Channel)
        } else {
            None
        };
        let sender = raw
            .from_id
            .as_ref()
            .filter(|_| !raw.name_hidden || peer.id == PeerId::self_user())
            .map(peer_id)
            .filter(|n| *n != 0);
        Some(Self {
            raw: Arc::new(raw),
            id,
            model,
            pattern,
            colors,
            sender,
        })
    }
    /// Profile tiles never identify an anonymous sender, even for the owner.
    /// A collectible only carries an avatar when the sender left a message.
    pub fn tile_sender(&self) -> Option<i64> {
        let id = self.sender.filter(|_| !self.raw.name_hidden)?;
        if self.unique().is_some()
            && ((id > 0 && id % 1000 == 0)
                || !matches!(self.raw.message.as_ref(),
                Some(e::TextWithEntities::Entities(note)) if !note.text.is_empty()))
        {
            return None;
        }
        Some(id)
    }

    pub fn saved_by_self(&self, account_id: i64) -> bool {
        self.id.is_some_and(|id| matches!(id, Id::User(_))) && self.sender == Some(account_id)
    }

    pub fn unique(&self) -> Option<&t::StarGiftUnique> {
        if let e::StarGift::Unique(g) = &self.raw.gift {
            Some(g)
        } else {
            None
        }
    }
    pub fn in_collection(&self, id: i32) -> bool {
        self.raw
            .collection_id
            .as_ref()
            .is_some_and(|ids| ids.contains(&id))
    }
}
#[derive(Clone, Debug)]
pub struct Collection {
    pub id: i32,
    pub title: String,
    pub icon: Option<Item>,
}
#[derive(Clone, Debug, Default)]
pub struct Batch {
    pub preview: bool,
    pub peers: Vec<Peer>,
    pub gifts: Vec<Gift>,
    pub collections: Option<Vec<Collection>>,
    pub total: i32,
    pub convert_period: Option<i32>,
    pub next: Option<String>,
}
pub enum Query {
    Preview,
    List(Filter, String),
    Edit(Edit),
    Options(i64, market::Fetch),
}
#[derive(Clone, Debug)]
pub enum Edit {
    Manage(Box<market::Change>),
    Show(Id, bool),
    Convert { id: Id, date: i32, stars: i64 },
    Pin(Id, bool),
    Create(String, Vec<Id>),
    Rename(i32, String),
    Delete(i32),
    Update(i32, Vec<Id>, Vec<Id>),
}
async fn collections(client: &Client, peer: PeerRef) -> Result<Vec<Collection>> {
    let data = client
        .invoke(&api::GetStarGiftCollections {
            peer: peer.into(),
            hash: 0,
        })
        .await?;
    let e::payments::StarGiftCollections::Collections(data) = data else {
        return Ok(Vec::new());
    };
    Ok(data
        .collections
        .into_iter()
        .map(|v| {
            let e::StarGiftCollection::Collection(c) = v;
            Collection {
                id: c.collection_id,
                title: c.title,
                icon: c.icon.and_then(Item::from_raw),
            }
        })
        .collect())
}
pub(super) async fn load(client: &Client, peer: PeerRef, query: Query) -> Result<super::Page> {
    let (filter, offset, preview) = match query {
        Query::Preview => (Filter::default(), String::new(), true),
        Query::List(filter, offset) => (filter, offset, false),
        Query::Options(id, what) => return market::options(client, peer, id, what).await,
        Query::Edit(change) => {
            edit(client, peer, change).await?;
            return Ok(super::Page::GiftsUpdated);
        }
    };
    let req = filter.request(peer, offset.clone(), preview);
    let (response, catalog, convert_period) = tokio::join!(
        client.invoke(&req),
        async {
            if preview || !offset.is_empty() {
                None
            } else {
                collections(client, peer).await.ok()
            }
        },
        async {
            if preview
                || !offset.is_empty()
                || (peer.id != PeerId::self_user() && peer.id.kind() != PeerKind::Channel)
            {
                None
            } else {
                Some(convert_limit(client).await)
            }
        }
    );
    let e::payments::SavedStarGifts::Gifts(page) = response?;
    let gifts = page
        .gifts
        .into_iter()
        .filter_map(|e::SavedStarGift::Gift(g)| Gift::parse(peer, g))
        .collect();
    let peers = page
        .users
        .into_iter()
        .map(|raw| Peer::User(User::from_raw(client, raw)))
        .chain(
            page.chats
                .into_iter()
                .map(|raw| Peer::from_raw(client, raw)),
        )
        .collect();
    let next = page.next_offset.filter(|s| !s.is_empty() && *s != offset);
    Ok(super::Page::Gifts(Box::new(Batch {
        preview,
        peers,
        gifts,
        collections: catalog,
        total: page.count.max(0),
        convert_period,
        next,
    })))
}

fn valid_title(value: &str) -> bool {
    !value.trim().is_empty() && value.chars().count() <= 32
}
fn ids(peer: PeerRef, list: &[Id]) -> Result<Vec<e::InputSavedStarGift>> {
    let mut seen = std::collections::HashSet::new();
    ensure!(
        list.iter().all(|id| seen.insert(*id)),
        "Подарок выбран дважды"
    );
    list.iter().map(|id| id.input(peer)).collect()
}
fn pins(mut list: Vec<Id>, id: Id, pin: bool, limit: usize) -> Result<Vec<Id>> {
    list.retain(|v| *v != id);
    if pin {
        ensure!(
            list.len() < limit,
            "Можно закрепить не более {limit} подарков"
        );
        list.insert(0, id);
    }
    Ok(list)
}
async fn convert_limit(client: &Client) -> i32 {
    channel_settings::config_numbers(client)
        .await
        .get("stargifts_convert_period_max")
        .copied()
        .unwrap_or(90 * 86400)
        .max(0)
}
pub fn convertible(g: &t::SavedStarGift, now: i64, period: i32) -> Option<i64> {
    if g.refunded
        || g.from_id.is_none()
        || now < i64::from(g.date)
        || now >= i64::from(g.date) + i64::from(period)
        || !matches!(g.gift, e::StarGift::Gift(_))
    {
        return None;
    }
    g.convert_stars.filter(|n| *n > 0)
}
async fn edit(client: &Client, peer: PeerRef, change: Edit) -> Result<()> {
    ensure!(
        peer.id == PeerId::self_user() || peer.id.kind() == PeerKind::Channel,
        "Нет прав на изменение подарков"
    );
    if peer.id.kind() == PeerKind::Channel {
        let channel = crate::telegram::resolve::peer(client, peer).await?;
        let raw = crate::telegram::channel_tools::raw_channel(&channel)
            .ok_or_else(|| anyhow::anyhow!("Канал недоступен"))?;
        ensure!(can_manage(raw), "Нет прав на изменение подарков");
        if matches!(change, Edit::Convert { .. }) {
            ensure!(raw.creator, "Недостаточно прав для обмена подарка");
        }
    }
    match change {
        Edit::Manage(change) => return market::commit(client, peer, *change).await,
        Edit::Convert { id, date, stars } => {
            // A gift may have changed after its confirmation box was opened.
            // Never convert another gift or accept a different amount.
            let input = id.input(peer)?;
            let req = api::GetSavedStarGift {
                stargift: vec![input.clone()],
            };
            let (page, period) = tokio::join!(client.invoke(&req), convert_limit(client));
            let e::payments::SavedStarGifts::Gifts(page) = page?;
            let mut rows = page.gifts.into_iter();
            let row = rows
                .next()
                .and_then(|e::SavedStarGift::Gift(g)| Gift::parse(peer, g));
            ensure!(
                rows.next().is_none()
                    && row.as_ref().is_some_and(|g| g.id == Some(id)
                        && g.raw.date == date
                        && convertible(&g.raw, crate::telegram::clock::server_time(), period)
                            == Some(stars)),
                "Условия обмена подарка изменились"
            );
            let ok = client
                .invoke(&api::ConvertStarGift { stargift: input })
                .await?;
            ensure!(ok, "Не удалось обменять подарок");
        }
        Edit::Show(id, show) => {
            let ok = client
                .invoke(&api::SaveStarGift {
                    unsave: !show,
                    stargift: id.input(peer)?,
                })
                .await?;
            ensure!(ok, "Не удалось изменить видимость подарка");
        }
        Edit::Pin(id, pin) => {
            // Never replace an owner's pin vector with a filtered collection.
            let req = Filter::default().request(peer, String::new(), false);
            let (page, limits) = tokio::join!(
                client.invoke(&req),
                channel_settings::config_numbers(client)
            );
            let e::payments::SavedStarGifts::Gifts(data) = page?;
            let limit = limits
                .get("stargifts_pinned_to_top_limit")
                .copied()
                .unwrap_or(6)
                .max(0) as usize;
            let mut pinned = vec![];
            for e::SavedStarGift::Gift(g) in data.gifts {
                if g.pinned_to_top {
                    pinned.push(Gift::parse(peer, g).and_then(|v| v.id).ok_or_else(|| {
                        anyhow::anyhow!("Не удалось загрузить закреплённые подарки")
                    })?);
                }
            }
            let list = pins(pinned, id, pin, limit)?;
            let ok = client
                .invoke(&api::ToggleStarGiftsPinnedToTop {
                    peer: peer.into(),
                    stargift: ids(peer, &list)?,
                })
                .await?;
            ensure!(ok, "Не удалось обновить закреплённые подарки");
        }
        Edit::Delete(collection_id) if collection_id > 0 => {
            let ok = client
                .invoke(&api::DeleteStarGiftCollection {
                    peer: peer.into(),
                    collection_id,
                })
                .await?;
            ensure!(ok, "Не удалось удалить коллекцию");
        }
        Edit::Create(name, list) if valid_title(&name) => {
            client
                .invoke(&api::CreateStarGiftCollection {
                    peer: peer.into(),
                    title: name.trim().into(),
                    stargift: ids(peer, &list)?,
                })
                .await?;
        }
        other => {
            let (collection_id, title, add, remove) = match other {
                Edit::Rename(id, s) if valid_title(&s) => {
                    (id, Some(s.trim().to_owned()), vec![], vec![])
                }
                Edit::Update(id, a, r) if !a.is_empty() || !r.is_empty() => (id, None, a, r),
                _ => anyhow::bail!("Коллекция недоступна"),
            };
            ensure!(
                collection_id > 0 && !add.iter().any(|n| remove.contains(n)),
                "Недопустимое изменение коллекции"
            );
            client
                .invoke(&api::UpdateStarGiftCollection {
                    peer: peer.into(),
                    collection_id,
                    title,
                    order: None,
                    add_stargift: (!add.is_empty()).then(|| ids(peer, &add)).transpose()?,
                    delete_stargift: (!remove.is_empty())
                        .then(|| ids(peer, &remove))
                        .transpose()?,
                })
                .await?;
        }
    }
    Ok(())
}
pub(super) fn can_manage(c: &t::Channel) -> bool {
    c.creator
        || c.admin_rights
            .as_ref()
            .is_some_and(|e::ChatAdminRights::Rights(r)| r.post_messages)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn me() -> PeerRef {
        PeerRef {
            id: PeerId::self_user(),
            auth: Default::default(),
        }
    }
    #[test]
    fn filters_match_the_tl_flags_and_keep_a_visible_category() {
        let mut f = Filter::default();
        for i in 0..64 {
            for j in 0..6 {
                f.skip = std::array::from_fn(|n| i & (1 << n) != 0);
                if f.skip[..4].iter().all(|x| *x) || f.skip[4] && f.skip[5] {
                    continue;
                }
                f.toggle(j);
                assert!(f.skip[..4].iter().any(|v| !*v));
                assert!(!f.skip[4] || !f.skip[5]);
            }
        }
        f.skip = [true, false, true, false, true, false];
        f.collection = 8;
        let request = f.request(me(), "abc".into(), false);
        assert_eq!((request.collection_id, request.limit), (Some(8), 50));
        assert!(request.exclude_saved && request.exclude_upgradable && request.exclude_unlimited);
        assert!(!request.exclude_unsaved && !request.exclude_unupgradable);
    }
    #[test]
    fn editing_requires_the_right_peer_and_does_not_lose_unrelated_pins() {
        let other = PeerRef {
            id: PeerId::from_bot_api_dialog_id(400).unwrap(),
            auth: Default::default(),
        };
        let a = Id::User(10);
        let b = Id::User(11);
        assert!(a.input(other).is_err());
        assert!(Id::Channel(10).input(me()).is_err());
        assert!(ids(me(), &[a, a]).is_err());
        assert!(pins(vec![a], b, true, 1).is_err());
        assert_eq!(pins(vec![b, a], a, true, 2).unwrap(), vec![a, b]);
        assert_eq!(pins(vec![b, a], a, false, 2).unwrap(), vec![b]);
    }
}

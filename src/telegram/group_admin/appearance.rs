use anyhow::{Context, Result, ensure};
use grammers_client::Client;
use grammers_session::types::PeerRef;
use grammers_tl_types::{enums as e, functions as f, types as t};

use super::super::{channel_settings::config_numbers, emoji_status, name_color, stickers::Item};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmojiKind {
    Profile,
    Name,
    Status,
}

pub mod packs;
use packs::{Kind as PackKind, Pack};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub profile: Option<i32>,
    pub profile_emoji: Option<i64>,
    pub name: Option<i32>,
    pub name_emoji: Option<i64>,
    pub status: emoji_status::Current,
}

#[derive(Clone, Debug)]
pub struct Data {
    pub catalog: name_color::Catalog,
    pub style: Style,
    pub pack: Option<Pack>,
    pub level: i32,
    pub votes: Option<i32>,
    pub status_level: i32,
    pub wallpaper_level: i32,
    pub profile_icon_level: i32,
    pub name_icon_level: i32,
    pub pack_level: i32,
}

#[derive(Clone, Debug)]
pub enum Request {
    Load,
    Save {
        before: Style,
        after: Style,
    },
    Emojis {
        kind: EmojiKind,
        current: Option<i64>,
    },
    Packs(PackKind),
    FindPack(PackKind, String),
    SavePack {
        kind: PackKind,
        original: Option<i64>,
        pack: Option<Pack>,
    },
}

#[derive(Clone, Debug)]
pub enum Page {
    Loaded(Data),
    Saved(Style),
    Emojis {
        kind: EmojiKind,
        items: Vec<Item>,
        restricted: HashSet<i64>,
    },
    Packs(packs::Catalog),
    FoundPack(Pack),
    SavedPack {
        kind: PackKind,
        pack: Option<Pack>,
    },
}

fn check_editor(channel: &t::Channel) -> Result<()> {
    ensure!(
        !channel.left
            && (channel.creator
                || matches!(
                    &channel.admin_rights, Some(e::ChatAdminRights::Rights(r)) if r.change_info
                )),
        "У вас нет прав на изменение информации"
    );
    Ok(())
}

impl Style {
    fn read(channel: &t::Channel) -> Self {
        let name = name_color::current(channel.color.as_ref());
        let profile = name_color::current(channel.profile_color.as_ref());
        Self {
            name: name.color,
            name_emoji: name.background_emoji,
            profile: profile.color,
            profile_emoji: profile.background_emoji,
            status: channel
                .emoji_status
                .as_ref()
                .and_then(emoji_status::current),
        }
    }

    // Telegram writes the three parts separately. Retry only the parts that
    // still differ and never replace a newer change by a different admin.
    fn changes(self, before: Self, after: Self) -> Result<Vec<Change>> {
        fn changed<T: PartialEq>(current: T, before: T, after: T) -> Result<bool> {
            if before == after || after == current {
                return Ok(false);
            }
            ensure!(
                current == before,
                "Оформление изменилось. Откройте настройки заново."
            );
            Ok(true)
        }
        let mut result = Vec::new();
        for profile in [false, true] {
            let pair = |style: Style| {
                if profile {
                    (style.profile, style.profile_emoji)
                } else {
                    (style.name, style.name_emoji)
                }
            };
            let (color, icon) = pair(after);
            if changed(pair(self), pair(before), pair(after))? {
                result.push(Change::Color {
                    profile,
                    color,
                    icon,
                });
            }
            if !profile && changed(self.status, before.status, after.status)? {
                result.push(Change::Status(after.status));
            }
        }
        Ok(result)
    }
}

#[derive(Debug, PartialEq)]
enum Change {
    Color {
        profile: bool,
        color: Option<i32>,
        icon: Option<i64>,
    },
    Status(emoji_status::Current),
}

async fn editable(client: &Client, peer: PeerRef) -> Result<t::Channel> {
    let current = super::super::resolve::peer(client, peer).await?;
    let channel = super::super::channel_tools::raw_channel(&current)
        .context("Оформление доступно для каналов и супергрупп")?;
    check_editor(channel)?;
    Ok(channel.clone())
}

async fn save(client: &Client, peer: PeerRef, before: Style, after: Style) -> Result<Page> {
    let current = Style::read(&editable(client, peer).await?);
    let changes = current.changes(before, after)?;
    let mut saved = current;
    for change in changes {
        match change {
            Change::Color {
                profile,
                color,
                icon,
            } => {
                client
                    .invoke(&f::channels::UpdateColor {
                        channel: peer.into(),
                        for_profile: profile,
                        color,
                        background_emoji_id: icon,
                    })
                    .await?;
                if profile {
                    (saved.profile, saved.profile_emoji) = (color, icon);
                } else {
                    (saved.name, saved.name_emoji) = (color, icon);
                }
            }
            Change::Status(status) => {
                client
                    .invoke(&f::channels::UpdateEmojiStatus {
                        channel: peer.into(),
                        emoji_status: status
                            .map_or(e::EmojiStatus::Empty, |(id, until)| id.input(until)),
                    })
                    .await?;
                saved.status = status;
            }
        }
    }
    Ok(Page::Saved(saved))
}

fn ordered_ids(
    colored: Vec<i64>,
    defaults: Vec<i64>,
    current: Option<i64>,
    restricted: &HashSet<i64>,
) -> Vec<i64> {
    let mut seen = HashSet::new();
    colored
        .into_iter()
        .take(7)
        .chain(defaults)
        .chain(current)
        .filter(|id| *id != 0 && !restricted.contains(id) && seen.insert(*id))
        .collect()
}

async fn emojis(client: &Client, kind: EmojiKind, current: Option<i64>) -> Result<Page> {
    let mut restricted = HashSet::new();
    let mut colored = Vec::new();
    let defaults = if kind == EmojiKind::Status {
        let recent = f::account::GetDefaultEmojiStatuses { hash: 0 };
        let first = f::messages::GetStickerSet {
            stickerset: e::InputStickerSet::EmojiChannelDefaultStatuses,
            hash: 0,
        };
        let exclusions = f::account::GetChannelRestrictedStatusEmojis { hash: 0 };
        let (set, statuses, excluded) = tokio::try_join!(
            client.invoke(&first),
            client.invoke(&recent),
            client.invoke(&exclusions)
        )?;
        if let e::EmojiList::List(list) = excluded {
            restricted.extend(list.document_id);
        }
        if let e::messages::StickerSet::Set(set) = set {
            colored.extend(
                set.documents
                    .into_iter()
                    .filter_map(Item::from_raw)
                    .map(|item| item.doc.id()),
            );
        }
        match statuses {
            e::account::EmojiStatuses::Statuses(s) => s
                .statuses
                .iter()
                .filter_map(emoji_status::current)
                .map(|(id, _)| id.document)
                .collect(),
            _ => Vec::new(),
        }
    } else {
        match client
            .invoke(&f::account::GetDefaultBackgroundEmojis { hash: 0 })
            .await?
        {
            e::EmojiList::List(list) => list.document_id,
            _ => Vec::new(),
        }
    };
    let mut items = Vec::new();
    for chunk in ordered_ids(colored, defaults, current, &restricted).chunks(100) {
        let mut documents: std::collections::HashMap<_, _> = client
            .invoke(&f::messages::GetCustomEmojiDocuments {
                document_id: chunk.to_vec(),
            })
            .await?
            .into_iter()
            .filter_map(Item::from_raw)
            .map(|item| (item.doc.id(), item))
            .collect();
        items.extend(chunk.iter().filter_map(|id| documents.remove(id)));
    }
    Ok(Page::Emojis {
        kind,
        items,
        restricted,
    })
}

async fn load(client: &Client, peer: PeerRef) -> Result<Data> {
    let profile = f::channels::GetFullChannel {
        channel: peer.into(),
    };
    let boosts = f::premium::GetBoostsStatus { peer: peer.into() };
    let colors = f::help::GetPeerColors { hash: 0 };
    let profiles = f::help::GetPeerProfileColors { hash: 0 };
    let (name, profile_colors, profile, config, boosts) = tokio::join!(
        client.invoke(&colors),
        client.invoke(&profiles),
        client.invoke(&profile),
        config_numbers(client),
        client.invoke(&boosts),
    );
    let e::messages::ChatFull::Full(profile) = profile?;
    let e::ChatFull::ChannelFull(full) = profile.full_chat else {
        anyhow::bail!("Telegram не вернул настройки оформления")
    };
    let channel = profile
        .chats
        .iter()
        .find_map(|chat| match chat {
            e::Chat::Channel(channel) if channel.id == full.id => Some(channel),
            _ => None,
        })
        .context("Telegram не вернул данные чата")?;
    check_editor(channel)?;
    let catalog = name_color::group_catalog(channel, name?, profile_colors?)?;
    let (level, votes) = match boosts {
        Ok(e::premium::BoostsStatus::Status(boosts)) => (boosts.level, Some(boosts.boosts)),
        Err(_) => (channel.level.unwrap_or_default(), None),
    };
    let setting = |group: &str, channel_key: &str, default: i32| {
        config
            .get(if channel.megagroup {
                group
            } else {
                channel_key
            })
            .copied()
            .unwrap_or(default)
    };
    Ok(Data {
        style: Style::read(channel),
        pack: full.emojiset.and_then(Pack::emoji),
        level,
        votes: channel.level.or(votes),
        status_level: setting(
            "group_emoji_status_level_min",
            "channel_emoji_status_level_min",
            8,
        ),
        wallpaper_level: setting(
            "group_custom_wallpaper_level_min",
            "channel_custom_wallpaper_level_min",
            10,
        ),
        profile_icon_level: setting(
            "group_profile_bg_icon_level_min",
            "channel_profile_bg_icon_level_min",
            if channel.megagroup { 5 } else { 7 },
        ),
        name_icon_level: setting("group_bg_icon_level_min", "channel_bg_icon_level_min", 4),
        pack_level: config
            .get("group_emoji_stickers_level_min")
            .copied()
            .unwrap_or(4),
        catalog,
    })
}

pub(super) async fn run(client: &Client, peer: PeerRef, request: Request) -> Result<Page> {
    match request {
        Request::Load => Ok(Page::Loaded(load(client, peer).await?)),
        Request::Save { before, after } => save(client, peer, before, after).await,
        Request::Emojis { kind, current } => emojis(client, kind, current).await,
        Request::Packs(kind) => kind.open(client, peer).await,
        Request::FindPack(kind, text) => kind.find(client, &text).await,
        Request::SavePack {
            kind,
            original,
            pack,
        } => kind.save(client, peer, original, pack).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::emoji_status::Choice;

    #[test]
    fn status_period_is_independent_and_only_modified_fields_are_sent() {
        let id = Choice::document(17);
        let old = Style {
            status: Some((id, Some(250))),
            ..Style::default()
        };
        let mut new = Style {
            name: Some(3),
            profile: Some(6),
            ..old
        };
        assert_eq!(
            old.changes(old, new).unwrap(),
            [
                Change::Color {
                    profile: false,
                    color: Some(3),
                    icon: None
                },
                Change::Color {
                    profile: true,
                    color: Some(6),
                    icon: None
                }
            ]
        );
        new.status = Some((id, Some(850)));
        assert_eq!(
            old.changes(old, new).unwrap()[1],
            Change::Status(Some((id, Some(850))))
        );
        let retry = Style {
            name: new.name,
            ..old
        };
        assert_eq!(retry.changes(old, new).unwrap().len(), 2);
        let newer = Style {
            status: None,
            ..old
        };
        assert!(newer.changes(old, new).is_err());
        assert_eq!(
            newer
                .changes(
                    old,
                    Style {
                        status: old.status,
                        ..new
                    }
                )
                .unwrap()
                .len(),
            2
        );
        assert!(new.changes(old, new).unwrap().is_empty());
        assert_eq!(old.changes(old, newer).unwrap(), [Change::Status(None)]);
    }

    #[test]
    fn channel_status_does_not_offer_restricted_or_duplicate_emoji() {
        let exclusions = HashSet::from([4, 10]);
        assert_eq!(
            ordered_ids((1..=8).collect(), vec![7, 9, 10], Some(17), &exclusions),
            [1, 2, 3, 5, 6, 7, 9, 17]
        );
        assert_eq!(
            ordered_ids(vec![], vec![42, 38, 42], Some(42), &exclusions),
            [42, 38]
        );
    }

    #[test]
    fn appearance_requires_current_ownership_or_change_info() {
        let mut channel = crate::telegram::channel_tools::rights_tests::channel();
        assert!(check_editor(&channel).is_err());
        channel.creator = true;
        assert!(check_editor(&channel).is_ok());
        channel.left = true;
        assert!(check_editor(&channel).is_err());
    }
}

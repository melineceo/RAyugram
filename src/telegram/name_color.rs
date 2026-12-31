use anyhow::{Context, Result, ensure};
use grammers_client::{Client, peer::Peer};
use grammers_tl_types as tl;

use crate::model::PeerNameColor;
use std::sync::Arc;

pub(crate) mod gifts;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tab {
    Name,
    Profile,
}

#[derive(Clone, Debug)]
pub struct Change {
    pub tab: Tab,
    pub previous: Current,
    pub next: Current,
}

#[derive(Clone, Debug)]
pub struct OptionColor {
    pub id: i32,
    pub hidden: bool,
    pub group_level: i32,
    pub channel_level: i32,
    light: Vec<i32>,
    dark: Vec<i32>,
    background_light: Vec<i32>,
    background_dark: Vec<i32>,
}

impl OptionColor {
    #[cfg(test)]
    pub(crate) fn sample(id: i32) -> Self {
        Self {
            id,
            hidden: false,
            group_level: 0,
            channel_level: 0,
            light: vec![0x336699],
            dark: vec![],
            background_light: vec![0x336699, 0x667788],
            background_dark: vec![],
        }
    }
    pub fn colors(&self, dark: bool) -> &[i32] {
        if dark && !self.dark.is_empty() {
            &self.dark
        } else {
            &self.light
        }
    }

    pub fn background(&self, dark: bool) -> &[i32] {
        if dark && !self.background_dark.is_empty() {
            &self.background_dark
        } else {
            &self.background_light
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoration {
    pub id: i64,
    pub model: i64,
    pub pattern: i64,
    // Name palette for the two themes, or the center, edge, pattern and text of a cover.
    pub light: Vec<i32>,
    pub dark: Vec<i32>,
}

impl Decoration {
    pub fn colors(&self, dark: bool) -> &[i32] {
        if dark && !self.dark.is_empty() {
            &self.dark
        } else {
            &self.light
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Current {
    pub color: Option<i32>,
    pub background_emoji: Option<i64>,
    pub collectible: Option<PeerNameColor>,
    pub gift: Option<Arc<Decoration>>,
}

impl Current {
    pub fn gift_id(&self) -> Option<i64> {
        self.gift.as_ref().map(|g| g.id)
    }
    fn matches(&self, other: &Self) -> bool {
        (self.color, self.background_emoji, self.gift_id())
            == (other.color, other.background_emoji, other.gift_id())
    }
}

impl Change {
    pub fn status_changed(&self) -> bool {
        self.tab == Tab::Profile && self.previous.gift_id() != self.next.gift_id()
    }
    pub fn status(&self) -> super::emoji_status::Current {
        self.next.gift.as_ref().map(|g| {
            (
                super::emoji_status::Choice {
                    document: g.model,
                    collectible: Some(g.id),
                },
                None,
            )
        })
    }
}

#[derive(Clone, Debug)]
pub struct Catalog {
    pub name: Vec<OptionColor>,
    pub profile: Vec<OptionColor>,
    pub current_name: Current,
    pub current_profile: Current,
    pub premium: bool,
    pub default_name: i32,
    pub name_preview: String,
}

pub(super) fn current(value: Option<&tl::enums::PeerColor>) -> Current {
    match value {
        Some(tl::enums::PeerColor::Color(data)) => Current {
            color: data.color,
            background_emoji: data.background_emoji_id,
            collectible: None,
            gift: None,
        },
        Some(value @ tl::enums::PeerColor::Collectible(data)) => Current {
            collectible: model_color(value),
            gift: Some(Arc::new(Decoration {
                id: data.collectible_id,
                model: data.gift_emoji_id,
                pattern: data.background_emoji_id,
                light: data.colors.clone(),
                dark: data.dark_colors.clone().unwrap_or_default(),
            })),
            background_emoji: Some(data.background_emoji_id).filter(|id| *id != 0),
            color: None,
        },
        _ => Current::default(),
    }
}

fn profile_color(user: &tl::types::User) -> Current {
    let mut result = current(user.profile_color.as_ref());
    if let Some(tl::enums::EmojiStatus::Collectible(g)) = user.emoji_status.as_ref()
        && g.until
            .is_none_or(|until| i64::from(until) > chrono::Utc::now().timestamp())
    {
        result.gift = Some(Arc::new(Decoration {
            id: g.collectible_id,
            model: g.document_id,
            pattern: g.pattern_document_id,
            light: vec![g.center_color, g.edge_color, g.pattern_color, g.text_color],
            dark: vec![],
        }));
    }
    result
}

fn model_color(value: &tl::enums::PeerColor) -> Option<PeerNameColor> {
    match value {
        tl::enums::PeerColor::Color(data) => data.color.map(PeerNameColor::Palette),
        tl::enums::PeerColor::Collectible(data) => Some(PeerNameColor::Collectible {
            light: data.accent_color,
            dark: data.dark_accent_color,
        }),
        _ => None,
    }
}

fn raw_color(peer: &Peer) -> Option<&tl::enums::PeerColor> {
    match peer {
        Peer::User(user) => match &user.raw {
            tl::enums::User::User(raw) => raw.color.as_ref(),
            _ => None,
        },
        Peer::Channel(channel) => channel.raw.color.as_ref(),
        Peer::Group(group) => match &group.raw {
            tl::enums::Chat::Channel(raw) => raw.color.as_ref(),
            _ => None,
        },
        _ => None,
    }
}

pub fn peer_name_color(peer: &Peer) -> Option<PeerNameColor> {
    raw_color(peer).and_then(model_color)
}

pub(super) fn background_emoji(peer: &Peer) -> Option<i64> {
    pattern(raw_color(peer)?)
}

fn pattern(value: &tl::enums::PeerColor) -> Option<i64> {
    match value {
        tl::enums::PeerColor::Color(data) => data.background_emoji_id,
        tl::enums::PeerColor::Collectible(data) => Some(data.background_emoji_id),
        _ => None,
    }
    .filter(|&id| id != 0)
}

// A broadcast post without from_id inherits its channel's reply palette.
// Keep the absence of a sender intact for headers, attribution and navigation.
pub(super) fn apply_post_style(
    item: &mut crate::model::Message,
    raw: &tl::enums::Message,
    channel: &tl::types::Channel,
) {
    if let tl::enums::Message::Message(post) = raw
        && post.post
        && post.from_id.is_none()
        && matches!(&post.peer_id, tl::enums::Peer::Channel(c) if c.channel_id == channel.id)
        && let Some(style) = &channel.color
    {
        item.sender_name_color = model_color(style);
        item.sender_background_emoji = pattern(style);
    }
}

fn palette(set: Option<tl::enums::help::PeerColorSet>, tab: Tab) -> Vec<i32> {
    use tl::enums::help::PeerColorSet;
    let colors = match (set, tab) {
        (Some(PeerColorSet::Set(set)), Tab::Name) => set.colors,
        (Some(PeerColorSet::PeerColorProfileSet(set)), Tab::Profile) => set.palette_colors,
        _ => Vec::new(),
    };
    if colors.len() <= 3 && colors.iter().all(|color| (0..=0xff_ffff).contains(color)) {
        colors
    } else {
        Vec::new()
    }
}

fn background(set: Option<&tl::enums::help::PeerColorSet>) -> Vec<i32> {
    match set {
        Some(tl::enums::help::PeerColorSet::PeerColorProfileSet(set)) => set
            .bg_colors
            .iter()
            .copied()
            .filter(|color| (0..=0xff_ffff).contains(color))
            .take(3)
            .collect(),
        _ => Vec::new(),
    }
}

pub(super) fn catalog(result: tl::enums::help::PeerColors, tab: Tab) -> Result<Vec<OptionColor>> {
    let tl::enums::help::PeerColors::Colors(data) = result else {
        anyhow::bail!("Telegram не вернул список цветов");
    };
    Ok(data
        .colors
        .into_iter()
        .filter_map(|option| {
            let tl::enums::help::PeerColorOption::Option(raw) = option;
            (0..64).contains(&raw.color_id).then(|| OptionColor {
                id: raw.color_id,
                hidden: raw.hidden,
                group_level: raw.group_min_level.unwrap_or(0),
                channel_level: raw.channel_min_level.unwrap_or(0),
                background_light: background(raw.colors.as_ref()),
                background_dark: background(raw.dark_colors.as_ref()),
                light: palette(raw.colors, tab),
                dark: palette(raw.dark_colors, tab),
            })
        })
        .collect())
}

pub async fn load(client: &Client, account: i64) -> Result<Catalog> {
    let (me, name, profile) = tokio::try_join!(
        client.get_me(),
        client.invoke(&tl::functions::help::GetPeerColors { hash: 0 }),
        client.invoke(&tl::functions::help::GetPeerProfileColors { hash: 0 }),
    )?;
    let name_preview = me.full_name();
    let tl::enums::User::User(user) = me.raw else {
        anyhow::bail!("Telegram не вернул текущий профиль");
    };
    ensure!(user.id == account, "Аккаунт изменился");
    Ok(Catalog {
        name: catalog(name, Tab::Name)?,
        profile: catalog(profile, Tab::Profile)?,
        current_name: current(user.color.as_ref()),
        current_profile: profile_color(&user),
        premium: user.premium,
        default_name: (user.id.unsigned_abs() % 7) as i32,
        name_preview,
    })
}

pub(super) fn group_catalog(group: &tl::types::Channel, name: tl::enums::help::PeerColors, profile: tl::enums::help::PeerColors) -> Result<Catalog> {
    Ok(Catalog {
        name: catalog(name, Tab::Name)?,
        profile: catalog(profile, Tab::Profile)?,
        current_name: current(group.color.as_ref()),
        current_profile: current(group.profile_color.as_ref()),
        premium: false,
        default_name: (group.id.unsigned_abs() % 7) as i32,
        name_preview: group.title.clone(),
    })
}

fn update_request(change: &Change) -> tl::functions::account::UpdateColor {
    let color = if let (Tab::Name, Some(collectible_id)) = (change.tab, change.next.gift_id()) {
        Some(tl::types::InputPeerColorCollectible { collectible_id }.into())
    } else {
        change.next.color.map(|id| {
            tl::types::PeerColor {
                color: Some(id),
                background_emoji_id: change.next.background_emoji,
            }
            .into()
        })
    };
    tl::functions::account::UpdateColor {
        for_profile: change.tab == Tab::Profile,
        color,
    }
}

fn status_request(change: &Change) -> Option<tl::functions::account::UpdateEmojiStatus> {
    change
        .status_changed()
        .then(|| tl::functions::account::UpdateEmojiStatus {
            emoji_status: change.next.gift_id().map_or(
                tl::enums::EmojiStatus::Empty,
                |collectible_id| {
                    tl::types::InputEmojiStatusCollectible {
                        collectible_id,
                        until: None,
                    }
                    .into()
                },
            ),
        })
}

pub async fn update(
    client: &Client,
    account: i64,
    change: Change,
    current_generation: impl Fn() -> bool,
) -> Result<Change> {
    let me = client.get_me().await?;
    let tl::enums::User::User(user) = me.raw else {
        anyhow::bail!("Telegram не вернул текущий профиль");
    };
    ensure!(user.id == account, "Аккаунт изменился");
    ensure!(user.premium, "Цвет имени доступен с Telegram Premium");
    let previous = match change.tab {
        Tab::Name => current(user.color.as_ref()),
        Tab::Profile => profile_color(&user),
    };
    ensure!(
        previous.matches(&change.previous),
        "Оформление уже изменено. Откройте предпросмотр заново."
    );
    if previous.matches(&change.next) {
        return Ok(change);
    }
    ensure!(
        change.next.gift.is_none() || change.next.color.is_none(),
        "Неверное оформление"
    );
    ensure!(
        change.tab != Tab::Name || change.next.gift.is_some() || change.next.color.is_some(),
        "Выберите цвет имени"
    );
    ensure!(
        change.next.color.is_some()
            || change.next.gift.is_some()
            || change.next.background_emoji.is_none(),
        "Выберите цвет профиля"
    );
    if let Some(id) = change.next.color {
        let options = match change.tab {
            Tab::Name => {
                client
                    .invoke(&tl::functions::help::GetPeerColors { hash: 0 })
                    .await?
            }
            Tab::Profile => {
                client
                    .invoke(&tl::functions::help::GetPeerProfileColors { hash: 0 })
                    .await?
            }
        };
        ensure!(
            catalog(options, change.tab)?
                .iter()
                .any(|o| o.id == id && (!o.hidden || previous.color == Some(id))),
            "Telegram больше не предлагает этот цвет"
        );
    }
    ensure!(current_generation(), "Аккаунт изменился");
    // A collectible on the profile is an emoji status. Editing a plain
    // background must never replace an ordinary (possibly timed) status.
    if change.tab == Tab::Name
        || (previous.color, previous.background_emoji)
            != (change.next.color, change.next.background_emoji)
    {
        ensure!(
            client
                .invoke(&update_request(&change))
                .await
                .context("Не удалось применить цвет")?,
            "Telegram не подтвердил изменение цвета"
        );
    }
    if let Some(request) = status_request(&change) {
        ensure!(current_generation(), "Аккаунт изменился");
        ensure!(
            client.invoke(&request).await?,
            "Telegram не подтвердил изменение статуса"
        );
    }
    Ok(change)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_account_color_preserves_background_emoji_until_explicitly_removed() {
        let previous = Current {
            color: Some(2),
            background_emoji: Some(110),
            ..Default::default()
        };
        let mut change = Change {
            tab: Tab::Name,
            previous: previous.clone(),
            next: Current {
                color: Some(12),
                ..previous
            },
        };
        let Some(tl::enums::PeerColor::Color(data)) = update_request(&change).color else {
            panic!()
        };
        assert_eq!(
            (data.color, data.background_emoji_id),
            (Some(12), Some(110))
        );
        change.tab = Tab::Profile;
        change.next = Current::default();
        let request = update_request(&change);
        assert!(request.for_profile && request.color.is_none());
        assert!(status_request(&change).is_none());
    }

    #[test]
    fn name_and_profile_gifts_use_different_telegram_requests() {
        let gift = Arc::new(Decoration {
            id: 806,
            model: 900,
            pattern: 1001,
            light: vec![],
            dark: vec![],
        });
        let mut change = Change {
            tab: Tab::Name,
            previous: Current::default(),
            next: Current {
                gift: Some(gift),
                ..Default::default()
            },
        };
        assert!(
            matches!(update_request(&change).color,Some(tl::enums::PeerColor::InputPeerColorCollectible(g)) if g.collectible_id==806)
        );
        assert!(status_request(&change).is_none());
        change.tab = Tab::Profile;
        assert!(update_request(&change).color.is_none());
        assert!(
            matches!(status_request(&change).unwrap().emoji_status,tl::enums::EmojiStatus::InputEmojiStatusCollectible(g) if g.collectible_id==806 && g.until.is_none())
        );
        std::mem::swap(&mut change.previous, &mut change.next);
        assert!(matches!(
            status_request(&change).unwrap().emoji_status,
            tl::enums::EmojiStatus::Empty
        ));
    }

    #[test]
    fn retains_historical_colors_and_reads_appearance_specific_palettes() {
        let dark = tl::types::help::PeerColorSet {
            colors: vec![0xabcdef, 0x102030],
        }
        .into();
        let light = tl::types::help::PeerColorSet {
            colors: vec![0x010203],
        }
        .into();
        let items = vec![
            tl::types::help::PeerColorOption {
                hidden: true,
                color_id: 12,
                colors: Some(light),
                dark_colors: Some(dark),
                channel_min_level: Some(7),
                group_min_level: Some(3),
            }
            .into(),
        ];
        let parsed = catalog(
            tl::types::help::PeerColors {
                hash: 0,
                colors: items,
            }
            .into(),
            Tab::Name,
        )
        .unwrap();
        assert_eq!(parsed[0].id, 12);
        assert!(parsed[0].hidden);
        assert_eq!(parsed[0].colors(false), &[0x010203]);
        assert_eq!(parsed[0].colors(true), &[0xabcdef, 0x102030]);
    }
}

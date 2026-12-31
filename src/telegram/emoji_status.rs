//! Account emoji statuses. See data_emoji_statuses.cpp and
//! info_profile_emoji_status_panel.cpp in AyuGram Desktop.
use super::{
    forum::{self, IconGroup},
    forum_preview::icon_documents,
    stickers::Item,
};
use grammers_client::Client;
use grammers_tl_types::{enums as e, functions as f, types as t};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Choice {
    pub document: i64,
    pub collectible: Option<i64>,
}
impl Choice {
    pub fn document(id: i64) -> Self {
        Self {
            document: id,
            collectible: None,
        }
    }
    pub(super) fn input(self, until: Option<i32>) -> e::EmojiStatus {
        match self.collectible {
            Some(collectible_id) => t::InputEmojiStatusCollectible {
                collectible_id,
                until,
            }
            .into(),
            None => t::EmojiStatus {
                document_id: self.document,
                until,
            }
            .into(),
        }
    }
}

pub type Current = Option<(Choice, Option<i32>)>;

#[derive(Clone, Debug, Default)]
pub struct Catalog {
    pub groups: Vec<IconGroup>,
    pub recent: Vec<(Choice, Item)>,
    pub gifts: Vec<(Choice, Item)>,
}
#[derive(Clone, Copy, Debug)]
pub enum Action {
    Load(Current),
    Set {
        choice: Option<Choice>,
        until: Option<i32>,
    },
}
#[derive(Clone, Debug)]
pub enum ResultPage {
    Catalog(Result<Catalog, String>),
    Saved(Result<Current, String>),
    Changed(Current),
}

fn decode(status: &e::EmojiStatus) -> Option<(Choice, Option<i32>)> {
    match status {
        e::EmojiStatus::Status(s) if s.document_id != 0 => {
            Some((Choice::document(s.document_id), s.until))
        }
        e::EmojiStatus::Collectible(s) if s.collectible_id != 0 && s.document_id != 0 => Some((
            Choice {
                document: s.document_id,
                collectible: Some(s.collectible_id),
            },
            s.until,
        )),
        _ => None,
    }
}

pub(crate) fn current(status: &e::EmojiStatus) -> Current {
    decode(status)
}

fn choices(statuses: Option<e::account::EmojiStatuses>) -> Vec<Choice> {
    if let Some(e::account::EmojiStatuses::Statuses(page)) = statuses {
        page.statuses
            .iter()
            .filter_map(|s| decode(s).map(|(c, _)| c))
            .collect()
    } else {
        Vec::new()
    }
}

fn ordered(
    colored: impl Iterator<Item = Choice>,
    recent: Vec<Choice>,
    other: Vec<Choice>,
) -> Vec<Choice> {
    let mut seen = HashSet::new();
    colored
        .take(7)
        .chain(recent)
        .chain(other)
        .filter(|c| seen.insert(*c))
        .collect()
}

// EmojiStatusPanel::show also offers the current status when it is no longer
// in the recent list. A gift has its own identity even with matching artwork.
fn ensure_active(list: &mut Vec<Choice>, active: Current, now: i64) {
    if let Some((choice, until)) = active
        && until.is_none_or(|time| i64::from(time) > now)
        && !list.contains(&choice)
    {
        list.push(choice);
    }
}

async fn load(client: &Client, active: Current) -> Result<Catalog, String> {
    let set = f::messages::GetStickerSet {
        stickerset: e::InputStickerSet::EmojiDefaultStatuses,
        hash: 0,
    };
    let (colored, recent, other, gifts, groups) = tokio::join!(
        client.invoke(&set),
        client.invoke(&f::account::GetRecentEmojiStatuses { hash: 0 }),
        client.invoke(&f::account::GetDefaultEmojiStatuses { hash: 0 }),
        client.invoke(&f::account::GetCollectibleEmojiStatuses { hash: 0 }),
        forum::status_icon_groups(client),
    );
    if colored.is_err() && recent.is_err() && other.is_err() && gifts.is_err() {
        return Err("Не удалось загрузить эмодзи-статусы".into());
    }
    let colored = if let Ok(e::messages::StickerSet::Set(set)) = colored {
        set.documents
            .into_iter()
            .filter_map(Item::from_raw)
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let mut recent = ordered(
        colored.iter().map(|i| Choice::document(i.doc.id())),
        choices(recent.ok()),
        choices(other.ok()),
    );
    ensure_active(&mut recent, active, chrono::Utc::now().timestamp());
    let gifts = choices(gifts.ok());
    let mut docs = colored
        .into_iter()
        .map(|i| (i.doc.id(), i))
        .collect::<std::collections::HashMap<_, _>>();
    let mut requested = HashSet::new();
    let missing = recent
        .iter()
        .chain(&gifts)
        .map(|c| c.document)
        .filter(|id| !docs.contains_key(id) && requested.insert(*id))
        .collect::<Vec<_>>();
    for chunk in missing.chunks(100) {
        docs.extend(icon_documents(client, chunk.iter().copied()).await);
    }
    let resolve = |list: Vec<Choice>| {
        list.into_iter()
            .filter_map(|c| Some((c, docs.get(&c.document)?.clone())))
            .collect()
    };
    Ok(Catalog {
        groups,
        recent: resolve(recent),
        gifts: resolve(gifts),
    })
}

fn request(
    choice: Option<Choice>,
    until: Option<i32>,
    now: i64,
) -> Result<f::account::UpdateEmojiStatus, String> {
    if choice.is_some_and(|c| c.document == 0 || c.collectible == Some(0))
        || until.is_some_and(|time| i64::from(time) <= now || choice.is_none())
    {
        return Err("Неверный статус или срок действия".into());
    }
    Ok(f::account::UpdateEmojiStatus {
        emoji_status: choice.map_or(e::EmojiStatus::Empty, |c| c.input(until)),
    })
}

async fn set(
    client: &Client,
    choice: Option<Choice>,
    until: Option<i32>,
) -> Result<Current, String> {
    let value = request(choice, until, chrono::Utc::now().timestamp())?;
    match client.invoke(&value).await {
        Ok(true) => Ok(choice.map(|c| (c, until))),
        Err(e) if e.is("PREMIUM_ACCOUNT_REQUIRED") => {
            Err("Для этого нужен Telegram Premium".into())
        }
        _ => Err("Не удалось изменить эмодзи-статус".into()),
    }
}

pub(super) async fn run(client: &Client, action: Action) -> ResultPage {
    match action {
        Action::Load(active) => ResultPage::Catalog(load(client, active).await),
        Action::Set { choice, until } => ResultPage::Saved(set(client, choice, until).await),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_gift_is_appended_once_and_an_expired_status_is_not_restored() {
        let regular = Choice::document(100);
        let gift = Choice { document: 100, collectible: Some(22) };
        let mut list = vec![regular];
        ensure_active(&mut list, Some((gift, Some(45))), 45);
        assert_eq!(list, [regular]);
        ensure_active(&mut list, Some((gift, Some(46))), 45);
        ensure_active(&mut list, Some((gift, None)), 45);
        assert_eq!(list, [regular, gift]);
    }

    #[test]
    fn seven_colored_then_recents_then_defaults_with_gift_identity() {
        let c = Choice::document;
        let g = Choice {
            document: 2,
            collectible: Some(56),
        };
        let result = ordered(
            (1..=10).map(c),
            vec![c(4), c(12), g],
            vec![g, c(9), c(12), c(8)],
        );
        assert_eq!(&result[..7], &(1..=7).map(c).collect::<Vec<_>>());
        assert_eq!(&result[7..], &[c(12), g, c(9), c(8)]);
    }
    #[test]
    fn collectible_sends_gift_id_and_normal_status_sends_document() {
        let gift = Choice {
            document: 42,
            collectible: Some(97),
        };
        let req = request(Some(gift), Some(234), 123).unwrap();
        assert!(
            matches!(req.emoji_status,e::EmojiStatus::InputEmojiStatusCollectible(c) if c.collectible_id==97&&c.until==Some(234))
        );
        let forever = request(Some(Choice::document(42)), None, 123).unwrap();
        assert_eq!(current(&forever.emoji_status), Some((Choice::document(42), None)));
        assert!(matches!(
            request(None, None, 123).unwrap().emoji_status,
            e::EmojiStatus::Empty
        ));
        assert!(request(None, Some(456), 123).is_err());
        assert!(request(Some(gift), Some(123), 123).is_err());
        assert!(request(Some(Choice::document(0)), None, 123).is_err());
    }
}

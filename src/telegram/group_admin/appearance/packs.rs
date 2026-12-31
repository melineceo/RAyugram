//! StickersBox for a megagroup. An emoji set and a regular sticker set
//! have separate rights, TL fields and write operations.
use super::*;
use crate::telegram::{channel_settings, forum::IconPack, stickers};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Stickers,
    Emoji,
}

#[derive(Clone, Debug)]
pub struct Pack {
    pub id: i64,
    pub hash: i64,
    pub title: String,
    pub short_name: String,
    pub count: i32,
    pub icon: Option<i64>,
    pub cover: Option<Arc<Item>>,
    kind: Kind,
}

impl Pack {
    fn from_data(raw: t::StickerSet, kind: Kind) -> Option<Self> {
        (!raw.masks && raw.emojis == (kind == Kind::Emoji)).then_some(Self {
            id: raw.id,
            hash: raw.access_hash,
            title: raw.title,
            short_name: raw.short_name,
            count: raw.count,
            icon: raw.thumb_document_id,
            cover: None,
            kind,
        })
    }
    fn from_set(raw: e::StickerSet, kind: Kind) -> Option<Self> {
        let e::StickerSet::Set(raw) = raw;
        Self::from_data(raw, kind)
    }
    pub(super) fn emoji(raw: e::StickerSet) -> Option<Self> {
        Self::from_set(raw, Kind::Emoji)
    }
    fn covered(raw: IconPack, kind: Kind) -> Option<Self> {
        let mut pack = Self::from_data(raw.set, kind)?;
        pack.cover = raw.cover.map(Arc::new);
        Some(pack)
    }
    fn input(&self) -> e::InputStickerSet {
        t::InputStickerSetId {
            id: self.id,
            access_hash: self.hash,
        }
        .into()
    }

    #[cfg(test)]
    pub(crate) fn fixture(id: i64, kind: Kind) -> Self {
        let mut set = stickers::test_set(id, 6, kind == Kind::Emoji);
        set.short_name = format!("test_pack_{id}");
        set.title = format!("Набор {id}");
        Self::from_data(set, kind).unwrap()
    }
}

#[derive(Clone, Debug)]
pub struct Catalog {
    pub kind: Kind,
    pub current: Option<Pack>,
    pub featured: bool,
    pub sets: Vec<Pack>,
}

impl Kind {
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Stickers => "t.me/addstickers/",
            Self::Emoji => "t.me/addemoji/",
        }
    }
    pub fn short_name(self, input: &str) -> &str {
        let s = input.trim().trim_end_matches('/');
        let s = s
            .strip_prefix("https://")
            .or_else(|| s.strip_prefix("http://"))
            .unwrap_or(s);
        s.strip_prefix(self.prefix()).unwrap_or(s)
    }
    fn validate(self, text: &str) -> Result<&str> {
        let name = self.short_name(text);
        ensure!(
            !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
            "Введите ссылку {} или имя набора",
            self.prefix()
        );
        Ok(name)
    }

    fn access(self, channel: &t::Channel, can_set_stickers: bool) -> Result<()> {
        ensure!(
            channel.megagroup && !channel.left && !channel.monoforum,
            "Набор доступен только в супергруппе"
        );
        match self {
            Self::Emoji => check_editor(channel)?,
            Self::Stickers => ensure!(
                can_set_stickers,
                "В этой группе нельзя изменить набор стикеров"
            ),
        }
        Ok(())
    }
    async fn current(self, client: &Client, peer: PeerRef) -> Result<Option<Pack>> {
        let (full, _, chats) = channel_settings::full(client, peer).await?;
        let full = full.context("Telegram не вернул настройки группы")?;
        let group = chats
            .iter()
            .find_map(|chat| match chat {
                e::Chat::Channel(data) if data.id == full.id => Some(data),
                _ => None,
            })
            .context("Группа недоступна")?;
        self.access(group, full.can_set_stickers)?;
        let pack = match self {
            Self::Emoji => full.emojiset,
            Self::Stickers => full.stickerset,
        };
        pack.map(|raw| Pack::from_set(raw, self).context("Неверный тип набора группы"))
            .transpose()
    }

    async fn choices(self, client: &Client) -> Result<(Vec<Pack>, bool)> {
        let installed = match self {
            Self::Emoji => {
                client
                    .invoke(&f::messages::GetEmojiStickers { hash: 0 })
                    .await?
            }
            Self::Stickers => {
                client
                    .invoke(&f::messages::GetAllStickers { hash: 0 })
                    .await?
            }
        };
        let e::messages::AllStickers::Stickers(installed) = installed else {
            anyhow::bail!("Telegram не вернул список наборов")
        };
        let sets: Vec<_> = installed
            .sets
            .into_iter()
            .filter(|e::StickerSet::Set(raw)| !raw.archived)
            .filter_map(|s| Pack::from_set(s, self))
            .collect();
        if !sets.is_empty() {
            return Ok((sets, false));
        }
        let featured = match self {
            Self::Emoji => {
                client
                    .invoke(&f::messages::GetFeaturedEmojiStickers { hash: 0 })
                    .await?
            }
            Self::Stickers => {
                client
                    .invoke(&f::messages::GetFeaturedStickers { hash: 0 })
                    .await?
            }
        };
        let e::messages::FeaturedStickers::Stickers(featured) = featured else {
            anyhow::bail!("Telegram не вернул популярные наборы")
        };
        let sets = featured
            .sets
            .into_iter()
            .map(stickers::packs::covered)
            .filter_map(|s| Pack::covered(s, self))
            .collect();
        Ok((sets, true))
    }

    pub(super) async fn open(self, client: &Client, peer: PeerRef) -> Result<Page> {
        let (current, (sets, featured)) =
            tokio::try_join!(self.current(client, peer), self.choices(client))?;
        Ok(Page::Packs(Catalog {
            kind: self,
            current,
            sets,
            featured,
        }))
    }
    pub(super) async fn find(self, client: &Client, text: &str) -> Result<Page> {
        let short_name = self.validate(text)?.into();
        let e::messages::StickerSet::Set(raw) = client
            .invoke(&f::messages::GetStickerSet {
                stickerset: t::InputStickerSetShortName { short_name }.into(),
                hash: 0,
            })
            .await?
        else {
            anyhow::bail!("Набор недоступен")
        };
        let mut pack = Pack::from_set(raw.set, self).context(match self {
            Self::Emoji => "Ссылка должна вести на набор эмодзи",
            Self::Stickers => "Ссылка должна вести на набор стикеров",
        })?;
        pack.cover = raw
            .documents
            .into_iter()
            .filter_map(Item::from_raw)
            .min_by_key(|d| pack.icon != Some(d.doc.id()))
            .map(Arc::new);
        Ok(Page::FoundPack(pack))
    }

    fn action(
        self,
        channel: e::InputChannel,
        current: Option<&Pack>,
        before: Option<i64>,
        pack: Option<&Pack>,
    ) -> Result<Option<Change>> {
        ensure!(pack.is_none_or(|p| p.kind == self), "Неверный тип набора");
        let id = current.map(|p| p.id);
        if id == pack.map(|p| p.id) {
            return Ok(None);
        }
        ensure!(
            before == id,
            "Набор группы уже изменился. Откройте список заново."
        );
        let stickerset = pack.map(Pack::input).unwrap_or(e::InputStickerSet::Empty);
        Ok(Some(match self {
            Self::Emoji => Change::Emoji(f::channels::SetEmojiStickers {
                channel,
                stickerset,
            }),
            Self::Stickers => Change::Stickers(f::channels::SetStickers {
                channel,
                stickerset,
            }),
        }))
    }

    pub(super) async fn save(
        self,
        client: &Client,
        peer: PeerRef,
        before: Option<i64>,
        pack: Option<Pack>,
    ) -> Result<Page> {
        let current = self.current(client, peer).await?;
        let ok = match self.action(peer.into(), current.as_ref(), before, pack.as_ref())? {
            None => true,
            Some(Change::Emoji(request)) => client.invoke(&request).await?,
            Some(Change::Stickers(request)) => client.invoke(&request).await?,
        };
        ensure!(ok, "Telegram не сохранил набор");
        Ok(Page::SavedPack { kind: self, pack })
    }
}

enum Change {
    Emoji(f::channels::SetEmojiStickers),
    Stickers(f::channels::SetStickers),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_pack_authorization_and_links_are_scoped_to_the_kind() {
        let mut channel = crate::telegram::channel_tools::rights_tests::channel();
        channel.creator = true;
        assert!(Kind::Stickers.access(&channel, true).is_err());
        channel.megagroup = true;
        assert!(Kind::Stickers.access(&channel, false).is_err());
        assert!(Kind::Stickers.access(&channel, true).is_ok());
        assert!(Kind::Emoji.access(&channel, false).is_ok());
        channel.left = true;
        assert!(Kind::Stickers.access(&channel, true).is_err());
        assert_eq!(
            Kind::Stickers
                .validate(" https://t.me/addstickers/test_1/ ")
                .unwrap(),
            "test_1"
        );
        assert_eq!(
            Kind::Emoji.validate("t.me/addemoji/test_1").unwrap(),
            "test_1"
        );
        assert!(
            Kind::Emoji
                .validate("https://t.me/addstickers/test_1")
                .is_err()
        );
        assert!(Kind::Stickers.validate("t.me/addstickers/a/b").is_err());
        assert!(Kind::Stickers.validate("").is_err());
        assert!(Pack::from_data(stickers::test_set(9, 3, true), Kind::Stickers).is_none());
        let mut mask = stickers::test_set(9, 3, false);
        mask.masks = true;
        assert!(Pack::from_data(mask, Kind::Stickers).is_none());
    }

    #[test]
    fn group_pack_writes_use_real_references_and_never_replace_a_changed_set() {
        let one = Pack::fixture(1, Kind::Stickers);
        let two = Pack::fixture(2, Kind::Stickers);
        let emoji = Pack::fixture(3, Kind::Emoji);
        let action = |kind: Kind, before, next| {
            kind.action(e::InputChannel::Empty, Some(&one), before, next)
        };
        assert!(
            action(Kind::Stickers, Some(1), Some(&one))
                .unwrap()
                .is_none()
        );
        assert!(action(Kind::Stickers, Some(2), Some(&two)).is_err());
        assert!(action(Kind::Stickers, Some(1), Some(&emoji)).is_err());
        let Some(Change::Stickers(set)) = action(Kind::Stickers, Some(1), Some(&two)).unwrap()
        else {
            panic!()
        };
        assert!(
            matches!(set.stickerset,e::InputStickerSet::Id(id) if id.id==2 && id.access_hash==two.hash)
        );
        let Some(Change::Stickers(clear)) = action(Kind::Stickers, Some(1), None).unwrap() else {
            panic!()
        };
        assert!(matches!(clear.stickerset, e::InputStickerSet::Empty));
        let Some(Change::Emoji(set)) = Kind::Emoji
            .action(e::InputChannel::Empty, None, None, Some(&emoji))
            .unwrap()
        else {
            panic!()
        };
        assert!(matches!(set.stickerset,e::InputStickerSet::Id(id) if id.id==3));
    }
}

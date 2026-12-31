use grammers_tl_types as tl;

use crate::text::{
    entities::{Entity, EntityKind, FormattedDateFlags, MentionData, TextWithEntities},
    offsets::Utf16Map,
};

pub fn to_tl(text: &TextWithEntities) -> Option<Vec<tl::enums::MessageEntity>> {
    let map = Utf16Map::new(&text.text);
    let entities = text
        .entities
        .iter()
        .filter_map(|entity| {
            // Validate UTF-8 boundaries, but send UTF-16 code units. grammers
            // passes fmt_entities through unchanged, including for inline emoji.
            map.range_to_utf8(entity.range).ok()?;
            let offset = i32::try_from(entity.range.offset).ok()?;
            let length = i32::try_from(entity.range.length).ok()?;
            let entity = match &entity.kind {
                EntityKind::Mention => tl::types::MessageEntityMention { offset, length }.into(),
                EntityKind::Hashtag => tl::types::MessageEntityHashtag { offset, length }.into(),
                EntityKind::BotCommand => {
                    tl::types::MessageEntityBotCommand { offset, length }.into()
                }
                EntityKind::Url => tl::types::MessageEntityUrl { offset, length }.into(),
                EntityKind::Email => tl::types::MessageEntityEmail { offset, length }.into(),
                EntityKind::Bold | EntityKind::Heading(_) => tl::types::MessageEntityBold { offset, length }.into(),
                EntityKind::Italic => tl::types::MessageEntityItalic { offset, length }.into(),
                EntityKind::Code => tl::types::MessageEntityCode { offset, length }.into(),
                EntityKind::Pre { language } => tl::types::MessageEntityPre {
                    offset,
                    length,
                    language: language.clone(),
                }
                .into(),
                EntityKind::TextUrl { url } => tl::types::MessageEntityTextUrl {
                    offset,
                    length,
                    url: url.clone(),
                }
                .into(),
                EntityKind::MentionName(data) if data.access_hash != 0 => {
                    tl::types::InputMessageEntityMentionName {
                        offset,
                        length,
                        user_id: tl::types::InputUser {
                            user_id: data.user_id,
                            access_hash: data.access_hash,
                        }
                        .into(),
                    }
                    .into()
                }
                EntityKind::MentionName(data) => tl::types::MessageEntityMentionName {
                    offset,
                    length,
                    user_id: data.user_id,
                }
                .into(),
                EntityKind::Phone => tl::types::MessageEntityPhone { offset, length }.into(),
                EntityKind::Cashtag => tl::types::MessageEntityCashtag { offset, length }.into(),
                EntityKind::Underline => {
                    tl::types::MessageEntityUnderline { offset, length }.into()
                }
                EntityKind::Strike => tl::types::MessageEntityStrike { offset, length }.into(),
                EntityKind::BankCard => tl::types::MessageEntityBankCard { offset, length }.into(),
                EntityKind::Spoiler => tl::types::MessageEntitySpoiler { offset, length }.into(),
                EntityKind::CustomEmoji { document_id } => tl::types::MessageEntityCustomEmoji {
                    offset,
                    length,
                    document_id: *document_id,
                }
                .into(),
                EntityKind::Blockquote { collapsed } => tl::types::MessageEntityBlockquote {
                    offset,
                    length,
                    collapsed: *collapsed,
                }
                .into(),
                EntityKind::FormattedDate { date, flags } => {
                    tl::types::MessageEntityFormattedDate {
                        relative: flags.contains(FormattedDateFlags::RELATIVE),
                        short_time: flags.contains(FormattedDateFlags::SHORT_TIME),
                        long_time: flags.contains(FormattedDateFlags::LONG_TIME),
                        short_date: flags.contains(FormattedDateFlags::SHORT_DATE),
                        long_date: flags.contains(FormattedDateFlags::LONG_DATE),
                        day_of_week: flags.contains(FormattedDateFlags::DAY_OF_WEEK),
                        offset,
                        length,
                        date: *date,
                    }
                    .into()
                }
                EntityKind::TonAddress => {
                    tl::types::MessageEntityTonAddress { offset, length }.into()
                }
            };
            Some(entity)
        })
        .collect::<Vec<_>>();
    (!entities.is_empty()).then_some(entities)
}

pub fn from_tl(text: &str, entities: &[tl::enums::MessageEntity]) -> TextWithEntities {
    let map = Utf16Map::new(text);
    let entities = entities
        .iter()
        .filter_map(|entity| {
            let range = map.range_from_tl(entity.offset(), entity.length()).ok()?;
            let kind = match entity {
                tl::enums::MessageEntity::Mention(_) => EntityKind::Mention,
                tl::enums::MessageEntity::Hashtag(_) => EntityKind::Hashtag,
                tl::enums::MessageEntity::BotCommand(_) => EntityKind::BotCommand,
                tl::enums::MessageEntity::Url(_) => EntityKind::Url,
                tl::enums::MessageEntity::Email(_) => EntityKind::Email,
                tl::enums::MessageEntity::Bold(_) => EntityKind::Bold,
                tl::enums::MessageEntity::Italic(_) => EntityKind::Italic,
                tl::enums::MessageEntity::Code(_) => EntityKind::Code,
                tl::enums::MessageEntity::Pre(entity) => EntityKind::Pre {
                    language: entity.language.clone(),
                },
                tl::enums::MessageEntity::TextUrl(entity) => {
                    if entity
                        .url
                        .get(..9)
                        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("internal:"))
                    {
                        return None;
                    }
                    EntityKind::TextUrl {
                        url: entity.url.clone(),
                    }
                }
                tl::enums::MessageEntity::MentionName(entity) => {
                    EntityKind::MentionName(MentionData {
                        self_id: 0,
                        user_id: entity.user_id,
                        access_hash: 0,
                    })
                }
                tl::enums::MessageEntity::InputMessageEntityMentionName(entity) => {
                    let (user_id, access_hash) = match &entity.user_id {
                        tl::enums::InputUser::User(user) => (user.user_id, user.access_hash),
                        tl::enums::InputUser::FromMessage(user) => (user.user_id, 0),
                        tl::enums::InputUser::Empty | tl::enums::InputUser::UserSelf => {
                            return None;
                        }
                    };
                    EntityKind::MentionName(MentionData {
                        self_id: 0,
                        user_id,
                        access_hash,
                    })
                }
                tl::enums::MessageEntity::Phone(_) => EntityKind::Phone,
                tl::enums::MessageEntity::Cashtag(_) => EntityKind::Cashtag,
                tl::enums::MessageEntity::Underline(_) => EntityKind::Underline,
                tl::enums::MessageEntity::Strike(_) => EntityKind::Strike,
                tl::enums::MessageEntity::BankCard(_) => EntityKind::BankCard,
                tl::enums::MessageEntity::Spoiler(_) => EntityKind::Spoiler,
                tl::enums::MessageEntity::CustomEmoji(entity) => EntityKind::CustomEmoji {
                    document_id: entity.document_id,
                },
                tl::enums::MessageEntity::Blockquote(entity) => EntityKind::Blockquote {
                    collapsed: entity.collapsed,
                },
                tl::enums::MessageEntity::FormattedDate(entity) => {
                    let mut flags = FormattedDateFlags::default();
                    for (enabled, flag) in [
                        (entity.relative, FormattedDateFlags::RELATIVE),
                        (entity.short_time, FormattedDateFlags::SHORT_TIME),
                        (entity.long_time, FormattedDateFlags::LONG_TIME),
                        (entity.short_date, FormattedDateFlags::SHORT_DATE),
                        (entity.long_date, FormattedDateFlags::LONG_DATE),
                        (entity.day_of_week, FormattedDateFlags::DAY_OF_WEEK),
                    ] {
                        if enabled {
                            flags |= flag;
                        }
                    }
                    EntityKind::FormattedDate {
                        date: entity.date,
                        flags,
                    }
                }
                tl::enums::MessageEntity::TonAddress(_) => EntityKind::TonAddress,
                _ => return None,
            };
            (!range.is_empty()).then(|| Entity::new(kind, range))
        })
        .collect();
    TextWithEntities {
        text: text.to_owned(),
        entities,
    }
}

//! EditContactBox. Telegram uses contacts.addContact for both creating a contact
//! and updating their local name and note.
use super::{Client, Page, PeerRef, e, f, t};
use crate::text::entities::{EntityKind, TextWithEntities};
use grammers_session::types::PeerId;

#[derive(Clone, Debug, Default)]
pub struct Details {
    pub user: i64,
    pub first: String,
    pub last: String,
    pub phone: String,
    pub note: TextWithEntities,
    pub offer_share: bool,
    pub existing: bool,
    pub personal_photo: bool,
    pub can_suggest: bool,
    pub birthday_set: bool,
}

impl Details {
    pub(super) fn parse(user: &e::User, full: &t::UserFull) -> Option<Self> {
        let e::User::User(raw) = user else {
            return None;
        };
        if raw.id != full.id || raw.bot || raw.is_self || raw.deleted || raw.min {
            return None;
        }
        let e::PeerSettings::Settings(settings) = &full.settings;
        let note = full
            .note
            .as_ref()
            .map(|e::TextWithEntities::Entities(n)| {
                crate::telegram::entities::from_tl(&n.text, &n.entities)
            })
            .unwrap_or_default();
        Some(Self {
            user: raw.id,
            first: raw.first_name.clone().unwrap_or_default(),
            last: raw.last_name.clone().unwrap_or_default(),
            phone: raw.phone.clone().unwrap_or_default(),
            note,
            offer_share: !raw.contact && settings.need_contacts_exception,
            existing: raw.contact,
            personal_photo: matches!(full.personal_photo, Some(e::Photo::Photo(_))),
            can_suggest: raw.contact
                && full
                    .send_paid_messages_stars
                    .or(raw.send_paid_messages_stars)
                    .unwrap_or_default()
                    == 0,
            birthday_set: full.birthday.is_some(),
        })
    }
}

pub const NAME_LIMIT: usize = 64;
pub const DEFAULT_NOTE_LIMIT: usize = 128;

pub fn name(text: &str) -> String {
    text.replace(['\n', '\r', '\u{2028}', '\u{2029}'], " ")
        .trim()
        .to_owned()
}

pub fn excess(note: &str, limit: usize) -> usize {
    // ComputeRealUnicodeCharactersCount discounts only high surrogates.
    note.chars().count().saturating_sub(limit)
}

pub fn allowed(kind: &EntityKind) -> bool {
    matches!(
        kind,
        EntityKind::Bold
            | EntityKind::Italic
            | EntityKind::Underline
            | EntityKind::Strike
            | EntityKind::Spoiler
            | EntityKind::CustomEmoji { .. }
    )
}

#[derive(Clone, Debug)]
pub struct Submission {
    pub details: Details,
    pub share_phone: bool,
    pub limit: usize,
}

impl Submission {
    pub(crate) fn into_request(self, peer: PeerRef) -> anyhow::Result<f::contacts::AddContact> {
        let Details {
            user,
            first,
            last,
            phone,
            mut note,
            offer_share,
            existing,
            ..
        } = self.details;
        anyhow::ensure!(
            PeerId::user(user) == Some(peer.id),
            "Пользователь недоступен"
        );
        let first_name = name(&first);
        let last_name = name(&last);
        anyhow::ensure!(
            !first_name.is_empty() || !last_name.is_empty(),
            "Введите имя"
        );
        anyhow::ensure!(
            first_name.chars().count() <= NAME_LIMIT && last_name.chars().count() <= NAME_LIMIT,
            "Слишком длинное имя"
        );
        anyhow::ensure!(
            excess(&note.text, self.limit) == 0,
            "Слишком длинная заметка"
        );
        note.entities.retain(|e| allowed(&e.kind));
        let entities = crate::telegram::entities::to_tl(&note).unwrap_or_default();
        Ok(f::contacts::AddContact {
            id: peer.into(),
            first_name,
            last_name,
            phone,
            add_phone_privacy_exception: !existing && offer_share && self.share_phone,
            note: Some(
                t::TextWithEntities {
                    text: note.text,
                    entities,
                }
                .into(),
            ),
        })
    }
}

pub(super) async fn save(client: &Client, peer: PeerRef, data: Submission) -> anyhow::Result<Page> {
    let command = data.into_request(peer)?;
    client.invoke(&command).await?;
    Ok(Page::ContactAdded(command.first_name, command.last_name))
}

pub(crate) enum Change {
    Delete,
    Birthday(super::UserBirthday),
    Picture {
        suggest: bool,
        upload: Option<crate::telegram::settings_profile::photo::Upload>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Applied {
    Deleted,
    PersonalPhoto,
    ResetPhoto,
    SuggestedPhoto,
    SuggestedBirthday,
}

fn photo_request(
    user_id: e::InputUser,
    suggest: bool,
    upload: Option<f::photos::UploadProfilePhoto>,
) -> anyhow::Result<f::photos::UploadContactProfilePhoto> {
    anyhow::ensure!(!suggest || upload.is_some(), "Выберите фотографию");
    let (file, video, video_start_ts, video_emoji_markup) = upload
        .map(|u| (u.file, u.video, u.video_start_ts, u.video_emoji_markup))
        .unwrap_or_default();
    Ok(f::photos::UploadContactProfilePhoto {
        user_id,
        save: !suggest,
        suggest,
        file,
        video,
        video_start_ts,
        video_emoji_markup,
    })
}

pub(super) async fn change(
    client: &Client,
    peer: PeerRef,
    user: i64,
    edit: Change,
) -> anyhow::Result<Page> {
    anyhow::ensure!(
        user > 0 && PeerId::user(user) == Some(peer.id),
        "Контакт недоступен"
    );
    let result = match edit {
        Change::Delete => {
            client
                .invoke(&f::contacts::DeleteContacts {
                    id: vec![peer.into()],
                })
                .await?;
            Applied::Deleted
        }
        Change::Birthday(date) => {
            super::super::settings_profile::validate_birthday(&date).map_err(anyhow::Error::msg)?;
            client
                .invoke(&f::users::SuggestBirthday {
                    id: peer.into(),
                    birthday: t::Birthday {
                        day: date.day,
                        month: date.month,
                        year: date.year,
                    }
                    .into(),
                })
                .await?;
            Applied::SuggestedBirthday
        }
        Change::Picture { suggest, upload } => {
            let raw = match upload {
                Some(upload) => Some(
                    upload
                        .prepare_request(client)
                        .await
                        .map_err(anyhow::Error::msg)?,
                ),
                None => None,
            };
            let outcome = if suggest {
                Applied::SuggestedPhoto
            } else if raw.is_some() {
                Applied::PersonalPhoto
            } else {
                Applied::ResetPhoto
            };
            client
                .invoke(&photo_request(peer.into(), suggest, raw)?)
                .await?;
            outcome
        }
    };
    Ok(Page::ContactChanged(result))
}

pub(super) async fn common_groups(
    client: &Client,
    peer: PeerRef,
    max_id: i64,
) -> anyhow::Result<Page> {
    anyhow::ensure!(
        peer.id.kind() == grammers_session::types::PeerKind::User && max_id >= 0,
        "Пользователь недоступен"
    );
    let response = client
        .invoke(&f::messages::GetCommonChats {
            user_id: peer.into(),
            max_id,
            limit: 40,
        })
        .await?;
    let rows = match response {
        e::messages::Chats::Chats(page) => page.chats,
        e::messages::Chats::Slice(page) => page.chats,
    };
    let mut peers = Vec::with_capacity(rows.len());
    let mut next = None;
    for raw in rows {
        // The cursor is a bare id, even when the last group has migrated.
        next = Some(raw.id());
        if matches!(&raw, e::Chat::Chat(chat) if chat.migrated_to.is_some())
            || matches!(raw, e::Chat::Empty(_))
        {
            continue;
        }
        peers.push(super::Peer::from_raw(client, raw));
    }
    Ok(Page::CommonGroups(
        peers,
        next.filter(|&id| id > 0 && id != max_id),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::{entities::Entity, offsets::Utf16Range};

    #[test]
    fn personal_photo_reset_cannot_suggest_an_empty_photo() {
        let peer: e::InputUser = sample().1.into();
        let reset = photo_request(peer.clone(), false, None).unwrap();
        assert!(reset.save && !reset.suggest && reset.file.is_none());
        assert!(photo_request(peer, true, None).is_err());
        let (mut data, peer) = sample();
        data.details.existing = true;
        data.details.offer_share = true;
        data.share_phone = true;
        assert!(!data.into_request(peer).unwrap().add_phone_privacy_exception);
    }

    fn sample() -> (Submission, PeerRef) {
        let peer = PeerRef {
            id: PeerId::user(42).unwrap(),
            auth: Default::default(),
        };
        let details = Details {
            user: 42,
            first: " Тест ".into(),
            note: TextWithEntities {
                text: "👋Привет".into(),
                entities: vec![
                    Entity::new(EntityKind::Bold, Utf16Range::new(2, 6)),
                    Entity::new(
                        EntityKind::TextUrl {
                            url: "https://t.me".into(),
                        },
                        Utf16Range::new(2, 6),
                    ),
                ],
            },
            ..Default::default()
        };
        (
            Submission {
                details,
                share_phone: false,
                limit: 128,
            },
            peer,
        )
    }

    #[test]
    fn peer_identity_note_offsets_and_phone_consent_are_bound_to_the_request() {
        let (mut save, peer) = sample();
        let request = save.clone().into_request(peer).unwrap();
        assert!(request.phone.is_empty() && !request.add_phone_privacy_exception);
        assert_eq!(request.first_name, "Тест");
        let e::TextWithEntities::Entities(note) = request.note.unwrap();
        assert_eq!(note.text, "👋Привет");
        assert!(
            matches!(note.entities.as_slice(),[e::MessageEntity::Bold(b)] if b.offset==2 && b.length==6)
        );
        save.share_phone = true;
        assert!(
            !save
                .clone()
                .into_request(peer)
                .unwrap()
                .add_phone_privacy_exception
        );
        save.details.offer_share = true;
        assert!(
            save.clone()
                .into_request(peer)
                .unwrap()
                .add_phone_privacy_exception
        );
        save.details.user = 43;
        assert!(save.into_request(peer).is_err());
    }

    #[test]
    fn empty_names_and_oversized_private_notes_do_not_generate_a_request() {
        let (mut save, peer) = sample();
        save.details.first = "  \n".into();
        assert!(save.clone().into_request(peer).is_err());
        save.details.last = "Только фамилия".into();
        assert!(save.clone().into_request(peer).is_ok());
        save.limit = 2;
        assert!(save.into_request(peer).is_err());
        assert_eq!(excess("👍🏽🎉", 2), 1);
    }
}

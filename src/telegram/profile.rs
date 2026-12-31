use chrono::{DateTime, Local};
use grammers_client::Client;
use grammers_mtsender::InvocationError;
use grammers_tl_types as tl;

pub(crate) const VALIDATE_PHONE: &str = "VALIDATE_PHONE_NUMBER";

pub(super) async fn phone_suggestion(client: &Client, dismiss: bool) -> Result<(bool, i32), InvocationError> {
    if dismiss {
        client.invoke(&tl::functions::help::DismissSuggestion {
            peer: tl::enums::InputPeer::Empty,
            suggestion: VALIDATE_PHONE.to_owned(),
        }).await?;
        return Ok((false, i32::MAX));
    }
    let promo = client.invoke(&tl::functions::help::GetPromoData {}).await?;
    let expires = promo.expires();
    let pending = matches!(promo, tl::enums::help::PromoData::Data(data)
        if data.pending_suggestions.iter().any(|key| key == VALIDATE_PHONE)
        && !data.dismissed_suggestions.iter().any(|key| key == VALIDATE_PHONE));
    Ok((pending, expires))
}

#[derive(Clone, Debug)]
pub struct UserProfile {
    pub emoji_status: super::emoji_status::Current,
    pub name: String,
    pub premium: bool,
    pub verified: bool,
    pub first_name: String,
    pub last_name: String,
    pub username: Option<String>,
    pub editable_username: Option<String>,
    pub phone: Option<String>,
    pub presence: Presence,
    pub has_photo: bool,
    pub(crate) current_photo: Option<super::profile_photos::Item>,
    pub bio: Option<String>,
    pub conference_limit: usize,
    pub contact_note_limit: usize,
    pub ton_explorer: Option<String>,
    pub bio_limit: usize,
    pub max_bio_length: usize,
    pub birthday: Option<UserBirthday>,
    pub birthday_contacts_only: Option<bool>,
    pub personal_channel: Option<PersonalChannel>,
}

pub use crate::model::Presence;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserBirthday {
    pub day: i32,
    pub month: i32,
    pub year: Option<i32>,
}

#[derive(Clone, Debug)]
pub struct PersonalChannel {
    pub id: i64,
    pub title: String,
}

impl UserBirthday {
    pub fn text(&self) -> Option<String> {
        let month = crate::model::short_month(self.month)?;
        if !(1..=31).contains(&self.day) {
            return None;
        }
        Some(match self.year {
            Some(year) if year > 0 => format!("{} {month} {year}", self.day),
            _ => format!("{} {month}", self.day),
        })
    }
}

pub async fn load(
    client: &Client,
    account_id: i64,
) -> Result<Option<UserProfile>, InvocationError> {
    let (response, birthday_privacy, about_limits) = tokio::join!(
        client.invoke(&tl::functions::users::GetFullUser {
            id: tl::enums::InputUser::UserSelf,
        }),
        super::settings_privacy::run(
            client,
            account_id,
            super::settings_privacy::Key::Birthday,
            None,
            Default::default(),
        ),
        profile_config(client),
    );
    let response = response?;
    let tl::enums::users::UserFull::Full(response) = response;
    let tl::enums::UserFull::Full(full) = response.full_user;
    let raw_user = response
        .users
        .into_iter()
        .find(|candidate| candidate.id() == full.id);
    let Some(raw_user) = raw_user else {
        return Ok(None);
    };
    let user = grammers_client::peer::User::from_raw(client, raw_user);
    let id = user.id().bot_api_dialog_id().unwrap_or_default();
    if id != account_id {
        return Ok(None);
    }
    let personal_channel = full.personal_channel_id.and_then(|channel_id| {
        response.chats.iter().find_map(|chat| match chat {
            tl::enums::Chat::Channel(channel) if channel.id == channel_id => {
                Some(PersonalChannel {
                    id: channel.id,
                    title: channel.title.clone(),
                })
            }
            tl::enums::Chat::ChannelForbidden(channel) if channel.id == channel_id => {
                Some(PersonalChannel {
                    id: channel.id,
                    title: channel.title.clone(),
                })
            }
            _ => None,
        })
    });
    let birthday = full.birthday.map(|birthday| {
        let tl::enums::Birthday::Birthday(birthday) = birthday;
        UserBirthday {
            day: birthday.day,
            month: birthday.month,
            year: birthday.year,
        }
    });
    let premium = matches!(&user.raw, tl::enums::User::User(raw) if raw.premium);
    Ok(Some(UserProfile {
        emoji_status: match &user.raw {
            tl::enums::User::User(user) => user.emoji_status.as_ref().and_then(super::emoji_status::current),
            _ => None,
        },
        name: user.full_name(),
        premium,
        verified: matches!(&user.raw, tl::enums::User::User(raw) if raw.verified),
        first_name: user.first_name().unwrap_or_default().into(),
        last_name: user.last_name().unwrap_or_default().into(),
        username: user.username().map(|username| format!("@{username}")),
        editable_username: editable_username(&user),
        phone: user
            .phone()
            .map(str::to_owned)
            .filter(|value| !value.is_empty()),
        presence: presence_from_raw(user.status()),
        has_photo: matches!(full.profile_photo, Some(tl::enums::Photo::Photo(_))),
        current_photo: match full.profile_photo {
            Some(tl::enums::Photo::Photo(photo)) => Some(std::sync::Arc::new(photo)),
            _ => None,
        },
        bio: full.about.filter(|value| !value.trim().is_empty()),
        conference_limit: about_limits.conference,
        contact_note_limit: about_limits.note,
        ton_explorer: about_limits.ton_explorer,
        bio_limit: if premium {
            about_limits.premium_bio
        } else {
            about_limits.bio
        },
        max_bio_length: about_limits.premium_bio * 2,
        birthday,
        birthday_contacts_only: birthday_privacy
            .ok()
            .map(|privacy| birthday_contacts_only(&privacy)),
        personal_channel,
    }))
}

pub fn editable_username(user: &grammers_client::peer::User) -> Option<String> {
    let tl::enums::User::User(raw) = &user.raw else {
        return None;
    };
    raw.username.clone().or_else(|| {
        raw.usernames.as_ref()?.iter().find_map(|entry| {
            let tl::enums::Username::Username(entry) = entry;
            entry.editable.then(|| entry.username.clone())
        })
    })
}

pub fn birthday_contacts_only(privacy: &super::settings_privacy::Snapshot) -> bool {
    use super::settings_privacy::Audience;
    use tl::enums::PrivacyRule as Rule;

    privacy.audience() == Audience::Contacts
        && privacy.exceptions().is_empty()
        && !privacy.rules.contains(&Rule::PrivacyValueAllowPremium)
}

struct ProfileConfig {
    bio: usize,
    premium_bio: usize,
    conference: usize,
    note: usize,
    ton_explorer: Option<String>,
}

async fn profile_config(client: &Client) -> ProfileConfig {
    use tl::enums::{JsonobjectValue, Jsonvalue, help::AppConfig};

    let mut limits = ProfileConfig {
        bio: 70,
        premium_bio: 140,
        conference: 100,
        note: super::peer_info::contact::DEFAULT_NOTE_LIMIT,
        ton_explorer: None,
    };
    let Ok(AppConfig::Config(config)) = client
        .invoke(&tl::functions::help::GetAppConfig { hash: 0 })
        .await
    else {
        return limits;
    };
    let Jsonvalue::JsonObject(root) = config.config else {
        return limits;
    };
    for JsonobjectValue::JsonObjectValue(entry) in root.value {
        if entry.key == "ton_blockchain_explorer_url" {
            if let Jsonvalue::JsonString(value) = entry.value {
                limits.ton_explorer = Some(value.value);
            }
            continue;
        }
        let Jsonvalue::JsonNumber(number) = entry.value else {
            continue;
        };
        if !(1.0..=4096.0).contains(&number.value) {
            continue;
        }
        match entry.key.as_str() {
            "about_length_limit_default" => limits.bio = number.value as usize,
            "about_length_limit_premium" => limits.premium_bio = number.value as usize,
            "conference_call_size_limit" => limits.conference = number.value as usize,
            "contact_note_length_limit" => limits.note = number.value as usize,
            _ => {}
        }
    }
    limits
}

pub(crate) fn presence_from_raw(status: &tl::enums::UserStatus) -> Presence {
    match status {
        tl::enums::UserStatus::Online(status) => Presence::Online {
            expires: status.expires,
        },
        tl::enums::UserStatus::Offline(status) => Presence::Offline {
            was_online: status.was_online,
        },
        tl::enums::UserStatus::Recently(_) => Presence::Recently,
        tl::enums::UserStatus::LastWeek(_) => Presence::LastWeek,
        tl::enums::UserStatus::LastMonth(_) => Presence::LastMonth,
        tl::enums::UserStatus::Empty => Presence::Unknown,
    }
}

pub fn presence_text(presence: &Presence, now: DateTime<Local>) -> Option<(String, bool)> {
    match presence {
        Presence::Online { expires } if i64::from(*expires) > super::clock::server_timestamp(now.timestamp()) => {
            Some(("в сети".to_owned(), true))
        }
        Presence::Online { expires } => offline_text(i64::from(*expires), now),
        Presence::Offline { was_online } => offline_text(i64::from(*was_online), now),
        Presence::Recently => Some(("был(а) недавно".to_owned(), false)),
        Presence::LastWeek => Some(("был(а) на этой неделе".to_owned(), false)),
        Presence::LastMonth => Some(("был(а) в этом месяце".to_owned(), false)),
        Presence::Unknown => None,
    }
}

/// Data::OnlineTextFull is used only on the full profile, including recent visits.
pub(crate) fn full_presence_text(
    presence: &Presence,
    now: DateTime<Local>,
    seconds: bool,
) -> Option<String> {
    let till = match presence {
        Presence::Offline { was_online } if *was_online > 0 => *was_online,
        Presence::Online { expires } if *expires > 0 && i64::from(*expires) <= super::clock::server_timestamp(now.timestamp()) => *expires,
        _ => return presence_text(presence, now).map(|(label, _)| label),
    };
    let seen = super::clock::local_time(i64::from(till))?;
    let day = match (now.date_naive() - seen.date_naive()).num_days() {
        0 => "сегодня".to_owned(),
        1 => "вчера".to_owned(),
        _ => seen.format("%d.%m.%Y").to_string(),
    };
    let time = seen.format(if seconds { "%-H:%M:%S" } else { "%-H:%M" });
    Some(format!("был(а) {day} в {time}"))
}

#[test]
fn full_profile_preserves_real_time_without_exposing_hidden_visits() {
    use chrono::TimeZone;
    let now = Local.with_ymd_and_hms(2026, 12, 21, 9, 10, 55).single().unwrap();
    let seen = |ago| Presence::Offline { was_online: now.timestamp() as i32 - ago };
    let text = |p: &Presence| full_presence_text(p, now, false).unwrap();
    assert_eq!(text(&seen(120)), "был(а) сегодня в 9:08");
    assert_eq!(text(&seen(86400)), "был(а) вчера в 9:10");
    assert_eq!(text(&seen(172800)), "был(а) 19.12.2026 в 9:10");
    assert_eq!(full_presence_text(&seen(120), now, true).unwrap(), "был(а) сегодня в 9:08:55");
    assert_eq!(text(&Presence::Recently), "был(а) недавно");
    assert_eq!(text(&Presence::Online { expires: now.timestamp() as i32 + 30 }), "в сети");
    assert_eq!(presence_text(&seen(120), now).unwrap().0, "был(а) 2 минуты назад");
}

fn offline_text(timestamp: i64, now: DateTime<Local>) -> Option<(String, bool)> {
    if timestamp <= 0 {
        return Some(("был(а) давно".to_owned(), false));
    }
    let online = super::clock::local_time(timestamp)?;
    let elapsed = (now.timestamp() - online.timestamp()).max(0);
    let minutes = elapsed / 60;
    let text = if minutes < 1 {
        "был(а) только что".to_owned()
    } else if minutes < 60 {
        format!(
            "был(а) {minutes} {} назад",
            russian_plural(minutes, "минуту", "минуты", "минут")
        )
    } else if minutes / 60 < 12 {
        let hours = minutes / 60;
        format!(
            "был(а) {hours} {} назад",
            russian_plural(hours, "час", "часа", "часов")
        )
    } else if online.date_naive() == now.date_naive() {
        format!("был(а) сегодня в {}", online.format("%H:%M"))
    } else if online.date_naive() == now.date_naive().pred_opt()? {
        format!("был(а) вчера в {}", online.format("%H:%M"))
    } else {
        format!("был(а) {}", online.format("%d.%m.%Y"))
    };
    Some((text, false))
}

pub(super) fn russian_plural<'a>(value: i64, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    let value = value.abs();
    if (11..=14).contains(&(value % 100)) {
        many
    } else {
        match value % 10 {
            1 => one,
            2..=4 => few,
            _ => many,
        }
    }
}

pub fn format_phone(phone: &str) -> String {
    let digits: String = phone.chars().filter(char::is_ascii_digit).collect();
    if digits.len() == 11 && digits.starts_with('7') {
        format!(
            "+7 {} {} {}",
            &digits[1..4],
            &digits[4..7],
            &digits[7..11]
        )
    } else if phone.starts_with('+') {
        phone.to_owned()
    } else {
        format!("+{phone}")
    }
}

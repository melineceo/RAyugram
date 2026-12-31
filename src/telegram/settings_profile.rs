use std::path::Path;

pub(crate) mod photo;
pub(crate) mod query;

use chrono::{Local, NaiveDate};
use grammers_client::{Client, peer::User};
use grammers_tl_types as tl;
use image::{ImageDecoder, ImageReader, RgbaImage};

use super::profile::{PersonalChannel, UserBirthday, UserProfile};

#[derive(Clone, Debug)]
pub enum Change {
    Name { first: String, last: String },
    Bio(String),
    Username(String),
    Photo(photo::Upload),

    Birthday(Option<UserBirthday>),
    PersonalChannel(Option<ChannelChoice>),
}

impl Change {
    pub fn matches_current(&self, profile: &UserProfile) -> bool {
        match self {
            Self::Name { first, last } => {
                first.trim() == profile.first_name && last.trim() == profile.last_name
            }
            Self::Username(username) => {
                normalized_username(username)
                    == profile.editable_username.as_deref().unwrap_or_default()
            }
            Self::Birthday(birthday) => *birthday == profile.birthday,
            Self::PersonalChannel(choice) => choice.as_ref().map(|c|c.channel.id)
                ==profile.personal_channel.as_ref().map(|c|c.id),
            _ => false,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Name { .. } => self.request().map(drop),
            Self::Username(username) => validate_username(username),
            Self::Birthday(Some(birthday)) => validate_birthday(birthday),
            _ => Ok(()),
        }
    }

    fn request(&self) -> Result<tl::functions::account::UpdateProfile, String> {
        let mut request = tl::functions::account::UpdateProfile {
            first_name: None,
            last_name: None,
            about: None,
        };
        match self {
            Self::Name { first, last } => {
                let mut first = first.trim().to_owned();
                let mut last = last.trim().to_owned();
                if first.is_empty() {
                    std::mem::swap(&mut first, &mut last);
                }
                if first.is_empty() {
                    return Err("Введите имя.".into());
                }
                request.first_name = Some(first);
                request.last_name = Some(last);
            }
            Self::Bio(value) => request.about = Some(value.trim().into()),
            _ => unreachable!("only name and bio use account.updateProfile"),
        }
        Ok(request)
    }
}

#[derive(Clone, Debug)]
pub struct ChannelChoice {
    pub channel: PersonalChannel,
    access_hash: i64,
    pub subscribers: Option<i32>,
}

#[derive(Clone, Debug)]
pub enum Saved {
    Name {
        first: String,
        last: String,
        name: String,
    },
    Bio(String),
    Username {
        displayed: Option<String>,
        editable: Option<String>,
    },
    Photo { avatar:RgbaImage, current:Option<super::profile_photos::Item> },

    Birthday(Option<UserBirthday>),
    PersonalChannel(Option<PersonalChannel>),
}

pub async fn save(client: &Client, change: Change) -> Result<Saved, String> {
    use tl::{enums as e, functions as f, types as t};

    change.validate()?;
    match change {
        Change::Name { .. } | Change::Bio(_) => {
            let request = change.request()?;
            let raw = client
                .invoke(&request)
                .await
                .map_err(|e| super::rpc_error(&e))?;
            let user = self_user(client, raw)?;
            Ok(match request.about {
                Some(bio) => Saved::Bio(bio),
                None => Saved::Name {
                    first: user.first_name().unwrap_or_default().into(),
                    last: user.last_name().unwrap_or_default().into(),
                    name: user.full_name(),
                },
            })
        }
        Change::Username(username) => {
            let username = normalized_username(&username).to_owned();
            let raw = client
                .invoke(&f::account::UpdateUsername { username })
                .await
                .map_err(|error| match &error {
                    grammers_mtsender::InvocationError::Rpc(rpc) => match rpc.name.as_str() {
                        "USERNAME_OCCUPIED" => "Это имя пользователя уже занято.".into(),
                        "USERNAME_PURCHASE_AVAILABLE" => {
                            "Это имя пользователя можно приобрести на Fragment.".into()
                        }
                        "USERNAME_INVALID" => "Недопустимое имя пользователя.".into(),
                        _ => super::rpc_error(&error),
                    },
                    _ => super::rpc_error(&error),
                })?;
            let user = self_user(client, raw)?;
            Ok(Saved::Username {
                displayed: user.username().map(|name| format!("@{name}")),
                editable: super::profile::editable_username(&user),
            })
        }
        Change::Photo(upload) => photo::save(client,upload).await,

        Change::Birthday(birthday) => {
            let updated = client
                .invoke(&f::account::UpdateBirthday {
                    birthday: birthday.as_ref().map(|value| {
                        t::Birthday {
                            day: value.day,
                            month: value.month,
                            year: value.year,
                        }
                        .into()
                    }),
                })
                .await
                .map_err(|e| super::rpc_error(&e))?;
            if !updated {
                return Err("Telegram не подтвердил изменение даты рождения.".into());
            }
            Ok(Saved::Birthday(birthday))
        }

        Change::PersonalChannel(choice) => {
            let channel = choice.as_ref().map_or(e::InputChannel::Empty, |choice| {
                t::InputChannel {
                    channel_id: choice.channel.id,
                    access_hash: choice.access_hash,
                }
                .into()
            });
            let updated = client
                .invoke(&f::account::UpdatePersonalChannel { channel })
                .await
                .map_err(|e| super::rpc_error(&e))?;
            if !updated {
                return Err("Telegram не подтвердил изменение личного канала.".into());
            }
            Ok(Saved::PersonalChannel(choice.map(|choice| choice.channel)))
        }
    }
}

fn self_user(client: &Client, raw: tl::enums::User) -> Result<User, String> {
    let user = User::from_raw(client, raw);
    user.is_self()
        .then_some(user)
        .ok_or_else(|| "Telegram вернул другой профиль.".into())
}

fn normalized_username(value: &str) -> &str {
    let value = value.trim();
    value.strip_prefix('@').unwrap_or(value)
}

fn validate_username(value: &str) -> Result<(), String> {
    let value = normalized_username(value);
    if value.is_empty() {
        return Ok(());
    }
    if !(5..=32).contains(&value.len()) {
        return Err("Имя пользователя должно содержать от 5 до 32 символов.".into());
    }
    if !value.as_bytes()[0].is_ascii_alphabetic()
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    {
        return Err(
            "Начните имя с латинской буквы. Можно использовать цифры и знак подчёркивания.".into(),
        );
    }
    Ok(())
}

pub(super) fn validate_birthday(birthday: &UserBirthday) -> Result<(), String> {
    let today = Local::now().date_naive();
    let year = birthday.year.unwrap_or(2000);
    let date = NaiveDate::from_ymd_opt(year, birthday.month as u32, birthday.day as u32);
    if date.is_some_and(|date| birthday.year.is_none() || (year >= 1875 && date <= today)) {
        Ok(())
    } else {
        Err("Укажите допустимую дату рождения.".into())
    }
}

pub(crate) fn read_photo(path: &Path) -> Result<image::DynamicImage, String> {
    let image = read_oriented(std::fs::File::open(path)
        .map_err(|error| format!("Не удалось открыть изображение. {error}"))?)?;
    check_avatar_size(image)
}

pub(super) fn read_oriented(file: std::fs::File) -> Result<image::DynamicImage,String> {
    let mut reader = ImageReader::new(std::io::BufReader::new(file))
        .with_guessed_format()
        .map_err(|error| format!("Не удалось открыть изображение. {error}"))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|error| error.to_string())?;
    let orientation = decoder.orientation().map_err(|error| error.to_string())?;
    let mut image =
        image::DynamicImage::from_decoder(decoder).map_err(|error| error.to_string())?;
    image.apply_orientation(orientation);
    Ok(image)
}

fn check_avatar_size(image:image::DynamicImage) -> Result<image::DynamicImage,String> {
    let side = image.width().min(image.height()).min(1280);
    if side < 160 {
        return Err("Выберите изображение размером не менее 160 × 160 пикселей.".into());
    }
    Ok(image)
}




#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_saves_only_edited_fields() {
        let request = Change::Name {
            first: " ".into(),
            last: "Иван".into(),
        }
        .request()
        .unwrap();
        assert_eq!(request.first_name.as_deref(), Some("Иван"));
        assert_eq!(request.last_name.as_deref(), Some(""));
        assert_eq!(request.about, None);
        assert!(
            Change::Name {
                first: String::new(),
                last: String::new()
            }
            .request()
            .is_err()
        );
        let request = Change::Bio(String::new()).request().unwrap();
        assert_eq!(request.about.as_deref(), Some(""));
        assert_eq!((request.first_name, request.last_name), (None, None));
    }
}

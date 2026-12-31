use grammers_tl_types::enums as tl;
use serde::{Deserialize, Serialize};
use std::fmt::Write;

#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct MessageMeta {
    pub kind: Option<i32>,
    pub buttons: String,
    pub empty_original: bool,
    /// Preserve the MTProto flag separately from `Message::outgoing`, which
    /// also accounts for the display side of messages sent by the user.
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub out: Option<bool>,
    // Set by Telegram when a scheduled message has actually been delivered.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_scheduled: bool,
}

pub fn metadata(message: &tl::Message) -> MessageMeta {
    match message {
        tl::Message::Message(m) => MessageMeta {
            kind: Some(if m.rich_message.is_some() {
                36
            } else {
                media_type(m.media.as_ref(), &m.message)
            }),
            buttons: buttons(m.reply_markup.as_ref()),
            empty_original: m.message.is_empty(),
            out: Some(m.out),
            from_scheduled: m.from_scheduled,
        },
        tl::Message::Service(m) => MessageMeta {
            kind: Some(service_type(&m.action)),
            ..Default::default()
        },
        _ => Default::default(),
    }
}

fn media_type(media: Option<&tl::MessageMedia>, text: &str) -> i32 {
    use tl::MessageMedia as M;
    match media {
        None | Some(M::Empty) => {
            let mut rest = text.trim_start();
            while !rest.is_empty() {
                let Some(found) = crate::ui::emoji_panel::emoji::find(rest) else {
                    return 0;
                };
                rest = rest[usize::from(found.byte_len)..].trim_start();
            }
            19
        }
        Some(M::Document(d)) => {
            if let Some(tl::Document::Document(doc)) = &d.document {
                document_type(doc)
            } else if d.round {
                5
            } else if d.voice {
                2
            } else if d.video {
                3
            } else {
                9
            }
        }
        Some(M::Photo(_)) => 1,
        Some(M::Geo(_) | M::Venue(_) | M::GeoLive(_)) => 4,
        Some(M::Contact(_)) => 12,
        Some(M::Poll(_) | M::ToDo(_)) => 17,
        Some(M::Dice(_)) => 15,
        Some(M::Story(s)) => {
            if s.via_mention {
                24
            } else {
                23
            }
        }
        Some(M::Giveaway(_)) => 26,
        Some(M::GiveawayResults(_)) => 28,
        Some(M::PaidMedia(_)) => 29,
        Some(M::Invoice(i))
            if matches!(i.extended_media, Some(tl::MessageExtendedMedia::Preview(_))) =>
        {
            20
        }
        _ => 0,
    }
}

fn document_type(doc: &grammers_tl_types::types::Document) -> i32 {
    use tl::DocumentAttribute as A;
    let mut kind = 9;
    let mut video_sticker = false;
    for attr in &doc.attributes {
        match attr {
            A::Animated if matches!(kind, 9 | 3) || (kind == 13 && !video_sticker) => kind = 8,
            A::Sticker(_) | A::CustomEmoji(_) if matches!(kind, 9 | 3) => {
                video_sticker = kind == 3;
                kind = 13;
            }
            A::Video(v) if kind == 9 => kind = if v.round_message { 5 } else { 3 },
            A::Video(_) if kind == 13 => video_sticker = true,
            A::Audio(a) if kind == 9 => kind = if a.voice { 2 } else { 14 },
            _ => {}
        }
    }
    match (kind, doc.mime_type.as_str()) {
        (9, "image/gif") => 8,
        (9, "video/webm" | "application/x-tgsticker") => 13,
        _ => kind,
    }
}

fn service_type(action: &tl::MessageAction) -> i32 {
    use tl::MessageAction as A;
    match action {
        A::PhoneCall(_) => 16,
        A::ChatEditPhoto(p) if matches!(p.photo, tl::Photo::Photo(_)) => 11,
        A::SuggestProfilePhoto(p) if matches!(p.photo, tl::Photo::Photo(_)) => 21,
        A::SetChatWallPaper(p) if !p.same => 22,
        A::GiftPremium(_) => 18,
        A::GiftCode(g) => {
            if matches!(g.boost_peer, Some(tl::Peer::Channel(_))) {
                25
            } else {
                18
            }
        }
        A::GiftStars(_)
        | A::StarGift(_)
        | A::StarGiftUnique(_)
        | A::GiftTon(_)
        | A::PrizeStars(_) => 30,
        A::SetChatTheme(t) if matches!(t.theme, tl::ChatTheme::UniqueGift(_)) => 31,
        A::SuggestBirthday(_) => 32,
        A::StarGiftPurchaseOffer(g) if matches!(g.gift, tl::StarGift::Unique(_)) => 33,
        A::StarGiftPurchaseOfferDeclined(_) => 34,
        A::NoForwardsRequest(_) => 35,
        A::ChangeCommunity(c) if c.community_id.is_some() => 37,
        A::GiveawayResults(_) => 28,
        _ => 10,
    }
}

fn buttons(markup: Option<&tl::ReplyMarkup>) -> String {
    let mut out = String::new();
    match markup {
        Some(tl::ReplyMarkup::ReplyInlineMarkup(markup)) => {
            use tl::InlineButtonType as I;
            for tl::KeyboardInlineButtonRow::Row(row) in &markup.rows {
                for tl::KeyboardInlineButton::Button(b) in &row.buttons {
                    let data: std::borrow::Cow<'_, str> = match &b.r#type {
                        I::Url(x) => (&x.url).into(),
                        I::UrlAuth(x) => (&x.url).into(),
                        I::WebView(x) => (&x.url).into(),
                        I::SwitchInline(x) => (&x.query).into(),
                        I::Callback(x) => String::from_utf8_lossy(&x.data),
                        I::UserProfile(x) => x.user_id.to_string().into(),
                        I::Copy(x) => (&x.copy_text).into(),
                        I::Disabled | I::Buy | I::Game => "".into(),
                        I::InputInlineButtonTypeUrlAuth(_)
                        | I::InputInlineButtonTypeUserProfile(_) => continue,
                    };
                    let _ = writeln!(out, "<button>{} {data}</button>", b.text);
                }
            }
        }
        Some(tl::ReplyMarkup::ReplyKeyboardMarkup(markup)) => {
            for tl::KeyboardButtonRow::Row(row) in &markup.rows {
                for tl::KeyboardButton::Button(b) in &row.buttons {
                    let data = match &b.r#type {
                        tl::ButtonType::SimpleWebView(x) => &x.url,
                        tl::ButtonType::RequestPoll(p) => match p.quiz {
                            Some(true) => "\u{1}",
                            Some(false) => "\0",
                            None => "",
                        },
                        tl::ButtonType::InputButtonTypeRequestPeer(_) => continue,
                        _ => "",
                    };
                    let _ = writeln!(out, "<button>{} {data}</button>", b.text);
                }
            }
        }
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_tl_types::types;

    #[test]
    fn filter_metadata_distinguishes_plain_emoji_and_service_variants() {
        assert_eq!(media_type(None, "  😀 😀 😀 😀 "), 19);
        assert_eq!(media_type(None, "😀!"), 0);
        assert_eq!(
            service_type(
                &types::MessageActionChangeCommunity {
                    community_id: Some(42)
                }
                .into()
            ),
            37
        );
        assert_eq!(
            service_type(&types::MessageActionChangeCommunity { community_id: None }.into()),
            10
        );
        assert_eq!(
            service_type(
                &types::MessageActionSuggestProfilePhoto {
                    photo: types::PhotoEmpty { id: 0 }.into()
                }
                .into()
            ),
            10
        );
        assert_eq!(
            service_type(
                &types::MessageActionGiveawayResults {
                    stars: false,
                    winners_count: 3,
                    unclaimed_count: 0
                }
                .into()
            ),
            28
        );
    }
}

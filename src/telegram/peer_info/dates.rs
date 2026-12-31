//! Profile calendar. No inline query during profile loading. Only the calendar
//! action requests a date. An inline result is data, never a message to send.
use super::*;
use chrono::{Local, NaiveDate, TimeZone};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Meaning {
    Joined,
    Created,
    Approximate,
    Earlier,
    Later,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Date {
    pub(crate) day: NaiveDate,
    pub(crate) meaning: Meaning,
}

pub(super) fn peer_dc(home: Option<i32>, stats: Option<i32>, photo: Option<i32>) -> Option<i32> {
    stats
        .filter(|&dc| dc > 0 && Some(dc) != home)
        .or_else(|| photo.filter(|&dc| dc > 0))
}

fn date(unix: i32, meaning: Meaning) -> Option<Date> {
    if unix <= 0 {
        return None;
    }
    let day = Local
        .timestamp_opt(i64::from(unix), 0)
        .single()?
        .date_naive();
    Some(Date { day, meaning })
}

pub(crate) fn creation(unix: Option<i32>) -> Option<Date> {
    date(unix?, Meaning::Created)
}

fn parse(text: &str) -> Option<Date> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let day = NaiveDate::parse_from_str(value["date"].as_str()?, "%d.%m.%Y").ok()?;
    let meaning = match value["flag"].as_str()? {
        "EXACT" | "INTERPOLATED" => Meaning::Approximate,
        "LT" => Meaning::Earlier,
        "ET" => Meaning::Later,
        _ => return None,
    };
    Some(Date { day, meaning })
}

pub(crate) fn service(account: i64) -> (i64, &'static str) {
    if crate::ayu::badges::supporting_account(account) {
        (8_083_294_286, "exteraAuthBot")
    } else {
        (6_247_153_446, "ayugrambot")
    }
}

fn inline_query(bot: t::InputUser, target: i64) -> f::messages::GetInlineBotResults {
    f::messages::GetInlineBotResults {
        bot: bot.into(),
        peer: e::InputPeer::Empty,
        geo_point: None,
        query: format!("regdate {target}"),
        offset: String::new(),
    }
}

async fn registration(client: &Client, account: i64, target: i64) -> anyhow::Result<Option<Date>> {
    anyhow::ensure!(target > 0 && target % 1000 != 0 && account > 0);
    let (id, username) = service(account);
    let Some(Peer::User(bot)) = client.resolve_username(username).await? else {
        return Ok(None);
    };
    let e::User::User(raw) = bot.raw else {
        return Ok(None);
    };
    // Never disclose a query to a different owner of a reassigned username.
    anyhow::ensure!(raw.id == id && raw.bot && !raw.deleted && !raw.min);
    let Some(access_hash) = raw.access_hash else {
        return Ok(None);
    };
    let query = inline_query(
        t::InputUser {
            user_id: id,
            access_hash,
        },
        target,
    );
    let e::messages::BotResults::Results(results) = client.invoke(&query).await?;
    Ok(results.results.into_iter().find_map(|row| {
        let message = match row {
            e::BotInlineResult::Result(m) => m.send_message,
            e::BotInlineResult::BotInlineMediaResult(m) => m.send_message,
        };
        if let e::BotInlineMessage::Text(t) = message {
            parse(&t.message)
        } else {
            None
        }
    }))
}

pub(super) async fn lookup(
    client: &Client,
    peer: PeerRef,
    account: i64,
    created: Option<i32>,
) -> anyhow::Result<Option<Date>> {
    match peer.id.kind() {
        PeerKind::User => registration(client, account, peer.id.bare_id_unchecked()).await,
        PeerKind::Chat => Ok(creation(created)),
        PeerKind::Channel => {
            let get = f::channels::GetParticipant {
                channel: peer.into(),
                participant: e::InputPeer::PeerSelf,
            };
            use e::ChannelParticipant as P;
            let joined = match client.invoke(&get).await {
                Ok(e::channels::ChannelParticipant::Participant(data)) => match data.participant {
                    P::ParticipantSelf(v) if v.user_id == account => Some(v.date),
                    P::Admin(v) if v.user_id == account => Some(v.date),
                    P::Creator(v) if v.user_id == account => created,
                    _ => None,
                },
                Err(_) => None,
            };
            Ok(joined
                .and_then(|n| date(n, Meaning::Joined))
                .or_else(|| creation(created)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_dc_uses_the_profile_photo_and_never_the_main_session_dc() {
        assert_eq!(peer_dc(Some(2), Some(2), None), None);
        assert_eq!(peer_dc(Some(2), Some(2), Some(4)), Some(4));
        assert_eq!(peer_dc(Some(2), Some(4), Some(5)), Some(4));
        assert_eq!(peer_dc(Some(2), Some(0), Some(2)), Some(2));
    }

    #[test]
    fn inline_request_omits_chat_and_location_and_parses_only_known_flags() {
        let query = inline_query(
            t::InputUser {
                user_id: 42,
                access_hash: 7,
            },
            99,
        );
        assert!(matches!(query.peer, e::InputPeer::Empty));
        assert!(query.geo_point.is_none() && query.offset.is_empty());
        assert_eq!(query.query, "regdate 99");
        for (flag, meaning) in [
            ("EXACT", Meaning::Approximate),
            ("INTERPOLATED", Meaning::Approximate),
            ("LT", Meaning::Earlier),
            ("ET", Meaning::Later),
        ] {
            let raw = serde_json::json!({"date":"29.02.2024","flag":flag});
            let d = parse(&raw.to_string()).unwrap();
            assert_eq!(d.meaning, meaning);
            assert_eq!(d.day, NaiveDate::from_ymd_opt(2024, 2, 29).unwrap());
        }
        for value in [
            "failed",
            r#"{"date":"31.02.2024","flag":"EXACT"}"#,
            r#"{"date":"29.02.2024","flag":"unknown"}"#,
        ] {
            assert!(parse(value).is_none());
        }
    }
}

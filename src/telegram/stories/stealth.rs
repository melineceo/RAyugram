//! Telegram Premium story privacy state, independent of AyuGram's ghost mode.
use super::*;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Mode {
    pub active_until: i64,
    pub cooldown_until: i64,
}

impl From<&tl::enums::StoriesStealthMode> for Mode {
    fn from(value: &tl::enums::StoriesStealthMode) -> Self {
        let tl::enums::StoriesStealthMode::Mode(mode) = value;
        Self {
            active_until: i64::from(mode.active_until_date.unwrap_or(0)),
            cooldown_until: i64::from(mode.cooldown_until_date.unwrap_or(0)),
        }
    }
}

fn request() -> tl::functions::stories::ActivateStealthMode {
    tl::functions::stories::ActivateStealthMode {
        past: true,
        future: true,
    }
}

fn from_updates(response: &tl::enums::Updates) -> Option<Mode> {
    use tl::enums::{Update, Updates};
    let changes: &[Update] = match response {
        Updates::UpdateShort(one) => std::slice::from_ref(&one.update),
        Updates::Updates(batch) => &batch.updates,
        Updates::Combined(batch) => &batch.updates,
        _ => return None,
    };
    changes.iter().rev().find_map(|change| match change {
        Update::StoriesStealthMode(update) => Some(Mode::from(&update.stealth_mode)),
        _ => None,
    })
}

// A request can wait for peer resolution or a network reconnect after the
// viewer has closed. Recheck the server deadline immediately before dispatch.
// Do not start an anonymous receipt in the last second of the interval.
pub(in crate::telegram) fn read_budget(
    until: Option<i64>,
    now: i64,
) -> Option<std::time::Duration> {
    let seconds = until.map_or(20, |t| t.saturating_sub(now).saturating_sub(1).min(20));
    (seconds > 0).then(|| std::time::Duration::from_secs(seconds as u64))
}

pub(in crate::telegram) async fn activate(client: &Client) -> Result<Mode> {
    let changes = client.invoke(&request()).await?;
    if let Some(mode) = from_updates(&changes) {
        return Ok(mode);
    }
    // An empty Updates or UpdatesTooLong is not proof of activation.
    let list = client
        .invoke(&tl::functions::stories::GetAllStories {
            next: false,
            hidden: false,
            state: None,
        })
        .await?;
    let raw = match list {
        tl::enums::stories::AllStories::Stories(list) => list.stealth_mode,
        tl::enums::stories::AllStories::NotModified(list) => list.stealth_mode,
    };
    Ok(Mode::from(&raw))
}

#[test]
fn activation_uses_both_intervals_and_the_last_server_deadlines() {
    let flags = request();
    assert!(flags.past && flags.future);
    let change = |active, cooldown| {
        tl::types::UpdateStoriesStealthMode {
            stealth_mode: tl::types::StoriesStealthMode {
                active_until_date: active,
                cooldown_until_date: cooldown,
            }
            .into(),
        }
        .into()
    };
    let batch = tl::types::Updates {
        updates: vec![change(Some(8), None), change(Some(1500), Some(3600))],
        users: vec![],
        chats: vec![],
        date: 1,
        seq: 2,
    };
    assert_eq!(
        from_updates(&batch.into()),
        Some(Mode {
            active_until: 1500,
            cooldown_until: 3600
        })
    );
    let short = tl::types::UpdateShort {
        update: change(None, Some(1400)),
        date: 1,
    };
    assert_eq!(
        from_updates(&short.into()),
        Some(Mode {
            active_until: 0,
            cooldown_until: 1400
        })
    );
    assert_eq!(from_updates(&tl::enums::Updates::TooLong), None);
}

#[test]
fn the_read_request_must_fit_in_the_remaining_interval() {
    assert_eq!(read_budget(None, 100).unwrap().as_secs(), 20);
    assert_eq!(read_budget(Some(200), 100).unwrap().as_secs(), 20);
    assert_eq!(read_budget(Some(105), 100).unwrap().as_secs(), 4);
    assert!(read_budget(Some(101), 100).is_none());
    assert!(read_budget(Some(95), 100).is_none());
    assert!(read_budget(Some(0), 100).is_none());
}

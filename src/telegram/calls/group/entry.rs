//! Calls::Group::ChooseJoinAsProcess separates scheduling, first entry,
//! and a return to an existing call. Validate again after any picker.
use super::*;

pub(super) fn room(
    request: &Target,
    handle: Option<&e::InputGroupCall>,
    manager: bool,
) -> Result<Option<i64>> {
    let Target::Group {
        create,
        expected,
        schedule,
        ..
    } = request
    else {
        bail!("Чат недоступен")
    };
    if *create {
        // A different administrator may have started a call while we were
        // picking a date. A request to schedule must never become a live join.
        ensure!(manager, "Недостаточно прав");
        ensure!(
            handle.is_none() && expected.is_none(),
            "В этом чате уже есть видеочат"
        );
        return Ok(None);
    }
    let Some(e::InputGroupCall::Call(call)) = handle else {
        bail!("Видеочат завершён")
    };
    ensure!(
        schedule.is_none() && expected.is_none_or(|id| id == call.id),
        "Видеочат завершён"
    );
    Ok(Some(call.id))
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Identity {
    Ask(i64),
    Use(i64),
}

pub(super) fn identity(
    request: &Target,
    ids: &[i64],
    owner: i64,
    previous: Option<i64>,
    confirm_personal: bool,
) -> Result<Identity> {
    let Target::Group {
        id,
        create,
        join_as,
        schedule,
        ..
    } = *request
    else {
        bail!("Чат недоступен")
    };
    if let Some(selected) = join_as {
        ensure!(ids.contains(&selected), "Этот профиль недоступен");
        return Ok(Identity::Use(selected));
    }
    let (selected, ask) = default_alias(ids, owner, previous, !create)
        .context("Нет доступных участников для входа")?;
    if create && schedule.is_some() {
        // The direct schedule action uses the channel/group itself. A basic
        // group may only allow the personal account. Do not silently fall back
        // from an anonymous identity to a personal account.
        if ids.contains(&id) {
            return Ok(Identity::Use(id));
        }
        if !confirm_personal && ids == [owner] {
            return Ok(Identity::Use(owner));
        }
    }
    let personal = selected == owner && confirm_personal && previous != Some(owner);
    Ok(if create || ask || personal {
        Identity::Ask(selected)
    } else {
        Identity::Use(selected)
    })
}

// As in CreateOrJoinConfirmation, even an administrator without the right
// to manage calls may need a warning before exposing their personal profile.
pub(super) fn confirm_personal(channel: &t::Channel) -> bool {
    (channel.megagroup
        && channel
            .admin_rights
            .as_ref()
            .is_some_and(|e::ChatAdminRights::Rights(r)| r.anonymous))
        || (channel.broadcast && (channel.creator || channel.admin_rights.is_some()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use Identity::{Ask, Use};

    const ME: i64 = 3;
    const CHAT: i64 = -1_000_000_000_004;

    fn request(create: bool, schedule: Option<i32>, join_as: Option<i64>) -> Target {
        Target::Group {
            id: CHAT,
            broadcast: false,
            create,
            schedule,
            join_as,
            expected: (!create).then_some(101),
            title: None,
        }
    }

    #[test]
    fn direct_schedule_uses_the_chat_and_preserves_an_explicit_choice() -> Result<()> {
        let planned = request(true, Some(100), None);
        assert_eq!(
            identity(&planned, &[ME, CHAT], ME, Some(ME), true)?,
            Use(CHAT)
        );
        assert_eq!(identity(&planned, &[ME], ME, None, false)?, Use(ME));
        assert_eq!(identity(&planned, &[ME], ME, None, true)?, Ask(ME));
        assert_eq!(identity(&planned, &[ME, -15], ME, None, false)?, Ask(ME));
        let chosen = request(true, Some(100), Some(ME));
        assert_eq!(identity(&chosen, &[ME, CHAT], ME, None, true)?, Use(ME));
        assert!(identity(&chosen, &[CHAT], ME, None, true).is_err());
        assert_eq!(
            identity(&request(true, None, None), &[ME], ME, Some(ME), false)?,
            Ask(ME)
        );
        Ok(())
    }

    #[test]
    fn anonymous_admin_must_confirm_first_personal_entry_but_not_a_return() -> Result<()> {
        let join = request(false, None, None);
        assert_eq!(identity(&join, &[ME], ME, None, true)?, Ask(ME));
        assert_eq!(identity(&join, &[ME], ME, Some(CHAT), true)?, Ask(ME));
        assert_eq!(identity(&join, &[ME], ME, Some(ME), true)?, Use(ME));
        assert_eq!(
            identity(&join, &[ME, CHAT], ME, Some(CHAT), true)?,
            Use(CHAT)
        );
        assert_eq!(identity(&join, &[ME, CHAT], ME, None, false)?, Ask(ME));
        assert_eq!(identity(&join, &[ME], ME, None, false)?, Use(ME));
        assert_eq!(
            identity(&request(false, None, Some(ME)), &[ME], ME, None, true)?,
            Use(ME)
        );
        Ok(())
    }

    #[test]
    fn permissions_and_room_must_still_match_after_opening_a_picker() -> Result<()> {
        let same = t::InputGroupCall {
            id: 101,
            access_hash: 9,
        }
        .into();
        let replacement = t::InputGroupCall {
            id: 102,
            access_hash: 8,
        }
        .into();
        let join = request(false, None, Some(ME));
        assert_eq!(room(&join, Some(&same), false)?, Some(101));
        assert!(room(&join, Some(&replacement), true).is_err());
        assert!(room(&join, None, true).is_err());
        for scheduled in [None, Some(90)] {
            let create = request(true, scheduled, None);
            assert_eq!(room(&create, None, true)?, None);
            assert!(room(&create, None, false).is_err());
            assert!(room(&create, Some(&same), true).is_err());
        }
        assert!(room(&request(false, Some(90), None), Some(&same), true).is_err());
        Ok(())
    }
}

//! The block action in a human user's profile is different from stopping a bot.
use super::*;
use anyhow::{Context, Result, ensure};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct State {
    pub id: i64,
    pub name: String,
    pub blocked: bool,
    pub report_spam: bool,
}

impl State {
    pub(super) fn read(user: &e::User, full: &t::UserFull) -> Option<Self> {
        let e::User::User(user) = user else {
            return None;
        };
        if user.id != full.id
            || user.id <= 0
            || user.is_self
            || user.bot
            || user.support
            || user.deleted
            || user.min
            || matches!(user.id, 489000 | 1271266957 | 777000)
        {
            return None;
        }
        let e::PeerSettings::Settings(settings) = &full.settings;
        let name = user
            .first_name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or(user.last_name.as_deref())
            .unwrap_or_default();
        Some(Self {
            id: user.id,
            name: name.to_owned(),
            blocked: full.blocked,
            report_spam: settings.report_spam,
        })
    }

    // The peer may have changed while the confirmation dialog was shown.
    fn accepts(&self, account: i64, target: i64, block: bool, report: bool) -> bool {
        self.id == target
            && target != account
            && self.blocked != block
            && (!report || (block && self.report_spam))
    }
}

pub(in crate::telegram) async fn change(
    client: &Client,
    peer: PeerRef,
    account: i64,
    block: bool,
    report: bool,
) -> Result<super::super::history_menu::Reply> {
    let target = peer
        .id
        .bot_api_dialog_id()
        .context("Пользователь недоступен")?;
    ensure!(target > 0 && target != account, "Пользователь недоступен");
    let e::users::UserFull::Full(data) = client
        .invoke(&f::users::GetFullUser { id: peer.into() })
        .await?;
    let e::UserFull::Full(full) = data.full_user;
    let state = data
        .users
        .iter()
        .find_map(|u| State::read(u, &full))
        .context("Действие недоступно")?;
    ensure!(
        state.accepts(account, target, block, report),
        "Данные изменились. Откройте профиль заново."
    );
    bot::set_blocked(client, peer, block, false).await?;
    // A failure of the optional second RPC must not revert the first result.
    let error = if report {
        match client
            .invoke(&f::messages::ReportSpam { peer: peer.into() })
            .await
        {
            Ok(true) => None,
            Ok(false) => Some("Не удалось отправить жалобу".to_owned()),
            Err(err) => Some(format!("Не удалось отправить жалобу: {err}")),
        }
    } else {
        None
    };
    Ok(super::super::history_menu::Reply::ProfileBlocked {
        blocked: block,
        error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_block_another_account_or_silently_add_a_report() {
        let mut target = State {
            id: 42,
            name: "Имя".into(),
            blocked: false,
            report_spam: false,
        };
        assert!(target.accepts(1, 42, true, false));
        assert!(!target.accepts(42, 42, true, false));
        assert!(!target.accepts(1, 43, true, false));
        assert!(!target.accepts(1, 42, true, true));
        target.report_spam = true;
        assert!(target.accepts(1, 42, true, true));
        assert!(target.accepts(1, 42, true, false));
        target.blocked = true;
        assert!(!target.accepts(1, 42, true, false));
        assert!(!target.accepts(1, 42, false, true));
        assert!(target.accepts(1, 42, false, false));
    }
}

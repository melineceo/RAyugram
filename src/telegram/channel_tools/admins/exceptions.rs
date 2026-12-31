//! ParticipantsBoxController::Restricted and SaveRestrictedCallback.
use super::*;
use crate::telegram::group_admin;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Exception {
    pub removed: bool,
    pub bans: Bans,
    pub until: i32,
    pub since: i32,
    pub by: i64,
}

#[derive(Clone, Debug)]
pub struct Restriction {
    pub user: PeerRef,
    pub previous: Role,
    pub exception: Option<Exception>,
    pub outside: bool,
    pub defaults: Bans,
    pub bans: Bans,
    pub until: i32,
    pub tag: Option<String>,
}

fn guest(id: i64) -> Membership {
    Membership {
        id,
        role: Role::Member(String::new()),
        can_edit: false,
        promoted_by: None,
        invited_by: None,
        exception: None,
        outside: true,
    }
}

pub(super) async fn outside(client: &Client, user: PeerRef) -> Result<Participant> {
    let peer = client.resolve_peer(user).await?;
    ensure!(peer.id() == user.id, "Пользователь недоступен");
    guest(user.id.bare_id_unchecked())
        .with_user(&[peer], false)
        .await
        .context("Пользователь недоступен")
}

pub(super) async fn extend(
    client: &Client,
    page: &mut Loaded,
    list: &List,
    offset: i32,
) -> Result<()> {
    let List::Candidates(query) = list else {
        return Ok(());
    };
    if query.is_empty() || offset != 0 {
        return Ok(());
    }
    let super::super::Page::Admins(Page::Participants { rows, .. }) = &mut page.page else {
        return Ok(());
    };
    // User search may find an account outside the group. Its actual role
    // must then be fetched separately before presenting the rights editor.
    let peers = match group_admin::search_invitees(client, query).await {
        Ok(list) => list,
        Err(_) if !rows.is_empty() => return Ok(()),
        Err(err) => return Err(err),
    };
    for peer in &peers {
        let Some(id) = peer.id().bare_id() else {
            continue;
        };
        if rows.iter().any(|r| r.id == id) {
            continue;
        }
        if let Some(row) = guest(id).with_user(&peers, false).await {
            rows.push(row);
        }
    }
    page.peers.extend(peers);
    Ok(())
}

impl Restriction {
    // Fail closed if another administrator changed this participant, the
    // group's defaults or our authority while the editor was open.
    pub(super) fn validate(
        &self,
        access: Access,
        now: &Participant,
        time: i64,
    ) -> Result<Option<t::ChatBannedRights>> {
        ensure!(
            access.exceptions()
                && access.can_restrict(now)
                && now.reference.is_some_and(|u| u.id == self.user.id)
                && self.previous == now.role
                && self.outside == now.outside
                && now.exception.is_none_or(|e| !e.removed)
                && self.exception == now.exception
                && self.defaults == access.defaults,
            "Права участника изменились"
        );
        ensure!(
            self.bans.contains(access.defaults),
            "Это действие запрещено для всей группы"
        );
        if let Some(tag) = &self.tag {
            ensure!(
                access.can_tag(now)
                    && !now.outside
                    && tag.encode_utf16().count() <= 16
                    && !tag.chars().any(char::is_control),
                "Нельзя изменить тег участника"
            );
        }
        // Merely opening and saving the editor must never convert a regular
        // group to a supergroup or demote an administrator.
        let clear = self.bans == self.defaults;
        if clear && now.exception.is_none() {
            return Ok(None);
        }
        if now.exception.is_some_and(|old| {
            old.bans.merge(self.defaults) == self.bans && old.until == self.until
        }) && !clear
        {
            return Ok(None);
        }
        let mut raw = group_admin::unrestricted();
        if !clear {
            ensure!(
                self.until == 0
                    || (i64::from(self.until) > time
                        && i64::from(self.until) <= time + 366 * 86400)
                    || now.exception.is_some_and(|old| old.until == self.until),
                "Укажите срок действия ограничений"
            );
            self.bans.write(&mut raw);
            raw.until_date = self.until;
        }
        Ok(Some(raw))
    }
}

pub(super) async fn save(client: &Client, peer: PeerRef, edit: Restriction) -> Result<Loaded> {
    let user = edit.user;
    let (access, person) = lookup(client, peer, user, edit.outside).await?;
    let request = edit.validate(access, &person, chrono::Utc::now().timestamp())?;
    let changed_rank = edit
        .tag
        .as_deref()
        .filter(|&rank| rank != person.role.rank());
    let apply = |channel: PeerRef| async move {
        if let Some(bans) = request {
            client
                .invoke(&f::channels::EditBanned {
                    channel: channel.into(),
                    participant: user.into(),
                    banned_rights: bans.into(),
                })
                .await?;
        }
        if let Some(rank) = changed_rank {
            save_rank(client, channel, user, person.role.rank(), rank).await?;
        }
        Ok::<_, anyhow::Error>(())
    };
    if access.basic && edit.bans != edit.defaults {
        let (group, channel) =
            crate::telegram::channel_settings::basic::upgrade(client, peer).await?;
        let error = apply(channel).await.err().map(|e| format!("{e:#}"));
        return Ok(Loaded {
            peers: vec![group.clone()],
            page: super::super::Page::Settings(crate::telegram::channel_settings::Page::Migrated {
                group,
                error,
            }),
        });
    }
    apply(peer).await?;
    Ok(super::super::Page::Admins(Page::Saved).into())
}

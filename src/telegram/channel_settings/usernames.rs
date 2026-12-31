//! Public links in EditPeerTypeBox. Ordering is local until the main form is
//! saved. Confirming a visibility change commits the current order immediately.
use super::*;

#[derive(Clone, Debug, Default)]
pub struct List {
    pub names: Vec<t::Username>,
    pub private: bool,
}

impl List {
    pub(super) fn parse(channel: &t::Channel) -> (String, Self) {
        let names = channel
            .usernames
            .iter()
            .flatten()
            .map(|e::Username::Username(u)| u.clone())
            .collect::<Vec<_>>();
        // With multiple usernames the first public link isn't necessarily
        // editable. Never put a collectible in the UpdateUsername field.
        let editable = if names.is_empty() {
            channel.username.clone().unwrap_or_default()
        } else {
            names
                .iter()
                .find(|u| u.editable)
                .map(|u| u.username.clone())
                .unwrap_or_default()
        };
        (
            editable,
            Self {
                names,
                private: false,
            },
        )
    }

    pub fn has_other(&self) -> bool {
        self.names.iter().any(|u| u.active && !u.editable)
    }

    fn active(&self) -> Vec<String> {
        self.names
            .iter()
            .filter(|u| u.active)
            .map(|u| u.username.clone())
            .collect()
    }

    pub fn toggle(&self, draft: &Self, username: String, active: bool) -> Toggle {
        Toggle {
            order: Order {
                previous: self.active(),
                desired: draft.active(),
                private: false,
            },
            username,
            active,
        }
    }
}

impl Manage {
    pub fn public_link(&self) -> Option<&str> {
        if self.usernames.private {
            return None;
        }
        let name = self.public_name.trim();
        self.usernames
            .names
            .iter()
            .filter(|n| n.active)
            .find_map(|n| {
                if n.editable {
                    (!name.is_empty()).then_some(name)
                } else {
                    Some(n.username.as_str())
                }
            })
            .or_else(|| (!name.is_empty()).then_some(name))
    }
}

#[derive(Clone, Debug)]
pub struct Order {
    previous: Vec<String>,
    desired: Vec<String>,
    private: bool,
}

#[derive(Clone, Debug)]
pub struct Toggle {
    order: Order,
    username: String,
    active: bool,
}

#[derive(Clone, Debug)]
pub struct Updated {
    pub names: List,
    pub editable: String,
    pub error: Option<String>,
}

enum Plan {
    Same,
    Reorder(f::channels::ReorderUsernames),
    Private(f::channels::DeactivateAllUsernames),
}

impl Order {
    pub(super) fn between(before: &List, after: &List) -> Option<Self> {
        let previous = before.active();
        let desired = if after.private {
            if !before.has_other() {
                return None;
            }
            Vec::new()
        } else {
            after.active()
        };
        (previous != desired).then_some(Self {
            previous,
            desired,
            private: after.private,
        })
    }

    fn plan(&self, peer: PeerRef, creator: bool, current: &List) -> Result<Plan> {
        ensure!(
            creator && peer.id.kind() == PeerKind::Channel,
            "У вас нет прав для изменения ссылок"
        );
        let active = current.active();
        if self.private && self.desired.is_empty() && !current.has_other() {
            return Ok(Plan::Same);
        }
        if !self.private && active == self.desired {
            return Ok(Plan::Same);
        }
        ensure!(
            active == self.previous,
            "Список ссылок изменился. Откройте его заново."
        );
        if self.private {
            ensure!(
                self.desired.is_empty(),
                "У частного канала нет публичных ссылок"
            );
            return Ok(Plan::Private(f::channels::DeactivateAllUsernames {
                channel: peer.into(),
            }));
        }
        ensure!(
            active.len() == self.desired.len()
                && self
                    .desired
                    .iter()
                    .enumerate()
                    .all(|(i, name)| active.contains(name) && !self.desired[..i].contains(name)),
            "Список ссылок изменился. Откройте его заново."
        );
        Ok(Plan::Reorder(f::channels::ReorderUsernames {
            channel: peer.into(),
            order: self.desired.clone(),
        }))
    }

    pub(super) fn check(&self, current: &Manage, new_name: Option<&str>) -> Result<()> {
        if self.private {
            ensure!(
                new_name.unwrap_or(&current.public_name).is_empty(),
                "У частного канала нет публичных ссылок"
            );
        }
        self.plan(
            current.peer,
            current.creator && current.edit_type,
            &current.usernames,
        )?;
        Ok(())
    }

    pub(super) async fn save(&self, client: &Client, current: &Manage) -> Result<()> {
        self.plan(
            current.peer,
            current.creator && current.edit_type,
            &current.usernames,
        )?
        .apply(client)
        .await
    }
}

impl Plan {
    async fn apply(self, client: &Client) -> Result<()> {
        let ok = match self {
            Self::Same => return Ok(()),
            Self::Reorder(request) => client.invoke(&request).await?,
            Self::Private(request) => client.invoke(&request).await?,
        };
        ensure!(ok, "Telegram не сохранил список ссылок");
        Ok(())
    }
}

impl Toggle {
    fn requests(
        &self,
        peer: PeerRef,
        creator: bool,
        current: &List,
    ) -> Result<(Plan, f::channels::ToggleUsername)> {
        ensure!(
            !self.order.private
                && current.names.iter().any(|u| u.username == self.username
                    && !u.editable
                    && !u.expired
                    && u.active != self.active),
            "Нельзя изменить доступность этой ссылки"
        );
        Ok((
            self.order.plan(peer, creator, current)?,
            f::channels::ToggleUsername {
                channel: peer.into(),
                username: self.username.clone(),
                active: self.active,
            },
        ))
    }

    async fn apply(&self, client: &Client, before: &Manage) -> Result<()> {
        let (order, toggle) = self.requests(
            before.peer,
            before.creator && before.edit_type,
            &before.usernames,
        )?;
        order.apply(client).await?;
        ensure!(
            client.invoke(&toggle).await?,
            "Telegram не изменил доступность ссылки"
        );
        Ok(())
    }
}

pub(super) async fn toggle(client: &Client, peer: PeerRef, request: Toggle) -> Result<Page> {
    let before = manage(client, peer).await?;
    ensure!(
        before.edit_type && before.creator,
        "У вас нет прав для изменения ссылок"
    );
    let error = request
        .apply(client, &before)
        .await
        .err()
        .map(|err| format!("{err:#}"));
    // Reorder and toggle are separate RPCs. Even on error one may have succeeded.
    let after = manage(client, peer).await?;
    ensure!(
        after.edit_type && after.creator,
        "У вас нет прав для изменения ссылок"
    );
    Ok(Page::Usernames(Updated {
        names: after.usernames,
        editable: after.public_name,
        error,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_session::types::PeerAuth;

    fn peer() -> PeerRef {
        PeerRef {
            id: PeerId::channel_unchecked(42),
            auth: PeerAuth::default(),
        }
    }
    fn name(label: &str, active: bool, editable: bool) -> t::Username {
        t::Username {
            username: label.into(),
            active,
            editable,
            expired: false,
            deletable: false,
        }
    }
    fn sample() -> List {
        List {
            names: vec![
                name("auction", true, false),
                name("primary", true, true),
                name("other", false, false),
            ],
            private: false,
        }
    }

    #[test]
    fn uses_the_editable_field_even_when_it_is_not_the_first_active_address() {
        let mut c = crate::telegram::channel_tools::rights_tests::channel();
        c.username = Some("auction".into());
        c.usernames = Some(
            sample()
                .names
                .into_iter()
                .map(e::Username::Username)
                .collect(),
        );
        let (editable, list) = List::parse(&c);
        assert_eq!(editable, "primary");
        assert_eq!(list.active(), ["auction", "primary"]);
        c.usernames.as_mut().unwrap().remove(1);
        assert_eq!(List::parse(&c).0, "");
        c.usernames = None;
        assert_eq!(List::parse(&c).0, "auction");
    }

    #[test]
    fn drag_and_confirm_issue_order_before_the_single_toggle_only_for_the_current_owner() {
        let before = sample();
        let mut draft = before.clone();
        assert!(Order::between(&before, &draft).is_none());
        draft.names.swap(0, 1);
        let click = before.toggle(&draft, "other".into(), true);
        assert!(click.requests(peer(), false, &before).is_err());
        let (Plan::Reorder(request), toggle) = click.requests(peer(), true, &before).unwrap()
        else {
            panic!()
        };
        assert_eq!(request.order, ["primary", "auction"]);
        assert_eq!(toggle.username, "other");
        assert!(toggle.active);
        // A retry after the server already accepted the order should only toggle.
        assert!(matches!(
            click.requests(peer(), true, &draft).unwrap().0,
            Plan::Same
        ));
        for (name, show) in [("primary", false), ("auction", true), ("unknown", true)] {
            assert!(
                before
                    .toggle(&draft, name.into(), show)
                    .requests(peer(), true, &before)
                    .is_err()
            );
        }
        let mut stale = before.clone();
        stale.names[0].username = "another".into();
        assert!(click.requests(peer(), true, &stale).is_err());
        stale = before.clone();
        stale.names[2].expired = true;
        assert!(click.requests(peer(), true, &stale).is_err());
        draft.names[0] = draft.names[1].clone();
        assert!(
            Order::between(&before, &draft)
                .unwrap()
                .plan(peer(), true, &before)
                .is_err()
        );
    }

    #[test]
    fn switching_to_private_is_explicit_and_only_applies_to_the_observed_active_list() {
        let before = sample();
        let mut draft = before.clone();
        draft.private = true;
        let order = Order::between(&before, &draft).unwrap();
        assert!(matches!(
            order.plan(peer(), true, &before).unwrap(),
            Plan::Private(_)
        ));
        draft.names[2].active = true;
        assert!(order.plan(peer(), true, &draft).is_err());
        assert!(order.plan(peer(), false, &before).is_err());
        let plain = List {
            names: vec![name("primary", true, true)],
            private: false,
        };
        assert!(Order::between(&plain, &draft).is_none());
    }
}

//! Prepare the same messages.exportChatInvite / editExportedChatInvite variants
//! as Api::InviteLinks. Re-read rights and the existing link before writing.
use super::{Client, Context, MAX_USES, Peer, PeerRef, Result, e, ensure, f, t};
use crate::telegram::{
    channel_settings::{self, Manage},
    clock::server_time,
};

#[derive(Clone, Debug)]
pub struct Draft {
    pub admin: Option<Peer>,
    pub original: Option<Box<t::ChatInviteExported>>,
    pub title: String,
    pub expire_date: Option<i32>,
    pub usage_limit: Option<i32>,
    pub approval: bool,
    pub subscription: Option<i64>,
}

impl Draft {
    fn validate(
        &self,
        now: i64,
        public: bool,
        global_approval: bool,
        broadcast: bool,
        maximum: i32,
    ) -> Result<()> {
        ensure!(
            self.title.encode_utf16().count() <= 32,
            "Введите название длиной до 32 символов"
        );
        ensure!(
            self.original.is_some() || self.admin.is_none(),
            "Создать ссылку можно только от своего имени"
        );
        if let Some(old) = self.original.as_deref() {
            ensure!(
                !old.revoked && !old.permanent,
                "Ссылка больше недоступна для изменения"
            );
            if let Some(e::StarsSubscriptionPricing::Pricing(cost)) = &old.subscription_pricing {
                ensure!(
                    self.subscription == Some(cost.amount),
                    "Нельзя менять цену действующей ссылки"
                );
                return Ok(());
            }
            ensure!(
                self.subscription.is_none(),
                "Для платной подписки создайте новую ссылку"
            );
        }
        if let Some(cost) = self.subscription {
            ensure!(
                broadcast && !public && !self.approval,
                "Платная подписка доступна только в частном канале без заявок"
            );
            ensure!(
                (1..=i64::from(maximum)).contains(&cost),
                "Проверьте количество звёзд в месяц"
            );
        }
        ensure!(
            self.usage_limit.is_none_or(|v| (1..=MAX_USES).contains(&v)),
            "Допустимо от 1 до 200 000 вступлений"
        );
        ensure!(
            !self.approval || self.usage_limit.is_none(),
            "Для ссылок с одобрением лимит вступлений недоступен"
        );
        ensure!(
            !self.approval
                || !public
                || global_approval
                || self.original.as_ref().is_some_and(|old| old.request_needed),
            "Для публичной ссылки одобрение заявок недоступно"
        );
        ensure!(
            self.expire_date.is_none_or(|t| i64::from(t) > now
                || self.original.as_ref().and_then(|old| old.expire_date) == Some(t)),
            "Укажите время в будущем"
        );
        Ok(())
    }
    fn create(&self, peer: e::InputPeer) -> f::messages::ExportChatInvite {
        f::messages::ExportChatInvite {
            legacy_revoke_permanent: false,
            request_needed: self.approval,
            peer,
            expire_date: self.expire_date,
            usage_limit: self.usage_limit,
            title: (!self.title.is_empty()).then(|| self.title.clone()),
            subscription_pricing: self.subscription.map(|amount| {
                e::StarsSubscriptionPricing::Pricing(t::StarsSubscriptionPricing {
                    period: 30 * 24 * 3600,
                    amount,
                })
            }),
        }
    }
    fn edit(
        &self,
        peer: e::InputPeer,
        current: &t::ChatInviteExported,
    ) -> Result<f::messages::EditExportedChatInvite> {
        let old = self.original.as_deref().context("Не выбрана ссылка")?;
        // Importers and request counters change in real time. Only compare
        // identity and the fields an administrator can overwrite.
        ensure!(
            !current.permanent
                && !current.revoked
                && current.link == old.link
                && current.admin_id == old.admin_id
                && current.expire_date == old.expire_date
                && current.usage_limit == old.usage_limit
                && current.request_needed == old.request_needed
                && current.title == old.title
                && price(current) == price(old),
            "Ссылка изменилась. Откройте её заново."
        );
        let only_title = current.subscription_pricing.is_some();
        Ok(f::messages::EditExportedChatInvite {
            revoked: false,
            peer,
            link: current.link.clone(),
            expire_date: (!only_title).then_some(self.expire_date.unwrap_or(0)),
            usage_limit: (!only_title && !self.approval).then_some(self.usage_limit.unwrap_or(0)),
            request_needed: (!only_title && (self.approval || self.usage_limit.is_none()))
                .then_some(self.approval),
            title: Some(self.title.clone()),
        })
    }
}
fn price(link: &t::ChatInviteExported) -> Option<(i64, i32)> {
    link.subscription_pricing
        .as_ref()
        .map(|e::StarsSubscriptionPricing::Pricing(p)| (p.amount, p.period))
}
pub(super) async fn check_access(client: &Client, peer: PeerRef) -> Result<Manage> {
    let data = channel_settings::manage(client, peer).await?;
    ensure!(
        data.group.as_ref().is_some_and(|g| g.invites),
        "У вас нет прав на управление ссылками"
    );
    Ok(data)
}
pub(super) async fn save(
    client: &Client,
    peer: PeerRef,
    draft: Draft,
) -> Result<(Option<Peer>, Option<t::ChatInviteExported>)> {
    let data = check_access(client, peer).await?;
    let public = data.public_link().is_some();
    let maximum = if draft.subscription.is_some() && draft.original.is_none() {
        channel_settings::config_numbers(client)
            .await
            .get("stars_subscription_amount_max")
            .copied()
            .unwrap_or(data.charge.subscription_max)
    } else {
        data.charge.subscription_max
    };
    draft.validate(
        server_time(),
        public,
        data.join_request,
        data.broadcast,
        maximum,
    )?;
    if let Some(old) = draft.original.as_ref() {
        ensure!(
            draft
                .admin
                .as_ref()
                .is_none_or(|admin| data.creator && admin.id().bare_id_unchecked() == old.admin_id),
            "Администратор изменился"
        );
        let value = client
            .invoke(&f::messages::GetExportedChatInvite {
                peer: peer.into(),
                link: old.link.clone(),
            })
            .await?;
        let e::messages::ExportedChatInvite::Invite(value) = value else {
            anyhow::bail!("Ссылка уже заменена")
        };
        let e::ExportedChatInvite::ChatInviteExported(current) = value.invite else {
            anyhow::bail!("Ссылка недоступна")
        };
        let request = draft.edit(peer.into(), &current)?;
        client.invoke(&request).await?;
        Ok((draft.admin, None))
    } else {
        let result = client.invoke(&draft.create(peer.into())).await?;
        let created = match result {
            e::ExportedChatInvite::ChatInviteExported(link) => Some(link),
            _ => None,
        };
        Ok((None, created))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn draft() -> Draft {
        Draft {
            admin: None,
            original: None,
            title: "Тест".into(),
            expire_date: None,
            usage_limit: None,
            approval: false,
            subscription: None,
        }
    }
    #[test]
    fn private_subscription_requires_valid_fee_without_approval() {
        let mut d = draft();
        d.subscription = Some(2500);
        assert!(d.validate(10, false, false, true, 2500).is_ok());
        assert!(matches!(
            d.create(e::InputPeer::Empty).subscription_pricing,
            Some(e::StarsSubscriptionPricing::Pricing(
                t::StarsSubscriptionPricing {
                    amount: 2500,
                    period: 2_592_000
                }
            ))
        ));
        assert!(d.validate(10, false, false, true, 2499).is_err());
        assert!(d.validate(10, true, false, true, 2500).is_err());
        assert!(d.validate(10, false, false, false, 2500).is_err());
        d.approval = true;
        assert!(d.validate(10, false, true, true, 2500).is_err());
        d.subscription = None;
        assert!(d.validate(10, true, false, true, 2500).is_err());
        assert!(d.validate(10, true, true, true, 2500).is_ok());
        d.usage_limit = Some(1);
        assert!(d.validate(10, false, true, true, 2500).is_err());
    }
    #[test]
    fn paid_edits_preserve_price_and_stale_drafts_are_refused() {
        let mut d = draft();
        let mut link = t::ChatInviteExported {
            permanent: false,
            revoked: false,
            request_needed: false,
            admin_id: 8,
            link: "test".into(),
            date: 1,
            start_date: None,
            expire_date: Some(73),
            usage_limit: Some(5),
            usage: None,
            requested: None,
            title: None,
            subscription_expired: None,
            subscription_pricing: Some(e::StarsSubscriptionPricing::Pricing(
                t::StarsSubscriptionPricing {
                    period: 2592000,
                    amount: 90,
                },
            )),
        };
        d.original = Some(Box::new(link.clone()));
        d.subscription = Some(90);
        let edited = d.edit(e::InputPeer::Empty, &link).unwrap();
        assert_eq!(edited.title.as_deref(), Some("Тест"));
        assert_eq!(
            (
                edited.expire_date,
                edited.usage_limit,
                edited.request_needed
            ),
            (None, None, None)
        );
        link.revoked = true;
        assert!(d.edit(e::InputPeer::Empty, &link).is_err());
        link.revoked = false;
        link.title = Some("Другой администратор".into());
        assert!(d.edit(e::InputPeer::Empty, &link).is_err());
        link.subscription_pricing = None;
        d.original = Some(Box::new(link.clone()));
        d.subscription = None;
        let edited = d.edit(e::InputPeer::Empty, &link).unwrap();
        assert_eq!(
            (
                edited.expire_date,
                edited.usage_limit,
                edited.request_needed
            ),
            (Some(0), Some(0), Some(false))
        );
    }
}

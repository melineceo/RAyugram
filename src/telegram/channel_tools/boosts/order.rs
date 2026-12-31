//! An immutable gift quote. The bot checkout and the prepaid path both use
//! the same validated Telegram purpose, with no payment on form creation.
use super::*;
use crate::telegram::clock;
#[cfg(test)]
pub(crate) mod tests;
use anyhow::{Context, bail};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Price {
    pub currency: String,
    pub amount: i64,
    pub product: Option<String>,
    pub quantity: Option<i32>,
}
impl Price {
    fn supported(&self) -> bool {
        self.currency != "XTR"
            && self.currency.len() == 3
            && self.currency.bytes().all(|x| x.is_ascii_uppercase())
            && self.amount > 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Premium {
    pub users: i32,
    pub months: i32,
    pub price: Price,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bundle {
    pub extended: bool,
    pub default: bool,
    pub stars: i64,
    pub boosts: i32,
    pub price: Price,
    pub winners: Vec<(i32, i64)>,
}

#[derive(Clone, Debug, Default)]
pub struct Catalog {
    pub premium: Vec<Premium>,
    pub stars: Vec<Bundle>,
}
impl Catalog {
    fn parse(options: Vec<e::PremiumGiftCodeOption>, bundles: Vec<e::StarsGiveawayOption>) -> Self {
        let mut premium = Vec::new();
        for e::PremiumGiftCodeOption::Option(o) in options {
            let price = Price {
                currency: o.currency,
                amount: o.amount,
                product: o.store_product,
                quantity: o.store_quantity,
            };
            if o.users > 0 && o.months > 0 && price.supported() {
                premium.push(Premium {
                    users: o.users,
                    months: o.months,
                    price,
                });
            }
        }
        let mut stars = Vec::new();
        for e::StarsGiveawayOption::Option(o) in bundles {
            let price = Price {
                currency: o.currency,
                amount: o.amount,
                product: o.store_product,
                quantity: None,
            };
            let mut seen = HashSet::new();
            let winners: Vec<_> = o
                .winners
                .into_iter()
                .map(|e::StarsGiveawayWinnersOption::Option(s)| (s.users, s.per_user_stars))
                .filter(|&(n, a)| n > 0 && a > 0 && seen.insert(n))
                .collect();
            if o.stars > 0 && o.yearly_boosts >= 0 && price.supported() && !winners.is_empty() {
                stars.push(Bundle {
                    extended: o.extended,
                    default: o.default,
                    stars: o.stars,
                    boosts: o.yearly_boosts,
                    price,
                    winners,
                });
            }
        }
        Self { premium, stars }
    }

    pub fn presets(&self) -> Vec<i32> {
        let mut seen = HashSet::new();
        self.premium
            .iter()
            .filter_map(|x| seen.insert(x.users).then_some(x.users))
            .collect()
    }

    /// AyuGram's optionsForGiveaway also covers manually picked groups of
    /// recipients whose exact number is not among the public slider presets.
    pub fn durations(&self, users: i32, specific: bool) -> Vec<Premium> {
        let offered: Vec<_> = self
            .premium
            .iter()
            .filter(|p| p.users == users)
            .cloned()
            .collect();
        if !specific || users <= 1 || !offered.is_empty() {
            return offered;
        }
        self.premium
            .iter()
            .filter(|p| p.users == 1)
            .filter_map(|p| {
                Some(Premium {
                    users,
                    months: p.months,
                    price: Price {
                        currency: p.price.currency.clone(),
                        amount: p.price.amount.checked_mul(i64::from(users))?,
                        product: None,
                        quantity: None,
                    },
                })
            })
            .collect()
    }
    pub(super) async fn fetch(client: &Client, peer: PeerRef) -> Result<Self> {
        let premium = f::payments::GetPremiumGiftCodeOptions {
            boost_peer: Some(peer.into()),
        };
        let credits = f::payments::GetStarsGiveawayOptions {};
        let (premium, credits) = tokio::join!(client.invoke(&premium), client.invoke(&credits));
        let result = Self::parse(premium?, credits?);
        ensure!(
            !result.premium.is_empty() || !result.stars.is_empty(),
            "Нет доступных вариантов для розыгрыша"
        );
        Ok(result)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Prize {
    Premium(Premium),
    Stars { bundle: Bundle, users: i32 },
    Paid(Prepaid),
}
impl Prize {
    pub fn price(&self) -> Option<&Price> {
        match self {
            Self::Premium(p) => Some(&p.price),
            Self::Stars { bundle, .. } => Some(&bundle.price),
            Self::Paid(_) => None,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draw {
    pub peers: Vec<PeerRef>,
    pub countries: Vec<String>,
    pub prize: String,
    pub only_new: bool,
    pub visible: bool,
    pub until: i32,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Audience {
    Recipients(Vec<PeerRef>),
    Random(Draw),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    pub account: i64,
    pub chat: i64,
    pub nonce: i64,
    pub prize: Prize,
    pub audience: Audience,
}

#[derive(Debug)]
struct Checked {
    purpose: e::InputStorePaymentPurpose,
    option: Option<e::PremiumGiftCodeOption>,
}
impl Checked {
    fn invoice(self) -> e::InputInvoice {
        if let Some(option) = self.option {
            t::InputInvoicePremiumGiftCode {
                purpose: self.purpose,
                option,
            }
            .into()
        } else {
            t::InputInvoiceStars {
                purpose: self.purpose,
            }
            .into()
        }
    }
}
fn ids(refs: &[PeerRef], owner: i64, kind: PeerKind, max: usize) -> bool {
    let mut seen = HashSet::new();
    refs.len() <= max
        && refs.iter().all(|p| {
            p.id.kind() == kind
                && p.id.bot_api_dialog_id().is_some_and(|id| id != owner)
                && seen.insert(p.id)
        })
}
impl Order {
    pub fn validate(&self, limits: Limits, catalog: &Catalog, now: i64) -> Result<()> {
        ensure!(
            self.nonce != 0 && self.account > 0 && self.chat < 0,
            "Некорректная заявка"
        );
        let specific = match &self.audience {
            Audience::Recipients(users) => {
                ensure!(
                    !users.is_empty() && ids(users, self.account, PeerKind::User, limits.peers),
                    "Проверьте получателей подарков"
                );
                Some(users.len())
            }
            Audience::Random(d) => {
                ensure!(
                    ids(&d.peers, self.chat, PeerKind::Channel, limits.peers),
                    "Проверьте каналы розыгрыша"
                );
                let mut countries = HashSet::new();
                ensure!(
                    d.countries.len() <= limits.countries
                        && d.countries.iter().all(|c| c.len() == 2
                            && c.bytes().all(|ch| ch.is_ascii_uppercase())
                            && countries.insert(c)),
                    "Проверьте список стран"
                );
                ensure!(
                    d.prize.trim() == d.prize && d.prize.encode_utf16().count() <= 128,
                    "Проверьте описание приза"
                );
                ensure!(
                    i64::from(d.until) > now
                        && i64::from(d.until) <= now.saturating_add(limits.seconds.into()),
                    "Выберите дату окончания розыгрыша"
                );
                None
            }
        };
        if let Some(price) = self.prize.price() {
            ensure!(
                limits.purchase && price.supported(),
                "Покупка подарков недоступна"
            );
        }
        match &self.prize {
            Prize::Premium(p) => {
                ensure!(
                    specific.is_none_or(|n| n == p.users as usize)
                        && catalog.durations(p.users, specific.is_some()).contains(p),
                    "Изменились условия подписки. Откройте розыгрыш заново."
                );
            }
            Prize::Stars { bundle, users } => {
                ensure!(
                    specific.is_none()
                        && bundle.winners.iter().any(|(n, _)| n == users)
                        && catalog.stars.contains(bundle),
                    "Изменились условия розыгрыша. Откройте его заново."
                );
            }
            Prize::Paid(p) => {
                ensure!(
                    specific.is_none()
                        && p.id != 0
                        && p.count > 0
                        && ((p.stars > 0 && p.months == 0) || (p.stars == 0 && p.months > 0)),
                    "Проверьте оплаченный розыгрыш"
                );
            }
        }
        Ok(())
    }
    pub fn check_total(&self, currency: &str, total: i64) -> Result<()> {
        let price = self.prize.price().context("Розыгрыш уже оплачен")?;
        ensure!(
            currency == price.currency && total == price.amount && price.supported(),
            "Цена изменилась. Откройте розыгрыш заново."
        );
        Ok(())
    }
    fn purpose(&self, peer: PeerRef) -> Result<Checked> {
        ensure!(
            peer.id.bot_api_dialog_id() == Some(self.chat) && peer.id.kind() == PeerKind::Channel,
            "Канал изменился"
        );
        let boost_peer = peer.into();
        let (currency, amount) = self
            .prize
            .price()
            .map(|p| (p.currency.clone(), p.amount))
            .unwrap_or_default();
        let (option, stars, users) = match &self.prize {
            Prize::Premium(p) => (
                Some(
                    t::PremiumGiftCodeOption {
                        users: p.users,
                        months: p.months,
                        store_product: p.price.product.clone(),
                        store_quantity: p.price.quantity,
                        amount,
                        currency: currency.clone(),
                    }
                    .into(),
                ),
                0,
                p.users,
            ),
            Prize::Stars { bundle, users } => (None, bundle.stars, *users),
            Prize::Paid(p) => (None, p.stars, p.count),
        };
        let purpose = match &self.audience {
            Audience::Recipients(refs) => {
                ensure!(option.is_some(), "Выберите подарок Premium");
                t::InputStorePaymentPremiumGiftCode {
                    users: refs.iter().copied().map(Into::into).collect(),
                    boost_peer: Some(boost_peer),
                    currency,
                    amount,
                    message: None,
                }
                .into()
            }
            Audience::Random(d) => {
                let additional_peers = (!d.peers.is_empty())
                    .then(|| d.peers.iter().copied().map(Into::into).collect());
                let countries_iso2 = (!d.countries.is_empty()).then(|| d.countries.clone());
                let prize_description = (!d.prize.is_empty()).then(|| d.prize.clone());
                if stars > 0 {
                    t::InputStorePaymentStarsGiveaway {
                        only_new_subscribers: d.only_new,
                        winners_are_visible: d.visible,
                        stars,
                        boost_peer,
                        additional_peers,
                        countries_iso2,
                        prize_description,
                        random_id: self.nonce,
                        until_date: d.until,
                        currency,
                        amount,
                        users,
                    }
                    .into()
                } else {
                    t::InputStorePaymentPremiumGiveaway {
                        only_new_subscribers: d.only_new,
                        winners_are_visible: d.visible,
                        boost_peer,
                        additional_peers,
                        countries_iso2,
                        prize_description,
                        random_id: self.nonce,
                        until_date: d.until,
                        currency,
                        amount,
                    }
                    .into()
                }
            }
        };
        Ok(Checked { purpose, option })
    }

    async fn check_peers(&self, client: &Client, peer: PeerRef) -> Result<()> {
        // The profile and its cached rights can have been open for minutes.
        let channel = f::channels::GetFullChannel {
            channel: peer.into(),
        };
        let (me, full) = tokio::try_join!(client.get_me(), client.invoke(&channel))?;
        ensure!(
            me.id().bot_api_dialog_id() == Some(self.account),
            "Аккаунт изменился"
        );
        let e::messages::ChatFull::Full(full) = full;
        let can_view = matches!(full.full_chat,e::ChatFull::ChannelFull(c) if c.id==peer.id.bare_id_unchecked() && c.can_view_stats);
        ensure!(full.chats.iter().any(|raw|matches!(raw,e::Chat::Channel(c) if c.id==peer.id.bare_id_unchecked() && !c.monoforum && !c.left && (c.creator || can_view ||
                c.admin_rights.as_ref().is_some_and(|e::ChatAdminRights::Rights(r)|r.post_stories)))),"Прав на управление розыгрышем больше нет");
        match &self.audience {
            Audience::Recipients(users) => {
                let raw = client
                    .invoke(&f::users::GetUsers {
                        id: users.iter().copied().map(Into::into).collect(),
                    })
                    .await?;
                let allowed: HashSet<_> = raw
                    .into_iter()
                    .filter_map(|p| match p {
                        e::User::User(u) if !u.bot && !u.is_self && !u.deleted && !u.min => {
                            Some(u.id)
                        }
                        _ => None,
                    })
                    .collect();
                ensure!(
                    users
                        .iter()
                        .all(|p| allowed.contains(&p.id.bare_id_unchecked())),
                    "Один из получателей больше недоступен"
                );
            }
            Audience::Random(d) if !d.peers.is_empty() => {
                let raw = client
                    .invoke(&f::channels::GetChannels {
                        id: d.peers.iter().copied().map(Into::into).collect(),
                    })
                    .await?;
                let chats = match raw {
                    e::messages::Chats::Chats(v) => v.chats,
                    e::messages::Chats::Slice(v) => v.chats,
                };
                let allowed: HashSet<_> = chats
                    .into_iter()
                    .filter_map(|p| match p {
                        e::Chat::Channel(c) => Some(c.id),
                        _ => None,
                    })
                    .collect();
                ensure!(
                    d.peers
                        .iter()
                        .all(|p| allowed.contains(&p.id.bare_id_unchecked())),
                    "Один из каналов больше недоступен"
                );
            }
            _ => (),
        }
        Ok(())
    }
    pub(in crate::telegram) async fn invoice(
        &self,
        client: &Client,
        peer: PeerRef,
    ) -> Result<e::InputInvoice> {
        ensure!(self.prize.price().is_some(), "Розыгрыш уже оплачен");
        ensure!(
            peer.id.bot_api_dialog_id() == Some(self.chat),
            "Канал изменился"
        );
        let (config, catalog) = tokio::join!(
            channel_settings::config_numbers(client),
            Catalog::fetch(client, peer)
        );
        let limits = Limits::parse(&config);
        self.validate(limits, &catalog?, clock::server_time())?;
        self.check_peers(client, peer).await?;
        Ok(self.purpose(peer)?.invoice())
    }
    pub(super) async fn launch(&self, client: &Client, peer: PeerRef) -> Result<()> {
        let Prize::Paid(expected) = self.prize else {
            bail!("Требуется оплата розыгрыша");
        };
        ensure!(
            peer.id.bot_api_dialog_id() == Some(self.chat),
            "Канал изменился"
        );
        let status = f::premium::GetBoostsStatus { peer: peer.into() };
        let (config, status) = tokio::join!(
            channel_settings::config_numbers(client),
            client.invoke(&status)
        );
        let limits = Limits::parse(&config);
        self.validate(limits, &Catalog::default(), clock::server_time())?;
        let e::premium::BoostsStatus::Status(data) = status?;
        ensure!(
            data.prepaid_giveaways
                .into_iter()
                .flatten()
                .any(|p| Prepaid::parse(p, limits) == expected),
            "Этот розыгрыш уже запущен или недоступен"
        );
        self.check_peers(client, peer).await?;
        client
            .invoke(&f::payments::LaunchPrepaidGiveaway {
                peer: peer.into(),
                giveaway_id: expected.id,
                purpose: self.purpose(peer)?.purpose,
            })
            .await?;
        Ok(())
    }
}

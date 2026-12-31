//! Actions for a saved collectible. Never identify an editable gift using the public slug alone.
use super::*;
use crate::telegram::{clock::server_time, directory, store_settings as store};
use grammers_tl_types::functions as f;

pub const NANO: i64 = 1_000_000_000;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Price {
    Stars(i64),
    Nano(i64),
}
impl Price {
    pub fn from_gift(item: &t::StarGiftUnique) -> Option<Self> {
        item.resell_amount
            .as_ref()?
            .iter()
            .find_map(|value| match value {
                e::StarsAmount::Amount(v)
                    if !item.resale_ton_only && v.nanos == 0 && v.amount > 0 =>
                {
                    Some(Self::Stars(v.amount))
                }
                e::StarsAmount::StarsTonAmount(v) if item.resale_ton_only && v.amount > 0 => {
                    Some(Self::Nano(v.amount))
                }
                _ => None,
            })
    }
    pub fn parse(text: &str, ton: bool) -> Option<Self> {
        let (whole, part) = text
            .trim()
            .split_once([',', '.'])
            .unwrap_or((text.trim(), ""));
        if !whole.bytes().all(|b| b.is_ascii_digit()) || whole.is_empty() {
            return None;
        }
        let v = whole.parse::<i64>().ok()?;
        if ton {
            if part.len() > 9 || !part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let fraction = format!("{part:0<9}").parse::<i64>().ok()?;
            Some(Self::Nano(v.checked_mul(NANO)?.checked_add(fraction)?))
        } else if text.trim().contains([',', '.']) {
            None
        } else {
            Some(Self::Stars(v))
        }
    }
    pub fn number(self) -> String {
        match self {
            Self::Stars(n) => n.to_string(),
            Self::Nano(n) => format!("{},{:09}", n / NANO, n % NANO)
                .trim_end_matches('0')
                .trim_end_matches(',')
                .to_owned(),
        }
    }
    fn input(self) -> e::StarsAmount {
        match self {
            Self::Stars(amount) => t::StarsAmount { amount, nanos: 0 }.into(),
            Self::Nano(amount) => t::StarsTonAmount { amount }.into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Rates {
    pub stars: [i64; 2],
    pub nano: [i64; 2],
    pub permille: [i64; 2],
    pub usd_per_star: f64,
    pub usd_per_coin: f64,
}
impl Rates {
    // main_app_config.cpp, giftResale* and starsSellRate(). Keep TL amounts as
    // integers even when they exceed the 32-bit limits of other settings.
    fn new(mut get: impl FnMut(&str) -> Option<f64>) -> Self {
        let mut read = |key: &str, default: f64| {
            get(key)
                .filter(|v| v.is_finite() && *v >= 0.)
                .unwrap_or(default)
        };
        Self {
            stars: [
                read("stars_stargift_resale_amount_min", 125.) as i64,
                read("stars_stargift_resale_amount_max", 35000.) as i64,
            ],
            nano: [
                read("ton_stargift_resale_amount_min", 250_000_000.) as i64,
                read("ton_stargift_resale_amount_max", 1_000_000_000_000_000.) as i64,
            ],
            permille: [
                read("stars_stargift_resale_commission_permille", 800.) as i64,
                read("ton_stargift_resale_commission_permille", 800.) as i64,
            ],
            usd_per_star: read("stars_usd_sell_rate_x1000", 1410.) / 100_000.,
            usd_per_coin: read("ton_usd_rate", 1.),
        }
    }
    async fn load(client: &Client) -> Result<Self> {
        let e::help::AppConfig::Config(cfg) =
            client.invoke(&f::help::GetAppConfig { hash: 0 }).await?
        else {
            anyhow::bail!("Не удалось получить условия продажи")
        };
        let e::Jsonvalue::JsonObject(root) = cfg.config else {
            anyhow::bail!("Не удалось получить условия продажи")
        };
        Ok(Self::new(|name| {
            root.value
                .iter()
                .find_map(|e::JsonobjectValue::JsonObjectValue(v)| {
                    if name == v.key
                        && let e::Jsonvalue::JsonNumber(n) = &v.value
                    {
                        Some(n.value)
                    } else {
                        None
                    }
                })
        }))
    }
    pub fn valid(&self, price: Price) -> bool {
        let ([min, max], amount) = match price {
            Price::Stars(n) => (self.stars, n),
            Price::Nano(n) => (self.nano, n),
        };
        min > 0 && (min..=max).contains(&amount)
    }
    pub fn net(&self, price: Price) -> Option<Price> {
        if !self.valid(price) {
            return None;
        }
        let (n, fee) = match price {
            Price::Stars(n) => (n, self.permille[0]),
            Price::Nano(n) => (n, self.permille[1]),
        };
        if !(0..=1000).contains(&fee) {
            return None;
        }
        let amount = ((n as i128 * fee as i128) / 1000) as i64;
        Some(match price {
            Price::Stars(_) => Price::Stars(amount),
            Price::Nano(_) => Price::Nano(amount),
        })
    }
    pub fn usd(&self, price: Price) -> f64 {
        match price {
            Price::Stars(n) => self.usd_per_star * n as f64,
            Price::Nano(n) => self.usd_per_coin * n as f64 / NANO as f64,
        }
    }
    pub fn converted(&self, price: Price) -> Option<Price> {
        let usd = self.usd(price);
        if usd <= 0. || self.usd_per_coin <= 0. || self.usd_per_star <= 0. {
            return None;
        }
        Some(match price {
            Price::Stars(_) => Price::Nano(
                ((usd / self.usd_per_coin * 100.).round() as i64).checked_mul(NANO / 100)?,
            ),
            Price::Nano(_) => Price::Stars((usd / self.usd_per_star).round() as i64),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owned {
    pub id: Id,
    pub user: i64,
    pub unique: i64,
    pub slug: String,
    pub listed: Option<Price>,
    pub fee: Option<i64>,
}
impl Owned {
    pub fn get(g: &Gift, me: i64) -> Option<Self> {
        let item = g.unique()?;
        let id = g.id?;
        if me <= 0
            || !matches!(id,Id::User(v) if v>0)
            || g.raw.refunded
            || item.burned
            || item.slug.is_empty()
            || item.id == 0
            || !matches!(&item.owner_id,Some(e::Peer::User(u)) if u.user_id==me)
            || item
                .host_id
                .as_ref()
                .is_some_and(|p| !matches!(p,e::Peer::User(u)if u.user_id==me))
        {
            return None;
        }
        let listed = Price::from_gift(item);
        if listed.is_none() && item.resell_amount.as_ref().is_some_and(|v| !v.is_empty()) {
            return None;
        }
        Some(Self {
            id,
            user: me,
            unique: item.id,
            slug: item.slug.clone(),
            listed,
            fee: g.raw.transfer_stars.filter(|n| *n >= 0),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fetch {
    Prices,
    Recipients,
}
#[derive(Clone, Debug)]
pub enum Options {
    Prices(Rates, Option<i64>),
    Recipients(Vec<Peer>),
}
#[derive(Clone, Debug)]
pub enum Change {
    List(Owned, Price, Price),
    Unlist(Owned),
    Transfer(Owned, i64),
}
impl Change {
    fn owned(&self) -> &Owned {
        match self {
            Self::List(o, ..) | Self::Unlist(o) | Self::Transfer(o, _) => o,
        }
    }
    pub(crate) fn verify(&self, g: &Gift, now: i64) -> Result<()> {
        let target = self.owned();
        ensure!(
            Owned::get(g, target.user).as_ref() == Some(target),
            "Подарок или условия операции изменились. Откройте его заново."
        );
        let time = match self {
            Self::Transfer(..) => g.raw.can_transfer_at,
            Self::List(..) => g.raw.can_resell_at,
            Self::Unlist(_) => None,
        };
        ensure!(
            time.is_none_or(|v| i64::from(v) <= now),
            "Эта операция временно недоступна"
        );
        Ok(())
    }
    fn listing(&self, rates: Option<&Rates>) -> Result<e::StarsAmount> {
        match self {
            Self::List(_, p, net) if rates.and_then(|r| r.net(*p)) == Some(*net) => Ok(p.input()),
            Self::Unlist(o) if o.listed.is_some() => Ok(Price::Stars(0).input()),
            _ => anyhow::bail!("Условия продажи изменились. Откройте подарок заново."),
        }
    }
}

fn eligible(p: &Peer) -> bool {
    matches!(p,Peer::User(u) if matches!(&u.raw,e::User::User(user)
        if !user.is_self && !user.bot && !user.deleted && !user.min && user.access_hash.is_some()
          && user.id>0 && user.id%1000!=0))
}
async fn recipients(client: &Client) -> Result<Vec<Peer>> {
    let mut contacts = directory::execute(client, directory::Action::Contacts)
        .await?
        .peers;
    contacts.retain(eligible);
    contacts.sort_by_cached_key(|p| super::super::title(p).to_lowercase());
    Ok(contacts)
}
async fn suggested(client: &Client, id: i64) -> Option<i64> {
    let e::payments::StarGifts::Gifts(data) =
        client.invoke(&api::GetStarGifts { hash: 0 }).await.ok()?
    else {
        return None;
    };
    data.gifts.into_iter().find_map(|g| match g {
        e::StarGift::Gift(g) if g.id == id => g.resell_min_stars.filter(|n| *n > 0),
        _ => None,
    })
}
pub(super) async fn options(
    client: &Client,
    peer: PeerRef,
    id: i64,
    what: Fetch,
) -> Result<super::super::Page> {
    ensure!(peer.id == PeerId::self_user(), "Подарок недоступен");
    let reply = match what {
        Fetch::Recipients => Options::Recipients(recipients(client).await?),
        Fetch::Prices => {
            let (rates, minimum) = tokio::join!(Rates::load(client), suggested(client, id));
            Options::Prices(rates?, minimum)
        }
    };
    Ok(super::super::Page::GiftOptions(Box::new(reply)))
}

/// Runs only on an explicit confirmation. Re-read both the selected gift and
/// the recipient. Stale confirmations fail rather than accepting a new fee.
pub(super) async fn commit(client: &Client, peer: PeerRef, change: Change) -> Result<()> {
    let target = change.owned();
    ensure!(
        peer.id == PeerId::self_user() && target.user > 0 && matches!(target.id, Id::User(_)),
        "Подарок недоступен"
    );
    let input = target.id.input(peer)?;
    let req = api::GetSavedStarGift {
        stargift: vec![input.clone()],
    };
    let (page, user) = tokio::try_join!(client.invoke(&req), client.get_me())?;
    ensure!(
        user.id().bot_api_dialog_id() == Some(target.user),
        "Аккаунт изменился"
    );
    let e::payments::SavedStarGifts::Gifts(page) = page;
    ensure!(page.gifts.len() == 1, "Подарок недоступен");
    let gift = page
        .gifts
        .into_iter()
        .find_map(|e::SavedStarGift::Gift(g)| Gift::parse(peer, g))
        .ok_or_else(|| anyhow::anyhow!("Подарок недоступен"))?;
    change.verify(&gift, server_time())?;
    if let Change::Transfer(_, recipient) = &change {
        ensure!(
            *recipient > 0 && *recipient != target.user,
            "Получатель недоступен"
        );
        let contact = recipients(client)
            .await?
            .into_iter()
            .find(|p| p.id().bot_api_dialog_id() == Some(*recipient))
            .ok_or_else(|| anyhow::anyhow!("Получатель недоступен"))?;
        let to_id = contact
            .to_ref()
            .await
            .map_err(anyhow::Error::from_boxed)?
            .ok_or_else(|| anyhow::anyhow!("Получатель недоступен"))?
            .into();
        match target.fee {
            Some(0) => {
                client
                    .invoke(&api::TransferStarGift {
                        stargift: input,
                        to_id,
                    })
                    .await?;
            }
            Some(fee) if fee > 0 => {
                let invoice = t::InputInvoiceStarGiftTransfer {
                    stargift: input,
                    to_id,
                }
                .into();
                let title = gift
                    .unique()
                    .ok_or_else(|| anyhow::anyhow!("Подарок недоступен"))?
                    .title
                    .clone();
                let store::Reply::GiftForm(form) =
                    store::stars_form(client, invoice, title, *recipient, fee).await?
                else {
                    anyhow::bail!("Не удалось проверить сумму передачи")
                };
                match store::send_gift(client, form).await? {
                    store::Reply::GiftSent => {}
                    store::Reply::GiftVerification(_) => anyhow::bail!(
                        "Telegram запрашивает дополнительное подтверждение. Проверьте состояние подарка и баланс перед повторной попыткой."
                    ),
                    _ => anyhow::bail!(
                        "Статус передачи неизвестен. Проверьте подарок и баланс перед повторной попыткой."
                    ),
                }
            }
            _ => anyhow::bail!("Передача недоступна"),
        }
    } else {
        let rates = if matches!(change, Change::List(..)) {
            Some(Rates::load(client).await?)
        } else {
            None
        };
        let resell_amount = change.listing(rates.as_ref())?;
        client
            .invoke(&api::UpdateStarGiftPrice {
                stargift: input,
                resell_amount,
            })
            .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn listed_amount_is_exact_and_zero_is_only_for_withdrawal() {
        for (value, n) in [
            ("0,25", 250_000_000),
            ("0.000000001", 1),
            ("13.987654321", 13_987_654_321),
            ("1000000", 1_000_000 * NANO),
        ] {
            assert_eq!(Price::parse(value, true), Some(Price::Nano(n)));
            assert_eq!(
                Price::parse(&Price::Nano(n).number(), true),
                Some(Price::Nano(n))
            );
        }
        for p in [
            "-1",
            "+1",
            "0,0,1",
            "1.1234567899",
            "1e4",
            "9223372036854775807",
            "NaN",
            "",
        ] {
            assert!(Price::parse(p, true).is_none());
        }
        assert_eq!(Price::parse("321", false), Some(Price::Stars(321)));
        assert_eq!(Price::parse("321.9", false), None);
        let cfg = Rates::new(|_| None);
        assert!(cfg.net(Price::Stars(0)).is_none());
        assert!(cfg.net(Price::Nano(249_999_999)).is_none());
        assert_eq!(cfg.net(Price::Stars(321)), Some(Price::Stars(256)));
        assert_eq!(
            cfg.net(Price::Nano(1_000_000_000_000_000)),
            Some(Price::Nano(800_000_000_000_000))
        );
        assert!(cfg.net(Price::Stars(i64::MAX)).is_none());
        let mut owned = Owned {
            id: Id::User(27),
            user: 8,
            unique: 18,
            slug: "test-80".into(),
            listed: None,
            fee: None,
        };
        let c = Change::List(owned.clone(), Price::Stars(321), Price::Stars(256));
        assert!(matches!(
            c.listing(Some(&cfg)),
            Ok(e::StarsAmount::Amount(t::StarsAmount {
                amount: 321,
                nanos: 0
            }))
        ));
        let changed = Rates::new(|name| name.ends_with("_permille").then_some(750.));
        assert!(c.listing(Some(&changed)).is_err());
        assert!(Change::Unlist(owned.clone()).listing(None).is_err());
        owned.listed = Some(Price::Nano(NANO));
        assert!(matches!(
            Change::Unlist(owned).listing(None),
            Ok(e::StarsAmount::Amount(t::StarsAmount {
                amount: 0,
                nanos: 0
            }))
        ));
    }
}

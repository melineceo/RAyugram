//! Telegram data for EditPeerColorBox. Own and resale pages share the model,
// but a preview alone never authorizes a purchase.
use super::{Current, Decoration, current};
use crate::telegram::{
    stickers::Item,
    store_settings::{self as store, GiftForm},
};
use anyhow::{Context, Result, ensure};
use grammers_client::Client;
use grammers_tl_types::{enums as e, functions as f, types as t};
use std::sync::Arc;
use tokio::sync::oneshot;

#[derive(Clone, Debug)]
pub struct Series {
    pub id: i64,
    pub title: String,
    pub sticker: Item,
    pub for_name: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    pub id: i64,
    pub slug: String,
    pub title: String,
    pub stars: i64,
}

#[derive(Clone, Debug)]
pub struct Gift {
    pub id: i64,
    pub number: i32,
    pub total: i32,
    pub model: Item,
    pub pattern: Item,
    pub cover: Arc<Decoration>,
    pub name: Option<Current>,
    pub listing: Option<Listing>,
}

#[derive(Debug, Default)]
pub struct Page {
    pub gifts: Vec<Gift>,
    pub next: Option<String>,
}

pub type Reply<T> = oneshot::Receiver<Result<T, String>>;
type Tx<T> = oneshot::Sender<Result<T, String>>;

#[derive(Debug)]
pub enum Request {
    Catalog(Tx<Vec<Series>>),
    Gifts {
        series: Option<i64>,
        offset: String,
        reply: Tx<Page>,
    },
    /// A quote is bound to the displayed gift, account and integer XTR amount.
    Form {
        listing: Listing,
        reply: Tx<Quote>,
    },
    Pay {
        quote: Quote,
        reply: Tx<Outcome>,
    },
}

#[derive(Debug)]
pub struct Quote {
    form: GiftForm,
    pub listing: Listing,
}
#[derive(Debug)]
pub enum Outcome {
    Paid,
    Verify(String),
    Uncertain,
}

async fn read<T>(mut tx: Tx<T>, future: impl Future<Output = Result<T>>) {
    tokio::select! {
        biased;
        _=tx.closed()=>(),
        result=future=>{let _=tx.send(result.map_err(|e|e.to_string()));}
    }
}

impl Request {
    pub(in crate::telegram) async fn run(
        self,
        client: &Client,
        account: i64,
        valid: impl Fn() -> bool,
    ) {
        if !valid() {
            return;
        }
        match self {
            Self::Catalog(tx) => read(tx, catalog(client)).await,
            Self::Gifts {
                series,
                offset,
                reply,
            } => read(reply, gifts(client, account, series, offset)).await,
            Self::Form { listing, reply } => read(reply, quote(client, account, listing)).await,
            Self::Pay { quote, reply } => {
                // Never cancel a confirmed, in-flight Stars transaction just because
                // a view closes. Never retry it under a new payment form.
                if !valid()
                    || quote.form.recipient != account
                    || quote.form.total != quote.listing.stars
                    || reply.is_closed()
                {
                    return;
                }
                let result = match store::send_gift(client, quote.form).await {
                    Ok(store::Reply::GiftSent) => Ok(Outcome::Paid),
                    Ok(store::Reply::GiftVerification(link)) => Ok(Outcome::Verify(link)),
                    Ok(_) => Ok(Outcome::Uncertain),
                    Err(e) => Err(e.to_string()),
                };
                let _ = reply.send(result);
            }
        }
    }
}

async fn catalog(client: &Client) -> Result<Vec<Series>> {
    let e::payments::StarGifts::Gifts(data) = client
        .invoke(&f::payments::GetStarGifts { hash: 0 })
        .await?
    else {
        return Ok(vec![]);
    };
    Ok(data
        .gifts
        .into_iter()
        .filter_map(|gift| {
            let e::StarGift::Gift(g) = gift else {
                return None;
            };
            (g.availability_resale? > 0).then_some(())?;
            Some(Series {
                id: g.id,
                title: g.title?,
                sticker: Item::from_raw(g.sticker)?,
                for_name: g.peer_color_available,
            })
        })
        .collect())
}

fn price(gift: &t::StarGiftUnique) -> Option<i64> {
    if gift.resale_ton_only {
        return None;
    }
    gift.resell_amount
        .as_ref()?
        .iter()
        .find_map(|amount| match amount {
            e::StarsAmount::Amount(p) if p.amount > 0 && p.nanos == 0 => Some(p.amount),
            _ => None,
        })
}
fn mine(gift: &t::StarGiftUnique, account: i64) -> bool {
    matches!(gift.owner_id.as_ref(), Some(e::Peer::User(p)) if p.user_id==account)
        || matches!(gift.host_id.as_ref(), Some(e::Peer::User(p)) if p.user_id==account)
}

fn unique(gift: e::StarGift, account: i64, resale: bool) -> Option<Gift> {
    let e::StarGift::Unique(g) = gift else {
        return None;
    };
    if g.burned {
        return None;
    }
    let listing = if resale && !mine(&g, account) {
        Some(Listing {
            id: g.id,
            slug: g.slug.clone(),
            title: format!("{} #{}", g.title, g.num),
            stars: price(&g)?,
        })
    } else {
        None
    };
    let mut model = None;
    let mut pattern = None;
    let mut backdrop = None;
    for a in g.attributes {
        match a {
            e::StarGiftAttribute::Model(v) => model = Item::from_raw(v.document),
            e::StarGiftAttribute::Pattern(v) => pattern = Item::from_raw(v.document),
            e::StarGiftAttribute::Backdrop(v) => backdrop = Some(v),
            _ => (),
        }
    }
    let (model, pattern, b) = (model?, pattern?, backdrop?);
    let cover = Arc::new(Decoration {
        model: model.doc.id(),
        pattern: pattern.doc.id(),
        id: g.id,
        light: vec![b.center_color, b.edge_color, b.pattern_color, b.text_color],
        dark: vec![],
    });
    let name = current(g.peer_color.as_ref());
    let name = (name.gift_id() == Some(g.id)).then_some(name);
    Some(Gift {
        id: g.id,
        number: g.num,
        total: g.availability_total,
        model,
        pattern,
        cover,
        name,
        listing,
    })
}

fn saved_page(offset: String) -> f::payments::GetSavedStarGifts {
    f::payments::GetSavedStarGifts {
        exclude_unsaved: false,
        exclude_saved: false,
        exclude_unlimited: true,
        exclude_unique: false,
        sort_by_value: false,
        exclude_upgradable: true,
        exclude_unupgradable: true,
        peer_color_available: false,
        exclude_hosted: false,
        peer: e::InputPeer::PeerSelf,
        collection_id: None,
        offset,
        limit: 50,
    }
}

async fn gifts(client: &Client, account: i64, series: Option<i64>, offset: String) -> Result<Page> {
    let (gifts, next) = if let Some(gift_id) = series {
        let e::payments::ResaleStarGifts::Gifts(data) = client
            .invoke(&f::payments::GetResaleStarGifts {
                sort_by_price: true,
                sort_by_num: false,
                for_craft: false,
                stars_only: true,
                attributes_hash: Some(0),
                gift_id,
                attributes: None,
                offset: offset.clone(),
                limit: 50,
            })
            .await?;
        (
            data.gifts
                .into_iter()
                .filter_map(|g| unique(g, account, true))
                .collect(),
            data.next_offset,
        )
    } else {
        let e::payments::SavedStarGifts::Gifts(data) =
            client.invoke(&saved_page(offset.clone())).await?;
        let gifts = data
            .gifts
            .into_iter()
            .filter_map(|g| {
                let e::SavedStarGift::Gift(g) = g;
                if g.refunded {
                    return None;
                }
                unique(g.gift, account, false)
            })
            .collect();
        (gifts, data.next_offset)
    };
    Ok(Page {
        gifts,
        next: next.filter(|s| !s.is_empty() && s != &offset),
    })
}

fn invoice(listing: &Listing) -> Result<e::InputInvoice> {
    ensure!(
        listing.stars > 0 && listing.id != 0 && !listing.slug.is_empty(),
        "Подарок недоступен"
    );
    Ok(t::InputInvoiceStarGiftResale {
        ton: false,
        show_name: false,
        slug: listing.slug.clone(),
        to_id: e::InputPeer::PeerSelf,
        message: None,
    }
    .into())
}

async fn quote(client: &Client, account: i64, listing: Listing) -> Result<Quote> {
    let e::payments::UniqueStarGift::Gift(data) = client
        .invoke(&f::payments::GetUniqueStarGift {
            slug: listing.slug.clone(),
        })
        .await?;
    let e::StarGift::Unique(g) = data.gift else {
        anyhow::bail!("Подарок недоступен")
    };
    ensure!(
        !g.burned
            && g.id == listing.id
            && g.slug == listing.slug
            && !mine(&g, account)
            && price(&g) == Some(listing.stars),
        "Цена или владелец подарка изменились. Откройте каталог заново."
    );
    let form = store::stars_form(
        client,
        invoice(&listing)?,
        listing.title.clone(),
        account,
        listing.stars,
    )
    .await
    .context("Не удалось подтвердить стоимость подарка")?;
    let store::Reply::GiftForm(form) = form else {
        anyhow::bail!("Подарок недоступен")
    };
    Ok(Quote { form, listing })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn account_selector_uses_owned_and_hosted_unique_gifts_only() {
        let q = saved_page("page2".into());
        assert!(q.exclude_upgradable && q.exclude_unupgradable && q.exclude_unlimited);
        assert!(!q.exclude_unique && !q.exclude_hosted && !q.peer_color_available);
        assert_eq!((q.limit, q.offset), (50, "page2".into()));
        assert!(matches!(q.peer, e::InputPeer::PeerSelf));
    }
    #[test]
    fn no_stars_checkout_for_invalid_offer_and_only_self_can_receive_it() {
        let mut offer = Listing {
            id: 117,
            slug: "Example-1".into(),
            title: "Example #1".into(),
            stars: 0,
        };
        assert!(invoice(&offer).is_err());
        offer.stars = 370;
        let e::InputInvoice::StarGiftResale(i) = invoice(&offer).unwrap() else {
            panic!()
        };
        assert!(!i.ton && !i.show_name && i.message.is_none());
        assert!(matches!(i.to_id, e::InputPeer::PeerSelf));
        assert_eq!(i.slug, offer.slug);
    }
}

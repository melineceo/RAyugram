//! Exercise the same TL invoice constructors used by checkout, offline.
use super::*;
use grammers_session::types::PeerId;

pub(crate) fn catalog() -> Catalog {
    let mut premium = Vec::new();
    for users in [1, 3, 5] {
        for (months, amount) in [(12, 253900), (6, 139900), (3, 104900)] {
            premium.push(
                t::PremiumGiftCodeOption {
                    users,
                    months,
                    store_product: Some(format!("premium-{months}")),
                    store_quantity: Some(users),
                    currency: "RUB".into(),
                    amount: amount * i64::from(users),
                }
                .into(),
            );
        }
        premium.push(
            t::PremiumGiftCodeOption {
                users,
                months: 12,
                store_product: None,
                store_quantity: None,
                currency: "XTR".into(),
                amount: 2500,
            }
            .into(),
        );
    }
    let stars = (1..=6)
        .map(|index| {
            t::StarsGiveawayOption {
                extended: index > 4,
                default: index == 1,
                stars: 500 * index,
                yearly_boosts: index as i32,
                store_product: Some("stars".into()),
                currency: "RUB".into(),
                amount: 84900 * index,
                winners: vec![
                    (1, 500 * index),
                    (2, 250 * index),
                    (3, 167 * index),
                    (3, 165 * index),
                    (0, 10),
                    (5, 0),
                ]
                .into_iter()
                .map(|(users, each)| {
                    t::StarsGiveawayWinnersOption {
                        default: users == 1,
                        users,
                        per_user_stars: each,
                    }
                    .into()
                })
                .collect(),
            }
            .into()
        })
        .collect();
    Catalog::parse(premium, stars)
}
pub(crate) fn limits() -> Limits {
    Limits {
        purchase: true,
        premium: 4,
        countries: 2,
        peers: 2,
        seconds: 86400 * 7,
    }
}
pub(crate) fn reference(id: i64) -> PeerRef {
    PeerRef {
        id: if id < 0 {
            PeerId::channel_unchecked(-id)
        } else {
            PeerId::user(id).unwrap()
        },
        auth: Default::default(),
    }
}
fn draw() -> Draw {
    Draw {
        peers: vec![reference(-34)],
        countries: vec!["RU".into(), "AT".into()],
        prize: "Книга".into(),
        only_new: true,
        visible: true,
        until: 1600,
    }
}
fn order() -> Order {
    Order {
        account: 42,
        chat: -1000000000012,
        nonce: 111,
        prize: Prize::Premium(catalog().durations(1, false)[0].clone()),
        audience: Audience::Random(draw()),
    }
}

#[test]
fn giveaways_are_typed_and_never_use_a_converted_stars_price() {
    let c = catalog();
    assert_eq!(c.presets(), [1, 3, 5]);
    assert_eq!(c.durations(1, false).len(), 3);
    assert_eq!(c.durations(3, false)[0].price.quantity, Some(3));
    assert!(c.durations(2, false).is_empty());
    let two = c.durations(2, true);
    assert_eq!(two[0].price.amount, 507800);
    assert_eq!(two[0].price.quantity, None);
    assert_eq!(two[0].price.product, None);
    assert_eq!(c.stars[0].winners, [(1, 500), (2, 250), (3, 167)]);
    let mut q = order();
    q.validate(limits(), &c, 1000).unwrap();
    let e::InputInvoice::PremiumGiftCode(invoice) = q.purpose(reference(-12)).unwrap().invoice()
    else {
        panic!()
    };
    let e::InputStorePaymentPurpose::InputStorePaymentPremiumGiveaway(p) = invoice.purpose else {
        panic!()
    };
    assert!(p.only_new_subscribers && p.winners_are_visible);
    assert_eq!(p.additional_peers.unwrap().len(), 1);
    assert_eq!(p.countries_iso2.unwrap(), ["RU", "AT"]);
    assert_eq!(p.prize_description.as_deref(), Some("Книга"));
    assert_eq!((p.random_id, p.until_date, p.amount), (111, 1600, 253900));
    let e::PremiumGiftCodeOption::Option(package) = invoice.option;
    assert_eq!(
        (package.months, package.users, package.amount),
        (12, 1, p.amount)
    );
    assert_eq!(package.store_product.as_deref(), Some("premium-12"));
    assert_eq!(package.store_quantity, Some(1));
    q.prize = Prize::Stars {
        bundle: c.stars[0].clone(),
        users: 3,
    };
    q.validate(limits(), &c, 1000).unwrap();
    let e::InputInvoice::Stars(i) = q.purpose(reference(-12)).unwrap().invoice() else {
        panic!()
    };
    let e::InputStorePaymentPurpose::InputStorePaymentStarsGiveaway(p) = i.purpose else {
        panic!()
    };
    assert_eq!(
        (p.stars, p.users, p.random_id, p.amount),
        (500, 3, 111, 84900)
    );
    assert_eq!(p.prize_description.as_deref(), Some("Книга"));
    assert_eq!(p.countries_iso2.unwrap(), ["RU", "AT"]);
    assert!(p.only_new_subscribers && p.winners_are_visible);
    assert!(q.check_total("RUB", 84900).is_ok());
    assert!(q.check_total("XTR", 84900).is_err());
    assert!(q.check_total("RUB", 84901).is_err());
    assert!(q.purpose(reference(-13)).is_err());
    assert!(q.purpose(reference(12)).is_err());
}
#[test]
fn recipient_invoice_omits_random_settings_and_has_exact_user_count() {
    let c = catalog();
    let mut q = order();
    q.prize = Prize::Premium(c.durations(2, true)[0].clone());
    q.audience = Audience::Recipients(vec![reference(31), reference(32)]);
    q.validate(limits(), &c, 1000).unwrap();
    let e::InputInvoice::PremiumGiftCode(i) = q.purpose(reference(-12)).unwrap().invoice() else {
        panic!()
    };
    let e::InputStorePaymentPurpose::InputStorePaymentPremiumGiftCode(p) = i.purpose else {
        panic!()
    };
    assert!(p.boost_peer.is_some() && p.message.is_none());
    assert_eq!(p.users.len(), 2);
    assert_eq!(p.amount, 507800);
    for ids in [
        vec![],
        vec![31],
        vec![31, 31],
        vec![31, 42],
        vec![-13, 31],
        vec![31, 32, 33],
    ] {
        q.audience = Audience::Recipients(ids.into_iter().map(reference).collect());
        assert!(q.validate(limits(), &c, 1000).is_err());
    }
}
#[test]
fn reject_stale_quotes_malformed_draw_and_prepaid_checkout() {
    let c = catalog();
    let mut q = order();
    let mut stale = c.clone();
    stale.premium[0].price.amount -= 100;
    assert!(q.validate(limits(), &stale, 1000).is_err());
    assert!(
        q.validate(
            Limits {
                purchase: false,
                ..limits()
            },
            &c,
            1000
        )
        .is_err()
    );
    for invalid in [
        Draw {
            peers: vec![reference(-12)],
            ..draw()
        },
        Draw {
            peers: vec![reference(-1), reference(-1)],
            ..draw()
        },
        Draw {
            peers: vec![reference(31)],
            ..draw()
        },
        Draw {
            countries: vec!["Ru".into()],
            ..draw()
        },
        Draw {
            countries: vec!["RU".into(), "RU".into()],
            ..draw()
        },
        Draw {
            countries: vec!["RU".into(), "AT".into(), "DE".into()],
            ..draw()
        },
        Draw {
            prize: "🌷".repeat(65),
            ..draw()
        },
        Draw {
            until: 1000,
            ..draw()
        },
        Draw {
            until: 1000 + limits().seconds + 1,
            ..draw()
        },
    ] {
        q.audience = Audience::Random(invalid);
        assert!(q.validate(limits(), &c, 1000).is_err());
    }
    q.audience = Audience::Random(Draw {
        prize: String::new(),
        peers: vec![],
        countries: vec![],
        ..draw()
    });
    q.prize = Prize::Stars {
        bundle: c.stars[0].clone(),
        users: 7,
    };
    assert!(q.validate(limits(), &c, 1000).is_err());
    q.prize = Prize::Paid(Prepaid {
        id: 91,
        count: 3,
        months: 12,
        stars: 0,
        boosts: 12,
        date: 100,
    });
    q.validate(
        Limits {
            purchase: false,
            ..limits()
        },
        &Catalog::default(),
        1000,
    )
    .unwrap();
    assert!(q.check_total("RUB", 0).is_err());
    let checked = q.purpose(reference(-12)).unwrap();
    assert!(checked.option.is_none());
    let e::InputStorePaymentPurpose::InputStorePaymentPremiumGiveaway(p) = checked.purpose else {
        panic!()
    };
    assert_eq!((p.amount, p.currency.as_str()), (0, ""));
    assert!(
        p.additional_peers.is_none() && p.countries_iso2.is_none() && p.prize_description.is_none()
    );
    q.audience = Audience::Recipients(vec![reference(31)]);
    assert!(q.validate(limits(), &c, 1000).is_err());
}

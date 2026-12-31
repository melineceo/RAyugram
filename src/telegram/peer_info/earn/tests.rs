use super::*;
use grammers_tl_types::types as t;

#[test]
fn revenue_keeps_sub_units_and_checks_the_unit_of_all_balances() {
    let star = |amount, nanos| e::StarsAmount::Amount(t::StarsAmount { amount, nanos });
    let ton = |amount| e::StarsAmount::StarsTonAmount(t::StarsTonAmount { amount });
    assert_eq!(
        amount(&star(i64::MAX, 500_000_001)),
        (Unit::Stars, i128::from(i64::MAX) * SCALE + 500_000_001)
    );
    assert_eq!(amount(&star(-1, -300)), (Unit::Stars, -SCALE - 300));
    assert_eq!(amount(&ton(33)), (Unit::Ton, 33));
    let raw = |available_balance| {
        e::StarsRevenueStatus::Status(t::StarsRevenueStatus {
            withdrawal_enabled: true,
            current_balance: star(2, 0),
            available_balance,
            overall_revenue: star(5, 1),
            next_withdrawal_at: Some(0),
        })
    };
    let value = Status::read(&raw(star(1, 25))).unwrap();
    assert_eq!(
        (value.current, value.available, value.overall, value.next),
        (2 * SCALE, SCALE + 25, 5 * SCALE + 1, None)
    );
    assert!(Status::read(&raw(ton(1))).is_err());
}

#[test]
fn ad_rules_and_programs_follow_the_channel_owner_and_server_config() {
    let config = Config::from([
        ("starref_connect_allowed".into(), 1),
        ("channel_restrict_sponsored_level_min".into(), 50),
        ("stars_revenue_withdrawal_max".into(), 500_000),
        ("stars_revenue_withdrawal_min".into(), 1200),
    ]);
    let owner = Access {
        owner: true,
        broadcast: true,
        level: 2,
        ..Default::default()
    };
    assert!(owner.programs(&config) && !owner.programs(&Default::default()));
    let ad = owner.ad_setting(&config).unwrap();
    assert_eq!((ad.level, ad.required), (2, 50));
    let limits = Limits::read(&config);
    assert_eq!(
        (limits.minimum, limits.maximum, limits.ton),
        (1200, 500_000, false)
    );
    for rights in [
        Access {
            owner: false,
            ..owner
        },
        Access {
            broadcast: false,
            ..owner
        },
    ] {
        assert!(!rights.programs(&config));
        assert!(rights.ad_setting(&config).is_none());
    }
    let bot = Access {
        bot: true,
        broadcast: false,
        ..owner
    };
    assert!(bot.programs(&config));
    assert!(bot.ad_setting(&config).is_none());
}

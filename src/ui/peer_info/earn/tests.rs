use super::*;
use crate::telegram::peer_info::earn::{Ledger, Status, Unavailable};
use grammers_session::types::{PeerAuth, PeerId, PeerRef};

fn fixture() -> Box<Report> {
    Box::new(Report {
        peer: PeerRef {
            id: PeerId::from_bot_api_dialog_id(-1_000_000_000_053).unwrap(),
            auth: PeerAuth::default(),
        },
        stars: Some(Book {
            status: Status {
                unit: Unit::Stars,
                current: 5000 * SCALE,
                available: 1200 * SCALE,
                overall: 6000 * SCALE,
                enabled: true,
                next: None,
            },
            rate: 0.013,
            hours: None,
            graph: None,
        }),
        ton: None,
        owner: true,
        bot: false,
        programs: true,
        ad_setting: Some(AdSetting {
            restricted: false,
            level: 1,
            required: 50,
        }),
        ads_url: None,
        limits: Limits {
            minimum: 1000,
            maximum: 2000,
            ton: false,
        },
        ledgers: vec![Ledger {
            tab: Tab::Stars(Flow::All),
            rows: vec![],
            next: Some("abc".into()),
        }],
        issues: vec![],
    })
}

#[test]
fn loading_uses_its_own_token_and_exact_ledger_offset() {
    let mut screen = Screen::default();
    let query = overview(View::Earn);
    assert!(screen.begin(3, &query));
    assert!(!screen.begin(4, &query));
    screen.receive(4, Err("stale".into()));
    assert_eq!(screen.token(), Some(3));
    screen.receive(3, Ok(Page::Earn(Reply::Overview(fixture()))));
    assert_eq!(screen.field, "1200");
    let tab = Tab::Stars(Flow::All);
    assert!(!screen.begin(
        5,
        &Query::More {
            tab,
            offset: "mismatch".into()
        }
    ));
    assert!(!screen.begin(
        5,
        &Query::More {
            tab: Tab::Ton,
            offset: "abc".into()
        }
    ));
    assert!(screen.begin(
        6,
        &Query::More {
            tab,
            offset: "abc".into()
        }
    ));
    screen.receive(
        6,
        Ok(Page::Earn(Reply::More(Ledger {
            tab,
            rows: vec![],
            next: None,
        }))),
    );
    assert!(screen.report.as_ref().unwrap().ledgers[0].next.is_none());
    assert!(!screen.begin(7, &Query::RestrictAds(true)));
    screen.set_level(50);
    assert!(screen.begin(8, &Query::RestrictAds(true)));
    screen.receive(8, Err("rejected".into()));
    assert!(
        !screen
            .report
            .as_ref()
            .unwrap()
            .ad_setting
            .unwrap()
            .restricted
    );
    assert_eq!(screen.notice.as_deref(), Some("rejected"));
}
#[test]
fn confirmation_is_bound_to_the_peer_screen_and_amount() {
    let mut screen = Screen::default();
    screen.load(fixture(), 1);
    let amount = Payout::Stars(1022);
    let preflight = Query::Withdraw(Withdrawal::Check(amount));
    let confirm = |amount| {
        Query::Withdraw(Withdrawal::Confirm(
            amount,
            zeroize::Zeroizing::new("offline".to_owned()),
        ))
    };
    assert!(!screen.begin(1, &confirm(amount)));
    assert!(screen.begin(2, &preflight));
    screen.receive(2, Ok(Page::Earn(Reply::Password(None))));
    assert!(!screen.begin(3, &confirm(Payout::Stars(1200))));
    assert!(!screen.begin(3, &confirm(Payout::Ton)));
    assert!(screen.begin(3, &confirm(amount)));
    screen.dialog = None;
    screen.receive(
        3,
        Ok(Page::Earn(Reply::Redirect(
            "https://example.invalid".into(),
        ))),
    );
    assert!(screen.redirect.is_none());
    assert!(screen.begin(4, &preflight));
    screen.receive(4, Ok(Page::Earn(Reply::Unavailable(Unavailable::Later))));
    assert!(matches!(
        screen.dialog,
        Some(Dialog::Blocked(Unavailable::Later))
    ));
    screen.report.as_mut().unwrap().owner = false;
    screen.dialog = None;
    assert!(!screen.begin(5, &preflight));
}

#[test]
fn render_units_and_limits_without_rounding_spendable_stars() {
    assert_eq!(number(1_200_000_000, Unit::Ton, false), "1,20");
    assert_eq!(number(-1_000_000_001, Unit::Ton, true), "−1,000000001");
    assert_eq!(number(5 * SCALE, Unit::Stars, true), "+5");
    assert_eq!(usd(100., 0.013), "≈$1,30");
    assert_eq!(usd(100., f64::NAN), "");
    let r = fixture();
    let mut book = r.stars.unwrap();
    book.status.available = 10_000 * SCALE;
    assert_eq!(withdraw::maximum(&book, r.limits), 2000);
    book.status.available = 1000 * SCALE - 1;
    assert_eq!(withdraw::maximum(&book, r.limits), 999);
}

struct Harness {
    ctx: egui::Context,
    app: RAyugramApp,
    labels: Vec<(String, Pos2)>,
    opened: Vec<String>,
    copied: Vec<String>,
}

const MOCK_AD: &str = "https://example.invalid/campaign";

impl Harness {
    fn new() -> Self {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.account.id = 1;
        app.screen = crate::app::Screen::Main;
        let mut chat = crate::app::test_dialog(-1_000_000_000_053);
        chat.kind = crate::model::ChatKind::Channel;
        chat.broadcast = true;
        app.peer_info.chat = Some(chat.id);
        app.peer_info.linked = Some(chat);
        app.peer_info.view = View::Earn;
        let mut report = fixture();
        report.ads_url = Some(MOCK_AD.into());
        report.ledgers[0].rows.push(Record {
            tx: crate::telegram::store_settings::Transaction {
                id: "isolated-reaction".into(),
                partner: "Example".into(),
                cover: None,
                post: Some((10, "t.me/c/53/10".into(), false)),
                peer: Some(123),
                title: "Example".into(),
                description: "Звёздная реакция".into(),
                detail: String::new(),
                date: 123,
                amount: "+5".into(),
                outgoing: false,
                url: None,
                gift: None,
            },
            actor: None,
            amount: 5 * SCALE,
            period: None,
            pending: false,
            failed: false,
            refund: false,
        });
        let mut state = Box::<Screen>::default();
        state.load(report, 1);
        app.peer_info.earn = Some(state);
        let mut this = Self {
            ctx,
            app,
            labels: vec![],
            opened: vec![],
            copied: vec![],
        };
        this.stabilize();
        this
    }
    fn state(&self) -> &Screen {
        self.app.peer_info.earn.as_deref().unwrap()
    }
    fn frame(&mut self, events: Vec<egui::Event>) {
        let mut out = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.))),
                events,
                ..Default::default()
            },
            |root| {
                let mut rect = root.max_rect();
                rect.min.y += 24.;
                let mut content = root.new_child(egui::UiBuilder::new().max_rect(rect));
                super::super::show_overlay(&mut content, &mut self.app);
            },
        );
        // This harness inspects shapes and commands without a GPU backend.
        out.textures_delta.clear();
        for command in out.platform_output.commands {
            match command {
                egui::OutputCommand::OpenUrl(u) => self.opened.push(u.url),
                egui::OutputCommand::CopyText(t) => self.copied.push(t),
                _ => {}
            }
        }
        self.labels = out
            .shapes
            .iter()
            .filter_map(|item| match &item.shape {
                egui::Shape::Text(t) if item.clip_rect.contains(t.pos) => {
                    Some((t.galley.job.text.clone(), t.pos + vec2(4., 7.)))
                }
                _ => None,
            })
            .collect();
    }
    fn stabilize(&mut self) {
        for _ in 0..3 {
            self.frame(vec![]);
        }
    }
    fn at(&self, start: &str) -> Pos2 {
        self.labels
            .iter()
            .rev()
            .find(|(s, _)| s.starts_with(start))
            .unwrap_or_else(|| panic!("missing {start} in {:?}", self.labels))
            .1
    }
    fn press(&mut self, at: Option<Pos2>, button: egui::PointerButton) {
        for pressed in [true, false] {
            self.frame(if let Some(pos) = at {
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        button,
                        pos,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]
            } else {
                vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    repeat: false,
                    pressed,
                    modifiers: Default::default(),
                }]
            });
        }
        self.stabilize();
    }
    fn click(&mut self, label: &str, button: egui::PointerButton) {
        self.press(Some(self.at(label)), button);
    }
}

#[test]
fn only_owner_sees_funded_bot_currencies_and_can_return_to_the_editor() {
    use super::super::bot;
    use crate::telegram::peer_info::{Info, Overview, bot::Details};
    use egui::PointerButton::*;
    let mut h = Harness::new();
    let mut chat = crate::app::test_dialog(52);
    chat.kind = crate::model::ChatKind::Private;
    chat.bot = true;
    chat.title = "Example bot".into();
    let p = &mut h.app.peer_info;
    p.chat = Some(chat.id);
    p.linked = Some(chat.clone());
    p.earn = None;
    p.view = View::Details;
    p.result = Some(Ok(Info {
        bot: Some(Details {
            editable: true,
            name: chat.title.clone(),
            ..Default::default()
        }),
        show_balance: true,
        can_view_revenue: true,
        ..Default::default()
    }));
    p.overview = Some(Ok(Overview {
        balance: Some("0".into()),
        ton: None,
        ..Default::default()
    }));
    h.stabilize();
    let hidden = |h: &Harness| {
        !h.labels
            .iter()
            .any(|(s, _)| matches!(s.as_str(), "Баланс" | "Звёзды" | "Toncoin"))
    };
    assert!(hidden(&h));
    let data = h.app.peer_info.overview.as_mut().unwrap().as_mut().unwrap();
    data.ton = Some(1_200_000_000);
    data.balance = Some("18".into());
    h.stabilize();
    assert!(h.at("Баланс").y < h.at("Toncoin").y && h.at("Toncoin").y < h.at("Звёзды").y);
    h.click("Toncoin", Secondary);
    assert!(h.app.peer_info.view == View::Details);
    h.click("Toncoin", Primary);
    assert!(h.app.peer_info.view == View::Earn);
    h.press(None, Primary);
    assert!(h.app.peer_info.view == View::Details);
    bot::apply(&mut h.app, &chat, bot::Action::Edit);
    h.stabilize();
    assert_eq!(h.labels.iter().filter(|(s, _)| s == "Звёзды").count(), 2);
    h.click("Звёзды", Primary);
    assert!(h.app.peer_info.view == View::Revenue);
    h.press(None, Primary);
    assert!(h.app.peer_info.view == View::Details);
    assert_eq!(h.app.peer_info.bot.dialog, Some(bot::Dialog::Edit));
    assert!(h.labels.iter().any(|(s, _)| s == "Сохранить"));
    h.app.peer_info.bot.dialog = None;
    h.app
        .peer_info
        .result
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap()
        .bot
        .as_mut()
        .unwrap()
        .editable = false;
    h.stabilize();
    assert!(hidden(&h));
}

#[test]
fn ads_menu_and_withdrawal_are_separate_actions_in_the_live_widget() {
    use egui::PointerButton::*;
    let mut h = Harness::new();
    let ads = h.at("Купить рекламу");
    let payout = h.at("Вывести");
    assert!((ads.y - payout.y).abs() < 1. && payout.x < 474. && ads.x > 486.);
    h.press(Some(ads), Secondary);
    h.click("Копировать ссылку", Primary);
    assert_eq!(h.copied, [MOCK_AD]);
    assert!(h.opened.is_empty());
    h.press(Some(ads), Primary);
    assert_eq!(h.opened, [MOCK_AD]);
    h.press(Some(payout), Secondary);
    assert!(h.state().pending.is_none());
    h.press(Some(payout), Primary);
    let (token, pending) = h.state().pending.unwrap();
    assert_eq!(pending, Pending::Money(Payout::Stars(1200)));
    h.app
        .peer_info
        .earn
        .as_mut()
        .unwrap()
        .receive(token, Ok(Page::Earn(Reply::Password(None))));
    h.stabilize();
    assert!(matches!(h.state().dialog, Some(Dialog::Money(_))));
    h.click("Отмена", Primary);
    assert!(h.state().dialog.is_none());
    assert!(h.state().pending.is_none());
    assert_eq!(h.opened, [MOCK_AD]);
}

#[test]
fn earning_programs_and_receipt_return_to_the_same_ledger() {
    use egui::PointerButton::*;
    let mut h = Harness::new();
    let row = h.at("Звёздная реакция");
    h.press(Some(row), Secondary);
    assert!(h.state().dialog.is_none());
    h.press(Some(row), Primary);
    assert!(matches!(
        h.state().dialog,
        Some(Dialog::Receipt(Tab::Stars(Flow::All), _))
    ));
    h.at("ОК");
    h.press(None, Primary);
    assert!(h.state().dialog.is_none());
    h.click("Заработать звёзды", Secondary);
    assert!(!h.state().programs);
    h.click("Заработать звёзды", Primary);
    assert!(h.state().programs);
    h.at("Партнёрские программы");
    h.press(None, Primary);
    assert!(!h.state().programs);
    assert_eq!(h.at("Звёздная реакция"), row);
    assert!(h.opened.is_empty());
}

#[test]
fn bursts_update_the_balance_without_changing_the_typed_amount_or_resetting_a_chart() {
    let mut s = Screen::default();
    let mut status = fixture().stars.unwrap().status;
    assert!(s.begin(19, &overview(View::Earn)));
    status.available = 1500 * SCALE;
    s.status_changed(status);
    s.receive(19, Ok(Page::Earn(Reply::Overview(fixture()))));
    assert_eq!(s.field, "1500");
    s.field = "1111".into();
    for value in 0..12 {
        status.current += value * SCALE;
        s.status_changed(status);
    }
    assert_eq!(s.field, "1111");
    let tab = Tab::Stars(Flow::All);
    assert_eq!(s.refresh, [tab]);
    let ctx = egui::Context::default();
    s.refresh_at = None;
    let q = s.refresh_query(&ctx).unwrap();
    assert!(s.begin(20, &q));
    assert!(s.refresh_query(&ctx).is_none());
    assert!(s.refresh.is_empty());
    status.available = 999 * SCALE;
    s.status_changed(status);
    assert_eq!(s.field, "999");
    s.receive(
        20,
        Ok(Page::Earn(Reply::Refreshed(
            Ledger {
                tab,
                rows: vec![],
                next: None,
            },
            Some(MOCK_AD.into()),
        ))),
    );
    assert_eq!(s.revision, 19);
    assert_eq!(s.refresh, [tab]);
    let r = s.report.as_ref().unwrap();
    assert_eq!(r.stars.as_ref().unwrap().status, status);
    assert_eq!(r.ads_url.as_deref(), Some(MOCK_AD));
    assert!(r.ledgers[0].next.is_none());
    assert_eq!(format!("{:?}", Reply::Overview(r.clone())), "EarnOverview");
    assert!(!format!("{:?}", Reply::Redirect(MOCK_AD.into())).contains(MOCK_AD));
}

#[test]
fn live_balances_only_follow_the_matching_profile_in_the_authenticated_session() {
    let mut h = Harness::new();
    let app = &mut h.app;
    let id = app.peer_info.chat.unwrap();
    let channel = app.peer_info.linked.clone().unwrap();
    let other = crate::app::test_dialog(52);
    app.chats.extend([channel.clone(), other.clone()]);
    app.auth_generation = 7;
    app.peer_info.overview = Some(Ok(Default::default()));
    app.selected_chat = Some(id);
    app.open_peer_window(other.id);
    let mut children = 0;
    app.for_each_child(|child| {
        children += 1;
        child.peer_info.chat = Some(id);
        child.peer_info.overview = Some(Ok(Default::default()));
    });
    assert_eq!(children, 1);
    let mut status = fixture().stars.unwrap().status;
    status.current = 17 * SCALE;
    let update = super::super::revenue_status;
    for (account, generation, chat) in [(2, 7, id), (1, 5, id), (1, 7, other.id)] {
        update(app, account, generation, chat, status);
    }
    let balance = |a: &RAyugramApp| {
        a.peer_info
            .overview
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .balance
            .clone()
    };
    assert_eq!(balance(app), None);
    app.for_each_child(|child| assert_eq!(balance(child), None));
    update(app, 1, 7, id, status);
    assert_eq!(balance(app).as_deref(), Some("17"));
    app.for_each_child(|child| assert_eq!(balance(child).as_deref(), Some("17")));
    assert_eq!(
        h.state()
            .report
            .as_ref()
            .unwrap()
            .stars
            .as_ref()
            .unwrap()
            .status,
        status
    );
}

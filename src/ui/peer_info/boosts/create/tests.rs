use super::*;
use boosts::{sample_catalog, sample_limits, sample_peer};
use egui::{
    Event as Input,
    PointerButton::{self, Primary, Secondary},
};

fn choice(id: i64) -> Choice {
    Choice {
        reference: sample_peer(id),
        title: format!("Demo {id}"),
        username: None,
        group: false,
        flags: Default::default(),
        members: None,
        presence: None,
    }
}
fn channel() -> Chat {
    let mut chat = crate::app::test_dialog(-1000000000012);
    chat.title = "Test".into();
    chat.kind = ChatKind::Channel;
    chat.broadcast = true;
    chat
}
fn form() -> Form {
    let mut form = Form::new(42, &channel(), sample_limits(), None, 88);
    form.receive(
        &Query::Catalog,
        Ok(Page::Boosts(Reply::Catalog(sample_catalog()))),
    );
    form
}
#[test]
fn offer_retains_nonce_on_back_discards_hidden_text_and_drops_recipients_for_stars() {
    let mut f = form();
    let now = server_time();
    let original = f.offer(now).unwrap();
    assert_ne!(original.nonce, 0);
    assert_eq!(original, f.offer(now).unwrap());
    assert_eq!(f.months, 12);
    assert_eq!(f.boosts(), 4);
    f.recipients = vec![choice(31), choice(32)];
    f.normalize();
    assert!(f.specific());
    assert_eq!(f.boosts(), 8);
    let gift = f.offer(now).unwrap();
    assert_ne!(gift.nonce, original.nonce);
    assert!(matches!(&gift.audience,Audience::Recipients(ids) if ids.len()==2));
    f.stars = true;
    f.count = 3;
    f.peers.push(choice(-55));
    f.countries.push("AT".into());
    f.description = "  Prize  ".into();
    f.normalize();
    assert_eq!(f.boosts(), 1);
    let credits = f.offer(now).unwrap();
    assert!(matches!(credits.prize, Prize::Stars { users: 3, .. }));
    assert!(
        matches!(&credits.audience,Audience::Random(d) if d.prize.is_empty() && d.peers==[sample_peer(-55)] && d.countries==["AT"])
    );
    f.additional = true;
    f.visible = true;
    let changed = f.offer(now).unwrap();
    assert_ne!(changed.nonce, credits.nonce);
    assert!(matches!(&changed.audience,Audience::Random(d) if d.prize=="Prize" && d.visible));
    f.count = 7;
    f.normalize();
    assert_eq!(f.count, 1);
}
#[test]
fn defaults_follow_local_calendar_and_configured_deadline() {
    let now = Local
        .with_ymd_and_hms(2026, 12, 27, 19, 58, 27)
        .earliest()
        .unwrap();
    let due = local(initial_date(now.timestamp(), 604800).into());
    assert_eq!(
        due.format("%d.%m.%Y %H:%M:%S").to_string(),
        "30.12.2026 20:00:27"
    );
    assert_eq!(
        initial_date(now.timestamp(), 86400) as i64,
        now.timestamp() + 86400
    );
}
#[test]
fn checkout_callbacks_are_scoped_to_active_order_and_account() {
    let mut f = form();
    let invoice = f.offer(server_time()).unwrap();
    f.checkout = Some(invoice.clone());
    let mut app = App::isolated(&egui::Context::default());
    let mut screen = Screen::new(f.chat);
    screen.create = Some(Box::new(f));
    app.peer_info.boosts = Some(Box::new(screen));
    let result = |app: &App| {
        app.peer_info
            .boosts
            .as_ref()
            .unwrap()
            .create
            .as_ref()
            .unwrap()
            .result
    };
    app.account.id = 43;
    checkout_finished(&mut app, &invoice, "paid");
    assert_eq!(result(&app), None);
    app.account.id = 42;
    let mut stale = (*invoice).clone();
    stale.nonce ^= 1;
    checkout_finished(&mut app, &stale, "paid");
    assert_eq!(result(&app), None);
    // Exercise the actual invoice close path, including its return to mini apps.
    let ctx = app.context.clone();
    assert!(settings_store::open_invoice(
        &mut app,
        Source::Giveaway(invoice.clone())
    ));
    for escape in [false, false, false, true] {
        let mut raw = egui::RawInput::default();
        if escape {
            raw.events.push(Input::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
        }
        let mut output = ctx.run_ui(raw, |ui| {
            assert_eq!(settings_store::show_invoice(ui, &mut app), None);
        });
        output.textures_delta.clear();
    }
    checkout_finished(&mut app, &invoice, "paid");
    assert!(matches!(result(&app), Some("cancelled" | "failed")));
}
struct Harness {
    app: App,
    screen: Screen,
    chat: Chat,
    labels: Vec<(String, Pos2)>,
}
impl Harness {
    fn new(f: Form) -> Self {
        let mut app = App::isolated(&egui::Context::default());
        app.account.id = f.account;
        let mut screen = Screen::new(f.chat);
        screen.create = Some(Box::new(f));
        let mut h = Self {
            app,
            screen,
            chat: channel(),
            labels: vec![],
        };
        h.settle();
        h
    }
    fn form(&self) -> &Form {
        self.screen.create.as_deref().unwrap()
    }
    fn frame(&mut self, events: Vec<Input>) {
        let ctx = self.app.context.clone();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.))),
                events,
                ..Default::default()
            },
            |ui| {
                let mut body = ui.max_rect();
                body.min.y += 24.;
                ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                    self.screen.form_dialog(ui, &mut self.app, &self.chat);
                });
            },
        );
        output.textures_delta.clear();
        self.labels = output
            .shapes
            .iter()
            .filter_map(|x| match &x.shape {
                egui::Shape::Text(t) => Some((
                    t.galley.job.text.clone(),
                    t.pos + t.galley.rect.center().to_vec2(),
                )),
                _ => None,
            })
            .collect();
    }
    fn settle(&mut self) {
        for _ in 0..5 {
            self.frame(vec![]);
        }
    }
    fn find(&self, part: &str) -> Pos2 {
        self.labels
            .iter()
            .find(|(s, _)| s.contains(part))
            .unwrap_or_else(|| panic!("No {part} in {:?}", self.labels))
            .1
    }
    fn click(&mut self, pos: Pos2, button: PointerButton) {
        self.frame(vec![Input::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![Input::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Default::default(),
            }]);
        }
        self.settle();
    }
    fn escape(&mut self) {
        for pressed in [true, false] {
            self.frame(vec![Input::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Default::default(),
            }]);
        }
        self.settle();
    }
}
#[test]
fn live_size_star_and_premium_picker_clicks_without_worker() {
    let mut h = Harness::new(form());
    let stars = h.find("Звёзды Telegram");
    assert!((stars.y - 319.).abs() < 4., "{stars:?}");
    h.click(stars, Secondary);
    assert!(!h.form().stars);
    h.click(stars, Primary);
    assert!(h.form().stars);
    let more = h.find("Показать больше");
    h.click(more, Secondary);
    assert!(!h.form().expanded);
    h.click(more, Primary);
    assert!(h.form().expanded);
    let premium = h.find("Telegram Premium");
    h.click(premium, Primary);
    assert!(h.form().people.as_ref().is_some_and(|p| p.users));
    let clear = h.find("Случайный выбор");
    h.click(clear, Secondary);
    assert!(h.form().people.is_some());
    h.click(clear, Primary);
    assert!(!h.form().stars && h.form().people.is_none());
    let button = h.find("Начать розыгрыш");
    h.click(button, Secondary);
    assert!(h.form().previous.is_none());
    // No worker in isolated mode and no dispatch to any payment provider.
    h.click(button, Primary);
    assert!(h.form().previous.is_some() && h.form().checkout.is_none());
    h.escape();
    assert!(h.screen.create.is_none());
}
#[test]
fn repeated_participant_click_chooses_countries_and_escape_discards_only_this_layer() {
    let mut h = Harness::new(form());
    let only = h.find("Только новые подписчики");
    h.click(only, Secondary);
    assert!(!h.form().only_new);
    h.click(only, Primary);
    assert!(h.form().only_new && h.form().country.is_none());
    h.click(only, Primary);
    assert!(h.form().country.is_some());
    let austria = h.find("Austria");
    h.click(austria, Primary);
    h.escape();
    assert!(h.form().only_new && h.form().country.is_none() && h.form().countries.is_empty());
    h.click(only, Primary);
    h.click(austria, Primary);
    let save = h.find("Сохранить");
    h.click(save, Primary);
    assert_eq!(h.form().countries, ["AT"]);
    let add = h.find("Добавить группу или канал");
    h.click(add, Secondary);
    assert!(h.form().people.is_none());
    h.click(add, Primary);
    assert!(h.form().people.as_ref().is_some_and(|p| !p.users));
    h.escape();
    assert!(h.form().people.is_none() && h.form().countries == ["AT"]);
}
#[test]
fn prepaid_is_only_launched_from_second_explicit_confirmation() {
    let p = Prepaid {
        id: 34,
        count: 3,
        months: 0,
        stars: 500,
        boosts: 1,
        date: 100,
    };
    let mut h = Harness::new(Form::new(42, &channel(), sample_limits(), Some(p), 93));
    let launch = h.find("Начать розыгрыш");
    h.click(launch, Primary);
    assert!(h.form().confirm && h.form().previous.is_none());
    h.escape();
    assert!(!h.form().confirm && h.form().previous.is_none());
    h.click(launch, Primary);
    let ok = h.find("ОК");
    h.click(ok, Secondary);
    assert!(h.form().confirm && h.form().previous.is_none());
    h.click(ok, Primary);
    assert_eq!(h.form().previous.as_ref().unwrap().nonce, p.id);
    assert!(!h.form().confirm && h.form().checkout.is_none() && h.screen.pending.is_none());
}

fn matched(items: Vec<Choice>, next: Option<i32>) -> Result<Page, String> {
    Ok(Page::Boosts(Reply::Choices(boosts::Matches {
        choices: items,
        next,
        broadcasts: Default::default(),
    })))
}
#[test]
fn private_channel_requires_explicit_add_and_save_in_draft() {
    let mut f = form();
    let mut picker = people::Picker::new(false, &[]);
    picker.receive(
        &boosts::Search {
            users: false,
            query: String::new(),
            offset: 0,
        },
        matched(vec![choice(-55)], None),
    );
    f.people = Some(picker);
    let mut h = Harness::new(f);
    let entry = egui::pos2(436., 366.);
    h.click(entry, Secondary);
    assert!(!h.labels.iter().any(|(t, _)| t == "Частный канал"));
    h.click(entry, Primary);
    assert!(h.find("Частный канал").y > 450.);
    h.escape();
    assert!(h.form().people.is_some());
    assert!(h.form().peers.is_empty());
    h.click(entry, Primary);
    let add = h.find("Добавить");
    h.click(add, Secondary);
    assert!(h.find("Частный канал").y > 450.);
    h.click(add, Primary);
    assert!(h.form().peers.is_empty());
    let save = h.find("Сохранить");
    h.click(save, Primary);
    assert!(h.form().people.is_none());
    assert_eq!(h.form().peers.len(), 1);
    assert_eq!(h.form().peers[0].reference, sample_peer(-55));
    assert!(h.form().checkout.is_none() && h.form().previous.is_none());
}

use super::*;
use crate::telegram::peer_info::gifts::{Batch, convertible};
use egui::PointerButton::{Primary, Secondary};
use grammers_tl_types::types as t;

fn ordinary(date: i32) -> Gift {
    let sticker: e::Document = t::Document {
        id: 9400,
        access_hash: Default::default(),
        file_reference: Default::default(),
        date: Default::default(),
        mime_type: "application/x-tgsticker".into(),
        size: 128,
        thumbs: Default::default(),
        video_thumbs: Default::default(),
        dc_id: Default::default(),
        attributes: Default::default(),
    }
    .into();
    let gift = t::StarGift {
        limited: Default::default(),
        sold_out: Default::default(),
        birthday: Default::default(),
        require_premium: Default::default(),
        limited_per_user: Default::default(),
        peer_color_available: Default::default(),
        auction: Default::default(),
        id: 123,
        sticker: sticker.clone(),
        stars: 50,
        availability_remains: Default::default(),
        availability_total: Default::default(),
        availability_resale: Default::default(),
        convert_stars: 43,
        first_sale_date: Default::default(),
        last_sale_date: Default::default(),
        upgrade_stars: Default::default(),
        resell_min_stars: Default::default(),
        title: Default::default(),
        released_by: Default::default(),
        per_user_total: Default::default(),
        per_user_remains: Default::default(),
        locked_until_date: Default::default(),
        auction_slug: Default::default(),
        gifts_per_round: Default::default(),
        auction_start_date: Default::default(),
        upgrade_variants: Default::default(),
        background: Default::default(),
    };
    let raw = t::SavedStarGift {
        name_hidden: Default::default(),
        unsaved: Default::default(),
        refunded: Default::default(),
        can_upgrade: Default::default(),
        pinned_to_top: Default::default(),
        upgrade_separate: Default::default(),
        from_id: Some(t::PeerUser { user_id: 2 }.into()),
        date: date,
        gift: gift.into(),
        message: Default::default(),
        msg_id: Some(64),
        saved_id: Default::default(),
        convert_stars: Some(43),
        upgrade_stars: Default::default(),
        can_export_at: Default::default(),
        transfer_stars: Default::default(),
        can_transfer_at: Default::default(),
        can_resell_at: Default::default(),
        collection_id: Default::default(),
        prepaid_upgrade_hash: Default::default(),
        drop_original_details_stars: Default::default(),
        gift_num: Default::default(),
        can_craft_at: Default::default(),
    };
    Gift {
        raw: std::sync::Arc::new(raw),
        id: Some(Id::User(64)),
        model: Item::from_raw(sticker).unwrap(),
        pattern: None,
        colors: None,
        sender: Some(2),
    }
}
#[test]
fn only_a_current_exchange_amount_and_sender_can_be_confirmed() {
    let gift = ordinary(100);
    let mut data = (*gift.raw).clone();
    assert_eq!(convertible(&data, 105, 20), Some(43));
    assert_eq!(convertible(&data, 120, 20), None);
    assert_eq!(convertible(&data, 90, 20), None);
    data.refunded = true;
    assert_eq!(convertible(&data, 105, 20), None);
    data.refunded = false;
    data.from_id = None;
    assert_eq!(convertible(&data, 105, 20), None);
}
#[test]
fn filtered_and_stale_pages_do_not_overwrite_the_profile_or_repeat_edits() {
    let mut state = State::default();
    let all = Filter::default();
    let subset = Filter {
        collection: 8,
        ..all
    };
    assert!(state.gifts.begin(1, &Query::Preview));
    state.gifts.reset(all);
    assert!(state.gifts.begin(2, &Query::List(all, String::new())));
    assert!(!state.awaiting(1));
    assert!(state.awaiting(2));
    state.receive_page(
        2,
        Ok(Page::Gifts(Box::new(Batch {
            total: 19,
            gifts: vec![ordinary(90)],
            next: Some("page2".into()),
            ..Default::default()
        }))),
    );
    assert!(state.gifts.more());
    state.gifts.reset(subset);
    assert!(state.gifts.begin(3, &Query::List(subset, String::new())));
    state.receive_page(3, Ok(Page::Gifts(Box::default())));
    assert_eq!(state.gifts.preview.len(), 1);
    assert_eq!(state.gifts.total, Some(19));
    let edit = Query::Edit(Edit::Show(Id::User(64), false));
    assert!(state.gifts.begin(4, &edit));
    assert!(!state.gifts.begin(5, &edit));
    state.receive_page(4, Err("busy".into()));
    assert!(!state.gifts.more());
    let mut picker = Selection {
        id: 8,
        ..Default::default()
    };
    picker.toggle(Id::User(1), true);
    picker.toggle(Id::User(2), false);
    picker.toggle(Id::User(3), false);
    picker.toggle(Id::User(3), false);
    let Some(Edit::Update(8, added, removed)) = picker.save() else {
        panic!("selection missing")
    };
    assert_eq!(added, [Id::User(2)]);
    assert_eq!(removed, [Id::User(1)]);
}

fn output(
    ctx: &egui::Context,
    app: &mut RAyugramApp,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.))),
            events,
            ..Default::default()
        },
        |ui| {
            let rect = ui.max_rect().with_min_y(24.);
            let mut content = ui.new_child(egui::UiBuilder::new().max_rect(rect));
            show_overlay(&mut content, app);
        },
    );
    out.textures_delta.clear();
    out
}
fn frame(ctx: &egui::Context, app: &mut RAyugramApp, events: Vec<egui::Event>) -> Vec<String> {
    output(ctx, app, events)
        .shapes
        .iter()
        .filter_map(|s| {
            if let egui::Shape::Text(t) = &s.shape {
                Some(t.galley.job.text.clone())
            } else {
                None
            }
        })
        .collect()
}
fn click(
    ctx: &egui::Context,
    app: &mut RAyugramApp,
    pos: Pos2,
    button: egui::PointerButton,
) -> Vec<String> {
    for pressed in [true, false] {
        frame(
            ctx,
            app,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    button,
                    pos,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
        );
    }
    for _ in 0..3 {
        frame(ctx, app, vec![]);
    }
    frame(ctx, app, vec![])
}
fn ready(ctx: &egui::Context, mine: bool) -> RAyugramApp {
    let mut app = RAyugramApp::isolated(ctx);
    app.account.id = 1;
    app.screen = crate::app::Screen::Main;
    let mut chat = crate::app::test_dialog(if mine { 1 } else { 19 });
    chat.kind = ChatKind::Private;
    open_link(&mut app, chat);
    app.peer_info.result = Some(Ok(Info {
        gift_count: 1,
        manage_gifts: mine,
        ..Default::default()
    }));
    app.peer_info.view = View::Gifts;
    app.peer_info.gifts.initial = true;
    app.peer_info.gifts.convert_period = 3600;
    app.peer_info
        .gifts
        .rows
        .push(ordinary(crate::telegram::clock::server_time() as i32 - 1));
    for _ in 0..4 {
        frame(ctx, &mut app, vec![]);
    }
    app
}
#[test]
fn gift_actions_depend_on_owner_and_mouse_button() {
    for mine in [false, true] {
        let ctx = egui::Context::default();
        let mut app = ready(&ctx, mine);
        let menu = click(&ctx, &mut app, pos2(475., 186.), Secondary);
        assert_eq!(menu.iter().any(|v| v == "Скрыть"), mine, "{menu:?}");
        assert!(app.peer_info.gifts.dialog.is_none());
        egui::Popup::close_all(&ctx);
        frame(&ctx, &mut app, vec![]);
        let body = click(&ctx, &mut app, pos2(475., 186.), Primary);
        assert!(
            matches!(
                app.peer_info.gifts.dialog,
                Some(dialogs::Dialog::Details(0))
            ),
            "{body:?}"
        );
        assert_eq!(
            body.iter().any(|v| v.starts_with("продать за")),
            mine,
            "{body:?}"
        );
        assert!(app.peer_info.gifts.pending.is_none());
    }
}
#[test]
fn real_dots_and_sort_menu_only_schedule_a_read() {
    for mine in [true, false] {
        let ctx = egui::Context::default();
        let mut app = ready(&ctx, mine);
        let menu = click(&ctx, &mut app, pos2(608., 93.), Primary);
        assert!(menu.iter().any(|v| v == "По цене"), "{menu:?}");
        assert_eq!(menu.iter().any(|v| v == "Видимые"), mine);
        assert_eq!(menu.iter().any(|v| v == "Добавить коллекцию"), mine);
        assert!(app.peer_info.gifts.edit.is_none());
    }
}

#[test]
fn an_anonymous_saved_gift_has_neither_a_public_userpic_nor_a_from_row() {
    let ctx = egui::Context::default();
    let mut app = ready(&ctx, true);
    let gift = &mut app.peer_info.gifts.rows[0];
    gift.sender = Some(1);
    let raw = std::sync::Arc::make_mut(&mut gift.raw);
    raw.name_hidden = true;
    raw.from_id = Some(t::PeerUser { user_id: 1 }.into());
    raw.convert_stars = None;
    raw.unsaved = true;
    assert_eq!(gift.tile_sender(), None);
    assert!(gift.saved_by_self(1));
    let body = click(&ctx, &mut app, pos2(475., 186.), Primary);
    for line in [
        "Сохранённый подарок",
        "Дата",
        "Стоимость",
        "Вы можете добавить этот подарок в профиль.",
        "Имя отправителя видите только Вы.",
        "Добавить в профиль",
    ] {
        assert!(body.iter().any(|v| v == line), "{line}: {body:?}");
    }
    assert!(
        !body
            .iter()
            .any(|v| v == "От" || v.contains("Подробнее о звёздах"))
    );
    assert!(app.peer_info.gifts.pending.is_none());
}

#[test]
fn hiding_the_sender_is_independent_of_saving_the_gift_to_the_profile() {
    let mut gift = ordinary(1000);
    for hidden in [false, true] {
        for anonymous in [false, true] {
            let raw = std::sync::Arc::make_mut(&mut gift.raw);
            raw.unsaved = hidden;
            raw.name_hidden = anonymous;
            assert_eq!(gift.tile_sender(), (!anonymous).then_some(2));
            assert_eq!(gift.sender, Some(2));
            assert!(!gift.saved_by_self(1));
        }
    }
}

fn collectible() -> Gift {
    let mut g = ordinary(100);
    let raw = std::sync::Arc::make_mut(&mut g.raw);
    raw.gift = t::StarGiftUnique {
        require_premium: Default::default(),
        resale_ton_only: Default::default(),
        theme_available: Default::default(),
        burned: Default::default(),
        crafted: Default::default(),
        id: 18,
        gift_id: Default::default(),
        title: "Snow".into(),
        slug: "Snow-80".into(),
        num: 80,
        owner_id: Some(t::PeerUser { user_id: 1 }.into()),
        owner_name: Default::default(),
        owner_address: Default::default(),
        attributes: Default::default(),
        availability_issued: Default::default(),
        availability_total: Default::default(),
        gift_address: Default::default(),
        resell_amount: Default::default(),
        released_by: Default::default(),
        value_amount: Default::default(),
        value_currency: Default::default(),
        value_usd_amount: Default::default(),
        theme_peer: Default::default(),
        peer_color: Default::default(),
        host_id: Default::default(),
        offer_min_stars: Default::default(),
        craft_chance_permille: Default::default(),
    }
    .into();
    raw.transfer_stars = Some(5);
    raw.pinned_to_top = true;
    g
}

#[test]
fn public_link_reordered_refunded_or_foreign_gift_cannot_claim_an_owners_actions() {
    let mut state = List::default();
    state.rows.push(collectible());
    assert!(state.opened(None, 18, "Snow-80").is_none());
    assert!(state.opened(Some(0), 18, "snow-80").is_some());
    assert!(state.opened(Some(0), 17, "Snow-80").is_none());
    assert!(state.opened(Some(0), 18, "Snow-81").is_none());
    let g = &mut state.rows[0];
    let saved = market::Owned::get(g, 1).unwrap();
    assert!(market::Owned::get(g, 2).is_none());
    use market::{Change, Price};
    let transfer = Change::Transfer(saved.clone(), 2);
    let sale = Change::List(saved.clone(), Price::Stars(20), Price::Stars(15));
    assert!(transfer.verify(g, 199).is_ok());
    std::sync::Arc::make_mut(&mut g.raw).can_transfer_at = Some(200);
    assert!(transfer.verify(g, 199).is_err());
    assert!(sale.verify(g, 199).is_ok());
    std::sync::Arc::make_mut(&mut g.raw).can_resell_at = Some(201);
    assert!(sale.verify(g, 200).is_err());
    assert!(Change::Unlist(saved).verify(g, 200).is_ok());
    std::sync::Arc::make_mut(&mut g.raw).transfer_stars = Some(6);
    assert!(transfer.verify(g, 304).is_err());
    std::sync::Arc::make_mut(&mut g.raw).refunded = true;
    assert!(market::Owned::get(g, 1).is_none());
}

#[test]
fn collectible_menu_in_grid_is_ordered_and_checks_the_owner() {
    for owner in [true, false] {
        let ctx = egui::Context::default();
        let mut app = ready(&ctx, owner);
        app.peer_info.mine = owner;
        app.peer_info.gifts.rows[0] = collectible();
        let menu = click(&ctx, &mut app, pos2(475., 186.), Secondary);
        let labels = [
            "Открепить",
            "Копировать ссылку",
            "Поделиться",
            "Скрыть",
            "Передать",
            "Надеть",
            "Продать",
        ];
        let actual = menu
            .iter()
            .map(String::as_str)
            .filter(|v| labels.contains(v))
            .collect::<Vec<_>>();
        assert_eq!(
            actual,
            if owner { &labels[..] } else { &labels[1..3] },
            "{menu:?}"
        );
        assert!(app.peer_info.gifts.edit.is_none());
    }
}

fn esc(ctx: &egui::Context, app: &mut RAyugramApp) {
    for pressed in [true, false] {
        frame(
            ctx,
            app,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Default::default(),
            }],
        );
    }
    frame(ctx, app, vec![]);
}

fn standalone(ctx: &egui::Context, item: t::StarGiftUnique) -> RAyugramApp {
    let mut app = ready(ctx, false);
    app.account.name = "Owner".into();
    app.chats.push(crate::app::test_dialog(77));
    author_status(&mut app, 77, Some(item.slug.clone()));
    let token = app.peer_info.gift.as_ref().unwrap().pending.unwrap();
    app.peer_info.receive_page(
        token,
        Ok(Page::Gift(Box::new(
            crate::telegram::peer_info::gifts::Collectible {
                item,
                owner: None,
                status_saved: None,
            },
        ))),
    );
    for _ in 0..4 {
        frame(ctx, &mut app, vec![]);
    }
    app
}

#[test]
fn status_owner_opens_a_short_card_only_on_left_and_escape_keeps_the_public_gift() {
    let ctx = egui::Context::default();
    let item = collectible().unique().unwrap().clone();
    let mut app = standalone(&ctx, item);
    let labels = frame(&ctx, &mut app, vec![]);
    assert!(labels.iter().any(|label| label == "Owner"), "{labels:?}");
    let avatar = pos2(444., 589.);
    click(&ctx, &mut app, avatar, Secondary);
    assert!(app.peer_info.standalone_gift && app.peer_info.short.is_none());
    click(&ctx, &mut app, avatar, Primary);
    assert!(app.peer_info.short.is_some());
    assert_eq!(app.peer_info.chat, Some(1));
    esc(&ctx, &mut app);
    assert!(app.peer_info.standalone_gift && app.peer_info.gift.is_some());
    assert!(app.peer_info.gifts.edit.is_none());
    esc(&ctx, &mut app);
    assert!(app.peer_info.gift.is_none() && app.peer_info.chat.is_none());
}

#[test]
fn gift_sender_can_be_previewed_without_losing_collection_or_view() {
    let ctx = egui::Context::default();
    let mut app = ready(&ctx, false);
    let mut sender = crate::app::test_dialog(2);
    sender.title = "Sender".into();
    sender.kind = ChatKind::Private;
    app.peer_info.gifts.peers.insert(2, sender);
    app.peer_info.gifts.filter.collection = 5;
    app.peer_info.gifts.dialog = Some(dialogs::Dialog::Details(0));
    for _ in 0..4 {
        frame(&ctx, &mut app, vec![]);
    }
    let labels = frame(&ctx, &mut app, vec![]);
    assert!(labels.iter().any(|s| s == "Sender"), "{labels:?}");
    click(&ctx, &mut app, pos2(440., 534.), Secondary);
    assert!(app.peer_info.short.is_none());
    click(&ctx, &mut app, pos2(440., 534.), Primary);
    assert_eq!(app.peer_info.chat, Some(2));
    assert!(app.peer_info.short.is_some());
    esc(&ctx, &mut app);
    assert_eq!(app.peer_info.chat, Some(19));
    assert!(matches!(
        app.peer_info.gifts.dialog,
        Some(dialogs::Dialog::Details(0))
    ));
    assert_eq!(app.peer_info.gifts.filter.collection, 5);
    assert!(app.peer_info.gifts.edit.is_none());
}

#[test]
fn gift_domain_context_does_not_open_external_link_or_expose_owner_controls() {
    let ctx = egui::Context::default();
    let mut item = collectible().unique().unwrap().clone();
    item.owner_id = None;
    item.owner_address = Some("owner.t.me".into());
    item.gift_address = Some("EQ_Test-gift".into());
    let mut app = standalone(&ctx, item);
    let labels = frame(&ctx, &mut app, vec![]);
    assert!(labels.iter().any(|s| s == "owner.t.me"), "{labels:?}");
    assert!(
        labels.iter().any(|s| s.contains("Посмотреть")),
        "{labels:?}"
    );
    let right = click(&ctx, &mut app, pos2(594., 349.), Secondary);
    assert!(!right.iter().any(|s| s == "Копировать ссылку"));
    let menu = click(&ctx, &mut app, pos2(594., 349.), Primary);
    for row in ["Копировать ссылку", "Поделиться"] {
        assert!(menu.iter().any(|s| s == row), "{menu:?}");
    }
    for row in ["Продать", "Передать", "Скрыть", "Надеть", "Убрать"]
    {
        assert!(!menu.iter().any(|s| s == row), "{menu:?}");
    }
    esc(&ctx, &mut app);
    assert!(app.peer_info.gift.is_some() && app.peer_info.short.is_none());
}

fn with_own_status(ctx: &egui::Context) -> RAyugramApp {
    let mut app = ready(ctx, true);
    app.peer_info.view = View::Details;
    app.peer_info.mine = true;
    let chat = app.peer_info.linked.clone().unwrap();
    let saved = collectible();
    let item = saved.unique().unwrap().clone();
    apply(&mut app, &chat, Action::Collectible(item.slug.clone()));
    let token = app.peer_info.gift.as_ref().unwrap().pending.unwrap();
    app.peer_info.receive_page(
        token,
        Ok(Page::Gift(Box::new(
            crate::telegram::peer_info::gifts::Collectible {
                item,
                owner: None,
                status_saved: Some(Box::new(saved)),
            },
        ))),
    );
    for _ in 0..5 {
        frame(ctx, &mut app, vec![]);
    }
    app
}
fn rates() -> market::Rates {
    market::Rates {
        stars: [100, 1_000],
        nano: [1, 1_000_000_000_000],
        permille: [800, 800],
        usd_per_star: 0.01,
        usd_per_coin: 2.0,
    }
}
#[test]
fn status_menu_goes_to_prices_only_after_saved_message_check_and_cancel_does_not_list() {
    let ctx = egui::Context::default();
    let mut app = with_own_status(&ctx);
    let menu = click(&ctx, &mut app, pos2(594., 358.), Primary);
    assert!(menu.iter().any(|s| s == "Продать"), "{menu:?}");
    assert!(!menu.iter().any(|s| s == "Передать" || s == "Скрыть"));
    click(&ctx, &mut app, pos2(658., 482.), Primary);
    assert!(app.peer_info.gifts.managing());
    let pricing = app.peer_info.gifts.pending.unwrap();
    app.peer_info.receive_page(
        pricing,
        Ok(Page::GiftOptions(Box::new(market::Options::Prices(
            rates(),
            Some(322),
        )))),
    );
    for _ in 0..4 {
        frame(&ctx, &mut app, vec![]);
    }
    let labels = frame(&ctx, &mut app, vec![]);
    assert!(labels.iter().any(|s| s == "Цена в звёздах"), "{labels:?}");
    assert!(labels.iter().any(|s| s.contains("257")), "{labels:?}");
    let prompt = click(&ctx, &mut app, pos2(465., 645.), Primary);
    assert!(prompt.iter().any(|s| s == "Продажа подарка"), "{prompt:?}");
    assert!(app.peer_info.gifts.edit.is_none());
    esc(&ctx, &mut app);
    assert!(app.peer_info.gifts.managing());
    esc(&ctx, &mut app);
    assert!(app.peer_info.gift.is_some());
    assert!(app.peer_info.gifts.edit.is_none() && !app.peer_info.gifts.managing());
}
#[test]
fn a_delayed_price_reply_cannot_reopen_a_cancelled_dialog() {
    let ctx = egui::Context::default();
    let mut app = with_own_status(&ctx);
    let chat = app.peer_info.linked.clone().unwrap();
    manage::start(&mut app, &chat, Id::User(64), CommandKind::Sell);
    let token = app.peer_info.gifts.pending.unwrap();
    for _ in 0..3 {
        frame(&ctx, &mut app, vec![]);
    }
    esc(&ctx, &mut app);
    assert!(!app.peer_info.gifts.managing());
    app.peer_info.receive_page(
        token,
        Ok(Page::GiftOptions(Box::new(market::Options::Prices(
            rates(),
            Some(300),
        )))),
    );
    assert!(!app.peer_info.gifts.managing() && app.peer_info.gifts.pending.is_none());
    assert!(app.peer_info.gift.is_some() && app.peer_info.gifts.edit.is_none());
}

#[test]
fn a_public_address_only_copies_the_raw_text_on_left_click() {
    let ctx = egui::Context::default();
    let mut item = collectible().unique().unwrap().clone();
    item.owner_id = None;
    item.owner_address = Some("EQ_-test".into());
    let mut app = standalone(&ctx, item);
    for button in [Secondary, Primary] {
        let pos = pos2(444., 580.);
        let mut commands = vec![];
        for pressed in [true, false] {
            let pointer = egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Default::default(),
            };
            let result = output(
                &ctx,
                &mut app,
                vec![egui::Event::PointerMoved(pos), pointer],
            );
            commands.extend(result.platform_output.commands);
        }
        if button == Secondary {
            assert!(commands.is_empty());
        } else {
            assert!(
                matches!(commands.as_slice(),[egui::OutputCommand::CopyText(text)] if text == "EQ_-test")
            );
        }
        assert!(app.peer_info.short.is_none() && app.peer_info.gift.is_some());
    }
}

#[test]
fn list_badge_only_opens_history_on_the_senders_name_in_own_profile() {
    for mine in [false, true] {
        let ctx = egui::Context::default();
        let mut app = ready(&ctx, mine);
        let chat = app.peer_info.linked.clone().unwrap();
        app.peer_info.mine = mine;
        let mut sender = crate::app::test_dialog(2);
        sender.title = "Sender Name".into();
        app.peer_info.gifts.peers.insert(2, sender);
        app.peer_info.gifts.short_names.insert(2, "Sender".into());
        let saved = collectible();
        let item = saved.unique().unwrap().clone();
        app.peer_info.gifts.rows[0] = saved;
        apply_event(&mut app, &chat, Event::Show(0));
        let token = app.peer_info.gift.as_ref().unwrap().pending.unwrap();
        app.peer_info.receive_page(
            token,
            Ok(Page::Gift(Box::new(
                crate::telegram::peer_info::gifts::Collectible {
                    item,
                    owner: None,
                    status_saved: None,
                },
            ))),
        );
        for _ in 0..4 {
            frame(&ctx, &mut app, vec![]);
        }
        let out = output(&ctx, &mut app, vec![]);
        let label = out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.job.text.starts_with("Sender отправил(а)") => {
                Some(t.pos)
            }
            _ => None,
        });
        assert_eq!(label.is_some(), mine);
        let Some(at) = label else { continue };
        let target = at + vec2(12., 8.);
        click(&ctx, &mut app, target, Secondary);
        assert!(app.peer_info.gift.is_some());
        click(&ctx, &mut app, at + vec2(110., 8.), Primary);
        assert!(app.peer_info.gift.is_some());
        assert_ne!(app.selected_chat, Some(2));
        click(&ctx, &mut app, target, Primary);
        assert_eq!(app.selected_chat, Some(2));
        assert!(app.peer_info.gift.is_none());
    }
}

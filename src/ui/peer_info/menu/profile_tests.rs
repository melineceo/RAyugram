use super::*;
use crate::telegram::filters::{ChatFilter, FilterKind, test_filter_dialog};
use crate::ui::settings_folders::menu::Choice;
use egui::{Event, Modifiers, PointerButton, Pos2, Rect};
use grammers_client::peer::Peer;

fn profile() -> (egui::Context, RAyugramApp, Chat, Info) {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let mut chat = crate::app::test_dialog(-1_000_000_000_121);
    chat.kind = ChatKind::Channel;
    chat.broadcast = true;
    app.ayu.disable_stories = false;
    app.histories
        .entry(chat.id)
        .or_default()
        .messages
        .push_back(crate::ui::chats::tests::text_message(1));
    app.filter_dialogs
        .insert(chat.id, test_filter_dialog(chat.id));
    let mut folder = ChatFilter::default_filter();
    folder.id = 7;
    folder.kind = FilterKind::Chatlist {
        has_my_invites: false,
    };
    let grammers_tl_types::enums::TextWithEntities::Entities(ref mut title) = folder.title;
    title.text = "Проверка".to_owned();
    app.filters.push(folder);
    let rights = MenuRights {
        joined: true,
        creator: true,
        manage: true,
        invite_members: true,
        stories: true,
        edit_info: true,
        ..Default::default()
    };
    let pool = grammers_mtsender::SenderPool::new(
        std::sync::Arc::new(grammers_session::storages::MemorySession::default()),
        1,
    );
    let client = grammers_client::Client::new(pool.handle);
    let peer = Peer::User(grammers_client::peer::User::from_raw(
        &client,
        grammers_tl_types::types::UserEmpty { id: 44 }.into(),
    ));
    let info = Info {
        rights: Some(rights),
        ttl_period: Some(0),
        can_view_stats: true,
        show_balance: true,
        gifts_available: true,
        discussion: Some(peer.clone()),
        direct: Some(peer),
        ..Default::default()
    };
    (ctx, app, chat, info)
}

fn label(out: &egui::FullOutput, title: &str) -> Pos2 {
    out.shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.job.text == title => {
                let at = t.pos + egui::vec2(8., 8.);
                assert!(
                    s.clip_rect.contains(at),
                    "clipped {title} at {at:?} in {:?}",
                    s.clip_rect
                );
                Some(at)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing visible menu item {title}"))
}

#[test]
fn owner_menu_fits_and_modifier_click_keeps_the_folder_list_open() {
    for (mods, button) in [
        (Modifiers::CTRL, PointerButton::Primary),
        (Modifiers::SHIFT, PointerButton::Secondary),
    ] {
        let (ctx, app, chat, info) = profile();
        let mut actions = vec![];
        let mut draw = |open: bool, modifiers, events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960., 1048.))),
                    events: std::iter::once(Event::ModifiersChanged(modifiers))
                        .chain(events)
                        .collect(),
                    ..Default::default()
                },
                |ui| {
                    let rect = Rect::from_min_size(egui::pos2(575., 233.), Vec2::new(81., 52.));
                    let toggle =
                        ui.interact(rect, ui.scope_id().with("owner"), egui::Sense::click());
                    if open {
                        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&toggle));
                    }
                    more(&toggle, &app, &chat, Some(&info), info.rights, &mut actions);
                },
            );
            out.textures_delta.clear();
            out
        };
        draw(true, Modifiers::NONE, vec![]);
        draw(false, Modifiers::NONE, vec![]);
        let out = draw(false, Modifiers::NONE, vec![]);
        let top = label(&out, "Автоудаление");
        let bottom = label(&out, "Покинуть канал");
        assert!((bottom.y - top.y - 422.).abs() <= 1., "{top:?} {bottom:?}");
        let row = label(&out, "Добавить в папку");
        for _ in 0..3 {
            draw(false, Modifiers::NONE, vec![Event::PointerMoved(row)]);
        }
        let out = draw(false, Modifiers::NONE, vec![]);
        let folder = label(&out, "Проверка");
        assert!((folder.y - row.y).abs() <= 1., "{row:?} {folder:?}");
        draw(false, mods, vec![Event::PointerMoved(folder)]);
        for modifiers in [mods, Modifiers::NONE] {
            for pressed in [true, false] {
                draw(
                    false,
                    modifiers,
                    vec![Event::PointerButton {
                        pos: folder,
                        pressed,
                        button,
                        modifiers,
                    }],
                );
            }
            let out = draw(false, Modifiers::NONE, vec![]);
            let visible = out.shapes.iter().any(
                |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.job.text == "Проверка"),
            );
            assert_eq!(visible, modifiers != Modifiers::NONE);
        }
        assert!(matches!(
            actions.as_slice(),
            [
                Action::Folder(Choice::Membership(7, true)),
                Action::Folder(Choice::Membership(7, true))
            ]
        ));
    }
}

#[test]
fn folder_keys_scroll_through_both_ends_and_only_open_a_local_draft() {
    use egui::Key;
    let (ctx, mut app, chat, info) = profile();
    app.account.premium = true;
    for index in 8..=20 {
        // The included folder has no other sources. Its only chat
        // cannot be removed, so its row must be skipped by the keyboard.
        let mut filter = ChatFilter::default_filter();
        filter.id = index;
        let dialog = app.filter_dialogs.get(&chat.id).unwrap();
        assert!(filter.contains(dialog) && !filter.can_remove(dialog));
        let grammers_tl_types::enums::TextWithEntities::Entities(ref mut title) = filter.title;
        title.text = format!("Папка {index}");
        app.filters.push(filter);
    }
    let mut actions = vec![];
    let mut draw = |open: bool, events: Vec<Event>| {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960., 1048.))),
                events,
                ..Default::default()
            },
            |ui| {
                let rect = Rect::from_min_size(egui::pos2(575., 233.), Vec2::new(81., 52.));
                let toggle = ui.interact(rect, ui.scope_id().with("owner"), egui::Sense::click());
                if open {
                    egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&toggle));
                }
                more(&toggle, &app, &chat, Some(&info), info.rights, &mut actions);
            },
        );
        out.textures_delta.clear();
        out
    };
    draw(true, vec![]);
    draw(false, vec![]);
    let row = label(&draw(false, vec![]), "Добавить в папку");
    for _ in 0..4 {
        draw(false, vec![Event::PointerMoved(row)]);
    }
    let mut press = |key: Key| {
        for pressed in [true, false] {
            draw(
                false,
                vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
            );
        }
        draw(false, vec![]);
        draw(false, vec![])
    };
    press(Key::ArrowLeft);
    let out = press(Key::ArrowRight);
    let first = label(&out, "Проверка");
    let last = label(&press(Key::ArrowUp), "Создать новую папку");
    assert!(
        (last.y - first.y - 276.).abs() <= 2.,
        "{first:?} -> {last:?}"
    );
    assert_eq!(label(&press(Key::ArrowDown), "Проверка"), first);
    label(&press(Key::ArrowDown), "Создать новую папку");
    press(Key::Enter);
    assert!(matches!(
        actions.as_slice(),
        [Action::Folder(Choice::Create)]
    ));
}

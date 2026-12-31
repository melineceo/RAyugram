use super::*;
use crate::{
    app::test_dialog,
    telegram::{Command, TelegramHandle, filters::test_filter_dialog, history_menu::Reply},
    ui::peer_info::{apply, receive_info},
};
use egui::{Event, Key, Modifiers, PointerButton, Pos2};

const ID: i64 = -1_000_000_000_109;

fn setup(ttl: i32) -> (App, Chat) {
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    app.account.id = 8;
    app.auth_generation = 19;
    let mut chat = test_dialog(ID);
    chat.kind = ChatKind::Channel;
    chat.broadcast = true;
    app.chats.push(chat.clone());
    let mut row = test_filter_dialog(ID);
    row.history_ttl = ttl;
    row.channel_menu = Some(MenuRights {
        joined: true,
        edit_info: true,
        ..Default::default()
    });
    app.peer_info.chat = Some(ID);
    app.peer_info.result = Some(Ok(Info {
        rights: row.channel_menu,
        ttl_period: Some(ttl),
        ..Default::default()
    }));
    app.filter_dialogs.insert(ID, row);
    apply(&mut app, &chat, Action::View(View::Ttl));
    assert!(app.peer_info.timer.is_some());
    (app, chat)
}

fn frame(app: &mut App, chat: &Chat, events: Vec<Event>) -> egui::FullOutput {
    let ctx = app.context.clone();
    let mut actions = Vec::new();
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.))),
            events,
            ..Default::default()
        },
        |ui| {
            actions.clear();
            dialog(ui, app, chat, &mut actions);
        },
    );
    out.textures_delta.clear();
    for action in actions {
        apply(app, chat, action);
    }
    out
}

fn locate(out: &egui::FullOutput, label: &str) -> Pos2 {
    out.shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(t) if t.galley.job.text == label => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("label missing {label}"))
}
fn key_event(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}
fn click(app: &mut App, chat: &Chat, pos: Pos2, button: PointerButton) {
    for pressed in [true, false] {
        frame(
            app,
            chat,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
}

#[test]
fn timer_options_match_the_drum_and_use_the_closest_valid_period() {
    assert_eq!(TTL_DAYS.len(), 16);
    for n in TTL_DAYS {
        assert_eq!(nearest(n * DAY), n * DAY);
        assert!(!tiny_period(n * DAY).is_empty());
    }
    assert_eq!(nearest(0), DAY);
    assert_eq!(nearest(DAY * 9), DAY * 7);
    assert_eq!(nearest(DAY * 26), DAY * 31);
    assert_eq!(nearest(i32::MAX), DAY * 365);
    assert_eq!(ttl_label(DAY * 7), "1 нед.");
    assert_eq!(ttl_label(DAY * 14), "2 недели");
    assert_eq!(ttl_label(DAY * 21), "3 недели");
    assert_eq!(ttl_label(DAY * 31), "1 месяц");
    assert_eq!(ttl_label(DAY * 365), "1 год");
    assert_eq!(ttl_label(10 * DAY), "1 нед. 3 дня");
    assert_ne!(ttl_notice(DAY, true), ttl_notice(0, true));
}

#[test]
fn timer_eligibility_obeys_user_limits_membership_and_edit_rights() {
    let (mut app, mut chat) = setup(0);
    for (joined, edit_info) in [(true, false), (false, true), (false, false), (true, true)] {
        let rights = Some(MenuRights {
            joined,
            edit_info,
            ..Default::default()
        });
        assert_eq!(allowed(&app, &chat, None, rights), joined && edit_info);
        chat.direct_messages = true;
        assert!(!allowed(&app, &chat, None, rights));
        chat.direct_messages = false;
    }
    let mut private = test_dialog(42);
    let mut row = test_filter_dialog(42);
    row.timer_access = TimerAccess::Personal;
    app.filter_dialogs.insert(42, row);
    assert!(allowed(&app, &private, None, None));
    app.filter_dialogs.get_mut(&42).unwrap().timer_access = TimerAccess::Premium;
    assert!(!allowed(&app, &private, None, None));
    app.account.premium = true;
    assert!(allowed(&app, &private, None, None));
    private.marks.inaccessible = true;
    assert!(!allowed(&app, &private, None, None));
    for id in [app.account.id, 777000, 333000, 489000, 1271266957] {
        let mut row = test_filter_dialog(id);
        row.timer_access = TimerAccess::Personal;
        app.filter_dialogs.insert(id, row);
        assert!(!allowed(&app, &test_dialog(id), None, None));
    }
}

#[test]
fn timer_direct_uses_cache_then_fresh_value_without_overwriting_user_gesture() {
    let (mut app, chat) = setup(DAY * 7);
    let (worker, mut rx) = TelegramHandle::capture();
    app.worker = Some(worker);
    for edit in [false, true] {
        open_ttl(&mut app, &chat, 7 * DAY);
        assert!(matches!(
            rx.try_recv(),
            Ok(Command::PeerInfo { chat: ID, .. })
        ));
        assert_eq!(app.peer_info.timer.unwrap().change.period, 7 * DAY);
        // The first egui sizing pass has no interactive widgets yet.
        frame(&mut app, &chat, vec![]);
        if edit {
            frame(&mut app, &chat, vec![key_event(Key::ArrowDown)]);
            assert_eq!(app.peer_info.timer.unwrap().change.period, 14 * DAY);
            assert!(app.peer_info.timer.unwrap().touched);
        }
        receive_info(
            &mut app,
            ID,
            Ok(Info {
                ttl_period: Some(31 * DAY),
                ..Default::default()
            }),
        );
        assert_eq!(
            app.peer_info.timer.unwrap().change.period,
            if edit { 14 * DAY } else { 31 * DAY }
        );
        apply(&mut app, &chat, Action::Back);
        assert!(app.peer_info.chat.is_none());
        assert!(rx.try_recv().is_err());
    }
    app.filter_dialogs.get_mut(&ID).unwrap().channel_menu = None;
    open_ttl(&mut app, &chat, 7 * DAY);
    assert!(app.peer_info.chat.is_none());
    assert_eq!(
        app.status_notice.as_ref().unwrap().0,
        ttl_notice(7 * DAY, true)
    );
    assert!(rx.try_recv().is_err());
}

#[test]
fn timer_buttons_queue_once_only_after_validation_and_commit_only_on_ack() {
    for (initial, save_label, expected) in [(0, "Сохранить", 2 * DAY), (7 * DAY, "Выключить", 0)]
    {
        let (mut app, chat) = setup(initial);
        let (worker, mut rx) = TelegramHandle::capture();
        app.worker = Some(worker);
        frame(&mut app, &chat, vec![]);
        let out = frame(&mut app, &chat, vec![]);
        let title = locate(&out, "Автоудаление сообщений");
        let button = locate(&out, save_label);
        assert!(
            (button.y - title.y - 405.).abs() < 3.,
            "{button:?} {title:?}"
        );
        if initial == 0 {
            let next = locate(&out, "2 дня");
            click(&mut app, &chat, next, PointerButton::Secondary);
            assert_eq!(app.peer_info.timer.unwrap().change.period, 2 * DAY);
        }
        click(&mut app, &chat, button, PointerButton::Primary);
        let Command::HistoryMenu {
            chat: ID,
            token,
            request: Request::SetTtl(change),
        } = rx.try_recv().unwrap()
        else {
            panic!()
        };
        assert_eq!(change.period, expected);
        assert!(change.valid(8, 19, ID));
        assert!(!change.valid(9, 19, ID));
        assert!(!change.valid(8, 20, ID));
        assert!(!change.valid(8, 19, ID - 1));
        assert!(app.peer_info.chat.is_none());
        assert_eq!(app.filter_dialogs[&ID].history_ttl, initial);
        history_menu::receive(&mut app, ID, token + 1, Ok(Reply::Ttl(expected)));
        assert_eq!(app.filter_dialogs[&ID].history_ttl, initial);
        history_menu::receive(&mut app, ID, token, Ok(Reply::Ttl(expected)));
        assert_eq!(app.filter_dialogs[&ID].history_ttl, expected);
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn timer_disallows_stale_session_invalid_period_lost_rights_and_cancel() {
    let (mut app, chat) = setup(0);
    let (worker, mut rx) = TelegramHandle::capture();
    app.worker = Some(worker);
    for period in [-1, 0, 60, DAY * 4, DAY * 26] {
        save(&mut app, &chat, period);
    }
    app.auth_generation += 1;
    save(&mut app, &chat, DAY);
    app.auth_generation -= 1;
    let info = app.peer_info.result.as_mut().unwrap().as_mut().unwrap();
    info.rights.as_mut().unwrap().edit_info = false;
    save(&mut app, &chat, DAY);
    frame(&mut app, &chat, vec![]);
    let out = frame(&mut app, &chat, vec![]);
    click(
        &mut app,
        &chat,
        locate(&out, "Отмена"),
        PointerButton::Primary,
    );
    assert!(app.peer_info.view == View::Details);
    assert_eq!(app.peer_info.chat, Some(ID));
    assert!(rx.try_recv().is_err());
}

#[test]
fn timer_inline_settings_link_keeps_profile_and_context_menu_has_its_own_escape() {
    let (mut app, chat) = setup(0);
    frame(&mut app, &chat, vec![]);
    let out = frame(&mut app, &chat, vec![]);
    let pos = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.job.text.contains("таймер автоудаления") =>
            {
                let (before, _) = t.galley.job.text.split_once("таймер автоудаления").unwrap();
                let cursor = t
                    .galley
                    .pos_from_cursor(egui::text::CCursor::new(before.chars().count() + 2));
                Some(t.pos + cursor.center().to_vec2())
            }
            _ => None,
        })
        .unwrap();
    click(&mut app, &chat, pos, PointerButton::Secondary);
    let menu = frame(&mut app, &chat, vec![]);
    locate(&menu, "Копировать ссылку");
    frame(&mut app, &chat, vec![key_event(Key::Escape)]);
    assert!(!app.show_settings && app.peer_info.view == View::Ttl);
    frame(&mut app, &chat, vec![]);
    click(&mut app, &chat, pos, PointerButton::Primary);
    assert!(app.show_settings && app.settings_page == crate::ui::SettingsPage::HistoryTtl);
    assert!(app.privacy_overview.standalone_timer && app.peer_info.view == View::Details);
    crate::ui::ayu_settings::close_panel(&mut app);
    assert!(!app.privacy_overview.standalone_timer && !app.show_settings);
    assert_eq!(app.peer_info.chat, Some(ID));
}

use super::*;
use crate::telegram::{
    TelegramHandle,
    group_admin::{InviteCandidates, Page as AdminPage, Request as Edit},
};
use grammers_client::peer::Peer;
use grammers_tl_types::{Deserializable, Serializable};

fn users() -> Vec<Peer> {
    let pool = grammers_mtsender::SenderPool::new(
        std::sync::Arc::new(grammers_session::storages::MemorySession::default()),
        1,
    );
    let client = grammers_client::Client::new(pool.handle);
    (1_i64..=24)
        .map(|id| {
            let mut bytes = Vec::new();
            let mut write = |data: &[u8]| bytes.extend_from_slice(data);
            3u32.serialize(&mut write);
            0u32.serialize(&mut write);
            id.serialize(&mut write);
            8i64.serialize(&mut write);
            format!("User{id}").serialize(&mut write);
            let raw = grammers_tl_types::types::User::from_bytes(&bytes).unwrap();
            Peer::User(grammers_client::peer::User::from_raw(&client, raw.into()))
        })
        .collect()
}

fn picker(broadcast: bool) -> Management {
    let mut w = if broadcast {
        Management::channel(sample_manage())
    } else {
        Management::group()
    };
    let chat = w.app.selected_chat.unwrap();
    if !broadcast {
        w.app.chats.push(crate::app::test_dialog(chat));
    }
    assert!(invite_from_list(&mut w.app, chat));
    let p = w.app.channel_settings.0.as_mut().unwrap();
    p.error = None;
    p.group.receive(&AdminPage::Contacts(InviteCandidates {
        contacts: users(),
        members: [3, 4].into_iter().collect(),
        count: if broadcast { 73 } else { 3 },
        limit: if broadcast { 200 } else { 200_000 },
        basic_title: (!broadcast).then(|| "Testa".into()),
        can_export: true,
        link: Some(group::sample_link(true)),
    }));
    w
}

fn key(w: &mut Management, key: Key) {
    for pressed in [true, false] {
        w.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
    }
}

#[test]
fn add_members_geometry_disabled_rows_and_cancel_restore_the_editor() {
    let mut w = picker(false);
    let heading = w.at("Добавить участников").unwrap();
    assert!((heading.y - 59.).abs() < 2., "{heading:?}");
    assert!(w.at("3 / 200000").is_some());
    let link = w.at("Пригласить по ссылке").unwrap();
    assert!((link.y - 155.).abs() < 2., "{link:?}");
    let first = w.at("User1").unwrap();
    assert!((first.y - 192.).abs() < 2., "{first:?}");
    let add = w.at("Добавить").unwrap();
    assert!((add.y - 1010.).abs() < 2., "{add:?}");
    w.click("Добавить");
    assert!(w.panel().error.is_none());
    w.click("User3");
    w.point(first, PointerButton::Secondary);
    assert!(w.at("3 / 200000").is_some());
    w.click("User1");
    assert!(w.at("4 / 200000").is_some());
    w.point(egui::pos2(321., 105.), PointerButton::Primary);
    assert!(w.at("3 / 200000").is_some());
    w.click("Отмена");
    assert_eq!(w.panel().mode, Mode::Manage);
    assert_eq!(w.panel().changes.as_ref().unwrap().1.title, "Testa");
}

#[test]
fn invite_link_from_people_has_menu_qr_revoke_confirmation_and_share_grid() {
    let mut w = picker(true);
    assert!(w.at("73 / 200").is_none());
    w.click("Пригласить по ссылке");
    let label = w.at("t.me/+example").unwrap();
    assert!((label.y - 461.).abs() < 3., "{label:?}");
    w.point(label, PointerButton::Secondary);
    w.click("Получить QR-код");
    assert!(w.app.peer_qr.take().is_some());
    w.point(egui::pos2(622., label.y), PointerButton::Primary);
    w.click("Сбросить");
    assert!(w.at("Отмена").is_some());
    w.escape();
    assert!(w.at("t.me/+example").is_some());
    assert!(w.panel().pending.is_none() && w.panel().error.is_none());
    w.click("Поделиться");
    assert!(w.app.forwarding.selecting());
    assert!(w.app.drafts.is_empty());
}

#[test]
fn closing_permanent_invitation_replaces_clean_roster_but_keeps_unsaved_changes() {
    for edit in [false, true] {
        let mut w = picker(false);
        let chat = w.panel().chat;
        channel_tools::show_members(&mut w.app, chat, false);
        if edit {
            w.app
                .channel_settings
                .0
                .as_mut()
                .unwrap()
                .parent
                .as_mut()
                .unwrap()
                .changes
                .as_mut()
                .unwrap()
                .1
                .title = "Unsaved".into();
        }
        w.click("Пригласить по ссылке");
        assert!(w.at("t.me/+example").is_some());
        if edit {
            w.click("Закрыть");
        } else {
            w.escape();
        }
        assert!(!channel_tools::participants_open(&w.app));
        if edit {
            assert_eq!(w.panel().changes.as_ref().unwrap().1.title, "Unsaved");
        } else {
            assert!(w.app.channel_settings.0.is_none());
        }
    }
}

#[test]
fn picker_keyboard_skips_existing_members_and_only_sends_on_add() {
    let mut w = picker(true);
    let (handle, mut rx) = TelegramHandle::capture();
    w.app.worker = Some(handle);
    w.at("Добавить");
    for _ in 0..3 {
        key(&mut w, Key::ArrowDown);
    }
    key(&mut w, Key::Enter);
    assert!(
        !rx.try_recv()
            .is_ok_and(|c| matches!(c, Command::ChannelTools { .. }))
    );
    w.click("Добавить");
    let mut called = false;
    while let Ok(c) = rx.try_recv() {
        if let Command::ChannelTools {
            request:
                ToolRequest::Settings(
                    Request::Group(Edit::InviteUsers {
                        users,
                        pass_history,
                    }),
                    _,
                ),
            ..
        } = c
        {
            assert!(!called && !pass_history);
            assert_eq!(users.len(), 1);
            assert_eq!(users[0].id().bot_api_dialog_id(), Some(5));
            called = true;
        }
    }
    assert!(called);
}

#[test]
fn basic_group_checks_history_before_inviting_and_does_not_send_on_cancel() {
    for pass in [true, false] {
        let mut w = picker(false);
        let (handle, mut rx) = TelegramHandle::capture();
        w.app.worker = Some(handle);
        w.click("User1");
        w.click("Добавить");
        let checkbox = "Показать последние 100 сообщений";
        assert!(w.at(checkbox).is_some());
        w.click("Отмена");
        assert!(w.at("4 / 200000").is_some());
        while let Ok(command) = rx.try_recv() {
            assert!(!matches!(command, Command::ChannelTools { .. }));
        }
        w.click("Добавить");
        if !pass {
            w.click(checkbox);
        }
        w.click("Добавить");
        let mut sent = false;
        while let Ok(c) = rx.try_recv() {
            if let Command::ChannelTools {
                chat,
                request:
                    ToolRequest::Settings(
                        Request::Group(Edit::InviteUsers {
                            users,
                            pass_history,
                        }),
                        _,
                    ),
                ..
            } = c
            {
                assert!(!sent);
                assert_eq!(chat, -42);
                assert_eq!(users.len(), 1);
                assert_eq!(pass_history, pass);
                sent = true;
            }
        }
        assert!(sent);
    }
}

#[test]
fn search_escape_drops_late_response_and_keeps_the_outer_form() {
    let mut w = picker(true);
    w.at("Добавить");
    w.frame(vec![Event::Text("User12".into())]);
    assert!(w.at("Пригласить по ссылке").is_none());
    assert!(w.at("User12").is_some());
    let id = w.panel().chat;
    w.app
        .channel_settings
        .0
        .as_mut()
        .unwrap()
        .group
        .invite
        .begin_read(&Request::Group(Edit::SearchInvitees("user12".into())), 77);
    w.escape();
    assert!(w.at("Пригласить по ссылке").is_some());
    assert!(!receive(&mut w.app, id, 77, &Err("stale response".into())));
    assert!(w.panel().error.is_none());
    w.escape();
    assert_eq!(w.panel().mode, Mode::Manage);
}

#[test]
fn page_movement_only_adjusts_the_destination_for_disabled_people() {
    use crate::ui::channel_tools::admins::enabled_selection;
    let go = |row, step| enabled_selection(row, 22, step, |i| !matches!(i, 0 | 3 | 4 | 17 | 21));
    assert_eq!(go(None, -16), None);
    assert_eq!(go(None, 16), Some(1));
    assert_eq!(go(Some(1), 16), Some(18));
    assert_eq!(go(Some(20), -16), Some(2));
    assert_eq!(go(Some(2), -16), Some(1));
    assert_eq!(go(Some(1), -1), None);
    assert_eq!(enabled_selection(Some(0), 100, 1, |_| false), None);
}

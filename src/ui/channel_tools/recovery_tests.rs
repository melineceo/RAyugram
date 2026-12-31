use super::*;
use crate::{app::test_dialog, telegram::TelegramHandle};
use tokio::sync::mpsc::UnboundedReceiver;

const ID: i64 = -1_000_000_000_528;

fn fixture() -> (RAyugramApp, Chat, UnboundedReceiver<Command>) {
    let mut app = RAyugramApp::isolated(&egui::Context::default());
    let (worker, rx) = TelegramHandle::capture();
    app.worker = Some(worker);
    app.connecting = false;
    let mut chat = test_dialog(ID);
    chat.kind = ChatKind::Channel;
    chat.broadcast = true;
    app.selected_chat = Some(ID);
    app.chats.push(chat.clone());
    (app, chat, rx)
}
fn token(rx: &mut UnboundedReceiver<Command>) -> u64 {
    let Command::ChannelTools {
        chat: ID,
        token,
        request: Request::Details,
    } = rx.try_recv().unwrap()
    else {
        panic!("expected one details request")
    };
    token
}

#[test]
fn a_warm_peer_in_either_order_only_retries_one_read_in_its_pane() {
    for network_first in [false, true] {
        let (mut app, chat, mut rx) = fixture();
        ensure_details(&mut app, &chat);
        let first = token(&mut rx);
        let matching = std::slice::from_ref(&chat);
        if network_first {
            app.channel_tools.dialogs_synced(matching);
        }
        app.channel_tools.history_resumed(ID);
        ensure_details(&mut app, &chat);
        assert!(rx.try_recv().is_err());
        receive(&mut app, ID, first, Ok(Page::AwaitingPeer));
        if !network_first {
            app.channel_tools.dialogs_synced(&[test_dialog(11)]);
            for _ in 0..12 {
                ensure_details(&mut app, &chat);
            }
            assert!(rx.try_recv().is_err());
            app.channel_tools.dialogs_synced(matching);
        }
        ensure_details(&mut app, &chat);
        let second = token(&mut rx);
        assert_ne!(first, second);
        receive(&mut app, ID, second, Ok(Page::Details(Details::default())));
        app.channel_tools.dialogs_synced(matching);
        app.channel_tools.history_resumed(ID);
        app.channel_tools.connection_started();
        ensure_details(&mut app, &chat);
        assert!(app.channel_tools.details.is_some());
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn a_reconnect_retires_an_unfinished_details_request_and_ignores_late_results() {
    let (mut app, chat, mut rx) = fixture();
    ensure_details(&mut app, &chat);
    let first = token(&mut rx);
    assert!(app.channel_tools.owns(ID, first));
    app.channel_tools.connection_started();
    assert!(!app.channel_tools.owns(ID, first));
    app.connecting = true;
    ensure_details(&mut app, &chat);
    assert!(rx.try_recv().is_err());
    app.connecting = false;
    ensure_details(&mut app, &chat);
    let second = token(&mut rx);
    receive(&mut app, ID, first, Ok(Page::Details(Details::default())));
    assert!(app.channel_tools.details.is_none());
    receive(&mut app, ID, second, Err("offline".into()));
    app.channel_tools
        .dialogs_synced(std::slice::from_ref(&chat));
    app.channel_tools.history_resumed(4);
    ensure_details(&mut app, &chat);
    assert!(rx.try_recv().is_err());
    app.channel_tools.history_resumed(ID);
    ensure_details(&mut app, &chat);
    let third = token(&mut rx);
    assert_ne!(second, third);
    assert!(rx.try_recv().is_err());
}

#[test]
fn reconnect_reresolves_running_call_and_rising_dialog_hint_once() {
    let (mut app, mut chat, mut rx) = fixture();
    ensure_details(&mut app, &chat);
    let first = token(&mut rx);
    receive(&mut app, ID, first, Ok(Page::Details(Details::default())));
    app.channel_tools.connection_started();
    chat.marks.call_not_empty = true;
    app.channel_tools
        .dialogs_synced(std::slice::from_ref(&chat));
    ensure_details(&mut app, &chat);
    let second = token(&mut rx);
    assert_ne!(first, second);
    let call = grammers_tl_types::types::InputGroupCall {
        id: 12,
        access_hash: 50,
    };
    receive(
        &mut app,
        ID,
        second,
        Ok(Page::Details(Details {
            live_call: Some(call),
            ..Default::default()
        })),
    );
    assert!(app.channel_tools.live.active_in(ID));
    app.channel_tools.connection_started();
    ensure_details(&mut app, &chat);
    let third = token(&mut rx);
    assert_ne!(third, second);
    receive(&mut app, ID, third, Ok(Page::Details(Details::default())));
    for _ in 0..3 {
        app.channel_tools
            .dialogs_synced(std::slice::from_ref(&chat));
        ensure_details(&mut app, &chat);
    }
    assert!(rx.try_recv().is_err());
    assert!(!app.channel_tools.live.active_in(ID));
}

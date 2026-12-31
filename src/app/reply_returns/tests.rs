use super::*;
use crate::app::{history_test_message as message, test_dialog};
use crate::telegram::Event;

fn history() -> RAyugramApp {
    let mut app = RAyugramApp::isolated(&eframe::egui::Context::default());
    app.chats.extend([test_dialog(1), test_dialog(2)]);
    app.selected_chat = Some(1);
    app.histories
        .entry(1)
        .or_default()
        .insert_initial((10..=15).map(message).collect(), true);
    app
}

#[test]
fn returning_visits_the_last_origin_then_the_previous_one() {
    let mut app = history();
    app.follow_reply(1, 15, 12);
    app.follow_reply(1, 12, 10);
    assert_eq!(app.reply_return(1), Some(12));
    assert_eq!(app.reply_return(2), None);
    app.jump_to_search_message(1, 12);
    assert_eq!(app.reply_return(1), Some(15));
    app.jump_to_search_message(1, 15);
    assert_eq!(app.reply_return(1), None);
    app.follow_reply(1, 12, 12);
    assert_eq!(app.reply_return(1), None);
}

#[test]
fn a_late_or_failed_context_cannot_manufacture_a_return_destination() {
    let mut app = history();
    app.follow_reply(1, 15, 2);
    let (_, _, old) = app.pending_search_context.unwrap();
    app.follow_reply(1, 14, 4);
    let (_, _, active) = app.pending_search_context.unwrap();
    app.handle_event(Event::SearchMessageContext {
        chat_id: 1,
        message_id: 2,
        request_id: old,
        result: Ok((vec![message(2)], true, true)),
    });
    assert_eq!(app.reply_return(1), None);
    app.handle_event(Event::SearchMessageContext {
        chat_id: 1,
        message_id: 4,
        request_id: active,
        result: Err("test".into()),
    });
    app.open_search_message(1, 11);
    assert_eq!(app.reply_return(1), None);
}

#[test]
fn return_after_replacing_the_loaded_page_fetches_the_origin_once() {
    let mut app = history();
    app.follow_reply(1, 15, 2);
    let (_, _, token) = app.pending_search_context.unwrap();
    app.handle_event(Event::SearchMessageContext {
        chat_id: 1,
        message_id: 2,
        request_id: token,
        result: Ok((vec![message(2), message(3)], true, true)),
    });
    assert!(app.message(1, 15).is_none());
    assert_eq!(app.reply_return(1), Some(15));
    app.jump_to_search_message(1, 15);
    let (peer, target, back) = app.pending_search_context.unwrap();
    assert_eq!((peer, target), (1, 15));
    app.handle_event(Event::SearchMessageContext {
        chat_id: 1,
        message_id: 15,
        request_id: back,
        result: Ok((vec![message(14), message(15)], true, false)),
    });
    assert!(app.message(1, 15).is_some());
    assert_eq!(app.reply_return(1), None);
}

#[test]
fn deleted_origins_chat_switch_and_latest_discard_the_correct_entries() {
    let mut app = history();
    app.follow_reply(1, 15, 14);
    app.follow_reply(1, 14, 12);
    app.handle_event(Event::MessagesDeleted {
        chat_id: Some(2),
        ids: vec![14],
    });
    assert_eq!(app.reply_return(1), Some(14));
    app.handle_event(Event::MessagesDeleted {
        chat_id: Some(1),
        ids: vec![14],
    });
    assert_eq!(app.reply_return(1), Some(15));
    app.jump_to_latest_history(1);
    assert_eq!(app.reply_return(1), None);
    app.follow_reply(1, 15, 12);
    assert_eq!(app.reply_return(1), Some(15));
    app.select_chat(2);
    app.select_chat(1);
    assert_eq!(app.reply_return(1), None);
    app.follow_reply(1, 15, 10);
    app.close_chat();
    assert!(app.reply_returns.origins.is_empty());
}

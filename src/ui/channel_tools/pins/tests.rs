use super::*;
use crate::{
    app::{history_test_message, test_dialog},
    telegram::TelegramHandle,
};
use egui::{Event, Modifiers, PointerButton, pos2, vec2};

const CHAT: i64 = 34;
fn batch(ids: &[i32], count: usize) -> Batch {
    Batch {
        count,
        skipped_newer: Some(0),
        messages: ids
            .iter()
            .map(|&id| {
                let mut item = history_test_message(id);
                item.pinned = true;
                item
            })
            .collect(),
        media: Vec::new(),
        summaries: ids.iter().map(|&id| (id, id.to_string())).collect(),
        calls: vec![],
    }
}

fn setup(can_pin: bool) -> App {
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    app.chats.push(test_dialog(CHAT));
    app.account.id = 8;
    app.selected_chat = Some(CHAT);
    app.channel_tools.detail_chat = Some(CHAT);
    let mut details = Details {
        private_pin: can_pin,
        ..Default::default()
    };
    details.pinned = Some(crate::telegram::channel_tools::Entry {
        id: 90,
        title: String::new(),
        text: "90".into(),
        date: 90,
        avatar: None,
    });
    super::details(&mut app, CHAT, &details);
    app.channel_tools.details = Some(details);
    let page = batch(&[10, 50, 90], 3);
    let mut all = page.messages.clone();
    all.insert(1, history_test_message(25));
    app.histories
        .entry(CHAT)
        .or_default()
        .insert_initial(all, false);
    app.channel_tools.pins.merge(Edge::Latest, page);
    app
}

#[test]
fn geometry_and_titles_follow_pin_rank() {
    assert_eq!(bar::title(14, 15), "Закреплённое сообщение");
    assert_eq!(bar::title(13, 15), "Закреплённое сообщение #14");
    assert_eq!(bar::title(0, 2), "Предыдущее сообщение");
    assert_eq!(bar::position(0, 1), (36., 0., 0.));
    let (height, at, scroll) = bar::position(14, 15);
    assert_eq!(height, 7.5);
    assert_eq!(at - scroll + height, 36.);
    let (height, at, scroll) = bar::position(6, 15);
    assert_eq!(at - scroll + height / 2., 18.);
}

#[test]
fn scroll_boundary_pages_do_not_overlap_or_replace_history() {
    let mut s = State::default();
    s.merge(Edge::Latest, batch(&[50, 60], 6));
    assert_eq!(s.selected().unwrap().0, 5);
    assert!(s.history.has_older && !s.history.has_newer);
    s.merge(Edge::Before(50), batch(&[30, 40, 50], 6));
    assert_eq!(s.skipped, 2);
    assert_eq!(s.history.messages.len(), 4);
    s.merge(Edge::Before(30), batch(&[10, 20], 6));
    assert_eq!(s.oldest(), Some(10));
    s.merge(Edge::Oldest, batch(&[10, 20], 6));
    assert!(!s.history.has_older && s.history.has_newer);
    s.merge(Edge::After(20), batch(&[20, 30, 40], 6));
    assert!(s.history.has_newer);
    s.merge(Edge::After(40), batch(&[50, 60], 6));
    assert!(!s.history.has_newer);
    assert_eq!(
        s.history.messages.iter().map(|m| m.id).collect::<Vec<_>>(),
        vec![10, 20, 30, 40, 50, 60]
    );
}

fn frame(app: &mut App, events: Vec<Event>) {
    let ctx = app.context.clone();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            vec2(627., 540.),
        )),
        events,
        ..Default::default()
    };
    let model = app.chats[0].clone();
    let mut output = ctx.run_ui(input, |ui| {
        show(ui, app, &model);
        dialog(ui, app);
    });
    output.textures_delta.clear();
}

fn full_frame(app: &mut App, time: f64, events: Vec<Event>) -> egui::FullOutput {
    let ctx = app.context.clone();
    let input = egui::RawInput {
        time: Some(time),
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            vec2(960., 1024.),
        )),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        crate::ui::show_main_with_attach_callbacks(app, ui, Default::default())
    });
    output.textures_delta.clear();
    output
}

#[test]
fn two_columns_preserve_one_pinned_query_until_it_resolves() {
    use crate::telegram::search::{MessageHit, Page as SearchPage, Scope};
    let mut app = setup(true);
    open(&mut app, CHAT, 90);
    let (worker, mut rx) = TelegramHandle::capture();
    app.worker = Some(worker);
    app.chat_search_active = true;
    app.channel_tools.search.focus = true;
    full_frame(&mut app, 0., vec![]);
    app.chat_search = "first".to_owned();
    full_frame(&mut app, 0.1, vec![]);
    app.chat_search = "second".to_owned();
    full_frame(&mut app, 0.6, vec![]);
    full_frame(&mut app, 1.4, vec![]);
    assert!(app.global_search.pending.is_none());
    full_frame(&mut app, 1.6, vec![]);
    let token = app.global_search.pending.expect("delayed query");
    for tick in 17..20 {
        full_frame(&mut app, f64::from(tick) / 10., vec![]);
        assert_eq!(app.global_search.pending, Some(token));
    }
    let mut requests = 0;
    while let Ok(command) = rx.try_recv() {
        match command {
            Command::SearchGlobal {
                request,
                request_id,
                ..
            } => {
                assert_eq!(request_id, token);
                assert_eq!(request.scope, Scope::Pinned);
                assert_eq!(request.chat, Some(CHAT));
                assert_eq!(request.query, "second");
                requests += 1;
            }
            Command::CancelGlobalSearch(_) => panic!("idle sidebar cancelled ComposeSearch"),
            _ => {}
        }
    }
    assert_eq!(requests, 1);
    app.global_search.finish(
        token,
        Ok(SearchPage {
            messages: vec![MessageHit {
                chat_id: CHAT,
                id: 50,
                ..Default::default()
            }],
            message_count: Some(1),
            ..Default::default()
        }),
    );
    full_frame(&mut app, 2., vec![]);
    assert_eq!(app.channel_tools.search.index, Some(0));
    assert_eq!(app.global_search.page.messages[0].id, 50);
    full_frame(
        &mut app,
        2.1,
        vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert!(!app.chat_search_active && active(&app, CHAT));
    assert!(app.global_search.request.is_none());
    assert_eq!(app.histories[&CHAT].messages.len(), 4);
}

#[test]
fn jump_arrow_secondary_opens_item_actions_without_copying_or_leaving_the_list() {
    let mut app = setup(true);
    open(&mut app, CHAT, 90);
    for frame in 0..4 {
        full_frame(&mut app, frame as f64 / 10., vec![]);
    }
    let arrow = egui::Id::unique(("message-fast-share", CHAT, 90_i32));
    let response = app
        .context
        .read_response(arrow)
        .expect("visible pinned jump link");
    let pos = response.rect.center();
    for pressed in [true, false] {
        full_frame(
            &mut app,
            if pressed { 0.45 } else { 0.5 },
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Secondary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
    let output = full_frame(&mut app, 0.8, vec![]);
    assert!(active(&app, CHAT));
    let popup = egui::containers::Popup::default_response_id(&response);
    assert!(egui::containers::Popup::is_id_open(&app.context, popup));
    let labels: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.text()),
            _ => None,
        })
        .collect();
    assert!(labels.contains(&"Открепить"), "{labels:?}");
    assert!(labels.contains(&"Выделить"), "{labels:?}");
    assert!(!labels.iter().any(|s| s.starts_with("Копировать")));
}

// Exercise the same arrow/context popup and section routing as the real pane.
// In particular the normal history need not have the edited pinned message.
#[test]
fn revisions_from_pinned_menu_use_the_full_local_text_and_return_to_the_same_list() {
    fn find(output: &egui::FullOutput, value: &str) -> Option<egui::Pos2> {
        output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == value => Some(t.pos + t.galley.size() * 0.5),
            _ => None,
        })
    }
    fn tap(app: &mut App, pos: egui::Pos2, button: PointerButton, t: f64) -> egui::FullOutput {
        for (i, pressed) in [true, false].into_iter().enumerate() {
            full_frame(
                app,
                t + i as f64 * 0.05,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        full_frame(app, t + 0.15, vec![]);
        full_frame(app, t + 0.30, vec![])
    }
    let escape = || Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    for button in [PointerButton::Primary, PointerButton::Secondary] {
        let mut app = setup(true);
        app.ayu.save_messages_history = true;
        let mut edit = app.channel_tools.pins.cached(CHAT, 90).unwrap().clone();
        app.histories
            .get_mut(&CHAT)
            .unwrap()
            .messages
            .retain(|v| v.id != 90);
        app.histories.get_mut(&CHAT).unwrap().ids.remove(&90);
        for n in 1..=5 {
            edit.edit_date = Some(edit.timestamp + n);
            edit.text = format!("Версия {n}");
            edit.formatted = crate::text::entities::TextWithEntities::plain(edit.text.clone());
            app.insert_message(CHAT, edit.clone());
        }
        open(&mut app, CHAT, 90);
        for frame in 0..4 {
            full_frame(&mut app, frame as f64 / 10., vec![]);
        }
        let id = egui::Id::unique(("message-fast-share", CHAT, 90_i32));
        let arrow = app.context.read_response(id).unwrap().rect.center();
        let menu = tap(&mut app, arrow, PointerButton::Secondary, 0.4);
        let history = find(&menu, "История").expect("history action for the pinned copy");
        assert!(history.y < find(&menu, "Переслать").unwrap().y);
        assert!(find(&menu, "Версия 1").is_none());
        let output = tap(&mut app, history, button, 0.8);
        assert!(app.channel_tools.log_open());
        assert!(active(&app, CHAT));
        let start =
            find(&output, "Версия 1").expect("old version outside previous three-row limit");
        let tail = find(&output, "Версия 4").unwrap();
        assert!(start.y < tail.y && tail.y > 920.);
        assert!(find(&output, "Версия 5").is_none());
        assert!(find(&output, "Все действия").is_none());
        assert!(find(&output, "Настройки").is_none());
        let menu = tap(&mut app, start, PointerButton::Secondary, 1.2);
        assert!(find(&menu, "Копировать текст").is_some());
        assert!(find(&menu, "Удалить").is_none());
        full_frame(&mut app, 1.6, vec![escape()]);
        full_frame(&mut app, 1.8, vec![]);
        assert!(app.channel_tools.log_open());
        if button == PointerButton::Primary {
            tap(&mut app, pos2(482., 27.), PointerButton::Secondary, 1.9);
            assert!(app.channel_tools.log_open());
            tap(&mut app, pos2(482., 27.), button, 2.3);
        } else {
            full_frame(&mut app, 2.4, vec![escape()]);
        }
        full_frame(&mut app, 2.7, vec![]);
        assert!(!app.channel_tools.log_open());
        assert!(active(&app, CHAT));
        assert_eq!(app.context.read_response(id).unwrap().rect.center(), arrow);
    }
}

#[test]
fn pinned_search_enter_and_repeated_queries_skip_the_typing_delay() {
    let mut search = crate::ui::channel_tools::discussion::Search::default();
    assert!(search.pinned_ready("test", 1., false) > 0.);
    assert_eq!(search.pinned_ready("test", 1.1, true), 0.);
    assert!(search.pinned_ready("testing", 1.2, false) > 0.);
    assert_eq!(search.pinned_ready("test", 1.3, false), 0.);
    assert!(search.pinned_ready("testing", 2.2, false) > 0.);
    assert_eq!(search.pinned_ready("testing", 3.2, false), 0.);
    assert_eq!(search.pinned_ready("", 3.3, false), 0.);
}

fn click(app: &mut App, x: f32, button: PointerButton) {
    let pos = pos2(x, 22.);
    for pressed in [true, false] {
        frame(
            app,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
}

#[test]
fn real_left_and_right_clicks_cycle_the_bar_but_not_the_list_icon() {
    let mut app = setup(true);
    for _ in 0..3 {
        frame(&mut app, vec![]);
    }
    let selected = |app: &App| app.channel_tools.pins.selected().unwrap().1.id;
    assert_eq!(selected(&app), 90);
    click(&mut app, 112., PointerButton::Primary);
    assert_eq!(selected(&app), 50);
    click(&mut app, 112., PointerButton::Secondary);
    assert_eq!(selected(&app), 10);
    click(&mut app, 112., PointerButton::Secondary);
    assert_eq!(selected(&app), 50);
    click(&mut app, 112., PointerButton::Primary);
    assert_eq!(selected(&app), 10);
    click(&mut app, 112., PointerButton::Primary);
    assert_eq!(selected(&app), 90);
    click(&mut app, 601., PointerButton::Secondary);
    assert!(!active(&app, CHAT));
    click(&mut app, 601., PointerButton::Primary);
    assert!(active(&app, CHAT));
    assert_eq!(app.visible_history(CHAT).unwrap().messages.len(), 3);
    assert_eq!(app.histories[&CHAT].messages.len(), 4);
    original(&mut app, CHAT, 50);
    assert!(!active(&app, CHAT));
    assert!(back(&mut app, CHAT));
    assert!(active(&app, CHAT));
}

#[test]
fn scrolling_up_down_changes_the_bar_without_consuming_the_clicked_pin() {
    let app = setup(true);
    let state = &app.channel_tools.pins;
    assert!(state.track(CHAT, Some(80), -20., false, None, false));
    assert_eq!(state.selected().unwrap().1.id, 50);
    assert!(state.track(CHAT, Some(25), -20., false, None, false));
    assert_eq!(state.selected().unwrap().1.id, 10);
    assert!(state.track(CHAT, Some(90), 20., true, None, false));
    assert_eq!(state.selected().unwrap().1.id, 90);
}

#[test]
fn stale_response_after_chat_change_cannot_resume_navigation() {
    let mut app = setup(true);
    app.channel_tools.pins.pending = Some((19, Edge::Before(10)));
    app.channel_tools.pins.pending_right = Some(90);
    app.channel_tools.pins.select(67);
    receive(
        &mut app,
        CHAT,
        19,
        Ok(Page::Pins(Reply::Slice(batch(&[8], 1)))),
    );
    assert!(!app.channel_tools.pins.expects(CHAT, 19));
    assert!(app.channel_tools.pins.history.messages.is_empty());
    assert!(app.channel_tools.pins.pending_right.is_none());
}

#[test]
fn cancelling_a_jump_or_leaving_cannot_navigate_the_visible_chat_later() {
    let mut app = setup(true);
    let state = &mut app.channel_tools.pins;
    state.pending_right = Some(90);
    state.pending = Some((39, Edge::Oldest));
    state.leave();
    receive(
        &mut app,
        CHAT,
        39,
        Ok(Page::Pins(Reply::Slice(batch(&[10, 50, 90], 3)))),
    );
    let state = &app.channel_tools.pins;
    assert_eq!(state.tracker.get().jumping, None);
    jump(&mut app, CHAT, 50, true);
    let state = &app.channel_tools.pins;
    state.cancel_jump(CHAT, 10);
    assert_eq!(state.tracker.get().jumping, Some(50));
    state.cancel_jump(CHAT, 50);
    assert!(state.track(CHAT, Some(16), 0., false, None, false));
    assert_eq!(state.selected().unwrap().1.id, 10);
}

#[test]
fn empty_or_overlapping_page_does_not_schedule_another_click() {
    let mut app = setup(true);
    let (worker, mut rx) = TelegramHandle::capture();
    app.worker = Some(worker);
    let state = &mut app.channel_tools.pins;
    state.pending_right = Some(90);
    state.pending = Some((40, Edge::Oldest));
    receive(
        &mut app,
        CHAT,
        40,
        Ok(Page::Pins(Reply::Slice(batch(&[], 3)))),
    );
    let state = &mut app.channel_tools.pins;
    assert_eq!(state.history.messages.len(), 3);
    assert!(state.retry.is_some() && state.pending_right.is_none());
    state.merge(Edge::Oldest, batch(&[10, 50], 3));
    state.pending_right = Some(50);
    state.pending = Some((41, Edge::After(50)));
    receive(
        &mut app,
        CHAT,
        41,
        Ok(Page::Pins(Reply::Slice(batch(&[50], 3)))),
    );
    assert!(rx.try_recv().is_err());
    assert!(app.channel_tools.pins.tracker.get().jumping.is_none());
    assert!(app.channel_tools.pins.pending_right.is_none());
}

#[test]
fn reactions_keep_both_histories_current_across_a_view_change() {
    use crate::reactions::model::{ReactionCount, ReactionId, ReactionsUpdate};
    let mut app = setup(true);
    let update = ReactionsUpdate {
        counts: vec![ReactionCount {
            id: ReactionId::Emoji("❤️".into()),
            count: 1,
            my: false,
            chosen_order: None,
        }],
        ..Default::default()
    };
    let (worker, _rx) = TelegramHandle::capture();
    app.worker = Some(worker);
    let started = Instant::now();
    app.poll_reactions(CHAT, vec![10, 25], started);
    open(&mut app, CHAT, 90);
    // 25 isn't pinned. Its late poll must still reach the ordinary history.
    for id in [10, 25] {
        app.apply_reaction_update(CHAT, id, update.clone(), Some(started), false);
    }
    assert_eq!(
        app.message(CHAT, 10).unwrap().reactions.counts(),
        update.counts
    );
    assert!(app.message(CHAT, 25).is_none());
    close(&mut app);
    for id in [10, 25] {
        assert_eq!(
            app.message(CHAT, id).unwrap().reactions.counts(),
            update.counts
        );
    }
    app.apply_reaction_update(CHAT, 10, ReactionsUpdate::default(), None, false);
    open(&mut app, CHAT, 10);
    assert!(app.message(CHAT, 10).unwrap().reactions.counts().is_empty());
}

#[test]
fn failed_refresh_exits_pins_without_losing_the_normal_history() {
    let mut app = setup(true);
    open(&mut app, CHAT, 90);
    app.channel_tools.pins.invalidate(CHAT);
    app.channel_tools.detail_pending = Some(42);
    super::super::receive(&mut app, CHAT, 42, Err("offline".to_string()));
    assert!(!active(&app, CHAT));
    assert_eq!(app.global_error.as_deref(), Some("offline"));
    assert_eq!(app.visible_history(CHAT).unwrap().messages.len(), 4);
}

#[test]
fn clear_and_single_unpin_are_sent_only_on_confirmation() {
    let mut app = setup(true);
    let (worker, mut rx) = TelegramHandle::capture();
    app.worker = Some(worker);
    request_pin(&mut app, CHAT, 50);
    assert!(rx.try_recv().is_err());
    assert!(app.channel_tools.pins.confirming());
    frame(&mut app, vec![]);
    frame(&mut app, vec![]);
    frame(
        &mut app,
        vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert!(!app.channel_tools.pins.confirming());
    assert!(rx.try_recv().is_err());
    request_pin(&mut app, CHAT, 50);
    let one = app.channel_tools.pins.confirm.take().unwrap();
    confirm::accept(&mut app, one);
    assert!(matches!(
        rx.try_recv(),
        Ok(Command::SetPinned {
            chat_id: CHAT,
            message_id: 50,
            pinned: false
        })
    ));
    open(&mut app, CHAT, 90);
    ask_all(&mut app, CHAT);
    let all = app.channel_tools.pins.confirm.take().unwrap();
    app.channel_tools.pins.count = 2;
    confirm::accept(&mut app, all);
    assert!(rx.try_recv().is_err());
    app.channel_tools.pins.count = 3;
    ask_all(&mut app, CHAT);
    let all = app.channel_tools.pins.confirm.take().unwrap();
    confirm::accept(&mut app, all);
    assert!(matches!(
        rx.try_recv(),
        Ok(Command::ChannelTools {
            chat: CHAT,
            request: Request::Pins(Query::UnpinAll {
                latest: 90,
                count: 3
            }),
            ..
        })
    ));
}

#[test]
fn unpin_selection_keeps_the_subset_and_sends_nothing_on_escape() {
    use crate::ui::chats::selection;
    let mut app = setup(true);
    let (worker, mut rx) = TelegramHandle::capture();
    app.worker = Some(worker);
    selection::toggle(&app.context, CHAT, &[10, 25, 90]);
    ask_selected(&mut app, CHAT);
    assert!(app.channel_tools.pins.confirming());
    frame(&mut app, vec![]);
    frame(&mut app, vec![]);
    frame(
        &mut app,
        vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert!(!app.channel_tools.pins.confirming());
    assert_eq!(selection::ids(&app.context, CHAT), [10, 25, 90].into());
    assert!(rx.try_recv().is_err());
    ask_selected(&mut app, CHAT);
    let question = app.channel_tools.pins.confirm.take().unwrap();
    confirm::accept(&mut app, question);
    let Command::ChannelTools {
        chat: CHAT,
        token,
        request:
            Request::Pins(Query::UnpinSelected {
                account,
                generation,
                ids,
            }),
    } = rx.try_recv().unwrap()
    else {
        panic!("expected selected pins")
    };
    assert_eq!(ids, [10, 90]);
    assert_eq!((account, generation), (app.account.id, app.auth_generation));
    assert!(selection::ids(&app.context, CHAT).is_empty());
    assert!(app.channel_tools.pins.clearing());
    assert!(rx.try_recv().is_err());
    receive(
        &mut app,
        CHAT,
        token,
        Ok(Page::Pins(Reply::Unpinned {
            ids: vec![10],
            error: Some("denied".into()),
        })),
    );
    assert!(!app.channel_tools.pins.clearing());
    assert_eq!(app.global_error.as_deref(), Some("denied"));
    assert!(app.message(CHAT, 50).unwrap().pinned);
    assert!(app.message(CHAT, 90).unwrap().pinned);
}

#[test]
fn selected_unpin_discards_stale_prompts_and_respects_permission_changes() {
    use crate::ui::chats::selection;
    let mut app = setup(false);
    let (worker, mut rx) = TelegramHandle::capture();
    app.worker = Some(worker);
    selection::toggle(&app.context, CHAT, &[50]);
    ask_selected(&mut app, CHAT);
    assert!(!app.channel_tools.pins.confirming());
    app.channel_tools.details.as_mut().unwrap().private_pin = true;
    for change in 0..5 {
        ask_selected(&mut app, CHAT);
        let question = app.channel_tools.pins.confirm.take().unwrap();
        match change {
            0 => app.auth_generation += 1,
            1 => app.account.id += 1,
            2 => selection::toggle(&app.context, CHAT, &[90]),
            3 => {
                app.pending_message_actions.insert((CHAT, 50));
            }
            _ => app.channel_tools.details.as_mut().unwrap().private_pin = false,
        }
        confirm::accept(&mut app, question);
        assert!(rx.try_recv().is_err());
        assert!(!app.channel_tools.pins.clearing());
        app.pending_message_actions.clear();
    }
}

#[test]
fn non_admin_can_only_hide_for_this_account_until_the_next_pin() {
    let mut app = setup(false);
    let (worker, mut rx) = TelegramHandle::capture();
    app.worker = Some(worker);
    open(&mut app, CHAT, 90);
    ask_all(&mut app, CHAT);
    let hide = app.channel_tools.pins.confirm.take().unwrap();
    assert!(!confirm::hidden(&app, CHAT, 90));
    confirm::accept(&mut app, hide);
    assert!(rx.try_recv().is_err());
    assert!(!active(&app, CHAT));
    assert!(confirm::hidden(&app, CHAT, 90));
    assert!(!confirm::hidden(&app, CHAT, 91));
    app.account.id += 1;
    assert!(!confirm::hidden(&app, CHAT, 90));
}

#[test]
fn quoting_the_centred_pin_keeps_its_neighbour_only_until_the_viewport_moves() {
    for movement in [-1., 1.] {
        let mut app = setup(true);
        jump(&mut app, CHAT, 90, true);
        let state = &app.channel_tools.pins;
        state.track(CHAT, Some(99), 0., false, Some(90), false);
        state.track(CHAT, Some(99), -120., false, None, true);
        state.track(CHAT, Some(99), 0., false, None, false);
        assert_eq!(state.selected().unwrap().1.id, 50);
        assert_eq!(state.tracker.get().clicked, Some(90));

        for _ in 0..2 {
            state.track(CHAT, Some(99), 0., false, Some(90), false);
            state.track(CHAT, Some(99), 0., false, None, true);
            state.track(CHAT, Some(99), 0., false, None, false);
            let current = state.selected().unwrap().1.id;
            assert_eq!(current, 50);
            // Right-click uses the displayed neighbour, not the old click.
            assert_eq!(state.tracker.get().clicked, None);
            assert!(matches!(state.next_target(current), Ok(90)));
        }
        assert!(state.track(CHAT, Some(99), movement, false, None, false));
        assert_eq!(state.selected().unwrap().1.id, 90);
    }
}

#[test]
fn a_moving_quote_or_a_second_pin_click_releases_the_stationary_preview() {
    let mut app = setup(true);
    jump(&mut app, CHAT, 90, true);
    let state = &app.channel_tools.pins;
    state.track(CHAT, Some(99), 0., false, Some(90), false);
    state.track(CHAT, Some(99), 0., false, Some(90), false);
    assert_eq!(state.selected().unwrap().1.id, 50);
    state.track(CHAT, Some(99), -9., false, None, true);
    assert_eq!(state.selected().unwrap().1.id, 90);
    jump(&mut app, CHAT, 90, true);
    let state = &app.channel_tools.pins;
    state.track(CHAT, Some(99), 0., false, Some(90), false);
    state.track(CHAT, Some(99), 0., false, Some(90), false);
    assert_eq!(state.selected().unwrap().1.id, 50);
    jump(&mut app, CHAT, 50, true);
    let state = &app.channel_tools.pins;
    assert_eq!(state.tracker.get().stationary, None);
    assert_eq!(state.selected().unwrap().1.id, 10);
}

#[test]
fn pin_elides_a_long_link_inside_the_available_line() {
    let mut app = setup(false);
    let line = format!("Закреп с длинным адресом https://example.org/{}", "a".repeat(150));
    app.channel_tools.pins.summaries.insert(90, line.clone());
    let _ = full_frame(&mut app, 0., vec![]);
    let out = full_frame(&mut app, 1., vec![]);
    let t = out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == line => Some(t),
        _ => None,
    }).expect("pin is painted");
    assert_eq!(t.galley.rows.len(), 1);
    let visible: String = t.galley.rows[0].glyphs.iter().map(|g| g.chr).collect();
    assert!(visible.contains("https://example.org/"), "{visible}");
    assert!(visible.ends_with('…'));
    assert!(t.pos.x + t.galley.size().x <= 960. - 49. - 11. + 1.);
}

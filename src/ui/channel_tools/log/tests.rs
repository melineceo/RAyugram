use super::*;

#[test]
fn journal_from_profile_preserves_search_dialog_and_unread_counts() {
    use crate::ui::channel_tools::{Mode, log_chat, open};
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    let id = -1_000_000_000_088;
    let mut forum = crate::app::test_dialog(id);
    forum.unread = 4;
    forum.forum = true;
    app.chats.push(forum);
    app.selected_chat = Some(7);
    app.chat_search = "live search".into();
    let mut rights = crate::telegram::filters::test_filter_dialog(id);
    open(&mut app, id, Mode::Log);
    assert!(!app.channel_tools.log_open());
    rights.admin_access = crate::telegram::channel_tools::AdminAccess::Log;
    app.filter_dialogs.insert(id, rights);
    open(&mut app, id, Mode::Log);
    assert_eq!(app.selected_chat, Some(7));
    assert_eq!(app.chat_search, "live search");
    assert_ne!(app.forum.chat, Some(id));
    assert_eq!(log_chat(&app).unwrap().unread, 4);
    app.channel_tools.leave_log();
    assert_eq!(app.selected_chat, Some(7));
    assert_eq!(app.chats.iter().find(|c| c.id == id).unwrap().unread, 4);
    app.selected_chat = None;
    open(&mut app, id, Mode::Log);
    assert!(app.channel_tools.log_open());
    assert_eq!(app.selected_chat, None);
    app.channel_tools.leave_log();
}

fn batch(min: i64, max: i64, full: bool) -> Batch {
    Batch {
        members: None,
        events: vec![],
        min: Some(min),
        max: Some(max),
        full,
    }
}

#[test]
fn matching_journal_refreshes_the_same_channel_even_when_archived() {
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    let id = -1_000_000_000_088;
    let mut ch = crate::app::test_dialog(id);
    ch.kind = crate::model::ChatKind::Channel;
    ch.members_count = Some(18);
    ch.unread = 7;
    app.archived_chats.push(ch);
    let mut screen = Screen::new(id);
    screen.pending = Some((2, Direction::Initial));
    let mut b = batch(3, 3, false);
    b.members = Some(14);
    screen.receive(&mut app, 1, Ok(Page::Log(b.clone())));
    assert_eq!(app.archived_chats[0].members_count, Some(18));
    screen.receive(&mut app, 2, Ok(Page::Log(b)));
    assert_eq!(app.archived_chats[0].members_count, Some(14));
    screen.pending = Some((3, Direction::Older));
    screen.receive(&mut app, 3, Ok(Page::Log(batch(2, 2, false))));
    assert_eq!(app.archived_chats[0].members_count, Some(14));
    assert_eq!(app.archived_chats[0].unread, 7);
}

#[test]
fn recent_actions_paginate_and_poll_without_skipping_a_burst() {
    let mut pages = Pages::default();
    pages.merge(Direction::Initial, batch(101, 200, true));
    pages.merge(Direction::Older, batch(2, 101, true));
    assert_eq!((pages.min, pages.max), (Some(2), Some(200)));
    pages.merge(
        Direction::Live {
            after: 200,
            before: 0,
        },
        batch(310, 409, true),
    );
    assert_eq!(
        pages.more_live,
        Some(Direction::Live {
            after: 200,
            before: 310
        })
    );
    pages.merge(pages.more_live.unwrap(), batch(210, 309, true));
    pages.merge(pages.more_live.unwrap(), batch(201, 209, false));
    assert_eq!(
        (pages.min, pages.max, pages.more_live),
        (Some(2), Some(409), None)
    );
    pages.merge(Direction::Older, batch(2, 2, false));
    assert!(pages.done);
}
#[test]
fn journal_publishes_one_batch_and_recovers_a_failed_continuation_on_the_next_tick() {
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    let mut s = Screen::new(42);
    s.first = false;
    s.pages.merge(Direction::Initial, notices(1, 10));
    assert!(s.pages.done);
    let after = Direction::Live {
        after: 10,
        before: 0,
    };
    let mut page = notices(16, 115);
    page.full = true;
    s.pending = Some((1, after));
    s.receive(&mut app, 1, Ok(Page::Log(page.clone())));
    assert_eq!(s.pages.rows.len(), 10);
    assert!(s.pages.unread.is_empty());
    let next = Direction::Live {
        after: 10,
        before: 16,
    };
    assert_eq!(s.pages.more_live, Some(next));
    s.pending = Some((2, next));
    s.receive(&mut app, 2, Err("network".into()));
    assert_eq!(s.pages.more_live, Some(next));
    assert_eq!(s.pages.rows.len(), 110);
    assert_eq!(s.pages.unread.len(), 100);
    let deadline = s.refresh_at;
    // The isolated application has no network worker. An immediate retry
    // would surface the connection error and permanently block polling.
    s.tick(&mut app, deadline - Duration::from_millis(1));
    assert!(s.pending.is_none() && s.error.is_none());
    s.pending = Some((3, next));
    s.receive(&mut app, 3, Ok(Page::Log(notices(10, 16))));
    assert_eq!(s.pages.rows.len(), 115);
    assert_eq!(s.pages.unread.len(), 105);
    assert!(s.pages.more_live.is_none() && s.pages.staged.is_empty());
    assert_eq!(s.pages.max, Some(115));
    let mut fresh = Pages::default();
    fresh.merge(Direction::Initial, notices(1, 10));
    fresh.merge(after, page);
    fresh.merge(next, notices(11, 15));
    assert_eq!(
        fresh.rows.keys().collect::<Vec<_>>(),
        s.pages.rows.keys().collect::<Vec<_>>()
    );
    assert_eq!(fresh.unread, s.pages.unread);
}

#[test]
fn journal_does_not_publish_staged_pages_from_a_previous_filter() {
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    let mut s = Screen::new(42);
    s.pages.merge(Direction::Initial, notices(1, 10));
    let mut page = notices(16, 115);
    page.full = true;
    s.pages.merge(
        Direction::Live {
            after: 10,
            before: 0,
        },
        page,
    );
    s.pending = Some((1, s.pages.more_live.unwrap()));
    s.query = "new".to_owned();
    s.apply_search();
    s.receive(&mut app, 1, Ok(Page::Log(notices(11, 15))));
    assert!(s.pages.rows.is_empty());
    assert!(s.pages.unread.is_empty() && s.pages.staged.is_empty());
    assert!(s.pages.more_live.is_none());
}

#[test]
fn recent_search_discards_late_reply_and_escape_unwinds_once() {
    let mut state = Screen::new(7);
    state.searching = true;
    state.query = "new".into();
    state.pending = Some((123, Direction::Older));
    assert!(state.expects(7, 123));
    assert!(!state.expects(8, 123));
    state.apply_search();
    assert!(!state.expects(7, 123));
    assert_eq!(state.search, "new");
    state.show_filter = true;
    assert!(!state.back());
    assert!(!state.show_filter);
    assert!(!state.back());
    assert!(state.query.is_empty() && state.search.is_empty());
    assert!(!state.back());
    assert!(!state.searching);
    assert!(state.back());
}

#[test]
fn admin_rights_error_drops_previously_displayed_history() {
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    let mut state = Screen::new(7);
    state.pages.merge(Direction::Initial, batch(22, 32, false));
    state.pending = Some((
        13,
        Direction::Live {
            after: 32,
            before: 0,
        },
    ));
    state.show_filter = true;
    state.receive(&mut app, 13, Err("CHAT_ADMIN_REQUIRED".into()));
    assert_eq!(state.pages.min, None);
    assert!(state.error.is_some() && !state.show_filter);
}

fn notices(from: i64, to: i64) -> Batch {
    let actor = std::sync::Arc::new(log::Person {
        id: 4,
        name: "Гость".into(),
        username: None,
        color: None,
        background_emoji: None,
        hash: 0,
        is_self: false,
    });
    Batch {
        events: (from..=to)
            .map(|id| Event {
                id,
                date: 1_700_000_000,
                actor: actor.clone(),
                deleted: false,
                part: None,
                notice: crate::text::entities::TextWithEntities::plain(format!("Событие {id}")),
            })
            .collect(),
        ..batch(from, to, false)
    }
}

fn frame(
    app: &mut App,
    s: &mut Screen,
    events: Vec<egui::Event>,
) -> (bool, Vec<(String, egui::Pos2)>) {
    let ctx = app.context.clone();
    let mut chat = crate::app::test_dialog(s.chat);
    chat.broadcast = true;
    chat.kind = ChatKind::Channel;
    let mut open = false;
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(960., 1048.))),
            events,
            ..Default::default()
        },
        |ui| {
            let mut pane = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(Rect::from_min_max(pos2(333., 24.), pos2(959., 1047.))),
            );
            open = s.show(&mut pane, app, &chat);
        },
    );
    output.textures_delta.clear();
    let text = output
        .shapes
        .iter()
        .filter_map(|shape| {
            if let egui::Shape::Text(t) = &shape.shape
                && shape.clip_rect.contains(t.pos + vec2(3., 7.))
            {
                Some((t.galley.job.text.clone(), t.pos + vec2(3., 7.)))
            } else {
                None
            }
        })
        .collect();
    (open, text)
}

fn click(app: &mut App, s: &mut Screen, at: egui::Pos2, button: egui::PointerButton) {
    for pressed in [true, false] {
        frame(
            app,
            s,
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
        );
    }
}

#[test]
fn real_viewport_keeps_a_visible_row_on_refresh_and_honors_jump_buttons() {
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    let mut s = Screen::new(-1000000000088);
    s.first = false;
    s.pages.merge(Direction::Initial, notices(1, 45));
    s.pages.done = true;
    frame(&mut app, &mut s, vec![]);
    let (_, before) = frame(&mut app, &mut s, vec![]);
    let locate = |rows: &[(String, egui::Pos2)], name: &str| {
        rows.iter().find(|(t, _)| t == name).map(|(_, p)| p.y)
    };
    let y = locate(&before, "Событие 40").expect("initial bottom");
    assert_eq!(locate(&before, "Событие 41"), Some(y + 38.));
    let live = Direction::Live {
        after: 45,
        before: 0,
    };
    for token in [7, 8] {
        s.pending = Some((token, live));
        s.receive(&mut app, token, Ok(Page::Log(notices(45, 51))));
    }
    frame(&mut app, &mut s, vec![]);
    let (_, after) = frame(&mut app, &mut s, vec![]);
    assert_eq!(s.pages.unread.len(), 6);
    assert_eq!(locate(&after, "Событие 40"), Some(y));
    assert!(locate(&after, "Событие 51").is_none());
    // Allow the historyToDown transition to settle deterministically.
    for _ in 0..15 {
        frame(&mut app, &mut s, vec![]);
    }
    let (_, rows) = frame(&mut app, &mut s, vec![]);
    let at = rows.iter().find(|(t, _)| t == "6").expect("badge").1 + vec2(0., 26.);
    click(&mut app, &mut s, at, egui::PointerButton::Secondary);
    assert_eq!(s.pages.unread.len(), 6);
    click(&mut app, &mut s, at, egui::PointerButton::Primary);
    assert!(s.pages.unread.is_empty());
    s.reset();
    assert!(s.pages.rows.is_empty());
}

fn log_part(e: &Event, id: i32, text: &str) -> log::Part {
    log::Part {
        author: e.actor.clone(),
        text: crate::text::entities::TextWithEntities::plain(text),
        original: None,
        media: None,
        giveaway: None,
        form: None,
        message_id: Some(id),
        topic: None,
        reply: None,
        keyboard: None,
        sent: None,
        protected: false,
    }
}

#[test]
fn journal_checklist_layout_keeps_long_tasks_and_has_no_completion_action() {
    use crate::text::entities::TextWithEntities as Text;
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    let mut s = Screen::new(-1_000_000_000_088);
    s.first = false;
    let mut data = notices(3, 3);
    let mut post = log_part(&data.events[0], 30, "Список дел");
    let long = "Длинный пункт ".repeat(10);
    post.form = Some(Box::new(log::Form::Checklist {
        shared: true,
        tasks: vec![
            (Text::plain(&long), None),
            (Text::plain("Завершено"), Some(post.author.clone())),
        ],
    }));
    data.events[0].part = Some(post);
    s.pages.merge(Direction::Initial, data);
    s.pages.done = true;
    frame(&mut app, &mut s, vec![]);
    let rows = frame(&mut app, &mut s, vec![]).1;
    let at = rows.iter().find(|(label, _)| label == &long).unwrap().1;
    let done = rows
        .iter()
        .find(|(label, _)| label == "Завершено")
        .unwrap()
        .1;
    assert!(done.y - at.y > 50.);
    click(
        &mut app,
        &mut s,
        at - vec2(22., 0.),
        egui::PointerButton::Primary,
    );
    assert!(app.pending_message_actions.is_empty());
    let part = s.pages.rows[&3].part.as_ref().unwrap();
    assert!(
        matches!(part.form.as_deref(),Some(log::Form::Checklist{tasks,..}) if tasks[0].1.is_none())
    );
    app.ayu.streamer_mode = true;
    s.view.invalidate();
    let hidden = frame(&mut app, &mut s, vec![]).1;
    assert!(
        hidden
            .iter()
            .all(|(label, _)| !label.contains("Завершено") && !label.contains("Длинный"))
    );
}

#[test]
fn logged_giveaway_opens_details_from_the_event_without_reading_its_chat() {
    use crate::telegram::giveaway::{Giveaway, Reply};
    use crate::ui::chats::giveaway as cards;
    use grammers_tl_types::{enums::payments::GiveawayInfo, types::payments::GiveawayInfo as Live};
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    let chat = -1_000_000_000_088;
    let mut example = crate::app::test_dialog(chat);
    example.broadcast = true;
    example.kind = ChatKind::Channel;
    example.unread = 3;
    app.chats.push(example);
    let mut s = Screen::new(chat);
    s.first = false;
    let event = 1_i64 << 40;
    let mut data = notices(event, event);
    let mut post = log_part(&data.events[0], 12, "");
    post.giveaway = Some(Box::new(Giveaway {
        only_new: false,
        channels: vec![chat],
        countries: vec![],
        extra: "Bonus".into(),
        quantity: 1,
        months: 12,
        stars: 0,
        until: 1800000000,
        results: None,
    }));
    data.events[0].part = Some(post);
    s.pages.merge(Direction::Initial, data);
    s.pages.done = true;
    frame(&mut app, &mut s, vec![]);
    let (_, rows) = frame(&mut app, &mut s, vec![]);
    assert!(rows.iter().any(|(label, _)| label.contains("Bonus")));
    let button = rows
        .iter()
        .find(|(label, _)| label == "ПОДРОБНЕЕ")
        .unwrap()
        .1;
    let first = app.next_request_id();
    click(&mut app, &mut s, button, egui::PointerButton::Secondary);
    let next = app.next_request_id();
    assert!((first + 1..next).all(|t| !app.channel_tools.giveaways.expects(t)));
    click(&mut app, &mut s, button, egui::PointerButton::Primary);
    let last = app.next_request_id();
    let token = (next + 1..last)
        .find(|&t| app.channel_tools.giveaways.expects(t))
        .unwrap();
    app.channel_tools.log = Some(s);
    assert!(giveaway(&app, (chat, 12), event + 1).is_none());
    assert!(giveaway(&app, (chat, 11), event).is_none());
    assert!(giveaway(&app, (chat, 12), event).is_some());
    cards::receive(
        &mut app,
        chat,
        token,
        Ok(Page::Giveaway(Reply::Info(GiveawayInfo::Info(Live {
            participating: false,
            preparing_results: false,
            start_date: 1790000000,
            admin_disallowed_chat_id: None,
            joined_too_early_date: None,
            disallowed_country: None,
        })))),
    );
    assert!(cards::is_open(&app));
    assert_eq!(app.selected_chat, None);
    assert_eq!(app.chats.iter().find(|c| c.id == chat).unwrap().unread, 3);
    assert!(app.message(chat, 12).is_none());
    app.channel_tools.leave_log();
    let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| cards::dialog(ui, &mut app));
    frame.textures_delta.clear();
    assert!(!cards::is_open(&app));
}

#[test]
fn reply_opens_collapsed_original_in_log_without_fetching_normal_messages() {
    use egui::PointerButton::Primary;
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    let mut s = Screen::new(-1000000000088);
    s.first = false;
    let mut data = notices(1, 5);
    for e in &mut data.events {
        let id = e.id as i32;
        e.deleted = id < 5;
        e.part = Some(log_part(e, id + 20, &format!("Текст {id}")));
    }
    let reply = &mut data.events[4];
    let mut part = log_part(reply, 25, "Ответ на удалённую запись в этой группе");
    part.reply = Some(crate::model::ReplyTo {
        message_id: 23,
        peer_id: None,
        top_message_id: None,
        manual_quote: false,
        quote_text: None,
        quote_entities: vec![],
    });
    reply.part = Some(part);
    s.pages.merge(Direction::Initial, data);
    s.pages.done = true;
    let mut event = s.pages.rows[&5].clone();
    assert_eq!(s.pages.original(s.chat, &event).unwrap().id, 3);
    event.part.as_mut().unwrap().reply.as_mut().unwrap().peer_id = Some(99);
    assert!(s.pages.original(s.chat, &event).is_none());
    event.part.as_mut().unwrap().reply.as_mut().unwrap().peer_id = Some(s.chat);
    event.id = 3;
    assert!(s.pages.original(s.chat, &event).is_none());
    frame(&mut app, &mut s, vec![]);
    let (_, rows) = frame(&mut app, &mut s, vec![]);
    let at = rows
        .iter()
        .find(|(t, _)| t == "Текст 3")
        .expect("quoted text")
        .1;
    assert_eq!(rows.iter().filter(|(t, _)| t == "Текст 3").count(), 1);
    click(&mut app, &mut s, at, Primary);
    let (open, rows) = frame(&mut app, &mut s, vec![]);
    assert!(open && !s.headers.jumped);
    assert_eq!(
        rows.iter().filter(|(t, _)| t == "Текст 3").count(),
        2,
        "{rows:?}"
    );
    assert!(!app.loading_replies.contains(&(s.chat, 23)));
    assert!(app.message(s.chat, 23).is_none());
    assert!(app.selected_chat.is_none());
    s.reset();
    assert!(s.pages.messages.is_empty());
}

#[test]
fn log_keeps_deleted_button_copy_menu_separate_from_message_and_chat() {
    use crate::telegram::bots::Keyboard;
    use egui::PointerButton::{Primary, Secondary};
    use grammers_tl_types::types as t;
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    let mut s = Screen::new(-1000000000088);
    s.first = false;
    let mut data = notices(33, 33);
    let e = &mut data.events[0];
    e.deleted = true;
    e.part = Some(log::Part {
        author: e.actor.clone(),
        text: crate::text::entities::TextWithEntities::plain("Бот"),
        original: None,
        media: None,
        giveaway: None,
        form: None,
        message_id: Some(7),
        topic: None,
        reply: None,
        sent: None,
        protected: false,
        keyboard: Some(
            Keyboard {
                bot: 42,
                markup: t::ReplyInlineMarkup {
                    force_reply: false,
                    rows: vec![
                        t::KeyboardInlineButtonRow {
                            buttons: vec![
                                t::KeyboardInlineButton {
                                    text: "Нажмите".into(),
                                    style: None,
                                    r#type: t::InlineButtonTypeCallback {
                                        requires_password: false,
                                        data: b"abc".to_vec(),
                                    }
                                    .into(),
                                }
                                .into(),
                            ],
                        }
                        .into(),
                    ],
                }
                .into(),
            }
            .into(),
        ),
    });
    s.pages.merge(Direction::Initial, data);
    s.pages.done = true;
    frame(&mut app, &mut s, vec![]);
    let (_, rows) = frame(&mut app, &mut s, vec![]);
    let at = rows
        .iter()
        .find(|(t, _)| t == "Нажмите")
        .expect("inline keyboard")
        .1;
    assert!(at.y > rows.iter().find(|(t, _)| t == "Бот").unwrap().1.y);
    click(&mut app, &mut s, at, Primary);
    assert!(app.selected_chat.is_none());
    assert!(!egui::Popup::is_any_open(&ctx));
    click(&mut app, &mut s, at, Secondary);
    let (_, rows) = frame(&mut app, &mut s, vec![]);
    assert!(
        rows.iter().any(|(t, _)| t == "Скопировать callback-данные"),
        "{rows:?}"
    );
    assert!(!rows.iter().any(|(t, _)| t == "Копировать текст"));
}

#[test]
fn log_search_context_menu_edits_the_query_and_preserves_the_search_layer() {
    use egui::PointerButton::{Primary, Secondary};
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    let mut s = Screen::new(-1000000000088);
    s.first = false;
    s.searching = true;
    s.focus = true;
    s.query = "Testa".into();
    s.search = s.query.clone();
    let field = pos2(425., 52.);
    for _ in 0..3 {
        assert!(frame(&mut app, &mut s, vec![]).0);
    }
    for command in ["Выбрать всё", "Удалить"] {
        click(&mut app, &mut s, field, Secondary);
        frame(&mut app, &mut s, vec![]);
        let (_, menu) = frame(&mut app, &mut s, vec![]);
        let at = menu
            .iter()
            .find(|(text, _)| text == command)
            .unwrap_or_else(|| panic!("{command} missing in {menu:?}"))
            .1;
        click(&mut app, &mut s, at, Primary);
        assert!(frame(&mut app, &mut s, vec![]).0 && s.searching);
        assert!(!egui::Popup::is_any_open(&ctx));
    }
    assert!(s.query.is_empty() && s.search.is_empty() && s.debounce.is_none());
}

#[test]
fn log_selection_opens_its_own_menu_and_escape_does_not_skip_a_layer() {
    use egui::PointerButton::{Primary, Secondary};
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    let mut s = Screen::new(-1000000000088);
    s.first = false;
    let mut data = notices(32, 32);
    let e = &mut data.events[0];
    e.notice = crate::text::entities::TextWithEntities::plain("");
    e.part = Some(log::Part {
        author: e.actor.clone(),
        text: crate::text::entities::TextWithEntities::plain("Текст для проверки"),
        original: None,
        media: None,
        giveaway: None,
        form: None,
        message_id: None,
        topic: None,
        reply: None,
        keyboard: None,
        sent: None,
        protected: false,
    });
    s.pages.merge(Direction::Initial, data);
    s.pages.done = true;
    frame(&mut app, &mut s, vec![]);
    let (_, rows) = frame(&mut app, &mut s, vec![]);
    let at = rows
        .iter()
        .find(|(s, _)| s == "Текст для проверки")
        .expect("label")
        .1;
    let end = at + vec2(52., 0.);
    for (pos, pressed) in [(at, true), (end, false)] {
        frame(
            &mut app,
            &mut s,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
        );
    }
    click(&mut app, &mut s, at + vec2(18., 0.), Secondary);
    let (_, rows) = frame(&mut app, &mut s, vec![]);
    assert!(
        rows.iter().any(|(t, _)| t == "Копировать выделенное"),
        "{rows:?}"
    );
    let esc = |pressed| {
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Default::default(),
        }]
    };
    assert!(frame(&mut app, &mut s, esc(true)).0);
    assert!(frame(&mut app, &mut s, esc(false)).0);
    assert!(!frame(&mut app, &mut s, esc(true)).0);
}

#[test]
fn single_admin_avatar_and_checkbox_follow_the_dialog_filter() {
    use egui::PointerButton::{Primary, Secondary};
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    let mut s = Screen::new(-1000000000088);
    s.broadcast = true;
    s.roster.push(AdminRow {
        id: 14,
        title: "Admin".into(),
        editable: false,
        reference: None,
    });
    s.show_filter = true;
    let mut show = |at: Option<(egui::Pos2, egui::PointerButton)>| {
        let mut labels = Vec::new();
        for step in 0..5 {
            let events = if let Some((pos, button)) = at
                && step < 2
            {
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button,
                        pressed: step == 0,
                        modifiers: Default::default(),
                    },
                ]
            } else {
                vec![]
            };
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(960., 1048.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let mut body = ui.max_rect();
                    body.min.y += 24.;
                    ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                        s.dialog(ui, &mut app)
                    });
                },
            );
            out.textures_delta.clear();
            labels = out
                .shapes
                .iter()
                .filter_map(|shape| {
                    if let egui::Shape::Text(t) = &shape.shape {
                        Some((
                            t.galley.job.text.clone(),
                            t.galley.rect.translate(t.pos.to_vec2()).center(),
                        ))
                    } else {
                        None
                    }
                })
                .collect();
        }
        labels
    };
    let labels = show(None);
    let at = |label: &str| labels.iter().find(|(text, _)| text == label).unwrap().1;
    let avatar = pos2(395., at("Admin").y);
    assert!((avatar.y - 649.).abs() < 3., "{avatar:?}");
    show(Some((avatar, Primary)));
    show(Some((at("Admin"), Secondary)));
    show(Some((at("Сохранить"), Primary)));
    assert_eq!(s.filter.admins, Some(Vec::new()));
    assert_eq!(s.filter.selected, Some(log::flags(true)));
    assert!(!s.show_filter);
}

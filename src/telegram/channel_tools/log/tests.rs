use super::*;
use grammers_session::types::PeerId;

fn reference(id: PeerId) -> PeerRef {
    PeerRef {
        id,
        auth: Default::default(),
    }
}

#[test]
fn server_query_preserves_scope_paging_and_grouped_flags() {
    let peer = reference(PeerId::channel_unchecked(7));
    let user = reference(PeerId::user(12).unwrap());
    let mut q = Query {
        before: 123,
        after: 45,
        broadcast: true,
        search: "метка".into(),
        filter: Filter::default(),
    };
    let default = q.request(peer).unwrap();
    assert!(default.events_filter.is_none() && default.admins.is_none());
    assert_eq!(
        (
            default.q.as_str(),
            default.limit,
            default.max_id,
            default.min_id
        ),
        ("метка", 100, 123, 45)
    );
    assert!(q.request(user).is_err());
    q.filter = Filter {
        selected: Some(ADMIN | RESTRICTIONS | JOIN | TAGS | EDITED),
        admins: Some(vec![user]),
    };
    let request = q.request(peer).unwrap();
    assert_eq!(request.admins.unwrap().len(), 1);
    let e::ChannelAdminLogEventsFilter::Filter(filter) = request.events_filter.unwrap();
    assert!(
        filter.join
            && filter.invite
            && filter.promote
            && filter.demote
            && filter.ban
            && filter.unban
            && filter.kick
            && filter.unkick
    );
    assert!(filter.edit && filter.edit_rank);
    assert!(!(filter.delete || filter.leave || filter.forums || filter.send || filter.settings));
    assert_eq!(flags(false) ^ flags(true), TOPICS | PINS);
    q.filter.admins = Some(vec![peer]);
    assert!(q.request(peer).is_err());
}

#[test]
fn stopped_poll_and_completed_tasks_preserve_their_structure_in_the_log() {
    use grammers_tl_types::{Deserializable, Serializable};
    let text = |s: &str| {
        t::TextWithEntities {
            text: s.into(),
            entities: vec![],
        }
        .into()
    };
    let ctx = Context {
        people: HashMap::new(),
        broadcast: false,
        default_color: 0,
    };
    let mut raw =
        telegram::message_tests::incoming(t::PeerChannel { channel_id: 42 }.into(), "Описание");
    let result = t::PollAnswerVoters {
        chosen: true,
        correct: false,
        option: vec![1],
        voters: Some(2),
        recent_voters: Some(vec![]),
    };
    raw.media = Some(
        t::MessageMediaPoll {
            poll: t::Poll {
                id: 5,
                closed: true,
                public_voters: false,
                multiple_choice: false,
                quiz: false,
                open_answers: false,
                revoting_disabled: false,
                shuffle_answers: false,
                hide_results_until_close: false,
                creator: false,
                subscribers_only: false,
                countries_iso2: None,
                question: text("Готово?"),
                answers: ["Нет", "Да"]
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        t::PollAnswer {
                            text: text(s),
                            option: vec![i as u8],
                            media: None,
                            added_by: None,
                            date: None,
                        }
                        .into()
                    })
                    .collect(),
                close_period: None,
                close_date: None,
                hash: 0,
            }
            .into(),
            results: t::PollResults {
                min: false,
                has_unread_votes: false,
                can_view_stats: false,
                results: Some(vec![result.into()]),
                total_voters: Some(2),
                recent_voters: None,
                solution: None,
                solution_entities: None,
                solution_media: None,
            }
            .into(),
            attached_media: None,
        }
        .into(),
    );
    let stop = e::ChannelAdminLogEvent::from(t::ChannelAdminLogEvent {
        id: 90,
        date: 180,
        user_id: 7,
        action: t::ChannelAdminLogEventActionStopPoll {
            message: raw.clone().into(),
        }
        .into(),
    });
    raw.media = Some(
        t::MessageMediaToDo {
            todo: t::TodoList {
                others_can_append: false,
                others_can_complete: true,
                title: text("Задачи"),
                list: vec![
                    t::TodoItem {
                        id: 9,
                        title: text("Сделать"),
                    }
                    .into(),
                ],
            }
            .into(),
            completions: Some(vec![
                t::TodoCompletion {
                    id: 9,
                    completed_by: t::PeerUser { user_id: 14 }.into(),
                    date: 10,
                }
                .into(),
            ]),
        }
        .into(),
    );
    let pin = e::ChannelAdminLogEvent::from(t::ChannelAdminLogEvent {
        id: 91,
        date: 190,
        user_id: 7,
        action: t::ChannelAdminLogEventActionUpdatePinned {
            message: raw.into(),
        }
        .into(),
    });
    let batch = ctx.convert(
        [pin, stop]
            .iter()
            .map(|item| e::ChannelAdminLogEvent::from_bytes(&item.to_bytes()).unwrap())
            .collect(),
    );
    let part = |id| {
        batch
            .events
            .iter()
            .find(|item| item.id == id)
            .unwrap()
            .part
            .as_ref()
            .unwrap()
    };
    assert_eq!(part(90).text.text, "Готово?");
    let Some(Form::Poll {
        poll,
        options,
        description,
    }) = part(90).form.as_deref()
    else {
        panic!()
    };
    assert_eq!(description.text, "Описание");
    assert_eq!(options[1].text, "Да");
    assert_eq!(poll.answers[1].voters, Some(2));
    assert!(poll.closed && poll.answers[1].chosen && part(90).media.is_none());
    let Some(Form::Checklist { tasks, shared }) = part(91).form.as_deref() else {
        panic!()
    };
    assert_eq!(part(91).text.text, "Задачи");
    assert!(*shared);
    assert_eq!(tasks[0].0.text, "Сделать");
    assert_eq!(tasks[0].1.as_ref().unwrap().id, 14);
}

#[test]
fn pin_log_keeps_a_giveaway_as_structured_media() {
    use grammers_tl_types::{Deserializable, Serializable};
    let ctx = Context {
        people: HashMap::new(),
        broadcast: true,
        default_color: 0,
    };
    let mut raw = telegram::message_tests::incoming(t::PeerChannel { channel_id: 42 }.into(), "");
    raw.media = Some(
        t::MessageMediaGiveaway {
            only_new_subscribers: true,
            winners_are_visible: true,
            channels: vec![42, 43],
            countries_iso2: Some(vec!["KZ".into()]),
            prize_description: Some("Дополнительный приз".into()),
            quantity: 1,
            months: Some(12),
            stars: None,
            until_date: 1800000000,
        }
        .into(),
    );
    let entry = e::ChannelAdminLogEvent::from(t::ChannelAdminLogEvent {
        id: 1_i64 << 40,
        date: 180,
        user_id: 42,
        action: t::ChannelAdminLogEventActionUpdatePinned {
            message: e::Message::Message(raw.clone()),
        }
        .into(),
    });
    let batch = ctx.convert(vec![
        e::ChannelAdminLogEvent::from_bytes(&entry.to_bytes()).unwrap(),
    ]);
    let post = batch.events[0].part.as_ref().expect("pinned message");
    let g = post.giveaway.as_deref().unwrap();
    assert_eq!(post.message_id, Some(raw.id));
    assert_eq!((g.months, g.quantity, g.channels.len()), (12, 1, 2));
    assert_eq!(g.extra, "Дополнительный приз");
    assert!(post.text.text.is_empty() && post.media.is_none());
}

#[test]
fn deleted_forum_message_keeps_reply_keyboard_and_local_event_id_separate() {
    use grammers_tl_types::{Deserializable, Serializable};
    let context = Context {
        people: HashMap::new(),
        broadcast: false,
        default_color: 0,
    };
    let mut raw =
        telegram::message_tests::incoming(t::PeerChannel { channel_id: 42 }.into(), "Тест");
    raw.from_id = Some(t::PeerUser { user_id: 77 }.into());
    raw.via_bot_id = Some(99);
    raw.reply_markup = Some(
        t::ReplyInlineMarkup {
            force_reply: false,
            rows: vec![
                t::KeyboardInlineButtonRow {
                    buttons: vec![
                        t::KeyboardInlineButton {
                            style: None,
                            text: "Выбор".into(),
                            r#type: t::InlineButtonTypeCallback {
                                requires_password: false,
                                data: vec![0, 255, 1],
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
    );
    for (reply, forum, expected) in [
        (Some(5), true, Some(5)),
        (None, true, Some(3)),
        (None, false, None),
    ] {
        raw.reply_to = Some(
            t::MessageReplyHeader {
                reply_to_scheduled: false,
                forum_topic: forum,
                quote: true,
                reply_to_ephemeral: false,
                reply_to_msg_id: reply,
                reply_to_peer_id: None,
                reply_from: None,
                reply_media: None,
                reply_to_top_id: Some(3),
                quote_text: Some("цитата".into()),
                quote_entities: None,
                quote_offset: None,
                todo_item_id: None,
                poll_option: None,
                quote_rich: None,
            }
            .into(),
        );
        let event = e::ChannelAdminLogEvent::from(t::ChannelAdminLogEvent {
            id: 1_i64 << 40,
            date: 140,
            user_id: 4,
            action: t::ChannelAdminLogEventActionDeleteMessage {
                message: e::Message::Message(raw.clone()),
            }
            .into(),
        });
        let batch = context.convert(vec![
            e::ChannelAdminLogEvent::from_bytes(&event.to_bytes()).unwrap(),
        ]);
        let e = &batch.events[0];
        assert!(e.deleted);
        assert_eq!(e.id, 1_i64 << 40);
        let part = e.part.as_ref().unwrap();
        assert_eq!(part.author.id, 77);
        assert_eq!(part.message_id, Some(raw.id));
        assert_eq!(part.topic, forum.then_some(3));
        assert_eq!(part.reply.as_ref().map(|r| r.message_id), expected);
        assert_eq!(
            part.reply.as_ref().is_some_and(|r| r.manual_quote),
            reply.is_some()
        );
        assert_eq!(
            part.reply.as_ref().and_then(|r| r.quote_text.as_deref()),
            reply.map(|_| "цитата")
        );
        let keyboard = part.keyboard.as_ref().unwrap();
        assert_eq!(keyboard.bot, 99);
        assert_eq!(
            keyboard.markup.to_bytes(),
            raw.reply_markup.as_ref().unwrap().to_bytes()
        );
    }
}

#[test]
fn edited_description_keeps_old_value_and_linked_author() {
    let author = Arc::new(Person {
        id: 42,
        name: "Δ🌞".into(),
        username: None,
        color: None,
        background_emoji: None,
        hash: 25,
        is_self: false,
    });
    let context = Context {
        people: HashMap::from([(42, author)]),
        broadcast: true,
        default_color: 0,
    };
    let event = t::ChannelAdminLogEvent {
        id: 1234,
        date: 100,
        user_id: 42,
        action: t::ChannelAdminLogEventActionChangeAbout {
            prev_value: "до".into(),
            new_value: "после".into(),
        }
        .into(),
    };
    let batch = context.convert(vec![event.into()]);
    assert_eq!((batch.min, batch.max), (Some(1234), Some(1234)));
    let e = &batch.events[0];
    assert!(e.notice.text.contains("Δ🌞"));
    let actor = e
        .notice
        .entities
        .iter()
        .find(|ent| matches!(ent.kind, EntityKind::MentionName(_)))
        .unwrap();
    assert_eq!(actor.range.length, 3);
    let body = e.part.as_ref().unwrap();
    assert_eq!(body.text.text, "после");
    assert_eq!(body.original.as_ref().unwrap().1.text, "до");
}

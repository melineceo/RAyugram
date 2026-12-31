use super::*;
use e::ChannelAdminLogEventAction as Action;
use e::ExportedChatInvite as Invite;
use telegram::peer_id;

impl Part {
    fn new(author: Arc<Person>, text: Text) -> Self {
        Self {
            author,
            text,
            original: None,
            media: None,
            giveaway: None,
            form: None,
            protected: false,
            message_id: None,
            topic: None,
            reply: None,
            keyboard: None,
            sent: None,
        }
    }
    fn previous(mut self, title: &'static str, old: Text) -> Self {
        if !old.text.is_empty() {
            self.original = Some((title, old));
        }
        self
    }
}

fn text_link(label: &str, url: String) -> Text {
    let mut text = Text::plain(label);
    mark(&mut text, EntityKind::TextUrl { url });
    text
}

fn invite(link: &Invite) -> Text {
    let Invite::ChatInviteExported(v) = link else {
        return Text::plain("");
    };
    let source = v
        .link
        .trim_start_matches("https://")
        .trim_start_matches("t.me/joinchat/")
        .trim_start_matches("t.me/+");
    let name = v
        .title
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or(source);
    if source.ends_with('…') {
        Text::plain(name)
    } else {
        text_link(name, v.link.clone())
    }
}

fn invite_change(prev: &Invite, next: &Invite) -> Text {
    let mut result = format(
        tr(
            "lng_admin_log_edited_invite_link",
            "изменил(а) ссылку-приглашение {link}",
        ),
        &[("link", invite(next))],
    );
    if let (Invite::ChatInviteExported(a), Invite::ChatInviteExported(b)) = (prev, next) {
        let mut line = |title: &str, old: Option<String>, new: Option<String>| {
            if old != new {
                let fill = |v: Option<String>| {
                    Text::plain(v.filter(|s| !s.is_empty()).unwrap_or_else(|| "—".into()))
                };
                let t = format(title, &[("previous", fill(old)), ("limit", fill(new))]);
                result.text.push_str("\n\n");
                result.text.push_str(&t.text);
            }
        };
        line(
            tr(
                "lng_admin_log_invite_link_label",
                "Название: {previous} → {limit}",
            ),
            a.title.clone(),
            b.title.clone(),
        );
        line(
            tr(
                "lng_admin_log_invite_link_expire_date",
                "Срок действия: {previous} → {limit}",
            ),
            a.expire_date.map(when),
            b.expire_date.map(when),
        );
        line(
            tr(
                "lng_admin_log_invite_link_usage_limit",
                "Число вступлений: {previous} → {limit}",
            ),
            a.usage_limit.map(|n| n.to_string()),
            b.usage_limit.map(|n| n.to_string()),
        );
        if a.request_needed != b.request_needed {
            result.text.push_str("\n\n");
            result.text.push_str(if b.request_needed {
                tr(
                    "lng_admin_log_invite_link_request_needed",
                    "Теперь для вступления требуется одобрение администратора.",
                )
            } else {
                tr(
                    "lng_admin_log_invite_link_request_not_needed",
                    "Одобрение администратора больше не требуется.",
                )
            });
        }
    }
    mark(&mut result, EntityKind::Italic);
    result
}

fn username(name: &str) -> Text {
    let mut out = if name.is_empty() {
        Text::plain("")
    } else {
        Text::plain(format!("https://t.me/{name}"))
    };
    mark(&mut out, EntityKind::Url);
    out
}

fn topic(raw: &e::ForumTopic) -> Text {
    match raw {
        e::ForumTopic::Topic(p) => Text::plain(&p.title),
        e::ForumTopic::Deleted(p) => Text::plain(format!("#{}", p.id)),
    }
}

fn media_id(message: &e::Message) -> Option<i64> {
    let e::Message::Message(m) = message else {
        return None;
    };
    match m.media.as_ref()? {
        e::MessageMedia::Photo(p) => match &p.photo {
            Some(e::Photo::Photo(p)) => Some(p.id),
            _ => None,
        },
        e::MessageMedia::Document(d) => match &d.document {
            Some(e::Document::Document(d)) => Some(d.id),
            _ => None,
        },
        _ => None,
    }
}

fn edited(m: &e::Message) -> Text {
    if let e::Message::Message(m) = m {
        telegram::entities::from_tl(&m.message, m.entities.as_deref().unwrap_or_default())
    } else {
        Text::plain("")
    }
}

impl Context {
    fn form(&self, raw: &t::Message, body: &mut Part) -> Option<Form> {
        let rich = |e::TextWithEntities::Entities(text): &e::TextWithEntities| {
            telegram::entities::from_tl(&text.text, &text.entities)
        };
        let (mut title, form) = match raw.media.as_ref()? {
            e::MessageMedia::Poll(media) => {
                let e::Poll::Poll(p) = &media.poll;
                let (_, poll) = telegram::channel_settings::received_poll(media, &raw.message);
                let options = p
                    .answers
                    .iter()
                    .filter_map(|answer| match answer {
                        e::PollAnswer::Answer(item) => Some(rich(&item.text)),
                        _ => None,
                    })
                    .collect();
                (
                    rich(&p.question),
                    Form::Poll {
                        poll,
                        options,
                        description: std::mem::replace(&mut body.text, Text::plain("")),
                    },
                )
            }
            e::MessageMedia::ToDo(media) => {
                let e::TodoList::List(list) = &media.todo;
                let completed: HashMap<_, _> = media
                    .completions
                    .iter()
                    .flatten()
                    .map(|e::TodoCompletion::Completion(c)| {
                        (c.id, self.person(peer_id(&c.completed_by)))
                    })
                    .collect();
                let tasks = list
                    .list
                    .iter()
                    .map(|e::TodoItem::Item(t)| (rich(&t.title), completed.get(&t.id).cloned()))
                    .collect();
                (
                    rich(&list.title),
                    Form::Checklist {
                        tasks,
                        shared: list.others_can_complete,
                    },
                )
            }
            _ => return None,
        };
        mark(&mut title, EntityKind::Bold);
        body.text = title;
        Some(form)
    }

    fn message(&self, m: e::Message, actor: Arc<Person>) -> Part {
        let mut body = Part::new(actor, edited(&m));
        body.topic = telegram::forum::message_topic(&m);
        // PrepareLogReply keeps normal replies and reconstructs topic-only
        // references. A top id alone does not imply an ordinary reply.
        body.reply = telegram::reply_to(&m)
            .filter(|r| r.message_id > 0)
            .or_else(|| {
                let header = match &m {
                    e::Message::Message(m) => m.reply_to.as_ref(),
                    e::Message::Service(m) => m.reply_to.as_ref(),
                    _ => None,
                };
                let e::MessageReplyHeader::Header(h) = header? else {
                    return None;
                };
                let top = h.reply_to_top_id.filter(|id| {
                    *id > 0
                        && h.forum_topic
                        && h.reply_to_peer_id.is_none()
                        && h.reply_to_msg_id.is_none()
                })?;
                Some(crate::model::ReplyTo {
                    message_id: top,
                    peer_id: None,
                    top_message_id: Some(top),
                    manual_quote: false,
                    quote_text: None,
                    quote_entities: vec![],
                })
            });
        match m {
            e::Message::Message(raw) => {
                body.author = self.person(peer_id(raw.from_id.as_ref().unwrap_or(&raw.peer_id)));
                body.message_id = (raw.id > 0).then_some(raw.id);
                // PrepareLogMessage retains the inline keyboard, but this
                // item is a snapshot, never a regular callback destination.
                if let Some(e::ReplyMarkup::ReplyInlineMarkup(markup)) = &raw.reply_markup
                    && !markup.rows.is_empty()
                {
                    body.keyboard =
                        telegram::bots::Keyboard::from_message(&raw, Some(body.author.id))
                            .map(Arc::new);
                }
                body.sent = Some(raw.date);
                body.protected = raw.noforwards;
                body.giveaway = raw
                    .media
                    .as_ref()
                    .and_then(telegram::giveaway::Giveaway::parse);
                body.form = self.form(&raw, &mut body).map(Box::new);
                if body.giveaway.is_none() && body.form.is_none() {
                    body.media = raw.media.and_then(Media::from_raw);
                }
                if body.text.text.is_empty()
                    && let Some(media) = &body.media
                    && crate::media::presentation::present(media)
                        .is_none_or(|p| p.ttl_seconds.is_some())
                {
                    body.text = Text::plain(telegram::dialog_attachment(media).0)
                }
            }
            e::Message::Service(m) => {
                body.text = Text::plain(telegram::service_text(&m));
                body.message_id = (m.id > 0).then_some(m.id);
                body.sent = Some(m.date);
            }
            e::Message::Empty(_) => {}
        }
        body
    }

    pub(super) fn convert_one(&self, row: t::ChannelAdminLogEvent) -> Option<Event> {
        use Action::*;
        let actor = self.person(row.user_id);
        let mut part = None;
        let mut deleted = false;
        let bc = self.broadcast;
        let service = |title: &str, fields: &[(&str, Text)]| {
            let mut args = Vec::with_capacity(fields.len() + 1);
            args.push(("from", actor.link(false)));
            args.extend_from_slice(fields);
            format(title, &args)
        };
        let plain = |title| service(title, &[]);
        let simple = |text| Part::new(actor.clone(), text);
        let notice = match row.action {
            ChangeTitle(a) => service(
                if bc {
                    tr(
                        "lng_admin_log_changed_title_channel",
                        "{from} изменил(а) название канала на «{title}»",
                    )
                } else {
                    tr(
                        "lng_action_changed_title",
                        "{from} изменил(а) название группы на «{title}»",
                    )
                },
                &[("title", Text::plain(a.new_value))],
            ),
            ChangeAbout(a) => {
                let label = match (bc, a.new_value.is_empty()) {
                    (true, false) => tr(
                        "lng_admin_log_changed_description_channel",
                        "{from} изменил(а) описание канала:",
                    ),
                    (true, true) => tr(
                        "lng_admin_log_removed_description_channel",
                        "{from} удалил(а) описание канала",
                    ),
                    (false, false) => tr(
                        "lng_admin_log_changed_description_group",
                        "{from} изменил(а) описание группы:",
                    ),
                    (false, true) => tr(
                        "lng_admin_log_removed_description_group",
                        "{from} удалил(а) описание группы",
                    ),
                };
                part = Some(simple(Text::plain(a.new_value)).previous(
                    tr("lng_admin_log_previous_description", "Предыдущее описание"),
                    Text::plain(a.prev_value),
                ));
                plain(label)
            }
            ChangeUsername(a) => {
                let label = match (bc, a.new_value.is_empty()) {
                    (true, false) => tr(
                        "lng_admin_log_changed_link_channel",
                        "{from} изменил(а) ссылку на канал:",
                    ),
                    (true, true) => tr(
                        "lng_admin_log_removed_link_channel",
                        "{from} удалил(а) ссылку на канал",
                    ),
                    (false, false) => tr(
                        "lng_admin_log_changed_link_group",
                        "{from} изменил(а) ссылку на группу:",
                    ),
                    (false, true) => tr(
                        "lng_admin_log_removed_link_group",
                        "{from} удалил(а) ссылку на группу",
                    ),
                };
                part = Some(simple(username(&a.new_value)).previous(
                    tr("lng_admin_log_previous_link", "Предыдущая ссылка"),
                    username(&a.prev_value),
                ));
                plain(label)
            }
            ChangeUsernames(a) => {
                let enabled = a.new_value.iter().find(|u| !a.prev_value.contains(u));
                let disabled = a.prev_value.iter().find(|u| !a.new_value.contains(u));
                if let Some(link) = enabled.or(disabled) {
                    service(
                        if enabled.is_some() {
                            tr(
                                "lng_admin_log_activated_link",
                                "{from} включил(а) имя @{link}",
                            )
                        } else {
                            tr(
                                "lng_admin_log_deactivated_link",
                                "{from} отключил(а) имя @{link}",
                            )
                        },
                        &[("link", text_link(link, format!("https://t.me/{link}")))],
                    )
                } else {
                    let links = |names: Vec<String>| {
                        let mut list = Text::plain("");
                        for name in names {
                            if !list.is_empty() {
                                list.text.push('\n');
                            }
                            let _ = list.append(&username(&name));
                        }
                        list
                    };
                    part = Some(simple(links(a.new_value)).previous(
                        tr("lng_admin_log_previous_links_order", "Предыдущий порядок"),
                        links(a.prev_value),
                    ));
                    plain(if bc {
                        tr(
                            "lng_admin_log_reordered_link_channel",
                            "{from} изменил(а) порядок ссылок канала:",
                        )
                    } else {
                        tr(
                            "lng_admin_log_reordered_link_group",
                            "{from} изменил(а) порядок ссылок группы:",
                        )
                    })
                }
            }
            ChangePhoto(a) => {
                let removed = matches!(a.new_photo, e::Photo::Empty(_));
                if !removed {
                    let mut p = simple(Text::plain(""));
                    p.media = Media::from_raw(
                        t::MessageMediaPhoto {
                            photo: Some(a.new_photo),
                            spoiler: false,
                            ttl_seconds: None,
                            live_photo: false,
                            video: None,
                        }
                        .into(),
                    );
                    part = Some(p);
                }
                plain(match (bc, removed) {
                    (true, true) => tr(
                        "lng_admin_log_removed_photo_channel",
                        "{from} удалил(а) фотографию канала",
                    ),
                    (true, false) => tr(
                        "lng_admin_log_changed_photo_channel",
                        "{from} изменил(а) фотографию канала",
                    ),
                    (false, true) => tr(
                        "lng_admin_log_removed_photo_group",
                        "{from} удалил(а) фотографию группы",
                    ),
                    (false, false) => tr(
                        "lng_admin_log_changed_photo_group",
                        "{from} изменил(а) фотографию группы",
                    ),
                })
            }
            UpdatePinned(a) => {
                if matches!(a.message, e::Message::Message(_)) {
                    part = Some(self.message(a.message, actor.clone()));
                    plain(tr(
                        "lng_admin_log_pinned_message",
                        "{from} закрепил(а) сообщение:",
                    ))
                } else {
                    plain(tr(
                        "lng_admin_log_unpinned_message",
                        "{from} открепил(а) сообщение",
                    ))
                }
            }
            DeleteMessage(a) => {
                deleted = true;
                part = Some(self.message(a.message, actor.clone()));
                plain(tr(
                    "lng_admin_log_deleted_message",
                    "{from} удалил(а) сообщение:",
                ))
            }
            SendMessage(a) => {
                part = Some(self.message(a.message, actor.clone()));
                plain(tr(
                    "lng_admin_log_sent_message",
                    "{from} отправил(а) сообщение:",
                ))
            }
            StopPoll(a) => {
                part = Some(self.message(a.message, actor.clone()));
                plain(tr(
                    "lng_admin_log_stopped_poll",
                    "{from} остановил(а) опрос:",
                ))
            }
            EditMessage(a) => {
                let previous = edited(&a.prev_message);
                let next = edited(&a.new_message);
                let id = media_id(&a.new_message);
                let changed = media_id(&a.prev_message) != id;
                let label = match (
                    id.is_some(),
                    changed,
                    next != previous,
                    next.text.is_empty(),
                ) {
                    (true, true, true, true) => tr(
                        "lng_admin_log_edited_media_and_removed_caption",
                        "{from} изменил(а) медиа и удалил(а) подпись:",
                    ),
                    (true, true, true, _) => tr(
                        "lng_admin_log_edited_media_and_caption",
                        "{from} изменил(а) медиа и подпись:",
                    ),
                    (true, true, _, _) => {
                        tr("lng_admin_log_edited_media", "{from} изменил(а) медиа:")
                    }
                    (true, false, true, true) => {
                        tr("lng_admin_log_removed_caption", "{from} удалил(а) подпись")
                    }
                    (true, false, true, _) => {
                        tr("lng_admin_log_edited_caption", "{from} изменил(а) подпись:")
                    }
                    _ => tr(
                        "lng_admin_log_edited_message",
                        "{from} изменил(а) сообщение:",
                    ),
                };
                let title = if id.is_some() {
                    tr("lng_admin_log_previous_caption", "Изначальная подпись")
                } else {
                    tr("lng_admin_log_previous_message", "Изначальное сообщение")
                };
                let old = if previous.text.is_empty() {
                    Text::plain(tr("lng_admin_log_empty_text", "Пусто"))
                } else {
                    previous
                };
                part = Some(
                    self.message(a.new_message, actor.clone())
                        .previous(title, old),
                );
                plain(label)
            }
            ParticipantJoin => plain(if bc {
                tr(
                    "lng_admin_log_participant_joined_channel",
                    "{from} теперь подписан(а) на канал",
                )
            } else {
                tr(
                    "lng_admin_log_participant_joined",
                    "{from} вступил(а) в группу",
                )
            }),
            ParticipantLeave => plain(if bc {
                tr(
                    "lng_admin_log_participant_left_channel",
                    "{from} отписался(-ась) от канала",
                )
            } else {
                tr("lng_admin_log_participant_left", "{from} покинул(а) группу")
            }),
            ParticipantInvite(a) => {
                part = Some(simple(self.member_change(None, &a.participant)));
                Text::plain("")
            }
            ParticipantToggleBan(a) => {
                part = Some(simple(
                    self.member_change(Some(&a.prev_participant), &a.new_participant),
                ));
                Text::plain("")
            }
            ParticipantToggleAdmin(a) => {
                if matches!(a.prev_participant, e::ChannelParticipant::Creator(_))
                    && matches!(a.new_participant, e::ChannelParticipant::Admin(_))
                {
                    return None;
                }
                part = Some(simple(
                    self.member_change(Some(&a.prev_participant), &a.new_participant),
                ));
                Text::plain("")
            }
            DefaultBannedRights(a) => {
                part = Some(simple(permissions::defaults(
                    &a.prev_banned_rights,
                    &a.new_banned_rights,
                )));
                Text::plain("")
            }
            ExportedInviteEdit(a) => {
                part = Some(simple(invite_change(&a.prev_invite, &a.new_invite)));
                Text::plain("")
            }
            ExportedInviteRevoke(a) => service(
                tr(
                    "lng_admin_log_revoke_invite_link",
                    "{from} отозвал(а) ссылку {link}",
                ),
                &[("link", invite(&a.invite))],
            ),
            ExportedInviteDelete(a) => service(
                tr(
                    "lng_admin_log_delete_invite_link",
                    "{from} удалил(а) ссылку {link}",
                ),
                &[("link", invite(&a.invite))],
            ),
            ParticipantJoinByInvite(a) => {
                let title = match (bc, a.via_chatlist) {
                    (true, true) => tr(
                        "lng_admin_log_participant_joined_by_filter_link_channel",
                        "{from} подписался(-ась) по ссылке на папку {link}",
                    ),
                    (true, false) => tr(
                        "lng_admin_log_participant_joined_by_link_channel",
                        "{from} подписался(-ась) на канал по ссылке {link}",
                    ),
                    (false, true) => tr(
                        "lng_admin_log_participant_joined_by_filter_link",
                        "{from} вступил(а) по ссылке на папку {link}",
                    ),
                    (false, false) => tr(
                        "lng_admin_log_participant_joined_by_link",
                        "{from} вступил(а) в группу по ссылке {link}",
                    ),
                };
                service(title, &[("link", invite(&a.invite))])
            }
            ParticipantJoinByRequest(a) => {
                let link = invite(&a.invite);
                let title = match (bc, link.is_empty()) {
                    (true, true) => tr(
                        "lng_admin_log_participant_approved_by_request_channel",
                        "{from} подписался(-ась) на канал после одобрения заявки администратором {user}",
                    ),
                    (true, false) => tr(
                        "lng_admin_log_participant_approved_by_link_channel",
                        "{from} подписался(-ась) по ссылке {link} с одобрения {user}",
                    ),
                    (false, true) => tr(
                        "lng_admin_log_participant_approved_by_request",
                        "{from} вступил(а) в группу с одобрения {user}",
                    ),
                    (false, false) => tr(
                        "lng_admin_log_participant_approved_by_link",
                        "{from} вступил(а) по ссылке {link} с одобрения {user}",
                    ),
                };
                service(
                    title,
                    &[
                        ("link", link),
                        ("user", self.person(a.approved_by).link(false)),
                    ],
                )
            }

            ParticipantSubExtend(a) => {
                let (id, date) = match a.new_participant {
                    e::ChannelParticipant::Participant(p) => {
                        (p.user_id, p.subscription_until_date?)
                    }
                    e::ChannelParticipant::ParticipantSelf(p) => {
                        (p.user_id, p.subscription_until_date?)
                    }
                    _ => return None,
                };
                service(
                    tr(
                        "lng_admin_log_subscription_extend",
                        "{name} продлил(а) подписку до {date}",
                    ),
                    &[
                        ("name", self.person(id).link(false)),
                        ("date", Text::plain(when(date))),
                    ],
                )
            }
            ParticipantEditRank(a) => {
                let title = match (
                    a.user_id == row.user_id,
                    a.prev_rank.is_empty(),
                    a.new_rank.is_empty(),
                ) {
                    (true, _, true) => tr(
                        "lng_admin_log_removed_own_rank",
                        "{from} удалил(а) свой тег «{previous}»",
                    ),
                    (true, true, _) => tr(
                        "lng_admin_log_set_own_rank",
                        "{from} установил(а) себе тег «{tag}»",
                    ),
                    (true, false, _) => tr(
                        "lng_admin_log_changed_own_rank_from",
                        "{from} изменил(а) свой тег «{previous}» на «{tag}»",
                    ),
                    (false, _, true) => tr(
                        "lng_admin_log_removed_rank",
                        "{from} удалил(а) тег «{previous}» у {user}",
                    ),
                    (false, true, _) => tr(
                        "lng_admin_log_set_rank",
                        "{from} установил(а) тег «{tag}» для {user}",
                    ),
                    (false, false, _) => tr(
                        "lng_admin_log_changed_rank_from",
                        "{from} изменил(а) тег {user} с «{previous}» на «{tag}»",
                    ),
                };
                service(
                    title,
                    &[
                        ("user", self.person(a.user_id).link(false)),
                        ("tag", Text::plain(a.new_rank)),
                        ("previous", Text::plain(a.prev_rank)),
                    ],
                )
            }
            ToggleInvites(a) => plain(if a.new_value {
                tr(
                    "lng_admin_log_invites_enabled",
                    "{from} разрешил(а) приглашать участников",
                )
            } else {
                tr(
                    "lng_admin_log_invites_disabled",
                    "{from} запретил(а) приглашать участников",
                )
            }),
            ToggleSignatures(a) => plain(if a.new_value {
                tr(
                    "lng_admin_log_signatures_enabled",
                    "{from} включил(а) подписи",
                )
            } else {
                tr(
                    "lng_admin_log_signatures_disabled",
                    "{from} отключил(а) подписи",
                )
            }),
            ToggleSignatureProfiles(a) => plain(if a.new_value {
                tr(
                    "lng_admin_log_signature_profiles_enabled",
                    "{from} включил(а) показ профилей авторов",
                )
            } else {
                tr(
                    "lng_admin_log_signature_profiles_disabled",
                    "{from} отключил(а) показ профилей авторов",
                )
            }),
            ToggleAntiSpam(a) => plain(if a.new_value {
                tr(
                    "lng_admin_log_antispam_enabled",
                    "{from} включил(а) усиленную защиту от спама",
                )
            } else {
                tr(
                    "lng_admin_log_antispam_disabled",
                    "{from} отключил(а) усиленную защиту от спама",
                )
            }),
            ToggleAutotranslation(a) => plain(if a.new_value {
                tr(
                    "lng_admin_log_autotranslate_enabled",
                    "{from} включил(а) автоматический перевод",
                )
            } else {
                tr(
                    "lng_admin_log_autotranslate_disabled",
                    "{from} отключил(а) автоматический перевод",
                )
            }),
            ToggleNoForwards(a) => plain(if a.new_value {
                tr(
                    "lng_admin_log_forwards_disabled",
                    "{from} запретил(а) сохранение контента",
                )
            } else {
                tr(
                    "lng_admin_log_forwards_enabled",
                    "{from} разрешил(а) сохранение контента",
                )
            }),
            TogglePreHistoryHidden(a) => plain(if a.new_value {
                tr(
                    "lng_admin_log_history_made_hidden",
                    "{from} скрыл(а) историю для новых участников",
                )
            } else {
                tr(
                    "lng_admin_log_history_made_visible",
                    "{from} открыл(а) историю для новых участников",
                )
            }),
            ChangeLinkedChat(a) => {
                if let Some(chat) =
                    telegram::giveaway::channel_id(a.new_value).and_then(|id| self.people.get(&id))
                {
                    service(
                        if bc {
                            tr(
                                "lng_admin_log_changed_linked_chat",
                                "{from} изменил(а) группу для обсуждений на «{chat}»",
                            )
                        } else {
                            tr(
                                "lng_admin_log_changed_linked_channel",
                                "{from} изменил(а) привязанный канал на «{chat}»",
                            )
                        },
                        &[("chat", chat.link(false))],
                    )
                } else {
                    plain(if bc {
                        tr(
                            "lng_admin_log_removed_linked_chat",
                            "{from} отвязал(а) группу для обсуждений",
                        )
                    } else {
                        tr(
                            "lng_admin_log_removed_linked_channel",
                            "{from} отвязал(а) канал",
                        )
                    })
                }
            }
            ChangeLocation(a) => match a.new_value {
                e::ChannelLocation::Location(place) => service(
                    tr(
                        "lng_admin_log_changed_location_chat",
                        "{from} изменил(а) адрес группы на {address}",
                    ),
                    &[("address", Text::plain(place.address))],
                ),
                e::ChannelLocation::Empty => plain(tr(
                    "lng_admin_log_removed_location_chat",
                    "{from} удалил(а) адрес группы",
                )),
            },
            ToggleSlowMode(a) => {
                if a.new_value == 0 {
                    plain(tr(
                        "lng_admin_log_removed_slow_mode",
                        "{from} отключил(а) медленный режим",
                    ))
                } else {
                    service(
                        tr(
                            "lng_admin_log_changed_slow_mode",
                            "{from} установил(а) интервал медленного режима на {duration}",
                        ),
                        &[("duration", Text::plain(period(a.new_value)))],
                    )
                }
            }
            ChangeHistoryTtl(a) => {
                let title = if a.new_value == 0 {
                    tr(
                        "lng_admin_log_messages_ttl_removed",
                        "{from} отключил(а) автоудаление через {duration}",
                    )
                } else if a.prev_value == 0 {
                    tr(
                        "lng_admin_log_messages_ttl_set",
                        "{from} включил(а) автоудаление через {duration}",
                    )
                } else {
                    tr(
                        "lng_admin_log_messages_ttl_changed",
                        "{from} изменил(а) срок автоудаления с {previous} на {duration}",
                    )
                };
                service(
                    title,
                    &[
                        ("previous", Text::plain(period(a.prev_value))),
                        (
                            "duration",
                            Text::plain(period(if a.new_value == 0 {
                                a.prev_value
                            } else {
                                a.new_value
                            })),
                        ),
                    ],
                )
            }
            StartGroupCall(_) => plain(if bc {
                tr(
                    "lng_admin_log_started_group_call_channel",
                    "{from} начал(а) трансляцию",
                )
            } else {
                tr(
                    "lng_admin_log_started_group_call",
                    "{from} начал(а) видеочат",
                )
            }),
            DiscardGroupCall(_) => plain(if bc {
                tr(
                    "lng_admin_log_discarded_group_call_channel",
                    "{from} завершил(а) трансляцию",
                )
            } else {
                tr(
                    "lng_admin_log_discarded_group_call",
                    "{from} завершил(а) видеочат",
                )
            }),
            ToggleGroupCallSetting(a) => plain(match (bc, a.join_muted) {
                (true, true) => tr(
                    "lng_admin_log_disallowed_unmute_self_channel",
                    "{from} отключил(а) микрофоны новых участников трансляции",
                ),
                (true, false) => tr(
                    "lng_admin_log_allowed_unmute_self_channel",
                    "{from} разрешил(а) новым участникам трансляции говорить",
                ),
                (false, true) => tr(
                    "lng_admin_log_disallowed_unmute_self",
                    "{from} отключил(а) микрофоны новых участников видеочата",
                ),
                (false, false) => tr(
                    "lng_admin_log_allowed_unmute_self",
                    "{from} разрешил(а) новым участникам видеочата говорить",
                ),
            }),
            ParticipantMute(a) => {
                let e::GroupCallParticipant::Participant(p) = a.participant;
                service(
                    if bc {
                        tr(
                            "lng_admin_log_muted_participant_channel",
                            "{from} отключил(а) микрофон {user} в трансляции",
                        )
                    } else {
                        tr(
                            "lng_admin_log_muted_participant",
                            "{from} отключил(а) микрофон {user} в видеочате",
                        )
                    },
                    &[("user", self.person(peer_id(&p.peer)).link(false))],
                )
            }
            ParticipantUnmute(a) => {
                let e::GroupCallParticipant::Participant(p) = a.participant;
                service(
                    if bc {
                        tr(
                            "lng_admin_log_unmuted_participant_channel",
                            "{from} включил(а) микрофон {user} в трансляции",
                        )
                    } else {
                        tr(
                            "lng_admin_log_unmuted_participant",
                            "{from} включил(а) микрофон {user} в видеочате",
                        )
                    },
                    &[("user", self.person(peer_id(&p.peer)).link(false))],
                )
            }
            ParticipantVolume(a) => {
                let e::GroupCallParticipant::Participant(p) = a.participant;
                service(
                    if bc {
                        tr(
                            "lng_admin_log_participant_volume_channel",
                            "{from} изменил(а) громкость {user} в трансляции на {percent}",
                        )
                    } else {
                        tr(
                            "lng_admin_log_participant_volume",
                            "{from} изменил(а) громкость {user} в видеочате на {percent}",
                        )
                    },
                    &[
                        ("user", self.person(peer_id(&p.peer)).link(false)),
                        (
                            "percent",
                            Text::plain(format!("{}%", p.volume.unwrap_or(10000) / 100)),
                        ),
                    ],
                )
            }
            ToggleForum(a) => plain(if a.new_value {
                tr("lng_admin_log_topics_enabled", "{from} включил(а) темы")
            } else {
                tr("lng_admin_log_topics_disabled", "{from} отключил(а) темы")
            }),
            CreateTopic(a) => service(
                tr(
                    "lng_admin_log_topics_created",
                    "{from} создал(а) тему {topic}",
                ),
                &[("topic", topic(&a.topic))],
            ),
            DeleteTopic(a) => service(
                tr(
                    "lng_admin_log_topics_deleted",
                    "{from} удалил(а) тему {topic}",
                ),
                &[("topic", topic(&a.topic))],
            ),
            PinTopic(a) => {
                if let Some(t) = a.new_topic {
                    service(
                        tr(
                            "lng_admin_log_topics_pinned",
                            "{from} закрепил(а) тему {topic}",
                        ),
                        &[("topic", topic(&t))],
                    )
                } else {
                    service(
                        tr(
                            "lng_admin_log_topics_unpinned",
                            "{from} открепил(а) тему {topic}",
                        ),
                        &[("topic", topic(&a.prev_topic?))],
                    )
                }
            }
            EditTopic(a) => {
                let key = match (&a.prev_topic, &a.new_topic) {
                    (e::ForumTopic::Topic(o), e::ForumTopic::Topic(n)) if o.hidden != n.hidden => {
                        if n.hidden {
                            tr(
                                "lng_admin_log_topics_hidden",
                                "{from} скрыл(а) тему {topic}",
                            )
                        } else {
                            tr(
                                "lng_admin_log_topics_unhidden",
                                "{from} вернул(а) тему {topic}",
                            )
                        }
                    }
                    (e::ForumTopic::Topic(o), e::ForumTopic::Topic(n)) if o.closed != n.closed => {
                        if n.closed {
                            tr(
                                "lng_admin_log_topics_closed",
                                "{from} закрыл(а) тему {topic}",
                            )
                        } else {
                            tr(
                                "lng_admin_log_topics_reopened",
                                "{from} открыл(а) тему {topic}",
                            )
                        }
                    }
                    _ => tr(
                        "lng_admin_log_topics_changed",
                        "{from} переименовал(а) тему {topic} в {new_topic}",
                    ),
                };
                service(
                    key,
                    &[
                        ("topic", topic(&a.prev_topic)),
                        ("new_topic", topic(&a.new_topic)),
                    ],
                )
            }
            ChangeAvailableReactions(a) => match a.new_value {
                e::ChatReactions::None => plain(tr(
                    "lng_admin_log_reactions_disabled",
                    "{from} отключил(а) реакции",
                )),
                e::ChatReactions::All(r) => plain(if r.allow_custom {
                    tr(
                        "lng_admin_log_reactions_allowed_all",
                        "{from} разрешил(а) все реакции",
                    )
                } else {
                    tr(
                        "lng_admin_log_reactions_allowed_official",
                        "{from} разрешил(а) все стандартные реакции",
                    )
                }),
                e::ChatReactions::Some(r) => {
                    let mut list = Text::plain("");
                    for reaction in r.reactions {
                        let item = match reaction {
                            e::Reaction::Empty => continue,
                            e::Reaction::Emoji(i) => Text::plain(i.emoticon),
                            e::Reaction::Paid => Text::plain("⭐"),
                            e::Reaction::CustomEmoji(i) => custom_emoji(i.document_id),
                        };
                        let _ = list.append(&item);
                    }
                    service(
                        tr(
                            "lng_admin_log_reactions_updated",
                            "{from} изменил(а) список разрешённых реакций: {emoji}",
                        ),
                        &[("emoji", list)],
                    )
                }
            },
            ChangeStickerSet(a) => {
                if matches!(a.new_stickerset, e::InputStickerSet::Empty) {
                    plain(tr(
                        "lng_admin_log_removed_stickers_group",
                        "{from} удалил(а) набор стикеров группы",
                    ))
                } else {
                    service(
                        tr(
                            "lng_admin_log_changed_stickers_group",
                            "{from} изменил(а) {sticker_set} группы",
                        ),
                        &[("sticker_set", pack(&a.new_stickerset, false))],
                    )
                }
            }
            ChangeEmojiStickerSet(a) => {
                if matches!(a.new_stickerset, e::InputStickerSet::Empty) {
                    plain(tr(
                        "lng_admin_log_removed_emoji_group",
                        "{from} удалил(а) набор эмодзи группы",
                    ))
                } else {
                    service(
                        tr(
                            "lng_admin_log_changed_emoji_group",
                            "{from} изменил(а) {sticker_set} группы",
                        ),
                        &[("sticker_set", pack(&a.new_stickerset, true))],
                    )
                }
            }
            ChangeWallpaper(_) => plain(tr(
                "lng_admin_log_change_wallpaper",
                "{from} изменил(а) обои канала",
            )),
            ChangeEmojiStatus(a) => {
                let (old, _) = status(&a.prev_value);
                let (new, until) = status(&a.new_value);
                let label = match (old, new, until) {
                    (_, None, _) => tr(
                        "lng_admin_log_removed_status",
                        "{from} удалил(а) эмодзи-статус {emoji}",
                    ),
                    (None, _, None) => tr(
                        "lng_admin_log_set_status",
                        "{from} установил(а) эмодзи-статус {emoji}",
                    ),
                    (None, _, Some(_)) => tr(
                        "lng_admin_log_set_status_until",
                        "{from} установил(а) эмодзи-статус {emoji} до {date}",
                    ),
                    (_, _, None) => tr(
                        "lng_admin_log_change_status",
                        "{from} изменил(а) эмодзи-статус с {previous} на {emoji}",
                    ),
                    _ => tr(
                        "lng_admin_log_change_status_until",
                        "{from} изменил(а) эмодзи-статус с {previous} на {emoji} до {date}",
                    ),
                };
                service(
                    label,
                    &[
                        ("emoji", custom_emoji(new.or(old)?)),
                        ("previous", old.map(custom_emoji).unwrap_or_default()),
                        ("date", Text::plain(until.map(when).unwrap_or_default())),
                    ],
                )
            }
            ChangePeerColor(a) => color_change(
                self.default_color,
                &actor,
                a.prev_value,
                a.new_value,
                false,
                bc,
            ),
            ChangeProfilePeerColor(a) => color_change(
                self.default_color,
                &actor,
                a.prev_value,
                a.new_value,
                true,
                bc,
            ),
        };
        Some(Event {
            id: row.id,
            date: row.date,
            actor,
            notice,
            part,
            deleted,
        })
    }
}

fn pack(set: &e::InputStickerSet, emoji: bool) -> Text {
    let (name, path) = if emoji {
        (
            tr("lng_admin_log_changed_emoji_set", "набор эмодзи"),
            "addemoji",
        )
    } else {
        (
            tr("lng_admin_log_changed_stickers_set", "набор стикеров"),
            "addstickers",
        )
    };
    match set {
        e::InputStickerSet::ShortName(p) => {
            text_link(name, format!("https://t.me/{path}/{}", p.short_name))
        }
        _ => Text::plain(name),
    }
}
fn status(s: &e::EmojiStatus) -> (Option<i64>, Option<i32>) {
    match s {
        e::EmojiStatus::Status(v) => (Some(v.document_id), v.until),
        e::EmojiStatus::Collectible(v) => (Some(v.document_id), v.until),
        _ => (None, None),
    }
}

fn color_change(
    default: i32,
    actor: &Person,
    previous: e::PeerColor,
    new: e::PeerColor,
    profile: bool,
    bc: bool,
) -> Text {
    let extract = |item| match item {
        e::PeerColor::Color(c) => (c.color, c.background_emoji_id),
        e::PeerColor::Collectible(c) => (None, Some(c.background_emoji_id)),
        e::PeerColor::InputPeerColorCollectible(_) => (None, None),
    };
    let ((a, old), (b, next)) = (extract(previous), extract(new));
    let mut result = Text::default();
    if a != b {
        let label = if !profile {
            tr(
                "lng_admin_log_change_color",
                "{from} изменил(а) цвет канала с {previous} на {color}",
            )
        } else if bc {
            tr(
                "lng_admin_log_change_profile_color",
                "{from} изменил(а) цвет профиля канала с {previous} на {color}",
            )
        } else {
            tr(
                "lng_admin_log_change_profile_color_group",
                "{from} изменил(а) цвет профиля группы с {previous} на {color}",
            )
        };
        let number = |idx: Option<i32>| {
            Text::plain(format!("#{}", idx.unwrap_or(default).saturating_add(1)))
        };
        result = format(
            label,
            &[
                ("from", actor.link(false)),
                ("previous", number(a)),
                ("color", number(b)),
            ],
        );
    }
    if old != next
        && let Some(id) = next.or(old)
    {
        let op = if old.is_none() {
            "set"
        } else if next.is_none() {
            "removed"
        } else {
            "change"
        };
        let prefix = if profile { "profile_" } else { "" };
        let suffix = if profile && !bc { "_group" } else { "" };
        let key = format!("lng_admin_log_{op}_{prefix}background_emoji{suffix}");
        let label = tr(
            &key,
            if old.is_none() {
                "{from} установил(а) фоновый эмодзи {emoji}"
            } else if next.is_none() {
                "{from} удалил(а) фоновый эмодзи {emoji}"
            } else {
                "{from} изменил(а) фоновый эмодзи с {previous} на {emoji}"
            },
        );
        if !result.is_empty() {
            result.text.push('\n');
        }
        let _ = result.append(&format(
            label,
            &[
                ("from", actor.link(false)),
                ("previous", old.map(custom_emoji).unwrap_or_default()),
                ("emoji", custom_emoji(id)),
            ],
        ));
    }
    result
}

use super::*;
use e::ChannelParticipant as Member;

fn identity(member: &Member) -> i64 {
    match member {
        Member::Admin(p) => p.user_id,
        Member::Creator(p) => p.user_id,
        Member::Participant(p) => p.user_id,
        Member::ParticipantSelf(p) => p.user_id,
        Member::Banned(p) => telegram::peer_id(&p.peer),
        Member::Left(p) => telegram::peer_id(&p.peer),
    }
}
fn admin(member: &Member) -> Option<&t::ChatAdminRights> {
    let e::ChatAdminRights::Rights(r) = match member {
        Member::Admin(p) => &p.admin_rights,
        Member::Creator(p) => &p.admin_rights,
        _ => return None,
    };
    Some(r)
}
fn banned(member: &Member) -> Option<&t::ChatBannedRights> {
    if let Member::Banned(p) = member {
        let e::ChatBannedRights::Rights(r) = &p.banned_rights;
        Some(r)
    } else {
        None
    }
}

fn append_changes(text: &mut Text, changes: &[(bool, bool, &str)]) {
    if changes.iter().any(|(was, now, _)| was != now) {
        text.text.push('\n');
        for (wanted, sign) in [(true, '+'), (false, '−')] {
            for &(was, now, label) in changes {
                if now == wanted && was != now {
                    text.text.push('\n');
                    text.text.push(sign);
                    text.text.push_str(label);
                }
            }
        }
    }
}

fn admin_changes(
    text: &mut Text,
    old: Option<&t::ChatAdminRights>,
    new: Option<&t::ChatAdminRights>,
    broadcast: bool,
) {
    macro_rules! diff {
        ($field:ident,$label:expr) => {
            (
                old.is_some_and(|v| v.$field),
                new.is_some_and(|v| v.$field),
                $label,
            )
        };
    }
    append_changes(
        text,
        &[
            diff!(
                change_info,
                tr("lng_admin_log_admin_change_info", "Изменение информации")
            ),
            diff!(
                post_messages,
                tr("lng_admin_log_admin_post_messages", "Публикация сообщений")
            ),
            diff!(
                edit_messages,
                tr("lng_admin_log_admin_edit_messages", "Изменение сообщений")
            ),
            diff!(
                delete_messages,
                tr("lng_admin_log_admin_delete_messages", "Удаление сообщений")
            ),
            diff!(
                ban_users,
                tr("lng_admin_log_admin_ban_users", "Блокировка участников")
            ),
            diff!(
                invite_users,
                tr("lng_admin_log_admin_invite_users", "Добавление участников")
            ),
            diff!(
                pin_messages,
                tr("lng_admin_log_admin_pin_messages", "Закрепление сообщений")
            ),
            diff!(
                add_admins,
                tr(
                    "lng_admin_log_admin_add_admins",
                    "Назначение администраторов"
                )
            ),
            diff!(
                anonymous,
                tr("lng_admin_log_admin_remain_anonymous", "Анонимность")
            ),
            diff!(
                manage_call,
                if broadcast {
                    tr(
                        "lng_admin_log_admin_manage_calls_channel",
                        "Управление трансляциями",
                    )
                } else {
                    tr("lng_admin_log_admin_manage_calls", "Управление видеочатами")
                }
            ),
            diff!(
                manage_topics,
                tr("lng_admin_log_admin_manage_topics", "Управление темами")
            ),
            diff!(
                post_stories,
                tr("lng_admin_log_admin_post_stories", "Публикация историй")
            ),
            diff!(
                edit_stories,
                tr(
                    "lng_admin_log_admin_edit_stories",
                    "Изменение чужих историй"
                )
            ),
            diff!(
                delete_stories,
                tr("lng_admin_log_admin_delete_stories", "Удаление историй")
            ),
            diff!(
                manage_direct_messages,
                tr(
                    "lng_admin_log_admin_manage_direct",
                    "Управление сообщениями каналу"
                )
            ),
            diff!(
                manage_ranks,
                tr(
                    "lng_admin_log_admin_manage_ranks",
                    "Изменение тегов участников"
                )
            ),
            diff!(
                manage_welcome_messages,
                tr(
                    "lng_admin_log_admin_manage_welcome_messages",
                    "Управление приветственными сообщениями"
                )
            ),
        ],
    );
}

fn restrictions(
    text: &mut Text,
    old: Option<&t::ChatBannedRights>,
    new: Option<&t::ChatBannedRights>,
    specific: bool,
) {
    // A set restriction bit removes a permission, so the sign is reversed.
    macro_rules! diff {
        ($field:ident,$label:expr) => {
            (
                !old.is_some_and(|v| v.$field),
                !new.is_some_and(|v| v.$field),
                $label,
            )
        };
    }
    let stickers =
        |r: &t::ChatBannedRights| r.send_stickers || r.send_gifs || r.send_inline || r.send_games;
    append_changes(
        text,
        &[
            diff!(
                view_messages,
                tr("lng_admin_log_banned_view_messages", "Чтение сообщений")
            ),
            (
                !old.is_some_and(|v| v.send_plain || v.send_messages),
                !new.is_some_and(|v| v.send_plain || v.send_messages),
                tr("lng_admin_log_banned_send_messages", "Отправка сообщений"),
            ),
            (
                !old.is_some_and(stickers),
                !new.is_some_and(stickers),
                tr(
                    "lng_admin_log_banned_send_stickers",
                    "Отправка стикеров и GIF",
                ),
            ),
            diff!(
                embed_links,
                tr("lng_admin_log_banned_embed_links", "Предпросмотр ссылок")
            ),
            diff!(
                send_polls,
                tr("lng_admin_log_banned_send_polls", "Отправка опросов")
            ),
            diff!(
                change_info,
                tr("lng_admin_log_admin_change_info", "Изменение информации")
            ),
            diff!(
                invite_users,
                tr("lng_admin_log_admin_invite_users", "Добавление участников")
            ),
            diff!(
                pin_messages,
                tr("lng_admin_log_admin_pin_messages", "Закрепление сообщений")
            ),
            diff!(
                manage_topics,
                tr("lng_admin_log_admin_create_topics", "Создание тем")
            ),
            diff!(
                send_photos,
                tr("lng_admin_log_banned_send_photos", "Отправка фотографий")
            ),
            diff!(
                send_videos,
                tr("lng_admin_log_banned_send_videos", "Отправка видео")
            ),
            diff!(
                send_roundvideos,
                tr(
                    "lng_admin_log_banned_send_video_messages",
                    "Отправка видеосообщений"
                )
            ),
            diff!(
                send_audios,
                tr("lng_admin_log_banned_send_music", "Отправка музыки")
            ),
            diff!(
                send_voices,
                tr(
                    "lng_admin_log_banned_send_voice_messages",
                    "Отправка голосовых сообщений"
                )
            ),
            diff!(
                send_docs,
                tr("lng_admin_log_banned_send_files", "Отправка файлов")
            ),
            diff!(
                edit_rank,
                if specific {
                    tr(
                        "lng_admin_log_banned_edit_rank_single",
                        "Изменение своего тега",
                    )
                } else {
                    tr("lng_admin_log_banned_edit_rank", "Изменение своих тегов")
                }
            ),
            diff!(
                send_reactions,
                tr("lng_admin_log_banned_send_reactions", "Отправка реакций")
            ),
        ],
    );
}

pub(super) fn defaults(old: &e::ChatBannedRights, new: &e::ChatBannedRights) -> Text {
    let (e::ChatBannedRights::Rights(a), e::ChatBannedRights::Rights(b)) = (old, new);
    let mut text = Text::plain(tr(
        "lng_admin_log_changed_default_permissions",
        "изменил(а) разрешения по умолчанию",
    ));
    restrictions(&mut text, Some(a), Some(b), false);
    mark(&mut text, EntityKind::Italic);
    text
}

impl Context {
    pub(super) fn member_change(&self, old: Option<&Member>, new: &Member) -> Text {
        let user = self.person(identity(new));
        let link = user.link(true);
        let basic = |template| format(template, &[("user", link.clone())]);
        let prev_admin = old.and_then(admin);
        let prev_ban = old.and_then(banned);
        let mut text = if matches!(new, Member::Creator(_)) && !user.is_self {
            basic(tr(
                "lng_admin_log_transferred",
                "передал(а) права владельца {user}",
            ))
        } else if admin(new).is_some() || (prev_admin.is_some() && banned(new).is_none()) {
            let mut text = basic(tr(
                "lng_admin_log_promoted",
                "изменил(а) права администратора {user}",
            ));
            admin_changes(&mut text, prev_admin, admin(new), self.broadcast);
            text
        } else if banned(new).is_some() || prev_ban.is_some() {
            let next = banned(new);
            let expiry = next.map_or(0, |r| r.until_date);
            let infinite = expiry == 0 || expiry == i32::MAX;
            let until = if infinite {
                tr("lng_admin_log_restricted_forever", "навсегда").to_owned()
            } else {
                tr("lng_admin_log_restricted_until", "до {date}").replace("{date}", &when(expiry))
            };
            let timed = |template| {
                format(
                    template,
                    &[
                        ("user", link.clone()),
                        ("until", Text::plain(until.clone())),
                    ],
                )
            };
            if next.is_some_and(|r| r.view_messages) {
                if infinite {
                    basic(tr("lng_admin_log_banned", "заблокировал(а) {user}"))
                } else {
                    timed(tr(
                        "lng_admin_log_banned_until",
                        "заблокировал(а) {user} {until}",
                    ))
                }
            } else if next.is_none()
                && user.id < 0
                && prev_ban.is_some_and(|prev| prev.view_messages)
            {
                basic(tr("lng_admin_log_unbanned", "разблокировал(а) {user}"))
            } else {
                let mut text = timed(tr(
                    "lng_admin_log_restricted",
                    "изменил(а) ограничения для {user} {until}",
                ));
                restrictions(&mut text, prev_ban, next, true);
                text
            }
        } else {
            basic(tr("lng_admin_log_invited", "пригласил(а) {user}"))
        };
        mark(&mut text, EntityKind::Italic);
        text
    }
}

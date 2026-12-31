//! FastShareLink sends the URL plus an optional formatted comment as one
//! message per destination. Unlike typing in a chat, it preserves drafts.
use super::*;

#[derive(Clone, Debug)]
pub(crate) enum Thread {
    Chat,
    Topic(i32),
    Inbox(tl::enums::InputPeer),
}

#[derive(Clone, Debug)]
pub(crate) struct Target {
    pub chat: i64,
    pub thread: Thread,
    pub silent: bool,
}

/// Only content explicitly chosen in a profile can enter the recipient picker.
/// A contact carries neither its private note nor a vCard with other fields.
#[derive(Clone)]
pub(crate) enum Attachment {
    Contact(tl::types::InputMediaContact),
    Music(tl::types::InputDocument),
    Story(tl::types::InputMediaStory),
}
impl Attachment {
    fn media(&self) -> Option<tl::enums::InputMedia> {
        use tl::types as t;
        match self {
            Self::Contact(c)
                if !c.phone_number.trim().is_empty()
                    && c.vcard.is_empty()
                    && (!c.first_name.trim().is_empty() || !c.last_name.trim().is_empty()) =>
            {
                Some(c.clone().into())
            }
            Self::Story(story)
                if story.id > 0 && !matches!(story.peer, tl::enums::InputPeer::Empty) =>
            {
                Some(story.clone().into())
            }
            Self::Music(doc) if doc.id != 0 && !doc.file_reference.is_empty() => Some(
                t::InputMediaDocument {
                    id: doc.clone().into(),
                    spoiler: false,
                    video_cover: None,
                    video_timestamp: None,
                    ttl_seconds: None,
                    query: None,
                }
                .into(),
            ),
            _ => None,
        }
    }
}

pub(crate) struct Share {
    pub author: Option<crate::telegram::channel_tools::send_as::Author>,
    pub account: i64,
    pub generation: u64,
    pub token: u64,
    pub targets: Vec<Target>,
    pub text: TextWithEntities,
    pub attachment: Option<Attachment>,
    pub schedule: Option<i32>,
    pub repeat: Option<i32>,
}

pub(crate) fn content(url: &str, comment: &TextWithEntities) -> Result<TextWithEntities, String> {
    let mut text = TextWithEntities::plain(url);
    if url.is_empty() || url.contains(['\n', '\r']) {
        return Err("Недействительная ссылка.".into());
    }
    if !comment.text.is_empty() {
        text.text.push('\n');
        text.append(comment)
            .map_err(|_| "Не удалось отформатировать комментарий.".to_owned())?;
    }
    if text.text.encode_utf16().count() > 4096 {
        return Err("Слишком длинное сообщение.".into());
    }
    Ok(text)
}
impl Share {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.author.is_some()
            && (self.targets.len() != 1 || matches!(self.targets[0].thread, Thread::Inbox(_)))
        {
            return Err("Проверьте, от чьего имени отправляется сообщение.".into());
        }
        let mut seen = HashSet::new();
        if self.account <= 0
            || self.targets.is_empty()
            || self.targets.len() > 100
            || self.targets.iter().any(|s| {
                s.chat == 0
                    || !seen.insert(s.chat)
                    || matches!(s.thread,Thread::Topic(i) if i<=0)
                    || matches!(s.thread, Thread::Inbox(tl::enums::InputPeer::Empty))
            })
            || self.repeat.is_some_and(|p| {
                self.schedule.is_none_or(|t| t <= 0 || t == 0x7ffffffe)
                    || ![1, 7, 14, 30, 91, 182, 365]
                        .into_iter()
                        .any(|d| p == d * 86400)
            })
            || match self.attachment.as_ref() {
                Some(item @ (Attachment::Story(_) | Attachment::Music(_))) => {
                    item.media().is_none() || self.text.text.encode_utf16().count() > 4096
                }
                Some(item) => {
                    self.targets.len() != 1 || item.media().is_none() || !self.text.text.is_empty()
                }
                None => self.text.text.is_empty() || self.text.text.encode_utf16().count() > 4096,
            }
        {
            return Err("Не удалось подготовить отправку сообщения.".into());
        }
        Ok(())
    }
    fn reply(target: &Target) -> Option<tl::enums::InputReplyTo> {
        match &target.thread {
            Thread::Chat => None,
            Thread::Topic(id) => crate::telegram::forum::reply(*id, None),
            Thread::Inbox(peer) => Some(
                tl::types::InputReplyToMonoForum {
                    monoforum_peer_id: peer.clone(),
                }
                .into(),
            ),
        }
    }
    fn media_request(
        &self,
        peer: PeerRef,
        target: &Target,
        media: tl::enums::InputMedia,
    ) -> tl::functions::messages::SendMedia {
        let mut raw = crate::telegram::forum::media_request(
            peer,
            Self::reply(target),
            media,
            // As in PrepareShareBox, a story has a separate preceding comment.
            // Other profile attachments have no caption either.
            &TextWithEntities::default(),
            self.schedule,
            target.silent,
        );
        raw.clear_draft = false;
        raw.schedule_repeat_period = self.repeat;
        raw
    }
    fn request(
        &self,
        to: tl::enums::InputPeer,
        target: &Target,
    ) -> tl::functions::messages::SendMessage {
        let reply = Self::reply(target);
        crate::telegram::saved::text_request(
            to,
            reply,
            self.text.text.clone(),
            crate::telegram::entities::to_tl(&self.text),
            target.silent,
            self.schedule,
            self.repeat,
            uuid::Uuid::new_v4().as_u64_pair().1 as i64,
            false,
        )
    }
}

pub(in crate::telegram) async fn send(
    client: &Client,
    session: &SqliteSession,
    events: &EventSender,
    request: &Share,
    mut peers: HashMap<i64, PeerRef>,
    current: impl Fn() -> bool,
) -> Result<(), String> {
    request.validate()?;
    // Resolve everyone first, so a failed search result can't cause a partial send.
    for target in &request.targets {
        if !current() {
            return Err("Сеанс изменился.".into());
        }
        let id = target.chat;
        if !peers.contains_key(&id) {
            let peer = if id == request.account {
                PeerRef {
                    id: PeerId::self_user(),
                    auth: Default::default(),
                }
            } else {
                story_peer(session, None, id)
                    .await
                    .map_err(|_| "Чат ещё не синхронизирован".to_owned())?
            };
            peers.insert(id, peer);
        }
    }
    // A story that was shareable when the viewer opened can have been
    // deleted, expired, made private or protected while choosing recipients.
    if let Some(Attachment::Story(item)) = &request.attachment {
        crate::telegram::stories::check_share(client, item)
            .await
            .map_err(|e| e.to_string())?;
    }
    for (i, target) in request.targets.iter().enumerate() {
        if !current() {
            return Err("Сеанс изменился.".into());
        }
        let peer = peers[&target.chat];
        let send_as = crate::telegram::channel_tools::send_as::input(
            request.author, request.account, request.generation, target.chat, matches!(target.thread, Thread::Inbox(_)),
        )?;
        let attachment = request.attachment.as_ref();
        let with_comment = matches!(
            attachment,
            Some(Attachment::Story(_) | Attachment::Music(_))
        ) && !request.text.text.is_empty();
        for comment in [true, false] {
            if comment && !with_comment {
                continue;
            }
            if !current() {
                return Err("Сеанс изменился.".into());
            }
            let (random_id, result) = if let Some(item) = attachment.filter(|_| !comment) {
                let media = item.media().ok_or("Вложение недоступно")?;
                let mut raw = request.media_request(peer, target, media);
                raw.send_as = send_as.clone();
                (raw.random_id, client.invoke(&raw).await)
            } else {
                let mut raw = request.request(peer.into(), target);
                raw.send_as = send_as.clone();
                (raw.random_id, client.invoke(&raw).await)
            };
            let updates = result.map_err(|e| {
                let mut problem = rpc_error(&e);
                if with_comment && !comment {
                    problem = if matches!(attachment, Some(Attachment::Story(_))) {
                        format!("Комментарий отправлен, но историю переслать не удалось. {problem}")
                    } else {
                        format!(
                            "Комментарий отправлен, но аудиофайл переслать не удалось. {problem}"
                        )
                    };
                }
                if i == 0 {
                    problem
                } else {
                    format!(
                        "Отправлено в {i} из {} чатов. {problem}",
                        request.targets.len()
                    )
                }
            })?;
            if request.schedule.is_none()
                && current()
                && let Ok(Some(m)) =
                    crate::telegram::saved::sent_from_updates(client, peer, updates, random_id)
                        .await
                && current()
            {
                report(events, &m);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Share {
        Share {
            author: None,
            account: 1,
            generation: 1,
            token: 1,
            attachment: None,
            targets: vec![
                Target {
                    chat: 1,
                    thread: Thread::Chat,
                    silent: false,
                },
                Target {
                    chat: -10,
                    thread: Thread::Topic(7),
                    silent: true,
                },
            ],
            text: content("https://t.me/addemoji/abc", &Default::default()).unwrap(),
            schedule: Some(1_900_000_000),
            repeat: Some(86400),
        }
    }
    #[test]
    fn preserves_drafts_formatting_and_never_buys_a_paid_message() {
        let mut s = fixture();
        let comment = crate::text::composer::parse_outgoing("**Это** 😎");
        assert!(!comment.entities.is_empty());
        let url = "https://t.me/addemoji/abc";
        s.text = content(url, &comment).unwrap();
        assert!(s.validate().is_ok());
        let raw = s.request(tl::enums::InputPeer::PeerSelf, &s.targets[0]);
        assert_eq!(raw.message, format!("{url}\n{}", comment.text));
        assert_eq!(s.text.entities[0].range.offset as usize, url.len() + 1);
        assert!(raw.entities.is_some() && !raw.clear_draft && !raw.silent);
        assert!(
            !raw.allow_paid_floodskip && raw.allow_paid_stars.is_none() && raw.reply_to.is_none()
        );
        assert_eq!(
            (raw.schedule_date, raw.schedule_repeat_period),
            (s.schedule, Some(86400))
        );
        let topic = s.request(tl::enums::InputPeer::PeerSelf, &s.targets[1]);
        assert!(topic.silent && topic.reply_to.is_some());
        assert_ne!(topic.random_id, raw.random_id);
        assert!(content(url, &TextWithEntities::plain("😺".repeat(2048))).is_err());
    }

    #[test]
    fn playlist_can_send_an_independent_comment_to_multiple_recipients_with_no_payment() {
        let mut s = fixture();
        let mut file = tl::types::InputDocument {
            id: 73,
            access_hash: 64,
            file_reference: vec![],
        };
        s.attachment = Some(Attachment::Music(file.clone()));
        assert!(s.validate().is_err());
        file.file_reference = vec![17];
        s.attachment = Some(Attachment::Music(file));
        s.text = crate::text::composer::parse_outgoing("**Проверка**");
        assert!(s.validate().is_ok());
        let peer = PeerRef {
            id: PeerId::self_user(),
            auth: Default::default(),
        };
        let doc = s.media_request(
            peer,
            &s.targets[1],
            s.attachment.as_ref().unwrap().media().unwrap(),
        );
        let comment = s.request(peer.into(), &s.targets[1]);
        assert!(doc.message.is_empty() && doc.reply_to.is_some() && doc.silent && !doc.clear_draft);
        assert!(doc.allow_paid_stars.is_none() && !doc.allow_paid_floodskip);
        assert!(!comment.message.is_empty() && comment.entities.is_some() && comment.silent);
        assert!(comment.allow_paid_stars.is_none() && !comment.clear_draft);
        assert_ne!(doc.random_id, comment.random_id);
        s.targets.push(s.targets[0].clone());
        assert!(s.validate().is_err());
    }

    #[test]
    fn contacts_keep_drafts_do_not_share_notes_or_charge_for_messages() {
        let mut s = fixture();
        s.text = Default::default();
        let mut contact = tl::types::InputMediaContact {
            phone_number: "00000".into(),
            first_name: "Test".into(),
            last_name: String::new(),
            vcard: String::new(),
        };
        s.attachment = Some(Attachment::Contact(contact.clone()));
        assert!(s.validate().is_err()); // never broadcast a contact
        s.targets.remove(0);
        assert!(s.validate().is_ok());
        let peer = PeerRef {
            id: PeerId::self_user(),
            auth: Default::default(),
        };
        let req = s.media_request(
            peer,
            &s.targets[0],
            s.attachment.as_ref().unwrap().media().unwrap(),
        );
        assert!(!req.clear_draft && req.silent && req.reply_to.is_some());
        assert!(
            !req.allow_paid_floodskip && req.allow_paid_stars.is_none() && req.message.is_empty()
        );
        contact.vcard = "private".into();
        s.attachment = Some(Attachment::Contact(contact));
        assert!(s.validate().is_err());
    }
    #[test]
    fn stories_support_multiple_destinations_and_separate_formatted_comments() {
        let mut s = fixture();
        s.text = crate::text::composer::parse_outgoing("**тест**");
        s.attachment = Some(Attachment::Story(tl::types::InputMediaStory {
            peer: tl::enums::InputPeer::PeerSelf,
            id: 30,
        }));
        assert!(s.validate().is_ok());
        for target in &s.targets {
            let peer = PeerRef {
                id: PeerId::self_user(),
                auth: Default::default(),
            };
            let text = s.request(peer.into(), target);
            let raw = s.media_request(
                peer,
                target,
                s.attachment.as_ref().unwrap().media().unwrap(),
            );
            assert_ne!(text.random_id, raw.random_id);
            assert_eq!(text.message, "тест");
            assert!(text.entities.is_some() && raw.message.is_empty() && raw.entities.is_none());
            assert!(!text.clear_draft && !raw.clear_draft);
            assert_eq!(
                (
                    text.silent,
                    text.schedule_date,
                    text.schedule_repeat_period,
                    text.reply_to
                ),
                (
                    raw.silent,
                    raw.schedule_date,
                    raw.schedule_repeat_period,
                    raw.reply_to
                )
            );
            assert!(matches!(raw.media,tl::enums::InputMedia::Story(story) if story.id==30));
            assert!(raw.allow_paid_stars.is_none());
        }
        s.text = TextWithEntities::plain("🎨".repeat(2049));
        assert!(s.validate().is_err());
        s.text = Default::default();
        assert!(s.validate().is_ok());
        s.attachment = Some(Attachment::Story(tl::types::InputMediaStory {
            peer: tl::enums::InputPeer::Empty,
            id: 0,
        }));
        assert!(s.validate().is_err());
    }
    #[test]
    fn rejects_invalid_target_and_repeat_before_network() {
        let mut s = fixture();
        assert_eq!(s.text.text, "https://t.me/addemoji/abc");
        s.targets[1].thread = Thread::Inbox(tl::enums::InputPeer::Empty);
        assert!(s.validate().is_err());
        s.targets[1].thread = Thread::Topic(0);
        assert!(s.validate().is_err());
        s.targets.pop();
        s.targets.push(s.targets[0].clone());
        assert!(s.validate().is_err());
        s.targets.pop();
        s.schedule = None;
        assert!(s.validate().is_err());
    }
}

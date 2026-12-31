//! Export requests run inside Telegram's takeout session. In particular,
//! a server delay is not a reason to silently fall back to ordinary history.
use super::{
    Done, Job,
    attachments::Files,
    output::Writer,
    record::{Names, Record},
};
use crate::telegram::media::FileDownload;
use crate::telegram::{channel_tools::unpack, peer_forbids_forward, peer_id, resolve, wallpapers};
use anyhow::{Context, Result, bail, ensure};
use grammers_client::Client;
use grammers_mtsender::InvocationError;
use grammers_session::types::{PeerKind, PeerRef};
use grammers_tl_types::{enums as e, functions as f, types as t};
use serde_json::json;

fn takeout<Q>(id: i64, query: Q) -> f::InvokeWithTakeout<Q> {
    f::InvokeWithTakeout {
        takeout_id: id,
        query,
    }
}

fn init(job: &Job) -> f::account::InitTakeoutSession {
    let files = job.options.media.iter().any(|v| *v);
    let limit = job.options.max_bytes();
    f::account::InitTakeoutSession {
        contacts: false,
        message_users: true,
        message_chats: true,
        message_megagroups: true,
        message_channels: true,
        files,
        // Both fields share flags.5 in account.initTakeoutSession.
        // If the bit is set, the serialized long is mandatory, even at 4000 MB.
        file_max_size: files.then_some(limit as i64),
    }
}

const PROTECTED: &str = "В этом чате запрещено сохранение контента.";

async fn check_permission(client: &Client, peer: PeerRef, account: i64) -> Result<()> {
    if peer.id.kind() == PeerKind::User {
        if peer.id.bot_api_dialog_id() != Some(account) {
            let e::UserFull::Full(user) = wallpapers::full_user(client, peer).await?.full_user;
            ensure!(
                wallpapers::ContentProtection::from(&user) == wallpapers::ContentProtection::Off,
                PROTECTED
            );
        }
    } else {
        let chat = resolve::peer(client, peer).await?;
        ensure!(!peer_forbids_forward(&chat), PROTECTED);
    }
    Ok(())
}

pub(super) fn server_error(error: InvocationError) -> anyhow::Error {
    if let InvocationError::Rpc(e) = &error {
        match e.name.as_str() {
            "TAKEOUT_INIT_DELAY" => {
                let seconds = e.value.unwrap_or(1).max(1);
                let date = chrono::Local::now() + chrono::Duration::seconds(seconds.into());
                return anyhow::anyhow!(
                    "Telegram отложил экспорт данных. Повторите попытку после {}.",
                    date.format("%d.%m.%Y %H:%M:%S")
                );
            }
            "TAKEOUT_INVALID" => {
                return anyhow::anyhow!("Сеанс экспорта завершён. Начните экспорт заново.");
            }
            "CHANNEL_PRIVATE" => return anyhow::anyhow!("Нет доступа к истории чата."),
            _ => {}
        }
    }
    error.into()
}

pub(in crate::telegram::history_menu) async fn run(
    client: &Client,
    peer: PeerRef,
    account: i64,
    generation: u64,
    job: Job,
) -> Result<Done> {
    ensure!(
        job.dialog.matches(
            account,
            generation,
            peer.id.bot_api_dialog_id().unwrap_or_default()
        ),
        "Аккаунт или чат изменился."
    );
    job.options.validate()?;
    job.control.check()?;
    check_permission(client, peer, account).await?;
    transfer(client, peer, job).await
}

// Keep Telegram's typed requests intact at the transport boundary so an
// offline run can verify the wire format and session lifecycle end to end.
pub(super) trait Takeout {
    async fn invoke<R: grammers_tl_types::RemoteCall>(
        &self,
        request: &R,
    ) -> Result<R::Return, InvocationError>;
    async fn file_part(
        &self,
        source: &mut FileDownload,
        session: i64,
    ) -> Result<Option<Vec<u8>>, InvocationError>;
}

impl Takeout for Client {
    async fn invoke<R: grammers_tl_types::RemoteCall>(
        &self,
        request: &R,
    ) -> Result<R::Return, InvocationError> {
        Client::invoke(self, request).await
    }
    async fn file_part(
        &self,
        source: &mut FileDownload,
        session: i64,
    ) -> Result<Option<Vec<u8>>, InvocationError> {
        source.next_for_export(self, session).await
    }
}

// Keep the split and the actual peer from this page, including the old
// basic group when a chat has migrated. Both lookups stay in takeout.
#[derive(Clone, Copy)]
pub(super) struct Origin<'a> {
    pub session: i64,
    target: PeerRef,
    range: &'a e::MessageRange,
    message: i32,
}

fn changed_photo(photo: e::Photo) -> e::MessageMedia {
    t::MessageMediaPhoto {
        spoiler: false,
        live_photo: false,
        photo: Some(photo),
        ttl_seconds: None,
        video: None,
    }
    .into()
}

fn blocked(chats: &[e::Chat], target: PeerRef) -> bool {
    chats.iter().any(|c| {
        PeerRef::from(c).id == target.id
            && match c {
                e::Chat::Chat(g) => g.noforwards,
                e::Chat::Channel(c) => c.noforwards,
                e::Chat::Forbidden(_) | e::Chat::ChannelForbidden(_) => true,
                _ => false,
            }
    })
}

impl Origin<'_> {
    pub async fn refresh(self, client: &impl Takeout) -> Result<Option<e::MessageMedia>> {
        let id = vec![t::InputMessageId { id: self.message }.into()];
        let result = if self.target.id.kind() == PeerKind::Channel {
            client
                .invoke(&takeout(
                    self.session,
                    f::channels::GetMessages {
                        channel: self.target.into(),
                        id,
                    },
                ))
                .await
        } else {
            client
                .invoke(&takeout(
                    self.session,
                    f::InvokeWithMessagesRange {
                        range: self.range.clone(),
                        query: f::messages::GetMessages { id },
                    },
                ))
                .await
        };
        let Ok(page) = result else { return Ok(None) };
        let (messages, _, chats) = unpack(page);
        ensure!(!blocked(&chats, self.target), PROTECTED);
        let Some(chat) = self.target.id.bot_api_dialog_id() else {
            return Ok(None);
        };
        for msg in messages {
            if message_id(&msg) != self.message {
                continue;
            }
            match msg {
                e::Message::Message(m) if peer_id(&m.peer_id) == chat => {
                    ensure!(eligible(&m), PROTECTED);
                    return Ok(m.media);
                }
                e::Message::Service(m) if peer_id(&m.peer_id) == chat => {
                    ensure!(m.ttl_period.is_none_or(|v| v <= 0), PROTECTED);
                    if let e::MessageAction::ChatEditPhoto(p) = m.action {
                        return Ok(Some(changed_photo(p.photo)));
                    }
                }
                _ => {}
            }
        }
        Ok(None)
    }
}

async fn transfer(client: &impl Takeout, peer: PeerRef, job: Job) -> Result<Done> {
    let writer = Writer::new(&job)?;
    let e::account::Takeout::Takeout(session) =
        client.invoke(&init(&job)).await.map_err(server_error)?;
    let id = session.id;
    // Never abandon a takeout session on an ordinary cancellation, denied
    // page, network interruption, or disk error.
    let result = tokio::select! {
        biased;
        _=job.control.wake.notified()=>Err(anyhow::anyhow!("Экспорт отменён.")),
        result=collect(client,peer,id,&job,writer)=>result,
    };
    let finish = client
        .invoke(&takeout(
            id,
            f::account::FinishTakeoutSession {
                success: result.is_ok() && !job.control.cancelled(),
            },
        ))
        .await;
    let writer = result?;
    ensure!(
        finish.map_err(server_error)?,
        "Telegram не подтвердил завершение экспорта."
    );
    writer.finish(&job)
}

const LIMIT: i32 = 100;

fn history(
    peer: e::InputPeer,
    range: e::MessageRange,
    cursor: i32,
) -> f::InvokeWithMessagesRange<f::messages::GetHistory> {
    f::InvokeWithMessagesRange {
        range,
        query: f::messages::GetHistory {
            peer,
            offset_id: cursor,
            offset_date: 0,
            add_offset: -LIMIT,
            limit: LIMIT,
            max_id: 0,
            min_id: 0,
            hash: 0,
        },
    }
}

async fn collect(
    client: &impl Takeout,
    peer: PeerRef,
    id: i64,
    job: &Job,
    mut output: Writer,
) -> Result<Writer> {
    let mut files = Files::default();
    let mut ranges = client
        .invoke(&takeout(id, f::messages::GetSplitRanges {}))
        .await
        .map_err(server_error)?;
    if ranges.is_empty() {
        ranges.push(
            t::MessageRange {
                min_id: 1,
                max_id: i32::MAX,
            }
            .into(),
        );
    }
    ranges.sort_by_key(|e::MessageRange::Range(r)| r.min_id);
    let mut queries = Vec::new();
    let single = peer.id.kind() == PeerKind::Channel;
    if single && job.dialog.kind.ends_with("supergroup") && job.dialog.topic.is_none() {
        let e::messages::ChatFull::Full(full) = client
            .invoke(&takeout(
                id,
                f::channels::GetFullChannel {
                    channel: peer.into(),
                },
            ))
            .await
            .map_err(server_error)?;
        if let e::ChatFull::ChannelFull(c) = full.full_chat
            && let Some(old) = c.migrated_from_chat_id
            && let Some(chat) = full
                .chats
                .iter()
                .find(|p| matches!(p,e::Chat::Chat(g) if g.id==old && !g.noforwards))
        {
            let old = PeerRef::from(chat);
            for range in &ranges {
                queries.push((old, range.clone(), true));
            }
        }
    }
    for range in ranges
        .iter()
        .skip(if single { ranges.len() - 1 } else { 0 })
    {
        queries.push((peer, range.clone(), false));
    }
    let multi = queries.len() > 1;
    let mut last_id = 0;
    for (target, range, migrated) in queries {
        let chat = target.id.bot_api_dialog_id().context("Чат недоступен")?;
        let mut cursor = 1;
        loop {
            job.control.check()?;
            let page = if let Some(topic) = job.dialog.topic {
                client
                    .invoke(&takeout(
                        id,
                        f::messages::GetReplies {
                            peer: target.into(),
                            msg_id: topic,
                            offset_id: cursor,
                            offset_date: 0,
                            add_offset: -LIMIT,
                            limit: LIMIT,
                            max_id: 0,
                            min_id: 0,
                            hash: 0,
                        },
                    ))
                    .await
            } else {
                client
                    .invoke(&takeout(id, history(target.into(), range.clone(), cursor)))
                    .await
            }
            .map_err(server_error)?;
            let (count, last) = match &page {
                e::messages::Messages::Messages(p) => (p.messages.len(), true),
                e::messages::Messages::Slice(p) => (p.count.max(0) as usize, false),
                e::messages::Messages::ChannelMessages(p) => (p.count.max(0) as usize, false),
                e::messages::Messages::NotModified(_) => {
                    bail!("Telegram не вернул запрошенную историю.")
                }
            };
            if !multi && job.options.from.is_none() && job.options.till.is_none() {
                job.control.update(|p| p.total = Some(count));
            }
            let (mut messages, users, chats) = unpack(page);
            if messages.is_empty() {
                break;
            }
            ensure!(!blocked(&chats, target), PROTECTED);
            let names = Names::load(&job.dialog, users, chats);
            messages.sort_by_key(message_id);
            let start = cursor;
            let mut past_end = false;
            for message in messages {
                let msg_id = message_id(&message);
                if msg_id < cursor {
                    continue;
                }
                cursor = msg_id.saturating_add(1);
                if !migrated {
                    if msg_id <= last_id {
                        continue;
                    }
                    last_id = msg_id;
                }
                let (date, raw) = match &message {
                    e::Message::Message(m) => (m.date, &m.peer_id),
                    e::Message::Service(m) => (m.date, &m.peer_id),
                    e::Message::Empty(_) => continue,
                };
                ensure!(
                    peer_id(raw) == chat,
                    "Telegram вернул сообщение из другого чата."
                );
                if job.options.till.is_some_and(|t| i64::from(date) >= t) {
                    past_end = true;
                    break;
                }
                if !job.options.contains(date) {
                    continue;
                }
                let origin = Origin {
                    session: id,
                    target,
                    range: &range,
                    message: msg_id,
                };
                let mut record = match message {
                    e::Message::Message(m) => {
                        if !eligible(&m) {
                            continue;
                        }
                        let mut row = Record::message(&m, &names, &job.dialog);
                        if let Some(media) = m.media {
                            files
                                .write(client, origin, job, &output.stage, &mut row, &media)
                                .await?;
                        }
                        row
                    }
                    e::Message::Service(m) => {
                        if m.ttl_period.is_some_and(|v| v > 0) {
                            continue;
                        }
                        let mut row = Record::service(&m, &names);
                        if let e::MessageAction::ChatEditPhoto(p) = m.action {
                            let photo = changed_photo(p.photo);
                            files
                                .write(client, origin, job, &output.stage, &mut row, &photo)
                                .await?;
                        }
                        row
                    }
                    e::Message::Empty(_) => continue,
                };
                if migrated {
                    shift_old_ids(&mut record);
                }
                output.append(job, &record)?;
            }
            if past_end {
                return Ok(output);
            }
            if last || cursor <= start || cursor == i32::MAX {
                break;
            }
        }
    }
    Ok(output)
}

fn message_id(m: &e::Message) -> i32 {
    match m {
        e::Message::Message(m) => m.id,
        e::Message::Service(m) => m.id,
        e::Message::Empty(m) => m.id,
    }
}

fn eligible(m: &t::Message) -> bool {
    !m.noforwards
        && m.ttl_period.is_none_or(|v| v <= 0)
        && !matches!(
            &m.media,
            Some(
                e::MessageMedia::Photo(t::MessageMediaPhoto {
                    ttl_seconds: Some(_),
                    ..
                }) | e::MessageMedia::Document(t::MessageMediaDocument {
                    ttl_seconds: Some(_),
                    ..
                })
            )
        )
}

fn shift_old_ids(record: &mut Record) {
    const SHIFT: i32 = -1_000_000_000;
    record.id += SHIFT;
    record.value["id"] = json!(record.id);
    if record.value["reply_to_peer_id"].is_null()
        && let Some(id) = record.value["reply_to_message_id"].as_i64()
    {
        record.value["reply_to_message_id"] = json!(id + i64::from(SHIFT));
    }
}
#[cfg(test)]
mod scenarios;

#[cfg(test)]
mod tests {
    use super::super::{Dialog, MB, Options};
    use super::*;
    use grammers_tl_types::Serializable;

    #[test]
    fn takeout_flags_and_media_limits_are_consistent_on_the_wire() {
        let mut job = Job {
            dialog: Dialog {
                account: 1,
                generation: 1,
                chat: 2,
                title: String::new(),
                kind: "personal_chat",
                topic: None,
            },
            options: Options::default(),
            control: Default::default(),
        };
        for step in [0, 7, 98, 99] {
            job.options.size = step;
            let req = init(&job);
            let data = req.to_bytes();
            assert_eq!(data.len(), 16);
            assert_ne!(data[4] & 32, 0);
            assert_eq!(&data[8..], &job.options.max_bytes().to_le_bytes());
        }
        assert_eq!(job.options.max_bytes(), 4000 * MB);
        job.options.media = [false; 7];
        let data = init(&job).to_bytes();
        assert_eq!(data.len(), 8);
        assert_eq!(data[4] & 32, 0);
    }

    #[test]
    fn disappearing_and_protected_messages_are_excluded() {
        let mut m =
            crate::telegram::message_tests::incoming(t::PeerUser { user_id: 8 }.into(), "text");
        assert!(eligible(&m));
        m.noforwards = true;
        assert!(!eligible(&m));
        m.noforwards = false;
        m.ttl_period = Some(8);
        assert!(!eligible(&m));
        m.ttl_period = None;
        m.media = Some(
            t::MessageMediaPhoto {
                spoiler: false,
                live_photo: false,
                photo: None,
                ttl_seconds: Some(1),
                video: None,
            }
            .into(),
        );
        assert!(!eligible(&m));
    }
}

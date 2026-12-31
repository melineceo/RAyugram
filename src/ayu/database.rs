use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::Duration,
};

use eframe::egui;
use libsql::{Connection, params};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc as tokio_mpsc;

use crate::{
    model::{ForwardedFrom, MediaKind, MediaPreview, Message, MessageRevision, ReplyTo},
    reactions::model::MessageReactions,
    storage::atomic::write_atomic,
    telegram::Event,
    text::entities::TextWithEntities,
};

pub(crate) mod ayu_edits;

const MAX_LOCAL_MESSAGES: usize = 1_000;
const MAX_LOCAL_MEDIA_BYTES: usize = 12 * 1024 * 1024;
const MAX_ACCOUNT_MEDIA_BYTES: i64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StoredMessage {
    #[serde(default)]
    pub filter_meta: super::filters::MessageMeta,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    pub rich_tables: Vec<crate::text::tables::Table>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyboard: Option<(i64, Vec<u8>)>,
    #[serde(default)]
    pub no_forwards: bool,
    pub id: i32,
    pub sender: Option<String>,
    pub sender_id: Option<i64>,
    #[serde(default)]
    pub sender_name_color: Option<crate::model::PeerNameColor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_background_emoji: Option<i64>,
    pub formatted: TextWithEntities,
    pub timestamp: i64,
    pub edit_date: Option<i64>,
    pub outgoing: bool,
    pub is_service: bool,
    #[serde(default)]
    pub is_dice: bool,
    #[serde(default)]
    pub edit_forbidden: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<Box<crate::telegram::call_log::Call>>,
    pub pinned: bool,
    pub media: Option<MediaPreview>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_page: Option<Box<crate::model::WebPagePreview>>,
    pub views: Option<i32>,
    pub forwards: Option<i32>,
    pub grouped_id: Option<i64>,
    pub reply_to: Option<ReplyTo>,
    pub forwarded_from: Option<ForwardedFrom>,
    pub ttl_period: Option<i32>,
    #[serde(default)]
    pub post_author: Option<String>,
    #[serde(default)]
    pub replies: Option<crate::model::MessageReplies>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poll: Option<Box<crate::model::MessagePoll>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checklist: Option<Box<crate::model::Checklist>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub giveaway: Option<Box<crate::telegram::giveaway::Giveaway>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<crate::telegram::giveaway::Notice>,
}

impl StoredMessage {
    pub fn from_message(message: &Message) -> Self {
        Self {
            filter_meta: message.filter_meta.clone(),
            rich_tables: message.rich_tables.as_deref().unwrap_or_default().to_vec(),
            keyboard: message
                .keyboard
                .as_deref()
                .map(crate::telegram::bots::Keyboard::encode),
            no_forwards: message.no_forwards,
            id: message.id,
            sender: message.sender.clone(),
            sender_id: message.sender_id,
            sender_name_color: message.sender_name_color,
            sender_background_emoji: message.sender_background_emoji,
            formatted: message.formatted.clone(),
            timestamp: message.timestamp,
            edit_date: message.edit_date,
            outgoing: message.outgoing,
            is_service: message.is_service,
            is_dice: message.is_dice,
            edit_forbidden: message.edit_forbidden,
            call: message.call.clone(),
            pinned: message.pinned,
            media: message.media.clone(),
            web_page: message.web_page.clone(),
            views: message.views,
            forwards: message.forwards,
            grouped_id: message.grouped_id,
            reply_to: message.reply_to.clone(),
            forwarded_from: message.forwarded_from.clone(),
            ttl_period: message.ttl_period,
            post_author: message.post_author.clone(),
            replies: message.replies.clone(),
            poll: message.poll.clone(),
            checklist: message.checklist.clone(),
            giveaway: message.giveaway.clone(),
            notice: message.notice,
        }
    }

    fn into_message(self, account_id: i64, chat_id: i64, media_dir: &Path) -> Message {
        let mut media = self.media;
        if let Some(preview) = &mut media {
            preview.archived =
                media_path(media_dir, account_id, chat_id, self.id, preview.id).is_file();
        }
        Message {
            web_page: self.web_page,
            topic_peer_id: None,
            forum_topic_id: None,
            filter_meta: self.filter_meta,
            rich_tables: (!self.rich_tables.is_empty()).then(|| self.rich_tables.into()),
            invoice: None,
            keyboard: self
                .keyboard
                .and_then(crate::telegram::bots::Keyboard::decode)
                .map(Into::into),
            no_forwards: self.no_forwards,
            id: self.id,
            sender: self.sender,
            text: self.formatted.text.clone(),
            formatted: self.formatted,
            timestamp: self.timestamp,
            edit_date: self.edit_date,
            outgoing: self.outgoing,
            is_service: self.is_service,
            service_reactions_allowed: false, // archived copies are read-only
            is_dice: self.is_dice,
            edit_forbidden: self.edit_forbidden,
            call: self.call,
            pinned: self.pinned,
            sender_id: self.sender_id,
            sender_name_color: self.sender_name_color,
            sender_background_emoji: self.sender_background_emoji,
            sender_status: None,
            media,
            views: self.views,
            forwards: self.forwards,
            grouped_id: self.grouped_id,
            reply_to: self.reply_to,
            forwarded_from: self.forwarded_from,
            reactions: MessageReactions::new(Some(account_id)),
            local_deleted: true,
            edit_hide: false,
            ttl_period: self.ttl_period,
            post_author: self.post_author,
            replies: self.replies,
            poll: self.poll,
            checklist: self.checklist,
            giveaway: self.giveaway,
            notice: self.notice,
        }
    }
}

#[derive(Clone)]
pub enum LocalHistoryEvent {
    EditsImported {
        account_id: i64,
        counts: Result<ayu_edits::Counts, ()>,
    },
    DeletedCleared {
        account_id: i64,
        chat_id: i64,
    },
    Filters(Result<Vec<super::filters::Rule>, String>),
    Loaded {
        account_id: i64,
        chat_id: i64,
        messages: Vec<Message>,
        revisions: Vec<i32>,
    },
    Error(String),
}

/// Local row ids form an exclusive cursor. Do not use the edit time as a
/// cursor, since multiple revisions can be stored in the same second.
pub(crate) struct RevisionPage {
    pub rows: Vec<(i64, MessageRevision)>,
    pub before: Option<i64>,
}
pub(crate) type RevisionReceiver = mpsc::Receiver<Result<RevisionPage, ()>>;

pub(crate) type KeyReceiver = mpsc::Receiver<Result<ayu_edits::Keys, ()>>;

enum Command {
    RevisionKeys {
        account_id: i64,
        chat_id: i64,
        result: mpsc::SyncSender<Result<ayu_edits::Keys, ()>>,
    },
    ImportEdits {
        account_id: i64,
        path: PathBuf,
        private: Option<std::collections::HashSet<i64>>,
    },
    Revisions {
        imported: Option<ayu_edits::Key>,
        account_id: i64,
        chat_id: i64,
        message_id: i32,
        before: Option<i64>,
        result: mpsc::SyncSender<Result<RevisionPage, ()>>,
    },
    ClearDeleted {
        account_id: i64,
        chat_id: i64,
    },
    Filter(super::filters::Change),
    SaveDeleted {
        account_id: i64,
        chat_id: i64,
        message: Box<StoredMessage>,
    },
    SaveRevision {
        account_id: i64,
        chat_id: i64,
        message_id: i32,
        revision: MessageRevision,
    },
    Load {
        account_id: i64,
        chat_id: i64,
    },
    StoreMedia {
        account_id: i64,
        chat_id: i64,
        message_id: i32,
        media_id: i64,
        bytes: Vec<u8>,
    },
    LoadMedia {
        account_id: i64,
        chat_id: i64,
        message_id: i32,
        media_id: i64,
        kind: MediaKind,
        thumbnail_only: bool,
    },
    ClearAccount(i64),
    Shutdown,
}

#[derive(Clone)]
pub struct LocalHistory {
    sender: mpsc::SyncSender<Command>,
    context: egui::Context,
}

impl LocalHistory {
    pub fn start(
        database_path: PathBuf,
        media_dir: PathBuf,
        event_sender: mpsc::SyncSender<LocalHistoryEvent>,
        telegram_sender: tokio_mpsc::Sender<Event>,
        context: egui::Context,
    ) -> Self {
        let (sender, receiver) = mpsc::sync_channel(256);
        let worker_context = context.clone();
        thread::Builder::new()
            .name("ayu-local-history".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("cannot start local history runtime");
                runtime.block_on(async move {
                    let result = open_database(&database_path).await;
                    if let Err(error) = result {
                        send_local(
                            &event_sender,
                            LocalHistoryEvent::Error(
                                "Не удалось открыть локальную историю AyuGram".into(),
                            ),
                            &worker_context,
                        );
                        tracing::error!("Cannot initialize AyuGram database: {error}");
                        return;
                    }
                    let mut connection = result.expect("database initialization checked");
                    let filters = super::filter_store::load(&connection)
                        .await
                        .map_err(|e| e.to_string());
                    send_local(
                        &event_sender,
                        LocalHistoryEvent::Filters(filters),
                        &worker_context,
                    );
                    let mut events = Some((event_sender, telegram_sender));
                    while let Ok(command) = receiver.recv() {
                        if matches!(command, Command::Shutdown) {
                            break;
                        }
                        if let Err(error) = process(
                            &mut connection,
                            &media_dir,
                            command,
                            &mut events,
                            &worker_context,
                        )
                        .await
                        {
                            tracing::warn!("AyuGram local history operation failed: {error}");
                            if let Some((sender, _)) = &events {
                                send_local(
                                    sender,
                                    LocalHistoryEvent::Error(
                                        "Не удалось сохранить локальную историю".into(),
                                    ),
                                    &worker_context,
                                );
                            }
                        }
                    }
                });
            })
            .expect("cannot start AyuGram local history worker");
        Self { sender, context }
    }

    pub fn save_deleted(&self, account_id: i64, chat_id: i64, message: &Message) {
        self.try_send(Command::SaveDeleted {
            account_id,
            chat_id,
            message: Box::new(StoredMessage::from_message(message)),
        });
    }

    pub fn change_filter(&self, change: super::filters::Change) -> bool {
        self.sender.try_send(Command::Filter(change)).is_ok()
    }

    pub(crate) fn save_revision(
        &self,
        account_id: i64,
        chat_id: i64,
        message_id: i32,
        revision: MessageRevision,
    ) -> Result<(), MessageRevision> {
        match self.sender.try_send(Command::SaveRevision {
            account_id,
            chat_id,
            message_id,
            revision,
        }) {
            Ok(()) => Ok(()),
            Err(
                mpsc::TrySendError::Full(Command::SaveRevision { revision, .. })
                | mpsc::TrySendError::Disconnected(Command::SaveRevision { revision, .. }),
            ) => Err(revision),
            Err(_) => unreachable!("only SaveRevision was sent"),
        }
    }

    pub(crate) fn import_edits(&self, account_id: i64, path: PathBuf,
        private: Option<std::collections::HashSet<i64>>) -> bool {
        self.sender.try_send(Command::ImportEdits { account_id, path, private }).is_ok()
    }

    pub(crate) fn revision_keys(&self, account_id: i64, chat_id: i64) -> KeyReceiver {
        let (result, receiver) = mpsc::sync_channel(1);
        self.try_send(Command::RevisionKeys { account_id, chat_id, result });
        receiver
    }

    pub(crate) fn revisions(
        &self,
        account_id: i64,
        chat_id: i64,
        message_id: i32,
        before: Option<i64>,
        imported: Option<ayu_edits::Key>,
    ) -> RevisionReceiver {
        let (result, receiver) = mpsc::sync_channel(1);
        self.try_send(Command::Revisions {
            imported,
            account_id,
            chat_id,
            message_id,
            before,
            result,
        });
        receiver
    }

    pub fn load(&self, account_id: i64, chat_id: i64) {
        self.try_send(Command::Load {
            account_id,
            chat_id,
        });
    }

    pub fn store_media(&self, account_id: i64, chat_id: i64, message: &Message, bytes: Vec<u8>) {
        let Some(media) = &message.media else {
            return;
        };
        self.try_send(Command::StoreMedia {
            account_id,
            chat_id,
            message_id: message.id,
            media_id: media.id,
            bytes,
        });
    }

    pub fn load_media(&self, account_id: i64, chat_id: i64, message: &Message) {
        let Some(media) = &message.media else {
            return;
        };
        self.try_send(Command::LoadMedia {
            account_id,
            chat_id,
            message_id: message.id,
            media_id: media.id,
            kind: media.kind,
            thumbnail_only: media.thumbnail_only,
        });
    }

    pub fn clear_account(&self, account_id: i64) {
        self.try_send(Command::ClearAccount(account_id));
    }

    pub fn clear_deleted(&self, account_id: i64, chat_id: i64) {
        self.try_send(Command::ClearDeleted {
            account_id,
            chat_id,
        });
    }

    pub fn shutdown(&self) {
        let _ = self.sender.try_send(Command::Shutdown);
    }

    fn try_send(&self, command: Command) {
        if self.sender.try_send(command).is_err() {
            tracing::warn!("Local AyuGram history queue is unavailable");
        }
        self.context.request_repaint();
    }
}

async fn open_database(path: &Path) -> libsql::Result<Connection> {
    let database = libsql::Builder::new_local(path).build().await?;
    let connection = database.connect()?;
    connection.busy_timeout(Duration::from_secs(3))?;
    connection
        .execute_batch(
            "PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        PRAGMA foreign_keys = ON;
        CREATE TABLE IF NOT EXISTS RegexFilter (
            id BLOB PRIMARY KEY, text TEXT NOT NULL, enabled INTEGER NOT NULL,
            reversed INTEGER NOT NULL, caseInsensitive INTEGER NOT NULL, dialogId INTEGER
        );
        CREATE TABLE IF NOT EXISTS RegexFilterGlobalExclusion (
            fakeId INTEGER PRIMARY KEY AUTOINCREMENT, dialogId INTEGER NOT NULL, filterId BLOB NOT NULL
        );
        CREATE TABLE IF NOT EXISTS deleted_messages (
            account_id INTEGER NOT NULL,
            chat_id INTEGER NOT NULL,
            message_id INTEGER NOT NULL,
            topic_id INTEGER NOT NULL DEFAULT 0,
            payload TEXT NOT NULL,
            saved_at INTEGER NOT NULL,
            PRIMARY KEY (account_id, chat_id, message_id, topic_id)
        );
        CREATE INDEX IF NOT EXISTS deleted_lookup
            ON deleted_messages (account_id, chat_id, message_id);
        CREATE TABLE IF NOT EXISTS edited_messages (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            account_id INTEGER NOT NULL,
            chat_id INTEGER NOT NULL,
            message_id INTEGER NOT NULL,
            payload TEXT NOT NULL,
            saved_at INTEGER NOT NULL,
            UNIQUE (account_id, chat_id, message_id, payload)
        );
        CREATE INDEX IF NOT EXISTS edited_lookup
            ON edited_messages (account_id, chat_id, message_id, id);
        CREATE TABLE IF NOT EXISTS imported_edits (
            id INTEGER PRIMARY KEY,
            account_id INTEGER NOT NULL,
            dialog_id INTEGER NOT NULL,
            message_id INTEGER NOT NULL,
            posted_at INTEGER NOT NULL,
            author INTEGER NOT NULL,
            payload TEXT NOT NULL,
            saved_at INTEGER NOT NULL,
            UNIQUE (account_id, dialog_id, message_id, posted_at, author, payload)
        );
        CREATE TABLE IF NOT EXISTS local_media (
            account_id INTEGER NOT NULL,
            chat_id INTEGER NOT NULL,
            message_id INTEGER NOT NULL,
            media_id INTEGER NOT NULL,
            bytes INTEGER NOT NULL,
            updated_at INTEGER NOT NULL,
            PRIMARY KEY (account_id, chat_id, message_id, media_id)
        );",
        )
        .await?;
    Ok(connection)
}

#[cfg(test)]
#[tokio::test]
async fn filter_metadata_from_tl_survives_history_loading_and_legacy_rows() {
    use super::filters::{MessageMeta, metadata};
    use grammers_tl_types::{Deserializable, Identifiable, Serializable, enums as tl, types};
    let mut wire = Vec::new();
    for value in [
        types::Message::CONSTRUCTOR_ID,
        0,
        0,
        5,
        types::PeerUser::CONSTRUCTOR_ID,
    ] {
        wire.extend_from_slice(&value.to_le_bytes());
    }
    wire.extend_from_slice(&9i64.to_le_bytes());
    wire.extend_from_slice(&120i32.to_le_bytes());
    wire.extend_from_slice(&[0; 4]);
    let mut raw = tl::Message::from_bytes(&wire).unwrap();
    let tl::Message::Message(msg) = &mut raw else {
        unreachable!()
    };
    msg.media = Some(
        types::MessageMediaContact {
            phone_number: "123".into(),
            first_name: "A".into(),
            last_name: String::new(),
            vcard: String::new(),
            user_id: 9,
        }
        .into(),
    );
    let inline = |text: &str, kind| {
        types::KeyboardInlineButton {
            style: None,
            text: text.into(),
            r#type: kind,
        }
        .into()
    };
    msg.reply_markup = Some(
        types::ReplyInlineMarkup {
            force_reply: false,
            rows: vec![
                types::KeyboardInlineButtonRow {
                    buttons: vec![
                        inline(
                            "Open",
                            types::InlineButtonTypeUrl {
                                url: "https://example.org".into(),
                            }
                            .into(),
                        ),
                        inline(
                            "Confirm",
                            types::InlineButtonTypeCallback {
                                requires_password: false,
                                data: b"a\0b".to_vec(),
                            }
                            .into(),
                        ),
                    ],
                }
                .into(),
            ],
        }
        .into(),
    );
    let decoded = tl::Message::from_bytes(&raw.to_bytes()).unwrap();
    let meta = metadata(&decoded);
    assert_eq!(meta.kind, Some(12));
    assert_eq!(
        meta.buttons,
        "<button>Open https://example.org</button>\n<button>Confirm a\0b</button>\n"
    );
    let db = open_database(Path::new(":memory:")).await.unwrap();
    let mut payload = serde_json::json!({"id":1,"formatted":{"text":"contact","entities":[]},"timestamp":120,"outgoing":false,"is_service":false,"pinned":false});
    for id in [1, 2] {
        payload["id"] = id.into();
        if id == 2 {
            payload["filter_meta"] = serde_json::to_value(&meta).unwrap();
        }
        db.execute("INSERT INTO deleted_messages(account_id,chat_id,message_id,payload,saved_at) VALUES(1,9,?,?,0)",params![id,payload.to_string()]).await.unwrap();
    }
    let loaded = load_deleted(&db, 1, 9, Path::new(".")).await.unwrap();
    assert_eq!(loaded.len(), 2);
    assert_eq!(loaded[0].filter_meta, MessageMeta::default());
    assert_eq!(loaded[1].filter_meta, meta);
    assert_eq!(StoredMessage::from_message(&loaded[1]).filter_meta, meta);
}

#[cfg(test)]
#[tokio::test]
async fn local_filters_sqlite_preserves_history() {
    use super::{
        filter_store,
        filters::{Change, Rule},
    };
    let db = open_database(Path::new(":memory:")).await.unwrap();
    db.execute("INSERT INTO deleted_messages(account_id,chat_id,message_id,payload,saved_at) VALUES(1,2,3,'original',4)", ()).await.unwrap();
    let rule = Rule {
        text: "example".into(),
        excluded: [-42].into(),
        ..Default::default()
    };
    let mut rows = filter_store::change(&db, Change::Save(rule)).await.unwrap();
    let mut rule = rows.pop().unwrap();
    assert_eq!(rule.id.len(), 16);
    assert!(rule.excluded.contains(&-42));
    rule.text.clear();
    assert!(
        filter_store::change(&db, Change::Save(rule.clone()))
            .await
            .is_err()
    );
    assert_eq!(filter_store::load(&db).await.unwrap()[0].text, "example");
    rule.text = "updated".into();
    rule.excluded.clear();
    let rows = filter_store::change(&db, Change::Save(rule.clone()))
        .await
        .unwrap();
    assert_eq!(rows, vec![rule.clone()]);
    let batch = |before: Vec<Rule>, after: Vec<Rule>| Change::Replace { before, after };
    let mut invalid = rule.clone();
    invalid.text = "(".into();
    assert!(
        filter_store::change(&db, batch(rows.clone(), vec![invalid]))
            .await
            .is_err()
    );
    assert!(
        filter_store::change(&db, batch(vec![], vec![]))
            .await
            .is_err()
    );
    assert_eq!(filter_store::load(&db).await.unwrap(), rows);
    let mut scoped = rule.clone();
    scoped.dialog = Some(-33);
    scoped.excluded.clear();
    let updated = filter_store::change(&db, batch(rows, vec![scoped.clone()]))
        .await
        .unwrap();
    assert_eq!(updated, vec![scoped]);
    assert!(
        filter_store::change(&db, batch(updated, vec![]))
            .await
            .unwrap()
            .is_empty()
    );
    filter_store::change(&db, Change::Save(rule.clone()))
        .await
        .unwrap();
    assert!(
        filter_store::change(&db, Change::Delete(rule.id))
            .await
            .unwrap()
            .is_empty()
    );
    let mut rows = db
        .query("SELECT payload FROM deleted_messages", ())
        .await
        .unwrap();
    assert_eq!(
        rows.next()
            .await
            .unwrap()
            .unwrap()
            .get::<String>(0)
            .unwrap(),
        "original"
    );
}

#[cfg(test)]
#[tokio::test]
async fn clearing_deleted_messages_is_scoped_to_the_account_and_chat() {
    let mut db = open_database(Path::new(":memory:")).await.unwrap();
    for (account, chat) in [(1, 2), (1, 3), (9, 2)] {
        db.execute(
            "INSERT INTO deleted_messages(account_id,chat_id,message_id,payload,saved_at) VALUES(?1,?2,3,'test',4)",
            params![account, chat],
        ).await.unwrap();
        db.execute(
            "INSERT INTO local_media(account_id,chat_id,message_id,media_id,bytes,updated_at) VALUES(?1,?2,3,4,5,6)",
            params![account, chat],
        ).await.unwrap();
    }
    let media = std::env::temp_dir().join(format!("rayugram-test-{}", uuid::Uuid::new_v4()));
    process(
        &mut db,
        &media,
        Command::ClearDeleted {
            account_id: 1,
            chat_id: 2,
        },
        &mut None,
        &egui::Context::default(),
    )
    .await
    .unwrap();
    for table in ["deleted_messages", "local_media"] {
        let mut rows = db
            .query(
                &format!("SELECT account_id,chat_id FROM {table} ORDER BY account_id"),
                (),
            )
            .await
            .unwrap();
        let mut remaining = Vec::new();
        while let Some(row) = rows.next().await.unwrap() {
            remaining.push((row.get::<i64>(0).unwrap(), row.get::<i64>(1).unwrap()));
        }
        assert_eq!(remaining, [(1, 3), (9, 2)]);
    }
}

async fn process(
    connection: &mut Connection,
    media_dir: &Path,
    command: Command,
    events: &mut Option<(
        mpsc::SyncSender<LocalHistoryEvent>,
        tokio_mpsc::Sender<Event>,
    )>,
    context: &egui::Context,
) -> libsql::Result<()> {
    match command {
        Command::Filter(change) => {
            let result = super::filter_store::change(connection, change).await;
            if let Some((sender, _)) = events {
                let _ = sender.send(LocalHistoryEvent::Filters(result));
                context.request_repaint();
            }
        }
        Command::SaveDeleted {
            account_id,
            chat_id,
            message,
        } => {
            let topic_id = message
                .reply_to
                .as_ref()
                .and_then(|reply| reply.top_message_id)
                .unwrap_or_default();
            let payload = serde_json::to_string(&message)
                .map_err(|error| libsql::Error::ToSqlConversionFailure(Box::new(error)))?;
            connection
                .execute(
                    "INSERT OR REPLACE INTO deleted_messages
                    (account_id, chat_id, message_id, topic_id, payload, saved_at)
                    VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        account_id,
                        chat_id,
                        message.id,
                        topic_id,
                        payload,
                        unix_time()
                    ],
                )
                .await?;
        }
        Command::ImportEdits { account_id, path, private } => {
            let counts = ayu_edits::import(connection, account_id, &path, private.as_ref()).await;
            if let Some((sender, _)) = events {
                send_local(sender, LocalHistoryEvent::EditsImported {
                    account_id, counts: counts.map_err(|_| ()),
                }, context);
            }
        }
        Command::RevisionKeys { account_id, chat_id, result } => {
            let keys = ayu_edits::keys(connection, account_id, chat_id).await;
            let _ = result.try_send(keys.map_err(|_| ()));
            context.request_repaint();
        }
        Command::Revisions {
            imported,
            account_id,
            chat_id,
            message_id,
            before,
            result,
        } => {
            let page = if let Some(key) = imported.filter(|key| key.message == message_id) {
                ayu_edits::page(connection, account_id, chat_id, key, before).await
            } else {
                revision_page(connection, account_id, chat_id, message_id, before).await
            };
            // The owner of the receiver is the exact pane that requested the
            // page. Closing it or switching accounts drops the result.
            let _ = result.try_send(page.map_err(|_| ()));
            context.request_repaint();
        }
        Command::SaveRevision {
            account_id,
            chat_id,
            message_id,
            revision,
        } => {
            let payload = serde_json::to_string(&revision)
                .map_err(|error| libsql::Error::ToSqlConversionFailure(Box::new(error)))?;
            connection
                .execute(
                    "INSERT OR IGNORE INTO edited_messages
                    (account_id, chat_id, message_id, payload, saved_at)
                    VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![account_id, chat_id, message_id, payload, revision.saved_at],
                )
                .await?;
        }
        Command::Load {
            account_id,
            chat_id,
        } => {
            let messages = load_deleted(connection, account_id, chat_id, media_dir).await?;
            let revisions = revision_ids(connection, account_id, chat_id).await?;
            if let Some((sender, _)) = events {
                send_local(
                    sender,
                    LocalHistoryEvent::Loaded {
                        account_id,
                        chat_id,
                        messages,
                        revisions,
                    },
                    context,
                );
            }
        }
        Command::StoreMedia {
            account_id,
            chat_id,
            message_id,
            media_id,
            bytes,
            ..
        } => {
            if bytes.is_empty() || bytes.len() > MAX_LOCAL_MEDIA_BYTES {
                return Ok(());
            }
            let path = media_path(media_dir, account_id, chat_id, message_id, media_id);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(io_error)?;
            }
            write_atomic(&path, &bytes).map_err(io_error)?;
            let size = bytes.len() as i64;
            connection
                .execute(
                    "INSERT OR REPLACE INTO local_media
                    (account_id, chat_id, message_id, media_id, bytes, updated_at)
                    VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![account_id, chat_id, message_id, media_id, size, unix_time()],
                )
                .await?;
            prune_media(connection, media_dir, account_id).await?;
        }
        Command::LoadMedia {
            account_id,
            chat_id,
            message_id,
            media_id,
            kind,
            thumbnail_only,
        } => {
            if let Some((_, sender)) = events {
                let path = media_path(media_dir, account_id, chat_id, message_id, media_id);
                let result = read_limited(&path, MAX_LOCAL_MEDIA_BYTES).and_then(|bytes| {
                    crate::media::decode(
                        &bytes,
                        if thumbnail_only {
                            MediaKind::Photo
                        } else {
                            kind
                        },
                    )
                });
                let event = match result {
                    Some(decoded) => Event::MediaLoaded {
                        chat_id,
                        message_id,
                        media_id,
                        bytes: Vec::new(),
                        decoded,
                        preview: false,
                    },
                    None => Event::MediaFailed {
                        chat_id,
                        message_id,
                        media_id,
                        error: "Сохранённое вложение недоступно".into(),
                    },
                };
                let _ = sender.send(event).await;
                context.request_repaint();
            }
        }
        Command::ClearDeleted {
            account_id,
            chat_id,
        } => {
            let transaction = connection.transaction().await?;
            let mut rows = transaction.query(
                "SELECT message_id, media_id FROM local_media WHERE account_id = ?1 AND chat_id = ?2",
                params![account_id, chat_id],
            ).await?;
            let mut paths = Vec::new();
            while let Some(row) = rows.next().await? {
                paths.push(media_path(
                    media_dir,
                    account_id,
                    chat_id,
                    row.get(0)?,
                    row.get(1)?,
                ));
            }
            drop(rows);
            transaction
                .execute(
                    "DELETE FROM deleted_messages WHERE account_id = ?1 AND chat_id = ?2",
                    params![account_id, chat_id],
                )
                .await?;
            transaction
                .execute(
                    "DELETE FROM local_media WHERE account_id = ?1 AND chat_id = ?2",
                    params![account_id, chat_id],
                )
                .await?;
            transaction.commit().await?;
            for path in paths {
                let _ = fs::remove_file(path);
            }
            if let Some((local, _)) = events {
                send_local(
                    local,
                    LocalHistoryEvent::DeletedCleared {
                        account_id,
                        chat_id,
                    },
                    context,
                );
            }
        }
        Command::ClearAccount(account_id) => {
            let transaction = connection.transaction().await?;
            transaction
                .execute(
                    "DELETE FROM deleted_messages WHERE account_id = ?1",
                    [account_id],
                )
                .await?;
            transaction
                .execute(
                    "DELETE FROM imported_edits WHERE account_id = ?1",
                    [account_id],
                )
                .await?;
            transaction
                .execute(
                    "DELETE FROM edited_messages WHERE account_id = ?1",
                    [account_id],
                )
                .await?;
            transaction
                .execute(
                    "DELETE FROM local_media WHERE account_id = ?1",
                    [account_id],
                )
                .await?;
            transaction.commit().await?;
            let directory = media_dir.join(account_id.to_string());
            if directory.starts_with(media_dir) && directory.is_dir() {
                let _ = fs::remove_dir_all(directory);
            }
        }
        Command::Shutdown => {}
    }
    Ok(())
}

async fn load_deleted(
    connection: &Connection,
    account_id: i64,
    chat_id: i64,
    media_dir: &Path,
) -> libsql::Result<Vec<Message>> {
    let statement = connection
        .prepare(
            "SELECT payload FROM deleted_messages
        WHERE account_id = ?1 AND chat_id = ?2
        ORDER BY message_id DESC LIMIT ?3",
        )
        .await?;
    let mut payloads = statement
        .query(params![account_id, chat_id, MAX_LOCAL_MESSAGES as i64])
        .await?;
    let mut result = Vec::new();
    while let Some(payload) = payloads.next().await? {
        let payload = payload.get::<String>(0)?;
        if let Ok(message) = serde_json::from_str::<StoredMessage>(&payload)
            && message.formatted.validate().is_ok()
        {
            result.push(message.into_message(account_id, chat_id, media_dir));
        }
    }
    result.reverse();
    Ok(result)
}

#[cfg(test)]
#[tokio::test]
async fn revision_pages_are_scoped_and_keep_the_capture_time_across_gaps_and_duplicates() {
    let mut db = open_database(Path::new(":memory:")).await.unwrap();
    let ctx = egui::Context::default();
    let mut row = MessageRevision::capture(&crate::app::history_test_message(7));
    row.sender_id = Some(-1000000000080);
    row.post_author = Some("Редактор".into());
    row.saved_at = 15000;
    for n in 1..=56 {
        row.formatted = TextWithEntities::plain(format!("Текст {n}"));
        process(
            &mut db,
            Path::new("."),
            Command::SaveRevision {
                account_id: 3,
                chat_id: -88,
                message_id: 7,
                revision: row.clone(),
            },
            &mut None,
            &ctx,
        )
        .await
        .unwrap();
    }
    row.saved_at += 100;
    for (account_id, chat_id, message_id) in [(3, -88, 7), (4, -88, 7), (3, -87, 7), (3, -88, 8)] {
        process(
            &mut db,
            Path::new("."),
            Command::SaveRevision {
                account_id,
                chat_id,
                message_id,
                revision: row.clone(),
            },
            &mut None,
            &ctx,
        )
        .await
        .unwrap();
    }
    assert_eq!(revision_ids(&db, 3, -88).await.unwrap(), [7, 8]);
    let mut cursor = None;
    let mut seen = Vec::new();
    for size in [20, 30, 6] {
        let page = revision_page(&db, 3, -88, 7, cursor).await.unwrap();
        assert_eq!(page.rows.len(), size);
        cursor = page.before;
        for (_, old) in page.rows {
            assert_eq!(old.saved_at, 15000);
            assert_eq!(old.post_author.as_deref(), Some("Редактор"));
            seen.push(old.formatted.text);
        }
    }
    assert_eq!(cursor, None);
    assert_eq!(
        seen,
        (1..=56)
            .rev()
            .map(|n| format!("Текст {n}"))
            .collect::<Vec<_>>()
    );

    let legacy = r#"{"formatted":{"text":"Первая","entities":[]},"timestamp":1,"edit_date":null}"#;
    for i in 0..=20 {
        let payload = if i == 0 {
            legacy.into()
        } else {
            format!("invalid {i}")
        };
        db.execute("INSERT INTO edited_messages(account_id,chat_id,message_id,payload,saved_at) VALUES(1,2,3,?1,4)",params![payload]).await.unwrap();
    }
    let bad = revision_page(&db, 1, 2, 3, None).await.unwrap();
    assert!(bad.rows.is_empty() && bad.before.is_some());
    let page = revision_page(&db, 1, 2, 3, bad.before).await.unwrap();
    assert_eq!(page.rows[0].1.formatted.text, "Первая");
    assert_eq!(page.rows[0].1.saved_at, 4);
    assert!(page.before.is_none());
}

async fn revision_ids(
    connection: &Connection,
    account_id: i64,
    chat_id: i64,
) -> libsql::Result<Vec<i32>> {
    // The edit menu only needs existence. This uses edited_lookup without
    // reading message bodies, even if a busy channel has many thousands.
    let mut rows = connection
        .query(
            "SELECT DISTINCT message_id FROM edited_messages WHERE account_id=?1 AND chat_id=?2",
            params![account_id, chat_id],
        )
        .await?;
    let mut ids = Vec::new();
    while let Some(row) = rows.next().await? {
        ids.push(row.get(0)?);
    }
    Ok(ids)
}

async fn revision_page(
    connection: &Connection,
    account_id: i64,
    chat_id: i64,
    message_id: i32,
    before: Option<i64>,
) -> libsql::Result<RevisionPage> {
    // MessageHistory::InnerWidget::preloadMore
    let limit = if before.is_none() { 20 } else { 30 };
    let rows = connection
        .query(
            "SELECT id, payload, saved_at FROM edited_messages
         WHERE account_id=?1 AND chat_id=?2 AND message_id=?3 AND id<?4
         ORDER BY id DESC LIMIT ?5",
            params![
                account_id,
                chat_id,
                message_id,
                before.unwrap_or(i64::MAX),
                limit + 1
            ],
        )
        .await?;
    revision_rows(rows, limit).await
}

async fn revision_rows(mut rows: libsql::Rows, limit: i32) -> libsql::Result<RevisionPage> {
    let mut page = RevisionPage {
        rows: Vec::with_capacity(limit as usize),
        before: None,
    };
    let mut cursor = None;
    let mut n = 0;
    while let Some(row) = rows.next().await? {
        if n == limit {
            page.before = cursor;
            break;
        }
        let id = row.get::<i64>(0)?;
        cursor = Some(id);
        n += 1;
        let payload = row.get::<String>(1)?;
        if let Ok(mut revision) = serde_json::from_str::<MessageRevision>(&payload)
            && !revision.formatted.text.is_empty()
            && revision.formatted.validate().is_ok()
        {
            revision.saved_at = row.get(2)?;
            page.rows.push((id, revision));
        }
    }
    Ok(page)
}

async fn prune_media(
    connection: &Connection,
    media_dir: &Path,
    account_id: i64,
) -> libsql::Result<()> {
    let mut rows = connection
        .query(
            "SELECT COALESCE(SUM(bytes), 0) FROM local_media WHERE account_id = ?1",
            [account_id],
        )
        .await?;
    let total = rows.next().await?.map_or(Ok(0), |row| row.get::<i64>(0))?;
    if total <= MAX_ACCOUNT_MEDIA_BYTES {
        return Ok(());
    }
    let mut rows = connection
        .query(
            "SELECT chat_id, message_id, media_id, bytes FROM local_media
            WHERE account_id = ?1 ORDER BY updated_at ASC",
            [account_id],
        )
        .await?;
    let mut candidates = Vec::new();
    while let Some(row) = rows.next().await? {
        candidates.push((
            row.get::<i64>(0)?,
            row.get::<i32>(1)?,
            row.get::<i64>(2)?,
            row.get::<i64>(3)?,
        ));
    }
    let mut released = 0;
    for (chat_id, message_id, media_id, bytes) in candidates {
        connection
            .execute(
                "DELETE FROM local_media
                WHERE account_id = ?1 AND chat_id = ?2 AND message_id = ?3 AND media_id = ?4",
                params![account_id, chat_id, message_id, media_id],
            )
            .await?;
        let _ = fs::remove_file(media_path(
            media_dir, account_id, chat_id, message_id, media_id,
        ));
        released += bytes;
        if total - released <= MAX_ACCOUNT_MEDIA_BYTES {
            break;
        }
    }
    Ok(())
}

fn media_path(
    media_dir: &Path,
    account_id: i64,
    chat_id: i64,
    message_id: i32,
    media_id: i64,
) -> PathBuf {
    media_dir
        .join(account_id.to_string())
        .join(chat_id.to_string())
        .join(format!("{message_id}-{media_id}.bin"))
}

fn read_limited(path: &Path, limit: usize) -> Option<Vec<u8>> {
    let file = fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    if size > limit as u64 {
        return None;
    }
    let mut bytes = Vec::with_capacity(size as usize);
    file.take(limit as u64 + 1).read_to_end(&mut bytes).ok()?;
    (!bytes.is_empty() && bytes.len() <= limit).then_some(bytes)
}

fn send_local(
    sender: &mpsc::SyncSender<LocalHistoryEvent>,
    event: LocalHistoryEvent,
    context: &egui::Context,
) {
    let _ = sender.try_send(event);
    context.request_repaint();
}

fn unix_time() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs() as i64)
}

fn io_error(error: impl std::fmt::Display) -> libsql::Error {
    libsql::Error::ToSqlConversionFailure(Box::new(std::io::Error::other(error.to_string())))
}

#[test]
fn table_metadata_roundtrips_in_local_history_and_old_messages_remain_readable(){
    use crate::text::{tables::{Cell,Table},offsets::Utf16Range};
    let table=Table{range:Utf16Range::new(0,3),bordered:true,rows:vec![vec![
        Cell{range:Utf16Range::new(0,1),..Default::default()},
        Cell{range:Utf16Range::new(2,1),..Default::default()},
    ]],..Default::default()};
    let message=Message{formatted:TextWithEntities::plain("A\tБ"),rich_tables:Some(vec![table].into()),..Default::default()};
    let mut json=serde_json::to_value(StoredMessage::from_message(&message)).unwrap();
    let read=|v|serde_json::from_value::<StoredMessage>(v).unwrap().into_message(1,2,Path::new("."));
    assert_eq!(read(json.clone()).rich_tables,message.rich_tables);
    json.as_object_mut().unwrap().remove("rich_tables");
    let old=read(json);
    assert_eq!(old.formatted,message.formatted);
    assert!(old.rich_tables.is_none());
}

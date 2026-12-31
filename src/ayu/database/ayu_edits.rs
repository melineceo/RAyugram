//! Optional read-only migration of AyuGram Desktop's EditedMessage table.
//! The source stores unsigned bare sender ids and uses the same negative
//! dialog id namespace for basic groups and channels. Never manufacture a
//! Bot API dialog id from it or associate an edit by message number alone.
use super::{MessageRevision, RevisionPage, revision_rows};
use crate::ayu::filters::ayu_id;
use grammers_tl_types::{Deserializable, enums::MessageEntity};
use libsql::{Connection, OpenFlags, Row, params};
use std::{collections::HashSet, path::Path, time::Duration};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Key {
    pub message: i32,
    pub posted: i64,
    pub author: i64,
}

impl Key {
    pub(crate) fn of(chat: i64, message: &crate::model::Message) -> Self {
        Self {
            message: message.id,
            posted: message.timestamp,
            author: ayu_id(message.sender_id.unwrap_or(chat)).saturating_abs(),
        }
    }
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub(crate) struct Counts {
    pub added: u64,
    pub skipped: u64,
}

pub(crate) struct Keys {
    pub local: Vec<i32>,
    pub imported: HashSet<Key>,
}

pub(super) async fn keys(db: &Connection, account: i64, chat: i64) -> libsql::Result<Keys> {
    let mut rows = db
        .query(
            "SELECT DISTINCT message_id,posted_at,author FROM imported_edits
         WHERE account_id=?1 AND dialog_id=?2",
            params![account, ayu_id(chat)],
        )
        .await?;
    let mut imported = HashSet::new();
    while let Some(row) = rows.next().await? {
        imported.insert(Key {
            message: row.get(0)?,
            posted: row.get(1)?,
            author: row.get(2)?,
        });
    }
    Ok(Keys {
        local: super::revision_ids(db, account, chat).await?,
        imported,
    })
}

fn entities(data: &[u8]) -> Option<Vec<MessageEntity>> {
    if data.is_empty() {
        return Some(Vec::new());
    }
    // AyuMapper::serializeTextWithEntities writes a boxed TL vector.
    // Reject unreasonable counts before a decoder can reserve any memory.
    if !data.starts_with(&0x1cb5c415_u32.to_le_bytes()) {
        return None;
    }
    let count = u32::from_le_bytes(data.get(4..8)?.try_into().ok()?) as usize;
    if count > 4096 || count > (data.len() - 8) / 12 {
        return None;
    }
    Vec::from_bytes(data).ok()
}

fn decode(
    row: &Row,
    account: i64,
    private: Option<&HashSet<i64>>,
) -> Option<(i64, Key, MessageRevision)> {
    let dialog: i64 = row.get(0).ok()?;
    let key = Key {
        message: i32::try_from(row.get::<i64>(1).ok()?).ok()?,
        posted: row.get(2).ok()?,
        author: row.get(3).ok()?,
    };
    let flags: i64 = row.get(4).ok()?;
    let saved_at: i64 = row.get(6).ok()?;
    if dialog == 0
        || key.message <= 0
        || key.posted <= 0
        || key.author <= 0
        || key.posted > i32::MAX as i64
        || saved_at <= 0
        || saved_at > i32::MAX as i64
        || flags & 0x00200000 != 0
        || (key.author == account && flags & 0x4000 == 0)
        || (dialog > 0 && private.is_some_and(|ids| !ids.contains(&dialog)))
    {
        return None;
    }
    let text: String = row.get(7).ok()?;
    if text.is_empty() || text.contains('\0') {
        return None;
    }
    let data: Vec<u8> = row.get(8).ok()?;
    let formatted = crate::telegram::entities::from_tl(&text, &entities(&data)?);
    formatted.validate().ok()?;
    let edit_date = if flags & 0x8000 != 0 {
        let date: i64 = row.get(5).ok()?;
        if date <= 0 || date > i32::MAX as i64 {
            return None;
        }
        Some(date)
    } else {
        // AyuGram stores "now" in editDate even on an unedited original.
        None
    };
    Some((
        dialog,
        key,
        MessageRevision {
            formatted,
            timestamp: key.posted,
            edit_date,
            saved_at,
            // The matching live message supplies the typed sender id.
            sender_id: None,
            post_author: None,
        },
    ))
}

// No session, deleted message, peer, media path or other account table
// participates in the import. No ATTACH: the two handles have different
// access rights and a failed read rolls back all destination writes.
pub(super) async fn import(
    db: &Connection,
    account: i64,
    path: &Path,
    private: Option<&HashSet<i64>>,
) -> libsql::Result<Counts> {
    let source = libsql::Builder::new_local(path)
        .flags(OpenFlags::SQLITE_OPEN_READ_ONLY)
        .build()
        .await?
        .connect()?;
    source.busy_timeout(Duration::from_secs(2))?;
    source
        .execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;")
        .await?;
    let read = source.transaction().await?;
    let mut schema = read
        .query(
            "SELECT 1 FROM main.sqlite_schema WHERE type='table'
        AND name='EditedMessage' AND rootpage>0",
            (),
        )
        .await?;
    if account <= 0 || schema.next().await?.is_none() {
        return Err(libsql::Error::InvalidColumnName("EditedMessage".into()));
    }
    drop(schema);
    let mut records = read.query(
        "SELECT dialogId,messageId,date,fromId,flags,editDate,entityCreateDate,text,
                COALESCE(textEntities,x'') FROM main.EditedMessage
         WHERE userId=?1 AND abs(dialogId)=peerId
           AND typeof(text)='text' AND length(CAST(text AS BLOB)) BETWEEN 1 AND 262144
           AND (textEntities IS NULL OR (typeof(textEntities)='blob' AND length(textEntities)<=1048576))
         ORDER BY fakeId", [account]).await?;
    let mut counts = Counts::default();
    let write = db.transaction().await?;
    let insert = write
        .prepare(
            "INSERT OR IGNORE INTO imported_edits
        (account_id,dialog_id,message_id,posted_at,author,payload,saved_at)
        VALUES (?1,?2,?3,?4,?5,?6,?7)",
        )
        .await?;
    while let Some(row) = records.next().await? {
        let Some((dialog, key, revision)) = decode(&row, account, private) else {
            counts.skipped += 1;
            continue;
        };
        let payload = serde_json::to_string(&revision)
            .map_err(|e| libsql::Error::ToSqlConversionFailure(Box::new(e)))?;
        let n = insert
            .execute(params![
                account,
                dialog,
                key.message,
                key.posted,
                key.author,
                payload,
                revision.saved_at
            ])
            .await?;
        // The local libsql backend does not reset statements on execute.
        // Without this SQLite reuses the first row's bindings.
        insert.reset();
        counts.added += n as u64;
        counts.skipped += u64::from(n == 0);
    }
    drop(insert);
    drop(records);
    read.commit().await?;
    write.commit().await?;
    Ok(counts)
}

pub(super) async fn page(
    db: &Connection,
    account: i64,
    chat: i64,
    key: Key,
    before: Option<i64>,
) -> libsql::Result<RevisionPage> {
    let limit = if before.is_none() { 20 } else { 30 };
    // Only pay the sorting cost for a single selected message with an actual
    // match. If both clients saw the same edit, prefer the native signature.
    let rows = db
        .query(
            "WITH versions AS (
            SELECT id,payload,saved_at,0 AS source FROM edited_messages
             WHERE account_id=?1 AND chat_id=?2 AND message_id=?3 AND json_valid(payload)
            UNION ALL
            SELECT id,payload,saved_at,1 FROM imported_edits
             WHERE account_id=?1 AND dialog_id=?4 AND message_id=?3
               AND posted_at=?5 AND author=?6 AND json_valid(payload)
        ), copies AS (
            SELECT *,row_number() OVER (
                PARTITION BY json_extract(payload,'$.formatted'),json_extract(payload,'$.edit_date')
                ORDER BY source,id) AS copy FROM versions
        ), numbered AS (
            SELECT row_number() OVER (ORDER BY saved_at,source DESC,id) AS pos,payload,saved_at
            FROM copies WHERE copy=1
        ) SELECT pos,payload,saved_at FROM numbered WHERE pos<?7 ORDER BY pos DESC LIMIT ?8",
            params![
                account,
                chat,
                key.message,
                ayu_id(chat),
                key.posted,
                key.author,
                before.unwrap_or(i64::MAX),
                limit + 1
            ],
        )
        .await?;
    revision_rows(rows, limit).await
}

#[cfg(test)]
mod tests;

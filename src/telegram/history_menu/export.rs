//! Single-conversation export. Keep the file policy and progress shared
//! between the native export panel and the account's Telegram worker.
mod attachments;
mod html;
mod network;
mod output;
mod record;
mod session;
pub(in crate::telegram) use session::Session;
#[cfg(test)]
mod tests;

use anyhow::{Result, ensure};
use grammers_session::types::{PeerId, PeerKind};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

pub(super) use network::run;
pub(crate) const MB: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Format {
    #[default]
    Html,
    Json,
    Both,
}

impl Format {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Html => "HTML",
            Self::Json => "JSON",
            Self::Both => "Оба",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Kind {
    Photo,
    Video,
    Voice,
    Round,
    Sticker,
    Gif,
    File,
}

impl Kind {
    pub(crate) const ALL: [Self; 7] = [
        Self::Photo,
        Self::Video,
        Self::Voice,
        Self::Round,
        Self::Sticker,
        Self::Gif,
        Self::File,
    ];
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Photo => "Фотографии",
            Self::Video => "Видеозаписи",
            Self::Voice => "Голосовые сообщения",
            Self::Round => "Видеосообщения",
            Self::Sticker => "Стикеры",
            Self::Gif => "GIF",
            Self::File => "Файлы",
        }
    }
    fn folder(self) -> &'static str {
        match self {
            Self::Photo => "photos",
            Self::Video => "video_files",
            Self::Voice => "voice_messages",
            Self::Round => "round_video_messages",
            Self::Sticker => "stickers",
            Self::Gif => "animations",
            Self::File => "files",
        }
    }
}

/// Export::View::SizeLimitByIndex. Only the first ten steps are 1 MiB apart.
pub(crate) fn size_mb(index: u8) -> u64 {
    let n = u64::from(index.min(99)) + 1;
    match n {
        1..=10 => n,
        11..=30 => 10 + (n - 10) * 2,
        31..=40 => 50 + (n - 30) * 5,
        41..=60 => 100 + (n - 40) * 10,
        61..=70 => 300 + (n - 60) * 20,
        71..=80 => 500 + (n - 70) * 50,
        81..=90 => 1000 + (n - 80) * 100,
        _ => 2000 + (n - 90) * 200,
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct Options {
    pub folder: PathBuf,
    pub format: Format,
    pub media: [bool; 7],
    pub size: u8,
    pub from: Option<i64>,
    pub till: Option<i64>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            folder: crate::config::DownloadFolder::Default
                .directory()
                .unwrap_or_default(),
            format: Format::Html,
            media: [true, false, false, false, false, false, false],
            size: 7,
            from: None,
            till: None,
        }
    }
}

impl Options {
    pub(crate) fn max_bytes(&self) -> u64 {
        size_mb(self.size) * MB
    }
    fn contains(&self, date: i32) -> bool {
        self.from.is_none_or(|t| i64::from(date) >= t)
            && self.till.is_none_or(|t| i64::from(date) < t)
    }
    fn validate(&self) -> Result<()> {
        ensure!(self.folder.is_absolute(), "Выберите папку для экспорта.");
        ensure!(
            self.from.zip(self.till).is_none_or(|(a, b)| a < b),
            "Проверьте даты экспорта."
        );
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Dialog {
    pub account: i64,
    pub generation: u64,
    pub chat: i64,
    pub title: String,
    pub kind: &'static str,
    pub topic: Option<i32>,
}

impl Dialog {
    pub(crate) fn new(
        account: i64,
        generation: u64,
        chat: &crate::model::Chat,
        title: String,
        topic: Option<i32>,
    ) -> Self {
        let public = chat.username.as_ref().is_some_and(|v| !v.is_empty());
        let kind = match chat.id {
            id if id == account => "saved_messages",
            1271266957 => "replies",
            489000 => "verification_codes",
            id if id > 0 && chat.bot => "bot_chat",
            id if id > 0 => "personal_chat",
            id if PeerId::from_bot_api_dialog_id(id)
                .is_some_and(|p| p.kind() == PeerKind::Chat) =>
            {
                "private_group"
            }
            _ if chat.broadcast => {
                if public {
                    "public_channel"
                } else {
                    "private_channel"
                }
            }
            _ if public => "public_supergroup",
            _ => "private_supergroup",
        };
        Self {
            account,
            generation,
            chat: chat.id,
            title,
            kind,
            topic,
        }
    }
    pub(crate) fn matches(&self, account: i64, generation: u64, chat: i64) -> bool {
        self.account == account
            && self.generation == generation
            && self.chat == chat
            && account > 0
            && !matches!(chat, 0 | 489000 | 1271266957)
    }
}

// One skip action belongs to a single file. A thumbnail, another
// dialog split and a migrated message can all share the same message id.
#[derive(Clone, Debug)]
pub(crate) struct FileProgress {
    pub id: String,
    pub name: String,
    pub bytes: u64,
    pub total: u64,
    pub skip: Arc<tokio::sync::Notify>,
}

#[derive(Clone, Default, Debug)]
pub(crate) struct Progress {
    pub messages: usize,
    pub total: Option<usize>,
    pub files: usize,
    pub bytes: u64,
    pub file: Option<FileProgress>,
}

#[derive(Debug, Default)]
pub(crate) struct Control {
    progress: Mutex<Progress>,
    cancelled: AtomicBool,
    wake: tokio::sync::Notify,
}

impl Control {
    pub(crate) fn begin_file(&self, name: String, total: u64) -> Arc<tokio::sync::Notify> {
        let skip = Arc::new(tokio::sync::Notify::new());
        self.update(|p| {
            p.file = Some(FileProgress {
                id: uuid::Uuid::new_v4().to_string(),
                name,
                bytes: 0,
                total,
                skip: skip.clone(),
            })
        });
        skip
    }
    pub(crate) fn snapshot(&self) -> Progress {
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
    fn update(&self, f: impl FnOnce(&mut Progress)) {
        f(&mut self.progress.lock().unwrap_or_else(|e| e.into_inner()))
    }
    pub(crate) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.wake.notify_one();
    }
    pub(crate) fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
    fn check(&self) -> Result<()> {
        ensure!(!self.cancelled(), "Экспорт отменён.");
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Job {
    pub dialog: Dialog,
    pub options: Options,
    pub control: Arc<Control>,
}

#[derive(Clone, Debug)]
pub(crate) struct Done {
    pub path: PathBuf,
    pub messages: usize,
    pub files: usize,
    pub bytes: u64,
}

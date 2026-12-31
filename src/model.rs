use chrono::{DateTime, Datelike, Local, Weekday};
use serde::{Deserialize, Serialize};

use crate::{reactions::model::MessageReactions, text::entities::TextWithEntities};

pub const ARCHIVE_ROW_ID: i64 = i64::MIN;
pub const CHAT_PREVIEW_SIDE: usize = 16;

#[derive(Clone, Debug)]
pub struct ChatPreviewThumbnail {
    pub message_id: i32,
    pub play: bool,
    pub round: bool,
    pub pixels: std::sync::Arc<[u8]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChatKind {
    Archive,
    Private,
    Group,
    Channel,
    Saved,
}

impl ChatKind {
    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Archive => "архивированные чаты",
            Self::Private => "личный чат",
            Self::Group => "группа",
            Self::Channel => "канал",
            Self::Saved => "ваши сохранённые сообщения",
        }
    }
}

/// Local membership information. Never used as a message or sent to Telegram.
#[derive(Clone, Debug)]
pub struct JoinNotice {
    pub date: i64,
    pub text: String,
    pub link: Option<(i64, std::ops::Range<usize>)>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ChatPreviewText {
    #[serde(skip)]
    pub joined: Option<std::sync::Arc<JoinNotice>>,
    #[serde(skip)]
    pub join_service: bool,
    /// The group for this dialog's current top message, never a startup cache entry.
    #[serde(skip)]
    pub album_id: Option<i64>,
    pub service: bool,
    pub icon: Option<PreviewIcon>,
    pub forwarded: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reply_to_story: bool,
    /// A media label before a caption is colored only up to this UTF-8 offset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_end: Option<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spoilers: Vec<crate::text::offsets::Utf16Range>,
    /// Display-only spans in the folded, already redacted preview. No URL,
    /// mention data, original code block text or spoiler content is stored.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub formatting: Vec<crate::text::entities::Entity>,
}

impl ChatPreviewText {
    pub(crate) fn prepend_units(&mut self, count: usize) {
        for range in self
            .spoilers
            .iter_mut()
            .chain(self.formatting.iter_mut().map(|e| &mut e.range))
        {
            range.offset += count;
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum PreviewIcon {
    File,
    Audio,
    Contact,
    Location,
    Poll,
    Giveaway,
    VoiceCall,
    VideoCall,
}

/// Extra peer-list decorations. Only peer / document ids, never access hashes or media.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerMarks {
    #[serde(default)]
    pub inaccessible: bool,
    pub premium: bool,
    pub status: Option<(i64, Option<i32>)>,
    pub bot_icon: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked_community: Option<i64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub support: bool,
    #[serde(skip)]
    pub call_not_empty: bool,
    #[serde(skip)]
    pub subscribed: bool,
    #[serde(skip)]
    pub group_level: i32,
    /// Current session only. A price from an old dialog snapshot is never authoritative.
    #[serde(skip)]
    pub paid_messages: bool,
}

impl PeerMarks {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    Online { expires: i32 },
    Offline { was_online: i32 },
    Recently,
    LastWeek,
    LastMonth,
    Unknown,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Chat {
    pub id: i64,
    pub name_color: Option<PeerNameColor>,
    pub title: String,
    pub username: Option<String>,
    pub kind: ChatKind,
    pub preview: String,
    pub preview_style: ChatPreviewText,
    pub top_message: i32,
    pub preview_sender: Option<String>,
    pub preview_sender_id: Option<i64>,
    #[serde(skip)]
    pub preview_thumbnail: Option<ChatPreviewThumbnail>,
    pub timestamp: i64,
    pub unread: i32,
    pub outgoing: bool,
    pub pinned: bool,
    pub bot: bool,
    #[serde(default)]
    pub bot_has_main_app: bool,
    #[serde(default, skip_serializing_if = "PeerMarks::is_empty")]
    pub marks: PeerMarks,
    pub pin_order: Option<usize>,
    pub read_outbox_max_id: i32,
    pub verified: bool,
    pub scam: bool,
    pub fake: bool,
    // Visibility and timestamps can change while the client is closed.
    // They must never be restored from a serialized dialog snapshot.
    #[serde(skip)]
    pub presence: Option<Presence>,
    pub members_count: Option<i32>,
    /// Broadcast channel (upstream `ChannelData::isBroadcast`).
    pub broadcast: bool,
    /// Topic forum (upstream `displayAsForum`).
    pub forum: bool,
    pub community: bool,
    /// A channel's direct-messages inbox (`channel.monoforum`).
    pub direct_messages: bool,
    /// Raw channel.autotranslation, including channels the user cannot edit.
    #[serde(default)]
    pub auto_translation: bool,
}

impl Chat {
    /// The account can open its profile or receive a saved item before a
    /// Saved Messages dialog exists (including a brand new account).
    pub(crate) fn saved(account: &Account) -> Self {
        Self {
            id: account.id,
            title: "Избранное".into(),
            username: account.username.clone(),
            kind: ChatKind::Saved,
            name_color: None,
            preview: String::new(),
            preview_style: Default::default(),
            top_message: 0,
            preview_sender: None,
            preview_sender_id: None,
            preview_thumbnail: None,
            timestamp: 0,
            unread: 0,
            outgoing: false,
            pinned: false,
            bot: false,
            bot_has_main_app: false,
            marks: Default::default(),
            pin_order: None,
            read_outbox_max_id: 0,
            verified: false,
            scam: false,
            fake: false,
            presence: None,
            members_count: None,
            broadcast: false,
            forum: false,
            community: false,
            direct_messages: false,
            auto_translation: false,
        }
    }

    pub fn join_notice(&self) -> Option<&JoinNotice> {
        self.preview_style.joined.as_deref().filter(|notice| {
            self.top_message > 0 && !self.preview_style.join_service && notice.date >= self.timestamp
        })
    }

    pub fn dialog_timestamp(&self) -> i64 {
        self.join_notice().map_or(self.timestamp, |notice| notice.date)
    }

    /// HistoryItem::unread for server-side outbox items. Never mark an
    /// unsent local item as read just because its id is non-positive.
    pub fn outbox_read(&self, id: i32) -> bool {
        id > 0 && (id <= self.read_outbox_max_id
            || self.kind == ChatKind::Saved
            || (self.bot && !self.marks.support)
            || self.broadcast)
    }

    pub fn is_online(&self) -> bool {
        matches!(self.presence, Some(Presence::Online { expires })
            if !self.bot && i64::from(expires) > crate::telegram::clock::server_time())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HistoryDirection {
    Initial,
    Older,
    Newer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaKind {
    Photo,
    Gif,
    Video,
    Sticker,
    Audio,
    Document,
}

impl MediaKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Photo => "Фото",
            Self::Gif => "GIF",
            Self::Video => "Видео",
            Self::Sticker => "Стикер",
            Self::Audio => "Аудио",
            Self::Document => "Документ",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MediaPreview {
    pub id: i64,
    #[serde(default)]
    pub dc_id: Option<i32>,
    /// Telegram dimensions before the layout substitutes a placeholder size.
    #[serde(default)]
    pub resolution: Option<(u32, u32)>,
    pub kind: MediaKind,
    pub round: bool,
    #[serde(default)]
    pub media_unread: bool,
    pub width: u32,
    pub height: u32,
    pub duration: Option<f64>,
    #[serde(default)]
    pub voice_waveform: Option<Vec<u8>>,
    pub thumbnail_only: bool,
    #[serde(default)]
    pub archived: bool,
    pub spoiler: bool,
    /// Only the blurred inline thumbnail. Never persist it with the message.
    #[serde(skip)]
    pub blurred_thumbnail: Option<std::sync::Arc<image::RgbaImage>>,
    /// Live Telegram document for the sticker-set and favorites actions.
    /// Keep its access hash and file reference out of stored history.
    #[serde(skip)]
    pub sticker: Option<std::sync::Arc<crate::telegram::stickers::Item>>,
    /// The live music document carries both artist/title and the file reference.
    /// Do not put the access hash or file reference in saved messages or exports.
    #[serde(skip)]
    pub song: Option<std::sync::Arc<grammers_tl_types::enums::Document>>,
    pub ttl_seconds: Option<i32>,
    #[serde(default)]
    pub file_name: Option<String>,
    #[serde(default)]
    pub file_size: Option<u64>,
    #[serde(default)]
    pub mime_type: Option<String>,
    #[serde(default)]
    pub geo: Option<crate::media::presentation::geo::GeoPreview>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReplyTo {
    pub message_id: i32,
    pub peer_id: Option<i64>,
    pub top_message_id: Option<i32>,
    #[serde(default)]
    pub manual_quote: bool,
    pub quote_text: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quote_entities: Vec<crate::text::entities::Entity>,
}

#[derive(Clone, Debug)]
pub struct ReplyPreview {
    pub message: Message,
}

/// Link metadata belongs to the web page. Placement and size overrides
/// belong to the message and must survive updateWebPage.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WebPagePreview {
    pub id: i64,
    pub above: bool,
    pub force_small: Option<bool>,
    pub safe: bool,
    pub pending_until: Option<i32>,
    pub data: Option<WebPageContent>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WebPageContent {
    pub url: String,
    pub site: String,
    pub title: String,
    pub description: String,
    pub image: Option<MediaPreview>,
    /// An external video with a poster only. A Telegram document uses its own player.
    #[serde(default)]
    pub video_poster: bool,
    pub default_small: bool,
    pub has_large_media: bool,
}

impl WebPagePreview {
    pub fn compact(&self) -> bool {
        self.data.as_ref().is_some_and(|data| {
            data.image.is_some() && self.force_small.filter(|_| data.has_large_media).unwrap_or(data.default_small)
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ForwardedFrom {
    #[serde(default)]
    pub imported: bool,
    pub name: Option<String>,
    pub peer_id: Option<i64>,
    pub message_id: Option<i32>,
    #[serde(default)]
    pub saved_from_peer_id: Option<i64>,
    #[serde(default)]
    pub saved_from_message_id: Option<i32>,
    #[serde(default)]
    pub saved_from_sender_id: Option<i64>,
    #[serde(default)]
    pub saved_from_name: Option<String>,
    #[serde(default)]
    pub saved_out: bool,
    #[serde(default)]
    pub original_date: Option<i64>,
    #[serde(default)]
    pub saved_date: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MessageRevision {
    pub formatted: TextWithEntities,
    pub timestamp: i64,
    pub edit_date: Option<i64>,
    // The capture time lives in edited_messages.saved_at. Exclude it from
    // the payload so the existing unique index still deduplicates updates.
    #[serde(skip)]
    pub saved_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_author: Option<String>,
}

impl MessageRevision {
    pub(crate) fn capture(previous: &Message) -> Self {
        Self {
            formatted: previous.formatted.clone(),
            timestamp: previous.timestamp,
            edit_date: previous.edit_date,
            saved_at: chrono::Utc::now().timestamp(),
            sender_id: previous.sender_id,
            post_author: previous.post_author.clone(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MessageReplies {
    pub count: i32,
    #[serde(default)]
    pub unread: i32,
    #[serde(default)]
    pub comments: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent: Vec<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MessagePoll {
    pub answers: Vec<PollChoice>,
    pub total: Option<i32>,
    pub closed: bool,
    pub anonymous: bool,
    pub multiple: bool,
    pub quiz: bool,
    pub revoting_disabled: bool,
    #[serde(default)]
    pub hide_results_until_close: bool,
    #[serde(default)]
    pub creator: bool,
    #[serde(default)]
    pub open_answers: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PollChoice {
    pub option: Vec<u8>,
    pub title: String,
    pub voters: Option<i32>,
    pub chosen: bool,
    pub correct: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Checklist {
    pub items: Vec<ChecklistItem>,
    pub others_can_append: bool,
    pub others_can_complete: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChecklistItem {
    pub id: i32,
    pub title: String,
    pub done: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PeerNameColor {
    Palette(i32),
    Collectible { light: i32, dark: Option<i32> },
}

/// Only public message decorations, scoped to the active account and never persisted.
/// Keep the collectible slug with the icon so clicks don't have to resolve the
/// author via another request (a forwarded author may not be in dialogs).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuthorStatus {
    pub premium: bool,
    pub icon: Option<(i64, Option<i32>)>,
    pub collectible: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct MessageAuthor {
    pub name: String,
    pub color: Option<PeerNameColor>,
    pub status: Option<std::sync::Arc<AuthorStatus>>,
}

#[derive(Clone, Debug, Default)]
pub struct Message {
    pub topic_peer_id: Option<i64>,
    pub forum_topic_id: Option<i32>,
    pub filter_meta: crate::ayu::filters::MessageMeta,
    pub rich_tables: Option<std::sync::Arc<[crate::text::tables::Table]>>,
    pub keyboard: Option<std::sync::Arc<crate::telegram::bots::Keyboard>>,
    pub invoice: Option<std::sync::Arc<crate::telegram::store_settings::bot_payments::Invoice>>,
    pub no_forwards: bool,
    pub id: i32,
    pub sender: Option<String>,
    pub text: String,
    pub formatted: TextWithEntities,
    pub timestamp: i64,
    pub edit_date: Option<i64>,
    pub outgoing: bool,
    pub is_service: bool,
    pub service_reactions_allowed: bool,
    pub is_dice: bool,
    pub edit_forbidden: bool,
    pub call: Option<Box<crate::telegram::call_log::Call>>,
    pub pinned: bool,
    pub sender_id: Option<i64>,
    pub sender_name_color: Option<PeerNameColor>,
    pub sender_background_emoji: Option<i64>,
    pub sender_status: Option<std::sync::Arc<AuthorStatus>>,
    pub media: Option<MediaPreview>,
    pub web_page: Option<Box<WebPagePreview>>,
    pub views: Option<i32>,
    pub forwards: Option<i32>,
    pub grouped_id: Option<i64>,
    pub reply_to: Option<ReplyTo>,
    pub forwarded_from: Option<ForwardedFrom>,
    pub reactions: MessageReactions,
    pub local_deleted: bool,
    pub edit_hide: bool,
    pub ttl_period: Option<i32>,
    pub post_author: Option<String>,
    pub replies: Option<MessageReplies>,
    pub poll: Option<Box<MessagePoll>>,
    pub checklist: Option<Box<Checklist>>,
    pub giveaway: Option<Box<crate::telegram::giveaway::Giveaway>>,
    pub notice: Option<crate::telegram::giveaway::Notice>,
}

impl Message {
    /// Calls and giveaways keep a localized title in `text` for previews.
    /// This title is neither a Telegram caption nor user-authored text.
    pub(crate) fn text_is_card_title(&self) -> bool {
        self.call.is_some() || self.giveaway.is_some()
    }

    // History::newItemAdded / countStillUnreadLocal. A delivered scheduled
    // message can advance the inbox counter even on the outgoing side.
    pub(crate) fn counts_for_inbox(&self) -> bool {
        !self.outgoing || (self.id > 0 && self.filter_meta.from_scheduled)
    }

    /// The photo on a web page shares the image loader and texture cache
    /// with other attachments, but isn't a photo message or a gallery item.
    pub fn preview_media(&self) -> Option<&MediaPreview> {
        self.media.as_ref().or_else(|| self.web_page.as_ref()?.data.as_ref()?.image.as_ref())
    }

    pub fn preview_media_id(&self) -> Option<i64> {
        self.preview_media().map(|preview| preview.id)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Account {
    pub id: i64,
    pub name: String,
    pub username: Option<String>,
    pub premium: bool,
}

pub fn format_list_time(timestamp: i64, now: DateTime<Local>) -> String {
    let Some(date) = crate::telegram::clock::local_time(timestamp) else {
        return String::new();
    };
    let days = (now.date_naive() - date.date_naive()).num_days();
    // Ui::FormatDialogsDate keeps the time past midnight for 20 hours.
    if days == 0 || (now - date).num_seconds().unsigned_abs() < 20 * 3600 {
        date.format("%-H:%M").to_string()
    } else if days.unsigned_abs() < 7 {
        match date.weekday() {
            Weekday::Mon => "Пн",
            Weekday::Tue => "Вт",
            Weekday::Wed => "Ср",
            Weekday::Thu => "Чт",
            Weekday::Fri => "Пт",
            Weekday::Sat => "Сб",
            Weekday::Sun => "Вс",
        }
        .to_owned()
    } else {
        date.format("%d.%m.%Y").to_string()
    }
}

pub fn format_message_time(timestamp: i64) -> String {
    crate::telegram::clock::local_time(timestamp)
        .map(|date| date.format("%-H:%M").to_string())
        .unwrap_or_default()
}

pub(crate) fn short_month(month: i32) -> Option<&'static str> {
    const NAMES: [&str; 12] = [
        "янв", "фев", "мар", "апр", "мая", "июня", "июля", "авг", "сент", "окт", "нояб", "дек",
    ];
    month
        .checked_sub(1)
        .and_then(|m| NAMES.get(m as usize))
        .copied()
}

// ui/text/format_values.cpp: FormatDateTimeSavedFrom uses short local time,
// including for accounts that display seconds on ordinary messages.
pub(crate) fn format_saved_from(timestamp: i64, now: DateTime<Local>) -> String {
    let Some(date) = crate::telegram::clock::local_time(timestamp) else {
        return String::new();
    };
    let time = date.format("%-H:%M");
    let day = if date.date_naive() == now.date_naive() {
        String::from("сегодня")
    } else if Some(date.date_naive()) == now.date_naive().pred_opt() {
        String::from("вчера")
    } else if date.timestamp().abs_diff(now.timestamp()) < 365 * 86_400 {
        format!(
            "{} {}",
            date.day(),
            short_month(date.month() as i32).unwrap_or_default()
        )
    } else {
        full_day(date, now.year())
    };
    format!("{day} в {time}")
}

#[test]
fn dialogs_use_clocks_across_midnight_then_weekdays_then_calendar_dates() {
    use chrono::TimeZone;
    let time = |day, hour, minute| Local.with_ymd_and_hms(2026, 12, day, hour, minute, 0).unwrap();
    let now = time(27, 3, 0);
    for (timestamp, expected) in [
        (time(26, 23, 50), "23:50"),
        (time(26, 7, 1), "7:01"),
        (time(26, 7, 0), "Сб"),
        (time(21, 8, 0), "Пн"),
        (time(20, 12, 0), "20.12.2026"),
        (time(28, 0, 0), "Пн"),
    ] {
        assert_eq!(format_list_time(timestamp.timestamp(), now), expected);
    }
    assert_eq!(format_list_time(time(27, 1, 0).timestamp(), time(27, 23, 0)), "1:00");
    assert_eq!(format_list_time(0, now), "");
}

#[cfg(test)]
#[test]
fn saved_dates_match_the_local_calendar() {
    use chrono::TimeZone;
    let local = |year, day| Local.with_ymd_and_hms(year, 11, day, 13, 31, 42).unwrap();
    let now = local(2026, 27);
    for (day, expected) in [
        (local(2026, 27), "сегодня в 13:31"),
        (local(2026, 26), "вчера в 13:31"),
        (local(2026, 25), "25 нояб в 13:31"),
        (local(2024, 25), "25 ноября 2024 в 13:31"),
    ] {
        assert_eq!(format_saved_from(day.timestamp(), now), expected);
    }
}

pub fn format_message_info(
    message: &Message,
    settings: &crate::ayu::settings::AyuSettings,
) -> String {
    let mut parts = Vec::new();
    if let Some(views) = message.views.filter(|views| *views > 0) {
        parts.push(format!("👁 {}", compact_count(views as u32)));
    }
    if let Some(forwards) = message.forwards.filter(|forwards| *forwards > 0) {
        parts.push(format!("↗ {}", compact_count(forwards as u32)));
    }
    if message.local_deleted && !settings.deleted_mark.is_empty() {
        parts.push(settings.deleted_mark.clone());
    } else if message.edit_date.is_some() && !settings.edited_mark.is_empty() {
        parts.push(settings.edited_mark.clone());
    }
    if message.ttl_period.is_some()
        || message
            .media
            .as_ref()
            .is_some_and(|media| media.ttl_seconds.is_some())
    {
        parts.push("⏳".into());
    }
    if settings.show_message_seconds {
        let time = crate::telegram::clock::local_time(message.timestamp)
            .map(|date| date.format("%-H:%M:%S").to_string())
            .unwrap_or_default();
        parts.push(time);
    } else {
        parts.push(format_message_time(message.timestamp));
    }
    parts.join(" ")
}

/// AyuGram Lang::FormatCountToShort. Truncate at tenths before formatting,
/// including at the 999.9K/1M boundary. The suffix is locale independent.
pub(crate) fn compact_count(value: u32) -> String {
    let (unit, suffix) = match value {
        0..=9_999 => return value.to_string(),
        10_000..=999_999 => (1_000, 'K'),
        1_000_000..=999_999_999 => (1_000_000, 'M'),
        _ => (1_000_000_000, 'B'),
    };
    let whole = value / unit;
    let tenth = value % unit / (unit / 10);
    if tenth == 0 {
        format!("{whole}{suffix}")
    } else {
        format!("{whole}.{tenth}{suffix}")
    }
}

#[test]
fn compact_count_matches_history_views_and_reaction_chips() {
    for (value, expected) in [
        (0, "0"), (1_860, "1860"), (9_781, "9781"), (9_999, "9999"),
        (10_000, "10K"), (10_099, "10K"), (29_266, "29.2K"),
        (999_999, "999.9K"), (1_000_000, "1M"), (4_499_999, "4.4M"),
        (999_999_999, "999.9M"), (1_000_000_000, "1B"), (u32::MAX, "4.2B"),
    ] {
        assert_eq!(compact_count(value), expected, "{value}");
    }
}

pub fn format_day(timestamp: i64) -> String {
    crate::telegram::clock::local_time(timestamp)
        .map(|date| full_day(date, Local::now().year()))
        .unwrap_or_default()
}

pub(crate) fn tooltip_date(timestamp: impl Into<i64>) -> Option<String> {
    let dt = crate::telegram::clock::local_time(timestamp.into())?;
    let day = full_day(dt, dt.year());
    Some(format!("{} {}", day, dt.format("%Y г. %-H:%M:%S")))
}

pub(crate) fn full_day(date: DateTime<Local>, current_year: i32) -> String {
    const MONTHS: [&str; 12] = [
        "января",
        "февраля",
        "марта",
        "апреля",
        "мая",
        "июня",
        "июля",
        "августа",
        "сентября",
        "октября",
        "ноября",
        "декабря",
    ];
    let day = format!("{} {}", date.day(), MONTHS[date.month0() as usize]);
    if date.year() == current_year {
        day
    } else {
        format!("{day} {}", date.year())
    }
}

pub fn initials(title: &str) -> String {
    use unicode_segmentation::UnicodeSegmentation;

    // EmptyUserpic::fillString takes the first and last words with initials.
    let mut words = title.split(' ').filter_map(|word| {
        word.graphemes(true).find(|part| {
            part.chars()
                .next()
                .is_some_and(|ch| ch.len_utf16() == 1 && ch.is_alphanumeric())
                && !part.ends_with('\u{20e3}')
        })
    });
    let Some(first) = words.next() else {
        return String::new();
    };
    let mut result = first.to_uppercase();
    if let Some(last) = words.last() {
        result.push_str(&last.to_uppercase());
    }
    result
}

#[test]
fn avatar_initials_skip_quotes_and_emoji_and_prefer_the_last_word() {
    assert_eq!(initials("9 \"В\""), "9В");
    assert_eq!(initials("👋 Анна Мария Орлова"), "АО");
    assert_eq!(initials("9️⃣ Café"), "C");
    assert_eq!(initials("Émile Dupré"), "ÉD");
}

use std::{
    collections::{HashMap, HashSet, VecDeque},
    num::{NonZeroU32, NonZeroUsize},
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex as StdMutex,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

use anyhow::{Context, Result};
use grammers_client::{
    Client, SignInError,
    client::MessageIter,
    media::{Downloadable, Media},
    message::{InputMessage, Message as TelegramMessage},
    peer::Peer,
    update::Update,
};
use grammers_mtsender::{
    AutoSleep, ConnectionParams, InvocationError, SenderPool, SenderPoolHandle, UpdatesConfiguration,
};
use grammers_session::{
    Session,
    storages::SqliteSession,
    types::{PeerId, PeerInfo, PeerRef, UpdateState, UpdatesState},
    updates::UpdatesLike,
};
use grammers_tl_types as tl;
use tokio::{
    io::AsyncWriteExt,
    runtime,
    sync::{Mutex, Notify, Semaphore, mpsc as async_mpsc},
    task::{AbortHandle, JoinSet},
};
use tracing::{error, warn};

mod archive;
pub(crate) mod joined;
#[cfg(windows)]
mod proxy_host;
pub(crate) mod connection;
pub(crate) mod archive_preferences;
mod auth;
pub(crate) mod passkeys;
pub(crate) mod language;
mod avatars;
pub(crate) use avatars::{AvatarResult, LinkedChannel};
pub(crate) const RELEASES_CHANNEL: i64 = -1_002_331_068_091;
pub(crate) mod call_log;
pub(crate) mod calls;
pub(crate) mod countries;
pub(crate) mod dialog_quick;
pub(crate) mod directory;
pub(crate) mod direct_actions;
pub(crate) mod entities;
pub(crate) mod filters;
pub(crate) mod dialog_album;
pub(crate) mod forum_preview;
pub(crate) mod forum;
pub(crate) mod group_admin;
pub(crate) mod gif_picker;
mod media;
pub(crate) mod media_view;
pub(crate) mod spoken;
pub(crate) mod message_actions;
pub(crate) mod forwarding;
pub(crate) mod attachments;
pub(crate) mod name_color;
pub(crate) mod peer_info;
mod resolve;
pub(crate) mod profile;
pub(crate) mod profile_photos;
pub(crate) mod emoji_status;
pub(crate) mod emoji_sets;
pub(crate) mod emoji_keywords;
pub(crate) mod reactions;
pub(crate) mod reply;
pub(crate) mod saved;
pub(crate) mod history_menu;
pub(crate) mod channel_tools;
pub(crate) mod giveaway;
pub(crate) mod clock;
pub(crate) mod presence;
pub(crate) mod channel_settings;
pub(crate) mod search;
mod rich_message;
pub(crate) mod article;
mod preview;
mod reply_batch;
pub(crate) mod bots;
pub(crate) mod extras;
pub(crate) mod scheduled;
pub(crate) mod settings_devices;
pub(crate) mod settings_folders;
pub(crate) mod settings_notifications;
pub(crate) mod settings_privacy;
pub(crate) mod settings_security;
pub(crate) mod settings_profile;
mod startup_cache;
pub(crate) mod stickers;
pub(crate) mod effects;
pub(crate) mod store_settings;
pub(crate) mod stories;
pub(crate) mod translation;
pub(crate) mod wallpapers;
pub(crate) mod themes;
pub(crate) mod web_page;
#[cfg(test)]
mod message_tests;

use crate::{
    config::Settings,
    media::DecodedMedia,
    model::{
        Account, Chat, ChatKind, ForwardedFrom, HistoryDirection, MediaKind, MediaPreview, Message,
        ReplyTo,
    },
    reactions::model::MessageReactions,
};

pub const MESSAGE_PAGE_SIZE: usize = 60;
const FIRST_MESSAGE_PAGE_SIZE: usize = 30;
pub const MAX_CACHED_MESSAGES: usize = 500;
pub const MAX_ATTACHMENT_BYTES: u64 = 2 * 1024 * 1024 * 1024;
pub const MAX_PARALLEL_ATTACHMENTS: usize = 2;
pub const MAX_ATTACHMENT_CAPTION_UTF16: usize = 1024;

pub enum Recording {
    Audio(crate::media::voice::Recording),
    #[cfg(windows)] Round(crate::media::round::Video),
}

/// The dialog that the user saw when the read request was queued. This
/// context is local and never changes the peer or bounds sent to Telegram.
#[derive(Debug, Clone, Copy, Default)]
pub struct ReadSnapshot {
    pub top: i32,
    pub unread: i32,
}

impl From<&Chat> for ReadSnapshot {
    fn from(chat: &Chat) -> Self {
        Self { top: chat.top_message, unread: chat.unread }
    }
}

pub enum Command {
    Spoken { account:i64, generation:u64, request:spoken::Request },
    Language {
        request: language::Request,
        reply: tokio::sync::oneshot::Sender<language::Reply>,
    },
    Tone { account:i64,generation:u64,request:settings_notifications::tones::Request },
    NotifyExceptions { account:i64,generation:u64,category:settings_notifications::Category },
    Call(calls::Action),
    AccountSecurity {
        account: i64, generation: u64, request: settings_security::Request,
        reply: tokio::sync::oneshot::Sender<settings_security::Reply>,
    },
    PrivacyPhoto {
        account:i64, generation:u64, request:settings_privacy::photo::Request,
        reply:tokio::sync::oneshot::Sender<settings_privacy::photo::Reply>
    },
    Extra(i64, extras::Request),
    Scheduled(scheduled::Request),
    Article(article::Request),
    StoreSettings {
        account: i64,
        generation: u64,
        token: u64,
        query: crate::ui::settings_store::Query,
        action: store_settings::Request,
    },
    LoadDialogAlbum {
        account: i64,
        generation: u64,
        key: dialog_album::Key,
        token: u64,
    },
    LoadForumPreview {
        account: i64,
        generation: u64,
        chat: i64,
        token: u64,
    },
    OpenPeer {
        account: i64,
        generation: u64,
        token: u64,
        target: directory::PeerTarget,
    },
    DialogQuick(dialog_quick::Request),
    LoadNameColor {
        account: i64,
        generation: u64,
        id: u64,
    },
    SetNameColor {
        account: i64,
        generation: u64,
        id: u64,
        change: name_color::Change,
    },
    PeerInfo {
        account: i64,
        chat: i64,
        token: u64,
    },
    PeerProfilePage {
        account: i64,
        chat: i64,
        token: u64,
        request: peer_info::Request,
    },
    Directory {
        account: i64,
        token: u64,
        action: directory::Action,
    },
    Translation {
        account: i64,
        chat: i64,
        request: translation::Request,
    },
    RequestCode {
        phone: String,
        generation: u64,
    },
    SignIn {
        code: String,
        generation: u64,
    },
    ResendCode {
        generation: u64,
    },
    SignUp {
        first_name: String,
        last_name: String,
        generation: u64,
    },
    RequestEmailCode {
        email: String,
        generation: u64,
    },
    VerifyEmail {
        code: String,
        generation: u64,
    },
    CheckPassword {
        password: String,
        generation: u64,
    },
    RequestPasswordRecovery {
        generation: u64,
    },
    RecoverPassword {
        code: String,
        generation: u64,
    },
    StartQr {
        generation: u64,
        except_ids: Vec<i64>,
    },
    StartPasskey { generation: u64, parent: isize },
    CancelLogin,
    LoadChannelNotifyDefaults,
    SetChannelNotify {
        chat_id: i64,
        change: ChannelNotifyChange,
    },
    RefreshDialogs,
    HistoryMenu {
        chat: i64,
        token: u64,
        request: history_menu::Request,
    },
    ChannelTools {
        chat: i64,
        token: u64,
        request: channel_tools::Request,
    },
    DirectTopics {
        chat: i64,
        token: u64,
        cursor: Option<saved::Cursor>,
    },
    DirectAction {
        account: i64,
        generation: u64,
        token: u64,
        target: direct_actions::Target,
        action: direct_actions::Action,
    },
    DirectHistory {
        chat: i64,
        token: u64,
        topic: tl::enums::InputPeer,
        before: Option<i32>,
        mark_read: bool,
    },
    Forum {
        chat: i64,
        token: u64,
        request: forum::Request,
    },
    ForumHistory {
        chat: i64,
        token: u64,
        topic: i32,
        offset: forum::HistoryOffset,
        mark_read: bool,
    },
    ReadForumTopic {
        chat: i64,
        topic: i32,
        message: i32,
    },
    ArchivePreferences {
        account: i64,
        generation: u64,
        id: u64,
        change: Option<archive_preferences::Change>,
    },
    Privacy {
        account: i64,
        generation: u64,
        id: u64,
        key: settings_privacy::Key,
        edit: Option<settings_privacy::Edit>,
    },
    PrivacyOverview {
        account: i64,
        generation: u64,
        action: settings_privacy::OverviewAction,
        peer: Option<PeerRef>,
    },
    SavedPage {
        account: i64,
        generation: u64,
        id: u64,
        request: saved::Request,
    },
    SetFavoriteReaction {
        account: i64,
        generation: u64,
        value: crate::reactions::model::ReactionId,
    },
    LoadFavoriteReaction {
        account: i64,
        generation: u64,
    },
    NotifyCategory {
        account: i64,
        generation: u64,
        category: settings_notifications::Category,
        change: Option<settings_notifications::Change>,
    },
    NotifyExtra {
        account: i64,
        generation: u64,
        action: settings_notifications::ExtraAction,
    },
    Websites {
        account:i64,
        generation:u64,
        action:settings_devices::websites::Action,
    },
    Devices {
        account: i64,
        generation: u64,
        action: settings_devices::Action,
    },
    EmojiStatus {
        account: i64, generation: u64,
        action: emoji_status::Action,
    },
    StyleGifts {
        account:i64,generation:u64,request:name_color::gifts::Request,
    },
    ProfileQuery {
        account: i64,
        generation: u64,
        query: settings_profile::query::Query,
    },
    ProfilePhotos {
        account: i64,
        generation: u64,
        request: profile_photos::Request,
        reply: tokio::sync::oneshot::Sender<profile_photos::Reply>,
    },
    ChangeProfilePhoto {
        account:i64,
        generation:u64,
        change:profile_photos::Change,
    },
    EditProfile {
        account: i64,
        generation: u64,
        change: settings_profile::Change,
    },
    SaveFolder {
        account: i64,
        generation: u64,
        token: u64,
        request: settings_folders::Request,
    },
    RefreshAvatars,
    LoadForwardAuthors {
        account_id: i64,
        generation: u64,
        chat_id: i64,
        sources: HashMap<i64, i32>,
    },
    LoadAvatar {
        chat_id: i64,
    },
    #[cfg(windows)]
    InlineVideo {
        cacheable: bool,
        account: i64, chat: i64, message: i32, media: i64, size: u64,
        reply: tokio::sync::oneshot::Sender<media_view::PlaybackSource>,
    },
    LoadViewerMedia { detached: Option<Box<Media>>, cacheable: bool, token: u64, chat: i64, message: i32, media: i64, progressive: bool },
    LoadViewerItems { token: u64, chat: i64, around: i32, topic: Option<i32>, group: media_view::Group },
    CancelViewerLoads,
    PhoneSuggestion { account: i64, generation: u64, dismiss: bool },
    LoadProfile {
        account_id: i64,
        generation: u64,
    },
    LoadMoreDialogs,
    RefreshDialog(i64),
    RefreshDialogPeers(std::collections::HashSet<i64>),
    LoadReactionCatalog,
    SavedTags{account:i64,generation:u64,token:u64,rename:Option<(crate::reactions::model::ReactionId,String)>},
    LoadComposerEmoji { revision:u64, lang_codes:Option<Vec<String>> },
    SearchComposerEmoji { query: forum::IconQuery },
    MessageLink { chat: i64, message: i32, thread: bool },
    ReadUntil { chat: i64, message: i32, contents: bool },
    ReportMessage { chat: i64, messages: Vec<i32>, token: u64, option: Vec<u8>, comment: String, story_session: Option<(i64, u64)> },
    WatchChannels(Vec<i64>),
    LoadPeerStories(i64),
    ViewStory{target:stories::Target,archive:bool,stream:bool},
    StoryViews{target:stories::Target,offset:String},
    StoryCover(stories::Target),
    ActivateStoryStealth(stories::Target),
    SaveStory {
        target: stories::Target,
        media_id: i64,
        preferences: crate::config::DownloadPreferences,
        ticket: crate::storage::downloads::Ticket,
    },
    InteractStory {
        account: i64,
        generation: u64,
        peer: i64,
        id: i32,
        interaction: StoryInteraction,
        options: stories::SendOptions,
    },
    CloseStory,
    StickerShelf(stickers::Shelf),
    StickersByEmoji(stickers::suggestions::Load),
    SearchGif {
        chat_id: i64,
        token: u64,
        query: String,
        offset: String,
    },
    CancelGifSearch,
    GifThumbnail(gif_picker::Gif),
    SendInlineGif {
        target: attachments::Target,
        details: Option<reply::Details>,
        direct: Option<tl::enums::InputPeer>,
        key: gif_picker::Key,
        schedule: Option<i32>,
        silent: bool,
        draft: String,
    },
    StickerThumb(stickers::Item),
    PrepareGif{
        item:stickers::Item,
        reply:tokio::sync::oneshot::Sender<Option<(Vec<u8>,crate::media::DecodedMedia)>>,
    },
    AvatarSticker {
        item: stickers::Item,
        side: u32,
        reply: tokio::sync::oneshot::Sender<Result<crate::media::DecodedMedia, String>>,
    },
    GiftArtwork {
        item: stickers::Item,
        side: u32,
        reply: tokio::sync::oneshot::Sender<Result<crate::media::DecodedMedia, String>>,
    },
    CustomEmojiThumbs(Vec<i64>),
    DownloadEmojiSet(emoji_sets::Load),
    StickerPacks(Box<stickers::packs::Request>),
    RecentEmojiDocuments { account:i64, generation:u64, ids:Vec<i64> },
    LargeEmoji { account:i64,generation:u64,ids:Vec<i64> },
    StickerEffects {
        account: i64,
        generation: u64,
        request: Box<effects::Request>,
    },
    SendSticker {
        effect: Option<effects::Selection>,
        target: attachments::Target,
        details: Option<reply::Details>,
        item: stickers::Item,
        direct: Option<tl::enums::InputPeer>,
        schedule: Option<i32>,
        repeat: Option<i32>,
        silent: bool,
        replace: Option<String>,
    },
    QrThemes(tokio::sync::oneshot::Sender<Vec<[[u8;3];4]>>),
    Themes(i64, u64, u64, Box<themes::Request>),
    ListWallpapers,
    InstallWallpaper(tl::functions::account::InstallWallPaper),
    WallpaperImage(wallpapers::Paper, bool, u64),
    ReadStory {
        account: i64,
        generation: u64,
        peer: i64,
        max_id: i32,
        stealth_until: Option<i64>,
    },
    ManageStory {
        account: i64,
        generation: u64,
        peer: i64,
        story: i32,
        action: stories::Action,
    },
    OpenChat {
        chat_id: i64,
        request_id: u64,
        probe: Option<i32>,
    },
    SearchGlobal {
        request_id: u64,
        request: search::Request,
        cursor: Option<search::Cursor>,
        contacts_loaded: bool,
    },
    CancelGlobalSearch(u64),
    CallLogAction { request_id:u64, action:call_log::Action },
    CachedUsers { request_id:u64, users:Vec<i64> },
    LoadCallLog {
        request_id: u64,
        offset_id: i32,
    },
    SendVoice {
        author: Option<channel_tools::send_as::Author>,
        account:i64,
        generation:u64,
        direct:Option<(i64,tl::enums::InputPeer)>,
        queue: Option<(attachments::Target,scheduled::Date)>,
        chat_id: i64,
        details: Option<reply::Details>,
        recording: Recording,
        reply_to: Option<i32>,
        forum: Option<i32>,
        schedule_date: Option<std::time::SystemTime>,
        silent: bool,
    },
    LoadVoice {
        chat_id: i64,
        message_id: i32,
        media_id: i64,
        request_id: u64,
        loading: extras::MusicLoad,
    },
    CancelSearchMessage(u64),
    OpenSearchMessage {
        chat_id: i64,
        message_id: i32,
        request_id: u64,
    },
    LoadOlder {
        chat_id: i64,
        before_id: i32,
        request_id: u64,
    },
    LoadNewer {
        chat_id: i64,
        after_id: i32,
        request_id: u64,
    },
    LoadMedia {
        cacheable: bool,
        chat_id: i64,
        message_id: i32,
        media_id: i64,
        image_side: u32,
    },
    DownloadMedia {
        detached: Option<Box<Media>>,
        ticket: crate::storage::downloads::Ticket,
        chat_id: i64,
        message_id: i32,
        media_id: i64,
        preferences: crate::config::DownloadPreferences,
    },
    ReplyToNotification(settings_notifications::reply::Reply),
    TopicNotify { account: i64, generation: u64, chat: i64, topic: i32, request: u64 },
    NotificationSlowMode{account:i64,generation:u64,chat:i64},
    SendMessage {
        author: Option<channel_tools::send_as::Author>,
        preview: Option<web_page::Selection>,
        repeat: Option<i32>,
        details: Option<reply::Details>,
        chat_id: i64,
        text: String,
        formatted: crate::text::entities::TextWithEntities,
        reply_to: Option<i32>,
        direct: Option<(i64, tl::enums::InputPeer)>,
        forum: Option<i32>,
        schedule_date: Option<std::time::SystemTime>,
        silent: bool,
    },
    SendAttachments(Box<attachments::Batch>),
    EditMessage {
        preview: Option<web_page::Selection>,
        chat_id: i64,
        message_id: i32,
        text: String,
        entities: Option<Vec<tl::enums::MessageEntity>>,
    },
    ForwardMessages(Box<forwarding::Request>),
    ShareLink(Box<forwarding::links::Share>),
    DeleteMessages(Box<message_actions::deletion::Request>),
    SetPinned {
        chat_id: i64,
        message_id: i32,
        pinned: bool,
    },
    VotePoll { chat_id: i64, message_id: i32, options: Vec<Vec<u8>> },
    AddPollAnswer { chat_id: i64, message_id: i32, text: String },
    ToggleReaction {
        chat_id: i64,
        message_id: i32,
        chosen: Vec<crate::reactions::model::ReactionId>,
        previous: crate::reactions::model::MessageReactions,
    },
    PollReactions { chat_id: i64, message_ids: Vec<i32>, started: Instant },
    LoadReply {
        chat_id: i64,
        message_id: i32,
    },
    RefreshMessage {
        chat_id: i64,
        message_id: i32,
    },
    RefreshWebPage {
        chat_id: i64,
        message_id: i32,
        page_id: i64,
    },
    Presence(presence::Input),
    AfterAction { account: i64, generation:u64 },
    MarkRead {
        chat_id: i64,
        snapshot: ReadSnapshot,
    },
    MarkAllRead(HashMap<i64, ReadSnapshot>),
    SignOut,
    Reconnect {
        settings: Settings,
    },
    Shutdown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorScope {
    Connect,
    Login,
    Dialogs {
        retry_after: Duration,
        flood_wait: bool,
    },
    Filters,
    Archive,
    Messages {
        chat_id: i64,
        direction: HistoryDirection,
        request_id: u64,
    },
    General,
}

#[derive(Clone, Copy, Debug)]
pub enum ChannelNotifyChange {
    Reset,
    SilentPosts(bool),
    Muted(bool),
    MutedUntil(i32),
    Sound(channel_tools::Tone),
}

#[derive(Clone, Debug)]
pub enum Event {
    Spoken { account:i64, generation:u64, reply:spoken::Reply },
    Tone { account:i64,generation:u64,reply:settings_notifications::tones::Reply },
    TonesInvalidated,
    NotifyExceptions { account:i64,generation:u64,category:settings_notifications::Category,
        result:Result<Vec<settings_notifications::exceptions::Entry>,String> },
    PeerBlocked { account: i64, generation: u64, target: i64, blocked: bool },
    RevokeLimits {account:i64, generation:u64, limits:message_actions::deletion::Limits},
    Call(i64, Box<calls::Event>),
    GroupCallChanged { account:i64, generation:u64, change:Box<channel_tools::live_call::Change> },
    Extra(i64, Result<extras::Reply, String>),
    Scheduled(scheduled::Completion),
    ScheduledChanged(scheduled::Target),
    ReactionCatalog { account: i64, generation: u64, catalog: reactions::Catalog },
    QuoteLimit {account:i64,limit:usize},
    ArticleLimits {account:i64,limits:article::Limits},
    ReactionLimits {account:i64,unique:usize,stars:i32},
    TagsChanged(i64),
    SavedTags {account:i64,generation:u64,token:u64,result:Result<reactions::tags::Update,String>},
    ComposerEmojiCatalog { account:i64,generation:u64,revision:u64, dictionaries:Option<(emoji_keywords::Words,Vec<forum::IconGroup>)>, packs: Option<Vec<forum::IconPack>> },
    ComposerEmojiSearch { account:i64,generation:u64,query: forum::IconQuery, result: Result<forum::IconSearch, String> },
    CopyMessageLink(String),
    MessageReport { token: u64, result: Result<tl::enums::ReportResult, String> },
    Forum {
        chat: i64,
        token: u64,
        result: Result<forum::Response, String>,
    },
    ForumCount { chat: i64, token: u64, count: i32 },
    PinnedMessagesChanged { chat: i64, messages: Vec<i32>, pinned: bool },
    ChatAppearanceChanged(i64),
    ChannelTools {
        chat: i64,
        token: u64,
        result: Result<channel_tools::Page, String>,
    },
    DirectTextAccepted { chat: i64, scheduled: bool },
    DirectTopics { chat: i64, token: u64, result: saved::DirectSources },
    DirectCount { chat: i64, token: u64, count: i32, read: Option<i32> },
    DirectResult {
        account: i64,
        generation: u64,
        token: u64,
        target: direct_actions::Target,
        result: Result<direct_actions::Effect, String>,
    },
    HistoryMenu {
        chat: i64,
        token: u64,
        result: Result<history_menu::Reply, String>,
    },
    StoreSettings {
        account: i64,
        generation: u64,
        token: u64,
        query: crate::ui::settings_store::Query,
        result: Result<store_settings::Reply, String>,
    },
    DialogAlbum {
        account: i64,
        generation: u64,
        key: dialog_album::Key,
        token: u64,
        preview: Option<dialog_album::Preview>,
    },
    ForumPreview {
        account: i64,
        generation: u64,
        chat: i64,
        token: u64,
        topics: Option<forum_preview::Page>,
    },
    OpenPeer {
        account: i64,
        generation: u64,
        token: u64,
        result: Result<Peer, String>,
    },
    DialogQuick(dialog_quick::Request, Result<(), String>),
    NameColorLoaded {
        account: i64,
        generation: u64,
        id: u64,
        result: Result<name_color::Catalog, String>,
    },
    NameColorSet {
        account: i64,
        generation: u64,
        id: u64,
        result: Result<name_color::Change, String>,
    },
    PeerInfo {
        account: i64,
        chat: i64,
        token: u64,
        result: Result<peer_info::Info, String>,
    },
    PeerProfilePage {
        account: i64,
        chat: i64,
        token: u64,
        result: Result<peer_info::Page, String>,
    },
    RevenueStatus {
        account: i64,
        generation: u64,
        chat: i64,
        status: peer_info::earn::Status,
    },
    Directory {
        account: i64,
        token: u64,
        result: Result<directory::ResultPage, String>,
    },
    Translation(translation::Reply),
    Connecting(connection::Monitor),
    NeedPhone,
    LoginPasskeys(bool),
    PasskeyDismissed { generation: u64, error: Option<String> },
    LoginCountries {
        countries: Vec<countries::CallingCode>,
        nearest: Option<String>,
    },
    ChannelNotifyResult {
        chat_id: i64,
        change: ChannelNotifyChange,
        result: Result<(), String>,
    },
    NotifySettingsChanged {
        chat_id: Option<i64>, // None is the account's default for broadcast channels.
        silent: Option<bool>,
        mute_until: Option<i32>,
        tone: Option<channel_tools::Tone>,
    },
    CodeSent {
        generation: u64,
        code_type: tl::enums::auth::SentCodeType,
        length: Option<i32>,
        timeout: Option<i32>,
    },
    EmailSetupRequired {
        generation: u64,
    },
    EmailCodeSent {
        generation: u64,
        pattern: String,
        length: i32,
    },
    SignUpRequired {
        terms: Option<tl::enums::help::TermsOfService>,
        generation: u64,
    },
    PasswordRequired {
        hint: Option<String>,
        has_recovery: bool,
        has_secure_values: bool,
        generation: u64,
    },
    RecoverySent {
        pattern: String,
        generation: u64,
    },
    QrCode {
        payload: String,
        generation: u64,
    },
    Ready {
        account: Account,
        generation: u64,
    },
    PhoneSuggested { account: i64, generation: u64, result: Result<(bool, i32), String> },
    ProfileLoaded {
        profile: profile::UserProfile,
        account_id: i64,
        generation: u64,
    },
    ProfileFailed {
        account_id: i64,
        generation: u64,
    },
    DialogUnread {
        chat_id: i64,
        folder_id: Option<i32>,
        count: Option<i32>,
        mark: Option<bool>,
        read_through: Option<i32>,
    },
    DialogPins {
        folder_id: i32,
        pins: HashMap<i64, usize>,
    },
    NotifyCategoryPush {
        category: settings_notifications::Category,
        values: settings_notifications::Values,
    },
    DialogDefaultMute {
        groups: bool,
        until: i32,
    },
    CachedDialogs {
        chats: Vec<Chat>,
        filters: Option<(Vec<filters::ChatFilter>, bool)>,
    },
    DialogsLoaded {
        chats: Vec<Chat>,
        filter_dialogs: Vec<filters::FilterDialog>,
        append: bool,
        has_more: bool,
    },
    NotifyCategory {
        account: i64,
        generation: u64,
        category: settings_notifications::Category,
        result: Result<settings_notifications::Values, String>,
    },
    NotifyExtra {
        account: i64,
        generation: u64,
        action: settings_notifications::ExtraAction,
        result: Result<settings_notifications::ExtraValues, String>,
    },
    FavoriteReactionSaved {
        account: i64,
        generation: u64,
        value: crate::reactions::model::ReactionId,
        result: Result<(), String>,
    },
    FavoriteReaction {
        account: i64,
        generation: u64,
        value: crate::reactions::model::ReactionId,
    },
    ArchivePreferences {
        account: i64,
        generation: u64,
        id: u64,
        result: Result<archive_preferences::Preferences, String>,
    },
    SavedPage {
        account: i64,
        generation: u64,
        id: u64,
        result: Result<saved::Page, String>,
    },
    Privacy {
        account: i64,
        generation: u64,
        id: u64,
        key: settings_privacy::Key,
        result: Result<settings_privacy::Snapshot, String>,
    },
    PrivacyOverview {
        account: i64,
        generation: u64,
        action: settings_privacy::OverviewAction,
        result: Result<settings_privacy::OverviewValues, String>,
    },
    FiltersLoaded {
        filters: Vec<filters::ChatFilter>,
        revision: u64,
        tags_enabled: bool,
    },
    Websites {
        account:i64,
        generation:u64,
        action:settings_devices::websites::Action,
        result:Result<settings_devices::websites::List,String>,
    },
    Devices {
        account: i64,
        generation: u64,
        result: Result<settings_devices::Devices, String>,
    },
    EmojiStatus {
        account: i64, generation: u64,
        result: emoji_status::ResultPage,
    },
    PeerPresence {
        account: i64,
        generation: u64,
        peer: i64,
        presence: profile::Presence,
    },
    PeerEmojiStatus {
        account: i64,
        generation: u64,
        peer: i64,
        status: Option<(i64, Option<i32>)>,
    },
    ProfilePhotoChanged {
        account:i64,
        generation:u64,
        result:Result<profile_photos::Updated,String>,
    },
    ProfileEdited {
        account: i64,
        generation: u64,
        result: Result<settings_profile::Saved, String>,
    },
    FolderSaved {
        account: i64,
        generation: u64,
        token: u64,
        result: Result<settings_folders::Outcome, String>,
    },
    FilterDialogsLoaded {
        chats: Vec<Chat>,
        editor_only: Vec<filters::InactiveDialog>,
        filter_dialogs: Vec<filters::FilterDialog>,
    },
    TopPeersLoaded(Vec<search::TopPeerEntry>),
    GlobalSearchFinished {
        request_id: u64,
        result: Result<search::Page, String>,
    },
    CallLogReply { request_id:u64, result:Result<call_log::Outcome,String> },
    CallLogLoaded {
        request_id: u64,
        result: Result<call_log::Page, String>,
    },
    VoiceLoaded {
        chat_id: i64,
        message_id: i32,
        request_id: u64,
        result: Result<Vec<i16>, String>,
    },
    SearchMessageContext {
        chat_id: i64,
        message_id: i32,
        request_id: u64,
        result: Result<(Vec<Message>, bool, bool), String>,
    },
    StoriesLoaded(Vec<crate::media::stories::StoriesEntry>),
    StoryStealth {
        account: i64, generation: u64, token: Option<u64>,
        result: Result<stories::stealth::Mode, String>,
    },
    StoryChanged(i64, Box<tl::enums::StoryItem>),
    StoriesRead { account: i64, generation: u64, peer: i64, max_id: i32 },
    StickerPage(stickers::Shelf, Result<stickers::Page, String>),
    GifSearchPage(u64, Result<gif_picker::Page, String>),
    GifThumbnail(
        gif_picker::Key,
        Result<std::sync::Arc<crate::media::DecodedMedia>, String>,
    ),
    StickerThumb(
        i64,
        bool,
        Result<std::sync::Arc<crate::media::DecodedMedia>, String>,
    ),
    StickerThumbPreview(i64, bool, std::sync::Arc<crate::media::DecodedMedia>),
    StickerPacks { account:i64, generation:u64, token:u64, result:Result<Box<stickers::packs::ResultPage>,String> },
    RecentEmojiDocuments { account:i64, generation:u64, items:Vec<stickers::Item> },
    EmojiOrigins{account:i64,generation:u64,keys:Vec<(i64,stickers::packs::Key)>},
    LargeEmoji {account:i64,generation:u64,id:i64,item:Option<Box<stickers::Item>>,media:Option<std::sync::Arc<crate::media::DecodedMedia>>,complete:bool},
    StickerChanged(stickers::Shelf),
    StickerSendFailed(attachments::Target,Option<String>,String),
    ActiveStoryPeer(i64),
    Themes(Box<themes::Response>),
    Wallpapers(Result<Vec<wallpapers::Paper>, String>),
    WallpaperImage(
        i64,
        bool,
        u64,
        Result<wallpapers::render::Rendered, String>,
    ),
    StoryMedia(stories::Target, Result<stories::Content, String>),
    StoryViews(stories::Target,Result<stories::views::Page,String>),
    StoryCover(stories::Target, Result<Arc<eframe::egui::ColorImage>, String>),
    StoryFilePicked {
        account: i64,
        generation: u64,
        peer: i64,
        id: i32,
        path: Option<PathBuf>,
    },
    StorySaved { target: stories::Target, result: Result<Option<(PathBuf,Option<String>)>,String> },
    StoryInteraction {
        account: i64,
        generation: u64,
        peer: i64,
        id: i32,
        kind: StoryResult,
        result: Result<(), String>,
    },
    StoryManaged {
        account: i64,
        generation: u64,
        peer: i64,
        story: i32,
        action: stories::Action,
        result: Result<(), String>,
    },
    PeerStoriesLoaded(i64, Option<crate::media::stories::StoriesEntry>),
    AttachmentsFinished {
        target: attachments::Target,
        scheduled: bool,
        draft: String,
        result: Result<(),String>,
    },
    SavedAuthors {
        account_id: i64,
        authors: Vec<(i64, crate::model::MessageAuthor)>,
    },
    AvatarResolved {
        chat_id: i64,
        channel: Option<LinkedChannel>,
        result: avatars::AvatarResult,
    },
    ViewerMediaLoaded { token: u64, result: Result<media_view::Loaded, String> },
    ViewerItemsLoaded { token: u64, result: Result<media_view::Page, String> },
    ArchiveLoaded {
        chats: Vec<Chat>,
        filter_dialogs: Vec<filters::FilterDialog>,
    },
    MediaLoaded {
        chat_id: i64,
        message_id: i32,
        media_id: i64,
        bytes: Vec<u8>,
        decoded: DecodedMedia,
        preview: bool,
    },
    MediaFailed {
        chat_id: i64,
        message_id: i32,
        media_id: i64,
        error: String,
    },
    DownloadFinished {
        warning: Option<String>,
        chat_id: i64,
        message_id: i32,
        path: PathBuf,
    },
    DownloadCanceled {
        chat_id: i64,
        message_id: i32,
    },
    DownloadFailed {
        chat_id: i64,
        message_id: i32,
        error: String,
    },
    MessagesLoaded {
        chat_id: i64,
        messages: Vec<Message>,
        direction: HistoryDirection,
        has_more: bool,
        request_id: u64,
    },
    HistoryUnchanged { chat_id: i64, request_id: u64 },
    DialogPeerChanged { account: i64, generation: u64, chat_id: i64 },
    DialogJoined { generation: u64, update: joined::Update },
    LiveHistoryGap(Option<i64>),
    LiveMessageWithoutPeer { chat_id: i64, message: Message, notification:Option<MessageNotification> },
    TopicNotify {
        account: i64, generation: u64, chat: i64, topic: i32, request: Option<u64>,
        values: settings_notifications::PeerValues,
    },
    TopicRead { account: i64, generation: u64, chat: i64, topic: i32, max_id: i32 },
    NotificationSlowMode{account:i64,generation:u64,chat:i64,until:i32},
    NotificationReply { data:settings_notifications::reply::Reply, result:Result<Option<Message>,String> },
    NewMessage {
        chat: Chat,
        message: Message,
        notification: Option<MessageNotification>,
    },
    MessageEdited {
        chat_id: i64,
        message: Message,
    },
    WebPageChanged {
        account: i64,
        id: i64,
        data: Option<Box<crate::model::WebPageContent>>,
    },
    MessagesDeleted {
        chat_id: Option<i64>,
        ids: Vec<i32>,
    },
    MessageSent {
        chat_id: i64,
        message: Message,
        raw: tl::enums::Message,
    },
    ReplyInterrupted { chat_id: i64, message_id: i32, retry_after: Duration },
    ReplyLoaded {
        chat_id: i64,
        message_id: i32,
        preview: Option<crate::model::ReplyPreview>,
    },
    ReactionUpdated {
        chat_id: i64,
        message_id: i32,
        update: crate::reactions::model::ReactionsUpdate,
    },
    ReactionsPolled {
        chat_id: i64,
        started: Instant,
        updates: Vec<(i32, crate::reactions::model::ReactionsUpdate)>,
    },
    ReactionConfirmed {
        chat_id: i64,
        message_id: i32,
        update: crate::reactions::model::ReactionsUpdate,
    },
    ReactionRollback {
        chat_id: i64,
        message_id: i32,
        reactions: crate::reactions::model::MessageReactions,
    },
    ForwardFinished {account:i64,generation:u64,token:u64,result:Result<(),String>},
    MessageActionFailed {
        chat_id: i64,
        message_id: i32,
        error: String,
    },
    SendFailed {
        chat_id: i64,
        draft: String,
        error: String,
    },
    ChatRead {
        chat_id: i64,
        snapshot: ReadSnapshot,
    },
    ChatReadOutbox {
        chat_id: i64,
        max_id: i32,
    },
    DiscussionReadOutbox {
        chat_id: i64,
        root: i32,
        max_id: i32,
    },
    SignedOut,
    Error {
        scope: ErrorScope,
        message: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MessageNotification{
    pub silent:bool,
    pub pinned:bool,
    pub mentioned:bool,
}

impl MessageNotification{
    // grammers appends getDifference.new_messages as synthetic updates with
    // NO_PTS and pts_count = 0. Never ring for the backlog, even in the same
    // second as login. A watched channel also uses getChannelDifference as a
    // live short poll, so keep that path subject to the normal freshness gate.
    fn from_update(update: &tl::enums::Update, watched: &[i64]) -> Option<Self> {
        let raw = match update {
            tl::enums::Update::NewMessage(u) if u.pts != 0 || u.pts_count != 0 => &u.message,
            tl::enums::Update::NewChannelMessage(u) => {
                if u.pts == 0 && u.pts_count == 0 {
                    let peer = match &u.message {
                        tl::enums::Message::Message(m) => &m.peer_id,
                        tl::enums::Message::Service(m) => &m.peer_id,
                        _ => return None,
                    };
                    let tl::enums::Peer::Channel(channel) = peer else { return None };
                    if !watched.contains(&channel.channel_id) { return None; }
                }
                &u.message
            }
            _ => return None,
        };
        Self::incoming(raw)
    }

    fn incoming(raw:&tl::enums::Message)->Option<Self>{
        match raw{
            tl::enums::Message::Message(m) if !m.out=>Some(Self{silent:m.silent,pinned:false,mentioned:m.mentioned}),
            tl::enums::Message::Service(m) if !m.out=>match m.action{
                tl::enums::MessageAction::ContactSignUp if m.silent=>None,
                tl::enums::MessageAction::PinMessage|tl::enums::MessageAction::ContactSignUp=>Some(Self{
                    silent:m.silent,pinned:matches!(m.action,tl::enums::MessageAction::PinMessage),mentioned:m.mentioned,
                }),
                _=>None,
            },
            _=>None,
        }
    }
}

#[derive(Clone)]
struct EventSender {
    sender: async_mpsc::Sender<Event>,
    context: eframe::egui::Context,
}

#[derive(Debug)]
pub enum StoryInteraction {
    Reply(String),
    Media(String, stories::Attachment),
    Like(bool),
}

#[derive(Clone, Copy, Debug)]
pub enum StoryResult {
    Reply,
    Like(bool),
}

fn source_reference(account: i64, id:i64, cached:Option<PeerRef>)->Option<PeerRef> {
    if account>0 && id==account {
        Some(PeerRef { id: PeerId::self_user(), auth: Default::default() })
    } else {
        cached
    }
}

async fn story_peer(session: &SqliteSession, cached: Option<PeerRef>, id: i64) -> Result<PeerRef> {
    if let Some(peer) = cached {
        return Ok(peer);
    }
    let peer = PeerId::from_bot_api_dialog_id(id).context("Источник истории недоступен")?;
    session
        .peer_ref(peer)
        .await?
        .context("Источник истории недоступен")
}

impl EventSender {
    fn send(&self, event: Event) -> bool {
        let sent = match self.sender.try_send(event) {
            Ok(()) => true,
            Err(async_mpsc::error::TrySendError::Full(event)) => {
                self.context.request_repaint();
                if runtime::Handle::try_current().is_ok() {
                    tokio::task::block_in_place(|| self.sender.blocking_send(event).is_ok())
                } else {
                    self.sender.blocking_send(event).is_ok()
                }
            }
            Err(async_mpsc::error::TrySendError::Closed(_)) => false,
        };
        self.context.request_repaint();
        sent
    }
}

pub struct TelegramHandle {
    commands: async_mpsc::UnboundedSender<Command>,
    thread: Option<thread::JoinHandle<()>>,
    finished: Arc<(StdMutex<bool>, Condvar)>,
}

impl TelegramHandle {
    /// Exercise the real UI command boundary without a session, network or device worker.
    #[cfg(test)]
    pub(crate) fn capture() -> (Self, async_mpsc::UnboundedReceiver<Command>) {
        let (commands, receiver) = async_mpsc::unbounded_channel();
        (Self {
            commands, thread: None,
            finished: Arc::new((StdMutex::new(true), Condvar::new())),
        }, receiver)
    }

    pub fn start(
        settings: Settings,
        session_path: PathBuf,
        passcode: crate::security::Lock,
        sender: async_mpsc::Sender<Event>,
        context: eframe::egui::Context,
    ) -> Self {
        let events = EventSender { sender, context };
        let (commands, receiver) = async_mpsc::unbounded_channel();
        let thread_events = events.clone();
        let finished = Arc::new((StdMutex::new(false), Condvar::new()));
        let thread_finished = finished.clone();
        let thread = thread::Builder::new()
            .name("rayugram-runtime".into())
            .spawn(move || {
                let worker_threads = thread::available_parallelism()
                    .map(usize::from)
                    .unwrap_or(4)
                    .clamp(2, 8);
                match runtime::Builder::new_multi_thread()
                    .worker_threads(worker_threads)
                    .thread_name("rayugram-io")
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => runtime.block_on(run(settings, session_path, passcode, receiver, events)),
                    Err(error) => send_error(
                        &thread_events,
                        ErrorScope::Connect,
                        format!("Не удалось запустить асинхронный runtime: {error}"),
                    ),
                }
                let (lock, signal) = &*thread_finished;
                if let Ok(mut finished) = lock.lock() {
                    *finished = true;
                    signal.notify_all();
                }
            })
            .expect("failed to spawn Telegram runtime thread");
        Self {
            commands,
            thread: Some(thread),
            finished,
        }
    }

    pub fn is_finished(&self) -> bool {
        self.finished
            .0
            .lock()
            .map(|finished| *finished)
            .unwrap_or(true)
    }

    pub fn send(&self, command: Command) {
        if !self.try_send(command) {
            warn!("Telegram worker is no longer running");
        }
    }

    pub(crate) fn try_send(&self, command: Command) -> bool {
        self.commands.send(command).is_ok()
    }
}

impl Drop for TelegramHandle {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Shutdown);
        let (lock, signal) = &*self.finished;
        if let Ok(finished) = lock.lock() {
            let (finished, _) = signal
                .wait_timeout_while(finished, Duration::from_secs(6), |finished| !*finished)
                .unwrap_or_else(|error| error.into_inner());
            if *finished && let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }
}

struct AuthFlow {
    api_id: i32,
    api_hash: String,
    passkey: Option<passkeys::Pending>,
    login: Option<auth::SentCodeState>,
    password: Option<auth::PasswordState>,
    signup_terms: Option<tl::enums::help::TermsOfService>,
}

struct LoadedDialog {
    id: i64,
    reference: PeerRef,
    chat: Chat,
    filter: filters::FilterDialog,
    peer: Option<Peer>,
}

struct HistoryRequest {
    chat_id: i64,
    peer_id: PeerId,
    reference: Option<PeerRef>,
    request_id: u64,
    probe: Option<i32>,
}

struct LoadedHistory {
    messages: Vec<Message>,
    has_more: bool,
    media: Vec<(i32, Media)>,
    authors: Vec<(Peer, i32)>,
}

struct MediaCache {
    items: HashMap<(i64, i32), Media>,
    order: VecDeque<(i64, i32)>,
    messages: HashMap<i32, HashSet<i64>>,
    message_order: VecDeque<(i64, i32)>,
}

impl MediaCache {
    fn new() -> Self {
        Self {
            items: HashMap::new(),
            order: VecDeque::new(),
            messages: HashMap::new(),
            message_order: VecDeque::new(),
        }
    }

    fn insert(&mut self, key: (i64, i32), media: Media) {
        let media = peer_info::web_thumbnail(&media).unwrap_or(media);
        if self.items.insert(key, media).is_some() {
            self.order.retain(|item| *item != key);
        }
        self.order.push_back(key);
        while self.items.len() > MAX_CACHED_MESSAGES * 4 {
            if let Some(oldest) = self.order.pop_front() {
                self.items.remove(&oldest);
            }
        }
    }

    fn get(&self, key: &(i64, i32)) -> Option<&Media> {
        self.items.get(key)
    }

    fn remove(&mut self, key: &(i64, i32)) {
        self.items.remove(key);
        self.order.retain(|item| item != key);
    }

    fn track(&mut self, chat_id: i64, message_id: i32) {
        // updateDeleteMessages carries account-wide ids. Channels (including
        // supergroups) have an independent id sequence and their own updates.
        if !non_channel_dialog(chat_id) || message_id <= 0 { return; }
        if self.messages.entry(message_id).or_default().insert(chat_id) {
            self.message_order.push_back((chat_id, message_id));
        }
        while self.messages.len() > MAX_CACHED_MESSAGES * 8 {
            let Some((chat, message)) = self.message_order.pop_front() else {
                break;
            };
            if let Some(chats) = self.messages.get_mut(&message) {
                chats.remove(&chat);
                if chats.is_empty() {
                    self.messages.remove(&message);
                }
            }
        }
    }

    fn forget(&mut self, chat_id: i64, message_id: i32) {
        if let Some(chats) = self.messages.get_mut(&message_id) {
            chats.remove(&chat_id);
            if chats.is_empty() {
                self.messages.remove(&message_id);
            }
        }
        self.message_order
            .retain(|item| *item != (chat_id, message_id));
    }

    fn deleted_by_dialog(&mut self, ids:Vec<i32>)->HashMap<Option<i64>, Vec<i32>> {
        let mut affected = HashMap::<Option<i64>, Vec<i32>>::new();
        for id in ids.into_iter().filter(|id| *id > 0) {
            if let Some(chats) = self.messages.remove(&id) {
                for chat in chats {
                    affected.entry(Some(chat)).or_default().push(id);
                    self.items.remove(&(chat,id));
                }
            } else {
                // An inactive history may still be in the UI after this cache evicts it.
                affected.entry(None).or_default().push(id);
            }
        }
        self.message_order.retain(|(_,id)|self.messages.contains_key(id));
        self.order.retain(|key|self.items.contains_key(key));
        affected
    }
}

pub(crate) fn non_channel_dialog(chat:i64)->bool{
    PeerId::from_bot_api_dialog_id(chat).is_some_and(|id|
        matches!(id.kind(),grammers_session::types::PeerKind::User | grammers_session::types::PeerKind::Chat))
}

#[test]
fn deletion_batch_is_partitioned_by_peer_and_never_matches_channel_ids() {
    let mut cache = MediaCache::new();
    let channel=-1_000_000_000_987;
    for (chat,id) in [(1,13),(-2,14),(channel,13),(channel,15),(1,16)] {
        cache.track(chat,id);
    }
    let mut affected=cache.deleted_by_dialog(vec![13,14,15]);
    assert_eq!(affected.remove(&Some(1)),Some(vec![13]));
    assert_eq!(affected.remove(&Some(-2)),Some(vec![14]));
    assert_eq!(affected.remove(&None),Some(vec![15]));
    assert!(affected.is_empty());
    assert_eq!(cache.message_order,VecDeque::from([(1,16)]));
}

enum TaskOutput {
    StoryViews{target:stories::Target,result:Result<stories::views::Page,String>},
    StatusTiming(presence::Timing),
    StatusSent{serial:u64,online:bool,success:bool},
    Joined(joined::Reply),
    Scheduled(scheduled::Target, u64, Result<Option<scheduled::Batch>,String>),
    NotifyExceptions { account:i64,generation:u64,category:settings_notifications::Category,
        result:Result<settings_notifications::exceptions::Loaded,String> },
    PrivacyOverview {
        account: i64,
        generation: u64,
        action: settings_privacy::OverviewAction,
        result: Result<settings_privacy::OverviewValues, String>,
    },
    Websites {
        account:i64,
        generation:u64,
        action:settings_devices::websites::Action,
        result:Result<settings_devices::websites::List,String>,
    },
    ReactionPoll {
        chat_id: i64,
        message_ids: Vec<i32>,
        started: Instant,
        batch: reactions::ReactionBatch,
    },
    PeerProfilePage {
        account: i64,
        generation: u64,
        chat: i64,
        token: u64,
        result: Result<peer_info::Page, String>,
    },
    ChannelTools {
        account: i64,
        chat: i64,
        token: u64,
        result: Result<channel_tools::Loaded, String>,
    },
    DirectTopics { account: i64, generation: u64, chat: i64, token: u64, result: saved::DirectSources },
    OpenPeer {
        account: i64,
        generation: u64,
        token: u64,
        result: Result<Peer, String>,
    },
    Directory {
        account: i64,
        token: u64,
        result: Result<directory::ResultPage, String>,
    },
    None,
    GlobalSearch {
        request_id: u64,
        result: Result<search::Page, InvocationError>,
    },
    CallLogReply { request_id:u64, result:Result<call_log::Outcome,String> },
    CallLog {
        request_id: u64,
        result: Result<call_log::Page, InvocationError>,
    },
    SearchMessageContext {
        chat_id: i64,
        message_id: i32,
        request_id: u64,
        result: Result<(LoadedHistory, bool), InvocationError>,
    },
    ForwardAuthors {
        account_id: i64,
        generation: u64,
        origin: avatars::ForwardOrigin,
        sources: HashMap<i64, i32>,
        result: std::result::Result<Vec<Peer>, InvocationError>,
    },
    Avatar {
        chat_id: i64,
        image: avatars::AvatarResult,
        discovered: Option<Peer>,
    },
    Authenticated {
        account: Account,
        generation: u64,
    },
    CodeSent {
        result: auth::SentCodeResult,
        generation: u64,
    },
    EmailCodeSent {
        token: auth::EmailCodeState,
        generation: u64,
    },
    PasswordRequired {
        token: auth::PasswordState,
        generation: u64,
    },
    RecoverySent {
        pattern: String,
        generation: u64,
    },
    Authorized {
        authorization: tl::enums::auth::Authorization,
        generation: u64,
    },
    Profile {
        result: std::result::Result<Option<profile::UserProfile>, InvocationError>,
        account_id: i64,
        generation: u64,
    },
    SignUpRequired {
        terms: Option<tl::enums::help::TermsOfService>,
        generation: u64,
    },
    LoginError {
        generation: u64,
        message: String,
        login: Option<auth::SentCodeState>,
        password: Option<auth::PasswordState>,
        reset: bool,
    },
    Dialogs {
        cursor: Option<archive::DialogCursor>,
        result: std::result::Result<archive::DialogPage, InvocationError>,
        generation: u64,
    },
    Pins {
        folder_id: i32,
        generation: u64,
        revision: u64,
        result: std::result::Result<HashMap<i64, usize>, InvocationError>,
    },
    Archive {
        generation: u64,
        result: std::result::Result<Vec<LoadedDialog>, InvocationError>,
    },
    Messages {
        chat_id: i64,
        direction: HistoryDirection,
        request_id: u64,
        result: std::result::Result<LoadedHistory, InvocationError>,
    },
    ResolvedMessages {
        chat_id: i64,
        reference: PeerRef,
        request_id: u64,
        result: std::result::Result<LoadedHistory, InvocationError>,
    },
    AttachmentSent {
        chat_id: i64,
        draft: String,
        result: Box<std::result::Result<TelegramMessage, String>>,
    },
    Filters {
        generation: u64,
        result: std::result::Result<tl::types::messages::DialogFilters, InvocationError>,
    },
    FolderSaved {
        account: i64,
        generation: u64,
        token: u64,
        result: Result<settings_folders::Outcome, String>,
    },
    SavedPage {
        account: i64,
        generation: u64,
        id: u64,
        result: Result<saved::Page, String>,
    },
    FilterDialogs {
        generation: u64,
        result: std::result::Result<Vec<(LoadedDialog, filters::DialogPresence)>, InvocationError>,
    },
    DiscoveryLoaded {
        account: i64, generation:u64,
        stealth: Option<stories::stealth::Mode>,
        top_peers: Vec<search::TopPeerEntry>,
        stories: Vec<crate::media::stories::StoriesEntry>,
    },
    SignedOut,
    SignOutFailed,
}

enum ConnectionControl {
    Reconnect(Settings),
    Shutdown,
}

async fn run(
    mut settings: Settings,
    session_path: PathBuf,
    passcode: crate::security::Lock,
    mut commands: async_mpsc::UnboundedReceiver<Command>,
    events: EventSender,
) {
    let mut recovery = connection::recovery::Recovery::default();
    loop {
        match connect(
            settings.clone(),
            session_path.clone(),
            passcode.clone(),
            &mut commands,
            events.clone(),
        )
        .await
        {
            Ok(ConnectionControl::Reconnect(new_settings)) => {
                recovery = connection::recovery::Recovery::default();
                settings = new_settings;
            }
            Ok(ConnectionControl::Shutdown) => break,
            Err(error) => {
                error!("Telegram connection failed: {error:#}");
                send_error(&events, ErrorScope::Connect, display_error(&error));
                match recovery.wait(&error, &mut commands, &events).await {
                    Some(ConnectionControl::Reconnect(new_settings)) => {
                        recovery = connection::recovery::Recovery::default();
                        settings = new_settings;
                    }
                    Some(ConnectionControl::Shutdown) => return,
                    None => continue,
                }
            }
        }
    }
}

async fn connect(
    settings: Settings,
    session_path: PathBuf,
    passcode: crate::security::Lock,
    commands: &mut async_mpsc::UnboundedReceiver<Command>,
    events: EventSender,
) -> Result<ConnectionControl> {
    let protected = crate::security::ProtectedSession::open(passcode, &session_path)
        .await.with_context(|| format!("Не удалось открыть {}", session_path.display()))?;
    let session = protected.inner();
    let api_id = settings.api_id.context("Не указан Telegram API ID")?;
    let monitor=connection::Monitor::for_session(session.as_ref());
    let _=events.send(Event::Connecting(monitor.clone()));
    let preferences=settings.connection.preferences()?;
    #[cfg(windows)]
    let web_host=Some(Arc::new(proxy_host::Host) as Arc<dyn rayugram_connection::WebHost>);
    #[cfg(not(windows))]
    let web_host=None;
    let parameters = ConnectionParams {
        route:preferences.route(web_host)?,
        on_home_state:Some(monitor.observer(events.context.clone())),
        device_model: settings_devices::device_model(&settings.custom_device_model),
        app_version: env!("CARGO_PKG_VERSION").into(),
        system_lang_code: "ru".into(),
        lang_code: settings.language.code().to_owned(),
        updates_channel_capacity: NonZeroUsize::new(4096).expect("nonzero update capacity"),
        retry_policy: Box::new(AutoSleep {
            tries: NonZeroU32::new(2).unwrap(),
            ..AutoSleep::default()
        }),
        ..Default::default()
    };
    let SenderPool {
        runner,
        handle,
        updates,
    } = SenderPool::with_configuration(protected, api_id, parameters);
    let pool_handle = handle.thin.clone();
    let client = Client::new(handle);
    let mut pool_task = tokio::spawn(runner.run());

    let limit=if preferences.active().is_some_and(|p|p.kind==rayugram_connection::Kind::Web){60}else{20};
    let mut buffered=VecDeque::new();
    let result={
        let login=tokio::time::timeout(Duration::from_secs(limit),client.get_me());
        tokio::pin!(login);
        loop{
            tokio::select!{
                account=&mut login=>break account,
                command=commands.recv()=>match command{
                    Some(Command::Reconnect{settings})=>{
                        pool_task.abort();
                        let _=pool_task.await;
                        return Ok(ConnectionControl::Reconnect(settings));
                    }
                    Some(Command::Shutdown)|None=>{
                        pool_task.abort();
                        let _=pool_task.await;
                        return Ok(ConnectionControl::Shutdown);
                    }
                    Some(command)=>buffered.push_back(command),
                }
            }
        }
    };
    let account=match result{
        Ok(Ok(user)) => Some(account_from_user(&user)),
        Ok(Err(InvocationError::Rpc(error))) if error.code == 401 => None,
        error=>{
            client.disconnect();
            pool_task.abort();
            let _=pool_task.await;
            for command in buffered {
                connection::recovery::reject(command, &events);
            }
            return Err(match error{
                Ok(Err(error))=>error.into(),
                Err(timeout)=>anyhow::Error::from(timeout).context("Тайм-аут подключения к Telegram"),
                Ok(Ok(_))=>unreachable!("successful get_me handled above"),
            });
        }
    };

    let auth = Arc::new(Mutex::new(AuthFlow {
        api_id: settings.api_id.unwrap_or_default(),
        api_hash: settings.api_hash.clone(),
        passkey: None,
        login: None,
        password: None,
        signup_terms: None,
    }));
    let result = drive_connection(
        client.clone(),
        pool_handle,
        session,
        auth,
        updates,
        account,
        startup_cache::Cache::new(&session_path),
        settings.clone(),
        buffered,
        commands,
        events.clone(),
    )
    .await;

    client.disconnect();
    if tokio::time::timeout(Duration::from_secs(5), &mut pool_task)
        .await
        .is_err()
    {
        pool_task.abort();
        let _ = pool_task.await;
    }
    result
}

#[allow(clippy::too_many_arguments)]
async fn drive_connection(
    client: Client,
    pool_handle: SenderPoolHandle,
    session: Arc<SqliteSession>,
    auth: Arc<Mutex<AuthFlow>>,
    updates: async_mpsc::Receiver<UpdatesLike>,
    account: Option<Account>,
    cache: startup_cache::Cache,
    settings: Settings,
    mut buffered:VecDeque<Command>,
    commands: &mut async_mpsc::UnboundedReceiver<Command>,
    events: EventSender,
) -> Result<ConnectionControl> {
    let mut tasks = JoinSet::new();
    let mut reply_queue = reply_batch::Queue::default();
    let clock_client = client.clone();
    let clock_context = events.context.clone();
    tasks.spawn(async move {
        let (changed,timing)=clock::sync(&clock_client).await;
        if changed {clock_context.request_repaint();}
        TaskOutput::StatusTiming(timing)
    });
    let mut global_search = HashMap::<u64, AbortHandle>::new();
    let mut gif_request: Option<AbortHandle> = None;
    let gif_bot = Arc::new(tokio::sync::OnceCell::new());
    let mut search_context = HashMap::<u64, AbortHandle>::new();
    let mut story_download: Option<AbortHandle> = None;
    let mut story_covers = HashMap::<(i64, i32), AbortHandle>::new();
    let cover_slots = Arc::new(Semaphore::new(2));
    let mut peers = HashMap::<i64, PeerRef>::new();
    let mut update_receiver = Some(updates);
    let (live_sender, live_receiver) = async_mpsc::channel(256);
    let mut live_sender = Some(live_sender);
    let mut live_updates = Some(live_receiver);
    let mut update_task = None;
    let (active_channel, watched_channel) = tokio::sync::watch::channel(Vec::new());
    let (stop_updates, stop_signal) = tokio::sync::oneshot::channel();
    let mut stop_signal = Some(stop_signal);
    let mut dialog_iterator: Option<Option<archive::DialogCursor>> = None;
    let mut dialog_generation = 0_u64;
    let mut membership = joined::Resolver::default();
    let mut pin_revisions = HashMap::<i32, u64>::new();
    let mut dialog_filters = filters::Filters::new(0);
    let mut filter_dialogs = HashMap::<i64, filters::FilterDialog>::new();
    let mut media_items = MediaCache::new();
    let mut avatars = avatars::AvatarRegistry::default();
    let mut viewer_media: Option<AbortHandle> = None;
    let mut viewer_items: Option<AbortHandle> = None;
    let mut known_reactor_names = HashSet::new();
    let avatar_limit = Arc::new(Semaphore::new(8));
    let forum_limit = Arc::new(Semaphore::new(3));
    let media_limit = Arc::new(Semaphore::new(4));
    let attachment_limit = Arc::new(Semaphore::new(MAX_PARALLEL_ATTACHMENTS));
    let auth_generation = Arc::new(AtomicU64::new(0));
    let name_color_request = Arc::new(AtomicU64::new(0));
    let qr_notify = Arc::new(Notify::new());
    let mut status = presence::State::default();
    let mut active_auth: Option<AbortHandle> = None;
    let mut authorized = account.is_some();
    let mut takeout = history_menu::export::Session::default();
    let mut signing_out = false;
    let mut current_account_id = 0_i64;

    if let Some(account) = account {
        current_account_id = account.id;
        dialog_filters = filters::Filters::new(account.id);
        let _ = events.send(Event::Ready {
            account,
            generation: 0,
        });
        let (snapshot, sender) = (cache.clone(), events.clone());
        let owner = current_account_id;
        tasks.spawn_blocking(move || {
            if let Some(chats) = snapshot.load_dialogs(owner) {
                let filters = snapshot.load_filters(owner).map(|stored| {
                    let mut filters = filters::Filters::new(owner);
                    filters.apply_snapshot(stored);
                    (filters.iter().cloned().collect(), filters.tags_enabled())
                });
                sender.send(Event::CachedDialogs { chats, filters });
            }
            TaskOutput::None
        });
        spawn_dialogs(
            &mut tasks,
            client.clone(),
            session.clone(),
            &mut dialog_generation,
        );
        spawn_discovery(&mut tasks, client.clone(), current_account_id, 0);
    } else {
        let _ = events.send(Event::NeedPhone);
        let config_client = client.clone();
        let config_events = events.clone();
        tasks.spawn(async move {
            config_events.send(Event::LoginPasskeys(passkeys::enabled(&config_client).await));
            TaskOutput::None
        });
        let client = client.clone();
        let events = events.clone();
        tasks.spawn(async move {
            let list = tl::functions::help::GetCountriesList {
                lang_code: "ru".into(),
                hash: 0,
            };
            let (countries, nearest) = tokio::join!(
                client.invoke(&list),
                client.invoke(&tl::functions::help::GetNearestDc {}),
            );
            let countries = match countries {
                Ok(tl::enums::help::CountriesList::List(list)) => countries::from_telegram(list),
                _ => Vec::new(),
            };
            let nearest = nearest.ok().map(|tl::enums::NearestDc::Dc(dc)| dc.country);
            events.send(Event::LoginCountries { countries, nearest });
            TaskOutput::None
        });
    }

    let mut calls = calls::Bridge::new(&client, &session, &events, settings.audio.clone());
    let control = loop {
        if authorized && let Some(receiver) = update_receiver.take() {
            update_task = Some(start_live_updates(
                client.clone(), receiver, live_sender.take().expect("live sender"),
                watched_channel.clone(), stop_signal.take().expect("live stop signal"),
            ));
        }
        tokio::select! {
            _ = status.wake(), if authorized && !signing_out => status.poll(&client,&mut tasks,&events),
            command = async {
                if let Some(command)=buffered.pop_front(){Some(command)}else{commands.recv().await}
            } => {
                match command {
                    Some(Command::Reconnect { settings }) => break ConnectionControl::Reconnect(settings),
                    Some(Command::Shutdown) | None => break ConnectionControl::Shutdown,
                    Some(_) if signing_out => continue,
                    Some(Command::Call(action)) => {
                        if authorized { calls.action(current_account_id, action, &peers); }
                    }
                    Some(Command::WatchChannels(channel)) => {
                        active_channel.send_if_modified(|current| {
                            let changed = *current != channel;
                            *current = channel;
                            changed
                        });
                    }
                    Some(Command::RequestCode { phone, generation }) => {
                        if authorized { continue; }
                        auth_generation.store(generation, Ordering::SeqCst);
                        if let Some(task) = active_auth.take() { task.abort(); }
                        active_auth = Some(spawn_request_code(
                            &mut tasks,
                            client.clone(),
                            pool_handle.clone(),
                            session.clone(),
                            Arc::clone(&auth),
                            phone,
                            generation,
                            auth_generation.clone(),
                        ));
                    }
                    Some(Command::SignIn { code, generation }) => {
                        if authorized || generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        if let Some(task) = active_auth.take() { task.abort(); }
                        active_auth = Some(spawn_sign_in(&mut tasks, client.clone(), Arc::clone(&auth), code, generation, auth_generation.clone()));
                    }
                    Some(Command::ResendCode { generation }) => {
                        if authorized || generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        if let Some(task) = active_auth.take() { task.abort(); }
                        active_auth = Some(spawn_resend_code(&mut tasks, client.clone(), Arc::clone(&auth), generation, auth_generation.clone()));
                    }
                    Some(Command::SignUp { first_name, last_name, generation }) => {
                        if authorized || generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        if let Some(task) = active_auth.take() { task.abort(); }
                        active_auth = Some(spawn_sign_up(&mut tasks, client.clone(), Arc::clone(&auth), first_name, last_name, generation, auth_generation.clone()));
                    }
                    Some(Command::RequestEmailCode { email, generation }) => {
                        if authorized || generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        if let Some(task) = active_auth.take() { task.abort(); }
                        active_auth = Some(spawn_email_code(&mut tasks, client.clone(), Arc::clone(&auth), email, generation, auth_generation.clone()));
                    }
                    Some(Command::VerifyEmail { code, generation }) => {
                        if authorized || generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        if let Some(task) = active_auth.take() { task.abort(); }
                        active_auth = Some(spawn_verify_email(&mut tasks, client.clone(), Arc::clone(&auth), code, generation, auth_generation.clone()));
                    }
                    Some(Command::RequestPasswordRecovery { generation }) => {
                        if authorized || generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        if let Some(task) = active_auth.take() { task.abort(); }
                        active_auth = Some(spawn_request_recovery(&mut tasks, client.clone(), generation, auth_generation.clone()));
                    }
                    Some(Command::RecoverPassword { code, generation }) => {
                        if authorized || generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        if let Some(task) = active_auth.take() { task.abort(); }
                        active_auth = Some(spawn_recover_password(&mut tasks, client.clone(), code, generation, auth_generation.clone()));
                    }
                    Some(Command::CheckPassword { password, generation }) => {
                        if authorized || generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        if let Some(task) = active_auth.take() { task.abort(); }
                        active_auth = Some(spawn_check_password(&mut tasks, client.clone(), Arc::clone(&auth), password, generation, auth_generation.clone()));
                    }
                    Some(Command::StartQr { generation, except_ids }) => {
                        if authorized { continue; }
                        auth_generation.store(generation, Ordering::SeqCst);
                        if let Some(task) = active_auth.take() { task.abort(); }
                        active_auth = Some(spawn_qr_login(
                            &mut tasks,
                            client.clone(),
                            pool_handle.clone(),
                            session.clone(),
                            Arc::clone(&auth),
                            auth_generation.clone(),
                            generation,
                            qr_notify.clone(),
                            events.clone(),
                            except_ids,
                        ));
                    }
                    Some(Command::StartPasskey { generation, parent }) => {
                        if authorized { continue; }
                        auth_generation.store(generation, Ordering::SeqCst);
                        if let Some(task) = active_auth.take() { task.abort(); }
                        active_auth = Some(tasks.spawn(passkeys::Login {
                            client: client.clone(),
                            session: session.clone(),
                            flow: auth.clone(),
                            active: auth_generation.clone(),
                            generation,
                            parent,
                            events: events.clone(),
                        }.run()));
                    }
                    Some(Command::CancelLogin) => {
                        auth_generation.fetch_add(1, Ordering::SeqCst);
                        if let Some(task) = active_auth.take() { task.abort(); }
                        let state = {
                            let mut flow = auth.lock().await;
                            flow.passkey = None;
                            flow.password = None;
                            flow.signup_terms = None;
                            flow.login.take()
                        };
                        if let Some(state) = state {
                            let cancel_client = client.clone();
                            tasks.spawn(async move {
                                if let Err(error) = auth::cancel_code(&cancel_client, &state).await {
                                    warn!("Failed to cancel the login code: {error}");
                                }
                                TaskOutput::None
                            });
                        }
                    }
                    Some(Command::LoadNameColor { account, generation, id }) => {
                        if !authorized || account != current_account_id || generation != auth_generation.load(Ordering::SeqCst)
                            || (id.wrapping_sub(name_color_request.load(Ordering::SeqCst)) as i64) <= 0
                        {
                            continue;
                        }
                        name_color_request.store(id, Ordering::SeqCst);
                        let (client, events, latest) = (client.clone(), events.clone(), auth_generation.clone());
                        let request = name_color_request.clone();
                        tasks.spawn(async move {
                            let result = name_color::load(&client, account).await.map_err(|error| error.to_string());
                            if generation == latest.load(Ordering::SeqCst) && id == request.load(Ordering::SeqCst) {
                                events.send(Event::NameColorLoaded { account, generation, id, result });
                            }
                            TaskOutput::None
                        });
                    }
                    Some(Command::SetNameColor { account, generation, id, change }) => {
                        if !authorized || account != current_account_id || generation != auth_generation.load(Ordering::SeqCst)
                            || (id.wrapping_sub(name_color_request.load(Ordering::SeqCst)) as i64) <= 0
                        {
                            continue;
                        }
                        name_color_request.store(id, Ordering::SeqCst);
                        let (client, events, latest) = (client.clone(), events.clone(), auth_generation.clone());
                        let request = name_color_request.clone();
                        tasks.spawn(async move {
                            let is_current = || generation == latest.load(Ordering::SeqCst) && id == request.load(Ordering::SeqCst);
                            let result = name_color::update(&client, account, change, is_current)
                                .await.map_err(|error| error.to_string());
                            if is_current() {
                                events.send(Event::NameColorSet { account, generation, id, result });
                            }
                            TaskOutput::None
                        });
                    }
                    Some(Command::PhoneSuggestion { account, generation, dismiss }) => {
                        if authorized && account == current_account_id && generation == auth_generation.load(Ordering::SeqCst) {
                            let client = client.clone();
                            let events = events.clone();
                            tasks.spawn(async move {
                                let result = profile::phone_suggestion(&client, dismiss).await.map_err(|e| e.to_string());
                                events.send(Event::PhoneSuggested { account, generation, result });
                                TaskOutput::None
                            });
                        }
                    }
                    Some(Command::LoadProfile { account_id, generation }) => {
                        if !authorized
                            || account_id != current_account_id
                            || generation != auth_generation.load(Ordering::SeqCst)
                        {
                            continue;
                        }
                        spawn_profile(
                            &mut tasks,
                            client.clone(),
                            account_id,
                            generation,
                            auth_generation.clone(),
                        );
                    }
                    Some(Command::PeerInfo { account, chat, token }) => {
                        if authorized && account == current_account_id {
                            let labels = client.clone();
                            tasks.spawn(async move {
                                settings_security::labels::load_profile(&labels).await;
                                TaskOutput::None
                            });
                            let cached = peers.get(&chat).copied().or_else(|| (account == chat).then(|| PeerRef {
                                id: PeerId::self_user(), auth: Default::default(),
                            }));
                            let session = session.clone();
                            let client = client.clone();
                            let events = events.clone();
                            tasks.spawn(async move {
                                let result = peer_info::read_profile(async {
                                    let peer = match (cached, PeerId::from_bot_api_dialog_id(chat)) {
                                        (Some(peer), _) => Some(peer),
                                        (_, Some(id)) => session.peer_ref(id).await.ok().flatten(),
                                        _ => None,
                                    };
                                    let result = match peer {
                                        Some(peer) => peer_info::load_for_session(&client,peer,session.home_dc_id().ok()).await.map_err(|e|display_error(&e)),
                                        None => Err("Чат недоступен".into()),
                                    };
                                    if let Ok(info) = &result {
                                        for linked in info.discussion.iter().chain(info.personal_channel.as_deref()){
                                            let _ = session.cache_peer(PeerInfo::from(linked)).await;
                                        }
                                    }
                                    result
                                }).await;
                                events.send(Event::PeerInfo { account, chat, token, result });
                                TaskOutput::None
                            });
                        }
                    }
                    Some(Command::PeerProfilePage { account, chat, token, request }) => {
                        if authorized && account == current_account_id {
                            let generation = auth_generation.load(Ordering::SeqCst);
                            let active = auth_generation.clone();
                            let cached=if account==chat && matches!(&request,peer_info::Request::Gift { .. } | peer_info::Request::Gifts(_) | peer_info::Request::Playlist(_)) {
                                Some(PeerRef{id:PeerId::self_user(),auth:Default::default()})
                            }else{
                                peers.get(&chat).copied().or_else(|| (account == chat).then(|| PeerRef {
                                    id: PeerId::self_user(), auth: Default::default(),
                                }))
                            };
                            let session = session.clone();
                            let client = client.clone();
                            let events = events.clone();
                            tasks.spawn(async move {
                                let block = match &request {
                                    peer_info::Request::Bot(peer_info::bot::Request::Block(value))=>Some(*value),
                                    _=>None,
                                };
                                use peer_info::Request as PageRequest;
                                let read_only = matches!(&request,
                                    PageRequest::OwnOverview { .. } | PageRequest::Overview { .. } | PageRequest::Media { .. } |
                                    PageRequest::MusicWindow { .. } | PageRequest::VoiceWindow { .. } |
                                    PageRequest::Members { .. } | PageRequest::Calendar { .. } |
                                    PageRequest::ShortPhoto(_) | PageRequest::ProfileDate { .. } |
                                    PageRequest::CollectibleUsername(_) | PageRequest::Gift { .. } |
                                    PageRequest::GiftValue(_) | PageRequest::CommonGroups(_) |
                                    PageRequest::Gifts(peer_info::gifts::Query::Preview | peer_info::gifts::Query::List(..) | peer_info::gifts::Query::Options(..)) |
                                    PageRequest::Playlist(peer_info::music::Query::List(_) | peer_info::music::Query::Ids)
                                );
                                let operation = async {
                                    match story_peer(&session, cached, chat).await {
                                        Ok(_) if active.load(Ordering::SeqCst)!=generation=>Err("Сеанс изменился".into()),
                                        Ok(peer) => peer_info::page(&client, &session, peer, request).await
                                            .map_err(|error| display_error(&error)),
                                        Err(error) => Err(error.to_string()),
                                    }
                                };
                                let result = if read_only {
                                    peer_info::read_profile(operation).await
                                } else {
                                    operation.await
                                };
                                if result.is_ok() && let Some(blocked)=block {
                                    events.send(Event::PeerBlocked{account,generation,target:chat,blocked});
                                }
                                TaskOutput::PeerProfilePage { account, generation, chat, token, result }
                            });
                        }
                    }
                    Some(Command::StoreSettings { account, generation, token, query, action }) => {
                        if !authorized || account != current_account_id || generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        let target = match &action {
                            store_settings::Request::BotInvoice { source, .. } =>
                                source.chat().map(|id| (id, peers.get(&id).copied())),
                            store_settings::Request::GiftForm { recipient, reference: None, .. }
                            | store_settings::Request::PremiumGiftForm { recipient, reference: None, .. } => {
                                Some((*recipient, peers.get(recipient).copied()))
                            }
                            _ => None,
                        };
                        let (client, session, events, latest) = (client.clone(), session.clone(), events.clone(), auth_generation.clone());
                        tasks.spawn(async move {
                            let result = async {
                                let peer = match target {
                                    Some((id, cached)) => Some(story_peer(&session, cached, id).await?),
                                    None => None,
                                };
                                anyhow::ensure!(latest.load(Ordering::SeqCst) == generation, "Сессия изменилась");
                                store_settings::run(&client, &session, action, peer).await
                            }.await.map_err(|error| error.downcast_ref::<InvocationError>().map_or_else(|| error.to_string(), rpc_error));
                            events.send(Event::StoreSettings { account, generation, token, query, result });
                            TaskOutput::None
                        });
                    }
                    Some(Command::LoadDialogAlbum { account, generation, key, token }) => {
                        if !authorized || account != current_account_id || generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        let reference = peers.get(&key.chat).copied();
                        let (client, session, events) = (client.clone(), session.clone(), events.clone());
                        tasks.spawn(async move {
                            let load = async {
                                let peer = story_peer(&session, reference, key.chat).await?;
                                dialog_album::load(&client, peer, key).await
                            };
                            let preview = tokio::time::timeout(std::time::Duration::from_secs(15), load)
                                .await.ok().and_then(Result::ok).flatten();
                            events.send(Event::DialogAlbum { account, generation, key, token, preview });
                            TaskOutput::None
                        });
                    }
                    Some(Command::LoadForumPreview { account, generation, chat, token }) => {
                        if !authorized || account != current_account_id || generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        let reference = peers.get(&chat).copied();
                        let (client, session, events, slots) = (client.clone(), session.clone(), events.clone(), forum_limit.clone());
                        tasks.spawn(async move {
                            let topics = async {
                                let _permit = slots.acquire().await?;
                                let peer = story_peer(&session, reference, chat).await?;
                                Ok::<_, anyhow::Error>(forum_preview::load(&client, peer).await?)
                            }.await.ok();
                            events.send(Event::ForumPreview { account, generation, chat, token, topics });
                            TaskOutput::None
                        });
                    }
                    Some(Command::OpenPeer { account, generation, token, target }) => {
                        if !authorized || account != current_account_id || generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        let client = client.clone();
                        let session = session.clone();
                        tasks.spawn(async move {
                            let result = directory::resolve(&client, &session, target).await.map_err(|error| error.to_string());
                            TaskOutput::OpenPeer { account, generation, token, result }
                        });
                    }
                    Some(Command::Directory { account, token, action }) => {
                        if authorized && account == current_account_id {
                            let client = client.clone();
                            tasks.spawn(async move {
                                let result = directory::execute(&client, action).await.map_err(|e| e.to_string());
                                TaskOutput::Directory { account, token, result }
                            });
                        }
                    }
                    Some(Command::Translation { account, chat, request }) => {
                        if authorized && account == current_account_id {
                            let reference = peers.get(&chat).copied();
                            let session = session.clone();
                            let client = client.clone();
                            let events = events.clone();
                            tasks.spawn(async move {
                                let peer = match (reference, PeerId::from_bot_api_dialog_id(chat)) {
                                    (Some(peer), _) => Some(peer),
                                    (_, Some(id)) => session.peer_ref(id).await.ok().flatten(),
                                    _ => None,
                                };
                                let reply = translation::execute(&client, account, chat, peer, request).await;
                                events.send(Event::Translation(reply));
                                TaskOutput::None
                            });
                        }
                    }
                    Some(Command::RefreshAvatars) => {
                        avatars.reset_requests();
                    }
                    Some(Command::LoadForwardAuthors { account_id, generation, chat_id, sources }) => {
                        if !authorized || current_account_id != account_id
                            || generation != auth_generation.load(Ordering::SeqCst)
                        {
                            continue;
                        }
                        let Some(origin) = avatars::ForwardOrigin::resolve(
                            account_id, chat_id, peers.get(&chat_id).copied(),
                        ) else { continue; };
                        avatars.resolve_forward_authors(
                            &mut tasks, client.clone(), account_id, generation, origin, sources, &events,
                        );
                    }

                    Some(Command::Spoken {account,generation,request}) => {
                        if authorized && current_account_id==account && auth_generation.load(Ordering::SeqCst)==generation {
                            let (client,events,session,active)=(client.clone(),events.clone(),session.clone(),auth_generation.clone());
                            let cached=request.chat().and_then(|chat|peers.get(&chat).copied());
                            tasks.spawn(async move {
                                if let Some(reply)=spoken::handle(&client,&session,cached,&active,generation,request).await
                                    && active.load(Ordering::SeqCst)==generation {
                                    events.send(Event::Spoken{account,generation,reply});
                                }
                                TaskOutput::None
                            });
                        }
                    }
                    #[cfg(windows)]
                    Some(Command::InlineVideo { account, chat, message, media, size, cacheable, mut reply }) => {
                        if authorized && current_account_id == account && !reply.is_closed() {
                            let storage=cacheable.then(||(cache.media.clone(),account));
                            let cached = media_items.get(&(chat, message)).cloned();
                            let (client, session) = (client.clone(), session.clone());
                            let reference = peers.get(&chat).copied();
                            tasks.spawn(async move {
                                let load = async {
                                    let peer = story_peer(&session, reference, chat).await.ok();
                                    media_view::inline(client, peer, cached, message, media, size, storage).await
                                };
                                tokio::select! {
                                    _ = reply.closed() => {},
                                    result = load => if let Some(source) = result { let _ = reply.send(source); },
                                }
                                TaskOutput::None
                            });
                        }
                    }
                    Some(Command::LoadViewerMedia { detached,token, chat, message, media, progressive,cacheable }) => {
                        let storage=cacheable.then(||(cache.media.clone(),current_account_id));
                        if let Some(task) = viewer_media.take() { task.abort(); }
                        let detached_source=detached.is_some();
                        let cached = detached.map(|m|*m).or_else(||media_items.get(&(chat, message)).cloned());
                        let (client, events, session) = (client.clone(), events.clone(), session.clone());
                        let reference = peers.get(&chat).copied();
                        viewer_media = Some(tasks.spawn(async move {
                            let peer = if detached_source { None }else{ story_peer(&session, reference, chat).await.ok() };
                            let result = media_view::load(&client, peer, cached, message, media, progressive,storage).await
                                .map_err(|error| error.downcast_ref::<InvocationError>().map_or_else(|| format!("{error:#}"), rpc_error));
                            events.send(Event::ViewerMediaLoaded { token, result });
                            TaskOutput::None
                        }));
                    }
                    Some(Command::LoadViewerItems { token, chat, around, topic, group }) => {
                        if let Some(task) = viewer_items.take() { task.abort(); }
                        let (client, events, session) = (client.clone(), events.clone(), session.clone());
                        let reference = peers.get(&chat).copied();
                        viewer_items = Some(tasks.spawn(async move {
                            let result = match story_peer(&session, reference, chat).await {
                                Ok(peer) => media_view::nearby(&client, peer, around, topic, group).await,
                                Err(error) => Err(error),
                            }.map_err(|error| format!("{error:#}"));
                            events.send(Event::ViewerItemsLoaded { token, result });
                            TaskOutput::None
                        }));
                    }
                    Some(Command::CancelViewerLoads) => {
                        if let Some(task) = viewer_media.take() { task.abort(); }
                        if let Some(task) = viewer_items.take() { task.abort(); }
                    }
                    Some(Command::LoadAvatar { chat_id }) => {
                        let reference = match peers.get(&chat_id).copied() {
                            Some(reference) => Some(reference),
                            None => match PeerId::from_bot_api_dialog_id(chat_id) {
                                Some(id) => session.peer_ref(id).await.ok().flatten(),
                                None => None,
                            },
                        };
                        avatars.request(
                            &mut tasks,
                            client.clone(),
                            chat_id,
                            reference,
                            avatar_limit.clone(),
                            avatars::AvatarCache { storage: cache.clone(), account: current_account_id },
                            events.clone(),
                        );
                    }
                    Some(Command::SaveFolder {
                        account,
                        generation,
                        token,
                        request,
                    }) => {
                        if authorized
                            && account == current_account_id
                            && generation == auth_generation.load(Ordering::SeqCst)
                        {
                            let references = request.ids().iter()
                                .filter_map(|id| peers.get(id).copied().map(|p| (*id, p)))
                                .collect();
                            let client = client.clone();
                            tasks.spawn(async move {
                                let result =
                                    settings_folders::save(&client, account, references, request).await;
                                TaskOutput::FolderSaved {
                                    token,
                                    account,
                                    generation,
                                    result,
                                }
                            });
                        }
                    }
                    Some(Command::EmojiStatus { account,generation,action }) => {
                        if authorized && account == current_account_id
                            && generation == auth_generation.load(Ordering::SeqCst)
                        {
                            let client=client.clone();
                            let events=events.clone();
                            tasks.spawn(async move {
                                let result=emoji_status::run(&client,action).await;
                                events.send(Event::EmojiStatus{account,generation,result});
                                TaskOutput::None
                            });
                        }
                    }
                    Some(Command::StyleGifts{account,generation,request}) => {
                        if authorized && account==current_account_id && generation==auth_generation.load(Ordering::SeqCst) {
                            let (client,latest)=(client.clone(),auth_generation.clone());
                            tasks.spawn(async move {
                                request.run(&client,account,||generation==latest.load(Ordering::SeqCst)).await;
                                TaskOutput::None
                            });
                        }
                    }
                    Some(Command::ProfileQuery {account,generation,query}) => {
                        if authorized && account==current_account_id && generation==auth_generation.load(Ordering::SeqCst) {
                            let client=client.clone();
                            tasks.spawn(async move {
                                query.run(&client).await;
                                TaskOutput::None
                            });
                        }
                    }
                    Some(Command::ProfilePhotos{account,generation,request,mut reply}) => {
                        if authorized && account == current_account_id && generation == auth_generation.load(Ordering::SeqCst) {
                            let client=client.clone();
                            tasks.spawn(async move {
                                if matches!(request,profile_photos::Request::PeerChange(_)) {
                                    // Finish an explicitly confirmed write even if the viewer closes.
                                    let _=reply.send(profile_photos::load(&client,request).await);
                                } else {
                                    tokio::select! {
                                        biased;
                                        _ = reply.closed()=>(),
                                        data = profile_photos::load(&client,request)=>{let _=reply.send(data);}
                                    }
                                }
                                TaskOutput::None
                            });
                        }
                    }
                    Some(Command::ChangeProfilePhoto{account,generation,change}) => {
                        if authorized && account == current_account_id && generation == auth_generation.load(Ordering::SeqCst) {
                            let (client,events)=(client.clone(),events.clone());
                            tasks.spawn(async move {
                                let result=profile_photos::apply(&client,change).await;
                                events.send(Event::ProfilePhotoChanged{account,generation,result});
                                TaskOutput::None
                            });
                        }
                    }
                    Some(Command::EditProfile {
                        account,
                        generation,
                        change,
                    }) => {
                        if authorized
                            && account == current_account_id
                            && generation == auth_generation.load(Ordering::SeqCst)
                        {
                            let client = client.clone();
                            let events = events.clone();
                            tasks.spawn(async move {
                                let result = settings_profile::save(&client, change).await;
                                events.send(Event::ProfileEdited {
                                    account,
                                    generation,
                                    result,
                                });
                                TaskOutput::None
                            });
                        }
                    }
                    Some(Command::Websites { account,generation,action }) => {
                        if authorized && account == current_account_id && generation == auth_generation.load(Ordering::SeqCst) {
                            let client=client.clone();
                            tasks.spawn(async move {
                                let result=settings_devices::websites::run(&client,action).await;
                                TaskOutput::Websites { account,generation,action,result }
                            });
                        }
                    }
                    Some(Command::Devices {
                        account,
                        generation,
                        action,
                    }) => {
                        if authorized
                            && account == current_account_id
                            && generation == auth_generation.load(Ordering::SeqCst)
                        {
                            let client = client.clone();
                            let events = events.clone();
                            tasks.spawn(async move {
                                let result = settings_devices::run(&client, action).await;
                                events.send(Event::Devices {
                                    account,
                                    generation,
                                    result,
                                });
                                TaskOutput::None
                            });
                        }
                    }
                    Some(Command::NotifyCategory {
                        account,
                        generation,
                        category,
                        change,
                    }) => {
                        if authorized
                            && account == current_account_id
                            && generation == auth_generation.load(Ordering::SeqCst)
                        {
                            let client = client.clone();
                            let events = events.clone();
                            tasks.spawn(async move {
                                let result = settings_notifications::run(&client, category, change).await;
                                events.send(Event::NotifyCategory {
                                    account,
                                    generation,
                                    category,
                                    result,
                                });
                                TaskOutput::None
                            });
                        }
                    }
                    Some(Command::Tone {account,generation,request}) => {
                        if authorized && account==current_account_id && generation==auth_generation.load(Ordering::SeqCst) {
                            let client=client.clone();
                            let events=events.clone();
                            tasks.spawn(async move{
                                let reply=settings_notifications::tones::run(&client,request).await;
                                events.send(Event::Tone {account,generation,reply});
                                TaskOutput::None
                            });
                        }
                    }
                    Some(Command::NotifyExceptions {account,generation,category})=>{
                        if authorized && account==current_account_id && generation==auth_generation.load(Ordering::SeqCst) {
                            let client=client.clone();
                            tasks.spawn(async move{
                                let result=settings_notifications::exceptions::load(&client,category).await;
                                TaskOutput::NotifyExceptions {account,generation,category,result}
                            });
                        }
                    }
                    Some(Command::NotifyExtra { account, generation, action }) => {
                        if authorized
                            && account == current_account_id
                            && generation == auth_generation.load(Ordering::SeqCst)
                        {
                            let client = client.clone();
                            let events = events.clone();
                            tasks.spawn(async move {
                                let result = settings_notifications::extra(&client, action).await;
                                events.send(Event::NotifyExtra { account, generation, action, result });
                                TaskOutput::None
                            });
                        }
                    }
                    Some(Command::Language { request, reply }) => {
                        let client=client.clone();
                        tasks.spawn(async move {
                            language::run(client,request,reply).await;
                            TaskOutput::None
                        });
                    }
                    Some(Command::AccountSecurity { account, generation, request, reply }) => {
                        if authorized && account == current_account_id
                            && generation == auth_generation.load(Ordering::SeqCst)
                        {
                            let client = client.clone();
                            if matches!(&request, settings_security::Request::Password) {
                                let client=client.clone();
                                tasks.spawn(async move{
                                    settings_security::labels::load(&client).await;
                                    TaskOutput::None
                                });
                            }
                            tasks.spawn(async move {
                                let mut reply = reply;
                                if matches!(request, settings_security::Request::RegisterPasskey { .. }) {
                                    // Drop the WebAuthn future if its initiating box/account closed.
                                    tokio::select! {
                                        biased;
                                        _ = reply.closed() => {},
                                        result = settings_security::run(&client,request) => { let _ = reply.send(result); }
                                    }
                                } else if !reply.is_closed() {
                                    let _ = reply.send(settings_security::run(&client, request).await);
                                }
                                TaskOutput::None
                            });
                        }
                    }
                    Some(Command::PrivacyPhoto{account,generation,request,reply})=>{
                        if authorized && account==current_account_id && generation==auth_generation.load(Ordering::SeqCst){
                            let client=client.clone();
                            tasks.spawn(async move {
                                let _=reply.send(settings_privacy::photo::run(&client,request).await);
                                TaskOutput::None
                            });
                        }
                    }
                    Some(Command::PrivacyOverview { account, generation, action, peer }) => {
                        if authorized
                            && account == current_account_id
                            && generation == auth_generation.load(Ordering::SeqCst)
                        {
                            let client = client.clone();
                            let session = session.clone();
                            let reference = if let settings_privacy::OverviewAction::ChangeBlocked { target, .. }
                                | settings_privacy::OverviewAction::RemoveTop(target)
                                | settings_privacy::OverviewAction::RemoveTopApp(target)
                                | settings_privacy::OverviewAction::DialogTtl { target, .. } = action {
                                peer.or_else(|| peers.get(&target).copied())
                            } else {
                                None
                            };
                            tasks.spawn(async move {
                                let reference = match (reference, action) {
                                    (None, settings_privacy::OverviewAction::ChangeBlocked { target, .. }
                                        | settings_privacy::OverviewAction::RemoveTop(target)
                                        | settings_privacy::OverviewAction::RemoveTopApp(target)
                                        | settings_privacy::OverviewAction::DialogTtl { target, .. }) => {
                                        match PeerId::from_bot_api_dialog_id(target) {
                                            Some(id) => session.peer_ref(id).await.ok().flatten(),
                                            None => None,
                                        }
                                    }
                                    _ => reference,
                                };
                                let result = settings_privacy::overview(&client, account, action, reference).await;
                                TaskOutput::PrivacyOverview { account, generation, action, result }
                            });
                        }
                    }
                    Some(Command::SetFavoriteReaction { account, generation, value }) => {
                        if authorized && account == current_account_id
                            && generation == auth_generation.load(Ordering::SeqCst)
                        {
                            let client = client.clone();
                            let events = events.clone();
                            tasks.spawn(async move {
                                let request = tl::functions::messages::SetDefaultReaction {
                                    reaction: reactions::reaction_to_tl(&value),
                                };
                                let result = match client.invoke(&request).await {
                                    Ok(true) => Ok(()),
                                    Ok(false) => Err("Не удалось изменить быструю реакцию".into()),
                                    Err(error) => Err(error.to_string()),
                                };
                                events.send(Event::FavoriteReactionSaved { account, generation, value, result });
                                TaskOutput::None
                            });
                        }
                    }
                    Some(Command::LoadFavoriteReaction {
                        account,
                        generation,
                    }) => {
                        if authorized
                            && account == current_account_id
                            && generation == auth_generation.load(Ordering::SeqCst)
                        {
                            let client = client.clone();
                            let events = events.clone();
                            tasks.spawn(async move {
                                if let Ok(tl::enums::Config::Config(cfg)) =
                                    client.invoke(&tl::functions::help::GetConfig {}).await
                                {
                                    events.send(Event::RevokeLimits{account,generation,limits:(&cfg).into()});
                                    events.send(Event::Extra(account,Ok(extras::Reply::Delays(
                                        cfg.online_cloud_timeout_ms, cfg.notify_cloud_delay_ms, cfg.notify_default_delay_ms
                                    ))));
                                    let value = cfg
                                        .reactions_default
                                        .as_ref()
                                        .and_then(reactions::reaction_from_tl)
                                        .unwrap_or_else(|| {
                                            crate::reactions::model::ReactionId::Emoji("👍".into())
                                        });
                                    events.send(Event::FavoriteReaction {
                                        account,
                                        generation,
                                        value,
                                    });
                                }
                                TaskOutput::None
                            });
                        }
                    }
                    Some(Command::SavedPage{account,generation,id,request})=>{
                        if authorized && account==current_account_id && generation==auth_generation.load(Ordering::SeqCst){
                            let client=client.clone();tasks.spawn(async move{let result=saved::run(&client,account,request).await;TaskOutput::SavedPage{account,generation,id,result}});
                        }
                    }
                    Some(Command::ArchivePreferences {account,generation,id,change}) => {
                        if authorized && account==current_account_id && generation==auth_generation.load(Ordering::SeqCst) {
                            let client=client.clone();
                            let events=events.clone();
                            tasks.spawn(async move {
                                let result=archive_preferences::run(&client,change).await.map_err(|e| e.to_string());
                                events.send(Event::ArchivePreferences{account,generation,id,result});
                                TaskOutput::None
                            });
                        }
                    }
                    Some(Command::Privacy{account,generation,id,key,edit})=>{
                        if authorized && account==current_account_id && generation==auth_generation.load(Ordering::SeqCst){
                            let known=edit.as_ref().map(|e|e.user_ids().into_iter().filter_map(|id|peers.get(&id).map(|r|(id,*r))).collect()).unwrap_or_default();
                            let client=client.clone();let events=events.clone();tasks.spawn(async move{let result=settings_privacy::run(&client,account,key,edit,known).await;events.send(Event::Privacy{account,generation,id,key,result});TaskOutput::None});
                        }
                    }
                    Some(Command::DialogQuick(req)) => {
                        if !authorized || !req.current(current_account_id,auth_generation.load(Ordering::SeqCst)){continue}
                        let (peer,client,latest,events)=(peers.get(&req.chat).copied(),client.clone(),auth_generation.clone(),events.clone());
                        tasks.spawn(async move {
                            let current=||req.generation==latest.load(Ordering::SeqCst);
                            let result=if let Some(peer)=peer {dialog_quick::apply(&client,peer,req,current).await}else{Err("Чат недоступен".into())};
                            if current(){events.send(Event::DialogQuick(req,result));}
                            TaskOutput::None
                        });
                    }
                    Some(Command::RefreshDialogs) => {
                        dialog_iterator = None;
                        spawn_dialogs(
                            &mut tasks,
                            client.clone(),
                            session.clone(),
                            &mut dialog_generation,
                        );
                    }
                    Some(Command::StoryViews{target,offset})=>{
                        let stories::Target { account, peer:id, id:story, .. }=target;
                        if !authorized || !target.matches(current_account_id,auth_generation.load(Ordering::SeqCst))
                            || (id!=account && id>=-1_000_000_000_000) { continue; }
                        let reference=source_reference(current_account_id,id,peers.get(&id).copied());
                        let (session,client)=(session.clone(),client.clone());
                        tasks.spawn(async move{
                            let result=async {
                                let peer=story_peer(&session,reference,id).await?;
                                stories::views::load(&client,peer,story,offset).await
                            }.await.map_err(|e| e.to_string());
                            TaskOutput::StoryViews{target,result}
                        });
                    }
                    Some(Command::ViewStory{target,archive,stream})=>{
                        if !authorized || !target.matches(current_account_id,auth_generation.load(Ordering::SeqCst)) { continue; }
                        let (id,story_id)=(target.peer,target.id);
                        if let Some(task) = story_download.take() { task.abort(); }
                        let reference = source_reference(current_account_id,id,peers.get(&id).copied());
                        let client = client.clone();
                        let session = session.clone();
                        let events = events.clone();
                        story_download = Some(tasks.spawn(async move {
                            let result = async {
                                let peer = story_peer(&session, reference, id).await?;
                                stories::load(&client, peer, story_id, archive, stream).await
                            }.await.map_err(|error| error.to_string());
                            events.send(Event::StoryMedia(target, result));
                            TaskOutput::None
                        }));
                    }
                    Some(Command::InstallWallpaper(request)) => {
                        let client=client.clone();let events=events.clone();
                        tasks.spawn(async move {
                            if let Err(error)=client.invoke(&request).await {
                                send_error(&events,ErrorScope::General,format!("Фон применён локально. Telegram не сохранил выбор: {}",rpc_error(&error)));
                            }
                            TaskOutput::None
                        });
                    }
                    Some(Command::SearchGif { chat_id, token, query, offset }) => {
                        if let Some(task) = gif_request.take() { task.abort(); }
                        let gif_bot = Arc::clone(&gif_bot);
                        let client = client.clone();
                        let events = events.clone();
                        let peer = peers.get(&chat_id).copied();
                        gif_request = Some(tasks.spawn(async move {
                            let result = async {
                                let peer = peer.context("Чат ещё не синхронизирован")?;
                                if offset.is_empty() {
                                    tokio::time::sleep(Duration::from_millis(400)).await;
                                }
                                let bot = gif_bot.get_or_try_init(|| gif_picker::Bot::resolve(&client)).await?;
                                gif_picker::search(&client, bot, peer, query, offset).await
                            }.await.map_err(|error| error.to_string());
                            events.send(Event::GifSearchPage(token, result));
                            TaskOutput::None
                        }));
                    }
                    Some(Command::CancelGifSearch) => {
                        if let Some(task) = gif_request.take() { task.abort(); }
                    }
                    Some(Command::GifThumbnail(gif)) => {
                        let client = client.clone();
                        let events = events.clone();
                        tasks.spawn(async move {
                            let key = gif.key.clone();
                            let result = gif_picker::preview(&client, gif).await.map_err(|error| error.to_string());
                            events.send(Event::GifThumbnail(key, result));
                            TaskOutput::None
                        });
                    }
                    Some(Command::SendInlineGif {mut details, target,direct,key,schedule,silent,draft}) => {
                        reply::Details::resolve(&mut details,&peers);
                        if !authorized||target.account!=current_account_id||target.generation!=auth_generation.load(Ordering::SeqCst){continue;}
                        let (client,events,latest)=(client.clone(),events.clone(),auth_generation.clone());
                        let peer=peers.get(&target.chat).copied();
                        tasks.spawn(async move {
                            if target.generation!=latest.load(Ordering::SeqCst){return TaskOutput::None;}
                            let result=async{
                                let peer=peer.context("Чат ещё не синхронизирован")?;
                                anyhow::ensure!(target.matches_direct(direct.as_ref()),"Беседа недоступна");
                                gif_picker::send(&client,peer,key,target,direct,details,schedule,silent).await
                            }.await;
                            if target.generation!=latest.load(Ordering::SeqCst){return TaskOutput::None;}
                            match result {
                                Ok(Some(sent))=>TaskOutput::AttachmentSent {
                                    chat_id:target.chat,draft:String::new(),result:Box::new(Ok(sent)),
                                },
                                result=>{
                                    events.send(Event::AttachmentsFinished{target,scheduled:schedule.is_some(),draft,
                                        result:result.map(|_|()).map_err(|error|error.to_string())});
                                    TaskOutput::None
                                }
                            }
                        });
                    }
                    Some(Command::StickersByEmoji(request))=>{
                        if !authorized||request.account!=current_account_id||request.generation!=auth_generation.load(Ordering::SeqCst){continue;}
                        let client=client.clone();
                        let ctx=events.context.clone();
                        tasks.spawn(async move{
                            request.execute(client,ctx).await;
                            TaskOutput::None
                        });
                    }
                    Some(Command::StickerShelf(shelf)) => {
                        let client=client.clone();let events=events.clone();
                        tasks.spawn(async move {
                            events.send(Event::StickerPage(shelf,stickers::load(&client,shelf).await.map_err(|e|e.to_string())));
                            TaskOutput::None
                        });
                    }
                    Some(Command::PrepareGif {item,mut reply})=>{
                        let (client,ctx)=(client.clone(),events.context.clone());
                        tasks.spawn(async move{
                            tokio::select!{
                                biased;
                                _=reply.closed()=>(),
                                result=stickers::original(&client,&item.doc,512)=>{
                                    if reply.send(result).is_ok(){ctx.request_repaint();}
                                }
                            }
                            TaskOutput::None
                        });
                    }
                    Some(Command::AvatarSticker { item, side, mut reply }) => {
                        let client = client.clone();
                        let context = events.context.clone();
                        let cache = cache.clone();
                        tasks.spawn(async move {
                            // Closing the editor or picking another sticker drops the receiver.
                            tokio::select! {
                                biased;
                                _ = reply.closed() => (),
                                result = stickers::avatar_preview(&client, &cache, item, side) => {
                                    if reply.send(result).is_ok() {
                                        context.request_repaint();
                                    }
                                }
                            }
                            TaskOutput::None
                        });
                    }
                    Some(Command::GiftArtwork { item, side, mut reply }) => {
                        let client = client.clone();
                        let context = events.context.clone();
                        let cache = cache.clone();
                        tasks.spawn(async move {
                            // Closing this profile drops all its gallery receivers.
                            tokio::select! {
                                biased;
                                _ = reply.closed() => (),
                                result = stickers::preview_at_size(&client, Some(&cache), &item, side.clamp(80, 240), |_| {}) => {
                                    if reply.send(result.map(std::sync::Arc::unwrap_or_clone)
                                        .map_err(|e| e.to_string())).is_ok() {
                                        context.request_repaint();
                                    }
                                }
                            }
                            TaskOutput::None
                        });
                    }
                    Some(Command::StickerThumb(item)) => {
                        let client = client.clone();
                        let events = events.clone();
                        let cache = cache.clone();
                        tasks.spawn(async move {
                            send_sticker_preview(&client, &cache, item, &events).await;
                            TaskOutput::None
                        });
                    }
                    Some(Command::DownloadEmojiSet(request))=>{
                        if !authorized||request.account!=current_account_id||request.generation!=auth_generation.load(Ordering::SeqCst){continue;}
                        let (client,latest)=(client.clone(),auth_generation.clone());
                        tasks.spawn(async move{
                            let _=request.download(client,latest).await;
                            TaskOutput::None
                        });
                    }
                    Some(Command::StickerPacks(request)) => {
                        let stickers::packs::Request { account, generation, token, action } = *request;
                        if !authorized || account!=current_account_id || generation!=auth_generation.load(Ordering::SeqCst) {
                            continue;
                        }
                        let (client,events,latest) = (client.clone(),events.clone(),auth_generation.clone());
                        tasks.spawn(async move {
                            let result=stickers::packs::run(&client,action,generation,&latest)
                                .await.map(Box::new).map_err(|err|err.to_string());
                            if latest.load(Ordering::SeqCst)==generation {
                                events.send(Event::StickerPacks { account,generation,token,result });
                            }
                            TaskOutput::None
                        });
                    }
                    Some(Command::RecentEmojiDocuments{account,generation,ids}) => {
                        if !authorized || account != current_account_id || generation != auth_generation.load(Ordering::SeqCst) {
                            continue;
                        }
                        let (client,events,latest) = (client.clone(),events.clone(),auth_generation.clone());
                        tasks.spawn(async move {
                            let docs = forum_preview::icon_documents(&client, ids.into_iter()).await;
                            if generation == latest.load(Ordering::SeqCst) {
                                events.send(Event::RecentEmojiDocuments {
                                    account, generation, items:docs.into_values().collect(),
                                });
                            }
                            TaskOutput::None
                        });
                    }
                    Some(Command::LargeEmoji{account,generation,ids})=>{
                        if !authorized||account!=current_account_id||generation!=auth_generation.load(Ordering::SeqCst){continue;}
                        let (client,events,cache,latest)=(client.clone(),events.clone(),cache.clone(),auth_generation.clone());
                        tasks.spawn(async move{
                            let mut docs=forum_preview::icon_documents(&client,ids.iter().copied()).await;
                            let mut jobs=JoinSet::new();
                            for id in ids{
                                if generation!=latest.load(Ordering::SeqCst){break;}
                                let item=docs.remove(&id);
                                let (client,cache,events,latest)=(client.clone(),cache.clone(),events.clone(),latest.clone());
                                jobs.spawn(async move{
                                    let deliver=|media,complete|{
                                        if generation==latest.load(Ordering::SeqCst){
                                            events.send(Event::LargeEmoji{account,generation,id,item:item.clone().map(Box::new),media,complete});
                                        }
                                    };
                                    let full=if let Some(item)=item.as_ref(){
                                        stickers::preview_at_size(&client,Some(&cache),item,112,|preview|deliver(Some(preview),false)).await.ok()
                                    }else{None};
                                    deliver(full,true);
                                });
                            }
                            while jobs.join_next().await.is_some(){}
                            TaskOutput::None
                        });
                    }
                    Some(Command::CustomEmojiThumbs(ids)) => {
                        let (account,generation)=(current_account_id,auth_generation.load(Ordering::SeqCst));
                        let client = client.clone();
                        let events = events.clone();
                        let cache = cache.clone();
                        tasks.spawn(async move {
                            let mut docs = forum_preview::icon_documents(&client, ids.iter().copied()).await;
                            let keys=docs.iter().filter_map(|(&id,doc)|{
                                let stickers::packs::Reference::Id(key)=stickers::packs::Reference::from_item(doc)? else{return None;};
                                Some((id,key))
                            }).collect::<Vec<_>>();
                            if !keys.is_empty(){
                                events.send(Event::EmojiOrigins{account,generation,keys});
                            }
                            let mut downloads = JoinSet::new();
                            for id in ids {
                                if let Some(item) = docs.remove(&id) {
                                    let client = client.clone();
                                    let events = events.clone();
                                    let cache = cache.clone();
                                    downloads.spawn(async move {
                                        send_sticker_preview(&client, &cache, item, &events).await;
                                    });
                                } else {
                                    events.send(Event::StickerThumb(id, false, Err("Эмодзи недоступен".to_owned())));
                                }
                            }
                            while downloads.join_next().await.is_some() {}
                            TaskOutput::None
                        });
                    }
                    Some(Command::StickerEffects { account, generation, request }) => {
                        if !authorized || current_account_id!=account || generation!=auth_generation.load(Ordering::SeqCst){
                            continue;
                        }
                        let client=client.clone();
                        let context=events.context.clone();
                        tasks.spawn(async move {
                            if effects::run(&client, *request).await { context.request_repaint(); }
                            TaskOutput::None
                        });
                    }
                    Some(Command::SendSticker{effect,mut details, target,item,direct,schedule,repeat,silent,replace}) => {
                        reply::Details::resolve(&mut details,&peers);
                        if !authorized||target.account!=current_account_id||target.generation!=auth_generation.load(Ordering::SeqCst){continue;}
                        let (client,events,latest)=(client.clone(),events.clone(),auth_generation.clone());
                        let peer=peers.get(&target.chat).copied();
                        tasks.spawn(async move {
                            if target.generation!=latest.load(Ordering::SeqCst){return TaskOutput::None;}
                            let result=async{
                                let peer=peer.ok_or("Чат ещё не синхронизирован")?;
                                if !target.matches_direct(direct.as_ref()){return Err("Беседа недоступна".into());}
                                let mut reply=if let Some(direct)=direct{
                                    Some(saved::direct_reply(direct,target.reply))
                                }else{forum::reply(target.topic.unwrap_or(forum::GENERAL),target.reply)};
                                reply::Details::apply(details.as_ref(),target.chat,&mut reply)?;
                                let mut request=forum::media_request(peer,reply,item.doc.to_raw_input_media().into(),
                                    &Default::default(),schedule,silent);
                                request.schedule_repeat_period=repeat;
                                request.send_as = target.send_as()?;
                                request.effect = effect.map(|selected|selected.checked_id(target,&item)).transpose()?;
                                target.check_date(schedule,repeat)?;
                                request.clear_draft=!target.queue&&replace.is_some();
                                forum::send_media_request(&client,peer,request).await
                            }.await;
                            if target.generation!=latest.load(Ordering::SeqCst){return TaskOutput::None;}
                            match result{
                                Ok(sent)=>{
                                    events.send(Event::StickerChanged(stickers::Shelf::Recent));
                                    if target.queue{
                                        events.send(Event::AttachmentsFinished{target,scheduled:true,draft:String::new(),result:Ok(())});
                                        TaskOutput::None
                                    }else{
                                        sent_forum_media(&events,target.chat,String::new(),Ok(sent),schedule.is_some())
                                    }
                                }
                                Err(error)=>{
                                    events.send(Event::StickerSendFailed(target,replace,error));
                                    TaskOutput::None
                                }
                            }
                        });
                    }
                    Some(Command::QrThemes(mut reply)) => {
                        let client=client.clone();
                        tasks.spawn(async move {
                            tokio::select!{
                                _=reply.closed()=>{},
                                themes=wallpapers::qr_palettes(&client)=>{ let _=reply.send(themes.unwrap_or_default()); },
                            }
                            TaskOutput::None
                        });
                    }
                    Some(Command::Themes(account,generation,id,request)) => {
                        let client=client.clone();let events=events.clone();
                        tasks.spawn(async move {
                            let result=themes::execute(&client,account,*request).await.map_err(|e|e.to_string());
                            events.send(Event::Themes(Box::new(themes::Response{account,generation,id,result})));
                            TaskOutput::None
                        });
                    }
                    Some(Command::ListWallpapers) => {
                        let client=client.clone();let events=events.clone();
                        tasks.spawn(async move {
                            events.send(Event::Wallpapers(wallpapers::list(&client).await.map_err(|e|e.to_string())));
                            TaskOutput::None
                        });
                    }
                    Some(Command::WallpaperImage(paper,small,token)) => {
                        let client=client.clone();let events=events.clone();
                        let id=paper.id;
                        tasks.spawn(async move {
                            events.send(Event::WallpaperImage(id,small,token,wallpapers::image(&client,paper,small).await.map_err(|e|e.to_string())));
                            TaskOutput::None
                        });
                    }
                    Some(Command::CloseStory) => {
                        if let Some(task) = story_download.take() { task.abort(); }
                        for (_, task) in story_covers.drain() { task.abort(); }
                    }
                    Some(Command::ActivateStoryStealth(target)) => {
                        if !authorized || !target.matches(current_account_id, auth_generation.load(Ordering::SeqCst)) { continue; }
                        let (client,events,latest) = (client.clone(),events.clone(),auth_generation.clone());
                        tasks.spawn(async move {
                            if latest.load(Ordering::SeqCst) != target.generation {
                                return TaskOutput::None;
                            }
                            let result = match tokio::time::timeout(Duration::from_secs(20), stories::stealth::activate(&client)).await {
                                Ok(r) => r.map_err(|e|e.to_string()),
                                Err(_) => Err("Не удалось подтвердить включение режима инкогнито. Проверьте соединение.".into()),
                            };
                            events.send(Event::StoryStealth { account:target.account, generation:target.generation, token:Some(target.token), result });
                            TaskOutput::None
                        });
                    }
                    Some(Command::StoryCover(target)) => {
                        if !authorized || !target.matches(current_account_id,auth_generation.load(Ordering::SeqCst)) { continue; }
                        let (id,story)=(target.peer,target.id);
                        story_covers.retain(|_, task| !task.is_finished());
                        if let Some(previous) = story_covers.remove(&(id, story)) { previous.abort(); }
                        let cached = source_reference(current_account_id,id,peers.get(&id).copied());
                        let (client, session, events, slots) = (client.clone(), session.clone(), events.clone(), cover_slots.clone());
                        let job = tasks.spawn(async move {
                            let result = async {
                                let _permit = slots.acquire().await?;
                                let peer = story_peer(&session, cached, id).await?;
                                stories::cover(&client, peer, story).await
                            }.await.map_err(|error| error.to_string());
                            events.send(Event::StoryCover(target, result));
                            TaskOutput::None
                        });
                        story_covers.insert((id, story), job);
                    }
                    Some(Command::SaveStory{target,media_id,preferences,ticket})=>{
                        if !authorized || !target.matches(current_account_id,auth_generation.load(Ordering::SeqCst)) {continue;}
                        let cached=source_reference(current_account_id,target.peer,peers.get(&target.peer).copied());
                        let (limit,session,client,events,latest)=(media_limit.clone(),session.clone(),client.clone(),events.clone(),auth_generation.clone());
                        tasks.spawn(async move{
                            let result=async{
                                let _permit=limit.acquire().await.context("Загрузчик файлов остановлен")?;
                                let peer=story_peer(&session,cached,target.peer).await?;
                                let media=stories::for_save(&client,peer,target.id,media_id).await?;
                                anyhow::ensure!(latest.load(Ordering::SeqCst)==target.generation, "Сессия изменилась");
                                save_download(&client,&media,DownloadSource::Story(peer,target.id),media_id,preferences,ticket).await
                            }.await.map_err(|e|e.to_string());
                            events.send(Event::StorySaved{target,result});
                            TaskOutput::None
                        });
                    }
                    Some(Command::InteractStory { account, generation, peer: id, id: story, interaction, options }) => {
                        if !authorized || current_account_id != account || auth_generation.load(Ordering::SeqCst) != generation { continue; }
                        let cached = source_reference(current_account_id,id,peers.get(&id).copied());
                        let kind = match &interaction {
                            StoryInteraction::Like(value) => StoryResult::Like(*value),
                            _ => StoryResult::Reply,
                        };
                        let (client, session, events, latest) = (client.clone(), session.clone(), events.clone(), auth_generation.clone());
                        tasks.spawn(async move {
                            let result = async {
                                let peer = story_peer(&session, cached, id).await?;
                                anyhow::ensure!(latest.load(Ordering::SeqCst) == generation, "Сессия изменилась");
                                match interaction {
                                    StoryInteraction::Reply(text) => stories::reply(&client, peer, story, &text, options).await,
                                    StoryInteraction::Like(value) => stories::like(&client, peer, story, value).await,
                                    StoryInteraction::Media(text, file) => stories::reply_media(&client, peer, story, &text, file, options).await,
                                }
                            }.await.map_err(|error| error.to_string());
                            events.send(Event::StoryInteraction {account, generation, peer:id, id:story, kind, result});
                            TaskOutput::None
                        });
                    }
                    Some(Command::ManageStory{account,generation,peer:id,story,action}) => {
                        if !authorized || current_account_id != account || auth_generation.load(Ordering::SeqCst) != generation { continue }
                        let client = client.clone();
                        let session = session.clone();
                        let cached = source_reference(current_account_id,id,peers.get(&id).copied());
                        let events = events.clone();
                        tasks.spawn(async move {
                            let reference = match (cached, PeerId::from_bot_api_dialog_id(id)) {
                                (Some(reference), _) => Some(reference),
                                (None, Some(peer)) => session.peer_ref(peer).await.ok().flatten(),
                                _ => None,
                            };
                            let result = match reference {
                                Some(peer) => stories::manage(&client, peer, story, action).await.map_err(|error| error.to_string()),
                                None => Err("Не удалось найти владельца истории.".into()),
                            };
                            events.send(Event::StoryManaged{account,generation,peer:id,story,action,result});
                            TaskOutput::None
                        });
                    }
                    Some(Command::ReadStory{account,generation,peer:id,max_id,stealth_until}) => {
                        if id == account || !authorized || current_account_id != account || auth_generation.load(Ordering::SeqCst) != generation { continue }
                        let latest = auth_generation.clone();
                        let client = client.clone();
                        let session = session.clone();
                        let cached = peers.get(&id).copied();
                        let events = events.clone();
                        tasks.spawn(async move {
                            let reference = match (cached, PeerId::from_bot_api_dialog_id(id)) {
                                (Some(reference), _) => Some(reference),
                                (None, Some(peer)) => session.peer_ref(peer).await.ok().flatten(),
                                _ => None,
                            };
                            if let Some(peer) = reference
                                && generation == latest.load(Ordering::SeqCst)
                                && let Some(budget) = stories::stealth::read_budget(stealth_until, clock::server_time())
                            {
                                let read = tl::functions::stories::ReadStories { peer: peer.into(), max_id };
                                match tokio::time::timeout(budget, client.invoke(&read)).await {
                                    Ok(Ok(_)) => { events.send(Event::StoriesRead { account, generation, peer:id, max_id }); }
                                    Ok(Err(error)) => warn!("Could not mark story read: {error}"),
                                    Err(_) => warn!("Story read receipt timed out"),
                                }
                            }
                            TaskOutput::None
                        });
                    }
                    Some(Command::LoadPeerStories(id)) => {
                        let cached = source_reference(current_account_id,id,peers.get(&id).copied());
                        let session = session.clone();
                        let client = client.clone();
                        let events = events.clone();
                        tasks.spawn(async move {
                            let reference = match (cached, PeerId::from_bot_api_dialog_id(id)) {
                                (Some(reference), _) => Some(reference),
                                (None, Some(peer)) => session.peer_ref(peer).await.ok().flatten(),
                                _ => None,
                            };
                            if let Some(reference) = reference
                                && let Ok(entry) = crate::media::stories::load_peer(&client, reference).await
                            {
                                events.send(Event::PeerStoriesLoaded(id, entry));
                            }
                            TaskOutput::None
                        });
                    }

                    Some(Command::RefreshDialogPeers(ids)) => {
                        let targets = ids.iter().filter_map(|id| peers.get(id))
                            .map(|reference| tl::types::InputDialogPeer { peer: (*reference).into() }.into())
                            .collect();
                        spawn_filter_dialogs(&mut tasks, client.clone(), session.clone(), targets, dialog_generation);
                    }
                    Some(Command::RefreshDialog(id)) => {
                        if let Some(reference) = peers.get(&id) {
                            let target = tl::types::InputDialogPeer {
                                peer: (*reference).into(),
                            }
                            .into();
                            spawn_filter_dialogs(
                                &mut tasks,
                                client.clone(),
                                session.clone(),
                                vec![target],
                                dialog_generation,
                            );
                        }
                    }
                    Some(Command::SavedTags{account,generation,token,rename})=>{
                        if !authorized || current_account_id!=account || auth_generation.load(Ordering::SeqCst)!=generation {continue;}
                        let (client,events)=(client.clone(),events.clone());
                        tasks.spawn(async move{
                            let result=async{
                                if let Some((reaction,title))=rename{
                                    reactions::tags::rename(&client,reaction,title).await?;
                                }
                                Ok(reactions::tags::load(&client).await)
                            }.await;
                            events.send(Event::SavedTags{account,generation,token,result});
                            TaskOutput::None
                        });
                    }
                    Some(Command::LoadReactionCatalog) => {
                        let account=current_account_id;
                        let config_client=client.clone();
                        let config_events=events.clone();
                        tasks.spawn(async move {
                            if let Some(limits)=reply::limits(&config_client).await{
                                if let Some(limit)=limits.quote{config_events.send(Event::QuoteLimit{account,limit});}
                                config_events.send(Event::ReactionLimits{account,unique:limits.unique,stars:limits.stars});
                                config_events.send(Event::ArticleLimits{account,limits:limits.article});
                            }
                            TaskOutput::None
                        });
                        let (client, events) = (client.clone(), events.clone());
                        let generation = auth_generation.load(Ordering::SeqCst);
                        tasks.spawn(async move {
                            if let Ok(catalog) = reactions::catalog(&client).await {
                                events.send(Event::ReactionCatalog { account, generation, catalog });
                            }
                            TaskOutput::None
                        });
                    }
                    Some(Command::LoadComposerEmoji{revision,lang_codes}) => {
                        if !authorized{continue;}
                        let (account,generation)=(current_account_id,auth_generation.load(Ordering::SeqCst));
                        let (client, events) = (client.clone(), events.clone());
                        tasks.spawn(async move {
                            let (packs,dictionaries)=tokio::join!(forum::try_installed_icon_packs(&client),async {
                                let langs=lang_codes?;
                                Some(tokio::join!(emoji_keywords::fetch(&client,langs),forum::icon_groups(&client)))
                            });
                            events.send(Event::ComposerEmojiCatalog {account,generation,revision,packs,dictionaries});
                            TaskOutput::None
                        });
                    }
                    Some(Command::SearchComposerEmoji { query }) => {
                        if !authorized{continue;}
                        let (account,generation)=(current_account_id,auth_generation.load(Ordering::SeqCst));
                        let (client, events) = (client.clone(), events.clone());
                        tasks.spawn(async move {
                            let result = forum::search_icons(&client, query.clone()).await;
                            events.send(Event::ComposerEmojiSearch {account,generation,query,result});
                            TaskOutput::None
                        });
                    }
                    Some(Command::MessageLink { chat, message, thread }) => {
                        let (client, events, session, cached) =
                            (client.clone(), events.clone(), session.clone(), peers.get(&chat).copied());
                        tasks.spawn(async move {
                            if let Ok(peer) = story_peer(&session, cached, chat).await {
                                match client.invoke(&tl::functions::channels::ExportMessageLink {
                                    grouped: false, thread, channel: peer.into(), id: message,
                                }).await {
                                    Ok(tl::enums::ExportedMessageLink::Link(link)) => {
                                        events.send(Event::CopyMessageLink(link.link));
                                    }
                                    Err(error) => send_error(&events, ErrorScope::General, rpc_error(&error)),
                                }
                            }
                            TaskOutput::None
                        });
                    }
                    Some(Command::ReadUntil { chat, message, contents }) => {
                        let (client, events, session, cached) =
                            (client.clone(), events.clone(), session.clone(), peers.get(&chat).copied());
                        tasks.spawn(async move {
                            let result = match story_peer(&session, cached, chat).await {
                                Ok(peer) => read_until(&client, peer, message, contents).await.map_err(|error| rpc_error(&error)),
                                Err(error) => Err(error.to_string()),
                            };
                            if let Err(error) = result {
                                send_error(&events, ErrorScope::General, error);
                            }
                            TaskOutput::None
                        });
                    }
                    Some(Command::ReportMessage { chat, messages, token, option, comment, story_session }) => {
                        if !authorized || story_session.is_some_and(|s|
                            s != (current_account_id, auth_generation.load(Ordering::SeqCst))
                                || messages.len() != 1 || messages[0] <= 0
                        ) { continue; }
                        let (client, events, session, cached) =
                            (client.clone(), events.clone(), session.clone(), peers.get(&chat).copied());
                        tasks.spawn(async move {
                            let result = match story_peer(&session, cached, chat).await {
                                Ok(peer) if story_session.is_some() => client.invoke(&tl::functions::stories::Report {
                                    peer: peer.into(), id: messages, option, message: comment,
                                }).await.map_err(|error| rpc_error(&error)),
                                Ok(peer) => client.invoke(&tl::functions::messages::Report {
                                    peer: peer.into(), id: messages, option, message: comment,
                                }).await.map_err(|error| rpc_error(&error)),
                                Err(error) => Err(error.to_string()),
                            };
                            events.send(Event::MessageReport { token, result });
                            TaskOutput::None
                        });
                    }

                    Some(Command::LoadMoreDialogs) => {
                        if let Some(iterator) = dialog_iterator.take() {
                            spawn_dialog_page(
                                &mut tasks,
                                client.clone(),
                                session.clone(),
                                iterator,
                                dialog_generation,
                            );
                        }
                    }

                    Some(Command::Article(article::Request{target,mut operation,reply}))=>{
                        if !authorized || target.account!=current_account_id || target.generation!=auth_generation.load(Ordering::SeqCst){continue;}
                        if let article::Operation::Post(p)=&mut operation{reply::Details::resolve(&mut p.details,&peers);}
                        let cached=peers.get(&target.chat).copied();
                        let (client,session,events)=(client.clone(),session.clone(),events.clone());
                        let generation=auth_generation.clone();
                        tasks.spawn(async move{
                            let result=article::run(&client,&session,&events,cached,target,operation,
                                ||generation.load(Ordering::SeqCst)==target.generation && !reply.is_closed()).await;
                            let _=reply.send(result);
                            TaskOutput::None
                        });
                    }
                    Some(Command::Scheduled(scheduled::Request{target,token,change}))=>{
                        if !authorized || target.account!=current_account_id || target.generation!=auth_generation.load(Ordering::SeqCst){continue;}
                        let peer=peers.get(&target.chat).copied();
                        let (client,session)=(client.clone(),session.clone());
                        tasks.spawn(async move{
                            let response=scheduled::run(&client,&session,peer,target,change).await;
                            TaskOutput::Scheduled(target,token,response)
                        });
                    }
                    Some(Command::Extra(account, request)) => {
                        if !authorized || account != current_account_id {continue;}
                        let (client, session, events) = (client.clone(), session.clone(), events.clone());
                        let cached = peers.get(&request.peer()).copied();
                        let art = request.cover_source(account, &cache.media);
                        tasks.spawn(async move {
                            use extras::Request as R;
                            // Only read-only queries get invalidated for a later refresh.
                            let refresh = matches!(&request, R::ComposeInfo(_) | R::Greeting
                                | R::Tones | R::Sponsored(_) | R::Similar(_) | R::Drawer)
                                .then(|| request.clone());
                            let silent = matches!(&request, R::Seen(_) | R::Click(_));
                            let result = match extras::run(&client, &session, cached, request, art).await {
                                Ok(reply) => Ok(reply),
                                Err(_) if silent => return TaskOutput::None,
                                Err(err) => match refresh {
                                    Some(req) => Ok(extras::Reply::Unavailable(req)),
                                    None => Err(err.to_string()),
                                },
                            };
                            events.send(Event::Extra(account, result));
                            TaskOutput::None
                        });
                    }
                    Some(Command::SearchGlobal { request_id, request, cursor, contacts_loaded }) => {
                        let cached = request.chat.and_then(|id|peers.get(&id).copied());
                        let session = session.clone();
                        let client = client.clone();
                        let task = tasks.spawn(async move {
                            // The pinned compose field already implements AutoSearchTimeout.
                            if cursor.is_none() && !request.query.is_empty() && request.scope != search::Scope::Pinned {
                                tokio::time::sleep(Duration::from_millis(240)).await;
                            }
                            let reference = match (cached, request.chat.and_then(PeerId::from_bot_api_dialog_id)) {
                                (Some(p),_) => Some(p),
                                (None,Some(id)) => session.peer_ref(id).await.ok().flatten(),
                                _=>None,
                            };
                            let result = search::fetch(&client, &request, cursor.as_ref(), reference, contacts_loaded).await;
                            TaskOutput::GlobalSearch { request_id, result }
                        });
                        global_search.insert(request_id, task);
                    }
                    Some(Command::CancelGlobalSearch(token)) => {
                        if let Some(task) = global_search.remove(&token) { task.abort(); }
                    }
                    Some(Command::CachedUsers{request_id,users}) => {
                        if authorized {
                            let users=users.into_iter().filter_map(|id|avatars.peer(id)).filter(|p|matches!(p,Peer::User(_))).cloned().collect();
                            events.send(Event::CallLogReply{request_id,result:Ok(call_log::Outcome::Found(users))});
                        }
                    }
                    Some(Command::CallLogAction { request_id, action }) => {
                        let client=client.clone();
                        let events=events.clone();
                        tasks.spawn(async move {
                            let result=call_log::execute(&client,&events,action).await.map_err(|e|e.to_string());
                            TaskOutput::CallLogReply{request_id,result}
                        });
                    }
                    Some(Command::LoadCallLog { request_id, offset_id }) => {
                        let client = client.clone();
                        tasks.spawn(async move {
                            let result = call_log::fetch(&client, offset_id).await;
                            TaskOutput::CallLog { request_id, result }
                        });
                    }
                    Some(Command::SendVoice {author,account,generation,direct,queue,mut details,chat_id,recording,reply_to,forum,schedule_date,silent}) => {
                        let latest=auth_generation.clone();
                        if !authorized || account!=current_account_id || generation!=latest.load(Ordering::SeqCst){continue;}
                        if direct.as_ref().is_some_and(|(id,peer)|queue.is_some()||forum.is_some()||!direct_actions::matches_sender(chat_id,*id,peer)){
                            events.send(Event::SendFailed{chat_id,draft:String::new(),error:"Проверьте получателя сообщения".into()});
                            continue;
                        }
                        if queue.is_some_and(|(t,_)|!authorized||!t.queue||t.chat!=chat_id||t.account!=current_account_id||t.generation!=latest.load(Ordering::SeqCst)){continue;}
                        reply::Details::resolve(&mut details,&peers);
                        let client = client.clone();
                        let peer = peers.get(&chat_id).copied();
                        let events = events.clone();
                        tasks.spawn(async move {
                            let result = async {
                                let peer = peer.ok_or_else(|| anyhow::anyhow!("Чат недоступен"))?;
                                let send_as = channel_tools::send_as::input(author, account, generation, chat_id, direct.is_some())
                                    .map_err(anyhow::Error::msg)?;
                                let (bytes, filename, mime, attribute) = tokio::task::spawn_blocking(move || -> anyhow::Result<(_,_,_,tl::enums::DocumentAttribute)> {
                                    Ok(match recording {
                                        Recording::Audio(audio)=>{
                                            let voice = crate::media::voice::encode(audio)?;
                                            (voice.ogg, "voice.ogg","audio/ogg",tl::types::DocumentAttributeAudio {
                                                voice:true,duration:voice.duration,title:None,performer:None,waveform:Some(voice.waveform)
                                            }.into())
                                        }
                                        #[cfg(windows)]
                                        Recording::Round(video)=>{
                                            let (bytes,duration)=video.encode()?;
                                            (bytes,"video.mp4","video/mp4",tl::types::DocumentAttributeVideo {
                                                round_message:true,supports_streaming:true,nosound:false,duration,w:384,h:384,
                                                preload_prefix_size:None,video_start_ts:None,video_codec:Some("h264".into()),
                                            }.into())
                                        }
                                    })
                                }).await??;
                                anyhow::ensure!(generation==latest.load(Ordering::SeqCst),"Аккаунт изменился");
                                let size=bytes.len();
                                let file=client.upload_stream(&mut std::io::Cursor::new(bytes),size,filename.into()).await?;
                                let media = tl::types::InputMediaUploadedDocument {
                                    nosound_video: false, force_file: false, spoiler: false, file: file.raw,
                                    thumb: None, mime_type: mime.into(), attributes:vec![attribute],
                                    stickers: None, video_cover: None, video_timestamp: None, ttl_seconds: None,
                                };
                                if let Some((target,date))=queue{
                                    anyhow::ensure!(target.generation==latest.load(Ordering::SeqCst),"Аккаунт изменился");
                                    scheduled::post(&client,peer,date,target.topic,send_as,scheduled::Body::Media(media.into(),Default::default()))
                                        .await.map_err(anyhow::Error::msg)?;
                                    return Ok(None);
                                }
                                anyhow::ensure!(generation==latest.load(Ordering::SeqCst),"Аккаунт изменился");
                                if send_as.is_some() || direct.is_some() || forum.is_some() || details.is_some() {
                                    let mut reply=if let Some((_,sender))=direct{
                                        Some(saved::direct_reply(sender,reply_to))
                                    }else{forum::reply(forum.unwrap_or(forum::GENERAL),reply_to)};
                                    reply::Details::apply(details.as_ref(),chat_id,&mut reply).map_err(anyhow::Error::msg)?;
                                    return forum::send_media(&client, peer, reply, media.into(), &Default::default(), schedule_date, silent, send_as)
                                        .await.map_err(anyhow::Error::msg);
                                }
                                let input = InputMessage::new()
                                    .media(media).reply_to(reply_to).schedule_date(schedule_date).silent(silent);
                                Ok::<_, anyhow::Error>(Some(client.send_message(peer, input).await?))
                            }.await.map_err(|error| error.to_string());
                            if generation!=latest.load(Ordering::SeqCst){return TaskOutput::None;}
                            if let Some((target,_))=queue{
                                events.send(Event::AttachmentsFinished{target,scheduled:true,draft:String::new(),result:result.map(|_|())});
                                TaskOutput::None
                            }else{
                                sent_forum_media(&events, chat_id, String::new(), result, schedule_date.is_some())
                            }
                        });
                    }
                    Some(Command::LoadVoice { chat_id, message_id, media_id, request_id, mut loading }) => {
                        if !authorized || loading.cancel.has_changed().is_err() { continue; }
                        let client = client.clone();
                        let peer = peers.get(&chat_id).copied();
                        let matches = move |m: &Media| {
                            matches!(m, Media::Document(doc) if doc.raw.ttl_seconds.is_none()
                                && !doc.raw.spoiler && doc.raw.document.as_ref().is_some_and(|d|d.id()==media_id))
                        };
                        let cached = media_items.get(&(chat_id, message_id)).filter(|m|matches(m)).cloned();
                        let events = events.clone();
                        tasks.spawn(async move {
                            let fetch = async {
                                let media = match cached {
                                    Some(media) => media,
                                    None => {
                                        let peer = peer.ok_or_else(|| anyhow::anyhow!("Чат недоступен"))?;
                                        client.get_messages_by_id(peer, &[message_id]).await?
                                            .into_iter().flatten().next().and_then(|message| message.media())
                                            .ok_or_else(|| anyhow::anyhow!("Голосовое сообщение недоступно"))?
                                    }
                                };
                                anyhow::ensure!(matches(&media) && voice_waveform(&media).is_some(), "Голосовое сообщение недоступно");
                                let mut parts = media::FileDownload::new(&media, crate::media::voice::MAX_REMOTE_BYTES as u64)?;
                                let mut bytes = Vec::new();
                                while let Some(chunk) = tokio::time::timeout(Duration::from_secs(45), parts.next(&client)).await
                                    .map_err(|_| anyhow::anyhow!("Превышено время ожидания голосового сообщения"))??
                                {
                                    bytes.extend_from_slice(&chunk);
                                    loading.progress.store(bytes.len() as u64, Ordering::Relaxed);
                                }
                                tokio::task::spawn_blocking(move || crate::media::voice::decode(&bytes)).await?
                            };
                            let result = tokio::select! {
                                biased;
                                _ = loading.cancel.changed() => return TaskOutput::None,
                                result = fetch => result.map_err(|error| error.to_string()),
                            };
                            events.send(Event::VoiceLoaded { chat_id, message_id, request_id, result });
                            TaskOutput::None
                        });
                    }
                    Some(Command::OpenSearchMessage { chat_id, message_id, request_id }) => {
                        let cached = peers.get(&chat_id).copied();
                        let session = session.clone();
                        let client = client.clone();
                        let task = tasks.spawn(async move {
                            let result = async {
                                let reference = match (cached, PeerId::from_bot_api_dialog_id(chat_id)) {
                                    (Some(reference), _) => Some(reference),
                                    (None, Some(id)) => session.peer_ref(id).await
                                        .map_err(|error| InvocationError::Session(Box::new(error)))?,
                                    (None, None) => None,
                                }.ok_or(InvocationError::Dropped("Search peer is unavailable"))?;
                                load_search_context(&client, reference, message_id).await
                            }.await;
                            TaskOutput::SearchMessageContext { chat_id, message_id, request_id, result }
                        });
                        search_context.insert(request_id, task);
                    }
                    Some(Command::CancelSearchMessage(token)) => {
                        if let Some(task) = search_context.remove(&token) { task.abort(); }
                    }
                    Some(Command::OpenChat { chat_id, request_id, probe }) => {
                        if let Some(peer) = PeerId::from_bot_api_dialog_id(chat_id) {
                            spawn_resolve_and_open(
                                &mut tasks,
                                client.clone(),
                                session.clone(),
                                HistoryRequest {
                                    chat_id,
                                    peer_id: peer,
                                    reference: peers.get(&chat_id).copied(),
                                    request_id,
                                    probe,
                                },
                                events.clone(),
                            );
                        } else {
                            send_error(&events, ErrorScope::Messages { chat_id, direction: HistoryDirection::Initial, request_id }, "Некорректный идентификатор чата".into());
                        }
                    }
                    Some(Command::LoadOlder { chat_id, before_id, request_id }) => {
                        if let Some(peer) = peers.get(&chat_id).copied() {
                            spawn_messages(&mut tasks, client.clone(), peer, chat_id, Some(before_id), None, request_id);
                        } else {
                            send_error(&events, ErrorScope::Messages { chat_id, direction: HistoryDirection::Older, request_id }, "Чат ещё не синхронизирован".into());
                        }
                    }
                    Some(Command::LoadNewer { chat_id, after_id, request_id }) => {
                        if let Some(peer) = peers.get(&chat_id).copied() {
                            spawn_messages(&mut tasks, client.clone(), peer, chat_id, None, Some(after_id), request_id);
                        } else {
                            send_error(&events, ErrorScope::Messages { chat_id, direction: HistoryDirection::Newer, request_id }, "Чат ещё не синхронизирован".into());
                        }
                    }
                    Some(Command::LoadMedia { chat_id, message_id, media_id, image_side, cacheable }) => {
                        spawn_media(
                            &mut tasks,
                            client.clone(),
                            media_items.get(&(chat_id, message_id)).cloned(),
                            peers.get(&chat_id).copied(),
                            chat_id,
                            message_id,
                            media_id,
                            image_side,
                            cacheable.then_some(current_account_id),
                            media_limit.clone(),
                            cache.clone(),
                            events.clone(),
                        );
                    }
                    Some(Command::DownloadMedia { detached, chat_id, message_id, media_id, preferences, ticket }) => {
                        let peer=if detached.is_some(){None}else{peers.get(&chat_id).copied()};
                        spawn_download(
                            &mut tasks, client.clone(), detached.map(|m|*m).or_else(||media_items.get(&(chat_id, message_id)).cloned()),
                            peer, chat_id, message_id, media_id, preferences, ticket,
                            media_limit.clone(), events.clone(),
                        );
                    }
                    Some(Command::Presence(state)) => {
                        if authorized && state.current(current_account_id,auth_generation.load(Ordering::SeqCst)){
                            status.set(state);
                        }
                    }
                    Some(Command::AfterAction { account, generation }) => {
                        if authorized && account==current_account_id && generation==auth_generation.load(Ordering::SeqCst) {
                            status.after_action();
                        }
                    }
                    Some(Command::LoadChannelNotifyDefaults) => {
                        for (groups, peer) in [
                            (true, tl::enums::InputNotifyPeer::InputNotifyChats),
                            (false, tl::enums::InputNotifyPeer::InputNotifyUsers),
                        ] {
                            let client = client.clone();
                            let events = events.clone();
                            tasks.spawn(async move {
                                if let Ok(tl::enums::PeerNotifySettings::Settings(s)) = client
                                    .invoke(&tl::functions::account::GetNotifySettings { peer })
                                    .await
                                {
                                    events.send(Event::NotifyCategoryPush{
                                        category:if groups{settings_notifications::Category::Groups}else{settings_notifications::Category::Private},
                                        values:settings_notifications::Values::from_raw(&s),
                                    });
                                    events.send(Event::DialogDefaultMute {
                                        groups,
                                        until: s.mute_until.unwrap_or(0),
                                    });
                                }
                                TaskOutput::None
                            });
                        }
                        let client = client.clone();
                        let events = events.clone();
                        tasks.spawn(async move {
                            if let Ok(tl::enums::PeerNotifySettings::Settings(s)) = client
                                .invoke(&tl::functions::account::GetNotifySettings {
                                    peer: tl::enums::InputNotifyPeer::InputNotifyBroadcasts,
                                })
                                .await
                            {
                                events.send(Event::NotifyCategoryPush{
                                    category:settings_notifications::Category::Channels,
                                    values:settings_notifications::Values::from_raw(&s),
                                });
                                events.send(Event::NotifySettingsChanged {
                                    chat_id: None,
                                    silent: s.silent,
                                    mute_until: s.mute_until,
                                    tone: s.other_sound.as_ref().map(|sound| channel_tools::Tone::from_raw(Some(sound))),
                                });
                            }
                            TaskOutput::None
                        });
                    }

                    Some(Command::SetChannelNotify { chat_id, change }) => {
                        let peer = peers.get(&chat_id).copied();
                        let client = client.clone();
                        let events = events.clone();
                        tasks.spawn(async move {
                            let result = if let Some(peer) = peer {
                                message_actions::set_channel_notify(&client, peer, change).await
                            } else {
                                Err("Канал недоступен".into())
                            };
                            events.send(Event::ChannelNotifyResult { chat_id, change, result });
                            TaskOutput::None
                        });
                    }
                    Some(Command::DirectTopics { chat, token, cursor }) => {
                        if !authorized { continue; }
                        let account = current_account_id;
                        let generation = auth_generation.load(Ordering::SeqCst);
                        let (client, peer) = (client.clone(), peers.get(&chat).copied());
                        tasks.spawn(async move {
                            let result = match peer {
                                Some(peer) => saved::direct_sources(&client, peer, cursor).await,
                                None => Err("Чат ещё не синхронизирован".into()),
                            };
                            TaskOutput::DirectTopics { account, generation, chat, token, result }
                        });
                    }
                    Some(Command::DirectAction { account, generation, token, target, action }) => {
                        if !authorized || account != current_account_id || generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        let (client, events, session) = (client.clone(), events.clone(), session.clone());
                        let inbox = peers.get(&target.inbox).copied();
                        let broadcast = peers.get(&target.broadcast).copied();
                        let latest = auth_generation.clone();
                        tasks.spawn(async move {
                            let result = async {
                                let inbox = inbox.context("Чат ещё не синхронизирован")?;
                                let broadcast = story_peer(&session, broadcast, target.broadcast).await?;
                                direct_actions::execute(&client, account, inbox, broadcast, &target, action,
                                    || generation == latest.load(Ordering::SeqCst)).await
                            }.await.map_err(|error| format!("{error:#}"));
                            events.send(Event::DirectResult { account, generation, token, target, result });
                            TaskOutput::None
                        });
                    }
                    Some(Command::DirectHistory { chat, token, topic, before, mark_read }) => {
                        let direction = if before.is_some() { HistoryDirection::Older } else { HistoryDirection::Initial };
                        if let Some(peer) = peers.get(&chat).copied() {
                            let (client, events) = (client.clone(), events.clone());
                            tasks.spawn(async move {
                                let result = saved::direct_history(&client, peer, topic, before, mark_read).await
                                    .map(|(history, count, read)| {
                                        if before.is_none() {
                                            events.send(Event::DirectCount { chat, token, count, read });
                                        }
                                        history
                                    });
                                TaskOutput::Messages { chat_id: chat, direction, request_id: token, result }
                            });
                        } else {
                            send_error(&events, ErrorScope::Messages { chat_id: chat, direction, request_id: token },
                                "Чат ещё не синхронизирован".into());
                        }
                    }
                    Some(Command::Forum { chat, token, request }) => {
                        let (client, events, session, cached) =
                            (client.clone(), events.clone(), session.clone(), peers.get(&chat).copied());
                        tasks.spawn(async move {
                            let result = match story_peer(&session, cached, chat).await {
                                Ok(peer) => forum::run(&client, peer, request).await,
                                Err(error) => Err(error.to_string()),
                            };
                            events.send(Event::Forum { chat, token, result });
                            TaskOutput::None
                        });
                    }
                    Some(Command::ForumHistory { chat, token, topic, offset, mark_read }) => {
                        let (account, generation) = (current_account_id, auth_generation.load(Ordering::SeqCst));
                        let direction = match offset {
                            forum::HistoryOffset::Before(_) => HistoryDirection::Older,
                            forum::HistoryOffset::After(_) => HistoryDirection::Newer,
                            _ => HistoryDirection::Initial,
                        };
                        let (client, events, session, cached) =
                            (client.clone(), events.clone(), session.clone(), peers.get(&chat).copied());
                        tasks.spawn(async move {
                            let result = if let Ok(peer) = story_peer(&session, cached, chat).await {
                                forum::history(&client, peer, topic, offset, mark_read).await.map(|(history, count, confirmed)| {
                                    if let Some(max_id) = confirmed {
                                        events.send(Event::TopicRead { account, generation, chat, topic, max_id });
                                    }
                                    if direction == HistoryDirection::Initial {
                                        events.send(Event::ForumCount { chat, token, count });
                                    }
                                    history
                                })
                            } else {
                                Err(InvocationError::Dropped("Forum is unavailable"))
                            };
                            TaskOutput::Messages { chat_id: chat, direction, request_id: token, result }
                        });
                    }
                    Some(Command::ReadForumTopic { chat, topic, message }) => {
                        if let Some(peer) = peers.get(&chat).copied() {
                            let (client, events) = (client.clone(), events.clone());
                            let (account, generation) = (current_account_id, auth_generation.load(Ordering::SeqCst));
                            tasks.spawn(async move {
                                if forum::read(&client, peer, topic, message).await {
                                    events.send(Event::TopicRead { account, generation, chat, topic, max_id: message });
                                }
                                TaskOutput::None
                            });
                        }
                    }
                    Some(Command::HistoryMenu { chat, token, request }) => {
                        let (client, events, account) = (client.clone(), events.clone(), current_account_id);
                        if let history_menu::Request::Export(job) = &request
                            && (!authorized || !job.dialog.matches(account, auth_generation.load(Ordering::SeqCst), chat)) {
                            job.control.cancel();
                            events.send(Event::HistoryMenu { chat, token, result: Err("Аккаунт или чат изменился.".into()) });
                            continue;
                        }
                        if let history_menu::Request::SetTtl(change) = &request
                            && (!authorized || !change.valid(account, auth_generation.load(Ordering::SeqCst), chat)) {
                            continue;
                        }
                        let ticket = if let history_menu::Request::Export(job) = &request {
                            let Some(ticket) = takeout.start(&job.control, &events, chat, token) else {
                                events.send(Event::HistoryMenu { chat, token, result: Err("Дождитесь завершения предыдущего экспорта.".into()) });
                                continue;
                            };
                            Some(ticket)
                        } else { None };
                        let epoch = auth_generation.clone();
                        let peer = peers.get(&chat).copied();
                        tasks.spawn(async move {
                            let result = if let Some(peer) = peer {
                                history_menu::run(&client, peer, account, epoch.load(Ordering::SeqCst), request)
                                    .await.map_err(|error| format!("{error:#}"))
                            } else {
                                Err("Чат ещё не синхронизирован".into())
                            };
                            if let Some(ticket) = ticket { ticket.complete(); }
                            events.send(Event::HistoryMenu { chat, token, result });
                            TaskOutput::None
                        });
                    }
                    Some(Command::ChannelTools { chat, token, mut request }) => {
                        let mut paid_preview=false;
                        if let channel_tools::Request::Paid(req)=&mut request {
                            if !authorized || req.account!=current_account_id
                                || req.generation!=auth_generation.load(Ordering::SeqCst){
                                continue;
                            }
                            if let channel_tools::paid::Action::Prepare{source,channel}=&mut req.action {
                                *channel=peers.get(source).copied();
                                paid_preview=true;
                            }
                        }
                        if let channel_tools::Request::Settings(
                            channel_settings::Request::ChangeStories { account, generation, .. }
                            | channel_settings::Request::EditAlbum { account, generation, .. }, _
                        ) = &request && (!authorized || *account != current_account_id
                            || *generation != auth_generation.load(Ordering::SeqCst)) {
                            continue;
                        }
                        if matches!(request, channel_tools::Request::Settings(
                            channel_settings::Request::Stories(0) | channel_settings::Request::Publications {offset:0,..},_)) {
                            let client = client.clone();
                            tasks.spawn(async move {
                                settings_security::labels::load_archive(&client).await;
                                TaskOutput::None
                            });
                        }
                        if matches!(request, channel_tools::Request::Settings(channel_settings::Request::Manage,_)) {
                            let client=client.clone();
                            tasks.spawn(async move {
                                settings_security::labels::load_manage(&client).await;
                                TaskOutput::None
                            });
                        }
                        if paid_preview || matches!(request, channel_tools::Request::Log(_) | channel_tools::Request::Giveaway(_)) {
                            let log=matches!(request, channel_tools::Request::Log(_));
                            let client=client.clone();
                            tasks.spawn(async move {
                                settings_security::labels::load_history(&client,log).await;
                                TaskOutput::None
                            });
                        }
                        if matches!(request,channel_tools::Request::Settings(channel_settings::Request::Group(
                            group_admin::Request::Contacts | group_admin::Request::InviteLinks(group_admin::invite_links::Request::Load(None))
                        ),_)){
                            let client=client.clone();
                            tasks.spawn(async move {
                                settings_security::labels::load_invites(&client).await;
                                TaskOutput::None
                            });
                        }
                        if matches!(request,channel_tools::Request::Boosts(channel_tools::boosts::Query::Catalog)){
                            let client=client.clone();
                            tasks.spawn(async move {
                                settings_security::labels::load_giveaway_form(&client).await;
                                TaskOutput::None
                            });
                        }
                        if matches!(request, channel_tools::Request::Boosts(channel_tools::boosts::Query::Overview)) {
                            let client=client.clone();
                            tasks.spawn(async move {
                                settings_security::labels::load_boosts(&client).await;
                                TaskOutput::None
                            });
                        }
                        if matches!(request, channel_tools::Request::Statistics(_)) {
                            let client=client.clone();
                            tasks.spawn(async move {
                                settings_security::labels::load_statistics(&client).await;
                                TaskOutput::None
                            });
                        }
                        let candidates=channel_tools::authors::take(&mut request,&peers);
                        // Local broadcast dialogs follow the channels returned by stories.getChatsToSend.
                        let broadcasts = match &request {
                            channel_tools::Request::Boosts(channel_tools::boosts::Query::Choices(s))
                                if !s.users && s.query.is_empty() => Some(peers.iter().filter(|(_,p)|p.id.kind()==grammers_session::types::PeerKind::Channel)
                                    .map(|(&id,&p)|(id,p)).collect()),
                            _=>None,
                        };
                        // An archive owned by this session is not a channel. Only
                        // story requests for the signed-in account may use InputPeerSelf.
                        let me = authorized && current_account_id > 0 && current_account_id == chat
                            && matches!(&request, channel_tools::Request::Settings(task, _) if task.story_request());
                        let peer = if me {
                            Some(PeerRef { id: PeerId::self_user(), auth: Default::default() })
                        } else { peers.get(&chat).copied() };
                        let (client, account) = (client.clone(), current_account_id);
                        let session = session.clone();
                        let latest = auth_generation.clone();
                        tasks.spawn(async move {
                            let current = |a, generation| authorized && account == a && latest.load(Ordering::SeqCst) == generation;
                            let selection = match &request {
                                channel_tools::Request::Pins(channel_tools::pins::Query::UnpinSelected { account, generation, .. }) =>
                                    Some((*account, *generation)),
                                _ => None,
                            };
                            if selection.is_some_and(|(a, g)| !current(a, g)) { return TaskOutput::None; }
                            let peer = match peer {
                                None if authorized => channel_tools::resolve_read_peer(&session, chat, &request).await,
                                known => known,
                            };
                            let mut result = match peer {
                                Some(peer) => channel_tools::load(&client, peer, request, &current).await.map_err(|error| format!("{error:#}")),
                                None if authorized && matches!(request, channel_tools::Request::Details) =>
                                    Ok(channel_tools::Page::AwaitingPeer.into()),
                                None => Err("Чат ещё не синхронизирован".into()),
                            };
                            if let (Ok(loaded),Some(candidates))=(&mut result,candidates) {
                                channel_tools::authors::complete(&client,loaded,candidates).await;
                            }
                            if let (Ok(loaded),Some(peers))=(&mut result,broadcasts)
                                && let channel_tools::Page::Boosts(channel_tools::boosts::Reply::Choices(m))=&mut loaded.page {
                                m.broadcasts=peers;
                            }
                            if let Ok(loaded) = &mut result
                                && let channel_tools::Page::Details(details) = &mut loaded.page
                                && details.rights.is_some_and(|rights| rights.manage_direct)
                                && let Some(id) = details.direct_id
                                && details.direct.is_none()
                                && let Ok(reference) = story_peer(&session, None, id).await
                                && let Ok(peer) = resolve::peer(&client, reference).await
                            {
                                loaded.peers.push(peer.clone());
                                details.direct = Some(peer);
                            }
                            if selection.is_some_and(|(a, g)| !current(a, g)) { return TaskOutput::None; }
                            TaskOutput::ChannelTools { account, chat, token, result }
                        });
                    }
                    Some(Command::TopicNotify { account, generation, chat, topic, request }) => {
                        if !authorized || account != current_account_id || generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        if let Some(peer) = peers.get(&chat).copied() {
                            let (client, events) = (client.clone(), events.clone());
                            tasks.spawn(async move {
                                let peer = tl::types::InputNotifyForumTopic { peer: peer.into(), top_msg_id: topic };
                                if let Ok(raw) = client.invoke(&tl::functions::account::GetNotifySettings { peer: peer.into() }).await {
                                    events.send(Event::TopicNotify {
                                        account, generation, chat, topic, request: Some(request),
                                        values: settings_notifications::PeerValues::parse(&raw),
                                    });
                                }
                                TaskOutput::None
                            });
                        }
                    }
                    Some(Command::NotificationSlowMode{account,generation,chat})=>{
                        if !authorized||account!=current_account_id||generation!=auth_generation.load(Ordering::SeqCst){continue;}
                        if let Some(peer)=peers.get(&chat).copied().filter(|p|p.id.kind()==grammers_session::types::PeerKind::Channel){
                            let (client,events)=(client.clone(),events.clone());
                            tasks.spawn(async move{
                                if let Ok(tl::enums::messages::ChatFull::Full(full))=client.invoke(
                                    &tl::functions::channels::GetFullChannel{channel:peer.into()}).await
                                    && let tl::enums::ChatFull::ChannelFull(c)=full.full_chat{
                                    events.send(Event::NotificationSlowMode{account,generation,chat,until:c.slowmode_next_send_date.unwrap_or_default()});
                                }
                                TaskOutput::None
                            });
                        }
                    }
                    Some(Command::ReplyToNotification(data))=>{
                        if !authorized||data.account!=current_account_id||data.generation!=auth_generation.load(Ordering::SeqCst){continue;}
                        let peer=peers.get(&data.chat).copied();
                        let direct=data.direct.and_then(|id|peers.get(&id).copied());
                        let (client,events,latest)=(client.clone(),events.clone(),auth_generation.clone());
                        tasks.spawn(async move{
                            if latest.load(Ordering::SeqCst)==data.generation{
                                let result=data.send(&client,peer,direct).await;
                                if latest.load(Ordering::SeqCst)==data.generation{
                                    events.send(Event::NotificationReply{data,result});
                                }
                            }
                            TaskOutput::None
                        });
                    }
                    Some(Command::SendMessage {author, mut details, repeat, preview, chat_id, text, formatted, reply_to, direct, forum, schedule_date, silent }) => {
                        reply::Details::resolve(&mut details,&peers);
                        let send_as = match channel_tools::send_as::input(
                            author, current_account_id, auth_generation.load(Ordering::SeqCst), chat_id,
                            direct.is_some() || !authorized,
                        ) {
                            Ok(value) => value,
                            Err(error) => {
                                events.send(Event::SendFailed { chat_id, draft:text, error });
                                continue;
                            }
                        };
                        if let Some(peer) = peers.get(&chat_id).copied() {
                            if let Some((topic_id, topic)) = direct {
                                if !authorized || forum.is_some() || !direct_actions::matches_sender(chat_id, topic_id, &topic) {
                                    events.send(Event::SendFailed{chat_id,draft:text,error:"Проверьте получателя сообщения".into()});
                                    continue;
                                }
                                let (client, events) = (client.clone(), events.clone());
                                tasks.spawn(async move {
                                    match saved::send_direct_text(&client, peer, chat_id, topic, formatted, reply_to, details, schedule_date, silent, preview, repeat).await {
                                        Ok(Some(message)) => {
                                            let mut converted = convert_message(&message);
                                            converted.outgoing = true;
                                            converted.topic_peer_id = Some(topic_id);
                                            events.send(Event::MessageSent { chat_id, message: converted, raw: message.raw });
                                        }
                                        Ok(None) => { events.send(Event::DirectTextAccepted { chat: chat_id, scheduled: schedule_date.is_some() }); }
                                        Err(error) => { events.send(Event::SendFailed { chat_id, draft: text, error }); }
                                    }
                                    TaskOutput::None
                                });
                            } else if send_as.is_some() || forum.is_some() || preview.is_some() || details.is_some() || schedule_date.is_some() {
                                let (client, events) = (client.clone(), events.clone());
                                tasks.spawn(async move {
                                    let mut reply = forum::reply(forum.unwrap_or(forum::GENERAL), reply_to);
                                    if let Err(error)=reply::Details::apply(details.as_ref(),chat_id,&mut reply){
                                        events.send(Event::SendFailed {chat_id,draft:text,error});
                                        return TaskOutput::None;
                                    }
                                    match saved::send_thread_text_with_repeat(&client, peer, formatted, reply, schedule_date, silent, preview, repeat, send_as).await {
                                        Ok(Some(message)) => {
                                            let mut converted = convert_message(&message);
                                            converted.outgoing = true;
                                            converted.forum_topic_id = forum;
                                            events.send(Event::MessageSent { chat_id, message: converted, raw: message.raw });
                                        }
                                        Ok(None) => { events.send(Event::DirectTextAccepted { chat: chat_id, scheduled: schedule_date.is_some() }); }
                                        Err(error) => { events.send(Event::SendFailed { chat_id, draft: text, error }); }
                                    }
                                    TaskOutput::None
                                });
                            } else {
                                spawn_send(&mut tasks, client.clone(), peer, chat_id, text, formatted, reply_to, schedule_date, silent, events.clone());
                            }
                        } else {
                            let _ = events.send(Event::SendFailed { chat_id, draft: text, error: "Чат ещё не синхронизирован".into() });
                        }
                    }
                    Some(Command::SendAttachments(mut batch)) => {
                        reply::Details::resolve(&mut batch.details,&peers);
                        let target=batch.target;
                        if !authorized||target.account!=current_account_id||target.generation!=auth_generation.load(Ordering::SeqCst){continue;}
                        let known=peers.get(&target.chat).copied();
                        let (client,session,events,latest)=(client.clone(),session.clone(),events.clone(),auth_generation.clone());
                        let limit=attachment_limit.clone();
                        tasks.spawn(async move{
                            let current=||latest.load(Ordering::SeqCst)==target.generation;
                            let result=match limit.try_acquire_owned(){
                                Ok(_permit)=>attachments::send(&client,&session,&events,&batch,known,current).await,
                                Err(_)=>Err(format!("Одновременно можно отправлять не более {MAX_PARALLEL_ATTACHMENTS} вложений")),
                            };
                            if current(){
                                events.send(Event::AttachmentsFinished{target,scheduled:batch.schedule.is_some(),draft:batch.draft,result});
                            }
                            TaskOutput::None
                        });
                    }
                    Some(Command::EditMessage { chat_id, message_id, text, entities, preview }) => {
                        if let Some(peer) = peers.get(&chat_id).copied() {
                            spawn_message_action(&mut tasks, client.clone(), peer, chat_id, message_id, ActionKind::Edit { text, entities, preview }, events.clone());
                        } else {
                            let _ = events.send(Event::MessageActionFailed { chat_id, message_id, error: "Чат ещё не синхронизирован".into() });
                        }
                    }
                    Some(Command::ShareLink(req)) => {
                        if !authorized||req.account!=current_account_id||req.generation!=auth_generation.load(Ordering::SeqCst){continue;}
                        let known=req.targets.iter().filter_map(|t|peers.get(&t.chat).copied().map(|peer|(t.chat,peer))).collect();
                        let (client,session,events,latest)=(client.clone(),session.clone(),events.clone(),auth_generation.clone());
                        tasks.spawn(async move{
                            let current=||latest.load(Ordering::SeqCst)==req.generation;
                            let result=forwarding::links::send(&client,&session,&events,&req,known,current).await;
                            if current(){events.send(Event::ForwardFinished{account:req.account,generation:req.generation,token:req.token,result});}
                            TaskOutput::None
                        });
                    }
                    Some(Command::ForwardMessages(req)) => {
                        if !authorized||req.account!=current_account_id||req.generation!=auth_generation.load(Ordering::SeqCst){continue;}
                        let known=req.peers().filter_map(|id|peers.get(&id).copied().map(|peer|(id,peer))).collect();
                        let (client,session,events,latest)=(client.clone(),session.clone(),events.clone(),auth_generation.clone());
                        tasks.spawn(async move{
                            let current=||latest.load(Ordering::SeqCst)==req.generation;
                            let result=forwarding::send(&client,&session,&events,&req,known,current).await;
                            if current(){events.send(Event::ForwardFinished{account:req.account,generation:req.generation,token:req.token,result});}
                            TaskOutput::None
                        });
                    }
                    Some(Command::DeleteMessages(req)) => {
                        if !authorized||req.account!=current_account_id||req.generation!=auth_generation.load(Ordering::SeqCst){continue;}
                        let peer=peers.get(&req.plan.chat).copied();
                        let (client,events,latest)=(client.clone(),events.clone(),auth_generation.clone());
                        tasks.spawn(async move{
                            let current=||latest.load(Ordering::SeqCst)==req.generation;
                            message_actions::deletion::send(&client,peer,&req,&events,current).await;
                            TaskOutput::None
                        });
                    }
                    Some(Command::SetPinned { chat_id, message_id, pinned }) => {
                        if let Some(peer) = peers.get(&chat_id).copied() {
                            spawn_message_action(&mut tasks, client.clone(), peer, chat_id, message_id, ActionKind::SetPinned(pinned), events.clone());
                        } else {
                            let _ = events.send(Event::MessageActionFailed { chat_id, message_id, error: "Чат ещё не синхронизирован".into() });
                        }
                    }
                    Some(Command::VotePoll { chat_id, message_id, options }) => {
                        if let Some(peer) = peers.get(&chat_id).copied() {
                            spawn_message_action(&mut tasks, client.clone(), peer, chat_id, message_id, ActionKind::VotePoll(options), events.clone());
                        } else {
                            let _ = events.send(Event::MessageActionFailed { chat_id, message_id, error: "Чат ещё не синхронизирован".into() });
                        }
                    }
                    Some(Command::AddPollAnswer { chat_id, message_id, text }) => {
                        if let Some(peer) = peers.get(&chat_id).copied() {
                            spawn_message_action(&mut tasks, client.clone(), peer, chat_id, message_id, ActionKind::AddPollAnswer(text), events.clone());
                        } else {
                            events.send(Event::MessageActionFailed { chat_id, message_id, error: "Чат ещё не синхронизирован".into() });
                        }
                    }
                    Some(Command::ToggleReaction { chat_id, message_id, chosen, previous }) => {
                        if let Some(peer) = peers.get(&chat_id).copied() {
                            spawn_message_action(&mut tasks, client.clone(), peer, chat_id, message_id, ActionKind::Reaction { chosen, previous }, events.clone());
                        } else {
                            events.send(Event::ReactionRollback { chat_id, message_id, reactions: previous });
                            let _ = events.send(Event::MessageActionFailed { chat_id, message_id, error: "Чат ещё не синхронизирован".into() });
                        }
                    }
                    Some(Command::PollReactions { chat_id, message_ids, started }) => {
                        if let Some(peer) = peers.get(&chat_id).copied() {
                            for chunk in message_ids.chunks(100) {
                                let (client, message_ids) = (client.clone(), chunk.to_vec());
                                tasks.spawn(async move {
                                    let result = tokio::time::timeout(
                                        Duration::from_secs(10),
                                        reactions::get_messages_reactions(&client, peer, message_ids.clone()),
                                    ).await;
                                    if let Ok(Ok(result)) = result
                                        && let Some(batch) = reactions::ReactionBatch::from_rpc(result)
                                    {
                                        TaskOutput::ReactionPoll { chat_id, message_ids, started, batch }
                                    } else {
                                        TaskOutput::None
                                    }
                                });
                            }
                        }
                    }
                    Some(Command::LoadReply { chat_id, message_id }) => {
                        if authorized {
                            reply_queue.push(chat_id, message_id);
                        } else {
                            events.send(Event::ReplyInterrupted { chat_id, message_id, retry_after: Duration::ZERO });
                        }
                    }
                    Some(Command::RefreshWebPage { chat_id, message_id, page_id }) => {
                        let (client, events, session) = (client.clone(), events.clone(), session.clone());
                        let reference = peers.get(&chat_id).copied();
                        let account = current_account_id;
                        tasks.spawn(async move {
                            if let Ok(peer) = story_peer(&session, reference, chat_id).await
                                && let Ok(Some(message)) = message_actions::get_by_id(&client, peer, message_id).await
                                && let tl::enums::Message::Message(raw) = &message.raw
                                && let Some(tl::enums::MessageMedia::WebPage(web)) = &raw.media
                                && let Some(event @ Event::WebPageChanged { id, .. }) = web_page::resolved(account, &web.webpage)
                                && id == page_id
                            {
                                events.send(event);
                            }
                            TaskOutput::None
                        });
                    }
                    Some(Command::RefreshMessage { chat_id, message_id }) => {
                        if let Some(peer) = peers.get(&chat_id).copied() {
                            spawn_message_action(&mut tasks, client.clone(), peer, chat_id, message_id, ActionKind::Refresh, events.clone());
                        }
                    }
                    Some(Command::MarkRead { chat_id, snapshot }) => {
                        spawn_mark_read(&mut tasks, client.clone(), session.clone(), peers.get(&chat_id).copied(), chat_id, snapshot, events.clone());
                    }
                    Some(Command::MarkAllRead(dialogs)) => {
                        for peer in peers.values().copied() {
                            let chat_id = peer.id.bot_api_dialog_id().unwrap_or_default();
                            spawn_mark_read(&mut tasks, client.clone(), session.clone(), Some(peer), chat_id, dialogs.get(&chat_id).copied().unwrap_or_default(), events.clone());
                        }
                    }
                    Some(Command::SignOut) => {
                        if authorized {
                            signing_out = true;
                            takeout.stop().await;
                            spawn_sign_out(&mut tasks, client.clone(), events.clone());
                        }
                    }
                }
            }
            () = reply_queue.ready() => {
                for (chat, ids) in reply_queue.take() {
                    if !authorized || signing_out { continue; }
                    let cached = peers.get(&chat).copied();
                    let (client, session, events) = (client.clone(), session.clone(), events.clone());
                    tasks.spawn(async move {
                        reply_batch::load(&client, &session, cached, chat, &ids, &events).await;
                        TaskOutput::None
                    });
                }
            }
            completed = tasks.join_next(), if !tasks.is_empty() => {
                match completed {
                    Some(Ok(TaskOutput::StatusTiming(timing))) => status.configure(timing),
                    Some(Ok(TaskOutput::StatusSent{serial,online,success})) =>
                        status.received(serial,online,success,&events),
                    Some(Ok(TaskOutput::DirectTopics { account, generation, chat, token, result })) => {
                        if !authorized || account != current_account_id
                            || generation != auth_generation.load(Ordering::SeqCst)
                        {
                            continue;
                        }
                        if let Ok((rows, _, _)) = &result {
                            for row in rows {
                                // Keep the actual sender for the profile in both viewports.
                                if let Some(peer) = row.avatar_peer.as_ref() {
                                    avatars.register(peer);
                                }
                                if let Some(reference) = row.direct_reference() {
                                    peers.insert(row.id, reference);
                                }
                            }
                        }
                        events.send(Event::DirectTopics { chat, token, result });
                    }
                    Some(Ok(TaskOutput::Websites { account,generation,action,result })) => {
                        if account != current_account_id || generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        if let Ok(data)=&result {
                            for login in &data.logins {
                                if let Some(reference)=login.peer { peers.insert(login.entry.bot_id,reference); }
                            }
                        }
                        events.send(Event::Websites { account,generation,action,result });
                    }
                    Some(Ok(TaskOutput::Avatar { chat_id, image, discovered })) => {
                        avatars.complete(chat_id, image, discovered, &events);
                    }
                    Some(Ok(TaskOutput::CodeSent { result, generation })) => {
                        if generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        active_auth = None;
                        let auth::SentCodeResult::Code(state) = result else { continue; };
                        let code_type = state.code_type.clone();
                        let length = state.length;
                        let timeout = state.timeout;
                        {
                            let mut flow = auth.lock().await;
                            flow.login = Some(state.clone());
                            flow.password = None;
                        }
                        if state.requires_email_setup() {
                            let _ = events.send(Event::EmailSetupRequired { generation });
                        } else {
                            let _ = events.send(Event::CodeSent {
                                generation,
                                code_type,
                                length,
                                timeout,
                            });
                        }
                    }
                    Some(Ok(TaskOutput::EmailCodeSent { token, generation })) => {
                        if generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        active_auth = None;
                        let _ = events.send(Event::EmailCodeSent {
                            generation,
                            pattern: token.email_pattern,
                            length: token.length,
                        });
                    }
                    Some(Ok(TaskOutput::RecoverySent { pattern, generation })) => {
                        if generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        active_auth = None;
                        let _ = events.send(Event::RecoverySent { pattern, generation });
                    }
                    Some(Ok(TaskOutput::SignUpRequired { terms, generation })) => {
                        if generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        active_auth = None;
                        auth.lock().await.signup_terms = terms.clone();
                        let _ = events.send(Event::SignUpRequired { terms, generation });
                    }
                    Some(Ok(TaskOutput::Authorized { authorization, generation })) => {
                        if generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        match authorization {
                            tl::enums::auth::Authorization::SignUpRequired(required) => {
                                active_auth = None;
                                auth.lock().await.signup_terms = required.terms_of_service.clone();
                                let _ = events.send(Event::SignUpRequired {
                                    terms: required.terms_of_service,
                                    generation,
                                });
                            }
                            tl::enums::auth::Authorization::Authorization(authorization) => {
                                match complete_qr_login(&client, &session, tl::enums::auth::Authorization::Authorization(authorization)).await {
                                    Ok(account) if generation == auth_generation.load(Ordering::SeqCst) => {
                                        active_auth = None;
                                        authorized = true;
                                        {
                                            let mut flow = auth.lock().await;
                                            flow.login = None;
                                            flow.password = None;
                                            flow.signup_terms = None;
                                        }
                                        current_account_id = account.id;
                                        dialog_filters = filters::Filters::new(account.id);
                                        filter_dialogs.clear();
                                        let _ = events.send(Event::Ready { account, generation });
                                        spawn_dialogs(
                                            &mut tasks,
                                            client.clone(),
                                            session.clone(),
                                            &mut dialog_generation,
                                        );
                                        spawn_discovery(&mut tasks, client.clone(), current_account_id, generation);
                                    }
                                    Ok(_) => {}
                                    Err(error) => send_error(&events, ErrorScope::Login, rpc_error(&error)),
                                }
                            }
                        }
                    }
                    Some(Ok(TaskOutput::PasswordRequired { token, generation })) => {
                        if generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        active_auth = None;
                        let hint = token.hint.clone();
                        let has_recovery = token.has_recovery;
                        let has_secure_values = token.has_secure_values;
                        let mut flow = auth.lock().await;
                        flow.password = Some(token);
                        drop(flow);
                        let _ = events.send(Event::PasswordRequired {
                            hint,
                            has_recovery,
                            has_secure_values,
                            generation,
                        });
                    }
                    Some(Ok(TaskOutput::LoginError { generation, message, login, password, reset })) => {
                        if generation == auth_generation.load(Ordering::SeqCst) {
                            active_auth = None;
                            {
                                let mut flow = auth.lock().await;
                                if login.is_some() { flow.login = login; }
                                if password.is_some() { flow.password = password; }
                                if reset {
                                    flow.login = None;
                                    flow.password = None;
                                }
                            }
                            if reset { let _ = events.send(Event::NeedPhone); }
                            send_error(&events, ErrorScope::Login, message);
                        }
                    }
                    Some(Ok(TaskOutput::Authenticated { account, generation })) => {
                        if generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        active_auth = None;
                        authorized = true;
                        {
                            let mut flow = auth.lock().await;
                            flow.login = None;
                            flow.password = None;
                            flow.signup_terms = None;
                        }
                        current_account_id = account.id;
                        dialog_filters = filters::Filters::new(account.id);
                        filter_dialogs.clear();
                        let _ = events.send(Event::Ready { account, generation });
                        spawn_dialogs(
                            &mut tasks,
                            client.clone(),
                            session.clone(),
                            &mut dialog_generation,
                        );
                        spawn_discovery(&mut tasks, client.clone(), current_account_id, generation);
                    }
                    Some(Ok(TaskOutput::Profile { result, account_id, generation })) => {
                        if account_id != current_account_id
                            || generation != auth_generation.load(Ordering::SeqCst)
                        {
                            continue;
                        }
                        match result {
                            Ok(Some(profile)) => {
                                let _ = events.send(Event::ProfileLoaded {
                                    profile,
                                    account_id,
                                    generation,
                                });
                            }
                            Ok(None) | Err(_) => {
                                let _ = events.send(Event::ProfileFailed {
                                    account_id,
                                    generation,
                                });
                            }
                        }
                    }
                    Some(Ok(TaskOutput::Pins {
                        folder_id,
                        generation,
                        revision,
                        result,
                    })) => {
                        if generation == dialog_generation && pin_revisions.get(&folder_id) == Some(&revision) {
                            match result {
                                Ok(pins) => {
                                    events.send(Event::DialogPins { folder_id, pins });
                                }
                                Err(error) => send_error(&events, ErrorScope::Filters, rpc_error(&error)),
                            }
                        }
                    }

                    Some(Ok(TaskOutput::Dialogs {
                        cursor,
                        result,
                        generation,
                    })) => {
                        if generation != dialog_generation {
                            continue;
                        }
                        let append = cursor.is_some();
                        match result {
                            Ok((dialogs, next)) => {
                                let has_more = next.is_some();
                                dialog_iterator = next.map(Some);
                                let mut filter_metadata = Vec::with_capacity(dialogs.len());
                                let chats: Vec<_> = dialogs
                                    .into_iter()
                                    .map(|mut dialog| {
                                        let chat_id = dialog.id;
                                        peers.insert(chat_id, dialog.reference);
                                        membership.observe(&mut tasks, &client, current_account_id, dialog_generation, &mut dialog);
                                        dialog.filter.remember(&mut filter_dialogs);
                                        filter_metadata.push(dialog.filter);
                                        if let Some(peer) = dialog.peer {
                                            if crate::media::stories::has_recent_stories(&peer) {
                                                events.send(Event::ActiveStoryPeer(chat_id));
                                            }
                                            avatars.register(&peer);
                                        }
                                        dialog.chat
                                    })
                                    .collect();
                                if !append && current_account_id > 0 {
                                    let (snapshot, chats, account) = (cache.clone(), chats.clone(), current_account_id);
                                    tasks.spawn_blocking(move || {
                                        snapshot.save_dialogs(account, &chats);
                                        TaskOutput::None
                                    });
                                }
                                let _ = events.send(Event::DialogsLoaded {
                                    chats,
                                    filter_dialogs: filter_metadata,
                                    append,
                                    has_more,
                                });
                            }
                            Err(error) => {
                                dialog_iterator = Some(cursor);
                                let flood_wait = matches!(&error, InvocationError::Rpc(rpc) if rpc.name == "FLOOD_WAIT" || rpc.name == "FLOOD_PREMIUM_WAIT");
                                let retry_after = match &error {
                                    InvocationError::Rpc(rpc) if flood_wait => {
                                        u64::from(rpc.value.unwrap_or(5))
                                    }
                                    _ => 5,
                                };
                                send_error(
                                    &events,
                                    ErrorScope::Dialogs {
                                        retry_after: Duration::from_secs(retry_after.max(1)),
                                        flood_wait,
                                    },
                                    rpc_error(&error),
                                );
                            }
                        }
                    }

                    Some(Ok(TaskOutput::ForwardAuthors {
                        account_id, generation, origin, sources, result,
                    })) => {
                        if authorized && current_account_id == account_id
                            && generation == auth_generation.load(Ordering::SeqCst)
                        {
                            if let Ok(authors) = &result {
                                for peer in authors {
                                    channel_tools::remember_profile(&mut peers, PeerInfo::from(peer));
                                }
                            }
                            avatars.complete_forward_authors(account_id, origin, sources, result, &events);
                        }
                    }

                    Some(Ok(TaskOutput::Scheduled(target,token,result)))=>{
                        if !authorized || target.account!=current_account_id || target.generation!=auth_generation.load(Ordering::SeqCst){continue;}
                        let result=result.map(|batch|batch.map(|b|{
                            let chat=target.chat;
                            register_history_avatars(&mut avatars,peers.get(&chat).copied(),&b.history);
                            for (local,media) in b.history.media {media_items.insert((chat,local),media);}
                            scheduled::Rows{messages:b.history.messages,info:b.info}
                        }));
                        events.send(Event::Scheduled(scheduled::Completion{target,token,result}));
                    }
                    Some(Ok(TaskOutput::Messages { chat_id, direction, request_id, result })) => {
                        if let Ok(history) = &result {
                            register_history_avatars(&mut avatars, peers.get(&chat_id).copied(), history);
                        }
                        complete_history(&mut media_items, &events, chat_id, direction, request_id, result);
                    }
                    Some(Ok(TaskOutput::ResolvedMessages { chat_id, reference, request_id, result })) => {
                        peers.insert(chat_id, reference);
                        if let Ok(history) = &result {
                            register_history_avatars(&mut avatars, Some(reference), history);
                        }
                        complete_history(&mut media_items, &events, chat_id, HistoryDirection::Initial, request_id, result);
                    }
                    Some(Ok(TaskOutput::AttachmentSent { chat_id, draft, result })) => {
                        match *result {
                            Ok(message) if message.id() == 0 => {
                                let _ = events.send(Event::SendFailed {
                                    chat_id,
                                    draft,
                                    error: "Telegram не подтвердил идентификатор сообщения. Проверьте историю перед повторной отправкой.".into(),
                                });
                            }
                            Ok(message) => {
                                let mut converted = convert_message(&message);
                                converted.outgoing = true;
                                media_items.track(chat_id, converted.id);
                                let media = message.media();
                                if let Some(media) = media {
                                    media_items.insert((chat_id, converted.id), media);
                                }
                                let _ = events.send(Event::MessageSent {
                                    chat_id,
                                    message: converted,
                                    raw: message.raw,
                                });
                            }
                            Err(error) => {
                                let _ = events.send(Event::SendFailed { chat_id, draft, error });
                            }
                        }
                    }
                    Some(Ok(TaskOutput::Archive { generation, result })) => {
                        if generation != dialog_generation {
                            continue;
                        }
                        match result {
                            Ok(dialogs) => {
                                let mut filter_metadata = Vec::with_capacity(dialogs.len());
                                let chats = dialogs
                                    .into_iter()
                                    .map(|mut dialog| {
                                        let chat_id = dialog.id;
                                        peers.insert(chat_id, dialog.reference);
                                        membership.observe(&mut tasks, &client, current_account_id, dialog_generation, &mut dialog);
                                        dialog.filter.remember(&mut filter_dialogs);
                                        filter_metadata.push(dialog.filter);
                                        if let Some(peer) = dialog.peer {
                                            if crate::media::stories::has_recent_stories(&peer) {
                                                events.send(Event::ActiveStoryPeer(chat_id));
                                            }
                                            avatars.register(&peer);
                                        }
                                        dialog.chat
                                    })
                                    .collect();
                                let _ = events.send(Event::ArchiveLoaded {
                                    chats,
                                    filter_dialogs: filter_metadata,
                                });
                            }
                            Err(error) => send_error(&events, ErrorScope::Archive, rpc_error(&error)),
                        }
                    }

                    Some(Ok(TaskOutput::FolderSaved { account, generation, token, result })) => {
                        if account == current_account_id && generation == auth_generation.load(Ordering::SeqCst) {
                            if matches!(&result, Ok(out) if !matches!(out,settings_folders::Outcome::Links(_) | settings_folders::Outcome::Recommended(_) | settings_folders::Outcome::Suggestions(_))) {
                                spawn_dialog_filters(&mut tasks, client.clone(), dialog_generation);
                            }
                            events.send(Event::FolderSaved {account, generation, token, result});
                        }
                    }
                    Some(Ok(TaskOutput::Filters { generation, result })) => {
                        if generation != dialog_generation { continue; }
                        match result {
                            Ok(snapshot) => {
                                let (store, saved, account) = (cache.clone(), snapshot.clone(), current_account_id);
                                tasks.spawn_blocking(move || {
                                    store.save_filters(account, &saved);
                                    TaskOutput::None
                                });
                                dialog_filters.apply_snapshot(snapshot);
                                let known = filter_dialogs.keys().copied().collect::<HashSet<_>>();
                                let required = dialog_filters.required_dialog_peers(&known);
                                spawn_filter_dialogs(&mut tasks, client.clone(), session.clone(), required, generation);
                                let _ = events.send(Event::FiltersLoaded {
                                    filters: dialog_filters.iter().cloned().collect(),
                                    revision: dialog_filters.revision(),
                                    tags_enabled: dialog_filters.tags_enabled(),
                                });
                            }
                            Err(error) => send_error(&events, ErrorScope::Filters, rpc_error(&error)),
                        }
                    }
                    Some(Ok(TaskOutput::SavedPage{account,generation,id,mut result}))=>{
                        if account==current_account_id && generation==auth_generation.load(Ordering::SeqCst){
                            if let Ok(saved::Page::Sources{rows,..})=&mut result {for row in rows{if let Some(peer)=row.avatar_peer.take(){avatars.register(&peer);}}}
                            if let Ok(saved::Page::History{rows,..})=&mut result {for row in rows {if let Some(media)=row.raw_media.take(){media_items.track(account,row.id);media_items.insert((account,row.id),media);}}}
                            events.send(Event::SavedPage{account,generation,id,result});
                        }
                    }
                    Some(Ok(TaskOutput::Joined(reply))) => {
                        if let Some(update) = membership.finish(dialog_generation, reply) {
                            if matches!(update.row, joined::ResultRow::Forbidden) {
                                filter_dialogs.remove(&update.chat());
                            }
                            events.send(Event::DialogJoined {
                                generation: auth_generation.load(Ordering::SeqCst),
                                update,
                            });
                        }
                    }
                    Some(Ok(TaskOutput::FilterDialogs { generation, result })) => {
                        if generation != dialog_generation {
                            continue;
                        }
                        match result {
                            Ok(dialogs) => {
                                let mut filter_metadata = Vec::with_capacity(dialogs.len());
                                let mut editor_only = Vec::new();
                                let chats = dialogs
                                    .into_iter()
                                    .filter_map(|(mut dialog, status)| {
                                        let chat_id = dialog.id;
                                        peers.insert(chat_id, dialog.reference);
                                        if !status.visible(dialog.chat.pinned, dialog.chat.top_message) {
                                            membership.forget(chat_id);
                                            let withdrawn = !matches!(status, filters::DialogPresence::History);
                                            if withdrawn {
                                                filter_dialogs.remove(&chat_id);
                                            }
                                            if let Some(peer) = dialog.peer {
                                                avatars.register(&peer);
                                            }
                                            editor_only.push(filters::InactiveDialog { chat: dialog.chat, withdrawn });
                                            return None;
                                        }
                                        membership.observe(&mut tasks, &client, current_account_id, dialog_generation, &mut dialog);
                                        dialog.filter.remember(&mut filter_dialogs);
                                        filter_metadata.push(dialog.filter);
                                        if let Some(peer) = dialog.peer {
                                            if crate::media::stories::has_recent_stories(&peer) {
                                                events.send(Event::ActiveStoryPeer(chat_id));
                                            }
                                            avatars.register(&peer);
                                        }
                                        Some(dialog.chat)
                                    })
                                    .collect();
                                let _ = events.send(Event::FilterDialogsLoaded {
                                    chats,
                                    editor_only,
                                    filter_dialogs: filter_metadata,
                                });
                            }
                            Err(error) => send_error(&events, ErrorScope::Filters, rpc_error(&error)),
                        }
                    }

                    Some(Ok(TaskOutput::SignedOut)) => {
                        let mut flow = auth.lock().await;
                        flow.login = None;
                        flow.password = None;
                        flow.signup_terms = None;
                        drop(flow);
                        let _ = events.send(Event::SignedOut);
                        break ConnectionControl::Reconnect(settings.clone());
                    }
                    Some(Ok(TaskOutput::SignOutFailed)) => signing_out = false,
                    Some(Ok(TaskOutput::DiscoveryLoaded { account, generation, top_peers, stories, stealth })) => {
                        if !authorized || current_account_id != account || auth_generation.load(Ordering::SeqCst) != generation { continue; }
                        if let Some(mode) = stealth {
                            events.send(Event::StoryStealth { account, generation, token:None, result:Ok(mode) });
                        }
                        for (peer, chat_id) in top_peers
                            .iter()
                            .map(|entry| (&entry.avatar_peer, entry.chat_id))
                            .chain(stories.iter().map(|entry| (&entry.peer, entry.chat_id)))
                        {
                            if let Err(error) = session.cache_peer(PeerInfo::from(peer)).await {
                                warn!("Failed to cache discovery peer: {error}");
                            }
                            match peer.to_ref().await {
                                Ok(Some(reference)) => {
                                    peers.insert(chat_id, reference);
                                }
                                Ok(None) => warn!("Discovery peer has no reference"),
                                Err(error) => warn!("Failed to resolve discovery peer: {error}"),
                            }
                            avatars.register(peer);
                        }
                        let _ = events.send(Event::TopPeersLoaded(top_peers));
                        let _ = events.send(Event::StoriesLoaded(stories));
                    }

                    Some(Ok(TaskOutput::PeerProfilePage { account, generation, chat, token, result })) => {
                        if !authorized || account != current_account_id || generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        if let Ok(peer_info::Page::Bot(
                            peer_info::bot::Reply::Communities(rows)
                            | peer_info::bot::Reply::Referral(_, Some(rows))
                        )) = &result {
                            for peer in rows {
                                avatars.register(peer);
                            }
                        }
                        if let Ok(peer_info::Page::Bot(peer_info::bot::Reply::Upgraded(group, _))) = &result
                            && let Some(id) = group.id().bot_api_dialog_id()
                            && let Ok(Some(reference)) = group.to_ref().await
                        {
                            avatars.register(group);
                            peers.insert(id, reference);
                        }
                        if let Ok(peer_info::Page::Gift(gift)) = &result
                            && let Some(peer) = gift.owner.as_ref() {
                            avatars.register(peer);
                            if let Some(id) = peer.id().bot_api_dialog_id()
                                && let Ok(Some(reference)) = peer.to_ref().await {
                                peers.insert(id, reference);
                            }
                        }
                        if let Ok(peer_info::Page::GiftOptions(options)) = &result
                            && let peer_info::gifts::market::Options::Recipients(rows)=options.as_ref() {
                            for peer in rows { avatars.register(peer); }
                        }
                        if let Ok(peer_info::Page::Gifts(gifts)) = &result {
                            for peer in &gifts.peers { avatars.register(peer); }
                        }
                        if let Ok(peer_info::Page::CommonGroups(rows, _)) = &result {
                            for peer in rows {
                                avatars.register(peer);
                                if let Some(id) = peer.id().bot_api_dialog_id()
                                    && let Ok(Some(reference)) = peer.to_ref().await {
                                    peers.insert(id, reference);
                                }
                            }
                        }
                        if let Ok(peer_info::Page::Members(members, _)) = &result {
                            for member in members {
                                if let Some(peer)=&member.participant.peer { avatars.register(peer); }
                                if let Some(reference) = member.participant.reference
                                    && let Some(id) = reference.id.bot_api_dialog_id()
                                {
                                    peers.insert(id, reference);
                                }
                            }
                        }
                        events.send(Event::PeerProfilePage { account, chat, token, result });
                    }
                    Some(Ok(TaskOutput::OpenPeer { account, generation, token, result })) => {
                        if !authorized || account != current_account_id || generation != auth_generation.load(Ordering::SeqCst) { continue; }
                        if let Ok(peer) = &result {
                            if let Some(id) = peer.id().bot_api_dialog_id()
                                && let Ok(Some(reference)) = peer.to_ref().await {
                                peers.insert(id, reference);
                            }
                            avatars.register(peer);
                        }
                        events.send(Event::OpenPeer { account, generation, token, result });
                    }
                    Some(Ok(TaskOutput::ChannelTools { account, chat, token, result })) => {
                        if !authorized || account != current_account_id { continue; }
                        let mut result = result.map(|loaded| {
                            for peer in &loaded.peers {
                                avatars.register(peer);
                                channel_tools::remember_profile(&mut peers, PeerInfo::from(peer));
                            }
                            loaded.page
                        });
                        if let Ok(channel_tools::Page::Pins(channel_tools::pins::Reply::Unpinned { ids, .. })) = &mut result
                            && !ids.is_empty()
                        {
                            events.send(Event::PinnedMessagesChanged { chat, messages: std::mem::take(ids), pinned: false });
                        }
                        if let Ok(channel_tools::Page::Pins(channel_tools::pins::Reply::Slice(batch))) = &mut result {
                            for (id, media) in std::mem::take(&mut batch.media) {
                                media_items.track(chat, id);
                                media_items.insert((chat, id), media);
                            }
                        }
                        if let Ok(channel_tools::Page::Comments(page)) = &mut result {
                            let group = page.target.chat.id;
                            peers.insert(group, page.target.peer);
                            for (id, media) in std::mem::take(&mut page.media) {
                                media_items.track(group, id);
                                media_items.insert((group, id), media);
                            }
                        }
                        if let Ok(channel_tools::Page::Settings(channel_settings::Page::Migrated { group, .. })) = &result
                            && let Some(id) = group.id().bot_api_dialog_id()
                            && let Ok(Some(reference)) = group.to_ref().await
                        {
                            avatars.register(group);
                            peers.insert(id, reference);
                        }
                        if let Ok(channel_tools::Page::Details(details)) = &result {
                            for link in [&details.linked, &details.direct].into_iter().flatten() {
                                if let Some(id) = link.id().bot_api_dialog_id()
                                    && let Ok(Some(reference)) = link.to_ref().await
                                {
                                    peers.insert(id, reference);
                                }
                            }
                        }
                        events.send(Event::ChannelTools { chat, token, result });
                    }
                    Some(Ok(TaskOutput::Directory { account, token, result })) => {
                        if !authorized || account != current_account_id { continue; }
                        if let Ok(page) = &result {
                            for peer in &page.peers {
                                if let Some(id) = peer.id().bot_api_dialog_id()
                                    && let Ok(Some(reference)) = peer.to_ref().await {
                                    peers.insert(id, reference);
                                }
                                avatars.register(peer);
                            }
                        }
                        events.send(Event::Directory { account, token, result });
                    }
                    Some(Ok(TaskOutput::GlobalSearch { request_id, result })) => {
                        if global_search.remove(&request_id).is_none() {
                            continue;
                        }
                        if let Ok(page) = &result {
                            for (&id, peer) in &page.peers {
                                if let Ok(Some(reference)) = peer.to_ref().await {
                                    peers.insert(id, reference);
                                }
                                avatars.register(peer);
                            }
                        }
                        events.send(Event::GlobalSearchFinished {
                            request_id, result: result.map_err(|error| rpc_error(&error)),
                        });
                    }
                    Some(Ok(TaskOutput::NotifyExceptions{account,generation,category,mut result}))=>{
                        if !authorized || account != current_account_id || generation != auth_generation.load(Ordering::SeqCst) {continue}
                        if let Ok(list)=&mut result {
                            for (entry,peer) in list.rows.iter_mut().zip(&list.peers) {
                                // Keep the richer local profile for minimal updates.
                                let id = entry.chat.id;
                                if let Some(known) = avatars.peer(id)
                                    && (avatars::is_minimal(peer) || entry.chat.title.trim().is_empty())
                                    && !avatars::is_minimal(known)
                                    && settings_notifications::exceptions::eligible(known) {
                                    entry.chat = discovery_chat(known,channel_tools::peer_name(known));
                                }
                                avatars.register(peer);
                                if let Some(id)=peer.id().bot_api_dialog_id()
                                    && !peers.contains_key(&id) && let Ok(Some(reference))=peer.to_ref().await {
                                    peers.insert(id,reference);
                                }
                            }
                        }
                        events.send(Event::NotifyExceptions{account,generation,category,result:result.map(|list|list.rows)});
                    }
                    Some(Ok(TaskOutput::PrivacyOverview{account,generation,action,result})) => {
                        if authorized && account == current_account_id && generation == auth_generation.load(Ordering::SeqCst) {
                            if let Ok(settings_privacy::OverviewValues::Blocked(rows)) = &result {
                                for row in rows {
                                    if let Some(peer) = &row.data { avatars.register(peer); }
                                    if let Some(reference) = row.peer { peers.insert(row.id, reference); }
                                }
                            }
                            events.send(Event::PrivacyOverview {account,generation,action,result});
                        }
                    }
                    Some(Ok(TaskOutput::CallLogReply{request_id,result})) => {
                        if let Ok(call_log::Outcome::Found(found) | call_log::Outcome::Resolved{participants:found,..})=&result {
                            for user in found {
                                if let Some(id)=user.id().bot_api_dialog_id() && let Ok(Some(reference))=user.to_ref().await {
                                    peers.insert(id,reference);
                                    avatars.register(user);
                                }
                            }
                        }
                        events.send(Event::CallLogReply{request_id,result});
                    }
                    Some(Ok(TaskOutput::CallLog { request_id, result })) => {
                        if let Ok(page) = &result {
                            for (&id, peer) in &page.peers {
                                if let Ok(Some(reference)) = peer.to_ref().await {
                                    peers.insert(id, reference);
                                }
                                avatars.register(peer);
                            }
                        }
                        events.send(Event::CallLogLoaded {
                            request_id,
                            result: result.map_err(|error| rpc_error(&error)),
                        });
                    }
                    Some(Ok(TaskOutput::SearchMessageContext { chat_id, message_id, request_id, result })) => {
                        if search_context.remove(&request_id).is_none() {
                            continue;
                        }
                        let result = result.map(|(history, has_newer)| {
                            register_history_avatars(&mut avatars, peers.get(&chat_id).copied(), &history);
                            for message in &history.messages {
                                media_items.track(chat_id, message.id);
                            }
                            for (id, media) in history.media {
                                media_items.insert((chat_id, id), media);
                            }
                            (history.messages, history.has_more, has_newer)
                        }).map_err(|error| rpc_error(&error));
                        events.send(Event::SearchMessageContext { chat_id, message_id, request_id, result });
                    }
                    Some(Ok(TaskOutput::StoryViews{target,result}))=>{
                        if !target.matches(current_account_id,auth_generation.load(Ordering::SeqCst)) {continue;}
                        if let Ok(page)=&result {
                            for row in &page.rows{
                                avatars.register(&row.peer);
                                if let Ok(Some(reference))=row.peer.to_ref().await{
                                    peers.entry(row.id).or_insert(reference);
                                }
                            }
                        }
                        events.send(Event::StoryViews(target,result));
                    }
                    Some(Ok(TaskOutput::ReactionPoll { chat_id, message_ids, started, batch })) => {
                        let authors = batch.users.into_iter()
                            .map(|user| Peer::User(grammers_client::peer::User::from_raw(&client, user)))
                            .chain(batch.chats.into_iter().map(|chat| Peer::from_raw(&client, chat)))
                            .filter_map(|peer| {
                                let id = peer.id().bot_api_dialog_id()?;
                                avatars.register(&peer);
                                let author = avatars::message_author(&peer)?;
                                known_reactor_names.insert(id).then_some((id, author))
                            }).collect::<Vec<_>>();
                        if !authors.is_empty() {
                            events.send(Event::SavedAuthors { account_id: current_account_id, authors });
                        }
                        let mut updates = batch.updates.into_iter().filter_map(|update| {
                            (peer_id(&update.peer) == chat_id).then(|| {
                                let tl::enums::MessageReactions::Reactions(data) = update.reactions;
                                (update.msg_id, reactions::update_from_tl(&data))
                            })
                        }).collect::<HashMap<_, _>>();
                        // Telegram may omit messages that no longer have reactions.
                        let updates = message_ids.into_iter().map(|id| (id, updates.remove(&id).unwrap_or_default())).collect();
                        events.send(Event::ReactionsPolled { chat_id, started, updates });
                    }
                    Some(Ok(TaskOutput::None)) => {}
                    Some(Err(error)) if error.is_cancelled() => {}
                    Some(Err(error)) => {
                        error!("Telegram task failed: {error}");
                        send_error(&events, ErrorScope::General, "Фоновая задача завершилась с ошибкой".into());
                    }
                    None => {}
                }
            }
            raw = async { update_receiver.as_mut().expect("raw updates").recv().await }, if update_receiver.is_some() => {
                if let Some(ref raw) = raw
                    && contains_login_token(raw)
                {
                    qr_notify.notify_one();
                } else if raw.is_none() {
                    update_receiver = None;
                }
            }
            update = async { live_updates.as_mut().expect("live updates").recv().await }, if live_updates.is_some() => {
                match update {
                    Some(Ok(Update::NewMessage(message))) => {
                        filters::FilterDialog::observe_channel(&mut filter_dialogs, message.state.message_box);
                        let notification = MessageNotification::from_update(&message.raw, &active_channel.borrow());
                        let message = message.into_inner();
                        let Some(chat_id) = message.peer_id().bot_api_dialog_id() else {
                            continue;
                        };
                        let reference = match peers.get(&chat_id) {
                            Some(reference) => Some(*reference),
                            None => message.peer_ref().await.ok().flatten(),
                        };
                        if let Some(reference) = reference {
                            peers.insert(chat_id, reference);
                        }
                        if let Some(peer) = message.peer() { avatars.register(peer); }
                        if let Some(author) = message.sender() {
                            if let Some(reference) = reference {
                                avatars.register_history(author, reference, message.id());
                            } else { avatars.register(author); }
                        }
                        media_items.track(chat_id, message.id());
                        if let Some(media) = message.media() {
                            media_items.insert((chat_id, message.id()), media);
                        }
                        let known_peer = avatars.peer(chat_id);
                        if let Some((chat, converted)) = chat_and_message(&message, known_peer) {
                            if let tl::enums::Message::Service(service) = &message.raw
                                && matches!(&service.action,
                                    tl::enums::MessageAction::NoForwardsToggle(_)
                                    | tl::enums::MessageAction::SetChatTheme(_)
                                    | tl::enums::MessageAction::SetChatWallPaper(_))
                            {
                                events.send(Event::ChatAppearanceChanged(chat.id));
                            }
                            let _ = events.send(Event::NewMessage { chat, message: converted, notification });
                        } else {
                            // Short socket updates can arrive while full dialog data is still loading.
                            events.send(Event::LiveMessageWithoutPeer { chat_id, message: convert_message(&message),notification });
                        }
                    }
                    Some(Ok(Update::MessageEdited(message))) => {
                        filters::FilterDialog::observe_channel(&mut filter_dialogs, message.state.message_box);
                        let chat_id = message.peer_id().bot_api_dialog_id().unwrap_or_default();
                        let converted = convert_message(&message);
                        media_items.track(chat_id, converted.id);
                        let key = (chat_id, converted.id);
                        media_items.remove(&key);
                        if let Some(media) = message.media() {
                            media_items.insert(key, media);
                        }
                        let _ = events.send(Event::MessageEdited { chat_id, message: converted });
                    }
                    Some(Ok(Update::MessageDeleted(deletion))) => {
                        filters::FilterDialog::observe_channel(&mut filter_dialogs, deletion.state.message_box);
                        let chat_id = deletion.channel_id().and_then(PeerId::channel).and_then(PeerId::bot_api_dialog_id);
                        let ids = deletion.into_messages();
                        if let Some(chat_id) = chat_id {
                            for id in &ids {
                                media_items.forget(chat_id, *id);
                                media_items.remove(&(chat_id, *id));
                            }
                            let _ = events.send(Event::MessagesDeleted { chat_id: Some(chat_id), ids });
                        } else {
                            for (chat_id,ids) in media_items.deleted_by_dialog(ids) {
                                let _ = events.send(Event::MessagesDeleted { chat_id, ids });
                            }
                        }
                    }
                    Some(Ok(Update::Raw(raw))) => {
                        calls.update(current_account_id, &raw.raw);
                        if let Some(reply)=spoken::change(&raw.raw) {
                            events.send(Event::Spoken{account:current_account_id,
                                generation:auth_generation.load(Ordering::SeqCst),reply});
                        }
                        if let Some(event) = web_page::change(current_account_id, &raw.raw) {
                            events.send(event);
                        }
                        // A peer can start or end a video chat while the local user is idle.
                        if let Some(change) = channel_tools::live_call::change(&raw.raw) {
                            events.send(Event::GroupCallChanged {
                                account: current_account_id,
                                generation: auth_generation.load(Ordering::SeqCst),
                                change: Box::new(change),
                            });
                        }
                        if let Some(chat)=scheduled::changed(&raw.raw) {
                            events.send(Event::ScheduledChanged(scheduled::Target{
                                account:current_account_id,generation:auth_generation.load(Ordering::SeqCst),chat,
                            }));
                        }
                        // Raw updates carry an id only. Resolve the dialog before
                        // changing membership, folder type or channel permissions.
                        if let Some(chat_id) = changed_dialog_peer(&raw.raw, current_account_id) {
                            membership.forget(chat_id);
                            events.send(Event::DialogPeerChanged {
                                account: current_account_id,
                                generation: auth_generation.load(Ordering::SeqCst),
                                chat_id,
                            });
                        }
                        match &raw.raw {
                            tl::enums::Update::StarsRevenueStatus(update) => {
                                if let Ok(status) = peer_info::earn::Status::read(&update.status) {
                                    events.send(Event::RevenueStatus {
                                        account: current_account_id,
                                        generation: auth_generation.load(Ordering::SeqCst),
                                        chat: peer_id(&update.peer),
                                        status,
                                    });
                                }
                            }
                            tl::enums::Update::PendingJoinRequests(update) => {
                                events.send(Event::Extra(current_account_id,Ok(extras::Reply::JoinRequests {
                                    chat:peer_id(&update.peer),count:update.requests_pending.max(0),
                                })));
                            }
                            tl::enums::Update::AttachMenuBots => {
                                events.send(Event::Extra(current_account_id,Ok(extras::Reply::RefreshDrawer)));
                            }
                            tl::enums::Update::BotMenuButton(b) => {
                                events.send(Event::Extra(current_account_id, Ok(extras::Reply::Keyboard(
                                    bots::Reply::Changed(b.bot_id,b.button.clone())))));
                            }
                            tl::enums::Update::WebViewResultSent(v) => {
                                events.send(Event::Extra(current_account_id, Ok(extras::Reply::Keyboard(
                                    bots::Reply::Closed(v.query_id)))));
                            }
                            tl::enums::Update::PeerBlocked(change) => {
                                events.send(Event::PeerBlocked{
                                    account:current_account_id, generation:auth_generation.load(Ordering::SeqCst),
                                    target:peer_id(&change.peer_id), blocked:change.blocked,
                                });
                            }
                            tl::enums::Update::UserEmojiStatus(change) if change.user_id == current_account_id => {
                                events.send(Event::EmojiStatus{
                                    account:current_account_id,
                                    generation:auth_generation.load(Ordering::SeqCst),
                                    result:emoji_status::ResultPage::Changed(emoji_status::current(&change.emoji_status)),
                                });
                            }
                            tl::enums::Update::UserEmojiStatus(change) => {
                                events.send(Event::PeerEmojiStatus {
                                    account: current_account_id,
                                    generation: auth_generation.load(Ordering::SeqCst),
                                    peer: change.user_id,
                                    status: emoji_status::current(&change.emoji_status)
                                        .map(|(choice, until)| (choice.document, until)),
                                });
                            }
                            tl::enums::Update::UserStatus(change) if change.user_id == current_account_id => {
                                let presence=profile::presence_from_raw(&change.status);
                                if let Some(presence) = status.observe(presence) {
                                    events.send(Event::PeerPresence {
                                        account:current_account_id, generation: auth_generation.load(Ordering::SeqCst),
                                        peer:current_account_id, presence,
                                    });
                                }
                                let time = match change.status {
                                    tl::enums::UserStatus::Online(ref s)=>s.expires,
                                    tl::enums::UserStatus::Offline(ref s)=>s.was_online,
                                    _=>0
                                };
                                events.send(Event::Extra(current_account_id,Ok(extras::Reply::OtherOnline(time))));
                            }
                            tl::enums::Update::UserStatus(change) => {
                                events.send(Event::PeerPresence {
                                    account: current_account_id,
                                    generation: auth_generation.load(Ordering::SeqCst),
                                    peer: change.user_id,
                                    presence: profile::presence_from_raw(&change.status),
                                });
                            }
                            tl::enums::Update::ChannelParticipant(change) if change.user_id==current_account_id => {
                                use tl::enums::ChannelParticipant as P;
                                if matches!(change.prev_participant,None|Some(P::Left(_)|P::Banned(_)))
                                    && matches!(change.new_participant,Some(P::Participant(_)|P::ParticipantSelf(_)|P::Admin(_)|P::Creator(_)))
                                    && let Some(id)=PeerId::channel(change.channel_id).and_then(PeerId::bot_api_dialog_id) {
                                    events.send(Event::Extra(current_account_id,Ok(extras::Reply::Joined(id))));
                                }
                            }
                            tl::enums::Update::ChannelTooLong(gap) => {
                                if let Some(id) = PeerId::channel(gap.channel_id).and_then(PeerId::bot_api_dialog_id) {
                                    events.send(Event::LiveHistoryGap(Some(id)));
                                }
                            }
                            tl::enums::Update::PtsChanged => {
                                events.send(Event::LiveHistoryGap(None));
                            }
                            tl::enums::Update::PinnedChannelMessages(change) => {
                                if let Some(id) = PeerId::channel_unchecked(change.channel_id).bot_api_dialog_id() {
                                    events.send(Event::PinnedMessagesChanged { chat: id, messages: change.messages.clone(), pinned: change.pinned });
                                }
                            }
                            tl::enums::Update::PinnedMessages(change) => {
                                events.send(Event::PinnedMessagesChanged { chat: peer_id(&change.peer), messages: change.messages.clone(), pinned: change.pinned });
                            }
                            tl::enums::Update::PeerWallpaper(change) => {
                                events.send(Event::ChatAppearanceChanged(peer_id(&change.peer)));
                            }
                            _ => {}
                        }
                        if matches!(&raw.raw,tl::enums::Update::SavedRingtones){
                            events.send(Event::TonesInvalidated);
                        }
                        if let tl::enums::Update::NotifySettings(update) = &raw.raw {
                            if let tl::enums::NotifyPeer::NotifyForumTopic(t) = &update.peer {
                                events.send(Event::TopicNotify {
                                    account: current_account_id,
                                    generation: auth_generation.load(Ordering::SeqCst),
                                    chat: peer_id(&t.peer),
                                    topic: t.top_msg_id,
                                    request: None,
                                    values: settings_notifications::PeerValues::parse(&update.notify_settings),
                                });
                            }
                            let category = match update.peer {
                                tl::enums::NotifyPeer::NotifyUsers => Some(settings_notifications::Category::Private),
                                tl::enums::NotifyPeer::NotifyChats => Some(settings_notifications::Category::Groups),
                                tl::enums::NotifyPeer::NotifyBroadcasts => Some(settings_notifications::Category::Channels),
                                _ => None,
                            };
                            if let Some(category) = category {
                                let tl::enums::PeerNotifySettings::Settings(s) = &update.notify_settings;
                                events.send(Event::NotifyCategoryPush {
                                    category,
                                    values: settings_notifications::Values::from_raw(s),
                                });
                            }
                            if matches!(
                                update.peer,
                                tl::enums::NotifyPeer::NotifyChats | tl::enums::NotifyPeer::NotifyUsers
                            ) {
                                let tl::enums::PeerNotifySettings::Settings(s) = &update.notify_settings;
                                events.send(Event::DialogDefaultMute {
                                    groups: matches!(update.peer, tl::enums::NotifyPeer::NotifyChats),
                                    until: s.mute_until.unwrap_or(0),
                                });
                            }
                            let target = match &update.peer {
                                tl::enums::NotifyPeer::Peer(p) => Some(Some(peer_id(&p.peer))),
                                tl::enums::NotifyPeer::NotifyBroadcasts => Some(None),
                                _ => None,
                            };
                            if let Some(chat_id) = target {
                                let tl::enums::PeerNotifySettings::Settings(s) = &update.notify_settings;
                                let tone = s.other_sound.as_ref().map(|sound| channel_tools::Tone::from_raw(Some(sound)));
                                if let Some(d) = chat_id.and_then(|id| filter_dialogs.get_mut(&id)) {
                                    d.mute_until = s.mute_until;
                                    d.silent_posts = s.silent;
                                    d.tone = tone;
                                    d.muted = s
                                        .mute_until
                                        .is_some_and(|end| i64::from(end) > chrono::Utc::now().timestamp());
                                }
                                events.send(Event::NotifySettingsChanged {
                                    chat_id,
                                    silent: s.silent,
                                    mute_until: s.mute_until,
                                    tone,
                                });
                            }
                        }
                        match dialog_filters.apply_update(&raw.raw) {
                            filters::ApplyUpdate::Changed => {
                                let known = filter_dialogs.keys().copied().collect::<HashSet<_>>();
                                let required = dialog_filters.required_dialog_peers(&known);
                                spawn_filter_dialogs(
                                    &mut tasks,
                                    client.clone(),
                                    session.clone(),
                                    required,
                                    dialog_generation,
                                );
                                let _ = events.send(Event::FiltersLoaded {
                                    filters: dialog_filters.iter().cloned().collect(),
                                    revision: dialog_filters.revision(),
                                    tags_enabled: dialog_filters.tags_enabled(),
                                });
                            }
                            filters::ApplyUpdate::ReloadRequired => {
                                spawn_dialog_filters(&mut tasks, client.clone(), dialog_generation);
                            }
                            filters::ApplyUpdate::Unchanged => {}
                        }
                        if matches!(&raw.raw,tl::enums::Update::SavedReactionTags){
                            events.send(Event::TagsChanged(current_account_id));
                        }
                        if let tl::enums::Update::MessageReactions(update) = &raw.raw {
                            let tl::enums::MessageReactions::Reactions(raw) = &update.reactions;
                            let _ = events.send(Event::ReactionUpdated {
                                chat_id: peer_id(&update.peer),
                                message_id: update.msg_id,
                                update: reactions::update_from_tl(raw),
                            });
                        }
                        let read = match &raw.raw {
                            tl::enums::Update::ReadHistoryOutbox(update) => PeerId::from(update.peer.clone())
                                .bot_api_dialog_id()
                                .map(|chat_id| (chat_id, update.max_id)),
                            tl::enums::Update::ReadChannelOutbox(update) => PeerId::channel(update.channel_id)
                                .and_then(PeerId::bot_api_dialog_id)
                                .map(|chat_id| (chat_id, update.max_id)),
                            _ => None,
                        };
                        if let Some((chat_id, max_id)) = read {
                            let _ = events.send(Event::ChatReadOutbox { chat_id, max_id });
                        }
                        if let tl::enums::Update::ReadChannelDiscussionOutbox(update) = &raw.raw
                            && let Some(chat_id) =
                                PeerId::channel(update.channel_id).and_then(PeerId::bot_api_dialog_id)
                        {
                            let _ = events.send(Event::DiscussionReadOutbox {
                                chat_id,
                                root: update.top_msg_id,
                                max_id: update.read_max_id,
                            });
                        }
                        match &raw.raw {
                            tl::enums::Update::FavedStickers => {events.send(Event::StickerChanged(stickers::Shelf::Favorites));}
                            tl::enums::Update::SavedGifs => {events.send(Event::StickerChanged(stickers::Shelf::Gifs));}
                            tl::enums::Update::RecentStickers => {events.send(Event::StickerChanged(stickers::Shelf::Recent));}
                            tl::enums::Update::StickerSets(_)
                            |tl::enums::Update::StickerSetsOrder(_)
                            |tl::enums::Update::NewStickerSet(_)
                            |tl::enums::Update::MoveStickerSetToTop(_) => {
                                events.send(Event::StickerChanged(stickers::Shelf::Installed));
                            }
                            tl::enums::Update::Story(update) => {
                                events.send(Event::StoryChanged(
                                    peer_id(&update.peer),
                                    Box::new(update.story.clone()),
                                ));
                            }
                            tl::enums::Update::StoriesStealthMode(update) => {
                                events.send(Event::StoryStealth {
                                    account: current_account_id, generation:auth_generation.load(Ordering::SeqCst),
                                    token:None, result:Ok((&update.stealth_mode).into()),
                                });
                            }
                            tl::enums::Update::ReadStories(update) => {
                                events.send(Event::StoriesRead {
                                    account: current_account_id,
                                    generation: auth_generation.load(Ordering::SeqCst),
                                    peer: peer_id(&update.peer), max_id: update.max_id,
                                });
                            }
                            tl::enums::Update::DialogUnreadMark(update) if update.saved_peer_id.is_none() => {
                                if let tl::enums::DialogPeer::Peer(p) = &update.peer {
                                    events.send(Event::DialogUnread {
                                        chat_id: peer_id(&p.peer),
                                        count: None,
                                        mark: Some(update.unread),
                                        read_through: None,
                                        folder_id: None,
                                    });
                                }
                            }
                            tl::enums::Update::ReadHistoryInbox(update) => {
                                if let Some(topic) = update.top_msg_id {
                                    events.send(Event::TopicRead {
                                        account: current_account_id, generation: auth_generation.load(Ordering::SeqCst),
                                        chat: peer_id(&update.peer), topic, max_id: update.max_id,
                                    });
                                } else {
                                    events.send(Event::DialogUnread {
                                        chat_id: peer_id(&update.peer),
                                        count: Some(update.still_unread_count),
                                        mark: None,
                                        read_through: Some(update.max_id),
                                        folder_id: update.folder_id,
                                    });
                                }
                            }
                            tl::enums::Update::ReadChannelDiscussionInbox(update) => {
                                if let Some(chat) = PeerId::channel(update.channel_id).and_then(PeerId::bot_api_dialog_id) {
                                    events.send(Event::TopicRead { account: current_account_id, generation: auth_generation.load(Ordering::SeqCst), chat, topic: update.top_msg_id, max_id: update.read_max_id });
                                }
                            }
                            tl::enums::Update::ReadChannelInbox(update) => {
                                if let Some(chat_id) =
                                    PeerId::channel(update.channel_id).and_then(PeerId::bot_api_dialog_id)
                                {
                                    events.send(Event::DialogUnread {
                                        chat_id,
                                        count: filter_dialogs.get(&chat_id).and_then(|current|
                                            current.confirmed_channel_count(update.pts, update.still_unread_count)),
                                        mark: None,
                                        read_through: Some(update.max_id),
                                        folder_id: update.folder_id,
                                    });
                                }
                            }
                            tl::enums::Update::FolderPeers(update) => {
                                let targets = update
                                    .folder_peers
                                    .iter()
                                    .filter_map(|p| {
                                        let tl::enums::FolderPeer::Peer(p) = p;
                                        peers
                                            .get(&peer_id(&p.peer))
                                            .map(|r| tl::types::InputDialogPeer { peer: (*r).into() }.into())
                                    })
                                    .collect();
                                spawn_filter_dialogs(
                                    &mut tasks,
                                    client.clone(),
                                    session.clone(),
                                    targets,
                                    dialog_generation,
                                );
                            }
                            tl::enums::Update::DialogPinned(_) | tl::enums::Update::PinnedDialogs(_) => {
                                let folder_id = match &raw.raw {
                                    tl::enums::Update::DialogPinned(u) => u.folder_id,
                                    tl::enums::Update::PinnedDialogs(u) => u.folder_id,
                                    _ => unreachable!(),
                                }
                                .unwrap_or(0);
                                // Only the short pin list changed; the dialog pagination cursor is still valid.
                                let generation = dialog_generation;
                                let revision = pin_revisions.entry(folder_id).or_default();
                                *revision += 1;
                                let revision = *revision;
                                let client = client.clone();
                                tasks.spawn(async move {
                                    TaskOutput::Pins {
                                        folder_id,
                                        generation,
                                        revision,
                                        result: pinned_order(&client, folder_id).await,
                                    }
                                });
                            }
                            _ => {}
                        }
                    }

                    Some(Ok(_)) => {}
                    Some(Err(error)) => {
                        warn!("Failed to process Telegram update: {error}");
                        send_error(
                            &events,
                            ErrorScope::General,
                            "Поток живых обновлений остановлен. Выполняется переподключение".into(),
                        );
                        break ConnectionControl::Reconnect(settings.clone());
                    }
                    None => {
                        if authorized && !signing_out {
                            break ConnectionControl::Reconnect(settings.clone());
                        }
                        live_updates = None;
                    }
                }
            }
        }
    };

    if let Some(task) = active_auth.take() {
        task.abort();
    }
    takeout.stop().await;
    status.stop(&client,authorized && !signing_out && matches!(&control, ConnectionControl::Shutdown)).await;
    calls.shutdown().await;
    let _ = stop_updates.send(());
    live_updates.take();
    if let Some(mut task) = update_task {
        if tokio::time::timeout(Duration::from_secs(5), &mut task).await.is_err() {
            task.abort();
            warn!("Timed out while saving the update state");
        }
    }
    tasks.abort_all();
    let cleanup = async { while tasks.join_next().await.is_some() {} };
    if tokio::time::timeout(Duration::from_secs(5), cleanup)
        .await
        .is_err()
    {
        warn!("Timed out while cancelling Telegram tasks");
    }
    pool_handle.quit();
    Ok(control)
}

fn start_live_updates(
    client: Client,
    updates: async_mpsc::Receiver<UpdatesLike>,
    sender: async_mpsc::Sender<std::result::Result<Update, InvocationError>>,
    active_channel: tokio::sync::watch::Receiver<Vec<i64>>,
    mut stop: tokio::sync::oneshot::Receiver<()>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut stream = match tokio::time::timeout(
            Duration::from_secs(15),
            client.stream_updates(updates, UpdatesConfiguration { catch_up: true, active_channel: Some(active_channel) }),
        ).await {
            Ok(Ok(stream)) => stream,
            error => {
                if let Ok(Err(error)) = error {
                    warn!("Failed to start live updates: {error}");
                } else {
                    warn!("Timed out while starting live updates");
                }
                return;
            }
        };
        loop {
            let update = tokio::select! {
                _ = &mut stop => break,
                update = stream.next() => update,
            };
            let failed = update.is_err();
            if sender.send(update).await.is_err() || failed {
                break;
            }
        }
        match tokio::time::timeout(Duration::from_secs(5), stream.sync_update_state()).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => warn!("Failed to synchronize update state: {error}"),
            Err(_) => warn!("Timed out while synchronizing updates"),
        }
    })
}

fn contains_login_token(updates: &UpdatesLike) -> bool {
    let UpdatesLike::Updates(updates) = updates else {
        return false;
    };
    let contains = |updates: &[tl::enums::Update]| {
        updates
            .iter()
            .any(|update| matches!(update, tl::enums::Update::LoginToken))
    };
    match updates {
        tl::enums::Updates::UpdateShort(update) => {
            matches!(update.update, tl::enums::Update::LoginToken)
        }
        tl::enums::Updates::Combined(update) => contains(&update.updates),
        tl::enums::Updates::Updates(update) => contains(&update.updates),
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_request_code(
    tasks: &mut JoinSet<TaskOutput>,
    client: Client,
    pool: SenderPoolHandle,
    session: Arc<SqliteSession>,
    auth: Arc<Mutex<AuthFlow>>,
    phone: String,
    generation: u64,
    active: Arc<AtomicU64>,
) -> AbortHandle {
    tasks.spawn(async move {
        let (api_id, api_hash) = {
            let flow = auth.lock().await;
            (flow.api_id, flow.api_hash.clone())
        };
        let result = auth::send_code(
            &client,
            &pool,
            &session,
            auth::SendCodeParams {
                phone,
                api_id,
                api_hash,
            },
        )
        .await;
        if active.load(Ordering::SeqCst) != generation {
            return TaskOutput::None;
        }
        match result {
            Ok(auth::SentCodeResult::Code(state)) => TaskOutput::CodeSent {
                result: auth::SentCodeResult::Code(state),
                generation,
            },
            Ok(auth::SentCodeResult::Success(authorization)) => TaskOutput::Authorized {
                authorization: *authorization,
                generation,
            },
            Ok(auth::SentCodeResult::PaymentRequired(payment)) => login_error(
                generation,
                format!(
                    "Требуется оплата: {}. Поддержка: {}",
                    payment.store_product, payment.support_email_address
                ),
            ),
            Err(error) => login_error(generation, rpc_error(&error)),
        }
    })
}

fn spawn_resend_code(
    tasks: &mut JoinSet<TaskOutput>,
    client: Client,
    auth: Arc<Mutex<AuthFlow>>,
    generation: u64,
    active: Arc<AtomicU64>,
) -> AbortHandle {
    tasks.spawn(async move {
        let state = auth.lock().await.login.clone();
        let Some(state) = state else {
            return login_error(generation, "Сначала запросите новый код".into());
        };
        let result = auth::resend_code(&client, &state, None).await;
        if active.load(Ordering::SeqCst) != generation {
            return TaskOutput::None;
        }
        match result {
            Ok(auth::SentCodeResult::Code(state)) => TaskOutput::CodeSent {
                result: auth::SentCodeResult::Code(state),
                generation,
            },
            Ok(auth::SentCodeResult::Success(authorization)) => TaskOutput::Authorized {
                authorization: *authorization,
                generation,
            },
            Ok(auth::SentCodeResult::PaymentRequired(payment)) => login_error(
                generation,
                format!(
                    "Требуется оплата: {}. Поддержка: {}",
                    payment.store_product, payment.support_email_address
                ),
            ),
            Err(error) => login_error(generation, rpc_error(&error)),
        }
    })
}

fn spawn_sign_in(
    tasks: &mut JoinSet<TaskOutput>,
    client: Client,
    auth: Arc<Mutex<AuthFlow>>,
    code: String,
    generation: u64,
    active: Arc<AtomicU64>,
) -> AbortHandle {
    tasks.spawn(async move {
        let token = auth.lock().await.login.take();
        let Some(token) = token else {
            return login_error(generation, "Сначала запросите новый код".into());
        };
        let verification = if token.is_email_code() {
            auth::SignInVerification::EmailCode(code.trim().to_owned())
        } else {
            auth::SignInVerification::PhoneCode(code.trim().to_owned())
        };
        let result = auth::sign_in(&client, &token, verification).await;
        if active.load(Ordering::SeqCst) != generation {
            return TaskOutput::None;
        }
        match result {
            Ok(authorization) => TaskOutput::Authorized {
                authorization,
                generation,
            },
            Err(error) if error.is("SESSION_PASSWORD_NEEDED") => {
                match auth::get_password_state(&client).await {
                    Ok(token) if active.load(Ordering::SeqCst) == generation => {
                        TaskOutput::PasswordRequired { token, generation }
                    }
                    Ok(_) => TaskOutput::None,
                    Err(error) => login_error(generation, rpc_error(&error)),
                }
            }
            Err(error) => {
                let expired = error.is("PHONE_CODE_EXPIRED") || is_unauthorized(&error);
                TaskOutput::LoginError {
                    generation,
                    reset: expired,
                    message: rpc_error(&error),
                    login: (!expired).then_some(token),
                    password: None,
                }
            }
        }
    })
}

fn spawn_sign_up(
    tasks: &mut JoinSet<TaskOutput>,
    client: Client,
    auth: Arc<Mutex<AuthFlow>>,
    first_name: String,
    last_name: String,
    generation: u64,
    active: Arc<AtomicU64>,
) -> AbortHandle {
    tasks.spawn(async move {
        let (state, terms) = {
            let flow = auth.lock().await;
            (flow.login.clone(), flow.signup_terms.clone())
        };
        let Some(state) = state else {
            return login_error(generation, "Сессия регистрации устарела".into());
        };
        let result = auth::sign_up(&client, &state, first_name, last_name, terms).await;
        if active.load(Ordering::SeqCst) != generation {
            return TaskOutput::None;
        }
        match result {
            Ok(authorization) => TaskOutput::Authorized {
                authorization,
                generation,
            },
            Err(error) => login_error(generation, rpc_error(&error)),
        }
    })
}

fn spawn_email_code(
    tasks: &mut JoinSet<TaskOutput>,
    client: Client,
    auth: Arc<Mutex<AuthFlow>>,
    email: String,
    generation: u64,
    active: Arc<AtomicU64>,
) -> AbortHandle {
    tasks.spawn(async move {
        let state = auth.lock().await.login.clone();
        let Some(state) = state else {
            return login_error(generation, "Сессия входа устарела".into());
        };
        let result = auth::send_verify_email_code(&client, &state, email).await;
        if active.load(Ordering::SeqCst) != generation {
            return TaskOutput::None;
        }
        match result {
            Ok(token) => TaskOutput::EmailCodeSent { token, generation },
            Err(error) => login_error(generation, rpc_error(&error)),
        }
    })
}

fn spawn_verify_email(
    tasks: &mut JoinSet<TaskOutput>,
    client: Client,
    auth: Arc<Mutex<AuthFlow>>,
    code: String,
    generation: u64,
    active: Arc<AtomicU64>,
) -> AbortHandle {
    tasks.spawn(async move {
        let state = auth.lock().await.login.clone();
        let Some(state) = state else {
            return login_error(generation, "Сессия входа устарела".into());
        };
        let verification = tl::enums::EmailVerification::Code(tl::types::EmailVerificationCode {
            code: code.trim().to_owned(),
        });
        let result = auth::verify_email(&client, &state, verification.clone()).await;
        if active.load(Ordering::SeqCst) != generation {
            return TaskOutput::None;
        }
        match result {
            Ok(auth::VerifyEmailResult::Login { sent_code, .. }) => match *sent_code {
                auth::SentCodeResult::Code(_) => {
                    match auth::sign_in(
                        &client,
                        &state,
                        auth::SignInVerification::Email(verification),
                    )
                    .await
                    {
                        Ok(authorization) => TaskOutput::Authorized {
                            authorization,
                            generation,
                        },
                        Err(error) => login_error(generation, rpc_error(&error)),
                    }
                }
                auth::SentCodeResult::Success(authorization) => TaskOutput::Authorized {
                    authorization: *authorization,
                    generation,
                },
                auth::SentCodeResult::PaymentRequired(_) => login_error(
                    generation,
                    "Telegram требует оплату для продолжения регистрации".into(),
                ),
            },
            Ok(auth::VerifyEmailResult::Verified { .. }) => login_error(
                generation,
                "Email подтверждён, но Telegram не вернул следующий этап входа".into(),
            ),
            Err(error) => login_error(generation, rpc_error(&error)),
        }
    })
}

fn spawn_check_password(
    tasks: &mut JoinSet<TaskOutput>,
    client: Client,
    auth: Arc<Mutex<AuthFlow>>,
    password: String,
    generation: u64,
    active: Arc<AtomicU64>,
) -> AbortHandle {
    tasks.spawn(async move {
        let state = auth.lock().await.password.take();
        let Some(state) = state else {
            return login_error(
                generation,
                "Сессия входа устарела. Запросите код снова.".into(),
            );
        };
        let result = client
            .check_password(state.password_token(), password)
            .await;
        if active.load(Ordering::SeqCst) != generation {
            return TaskOutput::None;
        }
        match result {
            Ok(user) => TaskOutput::Authenticated {
                account: account_from_user(&user),
                generation,
            },
            Err(SignInError::InvalidPassword(_)) => TaskOutput::LoginError {
                generation,
                message: "Неверный пароль двухфакторной аутентификации".into(),
                login: None,
                password: Some(state),
                reset: false,
            },
            Err(SignInError::Other(error)) => {
                if error.is("PASSWORD_EMPTY") || is_unauthorized(&error) {
                    return TaskOutput::LoginError {
                        generation,
                        message: rpc_error(&error),
                        login: None,
                        password: None,
                        reset: true,
                    };
                }
                match auth::get_password_state(&client).await {
                    Ok(token) if active.load(Ordering::SeqCst) == generation => {
                        TaskOutput::PasswordRequired { token, generation }
                    }
                    Ok(_) => TaskOutput::None,
                    Err(refresh) => login_error(generation, rpc_error(&refresh)),
                }
            }
            Err(_) => login_error(generation, "Не удалось проверить облачный пароль".into()),
        }
    })
}

fn spawn_request_recovery(
    tasks: &mut JoinSet<TaskOutput>,
    client: Client,
    generation: u64,
    active: Arc<AtomicU64>,
) -> AbortHandle {
    tasks.spawn(async move {
        let result = auth::request_password_recovery(&client).await;
        if active.load(Ordering::SeqCst) != generation {
            return TaskOutput::None;
        }
        match result {
            Ok(recovery) => TaskOutput::RecoverySent {
                pattern: recovery.email_pattern,
                generation,
            },
            Err(error) => login_error(generation, rpc_error(&error)),
        }
    })
}

fn spawn_recover_password(
    tasks: &mut JoinSet<TaskOutput>,
    client: Client,
    code: String,
    generation: u64,
    active: Arc<AtomicU64>,
) -> AbortHandle {
    tasks.spawn(async move {
        let result = auth::check_recovery_password(&client, code.trim().to_owned()).await;
        if active.load(Ordering::SeqCst) != generation {
            return TaskOutput::None;
        }
        match result {
            Ok(true) => match auth::recover_password(&client, code, None).await {
                Ok(authorization) => TaskOutput::Authorized {
                    authorization,
                    generation,
                },
                Err(error) => login_error(generation, rpc_error(&error)),
            },
            Ok(false) => login_error(generation, "Неверный код восстановления".into()),
            Err(error) => login_error(generation, rpc_error(&error)),
        }
    })
}

fn login_error(generation: u64, message: String) -> TaskOutput {
    TaskOutput::LoginError {
        generation,
        message,
        login: None,
        password: None,
        reset: false,
    }
}

fn is_unauthorized(error: &InvocationError) -> bool {
    error.is("AUTH_KEY_UNREGISTERED") || error.is("SESSION_REVOKED")
}

#[allow(clippy::too_many_arguments)]
fn spawn_qr_login(
    tasks: &mut JoinSet<TaskOutput>,
    client: Client,
    pool: SenderPoolHandle,
    session: Arc<SqliteSession>,
    auth: Arc<Mutex<AuthFlow>>,
    active_generation: Arc<AtomicU64>,
    generation: u64,
    notify: Arc<Notify>,
    events: EventSender,
    except_ids: Vec<i64>,
) -> AbortHandle {
    tasks.spawn(async move {
        let mut migration: Option<(i32, Vec<u8>)> = None;
        let mut migrated_dc = None;
        loop {
            if active_generation.load(Ordering::SeqCst) != generation {
                return TaskOutput::None;
            }
            let result = if let Some((dc_id, token)) = migration.as_ref() {
                if migrated_dc != Some(*dc_id) {
                    match session.home_dc_id() {
                        Ok(old_dc) => {
                            pool.disconnect_from_dc(old_dc);
                            pool.disconnect_from_dc(*dc_id);
                        }
                        Err(error) => return login_error(generation, error.to_string()),
                    }
                    if let Err(error) = session.set_home_dc_id(*dc_id).await {
                        return login_error(generation, error.to_string());
                    }
                    if active_generation.load(Ordering::SeqCst) != generation {
                        return TaskOutput::None;
                    }
                    migrated_dc = Some(*dc_id);
                }
                client
                    .invoke_in_dc(
                        *dc_id,
                        &tl::functions::auth::ImportLoginToken {
                            token: token.clone(),
                        },
                    )
                    .await
            } else {
                let flow = auth.lock().await;
                let request = tl::functions::auth::ExportLoginToken {
                    api_id: flow.api_id,
                    api_hash: flow.api_hash.clone(),
                    except_ids: except_ids.clone(),
                };
                drop(flow);
                client.invoke(&request).await
            };
            if active_generation.load(Ordering::SeqCst) != generation {
                return TaskOutput::None;
            }
            match result {
                Ok(tl::enums::auth::LoginToken::Token(token)) => {
                    let payload =
                        format!("tg://login?token={}", URL_SAFE_NO_PAD.encode(&token.token));
                    let _ = events.send(Event::QrCode {
                        payload,
                        generation,
                    });
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs() as i64;
                    let left = i64::from(token.expires) - now;
                    tokio::select! {
                        () = tokio::time::sleep(Duration::from_secs(left.max(1) as u64)) => {}
                        () = notify.notified() => {}
                    }
                }
                Ok(tl::enums::auth::LoginToken::MigrateTo(token)) => {
                    migration = Some((token.dc_id, token.token));
                }
                Ok(tl::enums::auth::LoginToken::Success(success)) => {
                    if let tl::enums::auth::Authorization::SignUpRequired(required) =
                        success.authorization
                    {
                        return TaskOutput::SignUpRequired {
                            terms: required.terms_of_service,
                            generation,
                        };
                    }
                    match complete_qr_login(&client, &session, success.authorization).await {
                        Ok(account) if active_generation.load(Ordering::SeqCst) == generation => {
                            return TaskOutput::Authenticated {
                                account,
                                generation,
                            };
                        }
                        Ok(_) => return TaskOutput::None,
                        Err(error) => {
                            return qr_login_error(client, active_generation, generation, error)
                                .await;
                        }
                    }
                }
                Err(InvocationError::Io(_) | InvocationError::Transport(_)) => {
                    tokio::select! {
                        () = tokio::time::sleep(Duration::from_secs(2)) => {}
                        () = notify.notified() => {}
                    }
                }
                Err(error) => {
                    return qr_login_error(client, active_generation, generation, error).await;
                }
            }
        }
    })
}

async fn complete_qr_login(
    client: &Client,
    session: &SqliteSession,
    authorization: tl::enums::auth::Authorization,
) -> std::result::Result<Account, InvocationError> {
    let tl::enums::auth::Authorization::Authorization(authorization) = authorization else {
        return Err(InvocationError::Dropped("QR login requires sign up"));
    };
    let user = grammers_client::peer::User::from_raw(client, authorization.user);
    if !user.is_self() {
        return Err(InvocationError::Dropped(
            "QR login returned another account",
        ));
    }
    let Some(reference) = user.to_ref().await.map_err(InvocationError::Session)? else {
        return Err(InvocationError::Dropped("QR login has no user reference"));
    };
    let update_state = client
        .invoke(&tl::functions::updates::GetState {})
        .await
        .ok();
    session
        .cache_peer(PeerInfo::User {
            id: user.id().bare_id().unwrap_or_default(),
            auth: Some(reference.auth),
            bot: Some(user.is_bot()),
            is_self: Some(true),
        })
        .await
        .map_err(|error| InvocationError::Session(Box::new(error)))?;
    if let Some(tl::enums::updates::State::State(state)) = update_state {
        session
            .set_update_state(UpdateState::All(UpdatesState {
                pts: state.pts,
                qts: state.qts,
                date: state.date,
                seq: state.seq,
                channels: Vec::new(),
            }))
            .await
            .map_err(|error| InvocationError::Session(Box::new(error)))?;
    }
    Ok(account_from_user(&user))
}

async fn qr_login_error(
    client: Client,
    active_generation: Arc<AtomicU64>,
    generation: u64,
    error: InvocationError,
) -> TaskOutput {
    if active_generation.load(Ordering::SeqCst) != generation {
        return TaskOutput::None;
    }
    if error.is("SESSION_PASSWORD_NEEDED") {
        match auth::get_password_state(&client).await {
            Ok(token) if active_generation.load(Ordering::SeqCst) == generation => {
                TaskOutput::PasswordRequired { token, generation }
            }
            Ok(_) => TaskOutput::None,
            Err(error) => login_error(
                generation,
                if matches!(error, InvocationError::Dropped(_)) {
                    "Telegram не вернул поддерживаемые параметры облачного пароля".into()
                } else {
                    rpc_error(&error)
                },
            ),
        }
    } else {
        TaskOutput::LoginError {
            generation,
            message: rpc_error(&error),
            login: None,
            password: None,
            reset: is_unauthorized(&error),
        }
    }
}

fn spawn_dialogs(
    tasks: &mut JoinSet<TaskOutput>,
    client: Client,
    session: Arc<SqliteSession>,
    generation: &mut u64,
) {
    *generation = generation.wrapping_add(1);
    let generation = *generation;
    spawn_dialog_page(tasks, client.clone(), session.clone(), None, generation);
    archive::spawn_archive(tasks, client.clone(), session.clone(), generation);
    spawn_dialog_filters(tasks, client, generation);
}
fn spawn_dialog_filters(tasks: &mut JoinSet<TaskOutput>, client: Client, generation: u64) {
    tasks.spawn(async move {
        let result = client
            .invoke(&tl::functions::messages::GetDialogFilters {})
            .await
            .map(|response| match response {
                tl::enums::messages::DialogFilters::Filters(filters) => filters,
            });
        TaskOutput::Filters { generation, result }
    });
}

fn changed_dialog_peer(update: &tl::enums::Update, account: i64) -> Option<i64> {
    use tl::enums::Update;
    let id = match update {
        Update::Channel(c) => c.channel_id,
        Update::ChannelParticipant(c) if c.user_id == account => c.channel_id,
        Update::User(u) => return Some(u.user_id),
        Update::UserName(u) => return Some(u.user_id),
        _ => return None,
    };
    PeerId::channel(id)?.bot_api_dialog_id()
}

#[test]
fn peer_refresh_uses_dialog_ids_and_ignores_transient_status_changes() {
    let update = tl::types::UpdateChannel { channel_id: 123 }.into();
    assert_eq!(changed_dialog_peer(&update, 1), Some(-1_000_000_000_123));
    let update = tl::types::UpdateUser { user_id: 123 }.into();
    assert_eq!(changed_dialog_peer(&update, 1), Some(123));
    let update = tl::types::UpdateUserStatus {
        user_id: 123,
        status: tl::enums::UserStatus::Empty,
    }.into();
    assert_eq!(changed_dialog_peer(&update, 1), None);
}

fn spawn_filter_dialogs(
    tasks: &mut JoinSet<TaskOutput>,
    client: Client,
    session: Arc<SqliteSession>,
    peers: Vec<tl::enums::InputDialogPeer>,
    generation: u64,
) {
    if peers.is_empty() {
        return;
    }
    tasks.spawn(async move {
        let result = async {
            let mut result = Vec::new();
            for chunk in peers.chunks(100) {
                let response: tl::types::messages::PeerDialogs = client
                    .invoke(&tl::functions::messages::GetPeerDialogs {
                        peers: chunk.to_vec(),
                    })
                    .await?
                    .into();
                let mut presence = HashMap::new();
                let peer_map = response
                    .users
                    .into_iter()
                    .map(|user| {
                        let peer = Peer::User(grammers_client::peer::User::from_raw(&client, user));
                        (peer.id(), peer)
                    })
                    .chain(response.chats.into_iter().map(|chat| {
                        let state = filters::DialogPresence::for_chat(&chat);
                        let peer = Peer::from_raw(&client, chat);
                        presence.insert(peer.id(), state);
                        (peer.id(), peer)
                    }))
                    .collect::<HashMap<_, _>>();
                for dialog in response.dialogs {
                    let tl::enums::Dialog::Dialog(raw) = dialog else {
                        continue;
                    };
                    let peer_id = PeerId::from(raw.peer.clone());
                    let Some(peer) = peer_map.get(&peer_id).cloned() else {
                        continue;
                    };
                    let Some(reference) = peer.to_ref().await.map_err(InvocationError::Session)?
                    else {
                        continue;
                    };
                    session
                        .cache_peer(PeerInfo::from(&peer))
                        .await
                        .map_err(|error| InvocationError::Session(Box::new(error)))?;
                    let id = peer_id.bot_api_dialog_id().unwrap_or_default();
                    let mut chat = chat_from_peer(&peer, &tl::enums::Dialog::Dialog(raw.clone()));
                    archive::raw_summary(&mut chat, &response.messages, peer_id, &peer_map);
                    let status = presence.get(&peer_id).copied().unwrap_or_default();
                    let filter = filter_from_peer(&peer, &tl::enums::Dialog::Dialog(raw), id);
                    result.push((LoadedDialog {
                        id,
                        reference,
                        chat,
                        filter,
                        peer: Some(peer),
                    }, status));
                }
            }
            Ok(result)
        }
        .await;
        TaskOutput::FilterDialogs { generation, result }
    });
}

fn spawn_dialog_page(
    tasks: &mut JoinSet<TaskOutput>,
    client: Client,
    session: Arc<SqliteSession>,
    cursor: Option<archive::DialogCursor>,
    generation: u64,
) {
    tasks.spawn(async move {
        let result = archive::load_page(
            &client,
            &session,
            filters::MAIN_FOLDER_ID,
            cursor.as_ref(),
        )
        .await;
        TaskOutput::Dialogs {
            cursor,
            result,
            generation,
        }
    });
}
async fn pinned_dialogs(
    client: &Client,
    folder_id: i32,
) -> std::result::Result<tl::types::messages::PeerDialogs, InvocationError> {
    client
        .invoke(&tl::functions::messages::GetPinnedDialogs { folder_id })
        .await
        .map(Into::into)
}

fn pinned_order_from_dialogs(dialogs: &[tl::enums::Dialog]) -> HashMap<i64, usize> {
    dialogs
        .iter()
        .enumerate()
        .filter_map(|(index, dialog)| {
            let tl::enums::Dialog::Dialog(dialog) = dialog else {
                return None;
            };
            PeerId::from(dialog.peer.clone())
                .bot_api_dialog_id()
                .map(|id| (id, index))
        })
        .collect()
}

async fn pinned_order(
    client: &Client,
    folder_id: i32,
) -> std::result::Result<HashMap<i64, usize>, InvocationError> {
    pinned_dialogs(client, folder_id)
        .await
        .map(|response| pinned_order_from_dialogs(&response.dialogs))
}

fn spawn_discovery(tasks: &mut JoinSet<TaskOutput>, client: Client, account:i64, generation:u64) {
    tasks.spawn(async move {
        let (top_peers, visible, hidden) = tokio::join!(
            search::load_top_peers(&client),
            crate::media::stories::load_sources(&client, false),
            crate::media::stories::load_sources(&client, true),
        );
        TaskOutput::DiscoveryLoaded {
            account, generation,
            stealth: visible.as_ref().or(hidden.as_ref()).ok().map(|(_,mode)| *mode),
            top_peers: top_peers.unwrap_or_else(|error| {
                warn!("Failed to load top peers: {error}");
                Vec::new()
            }),
            stories: [visible, hidden]
                .into_iter()
                .flat_map(|result| {
                    result.map(|(entries,_)| entries).unwrap_or_else(|error| {
                        warn!("Failed to load stories: {error}");
                        Vec::new()
                    })
                })
                .collect(),
        }
    });
}

async fn send_sticker_preview(client: &Client, cache: &startup_cache::Cache, item: stickers::Item, events: &EventSender) {
    let id = item.doc.id();
    let text_color = item.uses_text_color();
    let result = stickers::preview_cached(client, Some(cache), item, |preview| {
        events.send(Event::StickerThumbPreview(id, text_color, preview));
    })
    .await
    .map_err(|error| error.to_string());
    events.send(Event::StickerThumb(id, text_color, result));
}

async fn current_message_media(
    client: &Client,
    peer: Option<PeerRef>,
    message_id: i32,
    media_id: i64,
) -> Result<Media, String> {
    let peer = peer.ok_or_else(|| "Источник вложения недоступен".to_owned())?;
    let media=tokio::time::timeout(Duration::from_secs(8),async{
        if message_id<0 {
            scheduled::media(client,peer,message_id).await
        }else{
            message_actions::get_by_id(client,peer,message_id).await
                .map(|message|message.and_then(|m|m.media())).map_err(|error|rpc_error(&error))
        }
    }).await.map_err(|_| "Тайм-аут доступа к вложению".to_owned())??;
    media
        .map(|media| peer_info::web_thumbnail(&media).unwrap_or(media))
        .filter(|media| media_preview(media).is_some_and(|info| info.id == media_id))
        .ok_or_else(|| "Вложение больше недоступно".into())
}

#[allow(clippy::too_many_arguments)]
fn spawn_media(
    tasks: &mut JoinSet<TaskOutput>,
    client: Client,
    media: Option<Media>,
    peer: Option<PeerRef>,
    chat_id: i64,
    message_id: i32,
    media_id: i64,
    image_side: u32,
    account: Option<i64>,
    limit: Arc<Semaphore>,
    cache: startup_cache::Cache,
    events: EventSender,
) {
    tasks.spawn(async move {
        let result = async {
            let Ok(_permit) = limit.acquire().await else {
                return Err("Загрузчик медиа остановлен".to_owned());
            };
            let load_current = || current_message_media(&client, peer, message_id, media_id);
            let media = match media.filter(|item| media_preview(item).is_some_and(|info| info.id == media_id)) {
                Some(item) => item,
                None => load_current().await?,
            };
            let preview = media_preview(&media).ok_or_else(|| "Формат вложения не поддерживается".to_owned())?;
            let kind = preview.kind;
            let target = match kind {
                MediaKind::Sticker => 448,
                MediaKind::Gif => 640,
                MediaKind::Photo | MediaKind::Video => 860,
                MediaKind::Audio | MediaKind::Document => 320,
            };
            if let Media::Sticker(sticker) = &media {
                let emit_preview = |decoded| {
                    events.send(Event::MediaLoaded { chat_id, message_id, media_id, bytes: Vec::new(), decoded, preview: true });
                };
                let fallback = match stickers::load_visual(&client, Some(&cache), &sticker.document, target, emit_preview).await {
                    Some((bytes, decoded)) if !bytes.is_empty() => return Ok((bytes, decoded)),
                    result => result,
                };
                if let Ok(Media::Sticker(fresh)) = load_current().await
                    && fresh.document.raw.document != sticker.document.raw.document
                    && let Some(loaded) = stickers::load_visual(&client, Some(&cache), &fresh.document, target, emit_preview).await
                {
                    return Ok(loaded);
                }
                return fallback.ok_or_else(|| "Не удалось загрузить изображение стикера".into());
            }
            use crate::storage::cache::Part;
            let access = account.and_then(|id|cache.media.source(id,&preview));
            let animated_document = match &media {
                Media::Document(document) if kind == MediaKind::Gif => Some(document),
                _ => None,
            };
            if let Some(document) = animated_document {
                if let Some(disk)=&access
                    && let Some(bytes)=disk.read(Part::Animation).await
                    && let Some(mime)=document.mime_type().map(str::to_owned)
                    && let Ok(Some(item))=tokio::task::spawn_blocking(move|| {
                        let decoded=stickers::decode_original(&bytes,&mime,MediaKind::Gif,target,None,false)?;
                        Some((bytes,decoded))
                    }).await {
                    return Ok(item);
                }
                if let Some(original)=stickers::original(&client,document,target).await {
                    if let Some(disk)=&access{disk.queue(Part::Animation,&original.0);}
                    return Ok(original);
                }
            }
            let decode_kind = if preview.thumbnail_only || kind == MediaKind::Gif {
                MediaKind::Photo
            } else {
                kind
            };
            if let Some(disk)=&access
                && let Some(bytes)=disk.read(Part::Preview).await
                && let Ok(Some(item))=tokio::task::spawn_blocking(move||{
                    let decoded=crate::media::decode_with_image_side(&bytes,decode_kind,image_side)?;
                    Some((bytes,decoded))
                }).await {
                return Ok(item);
            }
            let download = async {
                match download_preview(&client, &media, target).await {
                    Err(error) if media::expired_file_reference(&error) => {
                        let fresh = load_current().await?;
                        download_preview(&client, &fresh, target).await.map_err(|error| rpc_error(&error))
                    }
                    result => result.map_err(|error| rpc_error(&error)),
                }
            };
            let bytes = tokio::time::timeout(Duration::from_secs(40), download)
                .await
                .map_err(|_| "Тайм-аут загрузки вложения".to_owned())??;
            let result=tokio::task::spawn_blocking(move || {
                crate::media::decode_with_image_side(&bytes, decode_kind, image_side)
                    .map(|decoded|(bytes,decoded))
            }).await.map_err(|_| "Не удалось декодировать вложение".to_owned())?
                .ok_or_else(|| "Формат или размер вложения не поддерживается".to_owned())?;
            if let Some(disk)=&access{disk.queue(Part::Preview,&result.0);}
            Ok(result)
        }
        .await;
        match result {
            Ok((bytes, decoded)) => {
                let _ = events.send(Event::MediaLoaded {
                    chat_id,
                    message_id,
                    media_id,
                    bytes,
                    decoded,
                    preview: false,
                });
            }
            Err(error) => {
                let _ = events.send(Event::MediaFailed {
                    chat_id,
                    message_id,
                    media_id,
                    error,
                });
            }
        }
        TaskOutput::None
    });
}

async fn download_preview(
    client: &Client,
    media: &Media,
    target: u32,
) -> std::result::Result<Vec<u8>, InvocationError> {
    match media {
        Media::Photo(photo) => {
            let ladder = media::ThumbnailLadder::from_photo(photo, target);
            if let Some(thumbnail) = ladder.preferred_image().or_else(|| ladder.inline.first()) {
                media::download_thumbnail(client, thumbnail, 4 * 1024 * 1024).await
            } else {
                download_with_limit(client, photo, 4 * 1024 * 1024).await
            }
        }
        Media::Document(document) => {
            let ladder = media::ThumbnailLadder::from_document(document, target);
            if let Some(thumbnail) = ladder
                .preferred_image()
                .or_else(|| ladder.preferred_video())
                .or_else(|| ladder.inline.first())
            {
                media::download_thumbnail(client, thumbnail, 4 * 1024 * 1024).await
            } else {
                Err(InvocationError::Dropped("no preview is available"))
            }
        }
        Media::Sticker(sticker) => {
            let document = &sticker.document;
            let ladder = media::ThumbnailLadder::from_document(document, target);
            if let Some(thumbnail) = ladder
                .preferred_image()
                .or_else(|| ladder.preferred_video())
                .or_else(|| ladder.inline.first())
            {
                media::download_thumbnail(client, thumbnail, 4 * 1024 * 1024).await
            } else if document
                .mime_type()
                .is_some_and(|mime| mime.eq_ignore_ascii_case("image/webp"))
            {
                download_with_limit(client, document, 4 * 1024 * 1024).await
            } else {
                Err(InvocationError::Dropped("no sticker preview is available"))
            }
        }
        Media::Geo(_) | Media::Venue(_) => {
            let point = crate::media::presentation::present(media)
                .and_then(|presentation| presentation.geo)
                .map(|geo| geo.point)
                .ok_or(InvocationError::Dropped("invalid geo preview"))?;
            media::download_geo_preview(client, &point, 4 * 1024 * 1024).await
        }
        _ => Err(InvocationError::Dropped("unsupported media preview")),
    }
}

async fn download_with_limit<D: Downloadable + Sync>(
    client: &Client,
    downloadable: &D,
    max_bytes: usize,
) -> std::result::Result<Vec<u8>, InvocationError> {
    let max_bytes = u64::try_from(max_bytes)
        .map_err(|_| InvocationError::Dropped("media size limit is out of range"))?;
    media::download_with_limit(client, downloadable, max_bytes).await
}

fn complete_history(
    media_items: &mut MediaCache,
    events: &EventSender,
    chat_id: i64,
    direction: HistoryDirection,
    request_id: u64,
    result: std::result::Result<LoadedHistory, InvocationError>,
) {
    match result {
        Ok(history) => {
            for message in &history.messages {
                media_items.track(chat_id, message.id);
            }
            for (message_id, media) in history.media {
                media_items.insert((chat_id, message_id), media);
            }
            let _ = events.send(Event::MessagesLoaded {
                chat_id,
                messages: history.messages,
                direction,
                has_more: history.has_more,
                request_id,
            });
        }
        Err(error) => send_error(
            events,
            ErrorScope::Messages {
                chat_id,
                direction,
                request_id,
            },
            rpc_error(&error),
        ),
    }
}

fn register_history_avatars(
    avatars: &mut avatars::AvatarRegistry,
    parent: Option<PeerRef>,
    history: &LoadedHistory,
) {
    for (author, message) in &history.authors {
        if let Some(parent) = parent {
            avatars.register_history(author, parent, *message);
        } else {
            avatars.register(author);
        }
    }
}

fn spawn_resolve_and_open(
    tasks: &mut JoinSet<TaskOutput>,
    client: Client,
    session: Arc<SqliteSession>,
    request: HistoryRequest,
    events: EventSender,
) {
    tasks.spawn(async move {
        let HistoryRequest {
            chat_id,
            peer_id,
            reference,
            request_id,
            probe,
        } = request;
        let reference = match reference {
            Some(reference) => Ok(Some(reference)),
            None => session.peer_ref(peer_id).await,
        };
        match reference {
            Ok(Some(peer)) => {
                let result = async {
                    if let Some(newest) = probe {
                        let mut head = client.iter_messages(peer).limit(1);
                        if head.next().await?.map_or(0, |message| message.id()) == newest {
                            return Ok(None);
                        }
                    }
                    let limit = FIRST_MESSAGE_PAGE_SIZE;
                    let mut history = client.iter_messages(peer).limit(limit);
                    load_history(&mut history, HistoryDirection::Initial, limit).await.map(Some)
                };
                let result = match tokio::time::timeout(Duration::from_secs(15), result).await {
                    Ok(Ok(None)) => {
                        events.send(Event::HistoryUnchanged { chat_id, request_id });
                        return TaskOutput::None;
                    }
                    Ok(Ok(Some(history))) => Ok(history),
                    Ok(Err(error)) => Err(error),
                    Err(_) => Err(InvocationError::Dropped("History request timed out")),
                };
                return TaskOutput::ResolvedMessages {
                    chat_id,
                    reference: peer,
                    request_id,
                    result,
                };
            }
            Ok(None) => send_error(
                &events,
                ErrorScope::Messages {
                    chat_id,
                    direction: HistoryDirection::Initial,
                    request_id,
                },
                "Откройте чат после следующей синхронизации списка".into(),
            ),
            Err(error) => send_error(
                &events,
                ErrorScope::Messages {
                    chat_id,
                    direction: HistoryDirection::Initial,
                    request_id,
                },
                error.to_string(),
            ),
        }
        TaskOutput::None
    });
}

fn spawn_messages(
    tasks: &mut JoinSet<TaskOutput>,
    client: Client,
    peer: PeerRef,
    chat_id: i64,
    before_id: Option<i32>,
    after_id: Option<i32>,
    request_id: u64,
) {
    tasks.spawn(async move {
        let limit = if before_id.is_none() && after_id.is_none() {
            FIRST_MESSAGE_PAGE_SIZE
        } else {
            MESSAGE_PAGE_SIZE
        };
        let mut history = client.iter_messages(peer).limit(limit);
        let direction = if let Some(after_id) = after_id {
            // MessageIter uses offset_id as the exclusive min_id in reverse.
            history = history.offset_id(after_id).reverse(true);
            HistoryDirection::Newer
        } else if let Some(before_id) = before_id {
            history = history.offset_id(before_id);
            HistoryDirection::Older
        } else {
            HistoryDirection::Initial
        };
        TaskOutput::Messages {
            chat_id,
            direction,
            request_id,
            result: load_history(&mut history, direction, limit).await,
        }
    });
}

async fn load_history(
    history: &mut MessageIter,
    direction: HistoryDirection,
    limit: usize,
) -> std::result::Result<LoadedHistory, InvocationError> {
    let mut messages = Vec::with_capacity(limit);
    let mut media_items = Vec::new();
    let mut authors = HashMap::new();
    while let Some(message) = history.next().await? {
        if let Some(author) = message.sender() {
            authors.entry(author.id()).or_insert_with(|| (author.clone(), message.id()));
        }
        let converted = convert_message(&message);
        if converted.media.is_some()
            && let Some(media_item) = message.media()
        {
            media_items.push((converted.id, media_item));
        }
        messages.push(converted);
    }
    let has_more = messages.len() == limit;
    if direction != HistoryDirection::Newer {
        messages.reverse();
    }
    Ok(LoadedHistory {
        messages,
        has_more,
        media: media_items,
        authors: authors.into_values().collect(),
    })
}

async fn load_search_context(
    client: &Client,
    peer: PeerRef,
    message_id: i32,
) -> Result<(LoadedHistory, bool), InvocationError> {
    let mut older = client
        .iter_messages(peer)
        .offset_id(message_id.saturating_add(1))
        .limit(MESSAGE_PAGE_SIZE);
    let mut newer = client
        .iter_messages(peer)
        .offset_id(message_id)
        .reverse(true)
        .limit(MESSAGE_PAGE_SIZE);
    let (mut older, newer) = tokio::try_join!(
        load_history(&mut older, HistoryDirection::Older, MESSAGE_PAGE_SIZE),
        load_history(&mut newer, HistoryDirection::Newer, MESSAGE_PAGE_SIZE),
    )?;
    if !older
        .messages
        .iter()
        .any(|message| message.id == message_id)
        && !newer
            .messages
            .iter()
            .any(|message| message.id == message_id)
    {
        return Err(InvocationError::Dropped("Search message is unavailable"));
    }
    older.messages.extend(newer.messages);
    older.messages.sort_unstable_by_key(|message| message.id);
    older.messages.dedup_by_key(|message| message.id);
    older.media.extend(newer.media);
    older.authors.extend(newer.authors);
    Ok((older, newer.has_more))
}

#[allow(clippy::too_many_arguments)]
fn spawn_send(
    tasks: &mut JoinSet<TaskOutput>,
    client: Client,
    peer: PeerRef,
    chat_id: i64,
    text: String,
    formatted: crate::text::entities::TextWithEntities,
    reply_to: Option<i32>,
    schedule_date: Option<std::time::SystemTime>,
    silent: bool,
    events: EventSender,
) {
    tasks.spawn(async move {
        let mut input = InputMessage::new().text(formatted.text.clone());
        if let Some(entities) = entities::to_tl(&formatted) {
            input = input.fmt_entities(entities);
        }
        let input = input
            .reply_to(reply_to)
            .schedule_date(schedule_date)
            .silent(silent);
        match client.send_message(peer, input).await {
            Ok(message) if message.id() == 0 => {
                let _ = events.send(Event::SendFailed {
                    chat_id,
                    draft: text,
                    error: "Telegram не подтвердил идентификатор сообщения. Проверьте историю перед повторной отправкой.".into(),
                });
            }
            Ok(message) => {
                let mut converted = convert_message(&message);
                converted.outgoing = true;
                let _ = events.send(Event::MessageSent { chat_id, message: converted, raw: message.raw });
            }
            Err(error) => {
                let _ = events.send(Event::SendFailed {
                    chat_id,
                    draft: text,
                    error: rpc_error(&error),
                });
            }
        }
        TaskOutput::None
    });
}

fn sent_forum_media(
    events: &EventSender, chat_id: i64, draft: String, result: Result<Option<TelegramMessage>, String>, scheduled: bool,
) -> TaskOutput {
    let result = match result {
        Ok(Some(message)) => Ok(message),
        Ok(None) => {
            events.send(Event::DirectTextAccepted { chat: chat_id, scheduled });
            return TaskOutput::None;
        }
        Err(error) => Err(error),
    };
    TaskOutput::AttachmentSent { chat_id, draft, result: Box::new(result) }
}

enum ActionKind {
    Edit {
        preview: Option<web_page::Selection>,
        text: String,
        entities: Option<Vec<tl::enums::MessageEntity>>,
    },
    SetPinned(bool),
    VotePoll(Vec<Vec<u8>>),
    AddPollAnswer(String),
    Reaction {
        chosen: Vec<crate::reactions::model::ReactionId>,
        previous: crate::reactions::model::MessageReactions,
    },
    Refresh,
}

fn spawn_message_action(
    tasks: &mut JoinSet<TaskOutput>,
    client: Client,
    peer: PeerRef,
    chat_id: i64,
    message_id: i32,
    action: ActionKind,
    events: EventSender,
) {
    tasks.spawn(async move {
        let failed = |error: String| {
            events.send(Event::MessageActionFailed {
                chat_id,
                message_id,
                error,
            });
        };
        match action {
            ActionKind::Edit { text, entities, preview } => {
                match message_actions::edit(&client, peer, message_id, text, entities, preview).await {
                    Ok(Some(message)) => {
                        let _ = events.send(Event::MessageEdited {
                            chat_id,
                            message: convert_message(&message),
                        });
                    }
                    Ok(None) => failed("Сообщение больше недоступно".into()),
                    Err(error) => failed(rpc_error(&error)),
                }
            }
            ActionKind::SetPinned(pinned) => {
                match message_actions::set_pinned(&client, peer, message_id, pinned).await {
                    Ok(()) => match message_actions::get_by_id(&client, peer, message_id).await {
                        Ok(Some(message)) => {
                            let _ = events.send(Event::MessageEdited {
                                chat_id,
                                message: convert_message(&message),
                            });
                        }
                        Ok(None) => failed("Сообщение больше недоступно".into()),
                        Err(error) => failed(rpc_error(&error)),
                    },
                    Err(error) => failed(rpc_error(&error)),
                }
            }
            action @ (ActionKind::VotePoll(_) | ActionKind::AddPollAnswer(_)) => {
                let result = async {
                    match action {
                        ActionKind::VotePoll(options) => {
                            client.invoke(&tl::functions::messages::SendVote { peer: peer.into(), msg_id: message_id, options }).await?;
                        }
                        ActionKind::AddPollAnswer(text) => {
                            let answer = tl::types::InputPollAnswer {
                                text: tl::types::TextWithEntities { text, entities: vec![] }.into(),
                                media: None,
                            };
                            client.invoke(&tl::functions::messages::AddPollAnswer { peer: peer.into(), msg_id: message_id, answer: answer.into() }).await?;
                        }
                        _ => unreachable!(),
                    }
                    message_actions::get_by_id(&client, peer, message_id).await
                }.await;
                match result {
                    Ok(Some(message)) => { events.send(Event::MessageEdited { chat_id, message: convert_message(&message) }); }
                    Ok(None) => failed("Опрос больше недоступен".into()),
                    Err(error) => failed(rpc_error(&error)),
                };
            }
            ActionKind::Reaction { chosen, previous } => {
                match reactions::send_reaction(&client, peer, message_id, &chosen, false, true).await {
                    Ok(result) => {
                        let update = reactions::ReactionBatch::from_rpc(result)
                            .into_iter().flat_map(|batch| batch.updates)
                            .find(|update| update.msg_id == message_id && peer_id(&update.peer) == chat_id)
                            .and_then(|update| {
                                let tl::enums::MessageReactions::Reactions(data) = update.reactions;
                                (!data.min).then(|| reactions::update_from_tl(&data))
                            });
                        if let Some(update) = update {
                            events.send(Event::ReactionConfirmed { chat_id, message_id, update });
                        } else {
                            match message_actions::get_by_id(&client, peer, message_id).await {
                                Ok(Some(message)) => {
                                    let _ = events.send(Event::MessageEdited {
                                        chat_id,
                                        message: convert_message(&message),
                                    });
                                }
                                Ok(None) => failed("Сообщение больше недоступно".into()),
                                Err(error) => failed(rpc_error(&error)),
                            }
                        }
                    }
                    Err(error) => {
                        let mut reverted = false;
                        if let Ok(Some(message)) =
                            message_actions::get_by_id(&client, peer, message_id).await
                        {
                            reverted = true;
                            let _ = events.send(Event::MessageEdited {
                                chat_id,
                                message: convert_message(&message),
                            });
                        }
                        if !reverted {
                            let _ = events.send(Event::ReactionRollback {
                                chat_id,
                                message_id,
                                reactions: previous,
                            });
                        }
                        failed(rpc_error(&error));
                    }
                }
            }
            ActionKind::Refresh => {
                match message_actions::get_by_id(&client, peer, message_id).await {
                    Ok(Some(message)) => {
                        let _ = events.send(Event::MessageEdited {
                            chat_id,
                            message: convert_message(&message),
                        });
                    }
                    Ok(None) => failed("Сообщение больше недоступно".into()),
                    Err(error) => failed(rpc_error(&error)),
                }
            }
        }
        TaskOutput::None
    });
}

fn spawn_profile(
    tasks: &mut JoinSet<TaskOutput>,
    client: Client,
    account_id: i64,
    generation: u64,
    active_generation: Arc<AtomicU64>,
) {
    tasks.spawn(async move {
        let result = profile::load(&client, account_id).await;
        if active_generation.load(Ordering::SeqCst) != generation {
            return TaskOutput::None;
        }
        TaskOutput::Profile {
            result,
            account_id,
            generation,
        }
    });
}

async fn read_until(
    client: &Client,
    peer: grammers_session::types::PeerRef,
    message: i32,
    contents: bool,
) -> Result<(), grammers_mtsender::InvocationError> {
    if peer.id.kind() == grammers_session::types::PeerKind::Channel {
        client.invoke(&tl::functions::channels::ReadHistory { channel: peer.into(), max_id: message }).await?;
        if contents {
            client.invoke(&tl::functions::channels::ReadMessageContents { channel: peer.into(), id: vec![message] }).await?;
        }
    } else {
        client.invoke(&tl::functions::messages::ReadHistory { peer: peer.into(), max_id: message }).await?;
        if contents {
            client.invoke(&tl::functions::messages::ReadMessageContents { id: vec![message] }).await?;
        }
    }
    Ok(())
}

fn spawn_mark_read(
    tasks: &mut JoinSet<TaskOutput>,
    client: Client,
    session: Arc<SqliteSession>,
    cached: Option<PeerRef>,
    chat_id: i64,
    snapshot: ReadSnapshot,
    events: EventSender,
) {
    tasks.spawn(async move {
        let Ok(peer) = story_peer(&session, cached, chat_id).await else {
            return TaskOutput::None;
        };
        match client.mark_as_read(peer).await {
            Ok(()) => {
                let _ = events.send(Event::ChatRead { chat_id, snapshot });
            }
            Err(error) => warn!("Failed to mark chat {chat_id} as read: {error}"),
        }
        TaskOutput::None
    });
}

fn spawn_sign_out(tasks: &mut JoinSet<TaskOutput>, client: Client, events: EventSender) {
    tasks.spawn(async move {
        match client.sign_out().await {
            Ok(_) => return TaskOutput::SignedOut,
            Err(error) => send_error(&events, ErrorScope::General, rpc_error(&error)),
        }
        TaskOutput::SignOutFailed
    });
}

fn account_from_user(user: &grammers_client::peer::User) -> Account {
    Account {
        id: user.id().bot_api_dialog_id().unwrap_or_default(),
        name: user.full_name(),
        username: user.username().map(|username| format!("@{username}")),
        premium: matches!(&user.raw, tl::enums::User::User(user) if user.premium),
    }
}

fn filter_from_peer(peer: &Peer, raw: &tl::enums::Dialog, chat_id: i64) -> filters::FilterDialog {
    let no_forwards = peer_forbids_forward(peer);
    let private_attachments=match peer{
        Peer::User(user)=>match &user.raw{
            tl::enums::User::User(u)=>attachments::Restrictions{
                polls:u.support||u.deleted,
                inline:u.send_paid_messages_stars.unwrap_or_default()>0 || u.deleted,
                ..Default::default()
            },
            _=>Default::default(),
        },
        _=>Default::default(),
    };
    let can_post_messages = matches!(peer, Peer::Channel(c) if c.raw.creator
        || matches!(&c.raw.admin_rights, Some(tl::enums::ChatAdminRights::Rights(r)) if r.post_messages));
    let class = match peer {
        Peer::User(user) => match &user.raw {
            tl::enums::User::User(user) if user.bot => filters::PeerClass::Bot,
            tl::enums::User::User(user) if user.contact => filters::PeerClass::Contact,
            _ => filters::PeerClass::NonContact,
        },
        Peer::Group(_) => filters::PeerClass::Group,
        Peer::Channel(_) => filters::PeerClass::Broadcast,
        Peer::Community(_) => filters::PeerClass::Community,
    };
    let tl::enums::Dialog::Dialog(raw) = raw else {
        return filters::FilterDialog {
            timer_access: Default::default(),
            history_ttl: 0,
            chat_id,
            class,
            folder_id: None,
            muted: false,
            silent_posts: None,
            mute_until: None,
            tone: None,
            admin_access: channel_tools::admin_access(peer),
            channel_menu: channel_tools::menu_rights(peer),
            private_attachments,
            can_post_messages,
            notification_exception:settings_notifications::exceptions::eligible(peer),
            notification_reply:Default::default(),
            no_forwards,
            channel_pts: None,
            read_inbox_max_id: 0,
            unread_count: 0,
            forum_badge: None,
            unread_mark: false,
            unread_mentions_count: 0,
            fake_unread_while_opened: false,
        };
    };
    let now = chrono::Utc::now().timestamp() as i32;
    let tl::enums::PeerNotifySettings::Settings(settings) = &raw.notify_settings;
    filters::FilterDialog {
        timer_access: filters::TimerAccess::from_peer(peer),
        history_ttl: raw.ttl_period.unwrap_or_default(),
        chat_id,
        class,
        folder_id: Some(raw.folder_id.unwrap_or(0)),
        muted: settings.mute_until.is_some_and(|until| until > now),
        silent_posts: settings.silent,
        mute_until: settings.mute_until,
        tone: settings.other_sound.as_ref().map(|sound| channel_tools::Tone::from_raw(Some(sound))),
        admin_access: channel_tools::admin_access(peer),
        channel_menu: channel_tools::menu_rights(peer),
        private_attachments,
        can_post_messages,
        notification_exception:settings_notifications::exceptions::eligible(peer),
        notification_reply:settings_notifications::reply::Access::for_peer(peer),
        no_forwards,
        channel_pts: raw.pts,
        read_inbox_max_id: raw.read_inbox_max_id,
        unread_count: raw.unread_count,
        forum_badge: None,
        unread_mark: raw.unread_mark,
        unread_mentions_count: raw.unread_mentions_count,
        fake_unread_while_opened: false,
    }
}

/// Peer-level flags that come straight from the TL peer object, so both the
/// dialog list and live-message updates can fill them.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PeerFlags {
    bot_has_main_app: bool,
    pub(crate) marks: crate::model::PeerMarks,
    pub(crate) verified: bool,
    pub(crate) scam: bool,
    pub(crate) fake: bool,
    pub(crate) presence: Option<profile::Presence>,
    members_count: Option<i32>,
    broadcast: bool,
    forum: bool,
    community: bool,
    pub(crate) direct_messages: bool,
    auto_translation: bool,
}

impl From<&crate::model::Chat> for PeerFlags {
    fn from(chat: &crate::model::Chat) -> Self {
        Self {
            bot_has_main_app: chat.bot_has_main_app,
            marks: chat.marks,
            verified: chat.verified,
            scam: chat.scam,
            fake: chat.fake,
            presence: chat.presence,
            members_count: chat.members_count,
            broadcast: chat.broadcast,
            forum: chat.forum,
            community: chat.community,
            direct_messages: chat.direct_messages,
            auto_translation: chat.auto_translation,
        }
    }
}

fn peer_forbids_forward(peer: &Peer) -> bool {
    match peer {
        Peer::Channel(c) => c.raw.noforwards,
        Peer::Group(g) => match &g.raw {
            tl::enums::Chat::Chat(c) => c.noforwards,
            tl::enums::Chat::Channel(c) => c.noforwards,
            _ => false,
        },
        Peer::Community(_) | Peer::User(_) => false,
    }
}

impl From<&tl::types::User> for PeerFlags {
    fn from(raw: &tl::types::User) -> Self {
        Self {
            bot_has_main_app: raw.bot_has_main_app,
            forum: raw.bot && raw.bot_forum_view,
            verified: raw.verified,
            scam: raw.scam,
            fake: raw.fake,
            marks: crate::model::PeerMarks {
                inaccessible: raw.deleted,
                paid_messages: raw.send_paid_messages_stars.is_some_and(|price|price>0),
                linked_community: community_dialog_id(raw.linked_community_id),
                support: raw.support,
                ..peer_marks(raw.premium, raw.bot_verification_icon, raw.emoji_status.as_ref())
            },
            members_count: raw.bot_active_users,
            presence: raw.status.as_ref().filter(|_| !raw.bot && !raw.deleted)
                .map(profile::presence_from_raw),
            ..Self::default()
        }
    }
}

fn peer_marks(premium: bool, bot_icon: Option<i64>, status: Option<&tl::enums::EmojiStatus>) -> crate::model::PeerMarks {
    crate::model::PeerMarks {
        premium,
        bot_icon: bot_icon.filter(|id| *id != 0),
        status: status.and_then(emoji_status::current).map(|(choice, until)| (choice.document, until)),
        ..Default::default()
    }
}

fn community_dialog_id(id: Option<i64>) -> Option<i64> {
    id.filter(|id| *id > 0).and_then(PeerId::channel).and_then(PeerId::bot_api_dialog_id)
}

fn channel_marks(raw: &tl::types::Channel) -> crate::model::PeerMarks {
    crate::model::PeerMarks {
        group_level: if raw.megagroup { raw.level.unwrap_or_default().max(0) } else { 0 },
        linked_community: community_dialog_id(raw.linked_community_id),
        call_not_empty: raw.call_not_empty,
        subscribed: raw.subscription_until_date.is_some_and(|date| date > 0),
        ..peer_marks(false, raw.bot_verification_icon, raw.emoji_status.as_ref())
    }
}

pub(crate) fn peer_flags(peer: &Peer) -> PeerFlags {
    match peer {
        Peer::User(user) => match &user.raw {
            tl::enums::User::User(raw) => PeerFlags::from(raw),
            tl::enums::User::Empty(_) => PeerFlags::default(),
        },
        Peer::Channel(channel) => PeerFlags {
            marks: channel_marks(&channel.raw),
            verified: channel.raw.verified,
            scam: channel.raw.scam,
            fake: channel.raw.fake,
            members_count: channel.raw.participants_count,
            broadcast: channel.raw.broadcast,
            forum: channel.raw.forum,
            direct_messages: channel.raw.monoforum,
            auto_translation: channel.raw.autotranslation,
            ..PeerFlags::default()
        },
        Peer::Group(group) => match &group.raw {
            tl::enums::Chat::Channel(raw) => PeerFlags {
                marks: channel_marks(raw),
                verified: raw.verified,
                scam: raw.scam,
                fake: raw.fake,
                members_count: raw.participants_count,
                forum: raw.forum,
                direct_messages: raw.monoforum,
                auto_translation: raw.autotranslation,
                ..PeerFlags::default()
            },
            tl::enums::Chat::Chat(raw) => PeerFlags {
                marks: crate::model::PeerMarks {
                    call_not_empty: raw.call_not_empty && !raw.left && !raw.deactivated,
                    ..Default::default()
                },
                members_count: Some(raw.participants_count),
                ..PeerFlags::default()
            },
            _ => PeerFlags::default(),
        },
        Peer::Community(_) => PeerFlags {
            community: true,
            ..PeerFlags::default()
        },
    }
}

fn migrated_basic_group(peer: &Peer) -> bool {
    matches!(peer, Peer::Group(group) if matches!(&group.raw,
        tl::enums::Chat::Chat(raw) if raw.migrated_to.is_some()))
}

fn chat_from_peer(peer: &Peer, raw: &grammers_tl_types::enums::Dialog) -> Chat {
    let (title, kind) = match peer {
        Peer::User(user) if user.is_self() => ("Избранное".to_owned(), ChatKind::Saved),
        Peer::User(user) if user.deleted() => ("Удалённый аккаунт".to_owned(), ChatKind::Private),
        Peer::User(user) => (user.full_name(), ChatKind::Private),
        Peer::Group(_) => (
            peer.name().unwrap_or("Без названия").to_owned(),
            ChatKind::Group,
        ),
        Peer::Channel(_) => (
            peer.name().unwrap_or("Без названия").to_owned(),
            ChatKind::Channel,
        ),
        Peer::Community(_) => (
            peer.name().unwrap_or("Без названия").to_owned(),
            ChatKind::Group,
        ),
    };
    let (unread, pinned, read_outbox_max_id) = match raw {
        grammers_tl_types::enums::Dialog::Dialog(dialog) => (
            dialog.unread_count,
            dialog.pinned,
            dialog.read_outbox_max_id,
        ),
        _ => (0, false, 0),
    };
    let bot = matches!(
        peer,
        Peer::User(user)
            if matches!(&user.raw, tl::enums::User::User(raw) if raw.bot)
    );
    let flags = peer_flags(peer);
    Chat {
        name_color: name_color::peer_name_color(peer),
        id: peer.id().bot_api_dialog_id().unwrap_or_default(),
        title,
        username: peer.username().map(str::to_owned),
        kind,
        bot,
        preview: String::new(),
        preview_sender: None,
        preview_sender_id: None,
        preview_style: Default::default(),
        top_message: match raw {
            tl::enums::Dialog::Dialog(d) => d.top_message,
            _ => 0,
        },
        preview_thumbnail: None,
        timestamp: 0,
        unread,
        outgoing: false,
        pinned,
        pin_order: None,
        read_outbox_max_id,
        bot_has_main_app: flags.bot_has_main_app,
        marks: flags.marks,
        verified: flags.verified,
        scam: flags.scam,
        fake: flags.fake,
        presence: flags.presence,
        members_count: flags.members_count,
        broadcast: flags.broadcast,
        forum: flags.forum,
        community: flags.community,
        direct_messages: flags.direct_messages,
        auto_translation: flags.auto_translation,
    }
}

pub(crate) fn discovery_chat(peer: &Peer, title: String) -> Chat {
    let kind = match peer {
        Peer::User(user) if user.is_self() => ChatKind::Saved,
        Peer::User(_) => ChatKind::Private,
        Peer::Group(_) | Peer::Community(_) => ChatKind::Group,
        Peer::Channel(_) => ChatKind::Channel,
    };
    let flags = peer_flags(peer);
    Chat {
        id: peer.id().bot_api_dialog_id().unwrap_or_default(),
        name_color: name_color::peer_name_color(peer),
        title,
        username: peer.username().map(str::to_owned),
        kind,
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
        bot: matches!(peer, Peer::User(user) if matches!(&user.raw, tl::enums::User::User(raw) if raw.bot)),
        pin_order: None,
        read_outbox_max_id: 0,
        bot_has_main_app: flags.bot_has_main_app,
        marks: flags.marks,
        verified: flags.verified,
        scam: flags.scam,
        fake: flags.fake,
        presence: flags.presence,
        members_count: flags.members_count,
        broadcast: flags.broadcast,
        forum: flags.forum,
        community: flags.community,
        direct_messages: flags.direct_messages,
        auto_translation: flags.auto_translation,
    }
}

fn chat_and_message(message: &TelegramMessage, known_peer: Option<&Peer>) -> Option<(Chat, Message)> {
    let peer = message.peer().or(known_peer)?;
    let (title, kind) = match peer {
        Peer::User(user) if user.is_self() => ("Избранное".to_owned(), ChatKind::Saved),
        Peer::User(user) if user.deleted() => ("Удалённый аккаунт".to_owned(), ChatKind::Private),
        Peer::User(user) => (user.full_name(), ChatKind::Private),
        Peer::Group(_) | Peer::Community(_) => (
            peer.name().unwrap_or("Без названия").to_owned(),
            ChatKind::Group,
        ),
        Peer::Channel(_) => (
            peer.name().unwrap_or("Без названия").to_owned(),
            ChatKind::Channel,
        ),
    };
    let flags = peer_flags(peer);
    let mut chat = Chat {
        name_color: name_color::peer_name_color(peer),
        id: message.peer_id().bot_api_dialog_id().unwrap_or_default(),
        title,
        username: peer.username().map(str::to_owned),
        kind,
        preview: String::new(),
        preview_sender: None,
        preview_sender_id: None,
        preview_style: Default::default(),
        top_message: message.id(),
        preview_thumbnail: None,
        timestamp: message.date().as_second(),
        bot: matches!(peer, Peer::User(user) if matches!(&user.raw, tl::enums::User::User(raw) if raw.bot)),
        unread: i32::from(!message_outgoing(message)),
        outgoing: message_outgoing(message),
        pinned: false,
        pin_order: None,
        read_outbox_max_id: 0,
        bot_has_main_app: flags.bot_has_main_app,
        marks: flags.marks,
        verified: flags.verified,
        scam: flags.scam,
        fake: flags.fake,
        presence: flags.presence,
        members_count: flags.members_count,
        broadcast: flags.broadcast,
        forum: flags.forum,
        community: flags.community,
        direct_messages: flags.direct_messages,
        auto_translation: flags.auto_translation,
    };
    set_dialog_preview(&mut chat, &message.raw, |id| {
        message
            .sender()
            .filter(|p| p.id() == id)
            .or_else(|| (peer.id() == id).then_some(peer))
    });
    let mut converted = convert_message(message);
    converted.no_forwards |= peer_forbids_forward(peer);
    Some((chat, converted))
}

fn message_outgoing(message: &TelegramMessage) -> bool {
    message.outgoing()
        || matches!(
            message.sender(),
            Some(Peer::User(user))
                if matches!(&user.raw, tl::enums::User::User(raw) if raw.is_self)
        )
}

fn convert_message(message: &TelegramMessage) -> Message {
    let media = message.media();
    let mut item = convert_raw_message(
        &message.raw,
        media.as_ref(),
        message.sender().or_else(|| match &message.raw {
            tl::enums::Message::Service(s) if s.from_id.is_none()
                && matches!(s.action, tl::enums::MessageAction::GiveawayLaunch(_)) => message.peer(),
            _ => None,
        }),
        message.sender_id().and_then(|id| id.bot_api_dialog_id()),
        message_outgoing(message),
        message.peer().is_some_and(peer_forbids_forward),
    );
    if let Some(Peer::Channel(channel)) = message.peer() {
        name_color::apply_post_style(&mut item, &message.raw, &channel.raw);
    }
    item
}

fn convert_raw_message(
    message: &tl::enums::Message,
    media: Option<&Media>,
    sender_peer: Option<&Peer>,
    sender_id: Option<i64>,
    outgoing: bool,
    protected: bool,
) -> Message {
    let (id, timestamp, raw, service) = match message {
        tl::enums::Message::Message(raw) => (raw.id, raw.date, Some(raw), None),
        tl::enums::Message::Service(raw) => (raw.id, raw.date, None, Some(raw)),
        tl::enums::Message::Empty(raw) => (raw.id, 0, None, None),
    };
    let call=service.and_then(|m|call_log::Call::from_action(&m.action));
    let mut preview = media.and_then(media_preview);
    if let Some(preview) = &mut preview {
        preview.media_unread = raw.is_some_and(|message| message.media_unread);
    }
    let poll = raw.and_then(|raw| match raw.media.as_ref()? {
        tl::enums::MessageMedia::Poll(media) => Some(channel_settings::received_poll(media, &raw.message)),
        _ => None,
    });
    let checklist = raw.and_then(|raw| match raw.media.as_ref()? {
        tl::enums::MessageMedia::ToDo(media) => Some(channel_settings::received_checklist(media)),
        _ => None,
    });
    let giveaway = raw.and_then(|m| giveaway::Giveaway::parse(m.media.as_ref()?));
    let invoice = raw.and_then(store_settings::bot_payments::Invoice::parse);
    let mut page = raw.and_then(|m| m.rich_message.as_ref()).map(rich_message::parse);
    let keyboard = raw.and_then(|m| {
        let original = bots::Keyboard::from_message(m, sender_id);
        if let Some(p) = &mut page && !p.buttons.is_empty() {
            let mut rows = std::mem::take(&mut p.buttons);
            if let Some(bots::Keyboard { markup: tl::enums::ReplyMarkup::ReplyInlineMarkup(k), .. }) = &original {
                rows.extend(k.rows.iter().cloned());
            }
            Some(bots::Keyboard {
                bot: m.via_bot_id.or(sender_id).unwrap_or_default(),
                markup: tl::types::ReplyInlineMarkup { rows, force_reply: false }.into(),
            })
        } else { original }
    });
    let rich_tables = page.as_mut().filter(|p| !p.tables.is_empty() && !p.body.text.is_empty()
        && invoice.is_none() && poll.is_none() && checklist.is_none() && giveaway.is_none())
        .map(|p| std::mem::take(&mut p.tables).into());
    let rich = invoice.as_ref().map(|i| i.caption()).or_else(|| page.map(|p| p.body))
        .filter(|body| !body.text.is_empty());
    let body = rich.as_ref().map(|r|r.text.as_str()).unwrap_or_else(||raw.map_or("", |raw| raw.message.as_str()));
    let text = if let Some(giveaway) = &giveaway {
        giveaway.title()
    } else if let Some((question, _)) = &poll {
        question.clone()
    } else if let Some((title, _)) = &checklist {
        title.clone()
    } else if preview.is_some() || !body.is_empty() {
        body.to_owned()
    } else if let Some(call)=&call {
        call.preview(outgoing)
    } else if let Some(service) = service {
        let text = service_text_from(service, sender_peer);
        if matches!(service.action, tl::enums::MessageAction::TopicEdit(_)) {
            sender_peer.and_then(Peer::name).map_or(text.clone(), |name| format!("{name} {text}"))
        } else {
            text
        }
    } else {
        media
            .map(media_label)
            .unwrap_or_else(|| "[Сообщение без текста]".to_owned())
    };
    let formatted = if let Some(formatted) = rich.filter(|_|poll.is_none() && checklist.is_none()) {
        formatted
    } else if poll.is_none() && checklist.is_none() && (preview.is_some() || !text.is_empty() && raw.is_some()) {
        entities::from_tl(&text, raw.and_then(|r| r.entities.as_deref()).unwrap_or_default())
    } else {
        crate::text::entities::TextWithEntities::plain(text.clone())
    };
    let sender = sender_peer.and_then(|sender| match sender {
        Peer::User(user) => Some(user.full_name()),
        _ => sender.name().map(str::to_owned),
    });
    let mut reactions = MessageReactions::new(None);
    let raw_reactions = raw.and_then(|raw| raw.reactions.as_ref())
        .or_else(|| service.and_then(|raw| raw.reactions.as_ref()));
    if let Some(tl::enums::MessageReactions::Reactions(raw)) = raw_reactions {
        reactions.apply_update(reactions::update_from_tl(raw));
    }
    Message {
        forum_topic_id: forum::message_topic(message),
        topic_peer_id: raw.and_then(|message| message.saved_peer_id.as_ref())
            .or_else(|| service.and_then(|message| message.saved_peer_id.as_ref())).map(peer_id),
        filter_meta: crate::ayu::filters::metadata(message),
        rich_tables,
        web_page: raw.and_then(web_page::from_message),
        invoice: invoice.or_else(|| {
            let service = service?;
            let tl::enums::MessageAction::PaymentSent(payment) = &service.action else { return None };
            Some(store_settings::bot_payments::Invoice {
                receipt: Some(service.id), currency: payment.currency.clone(), total: payment.total_amount,
                seller: None, title: String::new(), description: String::new(), test: false,
            })
        }).map(Into::into),
        keyboard: keyboard.map(Into::into),
        id,
        no_forwards: raw.is_some_and(|m| m.noforwards) || protected,
        sender,
        text,
        formatted,
        timestamp: i64::from(timestamp),
        edit_date: raw.and_then(|raw| raw.edit_date).map(i64::from),
        outgoing,
        is_service: service.is_some() && call.is_none(),
        service_reactions_allowed: service.is_some_and(|s| s.reactions_are_possible),
        is_dice:raw.is_some_and(|m|matches!(m.media,Some(tl::enums::MessageMedia::Dice(_)))),
        edit_forbidden:raw.is_none_or(|m| {
            use tl::enums::MessageMedia as M;
            m.via_bot_id.is_some() || m.fwd_from.is_some() ||
                !matches!(m.media.as_ref(),None | Some(M::Empty | M::Photo(_) | M::Document(_) | M::WebPage(_)))
        }),
        call:call.map(Box::new),
        pinned: raw.is_some_and(|raw| raw.pinned),
        sender_id,
        sender_name_color: sender_peer.and_then(name_color::peer_name_color),
        sender_background_emoji: sender_peer.and_then(name_color::background_emoji),
        sender_status: sender_peer.and_then(avatars::author_status),
        media: preview,
        views: raw.and_then(|raw| raw.views),
        forwards: raw.and_then(|raw| raw.forwards),
        grouped_id: raw.and_then(|raw| raw.grouped_id),
        reply_to: reply_to(message),
        forwarded_from: raw.and_then(|raw| raw.fwd_from.as_ref()).map(|forward| {
            let tl::enums::MessageFwdHeader::Header(forward) = forward;
            ForwardedFrom {
                imported: forward.imported,
                name: forward
                    .from_name
                    .clone()
                    .or_else(|| forward.post_author.clone()),
                peer_id: forward.from_id.as_ref().map(peer_id),
                message_id: forward.channel_post,
                saved_from_peer_id: forward.saved_from_peer.as_ref().map(peer_id),
                saved_from_message_id: forward.saved_from_msg_id.filter(|&id| id > 0),
                saved_from_sender_id: forward.saved_from_id.as_ref().map(peer_id),
                saved_from_name: forward.saved_from_name.clone(),
                saved_out: forward.saved_out,
                original_date: Some(i64::from(forward.date)),
                saved_date: forward
                    .saved_from_msg_id
                    .filter(|&id| id != 0)
                    .and(forward.saved_date)
                    .map(i64::from),
            }
        }),
        reactions,
        local_deleted: false,
        edit_hide: raw.is_some_and(|raw| raw.edit_hide),
        ttl_period: raw.and_then(|raw| raw.ttl_period).or_else(|| service.and_then(|raw| raw.ttl_period)),
        post_author: raw.and_then(|raw| raw.post_author.clone()),
        replies: raw.and_then(|raw| raw.replies.as_ref()).map(|replies| {
            let tl::enums::MessageReplies::Replies(replies) = replies;
            crate::model::MessageReplies {
                count: replies.replies,
                unread: i32::from(replies.read_max_id.zip(replies.max_id).is_some_and(|(read, last)| last > read)),
                comments: replies.comments,
                recent: replies.recent_repliers.iter().flatten().take(3).map(peer_id).collect(),
            }
        }),
        poll: poll.map(|(_, poll)| poll),
        checklist: checklist.map(|(_, checklist)| checklist),
        giveaway,
        notice: service.and_then(|m| giveaway::Notice::from_action(&m.action)),
    }
}

fn peer_id(peer: &tl::enums::Peer) -> i64 {
    PeerId::from(peer.clone())
        .bot_api_dialog_id()
        .unwrap_or(i64::MIN)
}

fn reply_to(message: &tl::enums::Message) -> Option<ReplyTo> {
    let reply = match message {
        tl::enums::Message::Message(raw) => raw.reply_to.as_ref(),
        tl::enums::Message::Service(raw) => raw.reply_to.as_ref(),
        tl::enums::Message::Empty(_) => None,
    };
    let tl::enums::MessageReplyHeader::Header(reply) = reply? else {
        return None;
    };
    Some(ReplyTo {
        message_id: reply.reply_to_msg_id?,
        peer_id: reply.reply_to_peer_id.as_ref().map(peer_id),
        top_message_id: reply.reply_to_top_id,
        manual_quote: reply.quote,
        quote_text: reply.quote_text.clone(),
        quote_entities: reply.quote_text.as_deref().zip(reply.quote_entities.as_deref())
            .map(|(text, raw)| entities::from_tl(text, raw).entities).unwrap_or_default(),
    })
}

fn service_text(message: &tl::types::MessageService) -> String {
    service_text_from(message, None)
}

// history_item.cpp, prepareGroupCall. A duration denotes a finished call,
// including zero. The desktop client only changes units after two full units.
fn group_call_duration(seconds: i32) -> String {
    let (n, one, few, many) = match seconds.max(0) {
        s if s / 86400 > 1 => (s / 86400, "день", "дня", "дней"),
        s if s / 3600 > 1 => (s / 3600, "час", "часа", "часов"),
        s if s / 60 > 1 => (s / 60, "минуту", "минуты", "минут"),
        s => (s, "секунду", "секунды", "секунд"),
    };
    format!("{n} {}", profile::russian_plural(n.into(), one, few, many))
}

#[test]
fn call_history_uses_desktop_duration_thresholds() {
    assert_eq!(group_call_duration(0), "0 секунд");
    assert_eq!(group_call_duration(119), "119 секунд");
    assert_eq!(group_call_duration(120), "2 минуты");
    assert_eq!(group_call_duration(3660), "61 минуту");
    assert_eq!(group_call_duration(7200), "2 часа");
    assert_eq!(group_call_duration(172800), "2 дня");
}

// HistoryItem::prepareContactSignUp uses the full peer name. Incoming
// private service messages can omit from_id (as in Message::sender_id).
fn service_actor(m: &tl::types::MessageService) -> Option<&tl::enums::Peer> {
    m.from_id.as_ref().or_else(|| {
        (!m.out && matches!(&m.peer_id, tl::enums::Peer::User(_))).then_some(&m.peer_id)
    })
}

fn registration_text(name: Option<&str>) -> String {
    let name = name.filter(|name| !name.is_empty()).unwrap_or("Удалённый аккаунт");
    format!("{name} теперь в Telegram")
}

fn service_text_from(message: &tl::types::MessageService, author: Option<&Peer>) -> String {
    use store_settings::bot_payments::label;

    if let Some(prize) = giveaway::Prize::from_action(&message.action) {
        return prize.title().to_owned();
    }
    let name = || author.and_then(|peer| match peer {
        Peer::User(user) => Some(user.full_name()),
        peer => peer.name().map(str::to_owned),
    }).filter(|s| !s.is_empty());
    match &message.action {
        tl::enums::MessageAction::ContactSignUp => registration_text(name().as_deref()),
        tl::enums::MessageAction::PaymentSent(paid) =>
            format!("Платёж выполнен · {}", store_settings::bot_payments::price(&paid.currency, paid.total_amount)),
        tl::enums::MessageAction::GroupCall(call) => {
            let duration = call.duration.map(group_call_duration);
            match (message.post, duration, name()) {
                (true, None, _) => "Трансляция началась".into(),
                (true, Some(time), _) => format!("Трансляция завершена. Она длилась {time}"),
                (false, None, Some(who)) => format!("{who} начал(а) видеочат"),
                (false, None, None) => "Видеочат начался".into(),
                (false, Some(time), Some(who)) => format!("{who} завершил(а) видеочат. Он длился {time}"),
                (false, Some(time), None) => format!("Видеочат завершён. Он длился {time}"),
            }
        }
        tl::enums::MessageAction::GroupCallScheduled(call) => {
            let event = if message.post { "Трансляция запланирована" } else { "Видеочат запланирован" };
            chrono::DateTime::from_timestamp(i64::from(call.schedule_date), 0)
                .map(|d| format!("{event} на {}", d.with_timezone(&chrono::Local).format("%d.%m.%Y в %H:%M")))
                .unwrap_or_else(|| event.to_owned())
        }
        tl::enums::MessageAction::PhoneCall(_) | tl::enums::MessageAction::ConferenceCall(_) => {
            call_log::Call::from_action(&message.action).map_or_else(String::new,|call|call.preview(message.out))
        }
        tl::enums::MessageAction::PinMessage => "Сообщение закреплено".into(),
        tl::enums::MessageAction::GiveawayLaunch(a) =>
            giveaway::launch(name().as_deref().unwrap_or_default(), !message.post, a.stars),
        tl::enums::MessageAction::GiveawayResults(a) => giveaway::finished(a),
        // HistoryItem::prepareChatEditPhoto / DeletePhoto / EditTitle. The
        // post bit distinguishes a channel action from one in a megagroup.
        tl::enums::MessageAction::ChatEditTitle(action) => {
            if message.post {
                label("lng_action_changed_title_channel", 0, "Название канала изменено на «{title}»",
                    &[("title", &action.title)])
            } else if let Some(actor) = name() {
                label("lng_action_changed_title", 0, "{from} изменил(а) название группы на «{title}»",
                    &[("from", &actor), ("title", &action.title)])
            } else {
                format!("Название чата изменено на «{}»", action.title)
            }
        }
        tl::enums::MessageAction::ChatEditPhoto(_) => {
            if message.post {
                label("lng_action_changed_photo_channel", 0, "Фотография канала обновлена", &[])
            } else if let Some(actor) = name() {
                label("lng_action_changed_photo", 0, "{from} обновил(а) фотографию группы",
                    &[("from", &actor)])
            } else {
                "Фото чата обновлено".into()
            }
        }
        tl::enums::MessageAction::ChatDeletePhoto => {
            if message.post {
                label("lng_action_removed_photo_channel", 0, "Фотография канала удалена", &[])
            } else if let Some(actor) = name() {
                label("lng_action_removed_photo", 0, "{from} удалил(а) фотографию группы",
                    &[("from", &actor)])
            } else {
                "Фото чата удалено".into()
            }
        }
        tl::enums::MessageAction::ChatCreate(action) => {
            match name() {
                Some(who) => format!("{who} создал(а) группу «{}»", action.title),
                None => format!("Создана группа «{}»", action.title),
            }
        }
        tl::enums::MessageAction::ChannelCreate(action) => {
            if message.post { "Канал создан".into() } else { format!("Создана группа «{}»", action.title) }
        }
        tl::enums::MessageAction::ChatAddUser(_) => "Участник добавлен в группу".into(),
        tl::enums::MessageAction::ChatDeleteUser(_) => "Участник удалён из группы".into(),
        tl::enums::MessageAction::ChatJoinedByLink(_) => "Участник присоединился по ссылке".into(),
        tl::enums::MessageAction::TopicCreate(topic) => format!("Создана тема «{}»", topic.title),
        tl::enums::MessageAction::TopicEdit(topic) => {
            if let Some(hidden) = topic.hidden {
                if hidden { "скрыл(а) тему" } else { "показал(а) тему" }.into()
            } else if let Some(closed) = topic.closed {
                if closed { "закрыл(а) тему" } else { "возобновил(а) тему" }.into()
            } else if let Some(title) = &topic.title {
                format!("переименовал(а) тему в «{title}»")
            } else {
                "изменил(а) значок темы".into()
            }
        }
        tl::enums::MessageAction::ChatMigrateTo(_) => "Группа преобразована в супергруппу".into(),
        tl::enums::MessageAction::ChannelMigrateFrom(_) => {
            "Группа преобразована в супергруппу".into()
        }
        tl::enums::MessageAction::NoForwardsToggle(action) => {
            if action.prev_value == action.new_value {
                return "Копирование в этом чате не было включено".into();
            }
            match (message.out, action.new_value) {
                (true, true) => "Вы отключили копирование в этом чате",
                (true, false) => "Вы включили копирование в этом чате",
                (false, true) => "Собеседник отключил копирование в этом чате",
                (false, false) => "Собеседник включил копирование в этом чате",
            }
            .into()
        }
        tl::enums::MessageAction::NoForwardsRequest(action) if action.expired => {
            "Срок действия запроса о копировании истёк".into()
        }
        tl::enums::MessageAction::NoForwardsRequest(_) if message.out => {
            "Вы предложили включить копирование в этом чате".into()
        }
        tl::enums::MessageAction::NoForwardsRequest(_) => {
            "Собеседник предложил включить копирование в этом чате".into()
        }
        tl::enums::MessageAction::Empty => String::new(),
        _ => "[Служебное сообщение]".into(),
    }
}

fn voice_waveform(media: &Media) -> Option<Vec<u8>> {
    let Media::Document(document) = media else {
        return None;
    };
    let Some(tl::enums::Document::Document(raw)) = document.raw.document.as_ref() else {
        return None;
    };
    raw.attributes.iter().find_map(|attribute| match attribute {
        tl::enums::DocumentAttribute::Audio(audio) if audio.voice => Some(
            audio
                .waveform
                .as_ref()
                .filter(|waveform| waveform.len() <= 1024)
                .cloned()
                .unwrap_or_default(),
        ),
        _ => None,
    })
}

pub(crate) fn media_preview(media: &Media) -> Option<MediaPreview> {
    let voice_waveform = voice_waveform(media);
    let blurred_thumbnail = preview::blurred_thumbnail(media, false);
    let document_dc = |document: &Option<tl::enums::Document>| match document {
        Some(tl::enums::Document::Document(raw)) => Some(raw.dc_id),
        _ => None,
    };
    let dc_id = match media {
        Media::Photo(photo) => match &photo.raw.photo {
            Some(tl::enums::Photo::Photo(raw)) => Some(raw.dc_id),
            _ => None,
        },
        Media::Document(doc) => document_dc(&doc.raw.document),
        Media::Sticker(sticker) => document_dc(&sticker.document.raw.document),
        _ => None,
    };
    let sticker = match media {
        Media::Sticker(data) => data.document.raw.document.clone()
            .and_then(stickers::Item::from_raw).map(std::sync::Arc::new),
        _ => None,
    };
    let presentation = crate::media::presentation::present(media)?;
    // Video notes may include a second, non-voice audio attribute. The
    // attached sound does not make a video eligible for a music playlist.
    let song = match media {
        Media::Document(doc)
            if presentation.kind == crate::media::presentation::MediaPresentationKind::Audio
                && !presentation.round && voice_waveform.is_none() =>
        {
            doc.raw.document.as_ref()
                .filter(|d| peer_info::music::metadata(d).is_some())
                .cloned().map(std::sync::Arc::new)
        }
        _ => None,
    };
    let media = presentation;
    let (width, height) = match media.kind {
        crate::media::presentation::MediaPresentationKind::Photo if media.width == 0 => (320, 240),
        crate::media::presentation::MediaPresentationKind::Sticker if media.width == 0 => {
            (256, 256)
        }
        _ if media.width == 0 || media.height == 0 => (320, 180),
        _ => (media.width, media.height),
    };
    Some(MediaPreview {
        id: media.id,
        dc_id,
        sticker,
        song,
        resolution: (media.width > 0 && media.height > 0).then_some((media.width, media.height)),
        kind: match media.kind {
            crate::media::presentation::MediaPresentationKind::Photo => MediaKind::Photo,
            crate::media::presentation::MediaPresentationKind::Video => MediaKind::Video,
            crate::media::presentation::MediaPresentationKind::Animation => MediaKind::Gif,
            crate::media::presentation::MediaPresentationKind::Sticker => MediaKind::Sticker,
            crate::media::presentation::MediaPresentationKind::Audio => MediaKind::Audio,
            crate::media::presentation::MediaPresentationKind::Document => MediaKind::Document,
            crate::media::presentation::MediaPresentationKind::Geo => MediaKind::Photo,
        },
        round: media.round,
        media_unread: false,
        width,
        height,
        duration: media.duration,
        voice_waveform,
        thumbnail_only: media.thumbnail_only,
        archived: false,
        spoiler: media.spoiler,
        blurred_thumbnail,
        ttl_seconds: media.ttl_seconds,
        file_name: media.file_name,
        file_size: media.file_size,
        mime_type: media.mime_type,
        geo: media.geo,
    })
}

fn dialog_thumbnail(
    message_id: i32,
    media: Option<&Media>,
) -> Option<crate::model::ChatPreviewThumbnail> {
    use grammers_client::media::{Downloadable, PhotoSize};

    let mut play = false;
    let mut round = false;
    let sizes = match media? {
        Media::Photo(photo) if !photo.raw.spoiler && photo.raw.ttl_seconds.is_none() => {
            photo.thumbs()
        }
        Media::Document(document)
            if !document.raw.spoiler && document.raw.ttl_seconds.is_none() =>
        {
            // Data::TryFilePreview excludes stickers and audio. Video covers
            // retain the play mark, GIFs and other thumbnail files do not.
            let Some(tl::enums::Document::Document(raw)) = &document.raw.document else {
                return None;
            };
            use tl::enums::DocumentAttribute as Attr;
            if raw.mime_type.starts_with("audio/") || raw.attributes.iter()
                .any(|a| matches!(a, Attr::Audio(_) | Attr::Sticker(_) | Attr::CustomEmoji(_)))
            {
                return None;
            }
            round = raw.attributes.iter().any(|a| matches!(a, Attr::Video(v) if v.round_message));
            play = round || (raw.mime_type != "image/gif"
                && !raw.attributes.iter().any(|a| matches!(a, Attr::Animated))
                && raw.attributes.iter().any(|a| matches!(a, Attr::Video(_))));
            if let Some(cover) = document.raw.video_cover.clone() {
                play = true;
                grammers_client::media::Photo::from_raw(cover).thumbs()
            } else {
                document.thumbs()
            }
        }
        _ => return None,
    };
    let candidates = sizes
        .iter()
        .filter(|size| matches!(size, PhotoSize::Cached(_)))
        .chain(
            sizes
                .iter()
                .filter(|size| matches!(size, PhotoSize::Stripped(_))),
        );
    candidates
        .filter_map(Downloadable::to_data)
        .find_map(|bytes| {
            let mut thumb = decode_preview_thumbnail(message_id, &bytes, crate::model::CHAT_PREVIEW_SIDE as u32)?;
            thumb.play = play;
            thumb.round = round;
            Some(thumb)
        })
}

fn decode_preview_thumbnail(
    message_id: i32,
    bytes: &[u8],
    side: u32,
) -> Option<crate::model::ChatPreviewThumbnail> {
    let pixels = decode_inline_thumbnail(bytes)?
        .resize_to_fill(side, side, image::imageops::FilterType::Triangle)
        .into_rgba8()
        .into_raw()
        .into();
    Some(crate::model::ChatPreviewThumbnail { message_id, pixels, play: false, round: false })
}

fn decode_inline_thumbnail(bytes: &[u8]) -> Option<image::DynamicImage> {
    use image::{ImageReader, Limits};
    use std::io::Cursor;

    if bytes.len() > 128 * 1024 {
        return None;
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(512);
    limits.max_image_height = Some(512);
    limits.max_alloc = Some(4 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().ok()
}

pub(crate) fn set_dialog_preview<'a>(
    chat: &mut Chat,
    raw: &tl::enums::Message,
    peer: impl Fn(PeerId) -> Option<&'a Peer>,
) {
    let m = match raw {
        tl::enums::Message::Message(m) => m,
        tl::enums::Message::Service(m) => {
            chat.top_message = m.id;
            chat.timestamp = i64::from(m.date);
            chat.outgoing = m.out;
            let actor = service_actor(m);
            let author = actor.and_then(|id| peer(id.clone().into()));
            chat.preview = if matches!(m.action, tl::enums::MessageAction::ContactSignUp)
                && author.is_none()
                && chat.kind == ChatKind::Private
                && actor.is_some_and(|id| peer_id(id) == chat.id)
            {
                registration_text(Some(&chat.title))
            } else if let tl::enums::MessageAction::GiveawayLaunch(launch) = &m.action {
                // HistoryItem falls back to the history peer for unsigned posts.
                let name = author.and_then(Peer::name).filter(|s| !s.is_empty())
                    .unwrap_or(&chat.title);
                giveaway::launch(name, chat.kind == ChatKind::Group, launch.stars)
            } else if let Some(prize) = giveaway::Prize::from_action(&m.action) {
                PeerId::from_bot_api_dialog_id(prize.channel)
                    .and_then(&peer).and_then(Peer::name)
                    .filter(|name| !name.is_empty())
                    .map_or_else(||prize.title().to_owned(), |name|prize.about(name))
            } else {
                service_text_from(m, author)
            };
            chat.preview_style = crate::model::ChatPreviewText {
                join_service: joined::is_join_service(&m.action, author, peer),
                service: true,
                icon:match &m.action {
                    tl::enums::MessageAction::PhoneCall(c) => Some(c.video),
                    tl::enums::MessageAction::ConferenceCall(c) => Some(c.video),
                    _=>None,
                }.map(|video|if video{crate::model::PreviewIcon::VideoCall}else{crate::model::PreviewIcon::VoiceCall}),
                ..Default::default()
            };
            chat.preview_sender = None;
            chat.preview_sender_id = None;
            chat.preview_thumbnail = None;
            return;
        }
        tl::enums::Message::Empty(_) => return,
    };
    let media = m.media.clone().and_then(Media::from_raw);
    chat.top_message = m.id;
    chat.timestamp = i64::from(m.date);
    chat.outgoing = m.out
        || m.from_id
            .as_ref()
            .and_then(|id| peer(id.clone().into()))
            .is_some_and(|p| matches!(p, Peer::User(u) if u.is_self()));
    let (caption, style) = preview::line(m);
    chat.preview_style = style;
    chat.preview_thumbnail = dialog_thumbnail(m.id, media.as_ref());
    chat.preview_style.album_id = dialog_album::group(m);
    chat.preview = if let Some(giveaway) = m.media.as_ref().and_then(giveaway::Giveaway::parse) {
        chat.preview_style.service = true;
        chat.preview_style.icon = Some(crate::model::PreviewIcon::Giveaway);
        giveaway.title()
    } else if let Some(media) = &media
    {
        let (label, icon) = dialog_attachment(media);
        if caption.is_empty() || expiring_attachment_label(media).is_some() {
            chat.preview_style.spoilers.clear();
            chat.preview_style.formatting.clear();
            chat.preview_style.service = true;
            chat.preview_style.icon = icon;
            label
        } else if matches!(media, Media::Photo(_) | Media::Document(_))
            && chat.preview_thumbnail.is_none()
        {
            chat.preview_style.service = true;
            chat.preview_style.icon = icon;
            chat.preview_style.label_end = Some(label.len());
            chat.preview_style.prepend_units(label.encode_utf16().count() + 2);
            format!("{label}, {caption}")
        } else {
            caption
        }
    } else {
        caption
    };
    let profiles = m.post && chat.broadcast
        && matches!(peer(m.peer_id.clone().into()), Some(Peer::Channel(c)) if c.raw.signature_profiles);
    let (sender, fallback, arrow) = preview::author(chat, m, profiles);
    chat.preview_style.forwarded = arrow;
    chat.preview_style.reply_to_story = !arrow
        && matches!(m.reply_to, Some(tl::enums::MessageReplyHeader::MessageReplyStoryHeader(_)));
    chat.preview_sender_id = sender.map(peer_id);
    chat.preview_sender = sender
        .and_then(|s| peer(s.clone().into()))
        .and_then(|p| match p {
            Peer::User(u) if u.is_self() => Some("Вы".into()),
            Peer::User(u) => u
                .first_name()
                .map(str::to_owned)
                .or_else(|| Some(u.full_name())),
            p => p.name().map(str::to_owned),
        })
        .or_else(|| fallback.map(str::to_owned));
}

fn media_label(media: &Media) -> String {
    match media {
        Media::Photo(_) => "[Фото]".into(),
        Media::Document(_) if voice_waveform(media).is_some() => "Голосовое сообщение".into(),
        Media::Document(document) if document.mime_type() == Some("image/gif") => "[GIF]".into(),
        Media::Document(document)
            if document
                .mime_type()
                .is_some_and(|mime| mime.starts_with("video/")) =>
        {
            "[Видео]".into()
        }
        Media::Document(document) if document.raw.document.is_some() => document
            .name()
            .map(|name| format!("[Файл: {name}]"))
            .unwrap_or_else(|| "[Документ]".into()),
        Media::Document(_) => "[Документ]".into(),
        Media::Sticker(_) => "[Стикер]".into(),
        Media::Contact(_) => "[Контакт]".into(),
        Media::Poll(_) => "[Опрос]".into(),
        Media::Geo(_) | Media::GeoLive(_) => "[Геопозиция]".into(),
        Media::Dice(dice) => format!("[{}]", dice.emoji()),
        Media::Venue(_) => "[Место]".into(),
        Media::WebPage(_) => "[Веб-страница]".into(),
        _ => "[Вложение]".into(),
    }
}

fn expiring_attachment_label(media: &Media) -> Option<&'static str> {
    use tl::enums::DocumentAttribute;
    match media {
        Media::Photo(photo) if photo.raw.ttl_seconds.is_some_and(|ttl| ttl > 0) => {
            Some("Самоуничтожающееся фото")
        }
        Media::Document(doc) if doc.raw.ttl_seconds.is_some_and(|ttl| ttl > 0) => {
            if let Some(tl::enums::Document::Document(raw)) = &doc.raw.document {
                for attribute in &raw.attributes {
                    match attribute {
                        DocumentAttribute::Audio(audio) if audio.voice => {
                            return Some("Одноразовое голосовое сообщение");
                        }
                        DocumentAttribute::Video(video) if video.round_message => {
                            return Some("Одноразовое видеосообщение");
                        }
                        _ => {}
                    }
                }
            }
            Some("Самоуничтожающееся видео")
        }
        _ => None,
    }
}

pub(crate) fn dialog_attachment(media: &Media) -> (String, Option<crate::model::PreviewIcon>) {
    use crate::model::PreviewIcon;
    use tl::enums::DocumentAttribute;
    if let Some(description) = expiring_attachment_label(media) {
        return (description.into(), None);
    }
    match media {
        Media::Photo(_) => ("Фотография".into(), None),
        Media::Document(doc) => {
            let attrs = match &doc.raw.document {
                Some(tl::enums::Document::Document(raw)) => raw.attributes.as_slice(),
                _ => &[],
            };
            if attrs
                .iter()
                .any(|a| matches!(a,DocumentAttribute::Video(v) if v.round_message))
            {
                return ("Видеосообщение".into(), None);
            }
            if doc.mime_type() == Some("image/gif")
                || attrs
                    .iter()
                    .any(|a| matches!(a, DocumentAttribute::Animated))
            {
                return ("GIF".into(), None);
            }
            if doc
                .mime_type()
                .is_some_and(|mime| mime.starts_with("video/"))
            {
                return ("Видео".into(), None);
            }
            if let Some(audio) = attrs.iter().find_map(|a| {
                if let DocumentAttribute::Audio(v) = a {
                    Some(v)
                } else {
                    None
                }
            }) {
                if audio.voice {
                    return ("Голосовое сообщение".into(), None);
                }
                let title = match (&audio.performer, &audio.title) {
                    (Some(by), Some(song)) if !by.is_empty() && !song.is_empty() => {
                        format!("{by} — {song}")
                    }
                    (_, Some(song)) if !song.is_empty() => song.clone(),
                    _ => doc.name().unwrap_or("Аудиофайл").to_owned(),
                };
                return (title, Some(PreviewIcon::Audio));
            }
            (doc.name().unwrap_or("Файл").into(), Some(PreviewIcon::File))
        }
        Media::Sticker(sticker) => (
            if sticker.emoji().is_empty() {
                "Стикер".into()
            } else {
                format!("{} Стикер", sticker.emoji())
            },
            None,
        ),
        Media::Contact(_) => ("Контакт".into(), Some(PreviewIcon::Contact)),
        Media::Geo(_) => ("Геопозиция".into(), Some(PreviewIcon::Location)),
        Media::GeoLive(_) => ("Трансляция геопозиции".into(), Some(PreviewIcon::Location)),
        Media::Venue(venue) => (venue.raw_venue.title.clone(), Some(PreviewIcon::Location)),
        Media::Poll(poll) => {
            let tl::enums::TextWithEntities::Entities(question) = poll.question();
            (question.text.clone(), Some(PreviewIcon::Poll))
        }
        Media::Dice(dice) => (dice.emoji().into(), None),
        _ => (media_label(media), None),
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_download(
    tasks: &mut JoinSet<TaskOutput>,
    client: Client,
    media: Option<Media>,
    peer: Option<PeerRef>,
    chat_id: i64,
    message_id: i32,
    media_id: i64,
    preferences: crate::config::DownloadPreferences,
    ticket: crate::storage::downloads::Ticket,
    limit: Arc<Semaphore>,
    events: EventSender,
) {
    tasks.spawn(async move {
        let result = async {
            let _permit = limit
                .acquire()
                .await
                .map_err(|_| "Загрузчик файлов остановлен".to_owned())?;
            let media = match media.filter(|item| media_preview(item).is_some_and(|info| info.id == media_id)) {
                Some(media) => media,
                None => current_message_media(&client, peer, message_id, media_id).await?,
            };
            save_download(&client, &media, DownloadSource::Message(peer,message_id), media_id, preferences,ticket)
                .await
                .map_err(|error| {
                    error
                        .downcast_ref::<InvocationError>()
                        .map_or_else(|| format!("{error:#}"), rpc_error)
                })
        }
        .await;
        match result {
            Ok(Some((path,warning))) => {
                let _ = events.send(Event::DownloadFinished {
                    warning,
                    chat_id,
                    message_id,
                    path,
                });
            }
            Ok(None) => {
                events.send(Event::DownloadCanceled { chat_id, message_id });
            }
            Err(error) => {
                let _ = events.send(Event::DownloadFailed {
                    chat_id,
                    message_id,
                    error,
                });
            }
        }
        TaskOutput::None
    });
}

#[derive(Clone,Copy)]
enum DownloadSource {
    Message(Option<PeerRef>,i32),
    Story(PeerRef,i32),
}

async fn verify_download(mut file:tokio::fs::File,received:u64,expected:Option<u64>) -> Result<()>{
    file.flush().await?;
    anyhow::ensure!(
        received > 0 && expected.is_none_or(|size|size==received) && file.metadata().await?.len()==received,
        "Файл получен не полностью"
    );
    file.sync_all().await?;
    Ok(())
}

// File::filedialogDefaultName and DocumentFileNameForSave. Don't pass an
// unrestricted server MIME string (or one of its parameters) as an extension.
fn media_save_name(mime:&str, now:&chrono::DateTime<chrono::Local>)->Option<String>{
    let (prefix,extension)=match mime{
        "image/jpeg"=>("photo","jpg"),
        "image/webp"=>("sticker","webp"),
        "application/x-tgsticker"=>("sticker","tgs"),
        "video/mp4"=>("video","mp4"),
        "video/webm"=>("video","webm"),
        "video/quicktime"=>("video","mov"),
        "video/x-matroska"=>("video","mkv"),
        "audio/mpeg"|"audio/mp3"=>("audio","mp3"),
        "audio/ogg"|"audio/opus"=>("audio","ogg"),
        "audio/mp4"=>("audio","m4a"),
        _=>return None,
    };
    Some(format!("{prefix}_{}.{extension}",now.format("%Y-%m-%d_%H-%M-%S")))
}

async fn save_download(
    client: &Client,
    media: &Media,
    source: DownloadSource,
    media_id: i64,
    preferences: crate::config::DownloadPreferences,
    ticket: crate::storage::downloads::Ticket,
) -> Result<Option<(PathBuf,Option<String>)>> {
    let (raw_name, expected) = match media {
        Media::Document(doc) => {
            let name=doc.name().filter(|s|!s.trim().is_empty()).map(str::to_owned)
                .or_else(||media_save_name(doc.mime_type()?,&chrono::Local::now()));
            (name,doc.size())
        }
        Media::Sticker(sticker) => (
            sticker.document.name().filter(|s| !s.trim().is_empty()).map(str::to_owned)
                .or_else(||media_save_name(sticker.document.mime_type()?, &chrono::Local::now())),
            sticker.document.size(),
        ),
        Media::Photo(_) => (media_save_name("image/jpeg",&chrono::Local::now()), None),
        _ => anyhow::bail!("Вложение недоступно для скачивания"),
    };
    let expected = expected.map(u64::try_from).transpose()?;
    let max = media::MAX_FILE_SIZE_BYTES;
    anyhow::ensure!(
        expected.is_none_or(|size| (1..=max).contains(&size)),
        "Некорректный размер файла"
    );
    let raw_name = raw_name.unwrap_or_else(|| format!("telegram-{media_id}.bin"));
    let file_name = safe_file_name(&raw_name, media_id);
    let temp_dir=ticket.temporary();
    let configured_directory=if matches!(preferences.folder,crate::config::DownloadFolder::Temporary){
        Some(temp_dir.clone())
    }else{preferences.folder.directory()};
    let target = if preferences.ask {
        let suggested_name = file_name.clone();
        let directory = configured_directory.clone();
        let selected = tokio::task::spawn_blocking(move || {
            let mut dialog = rfd::FileDialog::new().set_title("Сохранить файл").set_file_name(suggested_name);
            if let Some(directory) = directory.filter(|path| path.is_dir()) {
                dialog = dialog.set_directory(directory);
            }
            dialog.save_file()
        }).await?;
        let Some(selected) = selected else {
            return Ok(None);
        };
        let replace = selected.try_exists()?;
        Some((selected, replace))
    } else {
        None
    };
    let directory = match &target {
        Some((path, _)) => path.parent().map(std::path::Path::to_path_buf),
        None => configured_directory.or_else(||Some(temp_dir.clone())),
    }.filter(|dir|dir.is_absolute()).context("Не найдена папка загрузок")?;
    let temporary_folder=target.is_none()&&directory==temp_dir;
    if temporary_folder{
        crate::storage::downloads::check_folder(&directory)?;
    }
    ticket.begin(target.as_ref().map_or_else(||directory.join(&file_name),|(path,_)|path.clone()),expected);
    tokio::fs::create_dir_all(&directory)
        .await
        .context("Не удалось открыть папку загрузок")?;
    struct PartialDownload(PathBuf);
    impl Drop for PartialDownload {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let temporary_path = directory.join(format!(".rayugram-download-{}.tmp", uuid::Uuid::new_v4()));
    let opened = tokio::fs::File::options()
        .write(true)
        .create_new(true)
        .open(&temporary_path)
        .await
        .context("Не удалось открыть временный файл")?;
    let temporary = PartialDownload(temporary_path);
    let mut file = opened;
    let mut download = media::FileDownload::new(media, max)?;
    let mut received = 0;
    let mut refreshed = false;
    loop {
        let result=tokio::select!{
            biased;
            _=ticket.cancelled()=>return Ok(None),
            result=tokio::time::timeout(Duration::from_secs(60),download.next(client))=>result.context("Тайм-аут загрузки файла")?,
        };
        if let Err(error) = &result
            && media::expired_file_reference(error)
            && !refreshed
        {
            let media=match source{
                DownloadSource::Message(peer,message_id)=>current_message_media(client, peer, message_id, media_id).await.map_err(anyhow::Error::msg)?,
                DownloadSource::Story(peer,id)=>stories::for_save(client,peer,id,media_id).await?,
            };
            download.refresh(&media)?;
            refreshed = true;
            continue;
        }
        let Some(chunk) = result? else { break; };
        received += chunk.len() as u64;
        anyhow::ensure!(
            received <= expected.unwrap_or(max),
            "Размер файла не совпадает с данными Telegram"
        );
        file.write_all(&chunk)
            .await
            .context("Не удалось записать файл")?;
        ticket.update(received);
    }
    verify_download(file,received,expected).await?;
    tokio::task::spawn_blocking(move||{
        ticket.publish(&temporary.0,temporary_folder,||{
            if let Some((path, replace))=target {
                let finalize=if replace{crate::storage::atomic::replace_file}else{crate::storage::atomic::move_new_file};
                finalize(&temporary.0,&path).context("Не удалось сохранить файл")?;
                Ok(path)
            }else{
                save_download_at(&temporary.0,&directory,&file_name)
            }
        })
    }).await?
}

fn save_download_at(
    temporary: &std::path::Path,
    directory: &std::path::Path,
    file_name: &str,
) -> Result<PathBuf> {
    let path = std::path::Path::new(file_name);
    let stem = path
        .file_stem()
        .and_then(|part| part.to_str())
        .unwrap_or("telegram");
    let extension = path.extension().and_then(|part| part.to_str());
    for index in 0..1_000 {
        let suffix = (index > 0).then(|| format!(" ({})",index+1));
        let name = format!(
            "{stem}{}{}",
            suffix.unwrap_or_default(),
            extension
                .map(|extension| format!(".{extension}"))
                .unwrap_or_default()
        );
        let candidate = directory.join(name);
        match crate::storage::atomic::move_new_file(temporary, &candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error).context("Не удалось сохранить файл"),
        }
    }
    anyhow::bail!("Не удалось подобрать свободное имя файла")
}

fn safe_file_name(raw: &str, media_id: i64) -> String {
    let mut name = raw
        .chars()
        .filter(|character| !character.is_control())
        .map(|character| match character {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            character => character,
        })
        .take(128)
        .collect::<String>();
    name = name.trim_matches([' ', '.']).to_owned();
    if name.is_empty() {
        name = format!("telegram-{media_id}.bin");
    }
    let stem = std::path::Path::new(&name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default();
    if matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    ) {
        name.insert(0, '_');
    }
    name
}

#[test]
fn file_download_publish_has_local_timestamp_and_safe_extensions() {
    use chrono::{Local, TimeZone};
    let at = Local.with_ymd_and_hms(2026, 12, 30, 16, 7, 5).single().unwrap();
    for (mime, expected) in [
        ("image/jpeg", "photo_2026-12-30_16-07-05.jpg"),
        ("video/mp4", "video_2026-12-30_16-07-05.mp4"),
        ("audio/ogg", "audio_2026-12-30_16-07-05.ogg"),
        ("image/webp", "sticker_2026-12-30_16-07-05.webp"),
        ("application/x-tgsticker", "sticker_2026-12-30_16-07-05.tgs"),
    ] {
        assert_eq!(media_save_name(mime, &at).as_deref(), Some(expected));
    }
    assert_eq!(media_save_name("video/mp4;name=../.exe", &at), None);
}

#[test]
fn file_download_publish_preserves_an_existing_file_and_uses_the_next_name() {
    let dir = std::env::temp_dir().join(format!("rayugram-download-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&dir).unwrap();
    let first = dir.join("release.apk");
    let temp = dir.join("partial.tmp");
    std::fs::write(&first, b"already present").unwrap();
    std::fs::write(&temp, b"download complete").unwrap();
    let saved = save_download_at(&temp, &dir, "release.apk").unwrap();
    assert_eq!(saved, dir.join("release (2).apk"));
    assert_eq!(std::fs::read(&first).unwrap(), b"already present");
    assert_eq!(std::fs::read(&saved).unwrap(), b"download complete");
    assert!(!temp.exists());
    std::fs::remove_file(first).unwrap();
    std::fs::remove_file(saved).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

fn send_error(events: &EventSender, scope: ErrorScope, message: String) {
    let _ = events.send(Event::Error { scope, message });
}

fn rpc_error(error: &InvocationError) -> String {
    if let InvocationError::Rpc(error) = error {
        if error.name == "FLOOD_WAIT" {
            return format!(
                "Telegram просит подождать {} сек. перед повторной попыткой",
                error.value.unwrap_or_default()
            );
        }
        return match error.name.as_str() {
            "MESSAGE_ID_REQUIRED" => error.name.clone(),
            "PHONE_NUMBER_INVALID" => "Номер телефона указан неверно".into(),
            "PHONE_CODE_INVALID" => "Неверный код подтверждения".into(),
            "PHONE_CODE_EXPIRED" => "Код подтверждения истёк. Запросите новый".into(),
            "SESSION_PASSWORD_NEEDED" => "Требуется пароль двухфакторной аутентификации".into(),
            "PASSWORD_HASH_INVALID" => "Неверный пароль".into(),
            "API_ID_INVALID" => "Неверный Telegram API ID".into(),
            "API_ID_PUBLISHED_FLOOD" => "Этот API ID временно ограничен Telegram".into(),
            "AUTH_KEY_UNREGISTERED" | "SESSION_REVOKED" => {
                "Сессия больше не действительна. Войдите снова".into()
            }
            "CHAT_WRITE_FORBIDDEN" | "USER_RESTRICTED" => {
                "У вас нет прав на отправку сообщений в этот чат".into()
            }
            _ => format!("Telegram: {}", error.name),
        };
    }
    display_error(&error.to_string())
}

fn display_error(error: &impl std::fmt::Display) -> String {
    let text = error.to_string();
    if text.contains("session error") {
        "Ошибка локальной базы сессии".into()
    } else if text.contains("request error: dropped") {
        "Соединение с Telegram было закрыто".into()
    } else {
        text
    }
}

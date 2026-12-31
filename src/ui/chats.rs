use crate::ui::theme::color as palette_color;
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, Pos2, Rect, Response, RichText, Sense, Vec2,
};

pub(super) mod entry_menu;
pub(super) mod preview;
#[path = "dialog_list.rs"]
mod dialog_list;
pub(super) use dialog_list::{paint_search_avatar, author_candidates, paint_post_prefix};
pub(super) use dialog_list::{ellipsize,ellipsize_emoji,emoji_layout};
#[path = "peer_search.rs"]
mod peer_search;
pub(super) use peer_search::input_id as search_input_id;
pub(crate) use dialog_list::paint_story_outline;

use crate::{
    app::{ComposeMode, History, RAyugramApp},
    model::{Chat, ChatKind, MediaKind, MediaPreview, Message, format_day},
    ui::{
        bubble::{self, AyuBubbleSettings, BubbleRounding},
        paint_icon,
        theme::semibold,
    },
};

#[path = "chats/album.rs"]
pub(super) mod album;
mod attach_menu;
#[path = "chats/bot_keyboard.rs"]
pub(super) mod bot_keyboard;
#[path = "chats/forum_badge.rs"]
pub(super) mod forum_badge;
#[path="chats/call.rs"]
mod call;
pub(crate) mod media_frame;
pub(crate) mod deletion;
pub(super) mod files;
mod sticker;
mod notes;
pub(in crate::ui) mod selection;
mod bottom_tooltip;
mod context_layout;
pub(in crate::ui) use context_layout::natural as natural_menu_width;
pub(super) mod service;
mod embedded_search;
mod day_marks;
pub(super) mod jump_down;
mod reply_scroll;
mod author;
mod forwarded;
mod pinned;
use super::channel_tools::pins;
pub(crate) mod quote;
pub(crate) mod field;
pub(crate) mod custom_emoji;
#[path = "chats/inline_reactions.rs"]
mod inline_reactions;
pub(crate) mod motion;
mod tags;
#[path = "chats/reply.rs"]
pub(super) mod reply;
mod reaction_corner;
mod pull_next;
pub(super) mod web_page;
pub(super) mod giveaway;
pub(crate) mod draft_page;
pub(crate) mod planned;
pub(crate) mod scheduled;
pub(super) use web_page::paint_quote_style;

// upstream ui/chat/chat.style: msgMargin, msgPhotoSkip, msgPadding, msgService*
const MSG_MARGIN_LEFT_INNER: f32 = 16.0;
const MSG_MARGIN_OUTER: f32 = 56.0;
const MSG_PADDING_X: f32 = 11.0;
const MSG_PADDING_Y: f32 = 8.0;
const MSG_MARGIN_TOP: f32 = 6.0;
const MSG_MARGIN_BOTTOM: f32 = 2.0;
const MSG_DATE_IMG_PADDING: Vec2 = Vec2::new(8.0, 2.0);
const MSG_SERVICE_PADDING: [f32; 4] = [12.0, 3.0, 12.0, 4.0];
const MSG_SERVICE_MARGIN: [f32; 4] = [10.0, 10.0, 10.0, 2.0];

// upstream ui/chat/chat.style: historyComments*, historyViews*
const COMMENTS_BUTTON_HEIGHT: f32 = 40.0;
const COMMENTS_SKIP_LEFT: f32 = 9.0;
const COMMENTS_SKIP_TEXT: f32 = 10.0;
const COMMENTS_SKIP_RIGHT: f32 = 8.0;
const COMMENTS_PIC: f32 = 25.;
const COMMENTS_STEP: f32 = COMMENTS_PIC - 6.;
const COMMENTS_STROKE: f32 = 2.;
const COMMENTS_LIMIT: usize = 3;
const COMMENTS_UNREAD_SKIP: f32 = 5.;
const COMMENTS_UNREAD_SIZE: f32 = 7.;
const VIEWS_ICON_SIZE: Vec2 = Vec2::new(16.0, 11.0);
const VIEWS_SPACE: f32 = 8.0;
const VIEWS_WIDTH: f32 = 20.0;
const HISTORY_PIN_WIDTH: f32 = 24.0;
const FAST_SHARE_SIZE: f32 = 31.0;
const FAST_SHARE_LEFT: f32 = 13.0;
const FAST_SHARE_BOTTOM: f32 = 5.0;
const GROUP_VIDEO_CONTROL_SIZE: f32 = 44.0;

// upstream chat_helpers/chat_helpers.style: historyComposeField*, historyAttach,
// historySend*, historySilentToggle, historyEmojiCircleLine.
const COMPOSE_BUTTON_WIDTH: f32 = 44.0;
const COMPOSE_BUTTON_HEIGHT: f32 = 46.0;
const COMPOSE_SEND_RIGHT: f32 = 2.0;
const COMPOSE_PADDING_Y: f32 = 9.0;
// InitMessageFieldGeometry overrides the style default when it installs the field.
const COMPOSE_FIELD_MIN_HEIGHT: f32 = COMPOSE_BUTTON_HEIGHT - 2.0 * COMPOSE_PADDING_Y;
const COMPOSE_DOCUMENT_MARGIN: f32 = 4.0;
const COMPOSE_FIELD_MAX_HEIGHT: f32 = 224.0;
const COMPOSE_FIELD_FADE_HEIGHT: f32 = 6.0;
const COMPOSE_ICON_SIZE: f32 = 40.0;
const COMPOSE_ICON_TOP: f32 = 3.0;
const COMPOSE_SEND_ICON_POS: Vec2 = Vec2::new(10.0, 11.0);
const EMOJI_CIRCLE_LINE: f32 = 1.5;

// upstream info/info.style: topBarHeight, topBarSearch, topBarMenuToggle.
const TOP_BAR_HEIGHT: f32 = 54.0;
const TOP_BAR_BUTTON_SIZE: f32 = 40.0;
const TOP_BAR_MENU_WIDTH: f32 = 44.0;
const TOP_BAR_SKIP: f32 = -5.0;
const TOP_BAR_ICON_SIZE: f32 = 32.0;
const TOP_BAR_ICON_POS: Vec2 = Vec2::new(4.0, 11.0);
const TOP_BAR_RIPPLE_CENTER: Vec2 = Vec2::new(20.0, 27.0);
const TOP_BAR_ARROW_PADDING: [f32; 4] = [39.0, 8.0, 17.0, 8.0];
const TOP_BAR_NAME_RIGHT_PADDING: f32 = 3.0;

// upstream chat_helpers.style: historyReply*
const REPLY_BAR_HEIGHT: f32 = 49.0;
const REPLY_BAR_SKIP: f32 = 53.0;
const REPLY_BAR_PADDING_TOP: f32 = 6.0;

#[derive(Clone)]
struct ChatIcons {
    link: egui::TextureHandle,
    silent: egui::TextureHandle,
    silent_on: egui::TextureHandle,
    fast_share: egui::TextureHandle,
    go_to_original: egui::TextureHandle,
    comments: egui::TextureHandle,
    comments_open: egui::TextureHandle,
    views: egui::TextureHandle,
    pinned: egui::TextureHandle,
    replies: egui::TextureHandle,
    reply: egui::TextureHandle,
    quote: egui::TextureHandle,
    edit: egui::TextureHandle,
    save: egui::TextureHandle,
    cancel: egui::TextureHandle,
    down_shadow: egui::TextureHandle,
    down_circle: egui::TextureHandle,
    down_arrow: egui::TextureHandle,
    grouped_play: egui::TextureHandle,
    edited: egui::TextureHandle,
    deleted: egui::TextureHandle,
    map_pin: egui::TextureHandle,
    map_pin_inner: egui::TextureHandle,
}

fn chat_icons(ctx: &egui::Context) -> ChatIcons {
    let id = egui::Id::unique(("chat-area-icons", ctx.pixels_per_point() > 1.0));
    if let Some(icons) = ctx.data(|data| data.get_temp::<ChatIcons>(id)) {
        return icons;
    }
    macro_rules! icon {
        ($name:literal, $path:literal) => {
            crate::ui::assets::load_mask_for_dpr(
                ctx,
                $name,
                include_bytes!(concat!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                    $path,
                    ".png"
                )),
                include_bytes!(concat!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                    $path,
                    "@2x.png"
                )),
            )
        };
    }
    let icons = ChatIcons {
        silent: icon!("chat-input-silent", "chat/input_silent"),
        silent_on: icon!("chat-input-silent-on", "chat/input_silent_on"),
        fast_share: icon!("chat-fast-share", "fast_share"),
        go_to_original: icon!("chat-go-to-original", "filled_go_to_message"),
        comments: icon!("chat-history-comments", "history_comments"),
        comments_open: icon!("chat-history-comments-open", "history_comments_open"),
        views: icon!("chat-history-views", "history_views"),
        pinned: icon!("chat-history-pin", "history_pin"),
        replies: icon!("chat-history-replies", "history_replies"),
        link: icon!("chat-input-link","chat/input_link_settings"),
        reply: icon!("chat-input-reply", "chat/input_reply_settings"),
        quote: icon!("chat-input-quote", "chat/input_reply_quote"),
        edit: icon!("chat-input-edit", "chat/input_edit"),
        save: icon!("chat-input-save", "chat/input_save"),
        cancel: icon!("chat-box-close", "menu/cancel"),
        down_shadow: icon!("chat-down-shadow", "history_down_shadow"),
        down_circle: icon!("chat-down-circle", "history_down_circle"),
        down_arrow: icon!("chat-down-arrow", "history_down_arrow"),
        grouped_play: icon!("chat-grouped-play", "history_file_play"),
        edited: icon!("chat-ayu-edited", "ayu/edited"),
        deleted: icon!("chat-ayu-trash-bin", "ayu/trash_bin"),
        map_pin: icon!("chat-map-pin", "map_point"),
        map_pin_inner: icon!("chat-map-pin-inner", "map_point_inner"),
    };
    ctx.data_mut(|data| data.insert_temp(id, icons.clone()));
    icons
}

fn sender_name_color(app: &RAyugramApp, chat: &Chat, message: &Message) -> Color32 {
    author::color(app, chat, message, false)
}

fn is_channel(chat: &Chat) -> bool {
    chat.kind == ChatKind::Channel
}

// upstream themes/night: `historyStatusFgActive: windowActiveTextFg #6ab3f3`,
// `dialogsVerifiedIconBg #6ab3f3`, `dialogsVerifiedIconFg #17212b`.

/// Russian plural picker used by the upstream `*_count` lang keys.
pub(super) fn plural_ru<'a>(value: i32, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    let absolute = value.unsigned_abs() % 100;
    if (11..=14).contains(&absolute) {
        return many;
    }
    match absolute % 10 {
        1 => one,
        2..=4 => few,
        _ => many,
    }
}

fn subscribers_label(count: i32) -> String {
    format!(
        "{} {}",
        decimal_count(count),
        plural_ru(count, "подписчик", "подписчика", "подписчиков")
    )
}

pub(super) fn members_label(count: i32) -> String {
    format!(
        "{} {}",
        decimal_count(count),
        plural_ru(count, "участник", "участника", "участников")
    )
}

pub(super) fn decimal_count(count: impl Into<i64>) -> String {
    let digits = count.into().to_string();
    let mut formatted = String::with_capacity(digits.len() + 4);
    for (index, digit) in digits.bytes().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            formatted.push('\u{a0}');
        }
        formatted.push(char::from(digit));
    }
    formatted
}

pub(super) fn bot_status(users: Option<i32>) -> (String, bool) {
    let text = users.filter(|&n| n > 0).map(|n| {
        let word = plural_ru(n, "пользователь", "пользователя", "пользователей");
        format!("{} {word} в месяц", decimal_count(n))
    });
    (text.unwrap_or_else(|| "бот".into()), false)
}

/// PeerListRow::refreshStatus uses a compact type label for megagroups
/// and broadcast channels. Only basic groups show a member count.
pub(super) fn peer_list_status(chat: &Chat) -> (String, bool) {
    match chat.kind {
        _ if chat.community => ("сообщество".into(), false),
        ChatKind::Channel => ("канал".into(), false),
        ChatKind::Group if chat.id < -1_000_000_000_000 => ("группа".into(), false),
        ChatKind::Private if chat.id == 777000 => ("служебные уведомления".into(), false),
        ChatKind::Private if !chat.bot && chat.presence.is_none() => (String::new(), false),
        _ => chat_status(chat),
    }
}

/// upstream `TopBarWidget::updateOnlineDisplay` status line.
pub(crate) fn chat_status(chat: &Chat) -> (String, bool) {
    match chat.kind {
        ChatKind::Channel => chat
            .members_count
            .filter(|count| *count > 0)
            .map(|count| (subscribers_label(count), false))
            .unwrap_or_else(|| (chat.kind.subtitle().to_owned(), false)),
        ChatKind::Group => chat
            .members_count
            .filter(|count| *count > 0)
            .map(|count| (members_label(count), false))
            .unwrap_or_else(|| (chat.kind.subtitle().to_owned(), false)),
        ChatKind::Private if chat.bot => bot_status(chat.members_count),
        ChatKind::Private => chat.presence.as_ref()
            .and_then(|p| crate::telegram::profile::presence_text(p, chrono::Local::now()))
            .unwrap_or_else(|| (chat.kind.subtitle().to_owned(), false)),
        ChatKind::Archive => (chat.kind.subtitle().to_owned(), false),
        ChatKind::Saved => (String::new(), false),
    }
}

pub type AttachCallback = fn(&mut RAyugramApp, i64);

#[derive(Clone, Copy, Default)]
pub struct AttachCallbacks {
    pub photo: Option<AttachCallback>,
    pub document: Option<AttachCallback>,
}

enum MainAction {
    Sticker(sticker::Action),
    OpenCall(i64,i32),
    Bot(bot_keyboard::Action),
    Extra(super::extras::Action),
    OpenMiniApp(i64, String),
    DialogQuick(crate::telegram::dialog_quick::Request),
    OpenStories(i64),
    LinkedCommunity { id: i64, member: i64 },
    Select(i64),
    SelectDirectTopic(i64, i64),
    SelectForumTopic(i64, i32),
    PreloadChannel(i64),
    LoadNextTopics,
    OpenForumMessage(i64, i32, i32),
    LoadForumBadge(crate::telegram::stickers::Item),
    VisibleInlineEmoji(i64),
    VisibleLargeEmoji(i64),
    OpenComments(i64, i32),
    VotePoll(i64, i32, Vec<Vec<u8>>),
    OpenPollResults(i64, i32),
    Statistics(i64, i32),
    AddPollAnswer(i64, i32, String),
    Checklist(i64, i32, crate::telegram::history_menu::ChecklistChange),
    OpenMessage(i64, i32),
    OpenSavedOriginal(i64, i32),
    FollowReply { chat: i64, origin: i32, target: i32 },
    PassedReply(i64, i32),
    ReturnToReply(i64, i32),
    OpenPinnedOriginal(i64, i32),
    LoadPins(i64, Option<bool>),
    OpenTextLink(super::rich_text::TextLink),
    OpenAuthor(i64),
    AuthorStatus(i64, Option<String>),
    OpenReactionProfile(i64),
    OpenMedia(i64, i32),
    HiddenAuthor,
    PlayVoice((i64,i32),super::voice::player::Action),
    #[cfg(windows)]
    RoundNote((i64,i32),super::voice::round::Action),
    VoiceTrials,
    Transcribe((i64,i32),i32),
    Attach(i64),
    AttachForm(Box<Chat>,super::channel_settings::Mode),
    AttachArticle(i64),
    AttachPhoto(i64, AttachCallback),
    AttachDocument(i64, AttachCallback),
    SelectFilter(i32),
    LoadMoreChats,
    LoadOlder(i64),
    LoadNewer(i64),
    JumpLatest(i64),
    LoadMedia(i64, i32, i64),
    DownloadMedia(i64, i32, i64),
    LocalFile(i64, i32, i64, files::Operation),
    SaveAs(i64, i32, i64),
    TouchMedia(i64, i32),
    #[cfg(windows)]
    InlineVideo(super::auto_download::Visible),
    Send(i64, String),
    Translate(i64, i32),
    TranslateVisible(i64, Vec<(i32,Option<i64>)>),
    Reply(i64, i32),
    ReplyWith(i64,i32,Option<crate::telegram::reply::Quote>,bool),
    ReplyOptions,
    TranslatePart(i64,i32,crate::text::entities::TextWithEntities),
    TagInfo,
    SearchTag(crate::reactions::model::ReactionId),
    Edit(i64, i32),
    Revisions(i64, i32),
    Forward(i64, i32),
    SendForward(i64, String),
    CancelForward(i64),
    Pin(i64, i32),
    Delete(i64, i32),
    DeleteSet(i64,Vec<i32>),
    UnpinSelected(i64),
    ForwardSet(i64,Vec<i32>),
    Reaction(i64, i32, crate::reactions::model::ReactionId),
    QuickStar(i64, i32),
    MakeFavorite(crate::reactions::model::ReactionId),
    PollReactions(i64, Vec<i32>, std::time::Instant),
    OpenReactionPicker(super::emoji_panel::ReactionPicker),
    CopyMessageLink(i64, i32, bool),
    ReadUntil(i64, i32, bool),
    ReportMessage(i64, Vec<i32>),
    LoadReply(i64, i32),
    Giveaway((i64,i32),crate::telegram::giveaway::Request),
    CancelCompose,
    ReadLocal,
    ReadServer,
    SignOut,
}

impl MainAction {
    fn reply_link(chat: i64, origin: i32, peer: i64, target: i32) -> Self {
        if chat == peer && origin > 0 && target > 0 && target != origin {
            Self::FollowReply { chat, origin, target }
        } else {
            Self::OpenSavedOriginal(peer, target)
        }
    }
}

/// The decoder and emoji caches belong to the session. Update their sets
/// once, after *all* open windows have contributed the visible items.
#[derive(Default)]
pub(crate) struct FrameMedia {
    large: Vec<i64>,
    inline: Vec<i64>,
    #[cfg(windows)]
    playing: Vec<super::auto_download::Visible>,
}

pub fn show_main_with_attach_callbacks(
    app: &mut RAyugramApp,
    root: &mut egui::Ui,
    attach_callbacks: AttachCallbacks,
) {
    let mut visible = FrameMedia::default();
    app.visible_media.clear();
    if let Some(rect)=super::desktop_themes::split(root,app) {
        let mut chat=root.new_child(egui::UiBuilder::new().max_rect(rect));
        chat.shrink_clip_rect(rect);
        show_chat_pane(app,&mut chat,&mut visible,attach_callbacks);
    }else{
        show_chat_pane(app, root, &mut visible, attach_callbacks);
    }
    super::desktop_themes::overlay(root,app);
    app.show_chat_windows(root, &mut visible);
    #[cfg(windows)]
    super::auto_download::Playback::update(app, root.ctx(), visible.playing);
    custom_emoji::visible(root.ctx(), app, visible.large);
    visible.inline.extend(super::peer_info::take_member_documents(root.ctx()));
    visible.inline.extend(reply::take_log_patterns(root.ctx()));
    visible.inline.extend(super::rich_text::folder::take_visible(root.ctx()));
    app.emoji_panel.media.update_inline_previews(root.ctx(), visible.inline);
    app.emoji_panel.media.end_preview_frame();
    for command in std::mem::take(&mut app.emoji_panel.media.commands) {
        app.send(command);
    }
    app.trim_media();
}

pub(crate) fn has_split_list(app: &RAyugramApp) -> bool {
    let width = app.context.content_rect().width();
    let rail = if app.in_chat_window() { 0. } else { dialog_list::rail_width(app, width) };
    (!app.in_chat_window() || app.in_archive_window()) && !super::window::one_column(width - rail)
}

pub(crate) fn show_chat_pane(
    app: &mut RAyugramApp,
    root: &mut egui::Ui,
    visible: &mut FrameMedia,
    attach_callbacks: AttachCallbacks,
) {
    let separate = app.in_chat_window();
    files::refresh(app);
    let single_peer = separate && !app.in_archive_window();
    // Capture the owner before a popup or a modal handles Escape. Their
    // closing frame still belongs to them even when they leave the key unread.
    let preview = super::emoji_panel::reaction_preview::capture(root, app);
    let escape = history_escape(root, app);
    let mut plain_history = None;
    super::spoiler::sync(root.ctx(), app);
    super::emoji_panel::input::begin(root,app);
    if !app.chat_search_active {
        app.channel_tools.search = Default::default();
    }
    if !separate { super::extras::tick(root, app); }
    super::send_confirmation::show(root, app);
    // Keep the original window painted behind the transparent Media Viewer.
    let mut body =
        root.new_child(egui::UiBuilder::new().max_rect(root.available_rect_before_wrap()));
    if preview || crate::ui::stories::is_open(app) || super::media_view::is_modal(app) {
        body.visuals_mut().disabled_alpha = 1.;
        body.disable();
    } else if !app.forwarding.selecting() && !app.emoji_panel.manager.input(&body) {
        super::emoji_panel::close_reaction_picker_on_escape(&body, &mut app.emoji_panel);
        super::fragment::sync(&body,app);
        selection::sync(&body,app);
        crate::ui::shortcuts::dispatch(&body, app);
    }
    let root = &mut body;
    let mut action = Vec::new();
    if !separate {
        // Dialogs::Widget::searchMessages leaves the archive when a new
        // search is scoped to a peer rather than to the folder itself.
        if app.show_archive && app.chat_search_active && app.chat_search.is_empty() && has_split_list(app)
            && app.selected_chat.is_some() && app.channel_tools.discussion.is_none()
        {
            app.show_archive = false;
            app.archive_panel.search = None;
            app.archive_panel.focus_search = false;
            app.filter_dirty = true;
        }
        app.rebuild_filter();
    }
    let rail_width = if separate {0.} else {dialog_list::rail_width(app, root.available_width())};
    let body_width = (root.available_width() - rail_width).max(1.0);
    let one_column = single_peer || crate::ui::window::one_column(body_width);
    let journal = super::channel_tools::log_chat(app);
    let selected = app.selected_chat.and_then(|id| {
        app.chats
            .iter()
            .chain(&app.archived_chats)
            .find(|chat| chat.id == id)
            .cloned()
    });
    let forum_tabs = selected.as_ref().is_some_and(|chat| {
        app.forum.in_topics(chat.id)
            && !chat.community
            && super::channel_tools::menu_rights(app, chat.id).is_some_and(|rights| rights.forum_tabs)
    });
    let hidden_topic = app.forum.sidebar_hidden && app.forum.selected.is_some();
    let side_forum = (!one_column && !app.chat_search_active && !hidden_topic)
        .then_some(app.forum.chat).flatten()
        .and_then(|id| app.chats.iter().chain(&app.archived_chats).find(|chat| chat.id == id))
        .filter(|chat| chat.community
            || !super::channel_tools::menu_rights(app, chat.id).is_some_and(|rights| rights.forum_tabs))
        .cloned();
    let now = std::time::Instant::now();
    if !separate && app.show_menu && !app.menu_animation.is_visible()
        && !app.ayu.streamer_mode && app.profile.is_none() && app.worker.is_some()
    {
        app.request_profile();
    }
    if !separate {
        app.menu_animation.set_visible(app.show_menu, now);
        app.settings_animation.set_visible(app.show_settings, now);
        app.menu_animation.update(root.ctx(), now);
        app.settings_animation.update(root.ctx(), now);
    }

    #[cfg(windows)]
    let float_bounds = root.available_rect_before_wrap();
    if rail_width > 0.0 {
        dialog_list::navigation_rail(root, app, &mut action);
    }

    let show_list = !single_peer && (!one_column || (selected.is_none() && journal.is_none()));
    let selector_target = if journal.is_some() {
        None
    } else if let Some(thread) = app.channel_tools.discussion.as_ref() {
        thread.target.as_ref().filter(|t| t.writable && !app.chat_search_active)
            .and_then(|_| thread.chat()).map(|chat| chat.id)
    } else {
        selected.as_ref().filter(|chat| {
            app.can_publish(chat) && !app.channel_tools.pins.active(chat.id) && !super::channel_tools::welcoming(app,chat.id)
                && !chat.community && (!chat.direct_messages || app.direct_topics.denied || matches!(app.composer_direct(chat.id),Ok(Some(_))))
                && !(app.forum.in_topics(chat.id) && app.forum.selected.is_none())
                && !(chat.kind == ChatKind::Saved && app.saved.open && app.saved.side)
        }).map(|chat| chat.id)
    };
    super::emoji_panel::layout(root.ctx(), app, body_width, selector_target.is_some());
    let mut settings_left = root.available_rect_before_wrap().left();
    if let Some(chat) = &side_forum {
        use super::window::{COLUMN_MIN_WIDTH_LEFT, COLUMN_MIN_WIDTH_MAIN};
        let third = if app.emoji_panel.docked || app.profile_side.visible { super::window::COLUMN_MIN_WIDTH_THIRD } else { 0. };
        let max_width = (body_width - COLUMN_MIN_WIDTH_MAIN - third).max(COLUMN_MIN_WIDTH_LEFT);
        let width = (app.emoji_panel.split_basis(body_width) * app.dialogs_width_ratio())
            .round().clamp(COLUMN_MIN_WIDTH_LEFT, max_width);
        settings_left = super::forum::sidebar(root, app, chat, width);
    } else if show_list {
        root.ctx().animate_bool_with_time(egui::Id::unique("forum-chat-rail-fade"), false, 0.0);
        if one_column && !separate { super::history_menu::export::bar::show(root, app, true); }
        let panel = dialog_list::show(
            root,
            app,
            &mut action,
            body_width,
            one_column,
            rail_width > 0.0,
        );
        settings_left = panel.response.rect.right();
    }

    let saved_side = selected
        .as_ref()
        .is_some_and(|chat| chat.kind == ChatKind::Saved)
        && app.saved.open
        && app.saved.side
        && root.available_width()
            >= super::window::COLUMN_MIN_WIDTH_MAIN + super::window::COLUMN_MIN_WIDTH_THIRD;
    if saved_side {
        egui::Panel::right("saved-sources-pane")
            .exact_size(super::window::COLUMN_MIN_WIDTH_THIRD)
            .resizable(false)
            .frame(egui::Frame::new().fill(palette_color("windowBg")))
            .show(root, |ui| {
                super::saved::show(ui, app, app.account.id);
            });
    }
    if let Some(chat_id) = selector_target
        && app.emoji_panel.docked && !saved_side
    {
        egui::Panel::right("composer-emoji-pane").exact_size(super::window::COLUMN_MIN_WIDTH_THIRD)
            .resizable(false).show_separator_line(false)
            .frame(egui::Frame::new().fill(palette_color("emojiPanBg")))
            .show(root, |ui| super::emoji_panel::dock(ui, app, chat_id));
    }
    if let Some(chat) = selected.as_ref().filter(|_| !saved_side) {
        if std::mem::take(&mut app.profile_side.fallback) {
            if let Some(sender) = app.direct_topics.sender(chat.id) {
                super::direct_topics::profile(app, sender.id);
            } else {
                super::peer_info::open(app, chat.id);
            }
        }
        if app.profile_side.visible {
            egui::Panel::right("profile-third-section")
                .exact_size(super::window::COLUMN_MIN_WIDTH_THIRD)
                .resizable(false)
                .show_separator_line(false)
                .frame(egui::Frame::new().fill(palette_color("windowBg")))
                .show(root, |ui| super::peer_info::show_side(ui, app, chat));
        }
    }
    if !separate {
        super::appearance::observe_history_width(root);
    }
    #[cfg(windows)]
    let float_center = root.available_rect_before_wrap();
    if !one_column || selected.is_some() || journal.is_some() {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(palette_color("sideBarBg")))
            .show(root, |ui| {
                super::calls::bar(ui,app);
                super::extras::music::bar(ui,app);
                if !separate { super::history_menu::export::bar::show(ui, app, false); }
                if let Some(peer) = &journal
                    && app.channel_tools.log_open()
                    && super::channel_tools::section(ui, app, peer) {
                    return;
                }
                if let Some(mut chat) = selected {
                    if app.selected_chat != Some(chat.id) { return; }
                    if scheduled::show(ui,app,&chat,attach_callbacks,&mut action){return;}
                    app.ensure_revision_index(chat.id);
                    if let Some(thread) = app.channel_tools.discussion.as_ref()
                        && thread.source.0 == chat.id
                        && let Some(group) = thread.chat()
                    {
                        app.ensure_revision_index(group.id);
                    }
                    if discussion_section(ui, app, &chat, attach_callbacks, &mut action) {
                        return;
                    }
                    if super::channel_tools::section(ui, app, &chat) {
                        return;
                    }
                    if pinned::show(ui, app, &chat, &mut action) { return; }
                    if chat.community {
                        if one_column { super::forum::topics(ui, app, &chat); }
                        else { super::forum::community_info(ui, app, &chat); }
                        return;
                    }
                    if !saved_side && crate::ui::saved::show(ui, app, chat.id) {
                        return;
                    }
                    super::direct_topics::ensure(app, &chat);
                    super::channel_tools::ensure_details(app, &chat);
                    if app.forum.in_topics(chat.id) && app.forum.selected.is_none() {
                        if forum_tabs {
                            super::forum::tabs(ui, app, &chat);
                            empty_chat(ui, app);
                        } else if one_column || app.chat_search_active {
                            super::forum::topics(ui, app, &chat);
                        } else {
                            empty_chat(ui, app);
                        }
                        return;
                    }
                    let in_topic = app.forum.topic_id(chat.id).is_some();
                    if in_topic && let Some(topic) = &app.forum.current {
                        chat.title.clone_from(&topic.title);
                    }
                    let discussion_back = app.channel_tools.discussion_back.is_some_and(|(group, _, _)| group == chat.id);
                    if single_peer && app.chat_search_active {
                        embedded_search::show(ui, app, &chat, &mut action);
                        return;
                    }
                    chat_header(ui, app, &chat, one_column || discussion_back);
                    if app.selected_chat != Some(chat.id) { return; }
                    if forum_tabs {
                        super::forum::tabs(ui, app, &chat);
                    }
                    if app.forum.chat == Some(chat.id) && app.forum.all && side_forum.is_none() {
                        super::forum::back_to_topics(ui, app, chat.id);
                    }
                    if one_column && app.chat_search_active {
                        if separate {
                            ui.ctx().request_repaint();
                            messages(ui, app, &chat, &mut action);
                        } else {
                            peer_search::show(ui, app, &chat, &mut action, false);
                        }
                        return;
                    }
                    let before_bars = ui.available_rect_before_wrap().top();
                    if !chat.forum && !in_topic {
                        super::calls::live::show(ui, app, &chat);
                    }
                    let closed_topic = in_topic && super::forum::closed_bar(ui, app, chat.id);
                    if !in_topic { pins::show(ui, app, &chat); }
                    // PlainShadow sits on the first row of the next widget.
                    // An adjacent pin paints the call's shadow at its own top.
                    let after_bars = ui.available_rect_before_wrap();
                    let direct_inbox = chat.direct_messages && !app.direct_topics.denied;
                    let tab_position = super::direct_topics::position(app, &chat);
                    if tab_position == Some(super::direct_topics::Position::Top) {
                        super::direct_topics::show(
                            ui,
                            app,
                            &chat,
                            super::direct_topics::Position::Top,
                        );
                    }
                    crate::ui::translation::bar(ui, app, chat.id,chat.auto_translation);
                    if !in_topic && app.forum.chat.is_none() {
                        plain_history = Some(chat.id);
                    }
                    let has_target = !direct_inbox || matches!(app.composer_direct(chat.id),Ok(Some(_)));
                    if super::message_report::selection_bar(ui, app, chat.id) || closed_topic || super::saved_appearance::bar(ui, app, &chat) {
                        // The theme chooser occupies the compose panel while it is open.
                    } else if direct_inbox && !has_target {
                        super::direct_topics::waiting_for_recipient(ui, chat.id);
                    } else if app.can_publish(&chat) {
                        composer(
                            ui,
                            app,
                            &chat,
                            attach_callbacks,
                            &mut action,
                        );
                    } else {
                        channel_bottom_button(ui, app, &chat);
                    }
                    if let Some(position) = tab_position
                        && position != super::direct_topics::Position::Top
                    {
                        super::direct_topics::show(ui, app, &chat, position);
                    }
                    messages(ui, app, &chat, &mut action);
                    if after_bars.top() > before_bars {
                        ui.painter().hline(after_bars.x_range(), after_bars.top() + 0.5,
                            egui::Stroke::new(1., palette_color("shadowFg")));
                    }
                } else {
                    empty_chat(ui, app);
                }
            });
    }
    #[cfg(windows)]
    if app.voice.round.is_some() && super::voice::player::show_float(app, root.ctx()) {
        notes::floating::show(root,app,float_bounds,float_center,settings_left,rail_width);
    }
    if !separate {
    match crate::ui::show_main_menu(app, root) {
        Some(crate::ui::DrawerAction::SelectChat(chat_id)) => {
            action.push(MainAction::Select(chat_id));
        }
        Some(crate::ui::DrawerAction::ReadLocal) => action.push(MainAction::ReadLocal),
        Some(crate::ui::DrawerAction::ReadServer) => action.push(MainAction::ReadServer),
        None => {}
    }

    if let Some((chat_id, message_id)) = crate::ui::call_log::show(root, app) {
        action.push(if message_id>0 { MainAction::OpenMessage(chat_id, message_id) } else { MainAction::Select(chat_id) });
    }
    if app.show_logout {
        let mut open = true;
        let mut cancel = false;
        egui::Window::new("Выход из аккаунта")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(root.ctx(), |ui| {
                ui.set_width(350.0);
                ui.label("Завершить эту Telegram-сессию на RAyugram?");
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Локальная история в приложении будет очищена. Сам аккаунт и сообщения в Telegram останутся без изменений.")
                        .color(palette_color("windowSubTextFg"))
                        .size(13.0),
                );
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if ui.button("Отмена").clicked() {
                        cancel = true;
                    }
                    if ui
                        .button(RichText::new("Выйти").color(palette_color("dialogsDraftFg")))
                        .clicked()
                    {
                        action.push(MainAction::SignOut);
                    }
                });
            });
        app.show_logout = open && !cancel;
    }

    if app.show_read_all {
        let mut open = true;
        let mut cancel = false;
        let mut confirm = false;
        egui::Window::new("Прочитать все чаты")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(root.ctx(), |ui| {
                ui.set_width(350.0);
                ui.label("Отметить все загруженные чаты прочитанными на сервере Telegram?");
                ui.add_space(8.0);
                ui.label(
                    RichText::new(
                        "Это отправит подтверждения прочтения, даже если включён Ghost mode.",
                    )
                    .color(palette_color("windowSubTextFg"))
                    .size(13.0),
                );
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if ui.button("Отмена").clicked() {
                        cancel = true;
                    }
                    if ui.button("Прочитать все").clicked() {
                        confirm = true;
                    }
                });
            });
        app.show_read_all = open && !cancel;
        if confirm {
            app.show_read_all = false;
            app.mark_all_chats_read();
        }
    }

    crate::ui::directory::dialog(root, app);
    }
    crate::ui::translation::dialog(root, app);
    super::forum::dialog(root, app);

    preview::show(root, app, &mut action);

    let mut inline_emoji = Vec::new();
    let mut large_emoji = Vec::new();
    #[cfg(windows)]
    let mut playing = Vec::new();
    for action in action {
        match action {
            MainAction::OpenStories(id) => crate::ui::stories::open(app, id),
            MainAction::LinkedCommunity { id, member } => app.open_peer_link(
                crate::telegram::directory::PeerTarget::Community { id, member },
                crate::telegram::directory::Destination::Profile,
            ),
            MainAction::Select(chat_id) => app.select_chat(chat_id),
            MainAction::SelectDirectTopic(chat, topic) => {
                app.open_direct_preview(chat, topic)
            }
            MainAction::SelectForumTopic(chat, topic) => app.select_forum_topic(chat, topic),
            MainAction::PreloadChannel(chat) => app.preload_next_channel(chat),
            MainAction::LoadNextTopics => app.load_forum(true),
            MainAction::OpenForumMessage(chat, topic, message) => {
                app.open_forum_message(chat, topic, message);
            }
            MainAction::Sticker(command) => command.apply(app),
            MainAction::LoadForumBadge(icon) => {
                app.emoji_panel.media.request_preview(&icon);
                for command in std::mem::take(&mut app.emoji_panel.media.commands) {
                    app.send(command);
                }
            }
            MainAction::VisibleInlineEmoji(id) => inline_emoji.push(id),
            MainAction::VisibleLargeEmoji(id) => large_emoji.push(id),
            MainAction::OpenComments(chat, post) => {
                super::channel_tools::open(app, chat, super::channel_tools::Mode::Comments(post));
            }
            MainAction::VotePoll(chat, message, options) => app.vote_poll(chat, message, options),
            MainAction::Statistics(chat, message) => {
                super::channel_tools::statistics::open(app, chat, message);
            }
            MainAction::OpenPollResults(chat, message) => {
                super::channel_tools::open(
                    app,
                    chat,
                    super::channel_tools::Mode::PollResults(message),
                );
            }
            MainAction::AddPollAnswer(chat, message, text) => {
                app.add_poll_answer(chat, message, text)
            }
            MainAction::Checklist(chat, message, change) => super::history_menu::send(
                app,
                chat,
                crate::telegram::history_menu::Request::Checklist { message, change },
            ),
            MainAction::OpenMessage(chat_id, message_id) => {
                app.open_search_message(chat_id, message_id);
            }
            MainAction::PlayVoice(key, super::voice::player::Action::Toggle) => app.play_voice(key.0, key.1),
            MainAction::PlayVoice(key, op) => super::voice::player::seek(app, key, op),
            #[cfg(windows)]
            MainAction::RoundNote(key,op) => super::voice::round::perform(app,key,op),
            MainAction::VoiceTrials => super::voice::notes::trials(app),
            MainAction::Transcribe(key,level) => super::voice::notes::toggle(app,key,level),
            MainAction::Attach(chat_id) => super::send_files::choose(app,chat_id,None),
            MainAction::AttachForm(chat,mode) => super::channel_settings::open(app,&chat,mode),
            MainAction::AttachArticle(chat) => {
                if super::article::from_attachment_menu(app, chat) {
                    super::article::shortcut(app);
                }
            }
            MainAction::AttachPhoto(chat_id, callback)
            | MainAction::AttachDocument(chat_id, callback) => callback(app, chat_id),
            MainAction::SelectFilter(id) => app.select_filter(id),
            MainAction::OpenMiniApp(id, title) => bot_keyboard::open_main(app, id, title),
            MainAction::DialogQuick(req) => crate::ui::dialog_quick::dispatch(app, req),
            MainAction::LoadMoreChats => app.load_more_chats(),
            MainAction::LoadPins(chat, edge) if pins::active(app, chat) => match edge {
                Some(newer) => pins::page(app, chat, newer),
                None => pins::latest(app, chat),
            },
            MainAction::LoadPins(..) => {},
            MainAction::OpenPinnedOriginal(chat, message) => pins::original(app, chat, message),
            MainAction::LoadOlder(chat_id) => app.load_older(chat_id),
            MainAction::LoadNewer(chat_id) => app.load_newer(chat_id),
            MainAction::JumpLatest(chat_id) => app.jump_to_latest_history(chat_id),
            MainAction::LoadMedia(chat_id, message_id, media_id) => {
                app.load_media(chat_id, message_id, media_id)
            }
            MainAction::OpenMedia(chat, message) => super::media_view::open_history(app, chat, message),
            MainAction::LocalFile(chat,message,media,op)=>files::local(app,chat,message,media,op),
            MainAction::DownloadMedia(chat_id, message_id, media_id) => {
                app.download_media(chat_id, message_id, media_id);
            }
            MainAction::SaveAs(chat, message, media) => {
                if !app.ayu.streamer_mode && app.message(chat, message).is_some_and(|m|
                    !m.local_deleted && m.preview_media_id() == Some(media) && app.allows_copy(chat, m)) {
                    app.download_media_with_dialog(chat, message, media, true);
                }
            }
            MainAction::TouchMedia(chat_id, message_id) => {
                app.touch_media((chat_id, message_id));
            }
            #[cfg(windows)]
            MainAction::InlineVideo(item) => playing.push(item),
            MainAction::Send(chat_id, text) => app.send_message(chat_id, text),
            MainAction::Translate(chat, id) => crate::ui::translation::open_message(app, chat, id),
            MainAction::TranslateVisible(chat, ids) => {
                crate::ui::translation::tracker::observe(root.ctx(),app,chat,ids)
            }
            MainAction::OpenCall(chat,id) => call::open(app,chat,id),
            MainAction::Bot(a) => bot_keyboard::apply(app, a),
            MainAction::Extra(action) => super::extras::apply(app, action),
            MainAction::ReplyWith(chat,id,quote,other)=>{
                super::fragment::clear(root.ctx());
                if let Some(message)=app.message(chat,id).cloned(){
                    if other{
                        super::forwarding::reply_in_another(app,chat,message,quote);
                    }else{
                        app.reply_with(chat,chat,message,quote);
                        root.memory_mut(|m|m.request_focus(compose_field_id(chat)));
                    }
                }
            }
            MainAction::ReplyOptions=>quote::open(app),
            MainAction::TranslatePart(chat,id,part)=>super::translation::open_selection(app,chat,id,part),
            MainAction::TagInfo=>app.open_settings(super::SettingsPage::Premium),
            MainAction::SearchTag(tag)=>tags::search(root.ctx(),app,tag),
            MainAction::Reply(chat_id, message_id) => {
                app.begin_reply(chat_id, message_id);
                if app.compose_message.is_some() {
                    root.memory_mut(|memory| memory.request_focus(compose_field_id(chat_id)));
                }
            }
            MainAction::Edit(chat_id, message_id) => app.begin_edit(chat_id, message_id),
            MainAction::Revisions(chat, id) => super::channel_tools::log::revisions::open(app, chat, id),
            MainAction::Forward(chat_id,message_id)=>{
                if let Some(message)=app.message(chat_id,message_id).cloned(){
                    super::forwarding::from_message(app,chat_id,&message);
                }
            }
            MainAction::CancelForward(chat)=>super::forwarding::cancel(app,chat),
            MainAction::SendForward(chat,comment)=>super::forwarding::send_draft(app,chat,comment),
            MainAction::FollowReply { chat, origin, target } => {
                app.follow_reply(chat, origin, target);
                reply_scroll::Slide::mark(app, chat, target);
            }
            MainAction::PassedReply(chat, origin) => app.passed_reply(chat, origin),
            MainAction::ReturnToReply(chat, origin) => {
                if app.reply_return(chat) == Some(origin) {
                    app.jump_to_search_message(chat, origin);
                    reply_scroll::Slide::mark(app, chat, origin);
                }
            }
            MainAction::OpenSavedOriginal(chat_id, message_id) => {
                app.open_saved_original(chat_id, message_id);
            }
            MainAction::OpenTextLink(link) => {
                link.open(app);
            }
            MainAction::AuthorStatus(chat,slug) => super::peer_info::author_status(app,chat,slug),
            MainAction::OpenAuthor(id) => app.open_peer_link(
                crate::telegram::directory::PeerTarget::Id(id),
                crate::telegram::directory::Destination::Author,
            ),
            MainAction::OpenReactionProfile(id) => app.open_peer_link(
                crate::telegram::directory::PeerTarget::Id(id),
                crate::telegram::directory::Destination::Profile,
            ),
            MainAction::HiddenAuthor => {
                app.status_notice = Some(("Пользователь скрыл ссылку на свой профиль".into(), std::time::Instant::now()));
            }
            MainAction::Pin(chat_id, message_id) => pins::request_pin(app, chat_id, message_id),
            MainAction::Delete(chat,id)=>deletion::open(app,chat,&[id]),
            MainAction::DeleteSet(chat,ids)=>deletion::open(app,chat,&ids),
            MainAction::UnpinSelected(chat) => pins::ask_selected(app, chat),
            MainAction::ForwardSet(chat,ids)=>super::forwarding::from_selection(app,chat,&ids),
            MainAction::MakeFavorite(id) => super::emoji_panel::favorites::set_primary(app,id),
            MainAction::QuickStar(chat_id, message_id) => {
                super::channel_tools::paid::open(app,(chat_id,message_id),true);
            }
            MainAction::Reaction(chat_id, message_id, reaction) => {
                app.toggle_reaction(chat_id, message_id, reaction)
            }
            MainAction::PollReactions(chat_id, ids, now) => app.poll_reactions(chat_id, ids, now),
            MainAction::OpenReactionPicker(picker) => {
                super::emoji_panel::open_reaction_picker(&mut app.emoji_panel, picker);
            }
            MainAction::CopyMessageLink(chat, message, thread) => {
                app.send(crate::telegram::Command::MessageLink { chat, message, thread });
            }
            MainAction::ReadUntil(chat, message, contents) => {
                if let Some(target) = app.discussion(chat).and_then(|discussion| discussion.target.as_ref()) {
                    app.send(crate::telegram::Command::ReadForumTopic { chat, topic: target.root, message });
                } else {
                    app.send(crate::telegram::Command::ReadUntil { chat, message, contents });
                }
            }
            MainAction::ReportMessage(chat, message) => super::message_report::open(app, chat, message),
            MainAction::LoadReply(chat_id, message_id) => app.load_reply(chat_id, message_id),
            MainAction::Giveaway(key,request)=>giveaway::request(app,key,request),
            MainAction::CancelCompose => app.cancel_compose(),
            MainAction::ReadLocal => app.read_all_locally(),
            MainAction::ReadServer => app.show_read_all = true,
            MainAction::SignOut => app.sign_out(),
        }
    }
    super::emoji_panel::show_reaction_picker(root, app, &mut inline_emoji);
    // RCManager starts with the session. A participant list or search may be
    // displayed before Settings is ever opened, including in a detached chat.
    if app.account.id!=0 && !app.ayu.streamer_mode {
        let ctx=root.ctx().clone();
        crate::ayu::badges::request(move||{
            let viewports = ctx.input(|i|i.raw.viewports.keys().copied().collect::<Vec<_>>());
            for viewport in viewports {ctx.request_repaint_of(viewport);}
        });
    }
    if (app.show_settings || app.show_menu) && app.account.id!=0 && !app.ayu.streamer_mode {
        inline_emoji.extend(super::ayu_settings::profile_status(app));
        app.name_color.visible_documents(&mut inline_emoji);
        inline_emoji.extend(super::profile_badges::current(app).and_then(|badge|badge.document()));
    }
    if !root.input(|i| i.viewport().minimized == Some(true)) {
        visible.large.extend(large_emoji);
        visible.inline.extend(inline_emoji);
        visible.inline.extend_from_slice(app.story_view.visible_reactions());
        visible.inline.extend_from_slice(app.story_view.visible_caption());
        if app.account.id > 0 && app.selected_chat == Some(app.account.id) && !app.ayu.streamer_mode {
            visible.inline.extend_from_slice(app.saved_tags.compact_documents());
        }
        #[cfg(windows)]
        visible.playing.extend(playing);
    }
    if !separate {
        crate::ui::show_ayu_settings(app, root, settings_left);
        super::experimental::favorite::overlay(root,app);
        super::emoji_panel::favorites::overlay(root, app, &mut visible.inline);
    }
    if app.in_archive_window() || (!separate && !app.settings_animation.is_visible()) {
        crate::ui::archive_preferences::show(root.ctx(),app,false);
    }
    super::send_files::show(root,app);
    if !separate && !app.show_settings { super::settings_ayu_filters::overlay(root, app); }
    super::emoji_panel::status::overlay(root, app);
    super::profile_badges::overlay(root, app);
    if !separate { super::extras::show(root, app); }
    super::peer_info::show_overlay(root, app);
    deletion::show(root,app);
    files::warning(root,app);
    super::settings_folders::overlay(root, app);
    if !app.ayu.streamer_mode {
        visible.inline.extend(app.folder_editor.visible_title_emoji());
    }
    super::history_menu::dialog(root, app);
    super::direct_topics::confirmation(root, app);
    super::message_report::show(root, app);
    super::channel_settings::show(root, app);
    super::channel_tools::dialog(root, app);
    if !separate {
        super::settings_notifications::peer_overlay(root,app);
        super::wallpapers::show_peer(root, app);
    }
    super::emoji_panel::packs::show(root, app);
    super::forwarding::show(root,app);
    super::emoji_panel::status::undo::show(root,app);
    quote::show(root,app,&mut visible.inline);
    field::overlay(root, app);
    draft_page::options(root,app);
    planned::dialog(root,app);
    scheduled::dialogs(root,app);
    tags::editor(root, app, &mut visible.inline);
    super::emoji_panel::input::finish(root,app);
    if let Some(chat) = escape
        && plain_history == Some(chat)
        && app.selected_chat == Some(chat)
        && history_escape(root, app) == Some(chat)
        && root.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        if app.compose_message.is_some() {
            // Only an empty reply is eligible. Never discard an edit.
            app.cancel_compose();
        } else if !pins::back(app, chat) && !app.back_to_discussion(chat) {
            app.close_chat();
        }
        root.ctx().request_repaint();
    }
    if !super::stories::is_open(app) {
        if let Some(error) = app.global_error.take() {
            app.status_notice = Some((error, std::time::Instant::now()));
        }
        show_status_notice(root, app);
    }
    super::emoji_panel::reaction_preview::show(root, app, &mut visible.large);
}

// HistoryWidget::escape / MainWidget::handleHistoryBack. Search, selection,
// the editor, media and other layers take priority over closing a history.
fn history_escape(ui: &egui::Ui, app: &RAyugramApp) -> Option<i64> {
    let chat = app.selected_chat?;
    if app.channel_tools.pins.active(chat) || app.channel_tools.pins.confirming() || app.scheduled.active(chat)||super::channel_tools::welcoming(app,chat){return None;}
    if !ui.input(|i| {
        i.events.iter().any(|e| matches!(e, egui::Event::Key {
                key: egui::Key::Escape, pressed: true, repeat: false, modifiers, ..
            } if modifiers.is_none()))
            && !i.events.iter().any(|e| matches!(e, egui::Event::Ime(_)))
    }) {
        return None;
    }
    if !ui.is_enabled() || (app.in_chat_window() && !app.in_archive_window()) || app.show_settings || app.show_menu
        || app.archive_panel.search.is_some()
        || app.show_logout || app.show_read_all || app.peer_info.chat.is_some() || app.profile_side.inner_view()
        || app.language.visible() || app.connection_ui.is_some() || app.peer_qr.is_some()
        || app.saved.open || app.history_menu.appearance.is_open(chat)
        || app.chat_search_active || !app.search.is_empty() || app.global_search.request.is_some()
        || app.channel_tools.discussion.is_some() || app.message_report.is_some()
        || app.forwarding.selecting() || app.field_editor.active() || app.attachments.active()
        || app.pending_media_send.is_some() || app.voice.has_draft()
        || app.emoji_panel.open || app.emoji_panel.reaction_picker_open()
        || super::stories::is_open(app) || super::media_view::is_modal(app)
        || egui::Popup::is_any_open(ui.ctx()) || ui.memory(|m| m.top_modal_layer().is_some())
        || ui.data(|d| d.get_temp::<bool>(compose_field_id(chat).with("compose-ime")).unwrap_or(false))
    {
        return None;
    }
    match &app.compose_message {
        None => Some(chat),
        Some((id, _, ComposeMode::Reply)) if *id == chat
            && app.drafts.get(id).is_none_or(String::is_empty) => Some(chat),
        _ => None,
    }
}

pub(super) fn popup_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(palette_color("windowBg"))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(0, 4))
        .shadow(egui::epaint::Shadow {
            offset: [0, 2],
            blur: 10,
            spread: 0,
            color: Color32::from_black_alpha(68),
        })
}

// Menu::setSelected in lib_ui requests visibility of the entire row,
// including off-screen entries reached by wrapping with Up/Down.
pub(super) fn reveal_menu_focus(ui: &egui::Ui, response: &Response) {
    let clip = ui.clip_rect();
    if response.gained_focus()
        && (response.rect.top() < clip.top() || response.rect.bottom() > clip.bottom())
    {
        response.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
    }
}

pub(super) fn menu_row(
    ui: &mut egui::Ui,
    icon: Option<&egui::TextureHandle>,
    label: &str,
    color: Color32,
) -> Response {
    menu_row_with_padding(ui, icon, label, color, 17.)
}

// Open Sans in the Windows reference is measured with advances rounded
// individually to physical pixels. This affects both menu widths and the
// narrowest centred paragraph on a giveaway card.
pub(super) fn pixel_text_width(galley: &egui::Galley, pixels: f32) -> f32 {
    galley.rows.iter().map(|row| {
        row.glyphs.iter().map(|glyph| (glyph.advance_width * pixels).round()).sum::<f32>() / pixels
    }).fold(0., f32::max)
}

pub(super) fn menu_row_with_padding(
    ui: &mut egui::Ui,
    icon: Option<&egui::TextureHandle>,
    label: &str,
    color: Color32,
    right_padding: f32,
) -> Response {
    menu_line(ui, icon, label, color, right_padding, 34., icon.is_some())
}

// lib_ui/widgets.style: defaultMenu has a 33px row with 17px insets.
// menuWithIcons keeps its icon column even for a plain selection action.
pub(super) fn text_menu_row(ui: &mut egui::Ui, label: &str, icons: bool) -> Response {
    menu_line(ui, None, label, palette_color("windowFg"), 17., if icons { 34. } else { 33. }, icons)
}

fn menu_line(
    ui: &mut egui::Ui,
    icon: Option<&egui::TextureHandle>,
    label: &str,
    color: Color32,
    right_padding: f32,
    height: f32,
    icon_column: bool,
) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    reveal_menu_focus(ui, &response);
    let pressed = response.is_pointer_button_down_on();
    if pressed || response.hovered() || response.has_focus() {
        let background = if pressed {
            "windowBgRipple"
        } else {
            "windowBgOver"
        };
        ui.painter()
            .rect_filled(rect, 0.0, palette_color(background));
    }
    let attention = color == palette_color("attentionButtonFg");
    let positive = color == palette_color("boxTextFgGood");
    if let Some(icon) = icon {
        paint_icon(
            ui.painter(),
            icon,
            Rect::from_min_size(rect.min + Vec2::new(15.0, 5.0), Vec2::splat(24.0)),
            if attention || positive {
                color
            } else {
                palette_color("windowBoldFg")
            },
        );
    }
    let text_left = rect.left() + if icon_column { 54. } else { 17. };
    let font = FontId::proportional(13.0);
    let ink = if (response.hovered() || response.has_focus()) && !attention && !positive {
        palette_color("windowFgOver")
    } else {
        color
    };
    let available = (rect.right() - text_left - right_padding).max(0.);
    let mut text = ui.painter().layout_no_wrap(label.to_owned(), font.clone(), ink);
    if text.size().x > available {
        let advance = pixel_text_width(&text, ui.ctx().pixels_per_point());
        let gaps = text.rows.first().map_or(0, |row| row.glyphs.len().saturating_sub(1));
        if gaps > 0 && advance <= available && text.rows.len() == 1 {
            let mut job = (*text.job).clone();
            job.sections[0].format.extra_letter_spacing = (available - text.size().x) / gaps as f32;
            text = ui.painter().layout_job(job);
        } else {
            let label = ellipsize(ui, label, font.clone(), available);
            text = ui.painter().layout_no_wrap(label, font, ink);
        }
    }
    ui.painter().galley(
        Pos2::new(text_left, rect.center().y - text.size().y * 0.5), text, ink,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn top_bar_ripple(ui: &egui::Ui, rect: Rect, color: &'static str) {
    ui.painter().circle_filled(
        rect.min + TOP_BAR_RIPPLE_CENTER,
        TOP_BAR_BUTTON_SIZE / 2.0,
        palette_color(color),
    );
}

fn paint_top_bar_icon(
    ui: &egui::Ui,
    response: &Response,
    icon: &egui::TextureHandle,
    offset: Vec2,
    info_active: bool,
) {
    let pressed = response.is_pointer_button_down_on();
    if pressed {
        let color = if info_active {
            "lightButtonBgOver"
        } else {
            "windowBgOver"
        };
        top_bar_ripple(ui, response.rect, color);
    }
    let color = if info_active {
        "windowActiveTextFg"
    } else if response.hovered() || pressed {
        "menuIconFgOver"
    } else {
        "menuIconFg"
    };
    paint_icon(
        ui.painter(),
        icon,
        Rect::from_min_size(response.rect.min + offset, Vec2::splat(TOP_BAR_ICON_SIZE)),
        palette_color(color),
    );
}

pub(super) fn history_toolbar_button(
    ui: &egui::Ui,
    bounds: Rect,
    hint: &str,
    key: &'static str,
    masks: [&[u8]; 3],
    offset: Vec2,
) -> Response {
    let response = ui.interact(bounds, ui.scope_id().with(key), Sense::click());
    let icon = super::assets::load_adaptive_mask(ui.ctx(), key, masks);
    paint_top_bar_icon(ui, &response, &icon, offset, false);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(hint)
}

fn discussion_section(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    source: &Chat,
    attach: AttachCallbacks,
    actions: &mut Vec<MainAction>,
) -> bool {
    use super::channel_tools::discussion;
    let Some(thread) = app.channel_tools.discussion.as_ref().filter(|thread| thread.source.0 == source.id) else {
        return false;
    };
    let chat = thread.chat().cloned();
    let error = thread.error.clone();
    let pending = thread.pending.is_some();
    let writable = thread.target.as_ref().is_some_and(|target| target.writable);
    if !app.chat_search_active && !super::channel_tools::is_open(app)
        && ui.memory(|m| m.top_modal_layer().is_none())
        && !egui::Popup::is_any_open(ui.ctx())
        && app.compose_message.is_none()
        && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        discussion::close(app);
        return true;
    }
    if let Some(chat) = chat {
        if super::channel_tools::section(ui, app, &chat) { return true; }
        if app.chat_search_active {
            embedded_search::show(ui, app, &chat, actions);
            return true;
        }
        chat_header(ui, app, &chat, true);
        if app.discussion(chat.id).is_none() { return true; }
        if writable && !app.chat_search_active {
            composer(ui, app, &chat, attach, actions);
        }
        if let Some(error) = error {
            egui::Panel::bottom(("discussion-error", chat.id))
                .frame(egui::Frame::new().fill(palette_color("windowBg")))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(error);
                        if ui.button("Повторить").clicked() { discussion::load(app, true); }
                    });
                });
        }
        messages(ui, app, &chat, actions);
    } else {
        egui::Panel::top(("discussion-opening", source.id))
            .exact_size(TOP_BAR_HEIGHT)
            .frame(egui::Frame::new().fill(palette_color("windowBg")))
            .show(ui, |ui| {
                let rect = ui.available_rect_before_wrap();
                if super::widgets::info_back(ui, Rect::from_min_size(rect.min, Vec2::new(52., TOP_BAR_HEIGHT)),
                    ui.scope_id().with("discussion-opening-back")).clicked()
                {
                    discussion::close(app);
                }
                ui.painter().text(rect.min + Vec2::new(52., 15.), Align2::LEFT_TOP,
                    "Обсуждение", semibold(13.), palette_color("windowFg"));
            });
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            paint_background(ui, &app.assets.background, &app.appearance);
            centered(ui, |ui| {
                if pending { ui.spinner(); }
                if let Some(error) = error {
                    ui.label(error);
                    if ui.button("Повторить").clicked() { discussion::load(app, false); }
                }
            });
        });
    }
    true
}

pub(super) fn chat_menu_button(ui:&egui::Ui,menu_rect:Rect,id:egui::Id)->Response{
    use super::assets::load_adaptive_mask;
    let menu_response = ui.interact(
        menu_rect,
        id,
        Sense::click(),
    );
    let menu_open = egui::Popup::is_id_open(
        ui.ctx(),
        egui::Popup::default_response_id(&menu_response),
    );
    let dots_color = if menu_response.hovered()
        || menu_response.is_pointer_button_down_on()
        || menu_open
    {
        top_bar_ripple(ui, menu_rect, "windowBgOver");
        palette_color("menuIconFgOver")
    } else {
        palette_color("menuIconFg")
    };
    let dots = load_adaptive_mask(
        ui.ctx(),
        "chat-top-bar-menu",
        [
            include_bytes!("../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/title_menu_dots.png"),
            include_bytes!("../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/title_menu_dots@2x.png"),
            include_bytes!("../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/title_menu_dots@3x.png"),
        ],
    );
    paint_icon(
        ui.painter(),
        &dots,
        Rect::from_center_size(menu_rect.center(), Vec2::new(8.0, 20.0)),
        dots_color,
    );
    menu_response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Меню чата")
}

fn admin_shortcuts(ui: &egui::Ui, app: &mut RAyugramApp, chat: &Chat, mut slot: impl FnMut() -> Rect) {
    use super::channel_tools::{Mode, resource};
    use crate::telegram::channel_tools::AdminAccess;
    if app.ayu.quick_admin_shortcuts {
        let access = super::channel_tools::admin_access(app, chat.id);
        if access == AdminAccess::Log
            && history_toolbar_button(
                ui,
                slot(),
                "Недавние действия",
                "chat-recent-admin-actions",
                resource!("ayu/top_bar_recent_actions"),
                TOP_BAR_ICON_POS,
            )
            .clicked()
        {
            super::channel_tools::open(app, chat.id, Mode::Log);
        }
        if access != AdminAccess::None
            && history_toolbar_button(
                ui,
                slot(),
                "Администраторы",
                "chat-admins",
                resource!("ayu/top_bar_admins"),
                TOP_BAR_ICON_POS,
            )
            .clicked()
        {
            super::channel_tools::open(app, chat.id, Mode::Admins);
        }
    }
}

fn chat_header(ui: &mut egui::Ui, app: &mut RAyugramApp, chat: &Chat, one_column: bool) {
    if super::message_report::selection_header(ui, app, chat.id) { return; }
    let discussion_count = app.discussion(chat.id).map(|thread| thread.count);
    let discussion_open = discussion_count.is_some();
    let discussion_back = app.channel_tools.pins.returning(chat.id) || app.channel_tools.discussion_back.is_some_and(|(group, _, _)| group == chat.id);
    if selection::header(ui,app,chat,one_column){return;}
    use super::assets::load_adaptive_mask;
    use super::channel_tools::resource;
    egui::Panel::top(("chat-header", chat.id))
        .exact_size(TOP_BAR_HEIGHT)
        .frame(
            egui::Frame::new()
                .fill(palette_color("windowBg"))
                .inner_margin(egui::Margin::ZERO),
        )
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let rect = ui.available_rect_before_wrap();
            let menu_rect = Rect::from_min_size(
                Pos2::new(rect.right() - TOP_BAR_MENU_WIDTH, rect.top()),
                Vec2::new(TOP_BAR_MENU_WIDTH, TOP_BAR_HEIGHT),
            );
            let direct = app.direct_topics.sender(chat.id).cloned();
            let after_menu = if direct.is_some() {rect.right() + TOP_BAR_SKIP} else {menu_rect.left() - TOP_BAR_SKIP};
            let info_rect = Rect::from_min_size(
                Pos2::new(after_menu - TOP_BAR_BUTTON_SIZE, rect.top()),
                Vec2::new(TOP_BAR_BUTTON_SIZE, TOP_BAR_HEIGHT),
            );
            // A stand-alone window has no dialogs list but can extend for
            // the info panel just like a regular multi-column window.
            let info_toggle = !one_column || (app.in_chat_window() && !app.chat_search_active);
            let mut right = if !info_toggle {
                after_menu
            } else {
                info_rect.left()
            };
            let mut slot = || {
                right -= TOP_BAR_BUTTON_SIZE;
                Rect::from_min_size(
                    Pos2::new(right, rect.top()),
                    Vec2::new(TOP_BAR_BUTTON_SIZE, TOP_BAR_HEIGHT),
                )
            };
            let compact_search = one_column && app.chat_search_active;
            if compact_search && !discussion_open {
                peer_search::calendar_button(ui, app, chat.id, slot());
            } else if !compact_search {
                if !discussion_open && super::calls::can_call(app,chat) {
                    let button=history_toolbar_button(ui,slot(),"Звонок","chat-phone-call",
                        resource!("top_bar_call"),TOP_BAR_ICON_POS);
                    super::calls::phone_button(app,chat,button);
                }
                if !discussion_open && app.forum.topic_id(chat.id).is_none()
                    && let Some(rights) = super::channel_tools::menu_rights(app, chat.id)
                    && (rights.manage_call || rights.empty_call)
                {
                    let button = history_toolbar_button(
                        ui, slot(), if chat.broadcast { "Трансляция" } else { "Видеочат" },
                        "chat-group-call", resource!("top_bar_group_call"), Vec2::new(4., 12.),
                    );
                    super::channel_settings::call_button(app, chat, button, rights);
                }
                admin_shortcuts(ui, app, chat, &mut slot);
            }
            let search_rect = slot();
            let standalone = app.in_chat_window() && !app.in_archive_window() && !discussion_open && !discussion_back
                && !app.chat_search_active && app.forum.topic_id(chat.id).is_none();
            // A return route from pinned messages adds a back button without
            // changing the window layout or hiding the third-column toggle.
            let left_taken = if one_column || discussion_back {
                let back_rect = Rect::from_min_size(rect.min, Vec2::new(52.0, TOP_BAR_HEIGHT));
                if !standalone && super::widgets::info_back(ui, back_rect, ui.scope_id().with("history-back"))
                    .clicked()
                {
                    if app.chat_search_active {
                        app.chat_search_active = false;
                        app.chat_search.clear();
                        if discussion_open { app.set_global_search(None); }
                    } else if !pins::back(app, chat.id) && !app.back_to_discussion(chat.id) && !super::channel_tools::discussion::close(app) {
                        app.close_chat();
                    }
                }
                if app.chat_search_active || discussion_open || discussion_back {
                    52.0
                } else {
                    let photo =
                        Rect::from_min_size(rect.min + Vec2::new(if standalone {20.} else {54.}, 6.0), Vec2::splat(42.0));
                    if let Some(sender) = &direct {
                        if !app.ayu.streamer_mode {
                            super::direct_topics::paint_avatar(ui, app, sender, photo);
                        }
                    } else if !app.ayu.streamer_mode {
                        let texture = if chat.kind == ChatKind::Saved {
                            Some(&app.assets.saved)
                        } else {
                            app.avatar_for(chat.id)
                        };
                        if let Some(texture) = texture {
                            paint_icon(ui.painter(), texture, photo, Color32::WHITE);
                        } else if let Some(texture) = crate::ui::cached_fallback_texture(
                            ui.ctx(),
                            chat.id,
                            app.ayu.avatar_corners,
                        ) {
                            paint_icon(ui.painter(), &texture, photo, Color32::WHITE);
                            crate::ui::avatar::paint_letter(
                                ui.painter(),
                                photo,
                                app.chat_display_title(chat),
                                Color32::WHITE,
                            );
                            app.request_avatar(chat.id);
                        }
                    }
                    if standalone {70.} else {104.}
                }
            } else {
                TOP_BAR_ARROW_PADDING[2]
            };
            let content_width =
                (search_rect.left() - rect.left() - left_taken - TOP_BAR_NAME_RIGHT_PADDING)
                    .max(60.0);
            if one_column && app.chat_search_active {
                let field_rect = Rect::from_min_size(
                    Pos2::new(
                        rect.left() + left_taken,
                        rect.top() + TOP_BAR_ARROW_PADDING[1],
                    ),
                    Vec2::new(content_width, 38.0),
                );
                let input = search_input_id(ui.ctx(), app, chat.id);
                dialog_list::search::results::capture(ui, input);
                ui.put(
                    field_rect,
                    egui::TextEdit::singleline(&mut app.chat_search)
                        .id(input)
                        .frame(egui::Frame::NONE)
                        .hint_text(
                            RichText::new("Поиск")
                                .color(palette_color("windowSubTextFg"))
                                .size(13.0),
                        ),
                );
            } else if chat.kind == ChatKind::Saved {
                let font = semibold(14.0);
                ui.painter().text(
                    egui::pos2(rect.left() + left_taken, rect.center().y),
                    Align2::LEFT_CENTER,
                    ellipsize(ui, "Избранное", font.clone(), content_width),
                    font,
                    palette_color("windowFg"),
                );
            } else {
                let title_x = rect.left() + left_taken;
                let title_top = rect.top() + TOP_BAR_ARROW_PADDING[1];
                let marks = super::peer_list_badges::Title::header(
                    app, chat, direct.as_ref(), discussion_open,
                );
                let title = direct.as_ref().map_or_else(|| app.chat_display_title(chat), |row| row.title.as_str());
                let clean_title = crate::ayu::filters::display_text(title, app.ayu.filter_zalgo);
                let origin = Pos2::new(title_x, title_top);
                let skip = marks.leading(ui, app, origin).unwrap_or(0.);
                let bounds = Rect::from_min_size(
                    origin + Vec2::new(skip, 0.),
                    Vec2::new((content_width - skip).max(0.), 22.),
                );
                marks.paint(
                    ui, app, bounds,
                    if discussion_open {
                        "Обсуждение"
                    } else if app.ayu.streamer_mode {
                        "…"
                    } else {
                        &clean_title
                    },
                    palette_color("dialogsNameFg"),
                );
                let (status, online) = if let Some(count) = discussion_count {
                    (if count == 0 { "Комментарии".to_owned() } else { comments_label(count) }, false)
                } else if direct.is_some() {
                    (app.direct_topics.messages.map_or_else(String::new, |count| format!(
                        "{} {}", decimal_count(count), plural_ru(count, "сообщение", "сообщения", "сообщений")
                    )), false)
                } else if app.forum.topic_id(chat.id).is_some() {
                    (app.forum.count.map_or_else(String::new, |count| format!(
                        "{} {}", decimal_count(count), plural_ru(count, "сообщение", "сообщения", "сообщений")
                    )), false)
                } else if chat.direct_messages
                    && let Some(count) = app.direct_topics.count
                {
                    let count = count.min(i32::MAX as usize) as i32;
                    (
                        format!(
                            "{} {}",
                            decimal_count(count),
                            plural_ru(count, "чат", "чата", "чатов")
                        ),
                        false,
                    )
                } else {
                    chat_status(chat)
                };
                let status_color = if online {
                    palette_color("windowActiveTextFg")
                } else {
                    palette_color("windowSubTextFg")
                };
                let subtitle = ui.painter().layout_no_wrap(
                    ellipsize(ui, &status, FontId::proportional(13.0), content_width),
                    FontId::proportional(13.0),
                    status_color,
                );
                let subtitle_top = rect.bottom() - TOP_BAR_ARROW_PADDING[3] - subtitle.size().y;
                ui.painter().galley(
                    Pos2::new(rect.left() + left_taken, subtitle_top),
                    subtitle,
                    status_color,
                );
            }
            let search_response = ui.interact(
                search_rect,
                egui::Id::unique(("chat-search-toggle", chat.id)),
                Sense::click(),
            );
            let search_icon = load_adaptive_mask(
                ui.ctx(),
                "chat-top-bar-search",
                resource!("top_bar_search"),
            );
            paint_top_bar_icon(
                ui,
                &search_response,
                &search_icon,
                TOP_BAR_ICON_POS,
                false,
            );
            if search_response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Поиск сообщений")
                .clicked()
            {
                app.chat_search_active = !app.chat_search_active;
                if !app.chat_search_active {
                    app.chat_search.clear();
                } else {
                    peer_search::reset_scope(ui.ctx(), app, chat.id);
                    let input = search_input_id(ui.ctx(), app, chat.id);
                    ui.memory_mut(|memory| {
                        memory.request_focus(input);
                    });
                }
            }
            if !discussion_open && (!one_column || !app.chat_search_active) {
                let profile_rect = if !info_toggle {
                    Rect::from_min_max(
                        rect.min + Vec2::new(if standalone {0.} else {52.}, 0.0),
                        egui::pos2(search_rect.left(), rect.bottom()),
                    )
                } else {
                    info_rect
                };
                let info_response = ui.interact(
                    profile_rect,
                    egui::Id::unique(("chat-info", chat.id)),
                    Sense::click(),
                );
                if info_toggle {
                    let info_icon = load_adaptive_mask(
                        ui.ctx(),
                        "chat-top-bar-profile",
                        resource!("top_bar_profile"),
                    );
                    paint_top_bar_icon(
                        ui,
                        &info_response,
                        &info_icon,
                        TOP_BAR_ICON_POS,
                        app.profile_side.visible
                            || (chat.kind == ChatKind::Saved && app.saved.open && app.saved.side),
                    );
                }
                let info_response = info_response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Информация о чате");
                let title_clicked = info_toggle
                    && !app.chat_search_active
                    && ui
                        .interact(
                            Rect::from_min_max(
                                egui::pos2(rect.left() + if discussion_back { 52. } else { 0. }, rect.top()),
                                egui::pos2(search_rect.left(), rect.bottom()),
                            ),
                            ui.scope_id().with("chat-title-info"),
                            Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked();
                if info_response.clicked() || title_clicked {
                    if info_toggle && info_response.clicked() && chat.kind != ChatKind::Saved {
                        app.profile_side.toggle = true;
                        ui.ctx().request_repaint();
                    } else if let Some(sender) = &direct {
                        super::direct_topics::profile(app, sender.id);
                    } else if chat.kind == ChatKind::Saved {
                        if info_response.clicked() && info_toggle {
                            crate::ui::saved::toggle_side(app);
                        } else {
                            crate::ui::saved::open(app);
                        }
                    } else {
                        crate::ui::peer_info::open(app, chat.id);
                    }
                }
            }
            if direct.is_none() {
                let menu_response=chat_menu_button(ui,menu_rect,egui::Id::unique(("chat-menu-toggle", chat.id)));
                super::history_menu::show(ui, app, chat, &menu_response);
            }
        });
}

/// Focusable id of the compose field, shared with the emoji panel so that a
/// picked emoji lands in the draft at the caret.
pub(in crate::ui) fn compose_submit(
    ui: &egui::Ui,
    id: egui::Id,
    focused: bool,
    sending: bool,
    ctrl_enter: bool,
) -> bool {
    let ime_id = id.with("compose-ime");
    let mut composing = focused && ui.data(|d| d.get_temp::<bool>(ime_id).unwrap_or(false));
    let mut submit = false;
    if focused {
        ui.input_mut(|input| {
            let ime_frame = input
                .events
                .iter()
                .any(|e| matches!(e, egui::Event::Ime(_)));
            input.events.retain_mut(|event| {
                match event {
                    egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                        composing = !text.is_empty()
                    }
                    egui::Event::Ime(egui::ImeEvent::Commit(_)) => composing = false,
                    egui::Event::Key {
                        key: egui::Key::Enter,
                        pressed: true,
                        modifiers,
                        repeat,
                        ..
                    } if !ime_frame && !composing && !sending => {
                        let ctrl = modifiers.ctrl || modifiers.command || modifiers.mac_cmd;
                        if (ctrl && (ctrl_enter || modifiers.shift))
                            || (!ctrl && !ctrl_enter && !modifiers.shift)
                        {
                            submit |= !*repeat;
                            return false;
                        }
                        // A non-submitting Enter inserts a newline through TextEdit.
                        *modifiers = egui::Modifiers::NONE;
                    }
                    _ => {}
                }
                true
            });
        });
    }
    ui.data_mut(|d| d.insert_temp(ime_id, composing));
    submit
}

pub(crate) fn compose_field_id(chat_id: i64) -> egui::Id {
    egui::Id::unique(("message-input", chat_id))
}

fn channel_bottom_button(ui: &mut egui::Ui, app: &mut RAyugramApp, chat: &Chat) {
    use crate::ayu::settings::ChannelBottomButton;
    let chat_id = chat.id;
    let discuss = match app.ayu.channel_bottom_button {
        ChannelBottomButton::Hidden => return,
        ChannelBottomButton::MuteUnmute => false,
        ChannelBottomButton::DiscussWithFallback => {
            chat.broadcast && super::channel_tools::linked(app, chat_id).is_some()
        }
    };
    egui::Panel::bottom(("channel-notifications", chat_id))
        .exact_size(COMPOSE_BUTTON_HEIGHT)
        .frame(egui::Frame::NONE.fill(palette_color("windowBg")))
        .show(ui, |ui| {
            let rect = ui.available_rect_before_wrap();
            let enabled = discuss || app.can_change_notify(chat_id);
            let response = ui.interact(
                rect,
                ui.scope_id().with("toggle-notifications"),
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            let response = if enabled {
                response.on_hover_cursor(egui::CursorIcon::PointingHand)
            } else {
                response
            };
            let muted = app.channel_muted(chat_id);
            if response.is_pointer_button_down_on() {
                ui.painter()
                    .rect_filled(rect, 0.0, palette_color("historyComposeButtonBgRipple"));
            } else if enabled && response.hovered() {
                ui.painter()
                    .rect_filled(rect, 0.0, palette_color("historyComposeButtonBgOver"));
            }
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                if discuss {
                    "ОБСУДИТЬ"
                } else if muted {
                    "ВКЛЮЧИТЬ УВЕДОМЛЕНИЯ"
                } else {
                    "ВЫКЛЮЧИТЬ УВЕДОМЛЕНИЯ"
                },
                semibold(13.0),
                if enabled {
                    palette_color("windowActiveTextFg")
                } else {
                    palette_color("windowSubTextFg")
                },
            );
            if enabled && response.clicked() {
                if discuss {
                    if let Some(peer) = super::channel_tools::linked(app, chat_id).cloned() {
                        app.open_discovered_peer(&peer);
                    }
                } else {
                    app.set_channel_muted(chat_id, !muted);
                }
            }
        });
}

fn composer(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    chat: &Chat,
    attach_callbacks: AttachCallbacks,
    action: &mut Vec<MainAction>,
) {
    let queue=app.scheduled.active(chat.id);
    let mut save_scheduled=false;
    if !queue && bot_keyboard::start(ui,app,chat,action) { return; }
    let chat_id = chat.id;
    let mut draft = app.take_composer_draft(chat_id);
    let forwarding=!queue&&super::forwarding::has_draft(app,chat_id);
    let sending = scheduled::busy(app,chat_id)||app.sending.contains(&chat_id)
        || app
            .compose_message
            .as_ref()
            .is_some_and(|(id, message, mode)| {
                *id == chat_id
                    && *mode == ComposeMode::Edit
                    && app.pending_message_actions.contains(&(chat_id, message.id))
            });
    let icons = chat_icons(ui.ctx());
    let editing = app
        .compose_message
        .as_ref()
        .is_some_and(|(id, _, mode)| *id == chat_id && *mode == ComposeMode::Edit);
    let show_attach = app.ayu.show_attach_button_in_message_field
        && (attach_callbacks.photo.is_some() || attach_callbacks.document.is_some());
    let direct_inbox = chat.direct_messages && !app.direct_topics.denied;
    let id = compose_field_id(chat_id);
    let field_changed = !sending
        && field::before(ui, app, chat_id, id, &mut draft);
    let controls = bot_keyboard::prepare(ui, app, chat, &mut draft, queue || editing || direct_inbox, action);
    let show_emoji = app.ayu.show_emoji_button_in_message_field && !controls.expanded;
    let show_microphone = app.ayu.show_microphone_button_in_message_field;
    let show_silent = chat.broadcast && !editing && !sending;
    let silent = app.silent_posts(chat_id);
    let unified_forum = app.forum.chat == Some(chat_id) && app.forum.all;
    let send_as = super::channel_tools::send_as::prepare(app, chat, editing);
    let anonymous = !editing && super::channel_tools::menu_rights(app, chat_id)
        .is_some_and(|rights| rights.anonymous);
    let has_commands = app.ayu.show_commands_button_in_message_field && !editing
        && (direct_inbox || app.discussion(chat_id).and_then(|thread| thread.target.as_ref()).is_some_and(|target| target.bot_commands));
    bot_keyboard::suggestions(ui,app,chat,&mut draft,editing || controls.menu.is_none(),action);
    let panel = egui::Panel::bottom(("composer", chat_id))
        .frame(
            egui::Frame::new()
                .fill(palette_color("windowBg"))
                .inner_margin(egui::Margin::symmetric(2, 0)),
        )
        .show(ui, |ui| {
            crate::ui::emoji_panel::show(ui, app, chat_id, &mut draft);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            if !draft_page::bar(ui,app,chat_id,&draft,&icons,sending) {
                if forwarding && super::forwarding::composer(ui,app,chat_id,&icons.cancel){
                    action.push(MainAction::CancelForward(chat_id));
                }
                compose_bar(ui, app, chat_id, &icons, action);
            }
            let width = ui.available_width();
            let menu_width = controls.width();
            let attach_width = if show_attach {
                COMPOSE_BUTTON_WIDTH
            } else {
                0.0
            };
            let sender_width = if send_as { COMPOSE_BUTTON_WIDTH } else { 0. };
            let mut right_width = COMPOSE_BUTTON_WIDTH;
            if show_emoji {
                right_width += COMPOSE_BUTTON_WIDTH;
            }
            if show_silent {
                right_width += COMPOSE_BUTTON_WIDTH;
            }
            if controls.toggle { right_width += COMPOSE_BUTTON_WIDTH; }
            let commands = has_commands && !controls.toggle && draft.trim().is_empty();
            if commands { right_width += COMPOSE_BUTTON_WIDTH; }
            let extras = super::extras::controls(app, chat, &draft, queue || editing || direct_inbox,
                width - menu_width - attach_width - sender_width - right_width, ui);
            right_width += extras.len() as f32 * COMPOSE_BUTTON_WIDTH;
            let field_width = (width - menu_width - attach_width - sender_width - right_width).max(60.0);
            let editor_width = field_width - 2.0 * COMPOSE_DOCUMENT_MARGIN;
            let font = FontId::proportional(13.0);
            let text_height = if draft.is_empty() {
                ui.painter()
                    .layout_no_wrap("A".to_owned(), font.clone(), palette_color("windowFg"))
                    .size()
                    .y
            } else if let Some(rich) = app.composer_emoji_preview(chat_id, &draft) {
                super::rich_text::galley_with_emoji(ui, &rich,
                    &super::rich_text::TextColors::from_text(palette_color("windowFg")),
                    editor_width, true, 13., &app.emoji_panel.media).size().y
            } else {
                ui.painter()
                    .layout(
                        draft.clone(),
                        font.clone(),
                        palette_color("windowFg"),
                        editor_width,
                    )
                    .size()
                    .y
            };
            let natural_height = text_height + 2.0 * COMPOSE_DOCUMENT_MARGIN;
            let field_height =
                natural_height.clamp(COMPOSE_FIELD_MIN_HEIGHT, COMPOSE_FIELD_MAX_HEIGHT);
            let faded = natural_height > COMPOSE_FIELD_MAX_HEIGHT;
            let (row, _) = ui.allocate_exact_size(
                Vec2::new(width, field_height + 2.0 * COMPOSE_PADDING_Y),
                Sense::hover(),
            );
            let controls_top = row.bottom() - COMPOSE_BUTTON_HEIGHT;
            let send_rect = Rect::from_min_size(
                Pos2::new(row.right() - COMPOSE_BUTTON_WIDTH, controls_top),
                Vec2::new(COMPOSE_BUTTON_WIDTH, COMPOSE_BUTTON_HEIGHT),
            );
            if app
                .voice
                .review
                .as_ref()
                .is_some_and(|review| review.chat_id == chat_id)
            {
                crate::ui::voice::review_bar(ui, app, row, send_rect);
                return;
            }
            if app
                .voice
                .recording
                .as_ref()
                .is_some_and(|(id, _)| *id == chat_id)
            {
                crate::ui::voice::record_button(ui, app, chat_id, row, send_rect);
                return;
            }
            bot_keyboard::paint_controls(ui, app, chat, &controls, row, controls_top, right_width, action);
            let field_rect = Rect::from_min_size(
                Pos2::new(row.left() + menu_width + attach_width + sender_width, row.top() + COMPOSE_PADDING_Y),
                Vec2::new(field_width, field_height),
            );

            // historyAttach: 44x46, icon 40x40 at (2, 3).
            if show_attach {
                let attach_rect = Rect::from_min_size(
                    Pos2::new(row.left() + menu_width, controls_top),
                    Vec2::new(COMPOSE_BUTTON_WIDTH, COMPOSE_BUTTON_HEIGHT),
                );
                let attach_response = ui.interact(
                    attach_rect,
                    egui::Id::unique(("history-attach", chat_id)),
                    Sense::click(),
                );
                let color = if attach_response.hovered() {
                    palette_color("menuIconFgOver")
                } else {
                    palette_color("menuIconFg")
                };
                paint_icon(
                    ui.painter(),
                    &app.assets.attach,
                    Rect::from_min_size(
                        attach_rect.min + Vec2::new(COMPOSE_SEND_RIGHT, COMPOSE_ICON_TOP),
                        Vec2::splat(COMPOSE_ICON_SIZE),
                    ),
                    color,
                );
                attach_menu::show(app, chat, &attach_response, attach_callbacks, action);
            }

            if send_as {
                super::channel_tools::send_as::button(ui, app, chat_id, Rect::from_min_size(
                    Pos2::new(row.left() + menu_width + attach_width, controls_top),
                    Vec2::new(sender_width, COMPOSE_BUTTON_HEIGHT),
                ));
            }

            let focused = !app.field_editor.active() && ui.memory(|memory| memory.has_focus(id));
            let text_offset = if field_height <= COMPOSE_FIELD_MIN_HEIGHT {
                ((COMPOSE_FIELD_MIN_HEIGHT - text_height) * 0.5).max(0.0)
            } else {
                COMPOSE_DOCUMENT_MARGIN
            };
            let edit_rect = Rect::from_min_size(
                field_rect.min + Vec2::new(COMPOSE_DOCUMENT_MARGIN, text_offset),
                Vec2::new(editor_width, field_height - text_offset),
            );
            let general_hint = unified_forum.then(|| app.forum.topics.iter()
                .find(|topic| topic.id == crate::telegram::forum::GENERAL)
                .map(|topic| format!("Написать в {}", app.display_text(&topic.title))))
                .flatten();
            let placeholder = if let Some(hint) = controls.hint.as_deref().or(general_hint.as_deref()) {
                hint
            } else if is_channel(chat) {
                if silent {
                    crate::telegram::settings_security::labels::tr("lng_broadcast_silent_ph", "Тихая публикация…")
                } else {
                    crate::telegram::settings_security::labels::tr("lng_broadcast_ph", "Публикация…")
                }
            } else if anonymous || direct_inbox {
                crate::telegram::settings_security::labels::tr("lng_send_anonymous_ph", "Анонимное сообщение…")
            } else {
                "Сообщение…"
            };
            let submit = compose_submit(
                ui,
                id,
                focused,
                sending,
                app.appearance.send_with_ctrl_enter,
            );
            let mut field = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(edit_rect)
                    .layout(Layout::top_down(Align::Min)),
            );
            field.shrink_clip_rect(edit_rect);
            field.visuals_mut().selection.bg_fill = palette_color("msgInBgSelected");
            if sending {
                field.disable();
            }
            let foreground = palette_color("windowFg");
            let has_custom = app.composer_emoji_preview(chat_id, &draft).is_some();
            // TextEdit normally moves the caret on *any* mouse press. The field's
            // context menu instead acts on the selection that preceded the press.
            let context_press = ui.input(|i| i.pointer.secondary_down() || i.pointer.secondary_clicked())
                && ui.rect_contains_pointer(field_rect);
            // The disabled editor loses IME ownership to the popup. Keep the
            // selected text visible, including when a menu is a native window.
            let menu_selection = if !sending && (context_press || app.field_editor.menu_open()) {
                app.field_editor.menu_selection()
            } else {
                None
            };
            let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, width: f32| {
                let mut galley = if let Some(rich) = app.composer_emoji_preview(chat_id, text.as_str()) {
                    super::rich_text::galley_with_emoji(ui, &rich, &super::rich_text::TextColors::from_text(foreground), width, true, 13., &app.emoji_panel.media)
                } else {
                    ui.painter().layout(text.as_str().to_owned(), font.clone(), foreground, width)
                };
                if let Some(range) = menu_selection {
                    egui::text_selection::visuals::paint_text_selection(&mut galley, ui.visuals(), &range, None);
                }
                galley
            };
            let mut editor = egui::TextEdit::multiline(&mut draft)
                .interactive(!context_press && !app.field_editor.active())
                .id(id)
                .font(font.clone())
                .frame(egui::Frame::NONE)
                .hint_text(
                    RichText::new(placeholder)
                        .color(if focused {
                            palette_color("placeholderFgActive")
                        } else {
                            palette_color("placeholderFg")
                        })
                        .size(13.0),
                )
                .desired_width(editor_width)
                .desired_rows(1)
                .margin(egui::Margin::ZERO);
            if has_custom || menu_selection.is_some() { editor = editor.layouter(&mut layouter); }
            let mut output = if faded {
                egui::ScrollArea::vertical()
                    .id_salt(("draft-scroll", chat_id))
                    .max_height(edit_rect.height())
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(&mut field, |ui| editor.show(ui)).inner
            } else {
                editor.show(&mut field)
            };
            if field_changed { output.response.mark_changed(); }
            app.track_composer_emoji(chat_id, &draft);
            if let Some(rich) = app.composer_emoji_preview(chat_id, &draft) {
                for (document, rect) in super::rich_text::inline_emoji_rects(&rich, &output.galley, true) {
                    let rect = rect.translate(output.galley_pos.to_vec2());
                    if field.is_rect_visible(rect) {
                        action.push(MainAction::VisibleInlineEmoji(document));
                        app.emoji_panel.media.paint_inline_preview(&field, document, rect,
                            super::power::effective(field.ctx()).emoji_panel, foreground);
                    }
                }
            }
            if !sending && super::emoji_panel::input::focused(&output.response){
                let topic=app.composer_format_topic(chat_id);
                let entities=app.composer_emoji.entry((chat_id,topic)).or_default();
                super::emoji_panel::input::observe(ui,&output,&mut draft,usize::MAX,Some((chat_id,entities)));
            }
            if !sending {
                field::after(ui, app, chat_id, &output, field_rect, &draft);
            }
            if faded {
                paint_field_fade(ui.painter(), field_rect);
            }

            // historySilentToggle, historyAttachEmoji, historySend from the right.
            let silent_rect = Rect::from_min_size(
                Pos2::new(row.right() - right_width, controls_top),
                Vec2::new(COMPOSE_BUTTON_WIDTH, COMPOSE_BUTTON_HEIGHT),
            );
            if show_silent {
                let enabled = app.can_change_notify(chat_id);
                let silent_response = ui.interact(
                    silent_rect,
                    egui::Id::unique(("history-silent", chat_id)),
                    if enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                let color = if enabled && silent_response.hovered() {
                    palette_color("menuIconFgOver")
                } else {
                    palette_color("menuIconFg")
                };
                let texture = if silent {
                    &icons.silent_on
                } else {
                    &icons.silent
                };
                paint_icon(
                    ui.painter(),
                    texture,
                    Rect::from_min_size(
                        silent_rect.min + Vec2::new(COMPOSE_SEND_RIGHT, COMPOSE_ICON_TOP),
                        Vec2::splat(COMPOSE_ICON_SIZE),
                    ),
                    color,
                );
                if enabled
                    && silent_response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(if silent {
                            "Отправить со звуком"
                        } else {
                            "Отправить без звука"
                        })
                        .clicked()
                {
                    app.set_silent_posts(chat_id, !silent);
                }
            }
            for (index, control) in extras.into_iter().enumerate() {
                let left = row.right() - right_width + (index as f32 + if commands || controls.toggle {1.} else {0.}) * COMPOSE_BUTTON_WIDTH;
                let rect = Rect::from_min_size(Pos2::new(left, controls_top), Vec2::new(COMPOSE_BUTTON_WIDTH, COMPOSE_BUTTON_HEIGHT));
                super::extras::paint_control(ui, app, chat, &draft, control, rect);
            }
            if commands {
                let rect = Rect::from_min_size(
                    Pos2::new(row.right() - right_width, controls_top), Vec2::splat(COMPOSE_BUTTON_HEIGHT),
                );
                let response = ui.interact(rect, ui.scope_id().with("discussion-bot-commands"), Sense::click());
                let icon = super::assets::load_adaptive_mask(ui.ctx(), "discussion-bot-command",
                    super::channel_tools::resource!("chat/input_bot_command"));
                paint_icon(ui.painter(), &icon, Rect::from_center_size(rect.center(), Vec2::splat(COMPOSE_ICON_SIZE)),
                    palette_color(if response.hovered() { "historyComposeIconFgOver" } else { "historyComposeIconFg" }));
                if response.on_hover_text("Команды ботов").clicked() {
                    draft.push('/');
                    ui.memory_mut(|memory| memory.request_focus(id));
                }
            }
            if show_emoji {
                let emoji_rect = Rect::from_min_size(
                    Pos2::new(row.right() - COMPOSE_BUTTON_WIDTH * 2.0, controls_top),
                    Vec2::new(COMPOSE_BUTTON_WIDTH, COMPOSE_BUTTON_HEIGHT),
                );
                let emoji_response = ui.interact(
                    emoji_rect,
                    egui::Id::unique(("history-emoji", chat_id)),
                    Sense::click(),
                );
                // historyAttachEmojiActive: the icon turns windowBgActive while
                // the selector is open (compose_controls.cpp:5722-5726).
                let emoji_color = if crate::ui::emoji_panel::is_open(app) {
                    palette_color("windowBgActive")
                } else if emoji_response.hovered() {
                    palette_color("menuIconFgOver")
                } else {
                    palette_color("menuIconFg")
                };
                let icon_rect = Rect::from_min_size(
                    emoji_rect.min + Vec2::new(COMPOSE_SEND_RIGHT, COMPOSE_ICON_TOP),
                    Vec2::splat(COMPOSE_ICON_SIZE),
                );
                paint_icon(ui.painter(), &app.assets.smile, icon_rect, emoji_color);
                // historyEmojiCircleLine: the ellipse around the icon's inner half.
                ui.painter().circle_stroke(
                    icon_rect.center(),
                    COMPOSE_ICON_SIZE * 0.25,
                    egui::Stroke::new(EMOJI_CIRCLE_LINE, emoji_color),
                );
                if emoji_response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Эмодзи и стикеры")
                    .clicked()
                {
                    app.emoji_panel.toggle_at(emoji_rect);
                }
            }
            let has_text = forwarding || !draft.trim().is_empty();
            if sending {
                ui.put(
                    send_rect.shrink(14.0),
                    egui::Spinner::new()
                        .size(19.0)
                        .color(palette_color("windowBgActive")),
                );
            } else if !has_text && show_microphone && !editing {
                crate::ui::voice::record_button(ui, app, chat_id, row, send_rect);
            } else {
                let enabled = has_text;
                let send_response = ui.interact(
                    send_rect,
                    egui::Id::unique(("history-send", chat_id)),
                    if enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                if queue && !editing {scheduled::paint_send(ui,&send_response,enabled);}else{paint_icon(
                    ui.painter(),
                    if editing {
                        &icons.save
                    } else {
                        &app.assets.send
                    },
                    Rect::from_min_size(send_rect.min + COMPOSE_SEND_ICON_POS, Vec2::splat(24.0)),
                    if enabled {
                        palette_color("windowBgActive")
                    } else {
                        palette_color("menuIconFg")
                    },
                );}
                if enabled && !editing {planned::menu(ui,app,chat_id,&draft,&send_response);}
                let clicked = enabled
                    && send_response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(if queue && !editing {
                            "Запланировать"
                        }else if editing {
                            "Сохранить"
                        } else {
                            "Отправить"
                        })
                        .clicked();
                if (clicked || submit) && enabled && queue{
                    if editing{save_scheduled=true;}else{
                        planned::start(app,chat_id,&draft,super::forwarding::schedule::Entry::When);
                    }
                }else if (clicked || submit) && enabled {
                    if forwarding{
                        action.push(MainAction::SendForward(chat_id,draft.trim().to_owned()));
                    }else{
                        if !editing { motion::prepare(app,chat_id,field_rect.min); }
                        action.push(MainAction::Send(chat_id,draft.trim().to_owned()));
                    }
                    draft.clear();
                }
            }
        });
    app.set_composer_draft(chat_id, draft);
    if save_scheduled{
        let draft=app.composer_draft(chat_id).to_owned();
        scheduled::edit(app,chat_id,&draft);
    }
    if app.scheduled.requested.take()==Some(chat_id){
        scheduled::shortcut(app);
        return;
    }
    if !sending && !editing && !forwarding && !controls.expanded {
        super::emoji_panel::input::stickers::register(app, chat_id, panel.response.rect);
    }
}

fn paint_field_fade(painter: &egui::Painter, field: Rect) {
    let top = field.bottom() - COMPOSE_FIELD_FADE_HEIGHT;
    let mut mesh = egui::Mesh::default();
    let transparent = palette_color("windowBg").gamma_multiply(0.0);
    mesh.colored_vertex(Pos2::new(field.left(), top), transparent);
    mesh.colored_vertex(Pos2::new(field.right(), top), transparent);
    mesh.colored_vertex(
        Pos2::new(field.left(), field.bottom()),
        palette_color("windowBg"),
    );
    mesh.colored_vertex(
        Pos2::new(field.right(), field.bottom()),
        palette_color("windowBg"),
    );
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    painter.add(egui::Shape::mesh(mesh));
}

// History::countScrollState / HistoryInner::historyScrollTop. The offset in
// ScrollArea already includes the part of the top message scrolled off screen.
// Only compensate for movement of that message, never for user scrolling.
#[derive(Clone, Copy)]
struct HistoryAnchor {
    message: i32,
    top: f32,
}

fn messages(ui: &mut egui::Ui, app: &RAyugramApp, chat: &Chat, action: &mut Vec<MainAction>) {
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(palette_color("sideBarBg")))
        .show(ui, |ui| {
            #[cfg(windows)]
            if app.voice.round.is_some() {
                notes::floating::history(ui);
            }
            if let Some(texture) = super::saved_appearance::background(app, chat.id) {
                super::saved_appearance::paint_background(ui,app,chat.id,texture);
            } else {
                app.wallpapers.rotation.paint(ui,&app.assets.background,&app.appearance);
            }
            let discussion = app.discussion(chat.id);
            let history = app.visible_history(chat.id);
            reaction_corner::start(ui, app, chat);
            let pinned = pins::active(app, chat.id);
            let loading_older = if pinned {
                app.channel_tools.pins.loading() && app.channel_tools.pins.history.initialized
            } else {
                app.loading_older.contains(&chat.id) || discussion.is_some_and(|thread| thread.pending.is_some())
            };
            if (app.loading_messages.contains(&chat.id) || pinned)
                && history.is_none_or(|history| !history.initialized)
            {
                centered(ui, |ui| {
                    ui.add(
                        egui::Spinner::new()
                            .size(30.0)
                            .color(palette_color("windowBgActive")),
                    );
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new("Загружаем сообщения…")
                            .color(palette_color("windowSubTextFg")),
                    );
                });
                return;
            }
            let Some(history) = history.filter(|history| history.initialized || !history.messages.is_empty()) else {
                centered(ui, |ui| {
                    ui.label(
                        RichText::new("Не удалось открыть чат")
                            .color(palette_color("windowSubTextFg")),
                    );
                });
                return;
            };
            if history.messages.is_empty() {
                if !pinned && let Some(item)=super::extras::greeting(ui,app,chat){
                    action.push(MainAction::Extra(super::extras::Action::Greeting(chat.id,item)));
                }
                return;
            }
            let history_id = |label: &'static str| {
                if pinned { pins::id(label, chat.id) } else { egui::Id::unique((label, chat.id)) }
            };
            let height_id = history_id("history-content-height");
            let loading_id = history_id("history-was-loading");
            let to_bottom_id = history_id("history-to-bottom");
            let scroll_to_bottom = ui
                .ctx()
                .data(|data| data.get_temp::<bool>(to_bottom_id).unwrap_or(false));
            let old_height = ui.ctx().data(|data| data.get_temp::<f32>(height_id));
            let was_loading_older = ui
                .ctx()
                .data(|data| data.get_temp::<bool>(loading_id).unwrap_or(false));
            let viewport_height = ui.available_height();
            let top_margin = old_height.map_or(0.0, |rows| (viewport_height - rows).max(0.0));
            let target_id = history_id("history-target-message");
            let target = ui.ctx().data(|data| data.get_temp::<i32>(target_id));
            let flash_key = target_id.with("highlight");
            let time = ui.input(|i| i.time);
            let animated = super::power::effective(ui.ctx()).interface;
            let flash = ui.ctx().data_mut(|data| {
                if let Some(id) = target {
                    data.insert_temp(flash_key, (id,time));
                }
                let (id,start) = data.get_temp::<(i32,f64)>(flash_key)?;
                let elapsed = (time-start).max(0.) as f32;
                if elapsed >= if animated {2.4} else {2.0} {
                    data.remove::<(i32,f64)>(flash_key);
                    return None;
                }
                let opacity = if !animated {1.} else if elapsed < 0.4 {elapsed/0.4} else {(2.4-elapsed)/2.};
                Some((id,opacity))
            });
            let mut days = day_marks::DayMarks::default();
            let wide_chat = is_wide_chat(&app.appearance, ui.available_width());
            let anchor_id = ui.scope_id().with((
                "history-anchor", ui.ctx().viewport_id(), app.account.id, chat.id,
                app.composer_topic(chat.id), discussion.map(|d| d.source), pinned,
            ));
            let slide_key = anchor_id.with(("reply-scroll", app.auth_generation));
            let slide = reply_scroll::Slide::begin(ui, slide_key, target.is_some() || scroll_to_bottom, time);
            let jump_offset_id = history_id("history-jump-offset");
            let jump_offset = ui.data_mut(|data| data.remove_temp::<f32>(jump_offset_id))
                .or_else(|| slide.map(|s| s.offset(time)));
            let scroll_target = target.or_else(|| slide.map(|s| s.target()));
            let mut destination = None;
            let mut scroll_area =
                crate::ui::scroll::vertical(ui, (if pinned { "pinned-messages" } else { "messages" }, chat.id), jump_offset.is_none());
            if let Some(offset) = jump_offset {
                scroll_area = scroll_area.vertical_scroll_offset(offset);
            }
            // Initial history and an in-place refresh at the bottom should not
            // leave an animated target based on the height of a cached page.
            // In egui even a zero-duration animation is applied on the next pass.
            let bottom_id = history_id("history-at-bottom");
            let initial_bottom = scroll_to_bottom && target.is_none() && jump_offset.is_none()
                && (old_height.is_none() || ui.data(|d|d.get_temp::<bool>(bottom_id).unwrap_or(true)));
            let prepended = was_loading_older && !loading_older && target.is_none() && !scroll_to_bottom && jump_offset.is_none();
            let anchor = if scroll_to_bottom || target.is_some() || jump_offset.is_some() {
                None
            } else {
                ui.data(|d| d.get_temp::<HistoryAnchor>(anchor_id))
            };
            let mut visible_anchor = None;
            let mut anchor_delta = None;
            if initial_bottom || prepended || anchor.is_some() {
                scroll_area = scroll_area.animated(false);
            }
            let mut visible_bottom = None;
            let mut visible_documents=Vec::new();
            let return_to = app.reply_return(chat.id);
            let mut return_top = None;
            let pull = pull_next::begin(ui, app, chat, history, action);
            let inset = pull.inset();
            let scroll = scroll_area.show_viewport(ui, |ui, viewport| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(top_margin - inset);
                let rows_top = ui.cursor().top();
                older_messages(ui, history, loading_older);
                let mut previous_day = String::new();
                let mut visible_for_translation = Vec::new();
                let mut first_visible = None;
                let sync_reactions = matches!(chat.kind, ChatKind::Group | ChatKind::Channel)
                    && reactions_allowed(app, chat.id);
                let now = std::time::Instant::now();
                let poll_pause = app.next_reaction_poll.map_or(std::time::Duration::ZERO, |next| {
                    next.saturating_duration_since(now)
                });
                let mut reaction_ids = Vec::new();
                let mut next_poll = None;
                let hidden = app.ayu_filters.hidden(&app.ayu, chat, &history.messages);
                let reveal = app.ayu_filter_ui.sharing.contains(&chat.id);
                let only_deleted = !pinned && app.history_menu.deleted == Some(chat.id);
                let visible_messages = || {
                    history.messages.iter().filter(|m| {
                        if app.extras.hidden(chat.id, m.id) { return false; }
                        if only_deleted {
                            m.local_deleted
                        } else {
                            reveal || !hidden.contains(&m.id)
                        }
                    })
                };
                // AyuGram's Data::Groups and Element::refreshMedia put the album
                // at its lowest message ID, even when other messages arrived between its parts.
                let groups = album::Groups::new(visible_messages());
                let mut messages = visible_messages()
                    .filter(|message| groups.is_leader_or_single(message))
                    .peekable();
                let mut previous: Option<&Message> = None;
                while let Some(message) = messages.next() {
                    let album = groups.for_leader(message);
                    let parts = album.map_or(std::slice::from_ref(&message), |(_, parts)| parts);
                    let item_top = ui.cursor().top();
                    if return_to.is_some_and(|id| parts.iter().any(|part| part.id == id)) {
                        return_top = Some(item_top - rows_top + top_margin);
                    }
                    let day = format_day(message.timestamp);
                    let new_day = day != previous_day;
                    if new_day {
                        days.reserve(ui, &day, wide_chat);
                        previous_day = day;
                    }
                    let message_top = ui.cursor().top();
                    let highlight = flash.filter(|(id,_)| parts.iter().any(|p|p.id==*id))
                        .map(|(_,opacity)|(ui.painter().add(egui::Shape::Noop),opacity));
                    let opacity = ui.opacity();
                    if album.is_none()
                        && message.local_deleted
                        && app.ayu.semi_transparent_deleted_messages
                    {
                        ui.multiply_opacity(0.7);
                    }
                    let is_root = discussion.is_some_and(|thread| thread.is_root(message.id));
                    if message.is_service {
                        if message.notice.is_some() {
                            service::show_notice(ui, app, chat, message, wide_chat, action);
                        } else {
                            let show_time = !message.text.is_empty() && message.timestamp > 0;
                            let time = show_time.then(|| crate::model::format_message_time(message.timestamp));
                            let rect = service_message(ui, app.display_text(&message.text), time.as_deref(), wide_chat);
                            if !message.local_deleted && message.invoice.as_ref().is_some_and(|i| i.receipt == Some(message.id))
                                && ui.interact(rect, egui::Id::unique(("payment-receipt",chat.id,message.id)), Sense::click())
                                    .on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                action.push(MainAction::Bot(bot_keyboard::Action::Buy(chat.id,message.id)));
                            }
                        }
                    } else {
                        let attached_previous = !is_root && previous
                            .is_some_and(|previous| {
                                !discussion.is_some_and(|thread| thread.is_root(previous.id))
                                    && can_attach(chat, previous, message)
                            }) && !new_day;
                        let attached_next = !is_root && messages.peek().is_some_and(|next| {
                            can_attach(chat, message, next) && format_day(next.timestamp) == previous_day
                        });
                        let from_photo = !is_root && app.direct_topics.sender(chat.id).is_none() && has_sender_photo(chat, message, wide_chat);
                        let mut draw = |ui: &mut egui::Ui| {
                            message_bubble(
                                ui,
                                app,
                                chat,
                                message,
                                attached_previous,
                                attached_next,
                                album,
                                wide_chat,
                                action,
                            )
                        };
                        if from_photo {
                            let row = egui::Frame::NONE
                                .inner_margin(egui::Margin {
                                    left: 40,
                                    ..Default::default()
                                })
                                .show(ui, draw)
                                .response
                                .rect;
                            if !attached_next && ui.is_rect_visible(row) && !app.ayu.streamer_mode {
                                let (id, name) = photo_sender(app, chat, message);
                                let rect = Rect::from_min_size(
                                    egui::pos2(row.left() + 14.0, row.bottom() - 2.0 - 33.0),
                                    Vec2::splat(33.0),
                                );
                                if let Some(texture) = id.and_then(|id| app.avatars.get(&id)) {
                                    paint_icon(ui.painter(), texture, rect, Color32::WHITE);
                                } else {
                                    let color_id = id.unwrap_or_else(|| {
                                        egui::Id::unique(("hidden-sender", name)).value() as i64
                                    });
                                    if let Some(texture) = crate::ui::cached_fallback_texture(
                                        ui.ctx(),
                                        color_id,
                                        app.ayu.avatar_corners,
                                    ) {
                                        paint_icon(ui.painter(), &texture, rect, Color32::WHITE);
                                        crate::ui::avatar::paint_letter(
                                            ui.painter(),
                                            rect,
                                            name,
                                            Color32::WHITE,
                                        );
                                    }
                                    if let Some(id) = id {
                                        app.request_avatar(id);
                                    }
                                }
                                if (id.is_some() || !name.is_empty())
                                    && ui.interact(
                                        rect, ui.scope_id().with(("message-author-photo", chat.id, message.id)),
                                        Sense::click(),
                                    ).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
                                {
                                    action.push(id.map_or(MainAction::HiddenAuthor, MainAction::OpenAuthor));
                                }
                            }
                        } else {
                            draw(ui);
                        }
                    }
                    previous = Some(message);
                    ui.set_opacity(opacity);
                    if let Some(thread) = discussion
                        && (thread.last_root(message.id) || is_root && album.is_some())
                        && messages.peek().is_none_or(|next| !thread.is_root(next.id))
                    {
                        let text = if thread.count > 0 { "Начало обсуждения" } else { "Комментариев пока нет" };
                        let time = crate::model::format_message_time(message.timestamp);
                        service_message(ui, text, Some(&time), wide_chat);
                    }
                    if let Some(old) = anchor
                        && parts.iter().any(|part| part.id == old.message)
                    {
                        anchor_delta = Some(message_top - rows_top + top_margin - old.top);
                    }
                    if visible_anchor.is_none() && ui.cursor().top() - rows_top + top_margin > viewport.top() {
                        visible_anchor = Some(HistoryAnchor {
                            message: message.id,
                            top: message_top - rows_top + top_margin,
                        });
                    }
                    if message_top <= ui.clip_rect().bottom()
                        && ui.cursor().top() >= ui.clip_rect().top()
                    {
                        first_visible.get_or_insert(message.timestamp);
                        visible_bottom = parts.iter().map(|part| part.id).filter(|&id| id > 0).max().or(visible_bottom);
                        if app.downloads.is_some() && !app.in_chat_window(){
                            visible_documents.extend(parts.iter().filter(|m|m.media.is_some() && !m.local_deleted && m.id>0).map(|m|m.id));
                        }
                        if let Some((shape,opacity))=highlight {
                            let band = Rect::from_x_y_ranges(ui.clip_rect().x_range(),message_top..=ui.cursor().top());
                            ui.painter().set(shape,egui::Shape::rect_filled(band,0.,palette_color("msgSelectOverlay").gamma_multiply(opacity)));
                            if animated {ui.ctx().request_repaint();} else {ui.ctx().request_repaint_after(std::time::Duration::from_secs(2));}
                        }
                        if app.settings.translation.chats && !app.ayu.streamer_mode {
                            visible_for_translation.extend(parts.iter().filter(|item| {
                                crate::ui::translation::tracker::candidate(item,chat.auto_translation)
                            }).map(|item| (item.id,item.edit_date)));
                        }
                        if sync_reactions && message.id > 0 && !message.local_deleted
                            && (!message.is_service || message.notice.is_some() && message.service_reactions_allowed)
                            && let Some(delay) = message.reactions.poll_delay(now)
                        {
                            let delay = delay.max(poll_pause);
                            if delay.is_zero() {
                                reaction_ids.push(message.id);
                            } else {
                                next_poll = Some(next_poll.map_or(delay, |current| delay.min(current)));
                            }
                        }
                    }
                    if let Some(id) = scroll_target.filter(|id| parts.iter().any(|part| part.id == *id)) {
                        // top_margin comes from the previous page, which may
                        // have been shorter than the viewport. Scroll offsets
                        // are relative to the new rows and clamp to zero for
                        // a short history.
                        destination = Some((id, day_marks::jump_offset(
                            item_top - rows_top, ui.cursor().top() - item_top, viewport_height,
                        )));
                    }
                }
                if let Some(notice) = chat.join_notice()
                    && !pinned && discussion.is_none() && !only_deleted && !history.has_newer
                    && !app.scheduled.active(chat.id) && app.forum.topic_id(chat.id).is_none()
                    && history.messages.iter().rev().find(|m| m.id > 0 && !m.local_deleted)
                        .is_some_and(|m| m.id == chat.top_message && m.timestamp <= notice.date)
                {
                    let day = format_day(notice.date);
                    if day != previous_day {
                        days.reserve(ui, &day, wide_chat);
                    }
                    let (bubble, galley) = service_layout(ui, app.display_text(&notice.text), wide_chat);
                    if !app.ayu.streamer_mode && let Some((id, range)) = &notice.link
                        && joined_link(ui, chat.id, bubble, &galley, &notice.text, range)
                    {
                        action.push(MainAction::OpenReactionProfile(*id));
                    }
                }
                ui.add_space(8.0);
                if chat.broadcast {
                    super::extras::joined_channels(ui,app,chat.id);
                }
                if !pinned && chat.broadcast && !app.ayu.disable_ads {
                    super::extras::sponsored(ui,app,chat);
                }
                crate::ui::settings_storage::downloads::sidebar::visible(ui,app,chat.id,visible_documents);
                if let Some(date)=first_visible {
                    ui.data_mut(|data|data.insert_temp(egui::Id::unique(("calendar-visible",chat.id)),date));
                }
                if !visible_for_translation.is_empty() {
                    action.push(MainAction::TranslateVisible(
                        chat.id,
                        visible_for_translation,
                    ));
                }
                if !reaction_ids.is_empty() {
                    action.push(MainAction::PollReactions(chat.id, reaction_ids, now));
                    ui.ctx().request_repaint_after(crate::reactions::model::POLL_INTERVAL);
                }
                if let Some(delay) = next_poll {
                    ui.ctx().request_repaint_after(delay);
                }
                let rows_height = ui.cursor().top() - rows_top;
                ui.add_space(inset);
                let adjustment = anchor_delta.unwrap_or_else(|| {
                    if prepended { (rows_height - old_height.unwrap_or(rows_height)).max(0.) } else { 0. }
                });
                if adjustment.abs() > 0.5 {
                    ui.scroll_with_delta_animation(
                        Vec2::new(0.0, -adjustment),
                        egui::style::ScrollAnimation::none(),
                    );
                    ui.ctx().request_discard("preserve the first visible history message");
                }
                if scroll_to_bottom && target.is_none() && jump_offset.is_none() {
                    if initial_bottom {
                        ui.scroll_to_cursor_animation(Some(Align::BOTTOM), egui::style::ScrollAnimation::none());
                        ui.ctx().request_discard("place the first history page at the bottom");
                    } else {
                        ui.scroll_to_cursor(Some(Align::BOTTOM));
                    }
                }
                rows_height
            });
            crate::ui::scroll::overlay(ui, &scroll, crate::ui::scroll::Kind::History);
            reaction_corner::paint(ui, app, chat, scroll.inner_rect, action);
            if ((viewport_height - scroll.inner).max(0.0) - top_margin).abs() > 0.5 {
                ui.ctx()
                    .request_discard("align short message history to bottom");
            }
            if scroll_to_bottom {
                ui.ctx().data_mut(|data| {
                    data.insert_temp(to_bottom_id, false);
                });
            }
            let offset = scroll.state.clamped_offset().y;
            let content_height = scroll.content_size.y;
            let viewport = scroll.inner_rect;
            if let Some((id, to)) = destination {
                if let Some(slide) = slide {
                    slide.follow(ui, slide_key, to.min((content_height - viewport.height()).max(0.)), time);
                } else {
                    let local = ui.data_mut(|data| {
                        data.remove::<i32>(target_id);
                        data.remove_temp::<i32>(target_id.with("slide")) == Some(id)
                    });
                    let end = to.min((content_height - viewport.height()).max(0.));
                    if animated && local && end != offset {
                        reply_scroll::Slide::schedule(ui, slide_key, id, offset, end, viewport.height());
                    } else {
                        ui.data_mut(|data| data.insert_temp(jump_offset_id, to));
                    }
                    ui.ctx().request_discard("center the selected history item");
                }
            }
            let at_bottom = offset + viewport.height() >= content_height - 24.0;
            pull.finish(ui, app, chat, viewport, offset + viewport.height() >= content_height - 0.5, action);
            ui.ctx().data_mut(|data| {
                data.insert_temp(bottom_id, at_bottom);
                if offset + viewport.height() < content_height - 0.5
                    && let Some(first) = visible_anchor
                {
                    data.insert_temp(anchor_id, first);
                } else {
                    data.remove::<HistoryAnchor>(anchor_id);
                }
            });
            let offset_id = history_id("history-scroll-offset");
            let previous_offset = ui
                .ctx()
                .data(|data| data.get_temp::<f32>(offset_id).unwrap_or(offset));
            ui.ctx().data_mut(|data| {
                data.insert_temp(offset_id, offset);
            });
            if !pinned && discussion.is_none() && !app.scheduled.active(chat.id)
                && app.forum.topic_id(chat.id).is_none()
                && app.channel_tools.pins.track(
                    chat.id, visible_bottom,
                    if prepended || was_loading_older || anchor_delta.is_some_and(|d| d.abs() > 0.5) {
                        0.
                    } else {
                        offset - previous_offset
                    },
                    at_bottom && !history.has_newer, target, jump_offset.is_some(),
                ) {
                ui.ctx().request_repaint();
            }
            let moved = target.is_none() && jump_offset.is_none() && !scroll_to_bottom
                && !prepended && !was_loading_older && old_height.is_some()
                && anchor_delta.is_none_or(|adjustment| adjustment.abs() <= 0.5);
            days.paint(
                ui,
                anchor_id.with(("date", app.auth_generation)),
                viewport,
                if moved { offset - previous_offset } else { 0. },
                pinned || discussion.is_some(),
            );
            ui.ctx().data_mut(|data| {
                data.insert_temp(height_id, scroll.inner);
                data.insert_temp(loading_id, loading_older);
            });
            if scroll.state.clamped_offset().y <= 24.0
                && history.has_older
                && !loading_older
                && discussion.is_none_or(|thread| thread.error.is_none())
            {
                action.push(if pinned { MainAction::LoadPins(chat.id, Some(false)) } else { MainAction::LoadOlder(chat.id) });
            }
            if scroll.state.clamped_offset().y + scroll.inner_rect.height()
                >= scroll.content_size.y - 24.0
                && history.has_newer
                && (if pinned { !app.channel_tools.pins.loading() } else { !app.loading_newer.contains(&chat.id) })
            {
                action.push(if pinned { MainAction::LoadPins(chat.id, Some(true)) } else { MainAction::LoadNewer(chat.id) });
            }
            // HistoryWidget::checkReplyReturns. Never compare a freshly
            // requested destination to the viewport of the previous page.
            let return_to = return_to.filter(|&id| {
                let passed = return_top.map_or_else(
                    || !history.has_newer || history.messages.back().is_some_and(|m| m.id > id),
                    |top| offset + viewport.height() >= content_height - 0.5
                        || top < offset + viewport.height() * 0.5,
                );
                if passed && scroll_target.is_none() && !app.loading_messages.contains(&chat.id) {
                    action.push(MainAction::PassedReply(chat.id, id));
                    false
                } else {
                    true
                }
            });
            // HistoryWidget / PinnedWidget::cornerButtonsDownShown.
            let dialog = app.filter_dialogs.get(&chat.id);
            let unread = if !pinned && discussion.is_none() && !chat.forum && !chat.community
                && !app.scheduled.active(chat.id)
                && !dialog.and_then(|d| d.channel_menu.as_ref()).is_some_and(|rights| !rights.joined)
            {
                chat.unread.max(0) as usize
            } else {
                0
            };
            let unread_below = unread > 0 && visible_bottom.is_some_and(|last|
                dialog.is_some_and(|dialog| last <= dialog.read_inbox_max_id));
            let show = return_to.is_some() || offset + viewport.height() + 480. < content_height
                || history.has_newer || unread_below;
            if jump_down::button(ui, viewport, jump_down::id(chat.id, pinned), show, unread) {
                if let Some(id) = return_to.filter(|_| !ui.input(|i| i.modifiers.ctrl)) {
                    action.push(MainAction::ReturnToReply(chat.id, id));
                } else {
                    ui.ctx().data_mut(|data| data.insert_temp(to_bottom_id, true));
                    action.push(if pinned { MainAction::LoadPins(chat.id, None) } else { MainAction::JumpLatest(chat.id) });
                }
            }
            if show && (offset - previous_offset).abs() > 0.5 {
                ui.ctx().request_repaint();
            }
        });
}

fn older_messages(ui: &mut egui::Ui, history: &History, loading: bool) {
    ui.vertical_centered(|ui| {
        if loading {
            ui.add(
                egui::Spinner::new()
                    .size(20.0)
                    .color(palette_color("windowBgActive")),
            );
        } else if history.has_older {
            ui.add_space(8.0);
        }
    });
}

fn outgoing_layout(chat: &Chat, message: &Message) -> bool {
    if chat.kind != ChatKind::Saved {
        return message.outgoing && chat.kind != ChatKind::Channel;
    }
    message.forwarded_from.as_ref().is_none_or(|forward| {
        if forward.saved_from_sender_id.is_some() || forward.saved_from_name.is_some() {
            forward.saved_from_sender_id == Some(chat.id) || forward.saved_out
        } else {
            forward.peer_id == Some(chat.id)
        }
    })
}

// HistoryView::Message::countGeometry and ServiceMessagePainter use a
// left-hand band for centered items. Keep the full row for mouse actions.
const WIDE_CHAT_WIDTH: f32 = 430. + 2. * 40. + 2. * 16.;

pub(super) fn is_wide_chat(settings: &super::appearance::AppearanceState, width: f32) -> bool {
    settings.adaptive_for_wide && width >= super::window::ADAPTIVE_CHAT_WIDE_WIDTH
}

pub(super) fn service_width(width: f32, wide: bool) -> f32 {
    if wide { WIDE_CHAT_WIDTH } else { width }
}

#[test]
fn wide_chat_alignment_and_service_centers_follow_the_local_preference() {
    let mut settings = super::appearance::AppearanceState::default();
    for (width, wide) in [(626., false), (879., false), (880., true), (1305., true)] {
        assert_eq!(is_wide_chat(&settings, width), wide);
        assert_eq!(service_width(width, wide), if wide {542.} else {width});
    }
    settings.adaptive_for_wide = false;
    assert!(!is_wide_chat(&settings, 1305.));
    assert_eq!(service_width(1305., false), 1305.);
}

fn has_sender_photo(chat: &Chat, message: &Message, wide: bool) -> bool {
    if message.is_service {
        return false;
    }
    if chat.kind == ChatKind::Channel && !chat.direct_messages {
        // A broadcast post hides its author unless this is a signed profile.
        return message.sender_id.is_some_and(|id| id != chat.id);
    }
    wide || !outgoing_layout(chat, message)
        && (chat.kind == ChatKind::Group
            || (chat.kind == ChatKind::Saved && message.forwarded_from.is_some()))
}

fn photo_sender<'a>(app: &'a RAyugramApp, chat: &'a Chat, message: &'a Message) -> (Option<i64>, &'a str) {
    let (id, _) = displayed_sender(chat, message);
    let id = id.or_else(|| {
        if outgoing_layout(chat, message) {
            Some(app.account.id)
        } else if chat.kind == ChatKind::Private {
            Some(chat.id)
        } else {
            None
        }
    });
    let name = if id == Some(app.account.id) {
        app.account.name.as_str()
    } else {
        sender_title(app, chat, message).unwrap_or_default()
    };
    (id, name)
}

fn displayed_sender<'a>(chat: &Chat, message: &'a Message) -> (Option<i64>, Option<&'a str>) {
    if (chat.kind == ChatKind::Saved
        || message
            .forwarded_from
            .as_ref()
            .is_some_and(|forward| forward.imported))
        && let Some(forward) = &message.forwarded_from
    {
        return if forward.saved_from_sender_id.is_some() || forward.saved_from_name.is_some() {
            (
                forward.saved_from_sender_id,
                forward.saved_from_name.as_deref(),
            )
        } else {
            (forward.peer_id, forward.name.as_deref())
        };
    }
    (message.sender_id, message.sender.as_deref())
}

fn sender_title<'a>(app: &'a RAyugramApp, chat: &'a Chat, message: &'a Message) -> Option<&'a str> {
    if chat.direct_messages && outgoing_layout(chat, message) {
        return Some(app.display_text(app.chat_display_title(chat)));
    }
    let (id, name) = displayed_sender(chat, message);
    // Saved Messages has our peer id but its dialog title isn't an author.
    id.and_then(|id| forward_peer_name(app, id))
        .or(name)
        .or_else(|| chat.broadcast.then(|| app.chat_display_title(chat)))
        .map(|name| app.display_text(name))
}

fn show_forwarded_header(chat: &Chat, message: &Message) -> bool {
    message.forwarded_from.as_ref().is_some_and(|forward| {
        (chat.kind != ChatKind::Saved && !forward.imported)
            || forward.saved_from_name.is_some() && forward.saved_from_sender_id.is_none()
            || forward
                .saved_from_sender_id
                .is_some_and(|sender| Some(sender) != forward.peer_id)
    })
}

fn can_attach(chat: &Chat, previous: &Message, current: &Message) -> bool {
    if bot_keyboard::inline(previous).is_some() { return false; }
    if chat.direct_messages && previous.topic_peer_id != current.topic_peer_id {
        return false;
    }
    let general = crate::telegram::forum::GENERAL;
    if chat.forum
        && previous.forum_topic_id.unwrap_or(general) != current.forum_topic_id.unwrap_or(general)
    {
        return false;
    }
    if previous.grouped_id.is_some() && previous.grouped_id == current.grouped_id {
        return !previous.is_service && !current.is_service;
    }
    let same_sender = if chat.kind == ChatKind::Saved {
        let (left_id, left_name) = displayed_sender(chat, previous);
        let (right_id, right_name) = displayed_sender(chat, current);
        previous.forwarded_from.is_some() == current.forwarded_from.is_some()
            && left_id == right_id
            && (left_id.is_some() || left_name == right_name)
    } else {
        previous.sender_id.is_some() && previous.sender_id == current.sender_id
    };
    !previous.is_service
        && !current.is_service
        && same_sender
        && previous
            .reply_to
            .as_ref()
            .and_then(|reply| reply.top_message_id)
            == current
                .reply_to
                .as_ref()
                .and_then(|reply| reply.top_message_id)
        && outgoing_layout(chat, previous) == outgoing_layout(chat, current)
        && current.timestamp.abs_diff(previous.timestamp) < 900
}

/// Same incoming message background and optional resource tail for the
/// participant-tag preview and settings previews as for the live history.
pub(super) fn paint_preview_bubble(
    painter: &egui::Painter,
    bubble: Rect,
    app: &RAyugramApp,
    style: AyuBubbleSettings,
) {
    let bg = palette_color("msgInBg");
    painter.rect_filled(bubble, bubble_radii(false, false, false, style), bg);
    if !style.remove_tail {
        let size = egui::vec2(bubble::BUBBLE_TAIL_WIDTH, bubble::BUBBLE_TAIL_HEIGHT);
        painter.image(
            app.assets.bubble_tail.id(),
            Rect::from_min_size(bubble.left_bottom() - size, size),
            Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)),
            bg,
        );
    }
}

pub(super) fn bubble_radii(
    outgoing: bool,
    attached_previous: bool,
    attached_next: bool,
    settings: AyuBubbleSettings,
) -> egui::CornerRadius {
    BubbleRounding::for_message(
        outgoing,
        attached_previous,
        attached_next,
        settings.remove_tail,
    )
    .corner_radius(settings)
}

fn media_needs_bubble(chat: &Chat, message: &Message, attached_previous: bool) -> bool {
    let Some(media) = message.media.as_ref() else {
        return true;
    };
    if matches!(media.kind, MediaKind::Audio | MediaKind::Document) {
        return true;
    }
    if media.kind == MediaKind::Sticker || media.round {
        return false;
    }
    !message.text.is_empty()
        || show_forwarded_header(chat, message)
        || message.reply_to.is_some()
        || (!outgoing_layout(chat, message)
            && !attached_previous
            && matches!(chat.kind, ChatKind::Group | ChatKind::Saved)
            && (displayed_sender(chat, message).0.is_some()
                || displayed_sender(chat, message).1.is_some()))
}

fn media_min_width(
    ui: &egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    message: &Message,
    in_bubble: bool,
) -> f32 {
    if message
        .media
        .as_ref()
        .is_some_and(|media| media.kind == MediaKind::Sticker)
    {
        return 100.0;
    }
    let font_size = 13.0 * f32::from(app.appearance.text_scale_percent) / 100.0;
    let info = bottom_info_width(ui, chat, message, app, font_size).0;
    let status = if outgoing_layout(chat, message) {
        24.0
    } else {
        0.0
    };
    (info + status + 24.0).max(if in_bubble { 200.0 } else { 100.0 })
}

/// Ordinary emoji blocks accepted by Ui::Text::String::toIsolatedEmoji.
fn isolated_emoji(text: &crate::text::entities::TextWithEntities) -> Option<Vec<u32>> {
    use crate::text::entities::EntityKind;
    use crate::ui::emoji_panel::emoji;
    if text.text.is_empty()
        || text.entities.iter().any(|entity| {
            entity.kind.is_link()
                || matches!(
                    entity.kind,
                    EntityKind::CustomEmoji { .. }
                        | EntityKind::Spoiler
                        | EntityKind::Code
                        | EntityKind::Pre { .. }
                        | EntityKind::Blockquote { .. }
                        | EntityKind::FormattedDate { .. }
                )
        })
    {
        return None;
    }
    let mut remaining = text.text.as_str();
    let mut icons = Vec::new();
    while !remaining.is_empty() && icons.len() < 3 {
        let found = emoji::find(remaining)?;
        emoji::sprite_cell(found.index)?;
        icons.push(found.index);
        remaining = &remaining[usize::from(found.byte_len)..];
    }
    remaining.is_empty().then_some(icons)
}

pub(super) fn shot_bubble(ui: &mut egui::Ui, app: &RAyugramApp, chat: &Chat, message: &Message) {
    let settings = &app.ayu.message_shot_settings;
    let mut copy = message.clone();
    if !settings.show_reactions {
        copy.reactions = crate::reactions::model::MessageReactions::new(None);
    }
    if !settings.show_header_decorations {
        copy.post_author = None;
    }
    if settings.reveal_spoilers {
        copy.formatted.entities.retain(|entity| !matches!(entity.kind, crate::text::entities::EntityKind::Spoiler));
    }
    message_bubble(ui, app, chat, &copy, false, false, None, false, &mut Vec::new());
}
fn message_bubble(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    message: &Message,
    attached_previous: bool,
    attached_next: bool,
    album: Option<(album::Kind, &[&Message])>,
    wide_chat: bool,
    action: &mut Vec<MainAction>,
) {
    let bubble_settings = AyuBubbleSettings::new(
        app.ayu.message_bubble_radius as u8,
        app.ayu.wide_multiplier as f32,
        app.ayu.remove_message_tail,
    );
    let discussion_root = app.discussion(chat.id).is_some_and(|thread| thread.is_root(message.id));
    // Broadcast posts always use the incoming bubble style (upstream `context.outbg`).
    let outgoing = outgoing_layout(chat, message);
    let right_aligned = outgoing && !wide_chat;
    let choice=selection::Row::new(ui,app,chat,message,album.map(|(_,parts)|parts),right_aligned);
    // The sender photo takes 40 px out of the opposite 56 px margin.
    let outer_skip = if !discussion_root && app.direct_topics.sender(chat.id).is_none() && has_sender_photo(chat, message, wide_chat) {
        MSG_MARGIN_OUTER - 40.0
    } else {
        MSG_MARGIN_OUTER
    };
    let available_media_width =
        (ui.available_width() - outer_skip - MSG_MARGIN_LEFT_INNER).max(1.0);
    let comments_message = album
        .and_then(|(_, items)| {
            items
                .iter()
                .copied()
                .find(|part| channel_comments(chat, part))
        })
        .unwrap_or(message);
    let comments = channel_comments(chat, comments_message);
    let comments_width = if comments {
        comments_min_width(ui, comments_message)
    } else {
        0.
    };
    let comments_height = if comments {
        COMMENTS_BUTTON_HEIGHT
    } else {
        0.0
    };
    let caption = album.map_or(Some(message), |(kind, items)| album::caption(kind, items));
    let giveaway=message.giveaway.as_deref().filter(|_|!app.ayu.streamer_mode);
    let transcript = notes::transcript(app,chat.id,message);
    let transcribed_round = transcript.is_some() && message.media.as_ref().is_some_and(|m|m.round);
    let caption = caption.filter(|item| giveaway.is_none() && item.call.is_none()
        && (!item.text.is_empty() || transcript.is_some()));
    let text_message = caption.unwrap_or(message);
    let display_text = app.display_text(&text_message.text);
    let masked = app
        .ayu
        .streamer_mode
        .then(|| crate::text::entities::TextWithEntities::plain(display_text));
    let formatted = masked
        .as_ref()
        .or(transcript.as_ref())
        .or_else(|| if app.extras.rendering_shot {None}else{app.translation.displayed(chat.id, text_message)})
        .unwrap_or(&text_message.formatted);
    let cleaned = match crate::ayu::filters::display_text(&formatted.text, app.ayu.filter_zalgo) {
        std::borrow::Cow::Owned(text) => Some(crate::text::entities::TextWithEntities {
            text,
            entities: formatted.entities.clone(),
        }),
        std::borrow::Cow::Borrowed(_) => None,
    };
    let formatted = cleaned.as_ref().unwrap_or(formatted);
    let poll_question = message.poll.as_ref().map(|_| {
        use crate::text::{
            entities::{Entity, EntityKind},
            offsets::Utf16Range,
        };
        let mut question = formatted.clone();
        question.entities.push(Entity::new(
            EntityKind::Bold,
            Utf16Range::new(0, question.text.encode_utf16().count()),
        ));
        question
    });
    let formatted = poll_question.as_ref().unwrap_or(formatted);
    let reactions = inline_reactions::InlineReactions::new(ui, app, chat, message);
    let sender_label = sender_title(app, chat, message)
        .map(|name| crate::ayu::filters::display_text(name, app.ayu.filter_zalgo));
    let sender_name = sender_label.as_deref();
    let topic_badge = forum_badge::topic(app, chat, message, attached_previous);
    let font_size = 13.0 * f32::from(app.appearance.text_scale_percent) / 100.0;
    let layout = if right_aligned {
        Layout::right_to_left(Align::TOP)
    } else {
        Layout::left_to_right(Align::TOP)
    };
    let row = ui.available_rect_before_wrap();
    let tail = &app.assets.bubble_tail;
    let has_status = outgoing && !message.is_service && chat.kind != ChatKind::Channel;
    let keyboard = bot_keyboard::inline(message);
    let media_in_bubble = transcribed_round || keyboard.is_some() || discussion_root || media_needs_bubble(chat, message, attached_previous) || comments;
    let large=keyboard.is_none() && app.appearance.large_emoji && message.media.is_none() && message.web_page.is_none()
        && message.poll.is_none() && message.call.is_none() && !app.ayu.streamer_mode;
    let custom=large.then(||custom_emoji::Grid::parse(formatted,available_media_width)).flatten();
    let emoji=(large&&custom.is_none()).then(||isolated_emoji(formatted)).flatten();
    if album.is_none() && (custom.is_some()||emoji.is_some() || (message.media.is_some() && !media_in_bubble)) {
        let min_media_width = media_min_width(ui, app, chat, message, false).max(comments_width);
        // largeEmojiSize 36, outline 1, and 4 between visible glyphs.
        let emoji_width = emoji
            .as_ref()
            .map_or(0.0, |icons| 40.0 * icons.len() as f32 - 2.0);
        let (date_width, date_height) = if emoji.is_some()||custom.is_some() || message.reply_to.is_some() {
            bottom_info_width(ui, chat, message, app, font_size)
        } else {
            (0.0, 0.0)
        };
        let date_width = date_width + 16.0 + if has_status { 24.0 } else { 0.0 };
        let natural_media = message.media.as_ref().map(|media| {
            media_display_size(
                available_media_width,
                app,
                chat.id,
                media,
                message.id,
                min_media_width,
            )
        });
        let preview = reply::Preview::new(app, chat, message);
        let media_size = if let Some(grid) = &custom {
            Vec2::new(grid.size.x, grid.height(right_aligned, date_height + 4.))
        } else if emoji.is_some() {
            Vec2::new(emoji_width, 38. + if right_aligned { date_height + 8. } else { 0. })
        } else {
            natural_media.unwrap_or_default()
        };
        let surrounding = preview.as_ref().map(|preview| reply::Surrounding::new(
            media_size, available_media_width, preview.optimal_width(ui, app, chat, message),
            Vec2::new(date_width, date_height + 4.), right_aligned,
        ));
        let width = if let Some(layout) = &surrounding {
            layout.width
        } else if let Some(grid)=&custom{
            if right_aligned{grid.size.x.max(date_width)}else{(grid.size.x+6.+date_width).min(available_media_width)}
        }else if emoji.is_some() {
            if right_aligned {
                emoji_width.max(date_width)
            } else {
                emoji_width + 6.0 + date_width
            }
        } else {
            natural_media.map_or(0.0, |size| size.x)
        }
        .max(topic_badge.map_or(0., |topic| {
            forum_badge::width(ui, app, topic).min(available_media_width)
        }));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if right_aligned {
                ui.add_space(
                    (ui.available_width() - width - outer_skip - MSG_MARGIN_LEFT_INNER - choice.shift).max(0.0),
                );
            }
            let outer_margin = egui::Margin {
                left: if right_aligned {
                    outer_skip as i8
                } else {
                    MSG_MARGIN_LEFT_INNER as i8
                },
                right: if right_aligned {
                    MSG_MARGIN_LEFT_INNER as i8
                } else {
                    outer_skip as i8
                },
                top: if attached_previous {
                    0
                } else {
                    MSG_MARGIN_TOP as i8
                },
                bottom: MSG_MARGIN_BOTTOM as i8,
            };
            let mut media_rect = None;
            let mut reply_rect = None;
            egui::Frame::new()
                .outer_margin(outer_margin)
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        if topic_badge.is_none() {
                            unboxed_header(ui, app, chat, message, width, choice.selected, action);
                        }
                        if (!outgoing || (chat.forum && message.sender_id == Some(chat.id)))
                            && !attached_previous
                            && matches!(
                                chat.kind,
                                ChatKind::Group | ChatKind::Channel | ChatKind::Saved
                            )
                            && let Some(sender) = sender_name
                        {
                            let ink = sender_name_color(app, chat, message);
                            author::Header::layout(ui, app, chat, message, sender, 13., ink, width)
                                .show(ui, app, chat, message, action);
                        }
                        if let Some(topic) = topic_badge {
                            forum_badge::paint(ui, app, chat.id, message.id, topic, width, outgoing, action);
                            unboxed_header(ui, app, chat, message, width, choice.selected, action);
                        }
                        let mut child;
                        let (target, media_width) = if let (Some(layout), Some(preview)) = (&surrounding, &preview) {
                            let (panel, inner) = layout.show(ui, app, chat, message, preview, choice.selected, action);
                            reply_rect = Some(panel);
                            child = inner;
                            (&mut child, media_size.x)
                        } else {
                            (&mut *ui, width)
                        };
                        media_rect = if let Some(grid) = &custom {
                            let (rect, _) = target.allocate_exact_size(Vec2::new(media_width, media_size.y), Sense::hover());
                            grid.draw(target, app, rect, right_aligned, choice.selected, action);
                            Some(rect)
                        } else if let Some(icons) = &emoji {
                            let (rect, _) = target.allocate_exact_size(Vec2::new(media_width, media_size.y), Sense::hover());
                            let x = if right_aligned {
                                rect.right() - emoji_width
                            } else {
                                rect.left()
                            };
                            for (index, icon) in icons.iter().enumerate() {
                                let cell = Rect::from_min_size(
                                    egui::pos2(x + index as f32 * 40.0, rect.top()),
                                    Vec2::splat(38.0),
                                );
                                crate::ui::emoji_panel::emoji::paint_large_emoji(
                                    target.painter(),
                                    *icon,
                                    cell,
                                );
                            }
                            Some(rect)
                        } else {
                            show_media(
                                target,
                                app,
                                chat,
                                message,
                                attached_previous,
                                attached_next,
                                right_aligned,
                                bubble_settings,
                                natural_media.map(|size| {
                                    MediaPlacement::new(
                                        size,
                                        egui::CornerRadius::same(bubble_settings.radius_large()),
                                    )
                                }),
                                min_media_width,
                                action,
                            )
                        };
                        if media_rect.is_some() && comments {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            let (bar, _) = ui.allocate_exact_size(
                                Vec2::new(width, COMMENTS_BUTTON_HEIGHT),
                                Sense::hover(),
                            );
                            paint_comments_bar(
                                ui,
                                app,
                                chat,
                                comments_message,
                                bar,
                                bubble_settings,
                                true,
                                &choice,
                                action,
                            );
                            ui.spacing_mut().item_spacing.y = 4.0;
                        }
                        if !reactions.is_empty() {
                            let (rect, _) = ui.allocate_exact_size(
                                Vec2::new(width, reactions.height(width, 0., 0.)),
                                Sense::hover(),
                            );
                            reactions.paint_outside(ui, app, chat, message, rect, action);
                        }
                    });
                });
            if let Some(rect) = media_rect {
                // Keep the reply out of the empty double-click zone.
                let hit = reply_rect.map_or(rect, |panel| rect.union(panel));
                let response = ui.interact(
                    hit,
                    if app.extras.rendering_shot {ui.auto_id_with("preview-message")} else {egui::Id::unique(("message-menu", chat.id, message.id))},
                    Sense::hover(),
                );
                let anchor=notes::date_anchor(ui,app,chat,message,rect,right_aligned,font_size);
                let always=if let Some(grid)=&custom{
                    right_aligned&&grid.always_time()
                } else if emoji.is_some() {
                    right_aligned
                } else {
                    message.media.as_ref().is_some_and(|m|m.round || m.kind==MediaKind::Photo)
                };
                let date = if always || (outgoing&&chat.kind!=ChatKind::Saved&&message.id==chat.top_message)
                    || response.contains_pointer() || message.id<=0 || app.extras.rendering_shot
                    || show_right_action(app, chat, message) && !message.media.as_ref().is_some_and(|m|matches!(m.kind,MediaKind::Video|MediaKind::Gif))
                {
                    Some(paint_bottom_info(
                        ui,
                        app,
                        chat,
                        message,
                        anchor,
                        has_status,
                        if custom.is_some() || emoji.is_some() || message.media.as_ref().is_some_and(|media| {
                            media.kind == MediaKind::Sticker || media.round
                        }) {
                            InfoDisplay::Background
                        } else {
                            InfoDisplay::Image
                        },
                        comments_height,
                        choice.selected,
                    ))
                } else {
                    None
                };
                if choice.active{
                    if choice.selected&&custom.is_none(){ui.painter().rect_filled(rect,6.,palette_color("msgSelectOverlay"));}
                    selection::select_body(ui,rect,chat.id,message);
                    choice.check(ui,chat.id,message,None,row,rect);
                }
                let date = selection::date_hit(ui, app, chat, message, date, None);
                if !choice.active && message.id > 0 {
                    quick_action(ui, app, chat, message, row, hit, date.as_ref(), right_aligned, action);
                }
                message_context_menu(&response, app, chat, message, action);
                if message.id>0 && !choice.active && show_right_action(app, chat, message) {
                    fast_share_button(ui, app, chat, message, anchor, right_aligned, action);
                }
                if !choice.active{
                    notes::fast(ui,app,chat,message,anchor,right_aligned,action);
                }
            }
        });
        return;
    }
    ui.with_layout(layout, |ui| {
        let bubble_max = crate::ui::rich_text::blocks::width_limit(
            ui, formatted, font_size, bubble_settings.max_bubble_width(),
            (ui.available_width() - outer_skip - MSG_MARGIN_LEFT_INNER).max(bubble::MSG_MIN_WIDTH),
        );
        let content_max = bubble_max - 2.0 * MSG_PADDING_X;
        let visual_media = album.is_some_and(|(kind, _)| kind == album::Kind::Grid)
            || !transcribed_round && message.media.as_ref().is_some_and(|media| {
                matches!(
                    media.kind,
                    MediaKind::Photo | MediaKind::Gif | MediaKind::Video
                )
            });
        let file_media = transcribed_round || message.call.is_some() || album.is_some_and(|(kind, _)| kind == album::Kind::Files)
            || message
                .media
                .as_ref()
                .is_some_and(|media| matches!(media.kind, MediaKind::Audio | MediaKind::Document));
        let min_media_width = media_min_width(ui, app, chat, message, true).max(comments_width);
        let mut desired_media_size = message.media.as_ref().map_or(Vec2::ZERO, |media| {
            media_display_size(
                available_media_width,
                app,
                chat.id,
                media,
                message.id,
                min_media_width,
            )
        });
        if message.call.is_some(){desired_media_size=call::SIZE;}
        if transcribed_round || message.media.as_ref().is_some_and(|m|m.voice_waveform.is_some()) {
            let button=super::voice::notes::available(message) && !app.ayu.streamer_mode && !app.extras.rendering_shot
                && message.media.as_ref().is_some_and(|m|app.notes.can_show(app.account.premium,chat.marks.group_level,m));
            // HistoryView::Document::countOptimalSize, 100 samples and 2+1px bars.
            let width = bubble::MSG_FILE_PADDING_LEFT + bubble::MSG_FILE_THUMB_SIZE + bubble::MSG_FILE_THUMB_SKIP
                + 300. + bubble::MSG_FILE_PADDING_RIGHT + if button {38.}else{0.};
            desired_media_size=Vec2::new(width.min(available_media_width),bubble::MSG_FILE_PADDING_TOP+bubble::MSG_FILE_THUMB_SIZE+bubble::MSG_FILE_PADDING_BOTTOM);
        }
        if let Some((kind, parts)) = album {
            desired_media_size.x = if kind == album::Kind::Grid {
                bubble::MSG_MAX_WIDTH.min(available_media_width)
            } else {
                parts
                    .iter()
                    .filter_map(|item| item.media.as_ref())
                    .map(|media| {
                        let title = files::title(media);
                        let title_width = ui
                            .painter()
                            .layout_no_wrap(
                                app.display_text(&title).to_owned(),
                                semibold(font_size),
                                Color32::WHITE,
                            )
                            .size()
                            .x;
                        let thumb_and_margins = if media.width > 0 && media.height > 0 {
                            bubble::MSG_FILE_THUMBED_PADDING_LEFT
                                + bubble::MSG_FILE_THUMBED_SIZE
                                + bubble::MSG_FILE_THUMBED_SKIP
                                + bubble::MSG_FILE_THUMBED_PADDING_RIGHT
                        } else {
                            bubble::MSG_FILE_PADDING_LEFT
                                + bubble::MSG_FILE_THUMB_SIZE
                                + bubble::MSG_FILE_THUMB_SKIP
                                + bubble::MSG_FILE_PADDING_RIGHT
                        };
                        title_width + thumb_and_margins
                    })
                    .fold(bubble::MSG_FILE_MIN_WIDTH, f32::max)
                    .min(available_media_width)
            };
        }
        // upstream inTextPalette / outTextPalette (ui/chat/chat.style:115-146).
        let mut text_colors = if outgoing {
            crate::ui::rich_text::TextColors::outgoing()
        } else {
            crate::ui::rich_text::TextColors::incoming()
        };
        if !outgoing && matches!(chat.kind,ChatKind::Group|ChatKind::Channel|ChatKind::Saved) {
            text_colors.quote = sender_name_color(app,chat,message);
        }
        let spoiler_id = super::spoiler::message_id(ui.ctx(), app.account.id, chat.id, text_message, super::spoiler::Kind::Text);
        let mut reveal_spoilers = !app.extras.rendering_shot
            && ui.data(|data| data.get_temp::<bool>(spoiler_id).unwrap_or(false));
        if choice.selected {
            text_colors.spoiler = palette_color(if outgoing { "msgOutDateFgSelected" } else { "msgInDateFgSelected" });
        }
        let rich_page = text_message.filter_meta.kind == Some(36);
        let natural_text = caption.map(|_| {
            let mut layout = crate::ui::rich_text::blocks::layout(
                ui,
                (app.account.id,chat.id,text_message.id),
                formatted,
                &text_colors,
                content_max,
                reveal_spoilers,
                font_size,
                &app.emoji_panel.media,
            );
            let arranged=rich_page && formatted.text==text_message.formatted.text
                && text_message.rich_tables.as_deref().is_some_and(|tables|{
                    crate::ui::rich_text::tables::arrange(ui,(app.account.id,chat.id,text_message.id),
                        &mut layout,formatted,tables,content_max,font_size,choice.selected)
                });
            if rich_page && !arranged && layout.quotes.is_empty() {
                crate::ui::rich_text::space_markdown_blocks(&mut layout.galley, font_size);
            }
            layout
        });
        let text_width = natural_text.as_ref().map_or(0.0, |text| {
            // Message::bubbleTextualWidth uses the article's layout width.
            // A soft wrap consumes that width even if the next word did not fit.
            if rich_page && text.rows.iter().rev().skip(1).any(|row| !row.ends_with_newline) {
                content_max
            } else {
                text.size().x
            }
        });
        let anonymous_forum_sender = (chat.forum || app.discussion(chat.id).is_some()) && message.sender_id == Some(chat.id);
        // Message::hasFromName for Context::Monoforum.
        let sender = ((giveaway.is_none() || !chat.broadcast) && (app.direct_topics.sender(chat.id).is_none() || outgoing
                || message.sender_id.is_some_and(|sender|sender<0))
            && (!outgoing || chat.direct_messages || anonymous_forum_sender)
            && (!attached_previous || (album.is_some() && chat.kind == ChatKind::Channel))
            && matches!(
                chat.kind,
                ChatKind::Group | ChatKind::Channel | ChatKind::Saved
            ))
        .then_some(sender_name)
        .flatten();
        let sender_color = if outgoing && anonymous_forum_sender {
            palette_color(if choice.selected {"msgOutServiceFgSelected"} else {"msgOutServiceFg"})
        } else {
            author::color(app,chat,message,choice.selected)
        };
        let header_max = if giveaway.is_some() {
            giveaway::WIDTH.min(bubble_max) - 2.0 * MSG_PADDING_X
        } else { content_max };
        let forward = forwarded::Header::layout(ui, app, chat, message, header_max, choice.selected);
        let sender_galley = sender.map(|sender| {
            author::Header::layout(ui, app, chat, message, sender, font_size, sender_color, header_max)
        });
        let (info_width, info_height) = bottom_info_width(ui, chat, message, app, font_size);
        let info_width = if message.call.is_some(){0.}else{info_width + if has_status { 24.0 } else { 0.0 } + 10.0};
        let file_widths = message.media.as_ref()
            .filter(|m| file_media && !transcribed_round && message.call.is_none() && m.voice_waveform.is_none())
            .map(|m| {
                let thumb = m.kind == MediaKind::Document && app.media_content.contains_key(&(chat.id,message.id));
                files::widths(ui,app,m,thumb,font_size,if message.text.is_empty(){info_width}else{0.})
            });
        if let Some((preferred,_))=file_widths {
            desired_media_size.x = desired_media_size.x.max(preferred.min(available_media_width));
        }
        // Message::usesMessageInfoLayout keeps the date over uncaptioned media.
        let reactions_outside = visual_media && caption.is_none() && !reactions.is_empty();
        let reactions_inside = !reactions.is_empty() && !reactions_outside;
        let last_line_width = natural_text
            .as_ref()
            .and_then(|galley| galley.rows.last())
            .map_or(0.0, |last| last.size.x);
        let page = message.web_page.as_deref().filter(|page| !app.ayu.streamer_mode
            && page.data.is_some() && album.is_none() && !visual_media && !file_media);
        let page_below = page.is_some_and(|page| !page.above || caption.is_none());
        // Message::refreshInfoSkipBlock assigns the footer to the last
        // reaction row when present. It must not also widen the last text line.
        let reply_preview = reply::Preview::new(app, chat, message);
        let textual_width = text_width
            .max(forward.as_ref().map_or(0., forwarded::Header::width))
            .max(if reactions_inside || page_below || rich_page || natural_text.as_ref().is_some_and(|g|g.ends_in_quote) {
                info_width
            } else { last_line_width + info_width })
            .max(if reactions_inside {
                reactions.single_row_width() + info_width
            } else {
                0.0
            })
            .max(sender_galley.as_ref().map_or(0.0, |header| header.width(content_max)))
            .max(topic_badge.map_or(0., |topic| forum_badge::width(ui, app, topic)))
            .max(reply_preview.as_ref().map_or(0., |reply| reply.optimal_width(ui, app, chat, message)))
            .max(if message.poll.is_some() || message.checklist.is_some() {
                256.
            } else {
                0.
            })
            .min(content_max);
        let card = page.and_then(|page| web_page::Card::layout(
            ui, page, &text_colors, font_size, content_max, textual_width,
        ));
        let textual_width = card.as_ref().map_or(textual_width, |page| page.width);
        let bubble_width = if visual_media || file_media {
            (textual_width + 2.0 * MSG_PADDING_X).max(desired_media_size.x)
        } else {
            textual_width.max(desired_media_size.x) + 2.0 * MSG_PADDING_X
        }
        .max(keyboard.map_or(0., |k| bot_keyboard::natural_width(ui,k)))
        .max(comments_width)
        .min(bubble_max);
        let bubble_width=if giveaway.is_some(){giveaway::WIDTH.min(bubble_max)}else{bubble_width};
        let giveaway_card=giveaway.map(|g|(g,giveaway::Card::layout(ui,app,g,bubble_width,font_size,
            giveaway::button_ink(app, chat, message, outgoing, choice.selected))));
        let content_width = bubble_width - 2.0 * MSG_PADDING_X;
        let grid = album.and_then(|(kind, items)| {
            (kind == album::Kind::Grid).then(|| {
                let ratios: Vec<_> = items
                    .iter()
                    .filter_map(|part| part.media.as_ref())
                    .map(|media| media.width.max(1) as f32 / media.height.max(1) as f32)
                    .collect();
                album::Grid::new(&ratios, bubble_width)
            })
        });
        let files = album.and_then(|(kind, items)| {
            (kind == album::Kind::Files).then(|| {
                items
                    .iter()
                    .enumerate()
                    .map(|(index, part)| {
                        let media = part.media.as_ref().expect("file group member");
                        let size = media_display_size_with_max_width(
                            app,
                            chat.id,
                            media,
                            part.id,
                            0.,
                            bubble_width,
                        );
                        let caption = if index + 1 < items.len() && !part.text.is_empty() {
                            let formatted = if app.ayu.streamer_mode {
                                std::borrow::Cow::Owned(
                                    crate::text::entities::TextWithEntities::plain(
                                        app.display_text(&part.text),
                                    ),
                                )
                            } else {
                                std::borrow::Cow::Borrowed(
                                    app.translation
                                        .displayed(chat.id, part)
                                        .unwrap_or(&part.formatted),
                                )
                            };
                            let id = super::spoiler::message_id(ui.ctx(),app.account.id,chat.id,part,super::spoiler::Kind::Text);
                            let reveal = !app.extras.rendering_shot && ui.data(|data| data.get_temp::<bool>(id).unwrap_or(false));
                            let galley = crate::ui::rich_text::blocks::layout(
                                ui,
                                (app.account.id,chat.id,part.id),
                                &formatted,
                                &text_colors,
                                content_width,
                                reveal,
                                font_size,
                                &app.emoji_panel.media,
                            );
                            Some((id, reveal, formatted, galley))
                        } else {
                            None
                        };
                        (part, size.y - 6., caption)
                    })
                    .collect::<Vec<_>>()
            })
        });
        let mut media_size = if visual_media {
            // The column bounds both dimensions once. A portrait can be taller than its own bubble is wide.
            let height =
                desired_media_size.y * (bubble_width / desired_media_size.x.max(1.0)).min(1.0);
            let outer = Vec2::new(bubble_width, height);
            grid.as_ref().map_or_else(|| {
                let height = message.media.as_ref().map_or(height, |media| media_frame::photo_height(media,outer));
                Vec2::new(bubble_width,height)
            }, |grid| grid.size)
        } else if file_media {
            let height = files.as_ref().map_or(desired_media_size.y, |files| {
                6. + files
                    .iter()
                    .map(|(_, row_height, caption)| {
                        row_height
                            + caption
                                .as_ref()
                                .map_or(0., |(_, _, _, galley)| galley.size().y)
                    })
                    .sum::<f32>()
            });
            Vec2::new(bubble_width, height)
        } else {
            desired_media_size
        };
        let color = if choice.selected {
            palette_color(if outgoing{"msgOutBgSelected"}else{"msgInBgSelected"})
        }else if outgoing {
            super::saved_appearance::sent_color(app, chat.id).unwrap_or_else(|| palette_color("msgOutBg"))
        } else {
            palette_color("msgInBg")
        };
        let outer_margin = egui::Margin {
            left: if right_aligned {
                outer_skip as i8
            } else {
                MSG_MARGIN_LEFT_INNER as i8
            },
            right: if right_aligned {
                (MSG_MARGIN_LEFT_INNER+choice.shift) as i8
            } else {
                outer_skip as i8
            },
            top: if attached_previous {
                0
            } else {
                MSG_MARGIN_TOP as i8
            },
            bottom: MSG_MARGIN_BOTTOM as i8,
        };
        let text_galley = natural_text;
        let time_size = Vec2::new(info_width, info_height);
        let extra_time = if page_below && !reactions_inside {
            info_height
        } else { text_galley.as_ref().map_or(0.0, |galley| {
            let last_width = galley.rows.last().map_or(0.0, |row| row.size.x);
            if galley.ends_in_quote && !reactions_inside {
                (time_size.y - 4.).max(0.)
            } else if rich_page && !reactions_inside {
                // The article starts below mediaInBubbleSkip. Its date remains
                // anchored to the bottom of the bubble.
                (time_size.y - crate::ui::rich_text::ARTICLE_TOP_SKIP).max(0.)
            } else if !reactions_inside && last_width + info_width > content_width {
                (time_size.y - 5.0).max(0.0)
            } else {
                0.0
            }
        }) };
        // Message::performResizeGetHeight / paintForwardedInfo. Sender
        // and forwarded text use contiguous lines. Only the topic and reply
        // own margins, and an embedded media block adds mediaInBubbleSkip.
        let top_height = sender_galley.as_ref().map_or(0., |_| 18.)
            + forward.as_ref().map_or(0., forwarded::Header::height)
            + reply_preview.as_ref().map_or(0., reply::Preview::height)
            + topic_badge.map_or(0., |_| forum_badge::height() + 6.);
        let media_head = if top_height > 0. { MSG_PADDING_Y + top_height + 5. } else { 0. };
        let paint_header = |ui: &mut egui::Ui, actions: &mut Vec<MainAction>| {
            ui.spacing_mut().item_spacing.y = 0.;
            if let Some(galley) = sender_galley.as_ref() {
                galley.show(ui, app, chat, message, actions);
            }
            if let Some(topic) = topic_badge {
                ui.add_space(3.);
                forum_badge::paint(ui, app, chat.id, message.id, topic, content_width, outgoing, actions);
                ui.add_space(3.);
            }
            if let Some(header) = &forward {
                header.show(ui, app, chat, message, actions);
            }
            if let Some(reply) = &reply_preview {
                reply.show(ui, app, chat, message, content_width, actions);
            }
            ui.spacing_mut().item_spacing.y = 5.;
        };
        let file_top_minus = if file_media && top_height > 0.0 {
            bubble::MSG_FILE_TOP_MINUS
        } else {
            0.0
        };
        if message.media.is_some() || message.call.is_some() {
            media_size.y = (media_size.y - file_top_minus).max(1.0);
        }
        // HistoryView::Document reserves the bottom info alongside the status.
        // Only a constrained bubble needs another line.
        let file_footer = if file_media && message.call.is_none()
            && text_galley.is_none()
            && !reactions_inside
            && file_widths.is_some_and(|(_,minimum)|bubble_width < minimum)
        {
            (info_height - 2.).max(0.)
        } else {
            0.
        };
        let reactions_height = if reactions_inside {
            reactions.height(content_width, info_width, info_height)
        } else {
            0.0
        };
        let text_height = text_galley.as_ref().map_or(0.0, |galley| galley.size().y) + extra_time;
        let bottom_blocks = usize::from(text_galley.is_some()) + usize::from(reactions_inside);
        let bottom_height = text_height
            + reactions_height
            + bottom_blocks.saturating_sub(1) as f32 * 5.0
            + file_footer
            + message.poll.as_ref().map_or(0., |poll| {
                let description = poll_description(ui, app, poll, content_width);
                poll.answers.len() as f32 * POLL_ANSWER_HEIGHT
                    + POLL_SUBTITLE_HEIGHT
                    + POLL_FOOTER_HEIGHT
                    + 10.
                    + description.map_or(0., |galley| galley.size().y + 4.)
                    + if can_add_poll_answer(message, poll) {
                        30.
                    } else {
                        0.
                    }
            })
            + message.checklist.as_ref().map_or(0., |list| {
                (list.items.len() as f32
                    + 1.
                    + if checklist_can_append(message, list) {
                        1.
                    } else {
                        0.
                    })
                    * 30.
            });
        let content_height = if let Some((_,card))=&giveaway_card{
            // The gift starts flush with the top. The last 28 px carry the
            // usual bottom info; reaction rows can share this space.
            media_head+card.height+(reactions_height+13.).max(info_height+10.).max(28.)-16.
        } else if visual_media || file_media {
            top_height + media_size.y + bottom_height
        } else if let Some(card) = &card {
            // The two margins inside the reply and the space before
            // reactions are already included in top_height / bottom_height.
            top_height + card.height + bottom_height + if bottom_blocks != 0 { 5. } else { 0. }
        } else {
            let gap = if message.media.is_some() && bottom_blocks != 0 { 5. } else { 0. };
            top_height + media_size.y + bottom_height + gap
        };
        let bubble_height = if visual_media || file_media {
            media_head + media_size.y + bottom_height
                + if bottom_height > 0.0 { 13.0 } else { 0.0 }
        } else {
            content_height + 16.0
        } + comments_height;
        let bubble_size = Vec2::new(bubble_width, bubble_height);
        let outside_height = if reactions_outside {
            inline_reactions::MEDIA_GAP + reactions.height(bubble_width, 0., 0.)
        } else {
            0.
        };
        let width = if discussion_root { service_width(ui.available_width(), wide_chat).max(bubble_size.x) }
            else { bubble_size.x + f32::from(outer_margin.left + outer_margin.right) };
        let (outer, _) = ui.allocate_exact_size(
            Vec2::new(
                width,
                bubble_size.y + outside_height + keyboard.map_or(0.,bot_keyboard::height) + f32::from(outer_margin.top + outer_margin.bottom),
            ),
            Sense::hover(),
        );
        let left = if discussion_root { (width - bubble_size.x) * 0.5 }
            else { f32::from(outer_margin.left) };
        let bubble = Rect::from_min_size(
            outer.min + Vec2::new(left, f32::from(outer_margin.top)),
            bubble_size,
        );
        let bubble = if message.outgoing && !wide_chat && !app.extras.rendering_shot && !message.local_deleted
            && message.media.is_none() && !discussion_root && !app.ayu.streamer_mode {
            motion::sending(ui,app,chat.id,message.id,bubble)
        } else { bubble };
        if ui.is_rect_visible(bubble) && !app.ayu.streamer_mode && !app.extras.rendering_shot
            && !message.local_deleted && let Some(page) = message.web_page.as_deref()
        {
            web_page::refresh_pending(ui, app, chat.id, message.id, page);
        }
        let mut bubble_settings = bubble_settings;
        if keyboard.is_some() || discussion_root || visual_media && bottom_height == 0.0 && !comments {
            bubble_settings.remove_tail = true;
        }
        let radii = bubble_radii(right_aligned, attached_previous, attached_next || keyboard.is_some(), bubble_settings);
        ui.painter().rect_filled(bubble, radii, color);
        if let Some(k) = keyboard {
            bot_keyboard::paint_inline(ui,app,chat,message,k,bubble.translate(Vec2::new(0.,outside_height)),action);
        }
        let mut info_anchor = bubble;
        if visual_media || file_media {
            let mut top = bubble.top();
            if top_height > 0.0 {
                let rect = Rect::from_min_size(
                    Pos2::new(bubble.left() + 11.0, top + 8.0),
                    Vec2::new(content_width, top_height),
                );
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(rect)
                        .layout(Layout::top_down(Align::Min)),
                    |ui| {
                        paint_header(ui, action);
                    },
                );
                top += media_head;
            }
            let media_rect = Rect::from_min_size(Pos2::new(bubble.left(), top), media_size);
            if bottom_height == 0.0 {
                info_anchor = media_rect;
            }
            let media_radii = egui::CornerRadius {
                nw: if top_height == 0.0 { radii.nw } else { 0 },
                ne: if top_height == 0.0 { radii.ne } else { 0 },
                sw: if bottom_height == 0.0 && !comments {
                    radii.sw
                } else {
                    0
                },
                se: if bottom_height == 0.0 && !comments {
                    radii.se
                } else {
                    0
                },
            };
            if let Some(data)=message.call.as_deref(){
                call::card(ui,app,chat,message,data,media_rect,file_top_minus,action);
            }else if let (Some(grid), Some((_, parts))) = (&grid, album) {
                for (part, cell) in parts.iter().zip(&grid.cells) {
                    let rect = cell.translate(media_rect.min.to_vec2());
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    let mut tile = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt(("album-tile", part.id))
                            .max_rect(rect)
                            .layout(Layout::top_down(Align::Min)),
                    );
                    tile.shrink_clip_rect(rect);
                    if part.local_deleted && app.ayu.semi_transparent_deleted_messages {
                        tile.multiply_opacity(0.7);
                    }
                    show_media(
                        &mut tile,
                        app,
                        chat,
                        part,
                        attached_previous,
                        attached_next,
                        right_aligned,
                        bubble_settings,
                        Some(MediaPlacement {
                            group_spans_row: Some(cell.width() == grid.size.x),
                            ..MediaPlacement::new(rect.size(), grid.corners(*cell, media_radii))
                        }),
                        min_media_width,
                        action,
                    );
                    album_part_menu(ui, rect, app, chat, part, action);
                }
            } else if let Some(files) = files {
                let mut y = (media_rect.top() + 3.0) - file_top_minus;
                for (index, (part, height, caption)) in files.into_iter().enumerate() {
                    let rect = Rect::from_min_size(
                        egui::pos2(media_rect.left(), y),
                        Vec2::new(bubble_width, height),
                    );
                    y += height;
                    let mut item = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt(("album-file", part.id))
                            .max_rect(rect)
                            .layout(Layout::top_down(Align::Min)),
                    );
                    if part.local_deleted && app.ayu.semi_transparent_deleted_messages {
                        item.multiply_opacity(0.7);
                    }
                    let media = part.media.as_ref().expect("file group member");
                    if media.voice_waveform.is_some() {
                        show_media(
                            &mut item,
                            app,
                            chat,
                            part,
                            attached_previous,
                            attached_next,
                            right_aligned,
                            bubble_settings,
                            Some(MediaPlacement::new(rect.size(), egui::CornerRadius::ZERO)),
                            min_media_width,
                            action,
                        );
                    } else {
                        let corners = egui::CornerRadius {
                            nw: if index == 0 { media_radii.nw } else { 0 },
                            sw: if rect.bottom() + 3.0 == media_rect.bottom() {
                                media_radii.sw
                            } else {
                                0
                            },
                            ..Default::default()
                        };
                        show_file_card(
                            &mut item,
                            app,
                            chat,
                            part,
                            media,
                            outgoing,
                            rect.size(),
                            0.,
                            corners,
                            bubble_settings,
                            true,
                            action,
                        );
                    }
                    album_part_menu(ui, rect, app, chat, part, action);
                    if let Some((id, mut reveal, formatted, galley)) = caption {
                        let height = galley.size().y;
                        let rect = Rect::from_min_size(
                            egui::pos2(media_rect.left() + MSG_PADDING_X, y),
                            Vec2::new(content_width, height),
                        );
                        let mut text = ui.new_child(
                            egui::UiBuilder::new()
                                .id_salt(("album-file-caption", part.id))
                                .max_rect(rect)
                                .layout(Layout::top_down(Align::Min)),
                        );
                        if part.local_deleted && app.ayu.semi_transparent_deleted_messages {
                            text.multiply_opacity(0.7);
                        }
                        if let Some(link) = crate::ui::rich_text::show_with_emoji(
                            &mut text,
                            (app.account.id, chat.id, part.id),
                            id,
                            &formatted,
                            galley,
                            &mut reveal,
                            &text_colors,
                            !app.ayu.streamer_mode && app.allows_copy(chat.id, part),
                            outgoing,
                            &app.emoji_panel.media,
                            |id| action.push(MainAction::VisibleInlineEmoji(id)),
                        ) {
                            action.push(MainAction::OpenTextLink(link));
                        }
                        y += height;
                    }
                }
            } else {
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(media_rect)
                        .layout(Layout::top_down(Align::Min)),
                    |ui| {
                        show_media(
                            ui,
                            app,
                            chat,
                            message,
                            attached_previous,
                            attached_next,
                            right_aligned,
                            bubble_settings,
                            Some(MediaPlacement {
                                file_top_minus,
                                ..MediaPlacement::new(media_size, media_radii)
                            }),
                            min_media_width,
                            action,
                        );
                    },
                );
                if choice.selected&&visual_media{ui.painter().rect_filled(media_rect,media_radii,palette_color("msgSelectOverlay"));}
            }
            if bottom_height > 0.0 {
                let rect = Rect::from_min_size(
                    Pos2::new(bubble.left() + 11.0, media_rect.bottom() + 5.0),
                    Vec2::new(content_width, bottom_height),
                );
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(rect)
                        .layout(Layout::top_down(Align::Min)),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 5.0;
                        if let Some(galley) = text_galley {
                            if let Some(link) = crate::ui::rich_text::show_with_emoji(
                                ui,
                                (app.account.id, chat.id, text_message.id),
                                spoiler_id,
                                formatted,
                                galley,
                                &mut reveal_spoilers,
                                &text_colors,
                                !app.ayu.streamer_mode && app.allows_copy(chat.id, text_message),
                                outgoing,
                                &app.emoji_panel.media,
                                |id| action.push(MainAction::VisibleInlineEmoji(id)),
                            ) {
                                action.push(MainAction::OpenTextLink(link));
                            }
                        }
                        if extra_time > 0.0 {
                            ui.add_space(extra_time);
                        }
                        poll_controls(ui, app, chat, message, content_width, action);
                        checklist_controls(ui, app, chat.id, message, content_width, action);
                        if reactions_inside {
                            reactions.show(ui, app, chat, message, action);
                        }
                    },
                );
            }
        } else {
            let inner = Rect::from_min_size(
                bubble.min + Vec2::new(MSG_PADDING_X, MSG_PADDING_Y),
                Vec2::new(content_width, content_height),
            );
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(inner)
                    .layout(Layout::top_down(Align::Min)),
                |ui| {
                    paint_header(ui, action);
                    if let Some((g,card))=&giveaway_card{
                        let top=bubble.top()+media_head;
                        card.show(ui, app, chat, message, g, top, &choice, action);
                        if reactions_inside { ui.add_space((top+card.height+5.-ui.next_widget_position().y).max(0.)); }
                    }
                    if let Some(card) = card.as_ref().filter(|card| card.above) {
                        card.show(ui, app, chat, message, choice.selected, choice.active, action);
                    }
                    show_media(
                        ui,
                        app,
                        chat,
                        message,
                        attached_previous,
                        attached_next,
                        right_aligned,
                        bubble_settings,
                        None,
                        min_media_width,
                        action,
                    );
                    if let Some(galley) = text_galley {
                        if let Some(link) = crate::ui::rich_text::show_with_emoji(
                            ui,
                            (app.account.id, chat.id, message.id),
                            spoiler_id,
                            formatted,
                            galley,
                            &mut reveal_spoilers,
                            &text_colors,
                            !app.ayu.streamer_mode && app.allows_copy(chat.id, message),
                            outgoing,
                            &app.emoji_panel.media,
                            |id| action.push(MainAction::VisibleInlineEmoji(id)),
                        ) {
                            action.push(MainAction::OpenTextLink(link));
                        }
                    }
                    if let Some(card) = card.as_ref().filter(|card| !card.above) {
                        card.show(ui, app, chat, message, choice.selected, choice.active, action);
                    }
                    if extra_time > 0.0 {
                        ui.add_space(extra_time);
                    }
                    poll_controls(ui, app, chat, message, content_width, action);
                    checklist_controls(ui, app, chat.id, message, content_width, action);
                    reactions.show(ui, app, chat, message, action);
                },
            );
        }
        if reactions_outside {
            let rect = Rect::from_min_size(
                bubble.left_bottom() + Vec2::new(0., inline_reactions::MEDIA_GAP),
                Vec2::new(bubble_width, outside_height - inline_reactions::MEDIA_GAP),
            );
            reactions.paint_outside(ui, app, chat, message, rect, action);
        }
        if comments {
            let bar = Rect::from_min_size(
                Pos2::new(bubble.left(), bubble.bottom() - COMMENTS_BUTTON_HEIGHT),
                Vec2::new(bubble_width, COMMENTS_BUTTON_HEIGHT),
            );
            paint_comments_bar(
                ui,
                app,
                chat,
                comments_message,
                bar,
                bubble_settings,
                false,
                &choice,
                action,
            );
        }
        let info_rect = if visual_media && bottom_height == 0.0 {
            info_anchor
        } else {
            bubble
        };
        let hover_info=visual_media && bottom_height==0. && album.is_none()
            && message.media.as_ref().is_some_and(|m|matches!(m.kind,MediaKind::Video|MediaKind::Gif)&&!m.round);
        let show_info=!hover_info || message.id<=0 || app.extras.rendering_shot || ui.rect_contains_pointer(bubble);
        let date = (message.call.is_none() && show_info).then(||paint_bottom_info(
            ui,
            app,
            chat,
            message,
            info_rect,
            has_status,
            if visual_media && bottom_height == 0.0 {
                InfoDisplay::Image
            } else {
                InfoDisplay::Bubble
            },
            comments_height,
            choice.selected,
        ));
        let response = (album.is_none() && !app.extras.rendering_shot).then(|| {
            let mut target = bubble;
            target.max.y += keyboard.map_or(0.,bot_keyboard::height) + outside_height;
            ui.interact(
                target,
                egui::Id::unique(("message-menu", chat.id, message.id)),
                Sense::hover(),
            )
        });
        if choice.active{
            if album.is_none(){selection::select_body(ui,bubble,chat.id,message);}
            choice.check(ui,chat.id,message,album.map(|(_,parts)|parts),row,bubble);
        }
        let date = selection::date_hit(ui, app, chat, message, date, album.map(|(_, parts)| parts));
        if !choice.active && !app.extras.rendering_shot && message.id > 0 {
            quick_action(ui,app,chat,message,row,bubble,date.as_ref(),right_aligned,action);
            reply::corner_button(ui, app, chat, message, bubble, outgoing, action);
        }
        if let Some(response)=response{message_context_menu(&response,app,chat,message,action);}
        if message.id>0 && !choice.active && !app.extras.rendering_shot && show_right_action(app, chat, message) {
            fast_share_button(ui, app, chat, message, bubble, right_aligned, action);
        }
        if !attached_next && !bubble_settings.remove_tail {
            let tail_rect = Rect::from_min_size(
                Pos2::new(
                    if right_aligned {
                        bubble.right()
                    } else {
                        bubble.left() - 6.0
                    },
                    bubble.bottom() - 10.0,
                ),
                Vec2::new(6.0, 10.0),
            );
            let uv = if right_aligned {
                Rect::from_min_max(egui::pos2(1.0, 0.0), egui::pos2(0.0, 1.0))
            } else {
                Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0))
            };
            ui.painter().image(tail.id(), tail_rect, uv, color);
        }
    });
}

fn album_part_menu(
    ui: &egui::Ui,
    rect: Rect,
    app: &RAyugramApp,
    chat: &Chat,
    part: &Message,
    action: &mut Vec<MainAction>,
) {
    if app.extras.rendering_shot {return;}
    let response = ui.interact(
        rect,
        egui::Id::unique(("message-menu", chat.id, part.id)),
        Sense::hover(),
    );
    let selected=selection::ids(ui.ctx(),chat.id);
    if !selected.is_empty()&&!app.extras.rendering_shot {
        if selected.contains(&part.id){ui.painter().rect_filled(rect,0.,palette_color("msgSelectOverlay"));}
        selection::select_body(ui,rect,chat.id,part);
    }
    message_context_menu(&response, app, chat, part, action);
}

/// upstream `HistoryView::Message::paintCommentsButton` is shown for posts whose
/// discussion is linked (`repliesAreComments`/`externalReply`).
fn channel_comments(chat: &Chat, message: &Message) -> bool {
    if !is_channel(chat) || message.is_service || message.local_deleted {
        return false;
    }
    match &message.replies {
        Some(replies) => replies.comments,
        None => false,
    }
}

/// upstream `lng_comments_open_count` / `lng_comments_open_none`.
pub(super) fn comments_label(count: i32) -> String {
    if count <= 0 {
        return "Прокомментировать".to_owned();
    }
    format!(
        "{} {}",
        count,
        plural_ru(count, "комментарий", "комментария", "комментариев")
    )
}

fn comments_pics_width(count: usize) -> f32 {
    if count == 0 {
        24. // historyCommentsIn
    } else {
        COMMENTS_PIC + (count.min(COMMENTS_LIMIT) - 1) as f32 * COMMENTS_STEP
    }
}

fn comments_min_width(ui: &egui::Ui, message: &Message) -> f32 {
    // Message::minWidthForMedia reserves all three faces even before a
    // recent replier arrives, so updating the avatars doesn't resize the post.
    let label = comments_label(message.replies.as_ref().map_or(0, |replies| replies.count));
    let text = ui.painter().layout_no_wrap(label, semibold(13.), Color32::WHITE);
    comments_pics_width(COMMENTS_LIMIT) + COMMENTS_SKIP_LEFT + COMMENTS_SKIP_TEXT
        + 2. * COMMENTS_SKIP_RIGHT + 24. + COMMENTS_UNREAD_SKIP + COMMENTS_UNREAD_SIZE
        + pixel_text_width(&text, ui.ctx().pixels_per_point())
}

fn paint_comments_bar(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    message: &Message,
    bar: Rect,
    settings: AyuBubbleSettings,
    standalone: bool,
    choice: &selection::Row,
    action: &mut Vec<MainAction>,
) {
    let icons = chat_icons(ui.ctx());
    let outgoing = outgoing_layout(chat, message);
    let bubble = palette_color(match (outgoing, choice.selected) {
        (true, true) => "msgOutBgSelected",
        (false, true) => "msgInBgSelected",
        (true, false) => "msgOutBg",
        (false, false) => "msgInBg",
    });
    if standalone {
        let radius = settings.radius_large();
        ui.painter().rect_filled(
            bar,
            egui::CornerRadius {
                nw: 0,
                ne: 0,
                sw: radius,
                se: radius,
            },
            bubble,
        );
    }
    ui.painter().hline(
        bar.x_range(),
        bar.top(),
        egui::Stroke::new(1.0, palette_color(if choice.selected { "msgInDateFgSelected" } else { "msgInDateFg" }).gamma_multiply(0.3)),
    );
    let link = if outgoing {
        palette_color(if choice.selected { "msgFileThumbLinkOutFgSelected" } else { "msgFileThumbLinkOutFg" })
    } else {
        palette_color(if choice.selected { "msgFileThumbLinkInFgSelected" } else { "msgFileThumbLinkInFg" })
    };
    let icon_rect = Rect::from_min_size(
        Pos2::new(bar.left() + COMMENTS_SKIP_LEFT, bar.center().y - 12.0),
        Vec2::splat(24.0),
    );
    let replies = message.replies.as_ref();
    let mut recent = [0; COMMENTS_LIMIT];
    let mut count = 0;
    if let Some(replies) = replies.filter(|_| !app.ayu.streamer_mode) {
        for &id in replies.recent.iter()
            .filter(|&&id| !app.ayu_filters.is_blocked(id))
            .take(COMMENTS_LIMIT)
        {
            recent[count] = id;
            count += 1;
        }
    }
    let unread = replies.is_some_and(|replies| replies.unread > 0);
    if count == 0 {
        paint_icon(ui.painter(), &icons.comments, icon_rect, link);
    } else {
        let top = bar.top() + ((bar.height() - COMMENTS_PIC) * 0.5).floor();
        for (index, &id) in recent[..count].iter().enumerate().rev() {
            let rect = Rect::from_min_size(
                Pos2::new(icon_rect.left() + index as f32 * COMMENTS_STEP, top),
                Vec2::splat(COMMENTS_PIC),
            );
            app.request_avatar(id);
            super::widgets::avatar(
                ui, rect, app.avatar_for(id), forward_peer_name(app, id).unwrap_or_default(), id,
            );
            // GenerateUserpicsInRow clears a two-pixel stroke around each face.
            ui.painter().circle_stroke(rect.center(), COMMENTS_PIC * 0.5, (COMMENTS_STROKE, bubble));
        }
    }
    let text_left = icon_rect.left() + comments_pics_width(count) + COMMENTS_SKIP_TEXT;
    let available = (bar.right() - COMMENTS_SKIP_RIGHT - 24.0 - text_left).max(20.0);
    let font = semibold(13.);
    let label = ellipsize(
        ui,
        &comments_label(replies.map_or(0, |replies| replies.count)),
        font.clone(),
        available - if unread { 12. } else { 0. },
    );
    let text = crate::ui::theme::pixel_text(ui.painter().layout_no_wrap(label, font, link));
    let label_width = text.size().x;
    ui.painter().galley(
        Pos2::new(text_left, bar.center().y - text.size().y * 0.5),
        text, link,
    );
    if unread {
        ui.painter().circle_filled(
            egui::pos2(text_left + label_width + COMMENTS_UNREAD_SKIP + COMMENTS_UNREAD_SIZE / 2., bar.center().y + 0.5),
            COMMENTS_UNREAD_SIZE * 0.5,
            palette_color(match (outgoing, choice.selected) {
                (false, false) => "msgFileInBg",
                (false, true) => "msgFileInBgSelected",
                (true, false) => "msgFileOutBg",
                (true, true) => "msgFileOutBgSelected",
            }),
        );
    }
    let open_rect = Rect::from_min_size(
        Pos2::new(
            bar.right() - COMMENTS_SKIP_RIGHT - 24.0,
            bar.center().y - 12.0,
        ),
        Vec2::splat(24.0),
    );
    paint_icon(ui.painter(), &icons.comments_open, open_rect, link);
    if choice.active {
        return;
    }
    let response = ui.interact(
        bar,
        egui::Id::unique(("message-comments", chat.id, message.id)),
        Sense::click(),
    );
    if response.hovered() {
        ui.painter()
            .rect_filled(bar, 0.0, Color32::from_white_alpha(10));
    }
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        action.push(MainAction::OpenComments(chat.id, message.id));
    }
}

fn display_fast_share(app: &RAyugramApp, chat: &Chat, message: &Message) -> bool {
    if app.ayu.hide_fast_share || !app.allows_forward(chat, message) {
        return false;
    }
    if chat.broadcast {
        return true;
    }
    if chat.kind != ChatKind::Private || message.outgoing {
        return false;
    }
    if message.forwarded_from.is_some() {
        return app.forwarded_from_broadcast(message);
    }
    chat.bot
        && message
            .media
            .as_ref()
            .is_some_and(|media| media.kind != MediaKind::Sticker)
}

fn saved_original(chat: &Chat, message: &Message) -> Option<(i64, i32)> {
    let forward = message.forwarded_from.as_ref()?;
    if chat.kind != ChatKind::Saved || message.local_deleted {
        return None;
    }
    Some((forward.saved_from_peer_id?, forward.saved_from_message_id?))
}

fn show_right_action(app: &RAyugramApp, chat: &Chat, message: &Message) -> bool {
    pins::active(app, chat.id) || display_fast_share(app, chat, message) || saved_original(chat, message).is_some()
}

// ForwardsPrivacyController paints a real incoming bubble, with the tooltip
// above the scroll area and its arrow anchored at the forwarded sender.
pub(super) fn privacy_forward_preview(
    ui: &mut egui::Ui, app: &RAyugramApp, audience: crate::telegram::settings_privacy::Audience,
) {
    use crate::telegram::settings_privacy::Audience;
    use egui::vec2;
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(),101.), Sense::hover());
    if !ui.is_rect_visible(area) { return; }
    super::appearance::paint_wallpaper(ui, &app.appearance, &app.assets.background, area, 0.);
    let style = AyuBubbleSettings::new(app.ayu.message_bubble_radius as u8,
        app.ayu.wide_multiplier as f32, app.ayu.remove_message_tail);
    let painter = ui.painter_at(area);
    let font = FontId::proportional(13.);
    let fg = palette_color("windowFg");
    let service = palette_color("msgInServiceFg");
    let max = (area.width()-42.).max(1.).min(style.max_bubble_width());
    let message = ellipsize(ui,"Чем ворон похож на письменный стол?",font.clone(),max-21.);
    let width = |s:&str,f:FontId|painter.layout_no_wrap(s.to_owned(),f,fg).size().x;
    let offset = width("Передано от ",font.clone());
    let show_avatar = !app.ayu.streamer_mode && app.avatar_for(app.account.id).is_some();
    let left = offset+if show_avatar{21.}else{0.};
    let name = ellipsize(ui,app.display_text(&app.account.name),semibold(13.),(max-21.-left).max(0.));
    let text_width = width(&message,font.clone()).max(left+width(&name,semibold(13.)));
    let bubble = Rect::from_min_size(area.min+vec2(21.,18.),vec2((text_width+21.).min(max),65.));
    paint_preview_bubble(&painter, bubble, app, style);
    let header = bubble.min+vec2(11.,17.);
    painter.text(header,Align2::LEFT_CENTER,"Передано от ",font.clone(),service);
    if show_avatar {
        paint_icon(&painter,app.avatar_for(app.account.id).unwrap(),
            Rect::from_center_size(header+vec2(offset+9.,0.),Vec2::splat(18.)),Color32::WHITE);
    }
    painter.text(header+vec2(left,0.),Align2::LEFT_CENTER,name,semibold(13.),service);
    painter.text(header+vec2(0.,18.),Align2::LEFT_CENTER,message,font.clone(),fg);
    let time = chrono::Local::now().format(if app.ayu.show_message_seconds{"%-H:%M:%S"}else{"%-H:%M"});
    painter.text(bubble.right_bottom()-vec2(9.,12.),Align2::RIGHT_CENTER,time.to_string(),font.clone(),palette_color("msgInDateFg"));
    let tip = match audience {
        Audience::Everyone => "Ссылка на Ваш аккаунт",
        Audience::Nobody => "Простой текст вместо ссылки.",
        Audience::Contacts | Audience::CloseFriends => "Ссылка, если это разрешают настройки ниже",
    };
    let label = ellipsize(ui,tip,font.clone(),area.width()-36.);
    let tw = width(&label,font.clone())+24.;
    let mut clip = ui.clip_rect();
    clip.min.y -= 15.;
    let mut painter = ui.painter().clone();
    painter.set_clip_rect(clip);
    let arrow = header.x+offset+32.;
    let x = (header.x+offset-6.).min(bubble.right()-10.-tw+15.).max(area.left()+27.);
    let tip = Rect::from_min_size(egui::pos2(x,bubble.top()-33.),vec2(tw,32.));
    let x = arrow.clamp(tip.left()+7.,tip.right()-7.);
    let y = tip.bottom();
    let shade = palette_color("toastBg");
    painter.rect_filled(tip,6.,shade);
    painter.add(egui::Shape::convex_polygon(vec![egui::pos2(x-7.,y),egui::pos2(x,y+7.),egui::pos2(x+7.,y)],shade,egui::Stroke::NONE));
    painter.text(tip.center(),Align2::CENTER_CENTER,label,font,palette_color("toastFg"));
}

// AyuGram ayu/ui/components/message_preview.cpp creates a deleted, edited
// incoming message replying to the current account's "Update wehn?".
pub(super) fn settings_preview(ui: &egui::Ui, area: Rect, settings: &crate::ayu::settings::AyuSettings, app: &RAyugramApp) {
    let style = AyuBubbleSettings::new(settings.message_bubble_radius as u8,
        settings.wide_multiplier as f32, settings.remove_message_tail);
    let bubble = Rect::from_min_size(area.min + Vec2::new(22., 18.),
        Vec2::new((area.width() - 90.).max(1.).min(style.max_bubble_width()), 91.));
    let color = palette_color("msgInBg");
    let painter = ui.painter_at(area);
    painter.rect_filled(bubble, bubble_radii(false, false, false, style), color);
    if !style.remove_tail {
        let size = Vec2::new(bubble::BUBBLE_TAIL_WIDTH, bubble::BUBBLE_TAIL_HEIGHT);
        painter.image(app.assets.bubble_tail.id(), Rect::from_min_size(bubble.left_bottom() - size, size),
            Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)), color);
    }
    let quote = Rect::from_min_size(bubble.min + Vec2::splat(10.), Vec2::new(bubble.width() - 21., 40.));
    let filled = !settings.simple_quotes_and_replies;
    let accent = palette_color("msgInServiceFg");
    reply::paint_background(&painter, quote, filled, accent);
    let fg = palette_color("windowFg");
    let sub = palette_color("windowSubTextFg");
    let font = FontId::proportional(13.);
    let name = ellipsize(ui, app.display_text(&app.account.name), semibold(13.), quote.width() - 17.);
    painter.text(quote.min + Vec2::new(11., 2.), Align2::LEFT_TOP, name, semibold(13.), if filled { accent } else { sub });
    painter.text(quote.min + Vec2::new(11., 20.), Align2::LEFT_TOP, "Update wehn?", font.clone(), if filled { fg } else { sub });
    let body = ellipsize(ui, "You need to go outside and touch some grass...", font.clone(), bubble.width() - 20.);
    painter.text(bubble.min + Vec2::new(11., 53.), Align2::LEFT_TOP, body, font.clone(), fg);
    let icons = chat_icons(ui.ctx());
    let time = (chrono::Local::now() - chrono::Duration::hours(1))
        .format(if settings.show_message_seconds { "%-H:%M:%S" } else { "%-H:%M" }).to_string();
    let parts = if settings.replace_bottom_info_with_icons {
        vec![BottomInfoPart::Deleted, BottomInfoPart::Edited, BottomInfoPart::Text(format!(" {time}"))]
    } else {
        let prefix = format!("{} {}", settings.deleted_mark, settings.edited_mark);
        let remaining = bubble.width() - 20. - painter.layout_no_wrap(format!(" {time}"), font.clone(), fg).size().x;
        let prefix = ellipsize(ui, &prefix, font.clone(), remaining);
        vec![BottomInfoPart::Text(format!("{prefix} {time}"))]
    };
    let width = bottom_info_parts_width(ui, &parts, &font);
    paint_date_parts(ui, &icons, &parts, &font, palette_color("msgInDateFg"),
        bubble.right_bottom() - Vec2::new(width + 9., 21.), 0.);
    if !settings.hide_fast_share {
        let center = bubble.right_bottom() + Vec2::new(FAST_SHARE_LEFT, -FAST_SHARE_BOTTOM)
            + Vec2::new(0.5, -0.5) * FAST_SHARE_SIZE;
        painter.circle_filled(center, FAST_SHARE_SIZE * 0.5, palette_color("msgServiceBg"));
        paint_icon(&painter, &icons.fast_share, Rect::from_center_size(center, Vec2::splat(24.)), fg);
    }
}

fn fast_share_button(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    message: &Message,
    anchor: Rect,
    outgoing: bool,
    action: &mut Vec<MainAction>,
) {
    let icons = chat_icons(ui.ctx());
    let original = saved_original(chat, message);
    let pinned = pins::active(app, chat.id);
    let skip = ((anchor.height() - FAST_SHARE_SIZE) * 0.5).clamp(0.0, FAST_SHARE_BOTTOM);
    let left = if outgoing {
        anchor.left() - FAST_SHARE_LEFT - FAST_SHARE_SIZE
    } else {
        anchor.right() + FAST_SHARE_LEFT
    };
    let rect = Rect::from_min_size(
        Pos2::new(left, anchor.bottom() - skip - FAST_SHARE_SIZE),
        Vec2::splat(FAST_SHARE_SIZE),
    );
    let response = ui.interact(
        rect,
        egui::Id::unique(("message-fast-share", chat.id, message.id)),
        Sense::click(),
    );
    ui.painter().circle_filled(
        rect.center(),
        FAST_SHARE_SIZE * 0.5,
        palette_color("msgServiceBg"),
    );
    paint_icon(
        ui.painter(),
        if pinned || original.is_some() { &icons.go_to_original } else { &icons.fast_share },
        Rect::from_center_size(rect.center(), Vec2::splat(24.0)),
        palette_color("windowFg"),
    );
    if pinned {
        // PointState::Outside in the pinned list. Right-clicking the jump
        // link opens the item menu, without text or link-copy actions.
        message_context_menu_at(&response, app, chat, message, action, true);
    }
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if pinned || original.is_some() { "Перейти к исходному сообщению" } else { "Переслать" })
        .clicked()
    {
        if pinned {
            action.push(MainAction::OpenPinnedOriginal(chat.id, message.id));
        } else {
            action.push(original.map_or(MainAction::Forward(chat.id, message.id),
                |(peer, id)| MainAction::OpenSavedOriginal(peer, id)));
        }
    }
}

/// upstream `history_view_bottom_info.cpp:493-660` (`layoutDateText`): marks are
/// inline `IconEmoji`s when `replaceBottomInfoWithIcons` is on.
#[derive(Clone, Debug)]
enum BottomInfoPart {
    Text(String),
    Edited,
    Deleted,
}

// upstream `Telegram/lib_ui/ui/basic.style: emojiSize 18px, emojiPadding 1px`;
// `ayu/edited.png` / `ayu/trash_bin.png` are 20x24 masks.
const EMOJI_SIZE: f32 = 18.0;
const EMOJI_PADDING: f32 = 1.0;
const BOTTOM_INFO_ICON_WIDTH: f32 = 20.0;
const BOTTOM_INFO_ICON_HEIGHT: f32 = 24.0;
// upstream ui/chat/chat.style: maxSignatureSize 144px
const MAX_SIGNATURE_SIZE: f32 = 144.0;

fn saved_timestamp(chat: &Chat, message: &Message) -> Option<i64> {
    let forward = message.forwarded_from.as_ref()?;
    forward
        .saved_date
        .or(match chat.kind {
            ChatKind::Saved => forward.original_date,
            _ => None,
        })
        .filter(|&time| time != 0)
}

fn bottom_info_time(app: &RAyugramApp, chat: &Chat, message: &Message) -> String {
    if let Some(timestamp) = saved_timestamp(chat, message) {
        return crate::model::format_saved_from(timestamp, chrono::Local::now());
    }
    if !app.ayu.show_message_seconds {
        return crate::model::format_message_time(message.timestamp);
    }
    crate::telegram::clock::local_time(message.timestamp)
        .map(|date| date.format("%-H:%M:%S").to_string())
        .unwrap_or_default()
}

/// Qt `QFontMetrics::elidedText` (upstream `msgDateFont->elided`) uses «…».
fn elide_right(ui: &egui::Ui, text: &str, font: FontId, max_width: f32) -> String {
    let fits = |candidate: String| {
        ui.painter()
            .layout_no_wrap(candidate, font.clone(), palette_color("windowFg"))
            .size()
            .x
            <= max_width
    };
    if fits(text.to_owned()) {
        return text.to_owned();
    }
    let mut low = 0;
    let mut high = text.chars().count();
    while low < high {
        let middle = (low + high).div_ceil(2);
        let candidate = format!("{}…", text.chars().take(middle).collect::<String>());
        if fits(candidate) {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    format!("{}…", text.chars().take(low).collect::<String>())
}

fn bottom_info_parts(
    ui: &egui::Ui,
    chat: &Chat,
    message: &Message,
    app: &RAyugramApp,
    font_size: f32,
) -> (Vec<BottomInfoPart>, bool) {
    let font = FontId::proportional(font_size);
    let with_icons = app.ayu.replace_bottom_info_with_icons;
    // upstream `Message::displayedEditDate` (history_view_message.cpp:7303):
    // `hideEditedBadge()` (MessageFlag::HideEdited) hides the edited mark.
    let edited = bottom_tooltip::displayed_edit(chat, message).is_some();
    let time = bottom_info_time(app, chat, message);
    let author_raw = message
        .post_author
        .as_deref()
        .map(|author| app.display_text(author))
        .unwrap_or_default();
    let signature = crate::ayu::filters::display_text(author_raw, app.ayu.filter_zalgo);
    let author_raw = signature.as_ref();
    // `history_view_bottom_info.cpp:559-572`: the author is elided so that the
    // author plus `afterAuthor` fits `maxSignatureSize`.
    let after_width = {
        let mut after = String::default();
        if !author_raw.is_empty() {
            after.push_str(if with_icons && edited { " " } else { ", " });
        }
        if !with_icons && edited && !app.ayu.edited_mark.is_empty() {
            after.push_str(&app.ayu.edited_mark);
            after.push(' ');
        }
        after.push_str(&time);
        info_label_width(ui, after, &font)
    };
    let author = if author_raw.is_empty() {
        String::default()
    } else {
        let width = info_label_width(ui, author_raw.to_owned(), &font);
        if width + after_width > MAX_SIGNATURE_SIZE {
            elide_right(
                ui,
                author_raw,
                font,
                (MAX_SIGNATURE_SIZE - after_width).max(0.0),
            )
        } else {
            author_raw.to_owned()
        }
    };
    let elided = author != author_raw;
    let mut parts = Vec::new();
    if with_icons {
        if message.local_deleted {
            parts.push(BottomInfoPart::Deleted);
            if !edited {
                parts.push(BottomInfoPart::Text(" ".to_owned()));
            }
        }
        if !author.is_empty() {
            parts.push(BottomInfoPart::Text(author));
            parts.push(BottomInfoPart::Text(
                if edited { " " } else { ", " }.to_owned(),
            ));
        }
        if edited {
            parts.push(BottomInfoPart::Edited);
            parts.push(BottomInfoPart::Text(" ".to_owned()));
        }
        parts.push(BottomInfoPart::Text(time));
    } else {
        let mut text = String::default();
        if message.local_deleted {
            text.push_str(&app.ayu.deleted_mark);
            text.push(' ');
        }
        if !author.is_empty() {
            text.push_str(&author);
            text.push_str(", ");
        }
        if edited {
            text.push_str(&app.ayu.edited_mark);
            text.push(' ');
        }
        text.push_str(&time);
        parts.push(BottomInfoPart::Text(text));
    }
    (parts, elided)
}

fn info_label_width(ui: &egui::Ui, text: String, font: &FontId) -> f32 {
    let g = ui.painter().layout_no_wrap(text, font.clone(), palette_color("windowFg"));
    crate::ui::theme::label_width(&g)
}

fn bottom_info_parts_width(ui: &egui::Ui, parts: &[BottomInfoPart], font: &FontId) -> f32 {
    parts
        .iter()
        .map(|part| match part {
            BottomInfoPart::Text(text) => info_label_width(ui, text.clone(), font),
            BottomInfoPart::Edited | BottomInfoPart::Deleted => BOTTOM_INFO_ICON_WIDTH,
        })
        .sum()
}

/// Width of the date block plus the views slot (`historyViewsSpace` +
/// `historyViewsWidth` + count), used to reserve space in the bubble.
fn bottom_info_width(
    ui: &egui::Ui,
    chat: &Chat,
    message: &Message,
    app: &RAyugramApp,
    font_size: f32,
) -> (f32, f32) {
    let font = FontId::proportional(font_size);
    let (parts, _) = bottom_info_parts(ui, chat, message, app, font_size);
    let date = bottom_info_parts_width(ui, &parts, &font);
    let views = message.views.filter(|n| *n >= 0).map_or(0.0, |views| {
        let count = crate::model::compact_count(views.max(1) as u32);
        VIEWS_SPACE
            + VIEWS_WIDTH
            + info_label_width(ui, count, &font)
    });
    let replies = message
        .replies
        .as_ref()
        .filter(|replies| !replies.comments && replies.count != 0)
        .map_or(0.0, |replies| {
            let count = crate::model::compact_count(replies.count.unsigned_abs());
            VIEWS_SPACE
                + VIEWS_WIDTH
                + info_label_width(ui, count, &font)
        });
    let line_height = ui
        .painter()
        .layout_no_wrap("A".to_owned(), font, palette_color("windowFg"))
        .size()
        .y;
    let pin = if message.pinned && !pins::active(app, chat.id) { HISTORY_PIN_WIDTH } else { 0.0 };
    (date + views + replies + pin, line_height)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum InfoDisplay {
    Bubble,
    Image,
    Background,
}

fn paint_date_parts(
    ui: &egui::Ui,
    icons: &ChatIcons,
    parts: &[BottomInfoPart],
    font: &FontId,
    time_color: Color32,
    start: Pos2,
    emoji_y: f32,
) {
    let Pos2 { x: mut cursor, y: line_top } = start;
    for part in parts {
        match part {
            BottomInfoPart::Text(text) => {
                let galley = ui
                    .painter()
                    .layout_no_wrap(text.clone(), font.clone(), time_color);
                let galley = crate::ui::theme::pixel_text(galley);
                let width = galley.size().x;
                ui.painter()
                    .galley(Pos2::new(cursor, line_top), galley, time_color);
                cursor += width;
            }
            BottomInfoPart::Edited | BottomInfoPart::Deleted => {
                let texture = if matches!(part, BottomInfoPart::Edited) {
                    &icons.edited
                } else {
                    &icons.deleted
                };
                paint_icon(
                    ui.painter(),
                    texture,
                    Rect::from_min_size(
                        Pos2::new(cursor + EMOJI_PADDING, line_top + emoji_y),
                        Vec2::new(BOTTOM_INFO_ICON_WIDTH, BOTTOM_INFO_ICON_HEIGHT),
                    ),
                    time_color,
                );
                cursor += BOTTOM_INFO_ICON_WIDTH;
            }
        }
    }
}

// ui/chat/chat_style.cpp:823..828. The timestamp over a photo is
// pill-shaped. Unwrapped media share the small chat bubble corners.
fn service_bg_radius(app: &RAyugramApp) -> u8 {
    AyuBubbleSettings::new(app.ayu.message_bubble_radius as u8,
        app.ayu.wide_multiplier as f32, app.ayu.remove_message_tail).radius_small()
}

fn paint_bottom_info(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    message: &Message,
    bubble: Rect,
    has_status: bool,
    mode: InfoDisplay,
    comments_height: f32,
    selected:bool,
) -> Rect {
    if app.extras.rendering_shot && !app.ayu.message_shot_settings.show_date {
        return Rect::NOTHING;
    }
    let on_image = mode != InfoDisplay::Bubble;
    let font_size = 13.0 * f32::from(app.appearance.text_scale_percent) / 100.0;
    let font = FontId::proportional(font_size);
    let icons = chat_icons(ui.ctx());
    let outgoing = outgoing_layout(chat, message);
    // upstream HistoryView::Message::drawInfo: msgDateFg / msgDateImgFg.
    let time_color = if mode == InfoDisplay::Background {
        Color32::WHITE
    } else if on_image {
        palette_color("msgDateImgFg")
    } else if outgoing {
        palette_color(if selected { "msgOutDateFgSelected" } else { "msgOutDateFg" })
    } else {
        palette_color(if selected { "msgInDateFgSelected" } else { "msgInDateFg" })
    };
    // upstream chat_style.style: historyViewsInIcon msgInDateFg,
    // historyViewsOutIcon historyOutIconFg, historyViewsInvertedIcon
    // historySendingInvertedIconFg.
    let views_icon_color = if on_image {
        palette_color("historySendingInvertedIconFg")
    } else if outgoing {
        palette_color(if selected { "historyOutIconFgSelected" } else { "historyOutIconFg" })
    } else {
        time_color
    };
    let (parts, elided) = bottom_info_parts(ui, chat, message, app, font_size);
    let date_width = bottom_info_parts_width(ui, &parts, &font);
    let info_edge = bubble.right()
        - match mode {
            InfoDisplay::Bubble => 9.0,
            InfoDisplay::Image => 12.0,
            InfoDisplay::Background => 8.0,
        };
    let right = info_edge - if has_status { 24.0 } else { 0.0 };
    let bottom = bubble.bottom()
        - match mode {
            InfoDisplay::Bubble => comments_height + 3.0,
            InfoDisplay::Image => 6.0,
            InfoDisplay::Background => 2.0,
        };
    let line_height = ui
        .painter()
        .layout_no_wrap("A".to_owned(), font.clone(), palette_color("windowFg"))
        .size()
        .y;
    let line_top = bottom - line_height;
    // upstream text_renderer.cpp:776: emojiY = (font->height - st::emojiSize) / 2.
    let emoji_y = ((line_height as i32 - EMOJI_SIZE as i32) / 2) as f32;
    // upstream BottomInfo::paint (history_view_bottom_info.cpp:342-365):
    // views sit left of the date: space 8, text, 20px icon slot at -15 from
    // the first line bottom; replies follow further left with the same metrics.
    #[derive(Clone, Copy)]
    enum BottomStatIcon {
        Views,
        Replies,
    }
    struct BottomStat {
        text: String,
        text_left: f32,
        icon_left: f32,
        icon: BottomStatIcon,
    }
    let mut stats: Vec<BottomStat> = Vec::new();
    let mut stats_right = right - date_width;
    let pin_left = (message.pinned && !pins::active(app, chat.id)).then(|| {
        stats_right -= HISTORY_PIN_WIDTH;
        stats_right
    });
    if let Some(views) = message.views.filter(|n| *n >= 0) {
        let text = crate::model::compact_count(views.max(1) as u32);
        let width = info_label_width(ui, text.clone(), &font);
        let text_left = stats_right - VIEWS_SPACE - width;
        stats.push(BottomStat {
            text,
            text_left,
            icon_left: text_left - VIEWS_WIDTH,
            icon: BottomStatIcon::Views,
        });
        stats_right = text_left - VIEWS_WIDTH;
    }
    if let Some(replies) = message
        .replies
        .as_ref()
        .filter(|replies| !replies.comments && replies.count != 0)
    {
        let text = crate::model::compact_count(replies.count.unsigned_abs());
        let width = info_label_width(ui, text.clone(), &font);
        let text_left = stats_right - VIEWS_SPACE - width;
        stats.push(BottomStat {
            text,
            text_left,
            icon_left: text_left - VIEWS_WIDTH,
            icon: BottomStatIcon::Replies,
        });
        stats_right = text_left - VIEWS_WIDTH;
    }
    if on_image {
        let background = Rect::from_min_max(
            Pos2::new(
                stats_right - MSG_DATE_IMG_PADDING.x,
                line_top - MSG_DATE_IMG_PADDING.y,
            ),
            Pos2::new(
                info_edge + MSG_DATE_IMG_PADDING.x,
                bottom + MSG_DATE_IMG_PADDING.y,
            ),
        );
        ui.painter().rect_filled(
            background,
            if mode==InfoDisplay::Background { f32::from(service_bg_radius(app)) } else { background.height() * 0.5 },
            if mode == InfoDisplay::Background {
                palette_color(if selected{"msgServiceBgSelected"}else{"msgServiceBg"})
            } else {
                Color32::from_black_alpha(84)
            },
        );
    }
    paint_date_parts(ui, &icons, &parts, &font, time_color, Pos2::new(right - date_width, line_top), emoji_y);
    for stat in &stats {
        let galley = ui
            .painter()
            .layout_no_wrap(stat.text.clone(), font.clone(), time_color);
        let galley = crate::ui::theme::pixel_text(galley);
        ui.painter()
            .galley(Pos2::new(stat.text_left, line_top), galley, time_color);
        let icon = Rect::from_min_size(Pos2::new(stat.icon_left, bottom - 15.0), VIEWS_ICON_SIZE);
        let texture = match stat.icon {
            BottomStatIcon::Views => &icons.views,
            BottomStatIcon::Replies => &icons.replies,
        };
        paint_icon(ui.painter(), texture, icon, views_icon_color);
    }
    if let Some(left) = pin_left {
        let rect = Rect::from_min_size(Pos2::new(left, bottom - 18.0), Vec2::splat(18.0));
        paint_icon(ui.painter(), &icons.pinned, rect, views_icon_color);
    }
    if has_status {
        let read = chat.kind == ChatKind::Saved || message.id <= chat.read_outbox_max_id;
        let texture = if read {
            &app.assets.history_received
        } else {
            &app.assets.history_sent
        };
        let size = Vec2::new(if read { 18.0 } else { 13.0 }, 11.0);
        let rect = Rect::from_min_size(Pos2::new(info_edge - size.x, bottom - size.y), size);
        paint_icon(
            ui.painter(),
            texture,
            rect,
            if on_image {
                palette_color("msgDateImgFg")
            } else {
                palette_color(if selected { "historyOutIconFgSelected" } else { "historyOutIconFg" })
            },
        );
    }
    let date = Rect::from_min_max(
        egui::pos2(right - date_width, line_top),
        egui::pos2(info_edge, bottom),
    );
    let views_left = stats.iter().find(|s| matches!(s.icon, BottomStatIcon::Views)).map(|s| s.icon_left);
    bottom_tooltip::show(ui, app, chat, message, date, views_left, elided);
    date
}

pub(super) fn media_display_size(
    available_width: f32,
    app: &RAyugramApp,
    chat_id: i64,
    media: &MediaPreview,
    message_id: i32,
    min_width: f32,
) -> Vec2 {
    let max_width: f32 = match media.kind {
        MediaKind::Photo => 430.0,
        MediaKind::Gif => 320.0,
        MediaKind::Video => 430.0,
        MediaKind::Sticker => 224.0,
        MediaKind::Audio if media.song.is_some() => bubble::MSG_FILE_MIN_WIDTH,
        MediaKind::Audio => 320.0,
        MediaKind::Document => bubble::MSG_FILE_MIN_WIDTH,
    };
    if media.round {
        return Vec2::splat(available_width.clamp(1.,360.));
    }
    media_display_size_with_max_width(
        app,
        chat_id,
        media,
        message_id,
        min_width,
        max_width.min(available_width),
    )
}

#[allow(clippy::too_many_arguments)]
fn media_display_size_with_max_width(
    app: &RAyugramApp,
    chat_id: i64,
    media: &MediaPreview,
    message_id: i32,
    min_width: f32,
    max_width: f32,
) -> Vec2 {
    let max_width = max_width.max(1.0);
    if matches!(media.kind, MediaKind::Audio | MediaKind::Document) {
        let thumbed = media.kind == MediaKind::Document
            && app.media_content.contains_key(&(chat_id, message_id));
        let (padding_top, padding_bottom, thumb_size) = if thumbed {
            (
                bubble::MSG_FILE_THUMBED_PADDING_TOP,
                bubble::MSG_FILE_THUMBED_PADDING_BOTTOM,
                bubble::MSG_FILE_THUMBED_SIZE,
            )
        } else {
            (
                bubble::MSG_FILE_PADDING_TOP,
                bubble::MSG_FILE_PADDING_BOTTOM,
                bubble::MSG_FILE_THUMB_SIZE,
            )
        };
        return Vec2::new(max_width, padding_top + thumb_size + padding_bottom);
    }
    let (source_width, source_height) = if media.width > 0 && media.height > 0 {
        (media.width, media.height)
    } else {
        app.media_content
            .get(&(chat_id, message_id))
            .map_or((1, 1), |content| (content.width, content.height))
    };
    let scale = (max_width / source_width.max(1) as f32)
        .min(max_width / source_height.max(1) as f32)
        .min(1.0);
    let size = Vec2::new(
        (source_width as f32 * scale).max(1.0),
        (source_height as f32 * scale).max(1.0),
    );
    if media.kind == MediaKind::Sticker {
        return size;
    }
    Vec2::new(size.x.max(min_width.min(max_width)), size.y.max(100.0))
}

#[allow(clippy::too_many_arguments)]
#[derive(Clone, Copy)]
struct MediaPlacement {
    size: Vec2,
    radii: egui::CornerRadius,
    file_top_minus: f32,
    group_spans_row: Option<bool>,
}

impl MediaPlacement {
    fn new(size: Vec2, radii: egui::CornerRadius) -> Self {
        Self {
            size,
            radii,
            file_top_minus: 0.,
            group_spans_row: None,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn show_media(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    message: &Message,
    attached_previous: bool,
    attached_next: bool,
    right_aligned: bool,
    bubble_settings: AyuBubbleSettings,
    layout_override: Option<MediaPlacement>,
    min_width: f32,
    action: &mut Vec<MainAction>,
) -> Option<Rect> {
    let chat_id = chat.id;
    let outgoing = outgoing_layout(chat, message);
    let media = message.media.as_ref()?;
    let key = (chat_id, message.id);
    let content = app.media_content.get(&key);
    let size = layout_override.map_or_else(
        || {
            media_display_size(
                ui.available_width(),
                app,
                chat_id,
                media,
                message.id,
                min_width,
            )
        },
        |layout| layout.size,
    );
    let transcribed_round=media.round && !app.ayu.streamer_mode && !app.extras.rendering_shot && app.notes.text(key,media).is_some();
    if (transcribed_round||media.voice_waveform.is_some()) && !media.spoiler && media.ttl_seconds.is_none() {
        let area=Rect::from_min_size(ui.next_widget_position(),size);
        let toggle=notes::show_transcribe(ui,app,chat,message,area,action);
        let radii = bubble_radii(right_aligned, attached_previous, attached_next, bubble_settings);
        let (rect, play) = crate::ui::voice::voice_player(
            ui,
            app,
            toggle,
            key,
            media,
            size,
            outgoing,
            layout_override.map_or(0., |l| l.file_top_minus),
            radii,
        );
        if toggle {
            let top=rect.top()+bubble::MSG_FILE_PADDING_TOP-layout_override.map_or(0.,|l|l.file_top_minus);
            let button=Rect::from_min_size(Pos2::new(rect.right()-39.,top),Vec2::new(28.,22.));
            notes::toggle(ui,app,chat,message,button,false,action);
        }
        if let Some(op)=play {
            action.push(MainAction::PlayVoice(key,op));
        }
        return Some(rect);
    }
    if matches!(media.kind, MediaKind::Audio | MediaKind::Document) {
        let top_minus = layout_override.map_or(0.0, |layout| layout.file_top_minus);
        let radii = bubble_radii(right_aligned, attached_previous, attached_next, bubble_settings);
        return Some(show_file_card(
            ui,
            app,
            chat,
            message,
            media,
            outgoing,
            size,
            top_minus,
            radii,
            bubble_settings,
            false,
            action,
        ));
    }
    let radii = if media.kind == MediaKind::Sticker {
        egui::CornerRadius::same(bubble_settings.radius_small())
    } else if media.round {
        egui::CornerRadius::same((size.x.min(size.y) * 0.5).round() as u8)
    } else if let Some(layout) = layout_override {
        layout.radii
    } else {
        bubble_radii(right_aligned, attached_previous, attached_next, bubble_settings)
    };
    let spoiler = media.spoiler.then(|| {
        super::spoiler::message_id(ui.ctx(), app.account.id, chat_id, message, super::spoiler::Kind::Image)
            .with(media.id)
    });
    if let Some(id) = spoiler {
        let revealed = !app.ayu.streamer_mode && if app.extras.rendering_shot {
            app.ayu.message_shot_settings.reveal_spoilers && media.ttl_seconds.is_none()
        } else {
            ui.data(|data| data.get_temp::<bool>(id).unwrap_or(false))
        };
        if !revealed {
            let interactive = !app.extras.rendering_shot && !app.ayu.streamer_mode;
            let (rect, response) = ui.allocate_exact_size(size, if interactive { Sense::click() } else { Sense::hover() });
            if !ui.is_rect_visible(rect) { return Some(rect); }
            if media.ttl_seconds.is_some() {
                ui.painter().rect_filled(rect, radii, palette_color("windowBgOver"));
                let label = if media.ttl_seconds == Some(i32::MAX) { "Открыть один раз" } else { media.kind.label() };
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, FontId::proportional(13.), palette_color("windowFg"));
            } else {
                let thumb = media.blurred_thumbnail.as_deref().filter(|_| !app.ayu.streamer_mode);
                super::spoiler::image(ui.painter(), rect, radii, id, thumb, 1.);
            }
            if interactive && response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                super::spoiler::reveal(ui.ctx(), id);
                if content.is_none() && media.ttl_seconds.is_none() && !app.loading_media.contains(&key)
                    && (!message.local_deleted || media.archived)
                {
                    action.push(MainAction::LoadMedia(chat_id, message.id, media.id));
                }
            }
            return Some(rect);
        }
    }

    #[cfg(windows)]
    if media.round && media.ttl_seconds.is_none() && !media.spoiler && !message.local_deleted {
        return notes::show(ui,app,chat,message,size,action);
    }
    let opens_viewer = super::media_view::openable(app, message);
    let pack = sticker::reference(app, media);
    if media.kind == MediaKind::Sticker && !app.ayu.streamer_mode && !app.extras.rendering_shot
        && ui.is_rect_visible(Rect::from_min_size(ui.next_widget_position(), size))
        && app.emoji_panel.media.items(crate::telegram::stickers::Shelf::Favorites).is_none() {
        action.push(MainAction::Sticker(sticker::Action::Warm));
    }

    if let Some(content) = content {
        let (rect, response) = ui.allocate_exact_size(
            size,
            if media.geo.is_some() || opens_viewer || pack.is_some() {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        if !ui.is_rect_visible(rect) {
            return Some(rect);
        }
        action.push(MainAction::TouchMedia(chat_id, message.id));
        let animate = match media.kind {
            MediaKind::Sticker => super::power::effective(ui.ctx()).chat_stickers,
            MediaKind::Gif | MediaKind::Video => super::auto_download::allowed(app,chat,media),
            _ => true,
        };
        let loop_animation = media.kind != MediaKind::Sticker || app.appearance.loop_animated_stickers;
        let (texture, next_frame) = content.frame_with_loop(animate, loop_animation);
        #[cfg(windows)]
    let inline = if animate && !message.local_deleted && !app.extras.rendering_shot
            && layout_override.and_then(|l|l.group_spans_row)!=Some(false)
            && let Some(item)=super::auto_download::Visible::new(chat_id,message.id,media) {
            action.push(MainAction::InlineVideo(item));
            Some(item)
        } else {None};
    #[cfg(windows)]
    let playing = inline.and_then(|item| app.autoplay.texture(item));
        #[cfg(not(windows))]
        let playing:Option<&egui::TextureHandle>=None;
        if let Some(delay) = next_frame {
            ui.ctx().request_repaint_after(delay);
        }
        media_frame::paint(ui.painter(), playing.unwrap_or(texture), content, media, rect, radii,
            layout_override.is_some_and(|layout| layout.group_spans_row.is_some()));
        if let Some(id) = spoiler && media.ttl_seconds.is_none() && !app.extras.rendering_shot {
            super::spoiler::image(ui.painter(), rect, radii, id, media.blurred_thumbnail.as_deref(),
                super::spoiler::opacity(ui.ctx(), id, true));
        }
        if let Some(pack) = pack {
            if response.clone().on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                action.push(MainAction::Sticker(sticker::Action::Open(chat_id, pack)));
            }
        } else if opens_viewer && response.clone().on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            action.push(MainAction::OpenMedia(chat_id, message.id));
        }
        if let Some(geo) = &media.geo {
            let icons = chat_icons(ui.ctx());
            // Location::draw aligns the bottom of both 44 px masks with the coordinate.
            let pin = Rect::from_min_size(rect.center() - Vec2::new(22.0, 44.0), Vec2::splat(44.0));
            let painter = ui.painter().with_clip_rect(rect);
            paint_icon(&painter, &icons.map_pin, pin, palette_color("mapPointDrop"));
            paint_icon(
                &painter,
                &icons.map_pin_inner,
                pin,
                palette_color("mapPointDot"),
            );
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                ui.ctx().open_url(egui::OpenUrl::new_tab(geo.map_url()));
            }
        }
        match media.kind {
            MediaKind::Video => {
                let center = rect.center();
                let grouped = layout_override.and_then(|layout| layout.group_spans_row);
                if playing.is_none() && grouped.is_some() {
                    let controls = chat_icons(ui.ctx());
                    ui.painter().circle_filled(
                        center,
                        (GROUP_VIDEO_CONTROL_SIZE * 0.5).min(rect.width().min(rect.height()) * 0.5),
                        palette_color("msgDateImgBg"),
                    );
                    paint_icon(
                        ui.painter(),
                        &controls.grouped_play,
                        Rect::from_center_size(center, Vec2::splat(32.)),
                        palette_color("historyFileThumbIconFg"),
                    );
                } else if playing.is_none() {
                    paint_icon(
                        ui.painter(),
                        &app.assets.video_play_bg,
                        Rect::from_center_size(center, Vec2::splat(60.0)),
                        Color32::from_black_alpha(127),
                    );
                    paint_icon(
                        ui.painter(),
                        &app.assets.video_play,
                        Rect::from_center_size(center, Vec2::splat(36.0)),
                        Color32::WHITE,
                    );
                }
                if let Some(duration) = media.duration {
                #[cfg(windows)]
                if !media.round && grouped.is_none()
                    && let Some(progress) = inline.and_then(|item| app.autoplay.progress(item)) {
                    web_page::video::status(ui, rect, duration, Some(progress));
                    return Some(rect);
                }
                    let seconds = duration.round().max(0.0) as u64;
                    media_badge(
                        ui,
                        if media.round { rect.left_bottom() + Vec2::new(4., -4.) }
                        else { rect.left_top() + Vec2::splat(4.) },
                        if media.round { Align2::LEFT_BOTTOM } else { Align2::LEFT_TOP },
                        format!("{:02}:{:02}", seconds / 60, seconds % 60),
                    );
                }
            }
            MediaKind::Gif => {
                if layout_override.and_then(|layout| layout.group_spans_row) != Some(false)
                    && (ui.rect_contains_pointer(rect) || app.extras.rendering_shot || message.id<=0
                        || outgoing && chat.kind!=ChatKind::Saved && message.id==chat.top_message && !media_needs_bubble(chat,message,attached_previous)) {
                    media_badge(
                        ui,
                        rect.left_top() + Vec2::splat(4.),
                        Align2::LEFT_TOP,
                        "GIF".into(),
                    );
                }
            }
            _ => {}
        }
        return Some(rect);
    }

    let failed = app.failed_media.contains(&key);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if !ui.is_rect_visible(rect) {
        return Some(rect);
    }
    ui.painter().rect_filled(
        rect,
        layout_override.map_or(egui::CornerRadius::same(6), |layout| layout.radii),
        palette_color("windowBgOver"),
    );
    let text = if media.geo.is_some() {
        "Открыть карту"
    } else if message.local_deleted && !media.archived {
        "Вложение не сохранено"
    } else if failed {
        "Повторить загрузку"
    } else if app.loading_media.contains(&key) {
        "Загрузка…"
    } else {
        media.kind.label()
    };
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(13.0),
        palette_color("windowSubTextFg"),
    );
    if let Some(geo) = &media.geo
        && response
            .clone()
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    {
        ui.ctx().open_url(egui::OpenUrl::new_tab(geo.map_url()));
        return Some(rect);
    }
    if let Some(pack) = pack.filter(|_| !failed) {
        if response.clone().on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            action.push(MainAction::Sticker(sticker::Action::Open(chat_id, pack)));
            return Some(rect);
        }
    } else if opens_viewer && !failed && response.clicked() {
        action.push(MainAction::OpenMedia(chat_id, message.id));
    }
    if !(message.local_deleted && !media.archived)
        && ((response.clicked() && (failed || !opens_viewer)) ||
            (!failed && !app.loading_media.contains(&key) &&
                (media.kind != MediaKind::Photo || super::auto_download::allowed(app,chat,media))))
    {
        action.push(MainAction::LoadMedia(chat_id, message.id, media.id));
    }
    Some(rect)
}

#[allow(clippy::too_many_arguments)]
fn show_file_card(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    message: &Message,
    media: &MediaPreview,
    outgoing: bool,
    size: Vec2,
    top_minus: f32,
    radii: egui::CornerRadius,
    bubble_settings: AyuBubbleSettings,
    grouped: bool,
    action: &mut Vec<MainAction>,
) -> Rect {
    let chat_id=chat.id;
    let protected = !app.allows_copy(chat_id, message);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    if !ui.is_rect_visible(rect) {
        return rect;
    }
    let file = (!protected).then(||files::row(app,chat_id,message)).flatten();
    let running = file.is_some_and(|row|row.active());
    let content = (media.kind == MediaKind::Document)
        .then(|| app.media_content.get(&(chat_id, message.id)))
        .flatten();
    let key = (chat_id, message.id);
    if content.is_none() && media.kind == MediaKind::Document && media.width > 0 && media.height > 0
        && super::auto_download::allowed(app,chat,media)
        && !app.failed_media.contains(&key) && !app.loading_media.contains(&key)
        && !media.spoiler && media.ttl_seconds.is_none()
        && (!message.local_deleted || media.archived)
    {
        action.push(MainAction::LoadMedia(chat_id, message.id, media.id));
    }
    let (padding_left, padding_top, padding_right, name_top, status_top, thumb_size, thumb_skip) =
        if content.is_some() {
            (
                bubble::MSG_FILE_THUMBED_PADDING_LEFT,
                bubble::MSG_FILE_THUMBED_PADDING_TOP,
                bubble::MSG_FILE_THUMBED_PADDING_RIGHT,
                bubble::MSG_FILE_THUMBED_NAME_TOP,
                bubble::MSG_FILE_THUMBED_STATUS_TOP,
                bubble::MSG_FILE_THUMBED_SIZE,
                bubble::MSG_FILE_THUMBED_SKIP,
            )
        } else {
            (
                bubble::MSG_FILE_PADDING_LEFT,
                bubble::MSG_FILE_PADDING_TOP,
                bubble::MSG_FILE_PADDING_RIGHT,
                bubble::MSG_FILE_NAME_TOP,
                bubble::MSG_FILE_STATUS_TOP,
                bubble::MSG_FILE_THUMB_SIZE,
                bubble::MSG_FILE_THUMB_SKIP,
            )
        };
    // msgFileLayoutGrouped / msgFileThumbLayoutGrouped both shift file art and
    // text up by 3px and use 3px less padding above and below each member.
    let top_minus = top_minus + if grouped { 3. } else { 0. };
    let thumb_rect = Rect::from_min_size(
        Pos2::new(
            rect.left() + padding_left,
            rect.top() + padding_top - top_minus,
        ),
        Vec2::splat(thumb_size),
    );
    if media.song.is_some(){
        files::song::paint(ui,app,key,message,media,thumb_rect,outgoing,file,action);
    }else if let Some(content) = content {
        action.push(MainAction::TouchMedia(chat_id, message.id));
        let large = bubble_settings.radius_large();
        let thumb_large = bubble_settings.file_thumb_radius_large();
        let thumb_small = bubble_settings.file_thumb_radius_small();
        let thumbnail_radii = egui::CornerRadius {
            nw: if radii.nw == large {
                thumb_large
            } else {
                thumb_small
            },
            ne: thumb_small,
            sw: if message.text.is_empty() && radii.sw == large {
                thumb_large
            } else {
                thumb_small
            },
            se: thumb_small,
        };
        let (texture, next_frame) = content.current_frame();
        paint_rounded_texture(ui.painter(), texture, thumb_rect, thumbnail_radii);
        if running {
            ui.painter().circle_filled(thumb_rect.center(),22.,palette_color("msgDateImgBg"));
            files::paint_icon_for(ui,app,Rect::from_center_size(thumb_rect.center(),Vec2::splat(44.)),file,protected,false);
        }
        if let Some(delay) = next_frame {
            ui.ctx().request_repaint_after(delay);
        }
    } else {
        ui.painter().circle_filled(
            thumb_rect.center(),
            thumb_size * 0.5,
            if outgoing {
                palette_color("msgFileOutBg")
            } else {
                palette_color("msgFileInBg")
            },
        );
        files::paint_icon_for(ui,app,thumb_rect,file,protected,media.kind==MediaKind::Audio);
    }
    let font_size = 13.0 * f32::from(app.appearance.text_scale_percent) / 100.0;
    let name_left = rect.left() + padding_left + thumb_size + thumb_skip;
    let name_width = (rect.right() - padding_right - name_left).max(1.0);
    let title = files::title(media);
    let paint = |s: String, font: FontId, ink: Color32, top: f32| {
        let origin = Pos2::new(name_left, rect.top() + top - top_minus);
        let text = ui.painter().layout_no_wrap(s, font, ink);
        ui.painter().galley(origin, crate::ui::theme::pixel_text(text), ink);
    };
    paint(
        ellipsize(ui, app.display_text(&title), semibold(font_size), name_width),
        semibold(font_size),
        palette_color(if outgoing { "historyTextOutFg" } else { "windowFg" }),
        name_top,
    );
    paint(
        files::music_status(app,key,media,file),
        FontId::proportional(font_size),
        palette_color(if outgoing { "msgOutDateFg" } else { "msgInDateFg" }),
        status_top,
    );
    let link = if content.is_some() && !protected {
        let tr=crate::telegram::settings_security::labels::tr;
        let label=if running {tr("lng_media_cancel","Отменить")}
            else if file.is_some(){tr("lng_media_open_with","Открыть с помощью")}
            else {tr("lng_media_download","Скачать")}.to_uppercase();
        let mut width=name_width;
        if message.text.is_empty()&&!grouped {
            let time=bottom_info_width(ui,chat,message,app,font_size).0;
            width=(width-time-if outgoing{34.}else{10.}).max(1.);
        }
        Some(ui.painter().text(
            Pos2::new(name_left,rect.top()+bubble::MSG_FILE_THUMBED_LINK_TOP-top_minus),
            Align2::LEFT_TOP,
            ellipsize(ui,&label,semibold(font_size),width),
            semibold(font_size),
            palette_color(if outgoing{"msgFileThumbLinkOutFg"}else{"msgFileThumbLinkInFg"}),
        ))
    } else {None};
    files::interact(ui,app,chat_id,message,rect,response.id,thumb_rect,link,file,action);
    rect
}

pub(super) fn paint_rounded_texture(
    painter: &egui::Painter,
    texture: &egui::TextureHandle,
    rect: Rect,
    radii: egui::CornerRadius,
) {
    let uv = media_uv(texture, rect);
    if radii == egui::CornerRadius::ZERO {
        painter.image(texture.id(), rect, uv, Color32::WHITE);
        return;
    }
    let half_width = rect.width() * 0.5;
    let half_height = rect.height() * 0.5;
    let nw = f32::from(radii.nw).min(half_width).min(half_height);
    let ne = f32::from(radii.ne).min(half_width).min(half_height);
    let se = f32::from(radii.se).min(half_width).min(half_height);
    let sw = f32::from(radii.sw).min(half_width).min(half_height);
    let mut points = vec![Pos2::new(rect.left() + nw, rect.top())];
    points.push(Pos2::new(rect.right() - ne, rect.top()));
    for (center, radius, start) in [
        (
            Pos2::new(rect.right() - ne, rect.top() + ne),
            ne,
            -std::f32::consts::FRAC_PI_2,
        ),
        (Pos2::new(rect.right() - se, rect.bottom() - se), se, 0.0),
        (
            Pos2::new(rect.left() + sw, rect.bottom() - sw),
            sw,
            std::f32::consts::FRAC_PI_2,
        ),
        (
            Pos2::new(rect.left() + nw, rect.top() + nw),
            nw,
            std::f32::consts::PI,
        ),
    ] {
        let steps=if radius>64.{32}else{8};
        for step in 1..=steps {
            let angle = start + std::f32::consts::FRAC_PI_2 * step as f32 / steps as f32;
            points.push(center + Vec2::angled(angle) * radius);
        }
    }
    if points.first() == points.last() {
        points.pop();
    }
    if points.len() < 3 {
        return;
    }
    let mut mesh = egui::Mesh::with_texture(texture.id());
    mesh.vertices.push(egui::epaint::Vertex {
        pos: rect.center(),
        uv: uv.center(),
        color: Color32::WHITE,
    });
    for point in points {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: point,
            uv: uv.min
                + Vec2::new(
                    (point.x - rect.left()) / rect.width(),
                    (point.y - rect.top()) / rect.height(),
                ) * uv.size(),
            color: Color32::WHITE,
        });
    }
    for index in 1..mesh.vertices.len() {
        let next = if index + 1 == mesh.vertices.len() {
            1
        } else {
            index + 1
        };
        mesh.add_triangle(0, index as u32, next as u32);
    }
    painter.add(egui::Shape::mesh(mesh));
}

pub(super) fn media_uv(texture: &egui::TextureHandle, rect: Rect) -> Rect {
    let [width, height] = texture.size();
    if width == 0 || height == 0 || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    }
    let source = width as f32 / height as f32;
    let target = rect.width() / rect.height();
    if source > target {
        let visible = target / source;
        let left = (1.0 - visible) * 0.5;
        Rect::from_min_max(Pos2::new(left, 0.0), Pos2::new(left + visible, 1.0))
    } else {
        let visible = source / target;
        let top = (1.0 - visible) * 0.5;
        Rect::from_min_max(Pos2::new(0.0, top), Pos2::new(1.0, top + visible))
    }
}

pub(super) fn media_badge(ui: &egui::Ui, anchor: Pos2, align: Align2, text: String) {
    let color = palette_color("msgDateImgFg");
    let galley = ui
        .painter()
        .layout_no_wrap(text, FontId::proportional(13.0), color);
    let size = galley.size() + Vec2::new(16.0, 4.0);
    let rect = align.align_size_within_rect(size, Rect::from_min_size(anchor, Vec2::ZERO));
    ui.painter()
        .rect_filled(rect, rect.height() * 0.5, palette_color("msgDateImgBg"));
    ui.painter()
        .galley(rect.center() - galley.size() * 0.5, galley, color);
}

/// upstream themes/night `msgServiceBg: #213040d5` (premultiplied for egui).

fn day_pill_size(ui: &egui::Ui, day: &str) -> (std::sync::Arc<egui::Galley>, Vec2) {
    let galley = ui.painter().layout_no_wrap(
        day.to_owned(),
        semibold(13.0),
        palette_color("msgServiceFg"),
    );
    let size = Vec2::new(
        galley.size().x + 2.0 * MSG_SERVICE_PADDING[0],
        MSG_SERVICE_PADDING[1] + galley.size().y + MSG_SERVICE_PADDING[3],
    );
    (galley, size)
}

fn paint_day_pill_at(
    painter: &egui::Painter,
    galley: std::sync::Arc<egui::Galley>,
    size: Vec2,
    center_x: f32,
    top: f32,
    opacity: f32,
) {
    let pill = Rect::from_min_size(Pos2::new(center_x - size.x * 0.5, top), size);
    painter.rect_filled(
        pill,
        size.y * 0.5,
        palette_color("msgServiceBg").gamma_multiply(opacity),
    );
    painter.galley_with_override_text_color(
        pill.center() - galley.size() * 0.5,
        galley,
        palette_color("msgServiceFg").gamma_multiply(opacity),
    );
}

// Non-floating dates in the preview and scheduled-message sections.
fn day_separator(ui: &mut egui::Ui, day: &str, wide: bool) {
    let (rect, galley) = day_marks::layout(ui, day, wide);
    paint_day_pill_at(ui.painter(), galley, rect.size(), rect.center().x, rect.top(), 1.);
}

fn paint_day_pill(ui: &egui::Ui, day: &str, top: f32, center_x: f32, opacity: f32) {
    let (galley, size) = day_pill_size(ui, day);
    paint_day_pill_at(ui.painter(), galley, size, center_x, top, opacity);
}

/// upstream `ServiceMessagePainter::PaintBubble` with `msgServicePadding`.
fn joined_link(
    ui: &mut egui::Ui,
    chat: i64,
    bubble: Rect,
    galley: &egui::Galley,
    text: &str,
    range: &std::ops::Range<usize>,
) -> bool {
    let start = text[..range.start].chars().count();
    let end = start + text[range.clone()].chars().count();
    let origin = bubble.min + Vec2::new(MSG_SERVICE_PADDING[0], MSG_SERVICE_PADDING[1]);
    let mut offset = 0;
    for (line, row) in galley.rows.iter().enumerate() {
        let first = start.saturating_sub(offset);
        let last = end.saturating_sub(offset).min(row.glyphs.len());
        offset += row.glyphs.len();
        if first >= last { continue; }
        let right = &row.glyphs[last - 1];
        let area = Rect::from_min_max(
            origin + row.pos.to_vec2() + Vec2::new(row.glyphs[first].pos.x, 0.),
            origin + row.pos.to_vec2() + Vec2::new(right.pos.x + right.advance_width, row.rect().height()),
        );
        let response = ui.interact(area, ui.scope_id().with(("joined-by", chat, line)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.hovered() {
            ui.painter().hline(area.x_range(), area.bottom() - 2., (1., palette_color("msgServiceFg")));
        }
        if response.clicked() { return true; }
    }
    false
}

fn service_message(ui: &mut egui::Ui, text: &str, time: Option<&str>, wide_chat: bool) -> Rect {
    let width = service_width(ui.available_width(), wide_chat);
    let layout = service::Layout::new(ui, text, time, width);
    let (area, _) = ui.allocate_exact_size(
        Vec2::new(width, MSG_SERVICE_MARGIN[1]+layout.height()+MSG_SERVICE_MARGIN[3]),
        Sense::hover(),
    );
    layout.paint(ui.painter(),area.center().x,area.top()+MSG_SERVICE_MARGIN[1])
}

fn service_layout(ui: &mut egui::Ui, text: &str, wide_chat: bool) -> (Rect, std::sync::Arc<egui::Galley>) {
    let width = service_width(ui.available_width(), wide_chat);
    let max_width = (width - 2.0 * MSG_SERVICE_MARGIN[0]).max(80.0);
    let fg = palette_color("msgServiceFg");
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = (max_width - MSG_SERVICE_PADDING[0] - MSG_SERVICE_PADDING[2]).max(40.0);
    job.append(text, 0., egui::TextFormat::simple(semibold(13.), fg));
    let galley = ui.painter().layout_job(job);
    let size = Vec2::new(
        galley.size().x + MSG_SERVICE_PADDING[0] + MSG_SERVICE_PADDING[2],
        MSG_SERVICE_PADDING[1] + galley.size().y + MSG_SERVICE_PADDING[3],
    );
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(
            width,
            MSG_SERVICE_MARGIN[1] + size.y + MSG_SERVICE_MARGIN[3],
        ),
        Sense::hover(),
    );
    let bubble = Rect::from_min_size(
        Pos2::new(
            rect.center().x - size.x * 0.5,
            rect.top() + MSG_SERVICE_MARGIN[1],
        ),
        size,
    );
    ui.painter()
        .rect_filled(bubble, size.y * 0.5, palette_color("msgServiceBg"));
    ui.painter().galley(
        bubble.min + Vec2::new(MSG_SERVICE_PADDING[0], MSG_SERVICE_PADDING[1]),
        galley.clone(),
        palette_color("msgServiceFg"),
    );
    (bubble, galley)
}

fn empty_chat(ui: &mut egui::Ui, app: &RAyugramApp) {
    paint_background(ui, &app.assets.background, &app.appearance);
    // HistoryWidget::paintEvent uses the service font and the message
    // padding; vertically the unused composer still reserves its height.
    let area = ui.available_rect_before_wrap();
    let text = ui.painter().layout_no_wrap(
        "Выберите, кому хотели бы написать".to_owned(),
        semibold(13.),
        palette_color("msgServiceFg"),
    );
    let size = text.size()
        + Vec2::new(
            2. * MSG_PADDING_X,
            MSG_SERVICE_PADDING[1] + MSG_SERVICE_PADDING[3],
        );
    let top = area.top()
        + MSG_SERVICE_MARGIN[1]
        + (area.height()
            - COMPOSE_BUTTON_HEIGHT
            - size.y
            - MSG_SERVICE_MARGIN[1]
            - MSG_SERVICE_MARGIN[3])
            / 2.;
    paint_day_pill_at(ui.painter(), text, size, area.center().x, top, 1.);
}

fn centered(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui)) {
    let size = ui.available_size();
    ui.vertical_centered(|ui| {
        ui.add_space((size.y * 0.5 - 95.0).max(30.0));
        content(ui);
    });
}

fn paint_background(
    ui: &mut egui::Ui,
    texture: &egui::TextureHandle,
    appearance: &crate::ui::appearance::AppearanceState,
) {
    crate::ui::appearance::paint_wallpaper(ui, appearance, texture, ui.clip_rect(), 0.0);
}

fn quick_action(
    ui: &egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    message: &Message,
    row: Rect,
    bubble: Rect,
    date: Option<&Response>,
    outgoing: bool,
    action: &mut Vec<MainAction>,
) {
    use crate::ui::appearance::QuickAction;
    reaction_corner::register(ui,app,chat,message,bubble,outgoing);
    if app.extras.rendering_shot || message.local_deleted
        || message.is_service
        || app.appearance.quick_action == QuickAction::None
    {
        return;
    }
    let skip = if show_right_action(app, chat, message) {
        FAST_SHARE_LEFT + FAST_SHARE_SIZE
    } else {
        0.0
    };
    let blank = if outgoing {
        Rect::from_min_max(
            egui::pos2(row.left(), bubble.top()),
            egui::pos2(bubble.left() - skip, bubble.bottom()),
        )
    } else {
        Rect::from_min_max(
            egui::pos2(bubble.right() + skip, bubble.top()),
            egui::pos2(row.right(), bubble.bottom()),
        )
    };
    let id = egui::Id::unique(("message-quick-action", chat.id, message.id));
    let clicked = blank.is_positive() && ui.interact(blank, id, Sense::click()).double_clicked();
    let date_clicked = date.is_some_and(Response::double_clicked);
    if !clicked && !date_clicked {
        return;
    }
    match app.appearance.quick_action {
        QuickAction::Reply if app.can_publish(chat) => {
            action.push(MainAction::Reply(chat.id, message.id))
        }
        QuickAction::React => {
            if let Some(reaction) = app
                .favorite_reaction
                .as_ref()
                .filter(|r| !matches!(r, crate::reactions::model::ReactionId::Paid))
                .filter(|r| reaction_choices(app,chat,message).is_some_and(|(choices,_)| choices.contains(r)))
            {
                action.push(MainAction::Reaction(chat.id, message.id, reaction.clone()));
            }
        }
        _ => {}
    }
}

pub(super) trait MenuClick{
    fn menu_click(&self)->bool;
}
impl MenuClick for Response{
    fn menu_click(&self)->bool{self.clicked()||self.secondary_clicked()}
}
fn message_context_menu(
    response: &Response,
    app: &RAyugramApp,
    chat: &Chat,
    message: &Message,
    action: &mut Vec<MainAction>,
) {
    message_context_menu_at(response, app, chat, message, action, false);
}

fn message_context_menu_at(
    response: &Response,
    app: &RAyugramApp,
    chat: &Chat,
    message: &Message,
    action: &mut Vec<MainAction>,
    outside: bool,
) {
    let chat_id = chat.id;
    use crate::ui::assets::MenuIcon;
    if app.scheduled.active(chat_id) && message.id<0 {
        scheduled::menu(response,app,chat,message);
        return;
    }
    if super::message_report::select(response, app, chat_id, message) { return; }
    if app.extras.rendering_shot{return;}
    let opening = response.container_secondary_clicked()
        && !jump_down::covers(&response.ctx, chat.id, pins::active(app, chat.id))
        && !super::emoji_panel::reaction_preview::claimed(&response.ctx, chat.id, message.id)
        && !tags::clicked_tag(&response.ctx,chat.id,message.id)
        && !reaction_corner::over_button(&response.ctx,chat.id);
    use super::rich_text::context::{self, CopyLink};
    let key = response.id.with("copy-target");
    let video_key = response.id.with("attached-video");
    if opening {
        let point = response.ctx.input(|input| input.pointer.interact_pos()).filter(|_| !outside);
        let video = point.and_then(|p| web_page::video_at(&response.ctx, chat.id, message, p));
        response.ctx.data_mut(|d|d.insert_temp(video_key, video));
        let url = point.and_then(|p| {
            context::target(&response.ctx, (app.account.id, chat_id, message.id), p)
                .or_else(|| bot_keyboard::button_url(message, response.rect, p)
                    .or_else(|| web_page::url_at(&response.ctx, chat_id, message, p))
                    .map(CopyLink::url))
        });
        response.ctx.data_mut(|d|d.insert_temp(key,url));
    }
    let popup_open = egui::containers::Popup::is_id_open(
        &response.ctx, egui::containers::Popup::default_response_id(response),
    );
    if !opening && !popup_open {
        return;
    }
    let copy_target = response.ctx.data(|d|d.get_temp::<Option<CopyLink>>(key).flatten())
        .filter(|_| !app.ayu.streamer_mode && app.allows_copy(chat_id, message));
    let video = response.ctx.data(|d| d.get_temp::<Option<i64>>(video_key).flatten())
        .filter(|id| message.preview_media_id() == Some(*id));
    let mods = response.id.with("context-modifiers");
    if opening {
        let modifiers = response.ctx.input(|input| input.modifiers);
        response.ctx.data_mut(|d| d.insert_temp(mods, modifiers));
    }
    let modifiers = response.ctx.data(|d| d.get_temp::<egui::Modifiers>(mods)).unwrap_or_default();
    let choices = context_reactions(app, chat, message, modifiers);
    let selected=selection::ids(&response.ctx,chat_id);
    let fragment_id=response.id.with("selected-fragment");
    if opening{
        let fragment=super::fragment::current(&response.ctx,(app.account.id,chat_id,message.id))
            .filter(|s|!outside && selected.is_empty() && s.over && app.allows_copy(chat.id,message) && !app.ayu.streamer_mode);
        response.ctx.data_mut(|d|d.insert_temp(fragment_id,fragment));
    }
    let fragment=response.ctx.data(|d|d.get_temp::<Option<super::fragment::Selected>>(fragment_id).flatten())
        .filter(|s|!app.ayu.streamer_mode && app.allows_copy(chat.id,message) && s.key==(app.account.id,chat_id,message.id));
    let quote=fragment.as_ref().and_then(|f|quote::from_selection(message,f,app.quote_limit));
    let translate_part=fragment.as_ref().is_some_and(|s|super::translation::offer_selection(app,&s.body));
    let tags=as_tags(chat,message);
    let natural=if fragment.is_some(){
        context_layout::natural(response,["Ответить с цитатой","Копировать выделенное"])
    }else if selected.contains(&message.id){
        let labels=selection::labels(selection::rights(app,chat,&selected));
        context_layout::natural(response,labels.into_iter().filter_map(|(s,b)|b.then_some(s)))
    }else if !selected.is_empty(){
        context_layout::natural(response,[selection::range_label()])
    } else if outside {
        context_layout::natural(response, ["Открепить", "Статистика", "Переслать", "Удалить", "Выделить"])
    }else if message.call.is_some(){
        context_layout::natural(response,["Ответить","Удалить","Выделить"])
    }else if let Some(target) = &copy_target {
        context_layout::natural(response,[target.label,if message.pinned{"Открепить"}else{"Закрепить"}])
    }else if let Some(labels) = sticker::labels(app,message) {
        context_layout::natural(response, labels)
    }else if chat.id < -1_000_000_000_000 && !app.ayu.streamer_mode{
        context_layout::natural(response,["Копировать ссылку на сообщение"])
    }else if let Some(media)=message.media.as_ref().filter(|m|message.web_page.is_none()
            && m.kind!=MediaKind::Sticker && m.geo.is_none() && !m.spoiler && !app.ayu.streamer_mode
            && app.allows_copy(chat_id,message)) {
        let action=match files::row(app,chat_id,message) {
            Some(file) if file.active()=>"Отменить загрузку",
            Some(_) if media.kind!=MediaKind::Photo=>"Открыть папку с файлом",
            _=>"Сохранить как...",
        };
        let copy=if media.file_name.is_some() && matches!(media.kind,MediaKind::Audio|MediaKind::Document)
            && media.voice_waveform.is_none() {"Копировать название"}else{""};
        context_layout::natural(response,[action,copy,if message.pinned{"Открепить"}else{"Закрепить"}])
    }else if video.is_some() {
        context_layout::natural(response,["Сохранить как…",if message.pinned{"Открепить"}else{"Закрепить"}])
    }else{
        context_layout::natural(response,["Копировать текст",if message.pinned{"Открепить"}else{"Закрепить"}])
    };
    let geometry=context_layout::Layout::new(natural,choices.as_ref().map(|(r,c)|(r.len(),*c)));
    let hint=(tags && geometry.strip>0.).then(||tags::Hint::new(response,app.account.premium,geometry.strip));
    let geometry=geometry.with_about(hint.as_ref().map_or(0.,tags::Hint::height));
    let popup=egui::containers::Popup::menu(response)
        .close_behavior(egui::containers::PopupCloseBehavior::CloseOnClickOutside)
        .open_memory(if opening {
            Some(egui::containers::SetOpenCommand::Bool(true))
        } else if response.container_clicked() {
            Some(egui::containers::SetOpenCommand::Bool(false))
        } else {
            None
        })
        .frame(egui::Frame::NONE);
    geometry.place(response,popup,opening)
        .show(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            if let Some((choices, custom)) = choices {
                message_reaction_menu(ui, app, chat, message, choices, custom, &geometry, hint,action);
            }
            ui.horizontal(|ui| {
            if geometry.left>0. { ui.add_space(geometry.left); }
            ui.vertical(|ui| {
            popup_frame().inner_margin(egui::Margin::symmetric(0,5)).show(ui, |ui| {
            ui.set_width(geometry.menu);
            let regular = !message.local_deleted && message.id > 0;
            let clear = regular && !message.is_service;
            let rights = super::channel_tools::menu_rights(app, chat.id).unwrap_or_default();
            let can_reply = regular && !pins::active(app, chat_id) && app.discussion(chat_id).map_or_else(
                || if chat.broadcast { rights.post_messages } else { app.forum_writable(chat.id) },
                |thread| thread.target.as_ref().is_some_and(|target| target.writable),
            );
            let channel = grammers_session::types::PeerId::from_bot_api_dialog_id(chat_id)
                .is_some_and(|id| id.kind() == grammers_session::types::PeerKind::Channel);
            if selected.is_empty() && !message.local_deleted
                && !app.pending_message_actions.contains(&(chat_id, message.id))
                && message.poll.as_ref().is_some_and(|poll| {
                    !poll.closed
                        && !poll.revoting_disabled
                        && !poll.quiz
                        && poll.answers.iter().any(|answer| answer.chosen)
                })
            {
                let icon = super::assets::load_adaptive_mask(
                    ui.ctx(),
                    "message-retract-vote",
                    super::channel_tools::resource!("menu/retract_vote"),
                );
                if menu_row(ui, Some(&icon), "Отменить голос", palette_color("windowFg")).menu_click()
                {
                    action.push(MainAction::VotePoll(chat_id, message.id, Vec::new()));
                    ui.close();
                }
            }
            let other=!pins::active(app, chat_id) && app.allows_forward(chat,message) && (!can_reply || ui.input(|i|i.modifiers.ctrl));
            if (can_reply || other)
                && menu_row(
                    ui,
                    Some(&app.assets.menu[&MenuIcon::Reply]),
                    if quote.is_some(){"Ответить с цитатой"}else{"Ответить"},
                    palette_color("windowFg"),
                )
                .menu_click()
            {
                action.push(MainAction::ReplyWith(chat_id,message.id,quote,other));
                ui.close();
            }
            if !selected.is_empty(){
                selection::menu(ui,app,chat,message,&selected,action);
                super::emoji_panel::packs::message_footer(ui,app,chat_id,message,opening);
                return;
            }
            if let Some(sel)=&fragment {
                if menu_row(ui,Some(&app.assets.menu[&MenuIcon::Copy]),"Копировать выделенное",palette_color("windowFg")).menu_click(){
                    field::clipboard::copy(ui.ctx(),&sel.body,app.account.id);
                    ui.close();
                }
                if translate_part && menu_row(ui,Some(&app.assets.menu[&MenuIcon::Translate]),"Перевести выделенное",palette_color("windowFg")).menu_click(){
                    action.push(MainAction::TranslatePart(chat_id,message.id,sel.body.clone()));
                    ui.close();
                }
            }
            if !pins::active(app, chat_id) && app.can_edit_message(chat, message)
                && menu_row(
                    ui,
                    Some(&app.assets.menu[&MenuIcon::Edit]),
                    "Изменить",
                    palette_color("windowFg"),
                )
                .menu_click()
            {
                action.push(MainAction::Edit(chat_id, message.id));
                ui.close();
            }
            if app.discussion(chat_id).is_none() && app.can_pin_message(chat, message)
                && menu_row(ui, Some(&app.assets.menu[&if message.pinned { MenuIcon::Unpin } else { MenuIcon::Pin }]),
                    if message.pinned { "Открепить" } else { "Закрепить" }, palette_color("windowFg")).menu_click()
            {
                action.push(MainAction::Pin(chat_id, message.id));
                ui.close();
            }
            if super::channel_tools::statistics::allowed(app, chat, message) {
                let icon = super::assets::load_adaptive_mask(
                    ui.ctx(), "message-statistics", super::channel_tools::resource!("menu/stats"),
                );
                if menu_row(ui, Some(&icon),
                    crate::telegram::settings_security::labels::tr("lng_stats_title", "Статистика"),
                    palette_color("windowFg")).menu_click() {
                    action.push(MainAction::Statistics(chat_id, message.id));
                    ui.close();
                }
            }
            if app.has_revisions(chat_id, message)
                && message_menu_item(ui, "ayu/edits_history",
                    crate::telegram::settings_security::labels::tr("ayu_EditsHistoryMenuText", "История"))
            {
                action.push(MainAction::Revisions(chat_id, message.id));
                ui.close();
            }
            if clear && !outside && video.is_none() && fragment.is_none() && copy_target.is_none() && message.web_page.is_none() {
                sticker::context(ui,app,chat.id,message,action);
                files::context(ui,app,chat.id,message,action);
            }
                    if let Some(media) = video && clear && fragment.is_none()
                        && !app.ayu.streamer_mode && app.allows_copy(chat_id, message)
                        && !super::history_menu::private_content_protected(app, chat_id)
                        && menu_row(ui, Some(&app.assets.menu[&MenuIcon::Download]), "Сохранить как…",
                            palette_color("windowFg")).menu_click()
                    {
                        action.push(MainAction::SaveAs(chat_id, message.id, media));
                        ui.close();
                    }
                    if !outside && !message.is_service && !app.ayu.streamer_mode && video.is_none()
                        && message.call.is_none()
                && !message.local_deleted
                && app.allows_copy(chat.id, message)
                && copy_target.is_none() && fragment.is_none()
                && !message.text.is_empty()
                && menu_row(
                    ui,
                    Some(&app.assets.menu[&MenuIcon::Copy]),
                    "Копировать текст",
                    palette_color("windowFg"),
                )
                .menu_click()
            {
                ui.ctx().copy_text(message.text.clone());
                ui.close();
            }
            if !outside && fragment.is_none() && copy_target.is_none()
                && crate::ui::translation::offer_message(app, chat_id, message)
                && menu_row(
                    ui,
                    Some(&app.assets.menu[&MenuIcon::Translate]),
                    "Перевести",
                    palette_color("windowFg"),
                )
                .menu_click()
            {
                action.push(MainAction::Translate(chat_id, message.id));
                ui.close();
            }
            if fragment.is_none() && let Some(target) = &copy_target
                && menu_row(ui,Some(&app.assets.menu[&MenuIcon::Copy]),target.label,palette_color("windowFg")).menu_click() {
                ui.ctx().copy_text(target.value.clone());
                ui.close();
            }
            if !outside && fragment.is_none() && copy_target.is_none() && regular && channel && !app.ayu.streamer_mode
                && message_menu_item(ui, "copy_link", "Копировать ссылку на сообщение")
            {
                action.push(MainAction::CopyMessageLink(chat_id, message.id, message.forum_topic_id.is_some() || app.discussion(chat_id).is_some()));
                ui.close();
            }
            if app.allows_forward(chat, message)
                && menu_row(
                    ui,
                    Some(&app.assets.menu[&MenuIcon::Forward]),
                    "Переслать",
                    palette_color("windowFg"),
                )
                .menu_click()
            {
                action.push(MainAction::Forward(chat_id, message.id));
                ui.close();
            }
            if app.can_delete_message(chat, message) && menu_row(
                ui,
                Some(&app.assets.menu[&MenuIcon::Delete]),
                "Удалить",
                palette_color("windowFg"),
            )
            .menu_click()
            {
                action.push(MainAction::Delete(chat_id, message.id));
                ui.close();
            }
            if clear && !message.outgoing && (channel || chat.bot) && chat_id != 1_271_266_957
                && message_menu_item(ui, "report", "Пожаловаться")
            {
                let ids = if message.grouped_id.is_some() && let Some(history) = app.visible_history(chat_id) {
                    let groups = album::Groups::new(history.messages.iter().filter(|part| {
                        part.grouped_id == message.grouped_id && part.id > 0 && !part.outgoing
                            && !part.is_service && !part.local_deleted && !app.extras.hidden(chat_id, part.id)
                    }));
                    groups.report_ids(message)
                } else {
                    vec![message.id]
                };
                action.push(MainAction::ReportMessage(chat_id, ids));
                ui.close();
            }
            if clear && selection::allowed(app, chat) && message_menu_item(ui, "select", crate::telegram::settings_security::labels::tr("lng_context_select_msg","Выделить")) {
                selection::toggle(ui.ctx(),chat_id,&[message.id]);
                ui.close();
            }
            if let Some(extra) = super::extras::menu(ui, app, chat, message, modifiers) {
                action.push(MainAction::Extra(extra));
                ui.close();
            }
            if !pins::active(app, chat_id) && let Some(read_item) = read_until_item(app, chat, message)
                && message_menu_item(ui, "read", "Прочитать")
            {
                let contents = read_item.media.as_ref().is_some_and(|media| media.ttl_seconds.unwrap_or_default() <= 0);
                action.push(MainAction::ReadUntil(chat_id, read_item.id, contents));
                ui.close();
            }
            if !tags{single_reactor_menu_row(ui, app, chat, message, action);}
            if !app.ayu.streamer_mode && !message.local_deleted {
                context_layout::when_original_or_edited(ui,message);
            }
            super::emoji_panel::packs::message_footer(ui,app,chat_id,message,opening);
            if app.pending_message_actions.contains(&(chat_id, message.id))
                && !files::row(app,chat_id,message).is_some_and(|f|f.active()) {
                ui.label(
                    RichText::new("Выполняется запрос…")
                        .size(12.0)
                        .color(palette_color("windowSubTextFg")),
                );
            }
            });
            });
            });
        });
}

fn single_reactor_menu_row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    message: &Message,
    actions: &mut Vec<MainAction>,
) {
    use crate::ayu::settings::ContextMenuVisibility;
    use crate::reactions::model::ReactionId;

    let visible = match app.ayu.show_views_panel_in_context_menu {
        ContextMenuVisibility::Hidden => false,
        ContextMenuVisibility::Visible => true,
        ContextMenuVisibility::VisibleWithModifier => ui.input(|i| i.modifiers.shift || i.modifiers.ctrl),
    };
    if !visible || app.ayu.streamer_mode || message.local_deleted || !reactions_allowed(app, chat.id)
        || !matches!(chat.kind, ChatKind::Group | ChatKind::Channel) || !message.reactions.can_see_list()
    {
        return;
    }
    let [reaction] = message.reactions.counts() else { return };
    if reaction.count != 1 || reaction.id == ReactionId::Paid {
        return;
    }
    let Some(reactor) = message.reactions.recent().get(&reaction.id).and_then(|people| people.first()) else { return };
    let id = reactor.peer_id;
    let name = if id == app.account.id {
        Some(app.account.name.as_str())
    } else {
        app.saved_authors.get(&id).map(|a| a.name.as_str()).or_else(|| {
            app.chats.iter().chain(&app.archived_chats).find(|peer| peer.id == id)
                .map(|peer| peer.title.as_str())
        }).or_else(|| {
            app.visible_history(chat.id)?.messages.iter().rev()
                .find_map(|item| (item.sender_id == Some(id)).then_some(item.sender.as_deref()).flatten())
        })
    };
    let Some(name) = name.filter(|name| !name.is_empty()) else { return };
    ui.add_space(4.);
    let (separator, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 6.), Sense::hover());
    ui.painter().rect_filled(separator, 0., palette_color("menuSeparatorFg"));
    ui.add_space(4.);
    let (row, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 42.), Sense::click());
    let background = palette_color(if response.is_pointer_button_down_on() {
        "windowBgRipple"
    } else if response.hovered() {
        "windowBgOver"
    } else {
        "windowBg"
    });
    ui.painter().rect_filled(row, 0., background);
    let icon = Rect::from_center_size(egui::pos2(row.left() + 27., row.center().y), Vec2::splat(18.));
    let avatar = Rect::from_center_size(egui::pos2(row.right() - 27., row.center().y), Vec2::splat(22.));
    let max_corners = crate::ayu::userpic::DEFAULT_AVATAR_CORNERS;
    let corners = crate::ayu::userpic::AvatarCorners::new(app.ayu.avatar_corners.clamp(0, max_corners), max_corners)
        .expect("validated avatar corners");
    inline_reactions::paint_reaction(ui, app, &reaction.id, icon, palette_color("windowFg"), actions);
    inline_reactions::paint_userpic(ui, app, chat, message, id, avatar, background, corners);
    let font = FontId::proportional(13.);
    let left = row.left() + 44.;
    ui.painter().text(
        egui::pos2(left, row.center().y), Align2::LEFT_CENTER,
        ellipsize(ui, name, font.clone(), (avatar.left() - left - 8.).max(0.)),
        font, palette_color("windowFg"),
    );
    if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        actions.push(MainAction::OpenReactionProfile(id));
        ui.close();
    }
}

fn selected_message_key(chat: i64) -> egui::Id {
    egui::Id::unique(("selected-chat-messages", chat))
}

fn read_until_item<'a>(app: &'a RAyugramApp, chat: &Chat, message: &'a Message) -> Option<&'a Message> {
    if chat.kind == ChatKind::Saved || app.ayu.ghost_profile(app.account.id as u64).send_read_messages() {
        return None;
    }
    let item = message.grouped_id.and_then(|group| {
        app.visible_history(chat.id)?.messages.iter()
            .filter(|item| item.grouped_id == Some(group))
            .max_by_key(|item| item.id)
    }).unwrap_or(message);
    (item.id > 0 && !item.outgoing && !item.local_deleted).then_some(item)
}

fn message_menu_item(ui: &mut egui::Ui, icon: &'static str, title: &str) -> bool {
    let resource = match icon {
        "ayu/edits_history" => super::channel_tools::resource!("ayu/edits_history"),
        "copy" => super::channel_tools::resource!("menu/copy"),
        "cancel" => super::channel_tools::resource!("menu/cancel"),
        "download" => super::channel_tools::resource!("menu/download"),
        "show_in_folder" => super::channel_tools::resource!("menu/show_in_folder"),
        "copy_link" => super::channel_tools::resource!("menu/link"),
        "favorite" => super::channel_tools::resource!("menu/favorite"),
        "unfavorite" => super::channel_tools::resource!("menu/unfavorite"),
        "stickers" => super::channel_tools::resource!("menu/stickers"),
        "report" => super::channel_tools::resource!("menu/report"),
        "select" => super::channel_tools::resource!("menu/select"),
        _ => super::channel_tools::resource!("menu/show_in_chat"),
    };
    let right_padding = if icon == "copy_link" { 6. } else { 17. };
    let icon = super::assets::load_adaptive_mask(ui.ctx(), icon, resource);
    menu_row_with_padding(ui, Some(&icon), title, palette_color("windowFg"), right_padding).menu_click()
}

fn as_tags(chat:&Chat,message:&Message)->bool{
    message.reactions.reactions_as_tags() || (chat.kind==ChatKind::Saved && message.reactions.counts().is_empty())
}

fn context_reactions(
    app: &RAyugramApp, chat: &Chat, message: &Message, modifiers: egui::Modifiers,
) -> Option<(Vec<crate::reactions::model::ReactionId>, bool)> {
    use crate::ayu::settings::ContextMenuVisibility;

    let visible = match app.ayu.show_reactions_panel_in_context_menu {
        ContextMenuVisibility::Hidden => false,
        ContextMenuVisibility::Visible => true,
        ContextMenuVisibility::VisibleWithModifier => modifiers.shift || modifiers.ctrl,
    };
    if !visible { return None; }
    let (mut choices,custom) = reaction_choices(app, chat, message)?;
    // PossibleReactions(..., paidInFront = true) in the context menu.
    if let Some(i) = choices.iter().position(|r| *r == crate::reactions::model::ReactionId::Paid) {
        choices[..=i].rotate_right(1);
    }
    Some((choices,custom))
}

fn reaction_choices(app: &RAyugramApp, chat: &Chat, message: &Message)
    -> Option<(Vec<crate::reactions::model::ReactionId>, bool)>
{
    use crate::reactions::model::ReactionId;
    use grammers_tl_types::enums::ChatReactions;
    if message.id <= 0 || message.local_deleted
        || (message.is_service && !message.service_reactions_allowed)
        || !reactions_allowed(app, chat.id) {
        return None;
    }
    if as_tags(chat,message){
        let choices=app.saved_tags.choices();
        return (!choices.is_empty()).then_some((choices,true));
    }
    let key = (chat.id, message.id);
    let peer = super::channel_tools::paid::source(app, key);
    let paid = !app.ayu.streamer_mode && super::channel_tools::paid::allowed(app, key);
    let existing = message.reactions.counts();
    let local_paid = app.channel_tools.paid.planned(key)>0
        && !existing.iter().any(|r| r.id==ReactionId::Paid);
    if existing.len()+usize::from(local_paid) >= super::channel_tools::reaction_limit(app, peer) {
        // At the unique limit keep every reaction already on the message,
        // even custom ones which have since left the peer's allowlist.
        let mut choices:Vec<_>=app.reaction_catalog.iter()
            .filter(|id|existing.iter().any(|r|&r.id==*id))
            .cloned().collect();
        for reaction in existing {
            if reaction.id!=ReactionId::Paid && !choices.contains(&reaction.id) {
                choices.push(reaction.id.clone());
            }
        }
        if paid { choices.push(ReactionId::Paid); }
        if let Some(i)=app.favorite_reaction.as_ref().and_then(|fav|choices.iter().position(|r|r==fav)){
            choices[..=i].rotate_right(1);
        }
        return (!choices.is_empty()).then_some((choices,false));
    }
    let settings = super::channel_tools::allowed_reactions(app, peer);
    let custom = match settings {
        Some(ChatReactions::All(setting)) => setting.allow_custom,
        None => matches!(chat.kind, ChatKind::Private | ChatKind::Saved),
        _ => false,
    };
    let permitted = |id: &ReactionId| match settings {
        Some(ChatReactions::None) => false,
        Some(ChatReactions::Some(setting)) => setting.reactions.iter().any(|r| crate::telegram::reactions::reaction_from_tl(r).as_ref() == Some(id)),
        Some(ChatReactions::All(_)) => !matches!(id, ReactionId::CustomEmoji(_)) || custom,
        None => custom,
    };
    let mut choices: Vec<_> = app.reaction_catalog.iter().filter(|id| permitted(id)).cloned().collect();
    if let Some(ChatReactions::Some(setting)) = settings {
        for id in setting.reactions.iter().filter_map(crate::telegram::reactions::reaction_from_tl) {
            if id != ReactionId::Paid && !choices.contains(&id) { choices.push(id); }
        }
    }
    if paid { choices.insert(0,ReactionId::Paid); }
    for favorite in super::emoji_panel::favorites::selected(app).iter().rev().filter(|reaction| permitted(reaction)) {
        if let Some(index) = choices.iter().position(|reaction| reaction == favorite) {
            choices[..=index].rotate_right(1);
        } else if custom && matches!(favorite, ReactionId::CustomEmoji(_)) {
            choices.insert(0, favorite.clone());
        }
    }
    (!choices.is_empty()).then_some((choices, custom))
}

fn message_reaction_menu(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    message: &Message,
    choices: Vec<crate::reactions::model::ReactionId>,
    custom: bool,
    geometry:&context_layout::Layout,
    hint:Option<tags::Hint>,
    actions: &mut Vec<MainAction>,
) {
    use super::emoji_panel::{REACTION_CELL,ReactionPicker,reaction_cell};
    let cap = ((ui.ctx().content_rect().width().min(geometry.strip) - 14.) / REACTION_CELL).floor().max(2.) as usize;
    let expand = custom || choices.len() > cap;
    let shown = choices.len().min(cap - usize::from(expand));
    let cells = REACTION_CELL * (shown + usize::from(expand)) as f32;
    let width = (cells + 14.).max(60.);
    let inset = (width - cells) / 2.;
    let about=hint.as_ref().map_or(0.,tags::Hint::height);
    let (mut strip, _) = ui.allocate_exact_size(egui::vec2(width + geometry.strip_left(), 40.+about), Sense::hover());
    strip.min.x += geometry.strip_left();
    ui.painter().rect_filled(strip, 20., palette_color("emojiPanBg"));
    if let Some(hint)=hint{
        hint.paint(ui,strip,actions);
        strip.min.y+=about;
    }
    let selected = message.reactions.chosen();
    let slot = |index| Rect::from_min_size(strip.min + egui::vec2(inset + REACTION_CELL * index as f32, 4.), Vec2::splat(REACTION_CELL));
    for (index, reaction) in choices.iter().take(shown).enumerate() {
        if reaction_cell(ui, slot(index), reaction, selected.contains(reaction), true, |id, rect| {
            actions.push(MainAction::VisibleInlineEmoji(id));
            app.emoji_panel.media.paint_inline_preview(ui, id, rect, super::power::effective(ui.ctx()).emoji_reactions, palette_color("windowFg"));
        }) {
            actions.push(MainAction::Reaction(chat.id, message.id, reaction.clone()));
            ui.close();
        }
    }
    if expand {
        let slot = slot(shown);
        let button = ui.interact(slot, ui.scope_id().with("expand-reactions"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        for (name, asset, color) in [
            ("reaction-expand-round", super::channel_tools::resource!("chat/reactions_round_big"), if button.hovered() { "windowBgOver" } else { "windowBgRipple" }),
            ("reaction-expand-arrow", super::channel_tools::resource!("chat/reactions_expand_panel"), "windowSubTextFg"),
        ] {
            let icon = super::assets::load_adaptive_mask(ui.ctx(), name, asset);
            paint_icon(ui.painter(), &icon, Rect::from_center_size(slot.center(), Vec2::splat(24.)), palette_color(color));
        }
        if button.clicked() || button.secondary_clicked() {
            actions.push(MainAction::OpenReactionPicker(ReactionPicker::new(
                chat.id, message.id, strip.left_top() - egui::vec2(0., if custom { 36. } else { 0. }), width, choices, selected, custom,
            )));
            ui.close();
        }
    }
    ui.add_space(9.);
}

fn message_author_galley(
    ui: &egui::Ui, sender: &str, font_size: f32, ink: Color32, width: f32,
) -> std::sync::Arc<egui::Galley> {
    // AyuGram's paintFromName elides to one line inside the message header.
    let name = sender.replace(['\r', '\n', '\t'], " ");
    let mut job = egui::text::LayoutJob::simple_singleline(name, semibold(font_size), ink);
    if let Some(section) = job.sections.first_mut() {
        section.format.line_height = Some(18.);
    }
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    ui.painter().layout_job(job)
}

fn show_message_author(
    ui: &mut egui::Ui, chat: &Chat, message: &Message, galley: std::sync::Arc<egui::Galley>,
    action: &mut Vec<MainAction>,
) {
    let (id, hidden_name) = displayed_sender(chat, message);
    let id = id.or_else(|| chat.broadcast.then_some(chat.id));
    let label = egui::Label::new(galley).show_tooltip_when_elided(false);
    if id.is_some() || chat.kind == ChatKind::Saved && hidden_name.is_some() {
        if ui.add(label.sense(Sense::click()))
            .on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
        {
            action.push(id.map_or(MainAction::HiddenAuthor, MainAction::OpenAuthor));
        }
    } else {
        ui.add(label);
    }
}

pub(super) fn forward_peer_name(app: &RAyugramApp, id: i64) -> Option<&str> {
    if id == app.account.id && !app.account.name.is_empty() {
        return Some(&app.account.name);
    }
    app.saved_authors.get(&id).map(|a| a.name.as_str()).or_else(|| {
        app.chats.iter().chain(&app.archived_chats)
            .find(|chat| chat.id == id).map(|chat| app.chat_display_title(chat))
    })
}

fn unboxed_header(
    ui: &mut egui::Ui, app: &RAyugramApp, chat: &Chat, message: &Message,
    width: f32, selected: bool, action: &mut Vec<MainAction>,
) {
    if let Some(header) = forwarded::Header::layout(ui, app, chat, message, width, selected) {
        header.show(ui, app, chat, message, action);
    }
}

fn reactions_allowed(app: &RAyugramApp, chat_id: i64) -> bool {
    let kind = app
        .chats
        .iter()
        .chain(&app.archived_chats)
        .find(|chat| chat.id == chat_id)
        .map(|chat| chat.kind);
    match kind {
        Some(ChatKind::Channel) => app.ayu.show_channel_reactions,
        Some(ChatKind::Group) => app.ayu.show_group_reactions,
        Some(ChatKind::Private) | Some(ChatKind::Saved) => app.ayu.show_private_chat_reactions,
        _ => true,
    }
}

fn checklist_can_append(message: &Message, list: &crate::model::Checklist) -> bool {
    !message.local_deleted && message.forwarded_from.is_none() && (message.outgoing || list.others_can_append)
}

fn checklist_controls(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: i64,
    message: &Message,
    width: f32,
    actions: &mut Vec<MainAction>,
) {
    use crate::telegram::history_menu::ChecklistChange;
    let Some(list) = message.checklist.as_ref() else { return };
    let done = list.items.iter().filter(|task| task.done).count();
    let can_check = !message.local_deleted && message.forwarded_from.is_none()
        && (message.outgoing || list.others_can_complete);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        let (top, _) = ui.allocate_exact_size(Vec2::new(width, 30.), Sense::hover());
        ui.painter_at(top).text(top.left_center(), Align2::LEFT_CENTER, format!("Выполнено {done} из {}", list.items.len()),
            FontId::proportional(13.), palette_color("windowSubTextFg"));
        for task in &list.items {
            let (row, response) = ui.allocate_exact_size(Vec2::new(width, 30.), if can_check { Sense::click() } else { Sense::hover() });
            if can_check && response.hovered() {
                ui.painter_at(row).rect_filled(row, 4., palette_color("windowBgOver"));
            }
            let rect = Rect::from_center_size(row.left_center() + Vec2::new(11., 0.), Vec2::splat(22.));
            super::controls::check_with_id(ui, ui.scope_id().with(("task", task.id)), rect, task.done, false);
            let fg = palette_color(if task.done { "windowSubTextFg" } else { "windowFg" });
            let font = FontId::proportional(13.);
            let label = ellipsize(ui, app.display_text(&task.title), font.clone(), (width - 30.).max(1.));
            ui.painter_at(row).text(row.left_center() + Vec2::new(28., 0.), Align2::LEFT_CENTER, label, font, fg);
            if can_check && response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                actions.push(MainAction::Checklist(chat, message.id, ChecklistChange::Complete { task: task.id, done: !task.done }));
            }
        }
        if checklist_can_append(message, list) {
            let id = egui::Id::unique(("checklist-append", chat, message.id));
            let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 30.), Sense::hover());
            let mut draft = ui.ctx().data(|data| data.get_temp::<String>(id));
            if draft.as_ref().is_some_and(|text| list.items.iter().any(|task| task.title == text.trim())) { draft = None; }
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)), |ui| {
                if let Some(text) = draft.as_mut() {
                    let edit = ui.add(egui::TextEdit::singleline(text).id(id.with("edit")).char_limit(64)
                        .desired_width((width - 85.).max(20.)).hint_text("Добавить задачу…"));
                    let valid = !text.trim().is_empty() && text.trim().encode_utf16().count() <= 64;
                    let add = ui.add_enabled(valid, egui::Button::new("Добавить").frame(false));
                    if valid && (add.clicked() || edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter))) {
                        actions.push(MainAction::Checklist(chat, message.id, ChecklistChange::Append(text.trim().into())));
                    }
                } else if ui.add(egui::Button::new("+ Добавить задачу").frame(false)).clicked() {
                    draft = Some(String::new());
                    ui.memory_mut(|memory| memory.request_focus(id.with("edit")));
                }
            });
        }
    });
}

fn poll_description(
    ui: &egui::Ui,
    app: &RAyugramApp,
    poll: &crate::model::MessagePoll,
    width: f32,
) -> Option<std::sync::Arc<egui::Galley>> {
    (!poll.description.is_empty()).then(|| {
        ui.painter().layout(
            app.display_text(&poll.description).to_owned(),
            FontId::proportional(13.),
            palette_color("windowFg"),
            width,
        )
    })
}

fn can_add_poll_answer(message: &Message, poll: &crate::model::MessagePoll) -> bool {
    poll.open_answers && !poll.closed && !message.local_deleted && message.forwarded_from.is_none()
}

const POLL_ANSWER_HEIGHT: f32 = 36.;
const POLL_SUBTITLE_HEIGHT: f32 = 23.;
const POLL_FOOTER_HEIGHT: f32 = 30.;

fn poll_controls(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    peer: &Chat,
    message: &Message,
    width: f32,
    action: &mut Vec<MainAction>,
) {
    let Some(poll) = message.poll.as_ref() else {
        return;
    };
    let chat = peer.id;
    let voted = poll.answers.iter().any(|answer| answer.chosen);
    let allowed = !poll.closed
        && !message.local_deleted
        && !app.pending_message_actions.contains(&(chat, message.id));
    let total = poll.total.unwrap_or_default();
    let author_can_view =
        message.outgoing && !voted && !poll.closed && total > 0 && !message.local_deleted;
    let results_id = egui::Id::unique(("poll-aggregate-results", chat, message.id));
    let author_results = author_can_view
        && poll.anonymous
        && ui
            .ctx()
            .data(|data| data.get_temp::<bool>(results_id).unwrap_or(false));
    let show_results = poll.closed
        || author_results
        || if poll.hide_results_until_close {
            poll.creator
        } else {
            voted
        };
    let max_votes = poll
        .answers
        .iter()
        .filter_map(|answer| answer.voters)
        .max()
        .unwrap_or(0)
        .max(1);
    let outgoing = outgoing_layout(peer, message);
    let (text_color, date_color, link_color, bar_color, ripple_color) = if outgoing {
        (
            "historyTextOutFg",
            "msgOutDateFg",
            "msgFileThumbLinkOutFg",
            "msgFileOutBg",
            "msgWaveformOutInactive",
        )
    } else {
        (
            "historyTextInFg",
            "msgInDateFg",
            "msgFileThumbLinkInFg",
            "msgFileInBg",
            "msgWaveformInInactive",
        )
    };
    let text_color = palette_color(text_color);
    let date_color = palette_color(date_color);
    let link_color = palette_color(link_color);
    let bar_color = palette_color(bar_color);
    let ripple_color = palette_color(ripple_color).gamma_multiply(0.3);
    let selection_id = egui::Id::unique(("poll-choices", chat, message.id));
    let mut selected = if voted {
        Vec::new()
    } else {
        ui.ctx()
            .data(|data| data.get_temp::<Vec<Vec<u8>>>(selection_id))
            .unwrap_or_default()
    };
    let mut submitted = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        let font = FontId::proportional(13.);
        let label = if poll.closed {
            "Опрос завершён"
        } else if poll.quiz && poll.anonymous {
            "Анонимная викторина"
        } else if poll.quiz {
            "Открытая викторина"
        } else if poll.anonymous {
            "Анонимный опрос"
        } else {
            "Открытый опрос"
        };
        let (top, _) =
            ui.allocate_exact_size(Vec2::new(width, POLL_SUBTITLE_HEIGHT), Sense::hover());
        ui.painter().text(
            top.left_center(),
            Align2::LEFT_CENTER,
            label,
            font.clone(),
            date_color,
        );
        if let Some(description) = poll_description(ui, app, poll, width) {
            let (rect, _) =
                ui.allocate_exact_size(Vec2::new(width, description.size().y + 4.), Sense::hover());
            ui.painter()
                .galley(rect.min, description, palette_color("windowFg"));
        }
        for answer in &poll.answers {
            let can_vote = allowed && !voted && !show_results;
            let (row, response) = ui.allocate_exact_size(
                Vec2::new(width, POLL_ANSWER_HEIGHT),
                if can_vote {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            let active = answer.chosen || selected.contains(&answer.option);
            if response.is_pointer_button_down_on() && can_vote {
                ui.painter().rect_filled(row, 4., ripple_color);
            }
            let line = row.left_top() + Vec2::new(0., 11.);
            let count = answer.voters.unwrap_or_default().max(0);
            if show_results {
                let fraction = (count as f32 / total.max(1) as f32).clamp(0., 1.);
                if total > 0 {
                    ui.painter().text(
                        line + Vec2::new(29., 0.),
                        Align2::RIGHT_CENTER,
                        format!("{:.0}%", fraction * 100.),
                        semibold(13.),
                        text_color,
                    );
                }
                if count > 0 {
                    ui.painter().text(
                        row.right_top() + Vec2::new(-4., 11.),
                        Align2::RIGHT_CENTER,
                        count.to_string(),
                        font.clone(),
                        date_color,
                    );
                }
                let wrong = poll.quiz && answer.chosen && !answer.correct;
                let color = if wrong {
                    palette_color("boxTextFgError")
                } else if poll.quiz && answer.correct {
                    palette_color("boxTextFgGood")
                } else {
                    bar_color
                };
                let left = row.left_bottom() + Vec2::new(34., -8.);
                let bar_width = (width - 38.).max(0.);
                let track = Rect::from_min_size(left, Vec2::new(bar_width, 4.));
                let fraction = (count as f32 / max_votes as f32).clamp(0., 1.);
                let filled = Rect::from_min_size(
                    left,
                    Vec2::new((4. + (bar_width - 4.) * fraction).min(bar_width), 4.),
                );
                ui.painter()
                    .rect_filled(track, 2., color.gamma_multiply(0.15));
                ui.painter().rect_filled(filled, 2., color);
                if answer.chosen || (poll.quiz && answer.correct) {
                    let (key, masks) = if wrong {
                        (
                            "poll-choice-wrong",
                            super::channel_tools::resource!("poll_choice_wrong"),
                        )
                    } else {
                        (
                            "poll-choice-right",
                            super::channel_tools::resource!("poll_choice_right"),
                        )
                    };
                    let icon = super::assets::load_adaptive_mask(ui.ctx(), key, masks);
                    let center = left + Vec2::new(-12., 2.);
                    let icon_rect = Rect::from_center_size(center, Vec2::splat(14.));
                    ui.painter()
                        .rect_filled(icon_rect, if poll.multiple { 3. } else { 7. }, color);
                    paint_icon(
                        ui.painter(),
                        &icon,
                        icon_rect,
                        palette_color("activeButtonFg"),
                    );
                }
            } else {
                let center = row.left_center() + Vec2::new(9., 0.);
                let stroke = egui::Stroke::new(
                    2.,
                    if response.hovered() && can_vote {
                        date_color
                    } else {
                        date_color.gamma_multiply(0.7)
                    },
                );
                if poll.multiple {
                    let bounds = Rect::from_center_size(center, Vec2::splat(16.));
                    if active {
                        ui.painter().rect_filled(bounds, 3., link_color);
                        ui.painter().line(
                            vec![
                                center + Vec2::new(-4., 0.),
                                center + Vec2::new(-1., 3.),
                                center + Vec2::new(4., -3.),
                            ],
                            egui::Stroke::new(1.5, text_color),
                        );
                    } else {
                        ui.painter()
                            .rect_stroke(bounds, 3., stroke, egui::StrokeKind::Inside);
                    }
                } else {
                    ui.painter().circle_stroke(center, 8., stroke);
                }
            }
            ui.painter().text(
                (if show_results {
                    line
                } else {
                    row.left_center()
                }) + Vec2::new(34., 0.),
                Align2::LEFT_CENTER,
                ellipsize(
                    ui,
                    app.display_text(&answer.title),
                    font.clone(),
                    (width - if show_results && count > 0 { 67. } else { 38. }).max(10.),
                ),
                font.clone(),
                text_color,
            );
            if can_vote
                && response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
            {
                if poll.multiple {
                    if let Some(index) = selected.iter().position(|option| *option == answer.option)
                    {
                        selected.remove(index);
                    } else {
                        selected.push(answer.option.clone());
                    }
                } else {
                    submitted = Some(vec![answer.option.clone()]);
                }
            }
        }
        if can_add_poll_answer(message, poll) {
            let id = egui::Id::unique(("poll-new-answer", chat, message.id));
            let mut draft = ui.ctx().data(|data| data.get_temp::<String>(id));
            if draft.as_ref().is_some_and(|text| {
                poll.answers
                    .iter()
                    .any(|answer| answer.title == text.trim())
            }) {
                draft = None;
            }
            ui.allocate_ui(Vec2::new(width, 30.), |ui| {
                if let Some(text) = draft.as_mut() {
                    ui.horizontal(|ui| {
                        let input = ui.add_enabled(
                            allowed,
                            egui::TextEdit::singleline(text)
                                .id(id.with("text"))
                                .hint_text("Текст ответа")
                                .desired_width((width - 100.).max(55.)),
                        );
                        let valid = allowed
                            && !text.trim().is_empty()
                            && text.encode_utf16().count() <= 100;
                        let save =
                            ui.add_enabled(valid, egui::Button::new("Добавить").frame(false));
                        if valid
                            && (save.clicked()
                                || (input.lost_focus()
                                    && ui.input(|input| input.key_pressed(egui::Key::Enter))))
                        {
                            action.push(MainAction::AddPollAnswer(
                                chat,
                                message.id,
                                text.trim().to_owned(),
                            ));
                        }
                    });
                } else if ui
                    .add_enabled(
                        allowed,
                        egui::Button::new("+ Добавить вариант ответа").frame(false),
                    )
                    .clicked()
                {
                    draft = Some(String::new());
                    ui.memory_mut(|memory| memory.request_focus(id.with("text")));
                }
            });
            ui.ctx().data_mut(|data| {
                if let Some(draft) = draft {
                    data.insert_temp(id, draft);
                } else {
                    data.remove::<String>(id);
                }
            });
        }
        let vote_count = format!("{total} {}", plural_ru(total, "голос", "голоса", "голосов"));
        let mut footer = vote_count.clone();
        let mut footer_action = None;
        let mut arrow = None;
        if author_results {
            footer = "Голосовать".into();
            footer_action = Some(PollFooterAction::Choose);
            arrow = Some(true);
        } else if poll.multiple
            && !voted
            && !show_results
            && (allowed && !selected.is_empty() || !author_can_view)
        {
            footer = "Проголосовать".into();
            if allowed && !selected.is_empty() {
                footer_action = Some(PollFooterAction::Submit);
            }
        } else if author_can_view {
            footer_action = Some(if poll.anonymous {
                PollFooterAction::Reveal
            } else {
                PollFooterAction::List
            });
            arrow = Some(false);
        } else if !poll.anonymous && (voted || show_results) && total > 0 && !message.local_deleted
        {
            footer_action = Some(PollFooterAction::List);
        } else if total == 0 {
            footer = if poll.quiz {
                "Нет ответов"
            } else {
                "Нет голосов"
            }
            .into();
        } else if poll.quiz {
            footer = format!("{total} {}", plural_ru(total, "ответ", "ответа", "ответов"));
        }
        let clickable = footer_action.is_some();
        let (row, response) = ui.allocate_exact_size(
            Vec2::new(width, POLL_FOOTER_HEIGHT),
            if clickable {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        if clickable && response.is_pointer_button_down_on() {
            ui.painter().rect_filled(row, 4., ripple_color);
        }
        let color = if clickable { link_color } else { date_color };
        let font = if clickable { semibold(13.) } else { font };
        let galley = ui.painter().layout_no_wrap(footer, font, color);
        let text_left = row.center().x - (galley.size().x + arrow.map_or(0., |_| 8.)) / 2.;
        let label_left = text_left + if arrow == Some(true) { 8. } else { 0. };
        let label_top = row.center().y - galley.size().y / 2.;
        let arrow_left = if arrow == Some(false) {
            label_left + galley.size().x
        } else {
            text_left
        };
        ui.painter()
            .galley(Pos2::new(label_left, label_top), galley, color);
        if let Some(back) = arrow {
            let icon = super::assets::load_adaptive_mask(
                ui.ctx(),
                "poll-results-arrow",
                super::channel_tools::resource!("dialogs/dialogs_topic_arrow"),
            );
            let uv = if back {
                Rect::from_min_max(Pos2::new(1., 0.), Pos2::new(0., 1.))
            } else {
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.))
            };
            ui.painter().image(
                icon.id(),
                Rect::from_min_size(
                    Pos2::new(arrow_left, row.center().y - 6.),
                    Vec2::new(8., 12.),
                ),
                uv,
                palette_color("historyReplyIconFg"),
            );
        }
        if let Some(footer_action) = footer_action
            && response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
        {
            match footer_action {
                PollFooterAction::Submit => submitted = Some(selected.clone()),
                PollFooterAction::Reveal => ui.ctx().data_mut(|data| {
                    data.insert_temp(results_id, true);
                }),
                PollFooterAction::Choose => {
                    ui.ctx().data_mut(|data| data.remove::<bool>(results_id))
                }
                PollFooterAction::List => {
                    action.push(MainAction::OpenPollResults(chat, message.id))
                }
            }
        }
    });
    if !voted && submitted.is_none() && !selected.is_empty() {
        ui.ctx()
            .data_mut(|data| data.insert_temp(selection_id, selected));
    } else {
        ui.ctx()
            .data_mut(|data| data.remove::<Vec<Vec<u8>>>(selection_id));
    }
    if let Some(options) = submitted {
        action.push(MainAction::VotePoll(chat, message.id, options));
    }
}

enum PollFooterAction {
    Submit,
    Reveal,
    Choose,
    List,
}


fn compose_bar(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat_id: i64,
    icons: &ChatIcons,
    action: &mut Vec<MainAction>,
) {
    let Some((_, message, mode)) = app
        .compose_message
        .as_ref()
        .filter(|(id, _, _)| *id == chat_id)
    else {
        return;
    };
    let pending =
        *mode == ComposeMode::Edit && app.pending_message_actions.contains(&(chat_id, message.id));
    // upstream compose_controls FieldHeader: historyReplyHeight 49, historyReplySkip 53.
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), REPLY_BAR_HEIGHT),
        Sense::hover(),
    );
    let painter = ui.painter();
    let detail=app.reply_data.as_ref().filter(|d|*mode==ComposeMode::Reply && d.message==message.id);
    let source=detail.map_or(chat_id,|d|d.source);
    let quote=detail.and_then(|d|d.quote.as_ref());
    let icon = match mode {
        ComposeMode::Reply if quote.is_some()=>&icons.quote,
        ComposeMode::Reply => &icons.reply,
        ComposeMode::Edit => &icons.edit,
    };
    paint_icon(
        painter,
        icon,
        Rect::from_min_size(rect.min + Vec2::new(7.0, 7.0), Vec2::splat(40.0)),
        palette_color("windowBgActive"),
    );
    let cancel_rect = Rect::from_min_size(
        Pos2::new(rect.right() - REPLY_BAR_HEIGHT, rect.top()),
        Vec2::splat(REPLY_BAR_HEIGHT),
    );
    let mut text_left = rect.left() + REPLY_BAR_SKIP;
    if *mode == ComposeMode::Reply && cancel_rect.left() - text_left >= 80. {
        if let Some(media) = reply::image_for(message, app.ayu.streamer_mode) {
            let tile = Rect::from_center_size(Pos2::new(text_left + 16., rect.center().y), Vec2::splat(32.0));
            reply::paint_thumbnail(ui, app, source, message.id, media, tile, action);
            text_left = tile.right() + 8.;
        }
    }
    let available = (cancel_rect.left() - text_left - 6.0).max(0.0);
    let name = match mode {
        ComposeMode::Reply if quote.is_some()=>"Ответ на цитату",
        ComposeMode::Reply => "В ответ",
        ComposeMode::Edit => "Редактирование",
    };
    let name = quote::sender(app,source,message)
        .map(|sender| format!("{name} {}", app.display_text(sender)))
        .unwrap_or_else(|| name.to_owned());
    painter.text(
        Pos2::new(
            text_left,
            rect.top() + REPLY_BAR_PADDING_TOP,
        ),
        Align2::LEFT_TOP,
        ellipsize(ui, &name, semibold(13.0), available),
        semibold(13.0),
        palette_color("windowBgActive"),
    );
    let body = quote.filter(|_|!app.ayu.streamer_mode).map_or_else(||reply::preview_body(app,message),|q|std::borrow::Cow::Borrowed(&q.body));
    let ink = palette_color("windowFg");
    let preview = super::rich_text::preview_galley(ui, &body, ink, available);
    let painter = ui.painter_at(rect.with_max_x(cancel_rect.left()));
    let at = Pos2::new(text_left, rect.top() + REPLY_BAR_PADDING_TOP + 17.0);
    super::spoiler::cover(&painter, at, &preview, &body, ink, None);
    painter.galley(at, preview, ink);
    if *mode==ComposeMode::Reply{
        let preview=ui.interact(rect.with_max_x(cancel_rect.left()),egui::Id::unique(("reply-options",chat_id)),Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if preview.secondary_clicked() || (preview.clicked() && ui.input(|i|i.modifiers.ctrl)){
            action.push(MainAction::OpenMessage(source,message.id));
        }else if preview.clicked(){action.push(MainAction::ReplyOptions);}
    }
    let cancel_response = ui.interact(
        cancel_rect,
        egui::Id::unique(("compose-cancel", chat_id)),
        Sense::click(),
    );
    let cancel_color = if cancel_response.hovered() {
        palette_color("menuIconFgOver")
    } else {
        palette_color("menuIconFg")
    };
    paint_icon(
        ui.painter(),
        &icons.cancel,
        Rect::from_center_size(cancel_rect.center(), Vec2::splat(24.0)),
        cancel_color,
    );
    if !pending {
        if cancel_response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Отмена")
            .clicked()
        {
            action.push(MainAction::CancelCompose);
        }
    } else {
        ui.put(
            Rect::from_center_size(cancel_rect.center(), Vec2::splat(20.0)),
            egui::Spinner::new()
                .size(16.0)
                .color(palette_color("windowBgActive")),
        );
    }
}

pub(super) fn show_status_notice(root: &mut egui::Ui, app: &mut RAyugramApp) {
    crate::ui::rich_text::blocks::show_notice(root);
    let Some((text, started)) = app.status_notice.clone() else {
        return;
    };
    let elapsed = started.elapsed();
    if elapsed >= std::time::Duration::from_secs(4) {
        app.status_notice = None;
        return;
    }
    egui::Area::new(egui::Id::unique("download-status"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -24.0))
        .show(root.ctx(), |ui| {
            egui::Frame::new()
                .fill(palette_color("windowBgOver"))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(14, 8))
                .show(ui, |ui| {
                    ui.set_max_width(560.0);
                    ui.label(
                        RichText::new(text)
                            .color(palette_color("windowFg"))
                            .size(13.0),
                    );
                });
        });
    root.ctx()
        .request_repaint_after(std::time::Duration::from_secs(4).saturating_sub(elapsed));
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    mod composer_actions;
    mod concealed_media;
    mod links;
    mod paid;

    fn frame(ctx: &egui::Context, app: &mut RAyugramApp, width: f32, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 480.0))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            show_main_with_attach_callbacks(app, ui, AttachCallbacks::default())
        });
        output.textures_delta.clear();
    }

    fn click(ctx: &egui::Context, app: &mut RAyugramApp, pos: Pos2) {
        for pressed in [true, false] {
            frame(
                ctx,
                app,
                380.0,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        frame(ctx, app, 380.0, vec![]);
    }

    #[test]
    fn history_menu_is_anchored_to_the_three_dots_at_260_pixels() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let chat = private_chat(42);
        app.selected_chat = Some(chat.id);
        app.histories.entry(chat.id).or_default().initialized = true;
        app.chats.push(chat);
        frame(&ctx, &mut app, 960.0, vec![]);
        let button = ctx
            .read_response(egui::Id::unique(("chat-menu-toggle", 42_i64)))
            .unwrap();
        let menu = egui::Popup::default_response_id(&button);
        let pos = button.rect.center();
        for pressed in [true, false] {
            frame(
                &ctx,
                &mut app,
                960.0,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Secondary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        let output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960.0, 480.0))),
                events: vec![egui::Event::PointerMoved(Pos2::new(100.0, 100.0))],
                ..Default::default()
            },
            |ui| show_main_with_attach_callbacks(&mut app, ui, AttachCallbacks::default()),
        );
        let rect = ctx
            .memory(|memory| memory.area_rect(menu))
            .expect("chat menu is visible");
        assert!((rect.width() - 260.0).abs() <= 1.0, "{rect:?}");
        assert!(
            (rect.right() - (button.rect.right() - 6.0)).abs() <= 1.0
                && (rect.top() - (button.rect.top() + 45.0)).abs() <= 1.0,
            "{rect:?}"
        );
        assert!(output.shapes.iter().any(
            |shape| matches!(&shape.shape, egui::Shape::Circle(circle)
            if circle.center == button.rect.min + Vec2::new(20.0, 27.0)
                && circle.radius == 20.0
                && circle.fill == palette_color("windowBgOver"))
        ));
    }

    #[test]
    fn direct_topics_escape_closes_inbox_from_all_or_selected_sender() {
        for selected in [None, Some(17)] {
            let ctx = egui::Context::default();
            let mut app = RAyugramApp::isolated(&ctx);
            let mut chat = private_chat(42);
            chat.direct_messages = true;
            app.selected_chat = Some(chat.id);
            app.direct_topics.chat = Some(chat.id);
            app.direct_topics.count = Some(3);
            app.direct_topics.selected = selected;
            app.histories.entry(chat.id).or_default().initialized = true;
            app.chats.push(chat);
            frame(&ctx, &mut app, 960., vec![]);
            frame(&ctx, &mut app, 960., vec![egui::Event::Key {
                key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]);
            assert!(app.selected_chat.is_none());
            assert!(app.direct_topics.chat.is_none());
        }
    }

    #[test]
    fn direct_topic_placement_cycles_around_history_and_persists_per_chat() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let mut chat = private_chat(42);
        chat.direct_messages = true;
        app.selected_chat = Some(chat.id);
        app.direct_topics.chat = Some(chat.id);
        app.direct_topics.count = Some(3);
        app.chats.push(chat.clone());
        let button = egui::Id::unique(("direct-tabs-placement", chat.id));
        let click_button = |app: &mut RAyugramApp, expected| {
            frame(&ctx, app, 960., vec![]);
            let pos = ctx.read_response(button).unwrap().rect.center();
            for pressed in [true, false] {
                frame(
                    &ctx,
                    app,
                    960.,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
            frame(&ctx, app, 960., vec![]);
            frame(&ctx, app, 960., vec![]);
            assert_eq!(
                super::super::direct_topics::position(app, &chat),
                Some(expected)
            );
            ctx.read_response(button).unwrap().rect.center()
        };
        use super::super::direct_topics::Position;
        let bottom = click_button(&mut app, Position::Bottom);
        let left = click_button(&mut app, Position::Left);
        assert_eq!(left.x, bottom.x);
        assert!(bottom.y > left.y + 200., "{bottom:?} {left:?}");
        let encoded = toml::to_string(&app.settings).unwrap();
        app.settings = toml::from_str(&encoded).unwrap();
        assert_eq!(
            super::super::direct_topics::position(&app, &chat),
            Some(Position::Left)
        );
        click_button(&mut app, Position::Top);
        app.direct_topics.chat = Some(43);
        chat.id = 43;
        assert_eq!(
            super::super::direct_topics::position(&app, &chat),
            Some(Position::Top)
        );
    }

    #[test]
    fn map_marker_and_microphone_use_native_geometry() {
        use crate::media::presentation::geo::{GeoPoint, GeoPreview};

        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let ids = chat_icons(&ctx);
        let microphone = app.assets.record.id();
        let chat = private_chat(42);
        let mut message = text_message(1);
        message.media = Some(
            serde_json::from_value(serde_json::json!({
                "id": 9, "kind": "Photo", "width": 320, "height": 240,
                "round": false, "thumbnail_only": true, "spoiler": false,
                "geo": GeoPreview::new(GeoPoint::new(53.35, 83.78, 1).unwrap(), None, None),
            }))
            .unwrap(),
        );
        let preview = ctx.load_texture(
            "test-map",
            egui::ColorImage::filled([1, 1], Color32::WHITE),
            Default::default(),
        );
        app.media_content.insert(
            (chat.id, message.id),
            crate::ui::MediaContent {
                backdrop: None,
                frames: vec![preview],
                deadlines: vec![],
                duration: std::time::Duration::ZERO,
                width: 320,
                height: 240,
                started: std::time::Instant::now(),
                bytes: 4,
            },
        );
        let mut map = Rect::NOTHING;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            map = show_media(
                ui,
                &app,
                &chat,
                &message,
                false,
                false,
                false,
                AyuBubbleSettings::new(16, 1.0, false),
                None,
                0.0,
                &mut Vec::new(),
            )
            .unwrap();
            let row = Rect::from_min_size(map.left_bottom(), Vec2::new(44.0, 46.0));
            crate::ui::voice::record_button(ui, &mut app, chat.id, row, row);
        });
        output.textures_delta.clear();
        let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
        let bounds = |texture| {
            primitives
                .iter()
                .find_map(|item| match &item.primitive {
                    egui::epaint::Primitive::Mesh(mesh) if mesh.texture_id == texture => {
                        Some((mesh.calc_bounds(), mesh.vertices[0].color))
                    }
                    _ => None,
                })
                .unwrap()
        };
        let (pin, red) = bounds(ids.map_pin.id());
        assert_eq!(pin.center_bottom(), map.center());
        assert_eq!(pin.size(), Vec2::splat(44.0));
        assert_eq!(red, Color32::from_rgb(0xfd, 0x44, 0x44));
        assert_eq!(bounds(ids.map_pin_inner.id()).0, pin);
        assert_eq!(bounds(microphone).0.size(), Vec2::splat(40.0));
    }

    #[test]
    fn composer_shortcuts_respect_newlines_and_ime_commits() {
        use egui::{Event, ImeEvent, Key, Modifiers};
        let key = |modifiers| Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        for (ctrl_enter, modifiers, send) in [
            (false, Modifiers::NONE, true),
            (false, Modifiers::SHIFT, false),
            (false, Modifiers::CTRL, false),
            (true, Modifiers::NONE, false),
            (true, Modifiers::CTRL, true),
            (true, Modifiers::SHIFT, false),
            (false, Modifiers::CTRL | Modifiers::SHIFT, true),
        ] {
            let ctx = egui::Context::default();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events: vec![key(modifiers)],
                    ..Default::default()
                },
                |ui| {
                    assert_eq!(
                        compose_submit(ui, compose_field_id(3), true, false, ctrl_enter),
                        send
                    );
                    assert_eq!(
                        ui.input(|i| i.events.iter().any(|e| matches!(
                            e,
                            Event::Key {
                                key: Key::Enter,
                                ..
                            }
                        ))),
                        !send
                    );
                },
            );
            output.textures_delta.clear();
        }
        let ctx = egui::Context::default();
        for events in [
            vec![Event::Ime(ImeEvent::Preedit {
                text: "仮".into(),
                active_range_chars: None,
            })],
            vec![key(Modifiers::NONE)],
            vec![
                Event::Ime(ImeEvent::Commit("字".into())),
                key(Modifiers::NONE),
            ],
        ] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    assert!(!compose_submit(ui, compose_field_id(3), true, false, false));
                },
            );
            output.textures_delta.clear();
        }
    }

    #[test]
    fn album_rows_share_footer_but_keep_each_attachment_action_and_jump() {
        for (kind, count) in [(MediaKind::Photo, 4), (MediaKind::Document, 6)] {
            let ctx = egui::Context::default();
            let mut app = RAyugramApp::isolated(&ctx);
            let mut chat = private_chat(42);
            chat.kind = ChatKind::Channel;
            chat.broadcast = true;
            chat.members_count = Some(7419);
            assert_eq!(chat_status(&chat).0, "7\u{a0}419 подписчиков");
            app.chats.push(chat);
            app.selected_chat = Some(42);
            let history = app.histories.entry(42).or_default();
            history.initialized = true;
            for id in 1..=count {
                let mut part = text_message(id);
                if id != count {
                    part.text.clear();
                    part.formatted = crate::text::entities::TextWithEntities::plain("");
                }
                part.outgoing = false;
                part.grouped_id = Some(101);
                part.views = Some(10300);
                part.replies = Some(crate::model::MessageReplies {
                    count: 2008,
                    unread: 0,
                    comments: true,
                    recent: Vec::new(),
                });
                part.media = Some(serde_json::from_value(serde_json::json!({
                    "id": 1000 + id,
                    "kind": kind,
                    "round": false,
                    "width": if kind == MediaKind::Photo { [800, 220, 960, 200][(id - 1) as usize] } else { 0 },
                    "height": if kind == MediaKind::Photo { 400 } else { 0 },
                    "thumbnail_only": false,
                    "spoiler": false,
                    "file_name": format!("full-demo-{id}.apk"),
                    "file_size": 133732000,
                })).unwrap());
                history.messages.push_back(part);
                if id == 2 {
                    let mut reply = text_message(100);
                    reply.outgoing = false;
                    history.messages.push_back(reply);
                }
            }
            let target = egui::Id::unique(("history-target-message", 42_i64));
            ctx.data_mut(|data| data.insert_temp(target, count));
            let mut actions = Vec::new();
            let mut rendered = |events| {
                actions.clear();
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1060., 800.))),
                        events,
                        ..Default::default()
                    },
                    |ui| messages(ui, &app, &app.chats[0], &mut actions),
                );
                output.textures_delta.clear();
                actions
                    .iter()
                    .any(|action| matches!(action, MainAction::DownloadMedia(42, 3, 1003)))
            };
            rendered(vec![]);
            rendered(vec![]);
            rendered(vec![]);
            assert!(!ctx.data(|data| data.get_temp::<i32>(target).is_some()));
            let item = |id: i32| {
                ctx.read_response(egui::Id::unique(("message-menu", 42_i64, id)))
                    .unwrap()
                    .rect
            };
            for id in 1..count {
                assert!(!item(id).intersect(item(id + 1)).is_positive());
            }
            assert!(item(100).top() >= item(count).bottom());
            assert!(
                ctx.read_response(egui::Id::unique(("message-comments", 42_i64, 1_i32)))
                    .is_some()
            );
            for id in 2..=count {
                assert!(
                    ctx.read_response(egui::Id::unique(("message-comments", 42_i64, id)))
                        .is_none()
                );
            }
            if kind == MediaKind::Photo {
                assert!(item(2).left() < item(3).left());
                assert_eq!(item(2).top(), item(3).top());
            } else {
                assert_eq!(item(2).top() - item(1).top(), 54.);
                let pos = egui::pos2(item(3).left() + 32., item(3).center().y);
                let mut picked_third_file = false;
                for pressed in [true, false] {
                    picked_third_file |= rendered(vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ]);
                }
                assert!(picked_third_file);
            }
        }
    }

    #[test]
    fn uncaptioned_album_paints_selected_reaction_below_the_photos() {
        use crate::reactions::model::{ReactionCount, ReactionId, ReactionsUpdate, RecentReaction};

        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let mut chat = private_chat(42);
        chat.kind = ChatKind::Group;
        app.chats.push(chat);
        let emoji = ReactionId::Emoji("❤️".into());
        for id in [1, 2] {
            let mut part = text_message(id);
            part.grouped_id = Some(10);
            part.outgoing = false;
            part.text.clear();
            part.formatted = crate::text::entities::TextWithEntities::plain("");
            part.media = Some(serde_json::from_value(serde_json::json!({
                "id": 200 + id,
                "kind": MediaKind::Photo,
                "width": 400,
                "height": 400,
                "round": false,
                "spoiler": false,
                "thumbnail_only": false,
            })).unwrap());
            if id == 1 {
                part.reactions.apply_update(ReactionsUpdate {
                    counts: vec![ReactionCount {
                        id: emoji.clone(), count: 1, my: true, chosen_order: Some(0),
                    }],
                    recent: vec![(emoji.clone(), RecentReaction {
                        peer_id: 19, date: 0, big: false, unread: false, my: true,
                    })],
                    ..Default::default()
                });
            }
            let history = app.histories.entry(42).or_default();
            history.initialized = true;
            history.messages.push_back(part);
        }

        let render = || ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1060., 800.))),
                ..Default::default()
            },
            |ui| messages(ui, &app, &app.chats[0], &mut Vec::new()),
        );
        render().textures_delta.clear();
        let mut output = render();
        output.textures_delta.clear();
        let last_tile = ctx.read_response(egui::Id::unique(("message-menu", 42_i64, 2_i32))).unwrap().rect;
        let chip = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect)
                if rect.fill == palette_color("msgServiceFg")
                    && rect.rect.size() == Vec2::new(45., 22.) => Some(rect.rect),
            _ => None,
        }).expect("selected reaction with one avatar");
        assert_eq!(chip.top(), last_tile.bottom() + inline_reactions::MEDIA_GAP);
    }

    #[test]
    fn uncaptioned_channel_gif_places_hover_status_over_media_and_reactions_after_comments() {
        use crate::reactions::model::{ReactionCount, ReactionId, ReactionsUpdate};

        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let mut chat = private_chat(42);
        chat.kind = ChatKind::Channel;
        chat.broadcast = true;
        let mut message = text_message(7);
        message.outgoing = false;
        message.text.clear();
        message.formatted = crate::text::entities::TextWithEntities::plain("");
        message.views = Some(13);
        message.media = Some(serde_json::from_value(serde_json::json!({
            "id": 11, "kind": MediaKind::Gif, "width": 320, "height": 240,
            "round": false, "spoiler": false, "thumbnail_only": false,
        })).unwrap());
        message.replies = Some(crate::model::MessageReplies {
            count: 0, unread: 0, comments: true, recent: vec![],
        });
        message.reactions.apply_update(ReactionsUpdate {
            counts: vec![ReactionCount { id: ReactionId::Emoji("❤️".into()), count: 1, my: true, chosen_order: Some(0) }],
            ..Default::default()
        });
        app.media_content.insert((42, 7), super::super::assets::media_content(
            &ctx, crate::media::DecodedMedia {
                frames: vec![image::RgbaImage::new(320, 240)], deadlines: vec![Default::default()],
                duration: Default::default(), width: 320, height: 240,
            }, 42, 7,
        ).unwrap());
        let mut output = ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(860., 600.))),
            events:vec![egui::Event::PointerMoved(egui::pos2(100.,110.))],
            ..Default::default()
        }, |ui| message_bubble(ui, &app, &chat, &message, false, false, None, false, &mut Vec::new()));
        output.textures_delta.clear();
        let text_y = |label: &str| output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos.y),
            _ => None,
        }).unwrap_or_else(|| panic!("missing {label}"));
        let gif = text_y("GIF");
        let date = text_y(&crate::model::format_message_time(message.timestamp));
        let comments = text_y("Прокомментировать");
        assert!(date - gif > 190. && date < comments);
        assert!(text_y("1") > comments);
    }

    #[test]
    fn long_message_author_fits_above_the_reply_and_body() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let mut chat = private_chat(42);
        chat.kind = ChatKind::Group;
        let mut original = text_message(6);
        original.sender = Some("Original author".into());
        app.histories.entry(chat.id).or_default().messages.push_back(original);

        let name = "Очень длинное имя — 私はゲイで 👩‍💻 / ".repeat(5);
        let body = "Body remains below the reply";
        let mut message = text_message(7);
        message.sender = Some(name.clone());
        message.outgoing = false;
        message.text = body.into();
        message.formatted = crate::text::entities::TextWithEntities::plain(body);
        message.reply_to = Some(crate::model::ReplyTo {
            message_id: 6,
            peer_id: None,
            top_message_id: None,
            manual_quote: false,
            quote_text: None,
            quote_entities: Vec::new(),
        });

        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(260., 240.))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            message_bubble(ui, &app, &chat, &message, false, false, None, false, &mut Vec::new());
        });
        output.textures_delta.clear();
        let text_shape = |value: &str| {
            output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == value => Some(text),
                _ => None,
            }).unwrap()
        };
        let author = text_shape(&name);
        let reply = text_shape("Original author");
        let body = text_shape(body);
        assert!(author.galley.elided);
        assert_eq!(author.galley.rows.len(), 1);
        assert!(author.pos.x + author.galley.size().x <= 260.);
        assert!(author.pos.y + author.galley.size().y <= reply.pos.y);
        assert!(reply.pos.y + reply.galley.size().y <= body.pos.y);
    }

    #[test]
    fn comments_reserve_the_correct_span_for_faces_and_the_default_icon() {
        let start = |n| COMMENTS_SKIP_LEFT + comments_pics_width(n) + COMMENTS_SKIP_TEXT;
        assert_eq!([start(0), start(1), start(2), start(3), start(4)], [43., 44., 63., 82., 82.]);
    }

    #[test]
    fn comment_button_opens_the_discussion_of_the_clicked_post() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let mut chat = private_chat(42);
        chat.broadcast = true;
        chat.kind = ChatKind::Channel;
        app.chats.push(chat);
        app.selected_chat = Some(42);
        let mut post = text_message(7);
        post.replies = Some(crate::model::MessageReplies {
            count: 1,
            unread: 0,
            comments: true,
            recent: vec![8],
        });
        let history = app.histories.entry(42).or_default();
        history.initialized = true;
        history.messages.push_back(post);
        for _ in 0..3 {
            frame(&ctx, &mut app, 380., vec![]);
        }
        let id = egui::Id::unique(("message-comments", 42_i64, 7_i32));
        let pos = ctx.read_response(id).unwrap().rect.center();
        click(&ctx, &mut app, pos);
        assert_eq!(app.channel_tools.comments_post(), Some((42, 7)));
    }

    #[test]
    fn double_click_in_message_row_starts_a_reply() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.chats.push(private_chat(42));
        app.selected_chat = Some(42);
        let h = app.histories.entry(42).or_default();
        h.initialized = true;
        h.messages.push_back(text_message(7));
        for _ in 0..3 {
            frame(&ctx, &mut app, 380.0, vec![]);
        }
        let id = egui::Id::unique(("message-quick-action", 42_i64, 7_i32));
        let pos = ctx.read_response(id).unwrap().rect.center();
        click(&ctx, &mut app, pos);
        click(&ctx, &mut app, pos);
        assert!(
            app.compose_message
                .as_ref()
                .is_some_and(|(chat, msg, _)| *chat == 42 && msg.id == 7)
        );
    }

    pub(crate) fn text_message(id: i32) -> Message {
        Message {
            topic_peer_id: None,
            forum_topic_id: None,
            id,
            sender: None,
            text: "Hi".into(),
            formatted: crate::text::entities::TextWithEntities::plain("Hi"),
            timestamp: 1_700_000_000 + i64::from(id),
            edit_date: None,
            outgoing: true,
            is_service: false,
            service_reactions_allowed: false,
            is_dice:false,
            edit_forbidden:false,
            call: None,
            pinned: false,
            sender_id: Some(7),
            sender_name_color: None,
            sender_background_emoji: None,
            sender_status: None,
            no_forwards: false,
            media: None,
            views: None,
            forwards: None,
            grouped_id: None,
            reply_to: None,
            forwarded_from: None,
            reactions: crate::reactions::model::MessageReactions::new(None),
            local_deleted: false,
            filter_meta: Default::default(),
            rich_tables: None,
            web_page: None,
            invoice: None,
            keyboard: None,
            edit_hide: false,
            ttl_period: None,
            post_author: None,
            replies: None,
            poll: None,
            checklist: None,
            giveaway: None,
            notice: None,
        }
    }

    #[test]
    fn read_until_uses_ghost_setting_and_the_last_album_item() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let mut chat = private_chat(42);
        let mut first = text_message(8);
        first.outgoing = false;
        first.grouped_id = Some(50);
        let mut last = first.clone();
        last.id = 10;
        app.histories.entry(chat.id).or_default().messages.push_back(last);

        assert!(read_until_item(&app, &chat, &first).is_none());
        app.ayu.ghost_profile_mut(app.account.id as u64).set_send_read_messages(false);
        assert_eq!(read_until_item(&app, &chat, &first).map(|item| item.id), Some(10));
        chat.kind = ChatKind::Saved;
        assert!(read_until_item(&app, &chat, &first).is_none());
    }

    #[test]
    fn local_filters_preserve_history_and_recheck_edits() {
        use crate::ayu::{
            filters::{Engine, Rule},
            settings::AyuSettings,
        };
        use crate::text::entities::TextWithEntities;
        use std::collections::{BTreeSet, VecDeque};

        let mut chat = private_chat(-1_000_000_000_045);
        chat.broadcast = true;
        let mut messages: VecDeque<_> = (1..=3).map(text_message).collect();
        for (index, msg) in messages.iter_mut().enumerate() {
            msg.outgoing = index == 2;
            msg.text = ["Buy FOO", "hello", "Buy FOO"][index].into();
            msg.formatted = TextWithEntities::plain(&msg.text);
        }
        let mut settings = AyuSettings::default();
        let mut engine = Engine::default();
        let rule = Rule {
            text: "^buy foo$".into(),
            insensitive: true,
            ..Default::default()
        };
        engine.replace(vec![rule.clone()]);
        assert!(engine.hidden(&settings, &chat, &messages).is_empty());
        settings.filters_enabled = true;
        assert_eq!(
            engine.hidden(&settings, &chat, &messages),
            BTreeSet::from([1])
        );
        assert_eq!(messages.len(), 3);
        messages[0].formatted = TextWithEntities::plain("edited");
        assert!(engine.hidden(&settings, &chat, &messages).is_empty());
        messages[0].formatted = TextWithEntities::plain("Buy Foo");
        engine.replace(vec![Rule {
            excluded: BTreeSet::from([-45]),
            ..rule.clone()
        }]);
        assert!(engine.hidden(&settings, &chat, &messages).is_empty());
        engine.replace(vec![Rule {
            reversed: true,
            ..rule.clone()
        }]);
        assert_eq!(
            engine.hidden(&settings, &chat, &messages),
            BTreeSet::from([2])
        );
        for invalid in ["", "   ", "("] {
            engine.replace(vec![Rule {
                text: invalid.into(),
                reversed: true,
                ..rule.clone()
            }]);
            assert!(engine.hidden(&settings, &chat, &messages).is_empty());
        }
        chat.broadcast = false;
        engine.replace(vec![rule]);
        assert!(engine.hidden(&settings, &chat, &messages).is_empty());
        settings.filters_enabled_in_chats = true;
        assert_eq!(
            engine.hidden(&settings, &chat, &messages),
            BTreeSet::from([1])
        );
        settings.filters_enabled_in_chats = false;
        engine.set_blocked([7]);
        assert!(engine.hidden(&settings, &chat, &messages).is_empty());
        settings.hide_from_blocked = true;
        assert_eq!(engine.hidden(&settings, &chat, &messages), BTreeSet::from([1, 2]));
        let group = chat.id;
        chat.id = 7;
        assert!(engine.hidden(&settings, &chat, &messages).is_empty());
        chat.id = group;
        engine.set_blocked([19]);
        messages[0].forwarded_from = Some(serde_json::from_str(r#"{"peer_id":19}"#).unwrap());
        assert_eq!(engine.hidden(&settings, &chat, &messages), BTreeSet::from([1]));
        messages[0].forwarded_from = None;
        engine.set_blocked([]);
        assert!(engine.hidden(&settings, &chat, &messages).is_empty());
        settings.hide_from_blocked = false;
        settings.shadow_ban_ids.insert(7);
        assert_eq!(
            engine.hidden(&settings, &chat, &messages),
            BTreeSet::from([1, 2])
        );
        chat.id = 7;
        assert!(engine.hidden(&settings, &chat, &messages).is_empty());
        settings.filters_enabled_in_chats = true;
        messages[1].filter_meta = crate::ayu::filters::MessageMeta {
            kind: Some(12),
            buttons: "<button>Open callback-id</button>\n".into(),
            empty_original: true,
            ..Default::default()
        };
        engine.replace(vec![Rule {
            text: r"^<button>Open callback-id</button>\n\n<type>12</type>$".into(),
            ..Default::default()
        }]);
        assert_eq!(
            engine.hidden(&settings, &chat, &messages),
            BTreeSet::from([2])
        );
    }

    pub(crate) fn private_chat(chat_id: i64) -> Chat {
        Chat {
            id: chat_id,
            title: "Test".into(),
            username: None,
            kind: ChatKind::Private,
            preview: String::new(),
            top_message: 0,
            preview_sender: None,
            preview_sender_id: None,
            preview_style: Default::default(),
            name_color: None,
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

    #[test]
    fn displayed_author_uses_telegram_name_color_in_both_themes() {
        use crate::ui::theme::Embedded;
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let chat = private_chat(53);
        let mut message = text_message(1);
        message.sender_id = Some(53);
        message.sender_name_color = Some(crate::model::PeerNameColor::Collectible {
            light: 0x914b52,
            dark: Some(0xe7acb2),
        });
        for (theme, expected) in [
            (Embedded::Classic, Color32::from_rgb(0x91, 0x4b, 0x52)),
            (Embedded::NightGreen, Color32::from_rgb(0xe7, 0xac, 0xb2)),
        ] {
            app.set_embedded_theme(theme);
            assert_eq!(sender_name_color(&app, &chat, &message), expected);
        }
    }

    #[test]
    fn dialog_preview_distinguishes_forward_authors_from_message_text() {
        use grammers_tl_types::{self as tl, Deserializable, Serializable};
        let mut chat = private_chat(42);
        let peer: tl::enums::Peer = tl::types::PeerUser { user_id: 42 }.into();
        // TL bare Message with no optional fields.
        let mut wire = Vec::new();
        {
            let mut write = |data: &[u8]| wire.extend_from_slice(data);
            0u32.serialize(&mut write);
            0u32.serialize(&mut write);
            37i32.serialize(&mut write);
            peer.serialize(&mut write);
            123i32.serialize(&mut write);
            "Note:  line\nbreak".to_owned().serialize(&mut write);
        }
        let mut raw = tl::types::Message::from_bytes(&wire).unwrap();
        chat.kind = ChatKind::Saved;
        let update = |chat: &mut Chat, raw: &tl::types::Message| {
            crate::telegram::set_dialog_preview(chat, &raw.clone().into(), |_| None);
        };
        update(&mut chat, &raw);
        assert_eq!(chat.preview, "Note: line break");
        assert_eq!(chat.top_message, 37);
        assert_eq!(chat.preview_sender, None);
        raw.message = "[Фото]".to_owned();
        update(&mut chat, &raw);
        assert_eq!(chat.preview, "[Фото]");
        assert!(!chat.preview_style.service);
        raw.message.clear();
        raw.media = Some(
            tl::types::MessageMediaPhoto {
                spoiler: false,
                live_photo: false,
                photo: None,
                video: None,
                ttl_seconds: None,
            }
            .into(),
        );
        update(&mut chat, &raw);
        assert_eq!(chat.preview, "Фотография");
        assert!(chat.preview_style.service);
        if let Some(tl::enums::MessageMedia::Photo(photo)) = &mut raw.media {
            photo.ttl_seconds = Some(5);
        }
        raw.message = "Caption of an expiring image".into();
        update(&mut chat, &raw);
        assert_eq!(chat.preview, "Самоуничтожающееся фото");
        assert!(chat.preview_thumbnail.is_none());
        raw.media = None;
        raw.message = "Note: line break".into();
        let mut header = tl::types::MessageFwdHeader {
            imported: false,
            saved_out: false,
            from_id: Some(peer),
            from_name: None,
            date: 100,
            channel_post: None,
            post_author: None,
            saved_from_peer: None,
            saved_from_msg_id: None,
            saved_from_id: None,
            saved_from_name: None,
            saved_date: None,
            psa_type: None,
        };
        raw.fwd_from = Some(header.clone().into());
        update(&mut chat, &raw);
        assert_eq!(chat.preview_sender_id, Some(42));
        header.saved_from_name = Some("Hidden sender".into());
        raw.fwd_from = Some(header.into());
        update(&mut chat, &raw);
        assert_eq!(chat.preview_sender.as_deref(), Some("Hidden sender"));
        assert_eq!(chat.preview_sender_id, None);
        chat.kind = ChatKind::Group;
        raw.out = true;
        update(&mut chat, &raw);
        assert_eq!(chat.preview_sender.as_deref(), Some("Вы"));
        let service = tl::types::MessageService {
            out: false,
            mentioned: false,
            media_unread: false,
            reactions_are_possible: false,
            silent: false,
            post: false,
            legacy: false,
            id: 38,
            from_id: None,
            peer_id: raw.peer_id,
            saved_peer_id: None,
            reply_to: None,
            date: 124,
            action: tl::enums::MessageAction::PinMessage,
            reactions: None,
            ttl_period: None,
        };
        crate::telegram::set_dialog_preview(&mut chat, &service.clone().into(), |_| None);
        assert_eq!(chat.top_message, 38);
        assert_eq!(chat.preview, "Сообщение закреплено");
        assert_eq!(chat.preview_sender, None);

        let mut chat = private_chat(42);
        chat.title = "Тест Фамилия".into();
        chat.unread = 1;
        let mut service = service;
        service.action = tl::enums::MessageAction::ContactSignUp;
        service.peer_id = tl::types::PeerUser { user_id: 42 }.into();
        for explicit in [false, true] {
            service.from_id = explicit.then(|| service.peer_id.clone());
            crate::telegram::set_dialog_preview(&mut chat, &service.clone().into(), |_| None);
            assert_eq!(chat.preview, "Тест Фамилия теперь в Telegram");
            assert!(chat.preview_style.service);
            assert_eq!(chat.preview_sender, None);
            assert_eq!(chat.unread, 1);
        }
    }

    #[test]
    fn messages_in_different_forum_topics_do_not_share_a_header() {
        let mut chat = private_chat(42);
        chat.forum = true;
        let mut first = text_message(2);
        let mut second = text_message(3);
        first.forum_topic_id = Some(5);
        second.forum_topic_id = Some(5);
        assert!(can_attach(&chat, &first, &second));
        second.forum_topic_id = Some(7);
        assert!(!can_attach(&chat, &first, &second));
    }

    #[test]
    fn wide_history_keeps_outgoing_style_and_moves_bubbles_photos_and_dates_together() {
        for kind in [ChatKind::Saved, ChatKind::Private, ChatKind::Group] {
            let ctx = egui::Context::default();
            let mut app = RAyugramApp::isolated(&ctx);
            app.account.id = 7;
            app.account.name = "Me".into();
            let mut chat = private_chat(if kind == ChatKind::Saved { 7 } else { 42 });
            chat.kind = kind;
            let mut message = text_message(1);
            message.sender_id = None;
            assert_eq!(photo_sender(&app, &chat, &message), (Some(7), "Me"));
            assert!(!has_sender_photo(&chat, &message, false));
            assert!(has_sender_photo(&chat, &message, true));
            let history = app.histories.entry(chat.id).or_default();
            history.initialized = true;
            history.messages.push_back(message);
            app.chats.push(chat);
            for width in [627., 879., 880., 1306., 627.] {
                let render = || ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 460.))),
                        ..Default::default()
                    },
                    |ui| messages(ui, &app, &app.chats[0], &mut Vec::new()),
                );
                render().textures_delta.clear();
                let mut output = render();
                output.textures_delta.clear();
                let painted = |color: &'static str| output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Rect(rect) if rect.fill == palette_color(color) => Some(rect.rect),
                    _ => None,
                }).unwrap();
                let bubble = painted("msgOutBg");
                let day = painted("msgServiceBg");
                if width >= 880. {
                    assert_eq!(bubble.left(), 56.);
                    assert_eq!(day.center().x, 271.);
                } else {
                    assert_eq!(bubble.right(), width - 16.);
                    assert_eq!(day.center().x, width / 2.);
                }
            }
        }
        let mut channel = private_chat(42);
        channel.kind = ChatKind::Channel;
        channel.broadcast = true;
        let mut post = text_message(2);
        post.sender_id = Some(channel.id);
        assert!(!has_sender_photo(&channel, &post, true));
        post.sender_id = Some(7);
        assert!(has_sender_photo(&channel, &post, false));
    }

    #[test]
    fn saved_forwards_use_the_visible_sender_and_original_photo_dimensions() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let chat_id = 42;
        let mut chat = private_chat(chat_id);
        chat.kind = ChatKind::Saved;
        let mut message = text_message(1);
        message.forwarded_from = Some(
            serde_json::from_value(serde_json::json!({
                "name": "Author", "peer_id": 77, "original_date": 1700100000
            }))
            .unwrap(),
        );
        assert!(!outgoing_layout(&chat, &message));
        assert_eq!(
            displayed_sender(&chat, &message),
            (Some(77), Some("Author"))
        );
        assert!(!show_forwarded_header(&chat, &message));
        assert!(!can_attach(&chat, &text_message(2), &message));
        let mut nested = message.clone();
        let forward = nested.forwarded_from.as_mut().unwrap();
        forward.saved_from_sender_id = Some(chat_id);
        forward.saved_from_name = Some("Self".into());
        assert!(outgoing_layout(&chat, &nested));
        assert!(show_forwarded_header(&chat, &nested));
        assert!(!can_attach(&chat, &nested, &message));
        app.account.id = chat_id;
        let mut hidden = message.clone();
        hidden.forwarded_from.as_mut().unwrap().peer_id = None;
        let sources = app.saved_author_sources(chat_id, &[hidden, message.clone(), nested.clone()]);
        assert_eq!(sources.len(), 1);
        assert_eq!(sources.get(&77), Some(&message.id));
        app.saved_authors.insert(77, crate::model::MessageAuthor {name: "Resolved author".into(), ..Default::default()});
        assert_eq!(sender_title(&app, &chat, &message), Some("Resolved author"));
        assert!(
            app.saved_author_sources(chat_id, std::slice::from_ref(&message))
                .is_empty()
        );
        assert_eq!(
            bottom_info_time(&app, &chat, &message),
            crate::model::format_saved_from(1700100000, chrono::Local::now())
        );

        // A decoded 98x198 preview must not replace the original geometry.
        let media = MediaPreview {
            id: 9,
            dc_id: None,
            resolution: Some((985, 2150)),
            kind: MediaKind::Photo,
            width: 985,
            height: 2150,
            round: false,
            media_unread: false,
            duration: None,
            voice_waveform: None,
            thumbnail_only: true,
            archived: false,
            spoiler: false,
            blurred_thumbnail: None, sticker: None, song: None,
            ttl_seconds: None,
            file_name: None,
            file_size: None,
            mime_type: None,
            geo: None,
        };
        let mut photo = text_message(2);
        photo.text.clear();
        photo.formatted = crate::text::entities::TextWithEntities::plain("");
        photo.media = Some(media);
        let thumb = ctx.load_texture(
            "test-portrait",
            egui::ColorImage::filled([98, 198], Color32::WHITE),
            Default::default(),
        );
        app.media_content.insert(
            (chat_id, 2),
            crate::ui::MediaContent {
                backdrop: None,
                frames: vec![thumb],
                deadlines: vec![],
                duration: std::time::Duration::ZERO,
                width: 98,
                height: 198,
                started: std::time::Instant::now(),
                bytes: 98 * 198 * 4,
            },
        );
        app.chats.push(chat);
        app.selected_chat = Some(chat_id);
        let history = app.histories.entry(chat_id).or_default();
        history.initialized = true;
        history.messages.extend([message, photo]);
        for _ in 0..3 {
            frame(&ctx, &mut app, 1000.0, vec![]);
        }
        let first = ctx
            .read_response(egui::Id::unique(("message-menu", chat_id, 1_i32)))
            .unwrap()
            .rect;
        let picture = ctx
            .read_response(egui::Id::unique(("message-menu", chat_id, 2_i32)))
            .unwrap()
            .rect;
        assert!(first.left() < picture.left(), "{first:?} {picture:?}");
        assert!(
            (picture.width() - 197.0).abs() <= 1.0 && (picture.height() - 430.0).abs() <= 1.0,
            "{picture:?}"
        );
    }

    #[test]
    fn ordinary_emoji_and_fast_share_follow_the_message_context() {
        use crate::text::entities::TextWithEntities;
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let mut chat = private_chat(42);
        let mut msg = text_message(1);
        msg.outgoing = false;
        assert!(!display_fast_share(&app, &chat, &msg));
        chat.broadcast = true;
        assert!(display_fast_share(&app, &chat, &msg));
        msg.no_forwards = true;
        assert!(!display_fast_share(&app, &chat, &msg));
        msg.no_forwards = false;
        chat.broadcast = false;
        msg.text = "👍🏽❤️👨‍👩‍👧".into();
        msg.formatted = TextWithEntities::plain(&msg.text);
        assert_eq!(isolated_emoji(&msg.formatted).unwrap().len(), 3);
        for text in ["👍👍👍👍", "👍 👍", "🙂hello", "hello", ""] {
            assert!(isolated_emoji(&TextWithEntities::plain(text)).is_none());
        }

        app.selected_chat = Some(chat.id);
        let history = app.histories.entry(chat.id).or_default();
        history.initialized = true;
        history.messages.push_back(msg);
        let msg_rect_id = egui::Id::unique(("message-menu", chat.id, 1_i32));
        let share_id = egui::Id::unique(("message-fast-share", chat.id, 1_i32));
        app.chats.push(chat);
        app.appearance.large_emoji = true;
        for _ in 0..2 {
            frame(&ctx, &mut app, 380.0, vec![]);
        }
        let large = ctx.read_response(msg_rect_id).unwrap().rect;
        assert!((large.height() - 38.0).abs() < 1.0, "{large:?}");
        assert!(ctx.read_response(share_id).is_none());
        app.appearance.large_emoji = false;
        frame(&ctx, &mut app, 380.0, vec![]);
        let regular = ctx.read_response(msg_rect_id).unwrap().rect;
        assert!(regular.width() < large.width(), "{regular:?} {large:?}");
    }

    #[test]
    fn saved_info_button_opens_a_side_column_and_restores_the_chat_width() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let id = 42_i64;
        app.account.id = id;
        let mut saved = private_chat(id);
        saved.kind = ChatKind::Saved;
        app.chats.push(saved);
        app.selected_chat = Some(id);
        app.histories.entry(id).or_default().initialized = true;
        app.drafts.insert(id, "Черновик".into());
        let width = 1100.;
        let toggle = egui::Id::unique(("chat-info", id));
        for _ in 0..2 {
            frame(&ctx, &mut app, width, vec![]);
        }
        let original = ctx.read_response(toggle).unwrap().rect;
        for open in [true, false] {
            let pos = ctx.read_response(toggle).unwrap().rect.center();
            for pressed in [true, false] {
                frame(
                    &ctx,
                    &mut app,
                    width,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
            frame(&ctx, &mut app, width, vec![]);
            frame(&ctx, &mut app, width, vec![]);
            assert_eq!(app.saved.open, open);
            assert_eq!(
                app.saved.side, open,
                "the split button selected the wrong view"
            );
            let rect = ctx.read_response(toggle).unwrap().rect;
            if open {
                assert!(
                    (original.right()
                        - rect.right()
                        - super::super::window::COLUMN_MIN_WIDTH_THIRD)
                        .abs()
                        < 3.,
                    "header moved from {original:?} to {rect:?} (window width {width})"
                );
            } else {
                assert_eq!(rect, original);
            }
            assert_eq!(app.drafts[&id], "Черновик");
            assert_eq!(app.selected_chat, Some(id));
        }
    }

    #[test]
    fn folder_change_and_archive_back_keep_the_history_only_in_split_layout() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let chat = 42;
        app.chats.push(private_chat(chat));
        app.archived_chats.push(private_chat(43));
        app.selected_chat = Some(chat);
        app.histories.entry(chat).or_default().initialized = true;
        app.drafts.insert(chat, "draft".into());
        frame(&ctx, &mut app, 960., vec![]);
        app.select_filter(3);
        assert_eq!(app.selected_chat, Some(chat));
        app.select_chat(crate::model::ARCHIVE_ROW_ID);
        assert!(app.show_archive);
        assert_eq!(app.active_filter_id, 0);
        assert_eq!(app.selected_chat, Some(chat));
        frame(&ctx, &mut app, 960., vec![]);
        frame(&ctx, &mut app, 960., vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert!(!app.show_archive);
        assert_eq!(app.selected_chat, Some(chat));
        app.select_chat(crate::model::ARCHIVE_ROW_ID);
        app.chat_search_active = true;
        frame(&ctx, &mut app, 960., vec![]);
        assert!(!app.show_archive && app.chat_search_active);
        app.select_filter(3);
        assert!(!app.chat_search_active);
        frame(&ctx, &mut app, 380., vec![]);
        app.select_filter(0);
        assert_eq!(app.selected_chat, None);
        assert_eq!(app.drafts[&chat], "draft");
    }

    #[test]
    fn narrow_chat_keeps_the_composer_and_returns_to_the_archive() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let chat_id = 42_i64;
        app.archived_chats.push(private_chat(chat_id));
        app.show_archive = true;
        app.selected_chat = Some(chat_id);
        let history = app.histories.entry(chat_id).or_default();
        history.initialized = true;
        history.messages.push_back(text_message(1));
        app.ayu.show_emoji_button_in_message_field = true;
        app.drafts.insert(chat_id, "draft".into());

        for _ in 0..2 {
            frame(&ctx, &mut app, 800.0, vec![]);
        }
        let field = compose_field_id(chat_id);
        assert!(
            ctx.read_response(field).unwrap().rect.left()
                >= crate::ui::window::COLUMN_MIN_WIDTH_LEFT
        );
        for _ in 0..2 {
            frame(&ctx, &mut app, 380.0, vec![]);
        }
        assert!(ctx.read_response(field).unwrap().rect.left() < COMPOSE_BUTTON_WIDTH);
        let bubble = ctx
            .read_response(egui::Id::unique(("message-menu", chat_id, 1_i32)))
            .unwrap()
            .rect;
        assert!(bubble.width() < bubble::MSG_MIN_WIDTH);
        assert!((bubble.right() - 364.0).abs() < 2.0, "{bubble:?}");
        assert!((400.0..430.0).contains(&bubble.bottom()), "{bubble:?}");
        let emoji = ctx
            .read_response(egui::Id::unique(("history-emoji", chat_id)))
            .unwrap()
            .rect;
        app.ayu.show_emoji_popup = true;
        frame(&ctx, &mut app, 380.0, vec![egui::Event::PointerMoved(emoji.center())]);
        assert!(app.emoji_panel.open);
        app.ayu.show_emoji_popup = false;
        frame(&ctx, &mut app, 380.0, vec![egui::Event::PointerMoved(emoji.center())]);
        assert!(!app.emoji_panel.open);
        click(&ctx, &mut app, emoji.center());
        assert!(app.emoji_panel.open);
        let tab = ctx
            .read_response(egui::Id::unique(("emoji-tab", chat_id, 0_usize)))
            .unwrap()
            .rect;
        assert!(tab.left() >= 0.0 && tab.bottom() <= emoji.top());
        click(&ctx, &mut app, emoji.center());
        assert!(!app.emoji_panel.open);

        app.histories
            .get_mut(&chat_id)
            .unwrap()
            .messages
            .extend((2..=45).map(text_message));
        frame(&ctx, &mut app, 380.0, vec![]);
        ctx.data_mut(|data| {
            data.insert_temp(
                egui::Id::unique(("history-target-message", chat_id)),
                12_i32,
            )
        });
        for _ in 0..3 {
            frame(&ctx, &mut app, 380.0, vec![]);
        }
        let target = ctx
            .read_response(egui::Id::unique(("message-menu", chat_id, 12_i32)))
            .unwrap()
            .rect;
        assert!((210.0..270.0).contains(&target.center().y), "{target:?}");

        let search = ctx
            .read_response(egui::Id::unique(("chat-search-toggle", chat_id)))
            .unwrap()
            .rect;
        click(&ctx, &mut app, search.center());
        assert!(app.chat_search_active);
        let back = egui::pos2(26.0, TOP_BAR_HEIGHT / 2.0);
        click(&ctx, &mut app, back);
        assert!(!app.chat_search_active);
        assert_eq!(app.selected_chat, Some(chat_id));
        click(&ctx, &mut app, back);
        assert_eq!(app.selected_chat, None);
        assert!(app.show_archive);
        assert_eq!(app.drafts.get(&chat_id).map(String::as_str), Some("draft"));
    }
}

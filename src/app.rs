use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    time::{Duration, Instant},
};

use eframe::egui;
use grammers_client::peer::Peer;
use grammers_tl_types as tl;
use tokio::sync::mpsc;

use crate::{
    ayu::settings::{AyuSettings, ValidationOptions},
    config::{AppPaths, Settings},
    model::{Account, Chat, HistoryDirection, Message},
    telegram::{
        ChannelNotifyChange, Command, ErrorScope, Event, MAX_CACHED_MESSAGES, StoryInteraction,
        StoryResult, TelegramHandle,
        filters::{ALL_CHATS_FILTER_ID, ChatFilter, FilterDialog, FolderUnread},
    },
    ui,
};

const EVENTS_PER_FRAME: usize = 256;
const MAX_MEDIA_BYTES: usize = 32 * 1024 * 1024;
const MAX_INACTIVE_MEDIA_BYTES: usize = 8 * 1024 * 1024;
const MAX_AVATARS: usize = 256;

#[test]
fn blocked_pushes_override_stale_pages_only_on_their_account() {
    use crate::telegram::settings_privacy::{OverviewAction,OverviewValues};
    let mut app = RAyugramApp::isolated(&egui::Context::default());
    app.account.id = 111;
    app.auth_generation = 9;
    app.ayu.filters_enabled = true;
    app.ayu.hide_from_blocked = true;
    let group = test_dialog(-51);
    let mut m = history_test_message(4);
    m.sender_id = Some(123);
    let messages = VecDeque::from([m]);
    let hidden = |app:&RAyugramApp| app.ayu_filters.hidden(&app.ayu,&group,&messages).contains(&4);
    let push = |account,generation,blocked| Event::PeerBlocked{account,generation,target:123,blocked};
    app.handle_event(push(222,9,true));
    app.handle_event(push(111,8,true));
    assert!(!hidden(&app));
    ui::settings_privacy::Overview::activate(&mut app,ui::SettingsPage::Blocked);
    assert!(app.worker.is_none());
    app.handle_event(push(111,9,true));
    app.handle_event(push(111,9,true));
    let empty = || Event::PrivacyOverview{account:111,generation:9,action:OverviewAction::Blocked,
        result:Ok(OverviewValues::Blocked(vec![]))};
    app.handle_event(empty());
    assert!(hidden(&app),"a reply started before the push must be discarded");
    app.handle_event(empty());
    assert!(!hidden(&app),"the one follow-up read supersedes both notifications");
    app.handle_event(push(111,9,true));
    assert!(hidden(&app));
    app.handle_event(push(111,9,false));
    assert!(!hidden(&app));
}

#[test]
fn avatar_eviction_keeps_photos_of_visible_dialogs() {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let texture = ctx.load_texture("test-avatar", egui::ColorImage::filled([1, 1], egui::Color32::WHITE), Default::default());
    let visible = 1;
    app.visible_chats = vec![visible];
    app.set_dialog_avatar_viewport(0..1);
    for id in 1..=(MAX_AVATARS as i64 + 1) {
        app.avatars.insert(id, texture.clone());
        app.avatar_order.push_back(id);
    }

    app.trim_media();
    assert_eq!(app.avatars.len(), MAX_AVATARS);
    assert!(app.avatar_for(visible).is_some());
    assert!(app.avatar_for(visible + 1).is_none());
}

#[test]
fn inactive_media_budget_evicts_old_previews_and_keeps_open_chat() {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    app.selected_chat = Some(1);
    let bytes = MAX_INACTIVE_MEDIA_BYTES;
    for key in [(1, 1), (2, 1), (3, 1)] {
        let preview = crate::media::DecodedMedia {
            frames: vec![image::RgbaImage::new(1, 1)],
            deadlines: vec![Duration::ZERO],
            duration: Duration::ZERO,
            width: 1,
            height: 1,
        };
        let mut content = ui::media_content(&ctx, preview, key.0, key.1).unwrap();
        content.bytes = bytes;
        app.media_bytes += bytes;
        app.media_content.insert(key, content);
        app.touch_media(key);
    }

    app.trim_inactive_media();

    assert_eq!(app.media_bytes, bytes * 2);
    assert!(app.media_content.contains_key(&(1, 1)));
    assert!(app.media_content.contains_key(&(3, 1)));
    assert!(!app.visible_media.contains(&(2, 1)));
    assert_eq!(app.media_lru, [(1, 1), (3, 1)]);
}

/// Old rows stay visible during a refresh. Only a completed snapshot can
/// remove a peer missing from all pages.
fn merge_main_page(
    main: &mut Vec<Chat>,
    archive: &mut Vec<Chat>,
    stale: &mut HashSet<i64>,
    page: Vec<Chat>,
    append: bool,
    has_more: bool,
) {
    let mut positions: HashMap<_, _> = main.iter().enumerate().map(|(i, c)| (c.id, i)).collect();
    if !append {
        *stale = positions.keys().copied().collect();
    }
    let ids: HashSet<_> = page.iter().map(|c| c.id).collect();
    archive.retain(|c| !ids.contains(&c.id));
    for chat in page {
        stale.remove(&chat.id);
        let index = *positions.entry(chat.id).or_insert(main.len());
        if index == main.len() {
            main.push(chat);
        } else {
            main[index] = chat;
        }
    }
    if !has_more {
        main.retain(|c| !stale.contains(&c.id));
        stale.clear();
    }
}

#[test]
fn peer_list_presence_expires_and_never_crosses_sessions_or_cache() {
    use crate::model::Presence;
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    app.account.id = 100;
    app.auth_generation = 9;
    app.archived_chats.push(test_dialog(77));
    app.peer_info.chat=Some(77);
    app.peer_info.result=Some(Ok(Default::default()));
    let now = chrono::Utc::now().timestamp() as i32;
    let event = |account, generation, presence| Event::PeerPresence {
        account, generation, peer: 77, presence,
    };
    app.handle_event(event(100, 9, Presence::Online { expires: now + 100 }));
    assert!(app.archived_chats[0].is_online());
    app.handle_event(event(101, 9, Presence::Recently));
    app.handle_event(event(100, 8, Presence::Unknown));
    assert!(app.archived_chats[0].is_online());
    assert_eq!(app.peer_info.result.as_ref().unwrap().as_ref().unwrap().presence,
        Some(Presence::Online{expires:now+100}));
    let mut encoded = serde_json::to_value(&app.archived_chats[0]).unwrap();
    assert!(encoded.get("presence").is_none() && encoded.get("online").is_none());
    encoded["online"] = serde_json::Value::Bool(true);
    assert!(!serde_json::from_value::<Chat>(encoded).unwrap().is_online());
    app.handle_event(event(100, 9, Presence::Online { expires: now - 5 }));
    assert!(!app.archived_chats[0].is_online());
    assert_eq!(ui::chats::chat_status(&app.archived_chats[0]), ("был(а) только что".into(), false));
    app.handle_event(event(100, 9, Presence::LastWeek));
    assert_eq!(app.peer_info.result.as_ref().unwrap().as_ref().unwrap().presence,Some(Presence::LastWeek));
    assert_eq!(ui::chats::chat_status(&app.archived_chats[0]), ("был(а) на этой неделе".into(), false));
}

#[cfg(test)]
pub(crate) fn test_dialog(id: i64) -> Chat {
    Chat {
        id,
        title: id.to_string(),
        username: None,
        kind: crate::model::ChatKind::Private,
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

#[cfg(test)]
#[test]
fn direct_preview_rechecks_rights_and_never_marks_the_parent_inbox_read() {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let mut chat = test_dialog(-42);
    chat.direct_messages = true;
    chat.top_message = 14;
    chat.unread = 5;
    app.chats.push(chat.clone());
    let grant = |allow| Event::AvatarResolved {
        chat_id: -42,
        channel: Some(crate::telegram::LinkedChannel {
            id: -41,
            title: "Канал".into(),
            manage_direct: Some(allow),
        }),
        result: crate::telegram::AvatarResult::Absent,
    };
    app.handle_event(grant(true));
    let page = |token| Event::DirectTopics {
        chat: -42,
        token,
        result: Ok((vec![crate::telegram::saved::Source {
            avatar_peer: None,
            id: 51,
            deleted: false,
            title: "Имя Фамилия".into(),
            short_title: Some("Имя".into()),
            peer: grammers_tl_types::enums::InputPeer::PeerSelf,
            date: 50,
            top_message: 14,
            pinned: false,
            unread: true,
            preview: "Привет".into(),
        }], None, 1)),
    };
    app.direct_previews.start(-42, (14, 5), 17, Instant::now());
    app.handle_event(page(17));
    assert!(app.direct_topics.chat.is_none());
    assert_eq!(ui::direct_topics::preview(&app, &chat).unwrap().len(), 1);
    app.ayu.streamer_mode = true;
    app.open_direct_preview(-42, 51);
    assert!(ui::direct_topics::preview(&app, &chat).is_none());
    assert_eq!(app.selected_chat, None);
    app.ayu.streamer_mode = false;
    app.handle_event(grant(false));
    app.handle_event(page(17));
    app.open_direct_preview(-42, 51);
    assert_eq!(app.selected_chat, None);
    app.handle_event(grant(true));
    assert!(ui::direct_topics::preview(&app, &chat).is_none());
    app.direct_previews.start(-42, (14, 5), 18, Instant::now());
    app.handle_event(page(18));
    app.open_direct_preview(-42, 53);
    assert_eq!(app.selected_chat, None);
    app.open_direct_preview(-42, 51);
    assert_eq!(app.selected_chat, Some(-42));
    assert_eq!(app.direct_topics.selected, Some(51));
    assert_eq!(app.chats[0].unread, 5);

    let mut parent = crate::telegram::filters::test_filter_dialog(-41);
    parent.class = crate::telegram::filters::PeerClass::Broadcast;
    parent.channel_menu = Some(crate::telegram::channel_tools::MenuRights::default());
    app.merge_dialog_fields(&mut [], vec![parent]);
    assert!(app.direct_topics.chat.is_none());
    assert_eq!(app.direct_channel_admin(-42), Some(false));
    app.handle_event(grant(true));
    assert_eq!(app.direct_channel_admin(-42), Some(false));
    app.handle_event(page(18));
    assert!(ui::direct_topics::preview(&app, &chat).is_none());
    assert_eq!(app.chats[0].unread, 5);
}

#[cfg(test)]
#[test]
fn dialog_refresh_preserves_partial_rows_and_deduplicates_overlapping_pages() {
    let mut main = vec![test_dialog(1), test_dialog(2), test_dialog(3)];
    let mut archive = vec![test_dialog(4), test_dialog(7)];
    let mut stale = HashSet::new();
    merge_main_page(
        &mut main,
        &mut archive,
        &mut stale,
        vec![test_dialog(2), test_dialog(4)],
        false,
        true,
    );
    assert_eq!(main.iter().map(|c| c.id).collect::<Vec<_>>(), [1, 2, 3, 4]);
    assert_eq!(archive.iter().map(|c| c.id).collect::<Vec<_>>(), [7]);
    merge_main_page(
        &mut main,
        &mut archive,
        &mut stale,
        vec![test_dialog(4), test_dialog(3), test_dialog(5)],
        true,
        false,
    );
    assert_eq!(main.iter().map(|c| c.id).collect::<Vec<_>>(), [2, 3, 4, 5]);
    assert!(stale.is_empty());
}

#[cfg(test)]
#[test]
fn ordinary_supergroup_member_cannot_delete_or_pin_another_users_message() {
    let app = RAyugramApp::isolated(&egui::Context::default());
    let mut chat = test_dialog(-1000000000042);
    chat.kind = crate::model::ChatKind::Group;
    let mut message = history_test_message(9);
    message.outgoing = false;
    assert!(!app.can_delete_message(&chat, &message));
    assert!(!app.can_pin_message(&chat, &message));
    message.outgoing = true;
    assert!(app.can_delete_message(&chat, &message));
    message.id = 1;
    assert!(!app.can_delete_message(&chat, &message));
}

#[cfg(test)]
#[test]
fn link_to_open_forum_closes_profile_and_keeps_the_topic() {
    use crate::telegram::directory::{Destination, PeerTarget};

    let mut app = RAyugramApp::isolated(&egui::Context::default());
    let id = -1000000000042;
    let mut chat = test_dialog(id);
    chat.community = true;
    app.chats.push(chat);
    app.selected_chat = Some(id);
    app.forum.chat = Some(id);
    app.forum.selected = Some(12);
    app.peer_info.chat = Some(id);

    app.open_peer_link(PeerTarget::Id(id), Destination::Chat);

    assert_eq!(app.peer_info.chat, None);
    assert_eq!(app.selected_chat, Some(id));
    assert_eq!(app.forum.topic_id(id), Some(12));
}

#[cfg(test)]
pub(crate) fn history_test_message(id: i32) -> Message {
        Message {
            topic_peer_id: None,
            forum_topic_id: None,
            no_forwards: false,
            id,
            sender: None,
            text: id.to_string(),
            formatted: crate::text::entities::TextWithEntities::plain(id.to_string()),
            timestamp: i64::from(id),
            edit_date: None,
            outgoing: false,
            is_service: false,
            service_reactions_allowed: false,
            is_dice:false,
            edit_forbidden:false,
            call: None,
            pinned: false,
            sender_id: None,
            sender_name_color: None,
            sender_background_emoji: None,
            sender_status: None,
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

#[cfg(test)]
#[test]
fn reaction_poll_recovers_a_missing_reaction_and_cannot_overwrite_a_newer_push() {
    use crate::reactions::model::{POLL_INTERVAL, ReactionCount, ReactionId, ReactionsUpdate};

    let chat = -1000000000042;
    let mut app = RAyugramApp::isolated(&egui::Context::default());
    let mut message = history_test_message(6);
    let initial = Instant::now();
    assert!(message.reactions.begin_poll(initial));
    app.insert_message(chat, message);

    let reaction = ReactionsUpdate {
        counts: vec![ReactionCount {
            id: ReactionId::Emoji("❤️".into()),
            count: 1,
            my: false,
            chosen_order: None,
        }],
        ..Default::default()
    };
    app.handle_event(Event::ReactionsPolled {
        chat_id: chat,
        started: initial,
        updates: vec![(6, reaction.clone())],
    });
    assert_eq!(app.message(chat, 6).unwrap().reactions.counts(), reaction.counts);

    let started = Instant::now() + POLL_INTERVAL;
    assert!(app.histories.get_mut(&chat).unwrap().messages[0].reactions.begin_poll(started));
    app.handle_event(Event::ReactionUpdated {
        chat_id: chat,
        message_id: 6,
        update: ReactionsUpdate::default(),
    });
    app.handle_event(Event::ReactionsPolled {
        chat_id: chat,
        started,
        updates: vec![(6, reaction)],
    });
    assert!(app.message(chat, 6).unwrap().reactions.counts().is_empty());
}

#[cfg(test)]
#[test]
fn search_context_replaces_disjoint_history_and_ignores_superseded_results() {
    let message = history_test_message;
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    app.selected_chat = Some(1);
    app.histories
        .entry(1)
        .or_default()
        .insert_initial(vec![message(100)], true);
    app.open_search_message(1, 4);
    let (_, _, obsolete) = app.pending_search_context.unwrap();
    app.open_search_message(1, 9);
    let (_, _, active) = app.pending_search_context.unwrap();
    app.handle_event(Event::SearchMessageContext {
        chat_id: 1,
        message_id: 4,
        request_id: obsolete,
        result: Ok((vec![message(4)], true, true)),
    });
    assert!(app.message(1, 4).is_none());
    assert!(app.message(1, 100).is_some());
    assert_eq!(app.pending_search_context, Some((1, 9, active)));
    app.handle_event(Event::SearchMessageContext {
        chat_id: 1,
        message_id: 9,
        request_id: active,
        result: Ok((vec![message(8), message(9), message(10)], true, true)),
    });
    let history = &app.histories[&1];
    assert!(history.has_older && history.has_newer);
    assert_eq!(
        history
            .messages
            .iter()
            .map(|msg| msg.id)
            .collect::<Vec<_>>(),
        [8, 9, 10]
    );
    assert_eq!(app.pending_search_context, None);
    assert_eq!(
        ctx.data(|data| data.get_temp::<i32>(egui::Id::unique(("history-target-message", 1_i64)))),
        Some(9)
    );
}

#[cfg(test)]
#[test]
fn latest_history_fills_a_gap_even_if_live_updates_have_resumed() {
    let mut app = RAyugramApp::isolated(&egui::Context::default());
    let chat = 1;
    app.selected_chat = Some(chat);
    let history = app.histories.entry(chat).or_default();
    history.insert_initial(vec![history_test_message(10)], false);
    history.push(history_test_message(99));
    app.history_requests.insert((chat, HistoryDirection::Initial), 21);
    app.history_refreshes.insert(chat, HistoryRefresh { newest_before_request: 99, quiet: true });
    app.loading_messages.insert(chat);
    // This message arrived while the check was in flight.
    app.insert_message(chat, history_test_message(101));
    app.handle_event(Event::HistoryUnchanged { chat_id: chat, request_id: 20 });
    assert!(app.loading_messages.contains(&chat));
    app.handle_event(Event::MessagesLoaded {
        chat_id: chat,
        messages: (97..=100).map(history_test_message).collect(),
        direction: HistoryDirection::Initial,
        has_more: true,
        request_id: 21,
    });
    let history = &app.histories[&chat];
    assert_eq!(history.messages.iter().map(|m| m.id).collect::<Vec<_>>(), [97, 98, 99, 100, 101]);
    assert!(history.has_older);
    assert!(!history.has_newer);
    assert!(!app.loading_messages.contains(&chat));
}

#[cfg(test)]
#[test]
fn latest_history_retains_an_overlapping_prefix_and_filters_deleted_messages() {
    let mut history = History::default();
    history.insert_initial((1..=4).map(history_test_message).collect(), false);
    history.mark_deleted(&HashSet::from([4]), false);
    let rows = (3..=5).map(history_test_message).collect();
    history.reconcile_latest(rows, true, 3);
    assert_eq!(history.messages.iter().map(|m| m.id).collect::<Vec<_>>(), [1, 2, 3, 5]);
    assert!(!history.has_older);
}

#[cfg(test)]
#[test]
fn late_live_message_does_not_move_the_history_cursor_backwards() {
    let mut history = History::default();
    history.insert_initial(vec![history_test_message(10)], false);
    history.push(history_test_message(12));
    history.push(history_test_message(11));
    assert_eq!(history.messages.back().map(|m| m.id), Some(12));
    history.has_newer = true;
    history.push(history_test_message(90));
    assert_eq!(history.messages.back().map(|m| m.id), Some(12));
}

#[cfg(test)]
#[test]
fn dismissing_the_active_passkey_restores_qr_and_ignores_stale_replies() {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let (capture, mut commands) = TelegramHandle::capture();
    app.worker = Some(capture);
    app.screen = Screen::Login;
    app.connecting = false;
    app.connection_failed = false;
    app.login.step = LoginStep::Qr;
    app.handle_event(Event::LoginPasskeys(true));
    app.start_passkey(1);
    let generation = app.auth_generation;
    assert!(matches!(commands.try_recv(), Ok(Command::StartPasskey { .. })));
    app.handle_event(Event::PasskeyDismissed {
        generation: generation.wrapping_sub(1),
        error: Some("stale".into()),
    });
    assert!(app.login.pending && app.login.error.is_none());
    assert!(commands.try_recv().is_err());
    app.handle_event(Event::PasskeyDismissed { generation, error: None });
    assert!(!app.login.pending && app.login.error.is_none());
    assert!(matches!(commands.try_recv(), Ok(Command::StartQr { generation: next, .. })
        if next != generation && app.auth_generation == next));
    app.handle_event(Event::QrCode { generation, payload: "expired".into() });
    assert!(app.login.qr_payload.is_none());
}

#[cfg(test)]
#[test]
fn archived_messages_do_not_complete_the_initial_server_load() {
    let mut history = History::default();
    let mut archived = history_test_message(1);
    archived.local_deleted = true;
    history.insert_archived(vec![archived], Vec::new());
    assert!(!history.initialized);
    history.insert_initial(vec![history_test_message(50)], true);
    assert!(history.initialized);
    assert_eq!(history.messages.back().map(|m| m.id), Some(50));
    assert!(history.messages[0].local_deleted);
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Login,
    Main,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginStep {
    Api,
    Phone,
    Code,
    Password,
    Qr,
    Email,
    EmailCode,
    SignUp,
    Recovery,
}

pub struct LoginState {
    pub step: LoginStep,
    pub api_id: String,
    pub api_hash: String,
    pub phone: String,
    pub phone_input: crate::telegram::countries::PhoneInput,
    pub country_search: Option<String>,
    pub code: String,
    pub code_length: usize,
    pub code_type: Option<tl::enums::auth::SentCodeType>,
    pub code_timeout: Option<i32>,
    pub email_input: String,
    pub email_pattern: Option<String>,
    pub signup_first_name: String,
    pub signup_last_name: String,
    pub signup_terms: Option<tl::enums::help::TermsOfService>,
    pub terms_accepted: bool,
    pub password: String,
    pub password_hint: Option<String>,
    pub password_has_recovery: bool,
    pub password_has_secure_values: bool,
    pub recovery_email_pattern: Option<String>,
    pub recovery_code: String,
    pub qr_texture: Option<egui::TextureHandle>,
    pub qr_payload: Option<String>,
    pub passkeys_enabled: bool,
    pub intro_settings: bool,
    pub show_api: bool,
    pub pending: bool,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposeMode {
    Reply,
    Edit,
}

#[derive(Default)]
pub struct History {
    pub messages: VecDeque<Message>,
    pub ids: HashSet<i32>,
    // A network refresh or an edit can replace cached rows in place without
    // changing the page boundaries or Telegram's edit timestamp.
    pub(crate) replacements: u64,
    pub(crate) revisions: revisions::Index,
    pub deleted: HashSet<i32>,
    pub archived: HashSet<i32>,
    pub has_older: bool,
    pub has_newer: bool,
    pub initialized: bool,
}

#[derive(Clone, Copy)]
struct HistoryRefresh {
    newest_before_request: i32,
    quiet: bool,
}

impl History {
    fn newest_server_id(&self) -> i32 {
        self.messages
            .iter()
            .filter(|message| !message.local_deleted)
            .map(|message| message.id)
            .max()
            .unwrap_or(0)
    }

    fn reconcile_latest(
        &mut self,
        mut messages: Vec<Message>,
        has_older: bool,
        newest_before_request: i32,
    ) -> Vec<i32> {
        let first = messages.iter().map(|message| message.id).min().unwrap_or(0);
        let last = messages.iter().map(|message| message.id).max().unwrap_or(0);
        let mut previous: HashMap<_, _> = std::mem::take(&mut self.messages)
            .into_iter()
            .map(|message| (message.id, message))
            .collect();
        // A live update can match the newest item even when the window below
        // it is stale. Only retain older cached rows when the pages meet at
        // the first message in the server's page.
        let overlap = has_older && previous.get(&first).is_some_and(|old| !old.local_deleted);
        let older_cached = overlap && previous.values().any(|message| message.id < first && !message.local_deleted);
        let mut changed_media = Vec::new();
        for message in &mut messages {
            if self.deleted.contains(&message.id) {
                continue;
            }
            if let Some(old) = previous.remove(&message.id) {
                if old.edit_date > message.edit_date {
                    *message = old;
                } else {
                    if old.preview_media_id() != message.preview_media_id() {
                        changed_media.push(message.id);
                    }
                }
            }
        }
        let previous_ids = std::mem::take(&mut self.ids);
        self.messages = previous.into_values().filter(|message| {
            message.local_deleted
                || (overlap && message.id < first)
                || message.id > newest_before_request.max(last)
        }).collect();
        self.ids = self.messages.iter().map(|message| message.id).collect();
        let has_older = if older_cached { self.has_older } else { has_older };
        let mut removed = self.insert_initial(messages, has_older);
        removed.extend(previous_ids.difference(&self.ids).copied());
        removed.extend(changed_media);
        removed
    }

    pub(crate) fn insert_initial(&mut self, messages: Vec<Message>, has_older: bool) -> Vec<i32> {
        self.replacements = self.replacements.wrapping_add(1);
        let mut merged = std::mem::take(&mut self.messages);
        let mut ids = self.ids.clone();
        for message in messages {
            if !self.deleted.contains(&message.id) && ids.insert(message.id) {
                merged.push_back(message);
            }
        }
        merged
            .make_contiguous()
            .sort_by_key(|message| (message.timestamp, message.id));
        self.messages = merged;
        self.ids = ids;
        self.has_older = has_older;
        self.has_newer = false;
        self.initialized = true;
        self.trim(HistoryDirection::Initial)
    }

    pub(crate) fn prepend(&mut self, messages: Vec<Message>, has_older: bool) -> Vec<i32> {
        for message in messages.into_iter().rev() {
            if !self.deleted.contains(&message.id) && self.ids.insert(message.id) {
                self.messages.push_front(message);
            }
        }
        self.has_older = has_older;
        self.trim(HistoryDirection::Older)
    }

    pub(crate) fn append(&mut self, messages: Vec<Message>, has_newer: bool) -> Vec<i32> {
        for message in messages {
            if !self.deleted.contains(&message.id) && self.ids.insert(message.id) {
                self.messages.push_back(message);
            }
        }
        self.has_newer = has_newer;
        self.trim(HistoryDirection::Newer)
    }

    pub(crate) fn push(&mut self, mut message: Message) -> Vec<i32> {
        let mut removed = Vec::new();
        message.local_deleted |= self.archived.contains(&message.id);
        if self.has_newer && self.initialized && message.id > self.newest_server_id() {
            return removed;
        }
        self.deleted.remove(&message.id);
        if self.ids.insert(message.id) {
            let key = (message.timestamp, message.id);
            let index = self.messages.partition_point(|item| (item.timestamp, item.id) < key);
            self.messages.insert(index, message);
            removed = self.trim(HistoryDirection::Initial);
        } else if let Some(existing) = self.messages.iter_mut().find(|item| item.id == message.id)
            && !existing.local_deleted
        {
            *existing = message;
            self.replacements = self.replacements.wrapping_add(1);
        }
        removed
    }

    fn mark_deleted(&mut self, ids: &HashSet<i32>, preserve: bool) {
        self.replacements = self.replacements.wrapping_add(1);
        self.deleted.extend(ids.iter().copied());
        if preserve {
            self.archived.extend(ids.iter().copied());
            for message in &mut self.messages {
                if ids.contains(&message.id) {
                    message.local_deleted = true;
                }
            }
        } else {
            self.messages.retain(|message| !ids.contains(&message.id));
            self.ids.retain(|id| !ids.contains(id));
            self.archived.retain(|id| !ids.contains(id));
        }
    }

    fn insert_archived(
        &mut self,
        messages: Vec<Message>,
        revisions: Vec<i32>,
    ) {
        if !messages.is_empty() {
            self.replacements = self.replacements.wrapping_add(1);
        }
        for message in messages {
            let id = message.id;
            self.archived.insert(id);
            self.deleted.insert(id);
            if let Some(existing) = self.messages.iter_mut().find(|item| item.id == id) {
                existing.local_deleted = true;
                if let Some(media) = &mut existing.media {
                    media.archived |= message.media.as_ref().is_some_and(|media| media.archived);
                }
            } else if self.ids.insert(id) {
                self.messages.push_back(message);
            }
        }
        // Loading the local index can finish before the network page.
        // Its identity is (chat, message), independent of any visible copy.
        self.revisions.merge(revisions);
        self.messages
            .make_contiguous()
            .sort_by_key(|message| (message.timestamp, message.id));
    }

    fn trim(&mut self, direction: HistoryDirection) -> Vec<i32> {
        let mut removed = Vec::new();
        while self.messages.len() > MAX_CACHED_MESSAGES {
            let message = if direction == HistoryDirection::Older {
                self.has_newer = true;
                self.messages.pop_back()
            } else {
                self.has_older = true;
                self.messages.pop_front()
            };
            if let Some(message) = message {
                self.ids.remove(&message.id);
                removed.push(message.id);
            }
        }
        removed
    }
}

pub(crate) mod accounts;
pub(crate) mod connection;
mod recent_peers;
mod reply_retry;
mod reply_returns;
mod revisions;
mod chat_windows;
mod dialog_pages;
mod dialog_albums;
mod forum_badges;

pub struct RAyugramApp {
    pub(crate) accounts: accounts::Selector,
    pub(crate) passcode: crate::security::Lock,
    #[cfg(windows)]
    pub(crate) shell_links:crate::desktop::links::Links,
    pub(crate) suggestion: ui::ayu_settings::Suggestion,
    pub store_settings: ui::settings_store::State,
    pub power: ui::power::State,
    pub media_settings: ui::settings_media::State,
    pub(crate) dialog_albums: dialog_albums::State,
    pub(crate) forum_previews: HashMap<i64, crate::telegram::forum_preview::Preview>,
    pub(crate) forum: ui::forum::State,
    forum_drafts: HashMap<(i64, i32), String>,
    pub(crate) channel_tools: ui::channel_tools::State,
    pub(crate) channel_settings: ui::channel_settings::State,
    pending_open_peer: Option<(u64, crate::telegram::directory::Destination)>,
    pub screen: Screen,
    pub login: LoginState,
    pub account: Account,
    pub profile: Option<crate::telegram::profile::UserProfile>,
    pub profile_loading: bool,
    pub privacy: crate::ui::settings_privacy::State,
    pub(crate) privacy_overview: crate::ui::settings_privacy::Overview,
    pub archive_preferences: ui::archive_preferences::State,
    pub(crate) archive_panel: ui::archive_preferences::Panel,
    pub name_color: ui::name_color::Selector,
    name_color_request: Option<u64>,
    pub saved: crate::ui::saved::State,
    pub history_menu: ui::history_menu::State,
    pub(crate) export_panel: Option<Box<ui::history_menu::export::Panel>>,
    pub direct_topics: ui::direct_topics::State,
    pub(crate) direct_previews: ui::direct_topics::Previews,
    direct_topic_drafts: HashMap<(i64, Option<i64>), String>,
    direct_formatting: HashMap<(i64, Option<i64>), crate::text::composer::DraftEmoji>,
    pub favorite_reaction: Option<crate::reactions::model::ReactionId>,
    pub notifications: [crate::ui::settings_notifications::Row; 3],
    pub(crate) notification_settings: crate::ui::settings_notifications::State,
    pub(crate) alerts: crate::ui::notifications::Hub,
    pub devices: crate::ui::settings_devices::State,
    pub profile_editor: crate::ui::settings_profile::Editor,
    pub chats: Vec<Chat>,
    pub archived_chats: Vec<Chat>,
    pub filters: Vec<ChatFilter>,
    pub filter_dialogs: HashMap<i64, FilterDialog>,
    pub(crate) folder_peers: HashMap<i64, Chat>,
    pub(crate) dialog_quick_pending: HashMap<i64, crate::telegram::dialog_quick::Request>,
    pending_notify: HashMap<i64, ChannelNotifyChange>,
    default_channel_silent: bool,
    default_channel_mute_until: i32,
    default_group_mute_until: i32,
    default_user_mute_until: i32,
    folder_unread_cache: HashMap<i32, FolderUnread>,
    pub(crate) archive_unread: FolderUnread,
    dialog_page_retry_after: Option<Instant>,
    next_folder_mute_expiry: Option<i64>,
    pending_dialog_refresh: Option<(Instant, HashSet<i64>)>,
    stale_main_dialogs: HashSet<i64>,
    pub active_filter_id: i32,
    pub filter_revision: u64,
    pub folder_editor: crate::ui::settings_folders::Editor,
    pub filter_tags_enabled: bool,
    pub(crate) folder_options: ui::settings_folders::Options,
    pub(crate) folder_actions: ui::settings_folders::manage::State,
    pub top_peers: Vec<crate::telegram::search::TopPeerEntry>,
    pub(crate) recent_peers: recent_peers::RecentPeers,
    pub stories: Vec<crate::media::stories::StoriesEntry>,
    pub story_view: crate::ui::stories::Viewer,
    pub(crate) media_viewer: Option<ui::media_view::Viewer>,
    pub(crate) profile_gallery: Option<ui::media_view::profile::Gallery>,
    #[cfg(windows)]
    pub(crate) autoplay: ui::auto_download::Playback,
    pub wallpapers: crate::ui::wallpapers::Picker,
    pub(crate) themes: ui::desktop_themes::State,
    story_counts: HashMap<i64, crate::media::stories::StoryCounts>,
    hidden_story_counts: (usize, usize),
    next_story_expiry: Option<i64>,
    story_candidates: HashSet<i64>,
    story_requests: RefCell<HashMap<i64, Instant>>,
    story_feeds_loaded: bool,
    pub show_archive: bool,
    pub visible_chats: Vec<i64>,
    pub search: String,
    pub global_search: crate::telegram::search::SearchState,
    pub call_log: crate::telegram::call_log::State,
    pub call_dialog: ui::call_log::Dialogs,
    pub calls: ui::calls::State,
    pending_search_context: Option<(i64, i32, u64)>,
    reply_returns: reply_returns::Stack,
    pub chat_search: String,
    pub chat_search_active: bool,
    pub selected_chat: Option<i64>,
    chat_windows: chat_windows::Windows,
    pub histories: HashMap<i64, History>,
    pub translation: crate::ui::translation::State,
    pub language: ui::language::State,
    pub directory: crate::ui::directory::State,
    pub peer_info: crate::ui::peer_info::State,
    pub(crate) profile_side: crate::ui::peer_info::Side,
    pub avatars: HashMap<i64, egui::TextureHandle>,
    pub saved_authors: HashMap<i64, crate::model::MessageAuthor>,
    pub(crate) next_reaction_poll: Option<Instant>,
    pub avatar_requests: RefCell<HashSet<i64>>,
    avatar_retry_after: RefCell<HashMap<i64, Instant>>,
    direct_channels: HashMap<i64, crate::telegram::LinkedChannel>,
    pub fallback_avatars: HashMap<i64, egui::TextureHandle>,
    pub fallback_avatar_order: VecDeque<i64>,
    pub media_content: HashMap<(i64, i32), ui::MediaContent>,
    pub media_lru: VecDeque<(i64, i32)>,
    pub media_bytes: usize,
    pub visible_media: HashSet<(i64, i32)>,
    pub avatar_order: VecDeque<i64>,
    dialog_avatar_viewport: HashSet<i64>,
    pub loading_media: HashSet<(i64, i32)>,
    pub failed_media: HashSet<(i64, i32)>,
    pub drafts: HashMap<i64, String>,
    pub(crate) composer_emoji: HashMap<(i64, Option<i32>), crate::text::composer::DraftEmoji>,
    pub compose_message: Option<(i64, Message, ComposeMode)>,
    pub(crate) reply_data: Option<crate::telegram::reply::Details>,
    pub(crate) quote_options:Option<ui::chats::quote::State>,
    pub(crate) quote_limit:usize,
    pub(crate) articles:ui::article::State,
    pub(crate) article_limits:crate::telegram::article::Limits,
    pub(crate) before_edit: Option<crate::text::composer::DraftEmoji>,
    pub(crate) field_editor: ui::chats::field::State,
    pub(crate) dictionary_update: Option<ui::chats::field::spelling::DictionaryUpdate>,
    pub(crate) forwarding: ui::forwarding::State,
    pub(crate) attachments: ui::send_files::State,
    pub(crate) delete_candidate: Option<ui::chats::deletion::Dialog>,
    pub(crate) revoke_limits: crate::telegram::message_actions::deletion::Limits,
    pub pending_message_actions: HashSet<(i64, i32)>,
    pub(crate) downloads: Option<crate::storage::downloads::Manager>,
    pub reply_previews: HashMap<(i64, i32), Option<crate::model::ReplyPreview>>,
    pub loading_replies: HashSet<(i64, i32)>,
    reply_retries: reply_retry::Queue,
    pub loading_chats: bool,
    pub has_more_chats: bool,
    pub loading_messages: HashSet<i64>,
    pub loading_older: HashSet<i64>,
    pub loading_newer: HashSet<i64>,
    pub sending: HashSet<i64>,
    pub voice: ui::voice::State,
    pub(crate) notes: ui::voice::notes::Notes,
    pub(crate) pending_media_send: Option<ui::send_confirmation::Pending>,
    pub network: connection::Network,
    pub connection_ui: Option<ui::settings_connection::Panel>,
    #[cfg(windows)] pub tonsite:ui::tonsite::Window,
    pub(crate) storage_ui: ui::settings_storage::State,
    pub peer_qr:Option<ui::peer_qr::Code>,
    pub qr_palettes:Vec<[[u8;3];4]>,
    pub profile_bitmap:Option<(i64,std::sync::Arc<image::RgbaImage>)>,
    pub connecting: bool,
    pub connection_failed: bool,
    pub global_error: Option<String>,
    pub status_notice: Option<(String, Instant)>,
    pub show_logout: bool,
    pub show_menu: bool,
    pub menu_animation: ui::animation::PanelAnimation,
    pub show_settings: bool,
    pub settings_animation: ui::animation::PanelAnimation,
    pub(crate) settings_scroll_path: Vec<egui::Id>,
    pub settings_page: ui::SettingsPage,
    pub settings_account_from_menu: bool,
    pub settings_search: String,
    pub settings_search_active: bool,
    pub settings_search_return: Vec<(ui::SettingsPage, String)>,
    pub show_read_all: bool,
    pub ayu: AyuSettings,
    pub extras: ui::extras::State,
    pub(crate) draft_pages: ui::chats::draft_page::State,
    pub(crate) scheduled_cache: ui::chats::scheduled::Cache,
    pub(crate) scheduled: ui::chats::scheduled::State,
    pub(crate) pending_schedule: Option<ui::chats::planned::Pending>,
    pub ayu_filters: crate::ayu::filters::Engine,
    pub ayu_filter_ui: crate::ui::settings_ayu_filters::State,
    pub ayu_save_after: Option<Instant>,
    pub settings_save_after: Option<Instant>,
    pub interface_scale: u16,
    pub appearance: ui::appearance::AppearanceState,
    pub filter_dirty: bool,
    pub auth_generation: u64,
    reported_activity: Option<crate::telegram::presence::Input>,
    pub(crate) own_presence: Option<crate::model::Presence>,
    pub request_serial: u64,
    pub history_requests: HashMap<(i64, HistoryDirection), u64>,
    history_refreshes: HashMap<i64, HistoryRefresh>,
    pub signing_out: bool,
    pub assets: ui::Assets,
    pub emoji_panel: ui::emoji_panel::EmojiPanelState,
    pub(crate) emoji_sets: ui::emoji_panel::emoji::sets::State,
    pub reaction_catalog: Vec<crate::reactions::model::ReactionId>,
    pub saved_tags:crate::telegram::reactions::tags::Catalog,
    tag_request:u64,
    pub message_report: Option<ui::message_report::Report>,
    pub worker: Option<TelegramHandle>,
    pub(crate) paths: Option<AppPaths>,
    pub(crate) settings: Settings,
    pub(crate) context: egui::Context,
    event_sender: mpsc::Sender<Event>,
    event_receiver: mpsc::Receiver<Event>,
    local_history: Option<crate::ayu::database::LocalHistory>,
    local_event_receiver: std::sync::mpsc::Receiver<crate::ayu::database::LocalHistoryEvent>,
}

impl RAyugramApp {
    #[cfg(test)]
    pub(crate) fn isolated(ctx: &egui::Context) -> Self {
        Self::with_paths(ctx, None, None, crate::security::Lock::load(None).unwrap())
    }

    fn with_paths(
        ctx: &egui::Context,
        paths: Option<AppPaths>,
        mut startup_error: Option<String>,
        passcode: crate::security::Lock,
    ) -> Self {
        ui::install_theme(ctx);
        let (event_sender, event_receiver) = mpsc::channel(64);
        let mut settings = Settings::default();
        if let Some(paths) = &paths {
            match paths.load_settings() {
                Ok(loaded) => settings = loaded,
                Err(error) => startup_error = Some(error.to_string()),
            }
        }
        let mut ayu = AyuSettings::default();
        if let Some(paths) = &paths {
            match paths.load_ayu_settings() {
                Ok(loaded) => ayu = loaded,
                Err(error) => startup_error = Some(error.to_string()),
            }
        }
        let has_credentials = settings.is_complete();
        ui::font_picker::configure(ctx, &settings.font_family, &ayu.mono_font, None);
        let interface_scale = ui::scale::effective(ctx, settings.interface_scale_percent);
        ctx.set_zoom_factor(f32::from(interface_scale) / 100.0);
        let themes=ui::desktop_themes::State::restore(ctx,paths.as_ref(),&mut settings,&mut startup_error);
        let mut assets = ui::Assets::new(ctx);
        let mut wallpapers = ui::wallpapers::Picker::restore(
            ctx,
            &mut assets.background,
            paths.as_ref(),
            &settings,
            &mut startup_error,
        );
        if let Some(package)=themes.current(&settings) {
            wallpapers.custom_background(ctx,package.wallpaper.clone(),&mut assets.background);
        }
        let login = LoginState {
            step: if has_credentials {
                LoginStep::Qr
            } else {
                LoginStep::Api
            },
            api_id: settings.api_id.map(|id| id.to_string()).unwrap_or_default(),
            api_hash: settings.api_hash.clone(),
            phone: String::new(),
            phone_input: Default::default(),
            country_search: None,
            code: String::new(),
            code_length: 5,
            code_type: None,
            code_timeout: None,
            email_input: String::new(),
            email_pattern: None,
            signup_first_name: String::new(),
            signup_last_name: String::new(),
            signup_terms: None,
            terms_accepted: false,
            password: String::new(),
            password_hint: None,
            password_has_recovery: false,
            password_has_secure_values: false,
            recovery_email_pattern: None,
            recovery_code: String::new(),
            qr_texture: None,
            qr_payload: None,
            passkeys_enabled: false,
            intro_settings: false,
            show_api: false,
            pending: false,
            error: startup_error,
        };
        let (local_event_sender, local_event_receiver) = std::sync::mpsc::sync_channel(256);
        let local_history = paths.as_ref().map(|paths| {
            crate::ayu::database::LocalHistory::start(
                paths.ayu_database.clone(),
                paths.ayu_media.clone(),
                local_event_sender,
                event_sender.clone(),
                ctx.clone(),
            )
        });
        let mut app = Self {
            accounts: Default::default(),
            passcode,
            #[cfg(windows)]
            shell_links:Default::default(),
            suggestion: Default::default(),
            screen: Screen::Login,
            login,
            account: Account::default(),
            profile: None,
            profile_loading: false,
            extras: Default::default(),
            draft_pages:Default::default(),
            scheduled_cache:Default::default(),
            scheduled:Default::default(),
            pending_schedule:None,
            ayu_filters: Default::default(),
            ayu_filter_ui: Default::default(),
            privacy: Default::default(),
            privacy_overview: Default::default(),
            archive_preferences: Default::default(),
            archive_panel: Default::default(),
            name_color: Default::default(),
            name_color_request: None,
            saved: Default::default(),
            history_menu: Default::default(),
            export_panel: None,
            direct_topics: Default::default(),
            direct_previews: Default::default(),
            direct_topic_drafts: HashMap::new(),
            direct_formatting: HashMap::new(),
            favorite_reaction: None,
            notifications: Default::default(),
            notification_settings: Default::default(),
            alerts: Default::default(),
            devices: Default::default(),
            profile_editor: Default::default(),
            chats: Vec::new(),
            archived_chats: Vec::new(),
            filters: vec![ChatFilter::default_filter()],
            filter_dialogs: HashMap::new(),
            folder_peers: HashMap::new(),
            dialog_quick_pending: HashMap::new(),
            pending_notify: HashMap::new(),
            power: Default::default(),
            media_settings: Default::default(),
            store_settings: Default::default(),
            dialog_albums: Default::default(),
            forum_previews: HashMap::new(),
            forum: Default::default(),
            forum_drafts: HashMap::new(),
            channel_tools: Default::default(),
            channel_settings: Default::default(),
            pending_open_peer: None,
            default_channel_silent: false,
            default_channel_mute_until: 0,
            default_group_mute_until: 0,
            default_user_mute_until: 0,
            folder_unread_cache: HashMap::new(),
            archive_unread: FolderUnread::default(),
            dialog_page_retry_after: None,
            next_folder_mute_expiry: None,
            pending_dialog_refresh: None,
            stale_main_dialogs: HashSet::new(),
            active_filter_id: ALL_CHATS_FILTER_ID,
            filter_revision: 0,
            folder_editor: Default::default(),
            filter_tags_enabled: false,
            folder_options: Default::default(),
            folder_actions: Default::default(),
            top_peers: Vec::new(),
            recent_peers: Default::default(),
            stories: Vec::new(),
            story_view: Default::default(),
            media_viewer: None,
            profile_gallery: None,
            #[cfg(windows)]
            autoplay: Default::default(),
            wallpapers,
            themes,
            story_counts: HashMap::new(),
            hidden_story_counts: (0, 0),
            next_story_expiry: None,
            story_candidates: Default::default(),
            story_requests: Default::default(),
            story_feeds_loaded: false,
            show_archive: false,
            visible_chats: Vec::new(),
            search: String::new(),
            global_search: Default::default(),
            call_log: Default::default(),
            call_dialog: Default::default(),
            calls: Default::default(),
            pending_search_context: None,
            reply_returns: Default::default(),
            chat_search: String::new(),
            chat_search_active: false,
            selected_chat: None,
            chat_windows: Default::default(),
            histories: HashMap::new(),
            translation: Default::default(),
            language: Default::default(),
            directory: Default::default(),
            peer_info: Default::default(),
            profile_side: Default::default(),
            avatars: HashMap::new(),
            saved_authors: HashMap::new(),
            next_reaction_poll: None,
            avatar_requests: RefCell::new(HashSet::new()),
            avatar_retry_after: RefCell::new(HashMap::new()),
            direct_channels: HashMap::new(),
            fallback_avatars: HashMap::new(),
            fallback_avatar_order: VecDeque::new(),
            media_content: HashMap::new(),
            media_lru: VecDeque::new(),
            media_bytes: 0,
            visible_media: HashSet::new(),
            avatar_order: VecDeque::new(),
            dialog_avatar_viewport: HashSet::new(),
            loading_media: HashSet::new(),
            failed_media: HashSet::new(),
            drafts: HashMap::new(),
            composer_emoji: HashMap::new(),
            compose_message: None,
            reply_data:None,
            quote_options:None,
            quote_limit:crate::telegram::reply::DEFAULT_LIMIT,
            articles:Default::default(),
            article_limits:Default::default(),
            before_edit: None,
            field_editor: Default::default(),
            dictionary_update: None,
            forwarding: Default::default(),
            attachments: Default::default(),
            delete_candidate: None,
            revoke_limits:Default::default(),
            pending_message_actions: HashSet::new(),
            downloads: None,
            reply_previews: HashMap::new(),
            loading_replies: HashSet::new(),
            reply_retries: Default::default(),
            loading_chats: has_credentials,
            has_more_chats: true,
            loading_messages: HashSet::new(),
            loading_older: HashSet::new(),
            loading_newer: HashSet::new(),
            sending: HashSet::new(),
            voice: Default::default(),
            notes: Default::default(),
            pending_media_send: None,
            network: Default::default(),
            connection_ui: None,
            #[cfg(windows)] tonsite:Default::default(),
            storage_ui: Default::default(),
            peer_qr:None,
            qr_palettes:Vec::new(),
            profile_bitmap:None,
            connecting: has_credentials,
            connection_failed: false,
            global_error: None,
            status_notice: None,
            show_logout: false,
            show_menu: false,
            menu_animation: ui::animation::PanelAnimation::default(),
            show_settings: false,
            settings_animation: ui::animation::PanelAnimation::default(),
            settings_scroll_path: Vec::new(),
            settings_page: ui::SettingsPage::Main,
            settings_account_from_menu: false,
            settings_search: String::new(),
            settings_search_active: false,
            settings_search_return: Vec::new(),
            show_read_all: false,
            ayu,
            ayu_save_after: None,
            settings_save_after: None,
            interface_scale,
            appearance: ui::appearance::AppearanceState {
                large_emoji: settings.large_emoji,
            emoji_input: settings.emoji_input,
                loop_animated_stickers: settings.loop_animated_stickers,
                send_with_ctrl_enter: settings.send_with_ctrl_enter,
                quick_action: settings.quick_action,
                corner_reply: settings.corner_reply,
                corner_reaction:settings.corner_reaction,
                next_channel:settings.next_channel,
                adaptive_for_wide: settings.adaptive_for_wide,
                dialog_swipe: settings.dialog_swipe,
                text_scale_percent: settings.text_scale_percent,
                wallpaper_opacity_percent: settings.wallpaper_opacity_percent,
                wallpaper_enabled: settings.wallpaper_enabled,
                wallpaper_tiled: settings.wallpaper_tiled,
            },
            filter_dirty: true,
            auth_generation: 0,
            reported_activity: None,
            own_presence: None,
            request_serial: 0,
            history_requests: HashMap::new(),
            history_refreshes: HashMap::new(),
            signing_out: false,
            assets,
            emoji_panel: ui::emoji_panel::EmojiPanelState::default(),
            emoji_sets: ui::emoji_panel::emoji::sets::State::new(
                paths.as_ref().map(|p|p.settings.with_file_name("emoji")),settings.emoji_set),
            reaction_catalog: Vec::new(),
            saved_tags:Default::default(),
            tag_request:0,
            message_report: None,
            worker: None,
            paths,
            settings,
            context: ctx.clone(),
            event_sender,
            event_receiver,
            local_history,
            local_event_receiver,
        };
        if let Some(paths) = &app.paths {
            ui::language::restore(paths, &mut app.settings.language);
        }
        if has_credentials {
            app.start_worker();
        }
        app
    }

    fn start_worker(&mut self) {
        if !self.settings.is_complete() || self.worker.is_some() {
            return;
        }
        let Some(paths) = &self.paths else {
            self.login.error = Some("Системная папка приложения недоступна".into());
            self.connecting = false;
            return;
        };
        self.worker = Some(TelegramHandle::start(
            self.settings.clone(),
            paths.session.clone(),
            self.passcode.clone(),
            self.event_sender.clone(),
            self.context.clone(),
        ));
    }

    pub(crate) fn session_path(&self) -> Option<&std::path::Path> {
        self.paths.as_ref().filter(|_| self.account.id > 0).map(|paths| paths.session.as_path())
    }

    pub(crate) fn hidden_path(&self) -> Option<std::path::PathBuf> {
        self.paths.as_ref().filter(|_| self.account.id > 0)
            .map(|p| p.session.with_file_name(format!("hidden-{}.json", self.account.id)))
    }

    pub fn send(&self, command: Command) {
        if let Some(worker) = &self.worker {
            if let Command::ChannelTools { chat, token, .. } = &command {
                self.channel_tools.sent(*chat, *token);
            }
            worker.send(command);
        }
    }

    pub(crate) fn request_forum_preview(&mut self, chat: i64, top: i32, unread: i32) {
        use crate::telegram::forum_preview::Preview;
        let now = Instant::now();
        if self.worker.is_none()
            || self.forum_previews.get(&chat).is_some_and(|preview| !preview.ready(now, (top, unread)))
        {
            return;
        }
        let token = self.next_request_id();
        if self.forum_previews.len() >= 512
            && !self.forum_previews.contains_key(&chat)
            && let Some(old) = self
                .forum_previews
                .iter()
                .filter(|(_, value)| value.pending.is_none())
                .min_by_key(|(_, value)| value.checked_at)
                .map(|(&id, _)| id)
        {
            self.forum_previews.remove(&old);
        }
        let preview = self
            .forum_previews
            .entry(chat)
            .or_insert_with(|| Preview::new(now));
        preview.snapshot = (top, unread);
        preview.pending = Some(token);
        preview.checked_at = now;
        self.send(Command::LoadForumPreview {
            account: self.account.id,
            generation: self.auth_generation,
            chat,
            token,
        });
    }

    pub(crate) fn open_public_username(&mut self, username: &str) {
        self.open_peer_link(crate::telegram::directory::PeerTarget::Username(
            username.trim_start_matches('@').to_owned(),
        ), crate::telegram::directory::Destination::Chat);
    }

    pub(crate) fn open_telegram_support(&mut self) {
        self.open_peer_link(
            crate::telegram::directory::PeerTarget::Support,
            crate::telegram::directory::Destination::Chat,
        );
    }

    pub(crate) fn open_discovered_peer(&mut self, peer: &Peer) {
        let title = match peer {
            Peer::User(user) => user.full_name(),
            peer => peer.name().unwrap_or_default().to_owned(),
        };
        self.select_discovered_chat(crate::telegram::discovery_chat(peer, title));
    }

    pub(crate) fn select_discovered_chat(&mut self, chat: Chat) {
        let id = chat.id;
        self.remember_discovered_chat(chat);
        self.show_settings = false;
        self.show_menu = false;
        self.select_chat(id);
    }

    pub(crate) fn remember_discovered_chat(&mut self, chat: Chat) {
        let id = chat.id;
        if !self.chats.iter().chain(&self.archived_chats).any(|known| known.id == id) {
            self.upsert_dialog_chat(chat, false);
            self.sort_chats();
        }
    }

    pub(crate) fn open_saved_original(&mut self, peer: i64, message: i32) {
        if self.chats.iter().chain(&self.archived_chats).any(|chat| chat.id == peer) {
            self.pending_open_peer = None;
            self.open_search_message(peer, message);
        } else {
            self.open_peer_link(
                crate::telegram::directory::PeerTarget::Id(peer),
                crate::telegram::directory::Destination::Message(message),
            );
        }
    }

    pub(crate) fn open_peer_link(
        &mut self,
        target: crate::telegram::directory::PeerTarget,
        destination: crate::telegram::directory::Destination,
    ) {
        use crate::telegram::directory::PeerTarget;
        let id = match &target {
            PeerTarget::Id(id) | PeerTarget::User { id, .. } | PeerTarget::Community { id, .. } => Some(*id),
            _ => None,
        };
        if let Some(id) = id
            && let Some(chat) = self.chats.iter().chain(&self.archived_chats)
                .find(|chat| chat.id == id).cloned()
        {
            self.pending_open_peer = None;
            self.follow_peer_link(chat, destination);
            return;
        }
        let token = self.next_request_id();
        self.pending_open_peer = Some((token, destination));
        self.send(Command::OpenPeer {
            account: self.account.id,
            generation: self.auth_generation,
            token,
            target,
        });
    }

    fn follow_peer_link(&mut self, chat: Chat, destination: crate::telegram::directory::Destination) {
        use crate::telegram::directory::Destination;
        #[cfg(windows)]
        if destination==Destination::Restore{
            self.remember_discovered_chat(chat);
            return;
        }
        let channel = grammers_session::types::PeerId::from_bot_api_dialog_id(chat.id)
            .is_some_and(|id| id.kind() == grammers_session::types::PeerKind::Channel);
        let profile = match destination {
            Destination::Profile => true,
            Destination::Mention => !channel && !chat.bot,
            Destination::Author => !channel || chat.community || self.selected_chat == Some(chat.id),
            _ => false,
        };
        if profile {
            crate::ui::peer_info::open_link(self, chat);
        } else {
            // Selecting an already open chat preserves its topic and does not reset overlays.
            self.peer_info = Default::default();
            if let Destination::Message(message) = destination {
                let id = chat.id;
                self.remember_discovered_chat(chat);
                self.open_search_message(id, message);
            } else if let Destination::TopicMessage { topic, message } = destination {
                let id = chat.id;
                let forum = chat.forum || chat.community;
                self.remember_discovered_chat(chat);
                if forum {
                    self.open_forum_message(id, topic, message);
                } else {
                    self.open_search_message(id, message);
                }
            } else {
                self.select_discovered_chat(chat);
            }
        }
    }

    pub fn dialogs_width_ratio(&self) -> f32 {
        self.settings.dialogs_width_ratio()
    }

    fn interact_with_story(&self, peer: i64, id: i32, interaction: StoryInteraction) {
        let ghost = self.ayu.ghost_profile(self.account.id as u64).reduce();
        self.send(Command::InteractStory {
            account: self.account.id,
            generation: self.auth_generation,
            peer,
            id,
            interaction,
            options: crate::telegram::stories::SendOptions {
                silent: ghost.send_without_sound || self.silent_posts(peer),
                scheduled: ghost.use_scheduled_messages,
            },
        });
    }

    pub fn reply_to_story(&self, peer: i64, id: i32, text: String) {
        self.interact_with_story(peer, id, StoryInteraction::Reply(text));
    }

    pub fn like_story(&self, peer: i64, id: i32, liked: bool) {
        self.interact_with_story(peer, id, StoryInteraction::Like(liked));
    }

    pub fn attach_story_reply(&self, peer: i64, id: i32) {
        let (account, generation) = (self.account.id, self.auth_generation);
        let events = self.event_sender.clone();
        let ctx = self.context.clone();
        std::thread::spawn(move || {
            let path = rfd::FileDialog::new().pick_file();
            let _ = events.blocking_send(Event::StoryFilePicked {
                account,
                generation,
                peer,
                id,
                path,
            });
            ctx.request_repaint();
        });
    }

    pub fn file_story_reply(
        &self,
        peer: i64,
        id: i32,
        text: String,
        path: PathBuf,
        as_photo: bool,
    ) {
        use crate::telegram::stories::Attachment;
        let file = if as_photo {
            Attachment::Photo(path)
        } else {
            Attachment::File(path)
        };
        self.interact_with_story(peer, id, StoryInteraction::Media(text, file));
    }

    pub fn voice_story_reply(&self, peer: i64, id: i32, recording: crate::media::voice::Recording) {
        let file = crate::telegram::stories::Attachment::Voice(recording);
        self.interact_with_story(peer, id, StoryInteraction::Media(String::new(), file));
    }

    pub(crate) fn set_folder_layout(&mut self, horizontal: bool, mode: crate::config::FolderTabMode) {
        if (self.settings.horizontal_folders, self.settings.folder_tab_mode) != (horizontal, mode) {
            self.settings.horizontal_folders = horizontal;
            self.settings.folder_tab_mode = mode;
            self.settings_save_after = Some(Instant::now() + Duration::from_millis(500));
            self.context.request_repaint();
        }
    }

    pub fn save_dialogs_width_ratio(&mut self, ratio: f32) {
        if !ratio.is_finite() || ratio <= 0.0 {
            return;
        }
        let ratio = ratio.clamp(0.01, 1.0);
        if (self.settings.dialogs_width_ratio() - ratio).abs() > 0.0001 {
            self.settings.dialogs_width_ratio = ratio;
            self.settings_save_after = Some(Instant::now() + Duration::from_millis(500));
        }
    }

    pub fn open_settings(&mut self, page: ui::SettingsPage) {
        if page == ui::SettingsPage::Language {
            if !self.show_settings {
                self.open_settings(ui::SettingsPage::Main);
            }
            ui::language::open(self);
            return;
        }
        let page = if page == ui::SettingsPage::Power {
            self.power.open(self.settings.power);
            if self.show_settings {
                return;
            }
            ui::SettingsPage::Main
        } else {
            self.power.close();
            page
        };
        if self.settings_page != page {
            self.storage_ui.close();
            self.privacy.leave();
            self.privacy_overview.leave();
            self.devices.close();
        }
        let from_menu = self.show_menu;
        if !self.show_settings || from_menu {
            self.settings_scroll_path.clear();
            self.settings_search_return.clear();
        }
        let standalone = !self.show_settings;
        self.show_settings = true;
        self.show_menu = false;
        self.folder_actions.standalone = page == ui::SettingsPage::Folders && standalone;
        self.settings_page = page;
        self.settings_account_from_menu = page == ui::SettingsPage::Account && from_menu;
        self.settings_search_active = false;
        self.settings_search.clear();
        if page == ui::SettingsPage::Main && !self.ayu.streamer_mode {
            self.check_phone_suggestion(false);
            ui::desktop_themes::prefetch_list(self);
        }
        if matches!(page, ui::SettingsPage::Blocked | ui::SettingsPage::HistoryTtl) {
            ui::settings_privacy::Overview::activate(self, page);
        }
        if matches!(page,ui::SettingsPage::Devices|ui::SettingsPage::Websites|ui::SettingsPage::Privacy) {
            self.devices.refresh(page);
        }
        if page == ui::SettingsPage::Account
            || (page == ui::SettingsPage::Main && self.profile.is_none())
        {
            self.request_profile();
        }
    }

    pub(crate) fn check_phone_suggestion(&mut self, dismiss: bool) {
        if self.account.id <= 0 || self.worker.is_none() || self.suggestion.busy
            || (!dismiss && self.suggestion.expires > chrono::Utc::now().timestamp()) {
            return;
        }
        self.suggestion.busy = true;
        self.suggestion.dismissing = dismiss;
        self.send(Command::PhoneSuggestion { account: self.account.id, generation: self.auth_generation, dismiss });
    }

    pub(crate) fn request_profile(&mut self) {
        if self.profile_loading || self.profile_editor.pending || self.account.id == 0 {
            return;
        }
        self.profile_loading = true;
        self.send(Command::LoadProfile {
            account_id: self.account.id,
            generation: self.auth_generation,
        });
    }

    pub fn set_ghost_mode(&mut self, active: bool) {
        let account_id = self.account.id as u64;
        self.update_ayu_settings(|settings| {
            settings.set_ghost_mode_enabled(account_id, active);
        });
    }

    pub fn set_streamer_mode(&mut self, active: bool) {
        self.update_ayu_settings(|settings| {
            settings.exclude_from_capture=active;
            settings.streamer_mode=active;
        });
        self.context.request_repaint();
        if !active {
            self.request_cached_saved_authors();
        }
    }

    pub fn display_text<'a>(&self, text: &'a str) -> &'a str {
        if self.ayu.streamer_mode { "…" } else { text }
    }

    pub fn read_all_locally(&mut self) {
        for chat in self.chats.iter_mut().chain(&mut self.archived_chats) {
            if let Some(preview) = self.forum_previews.get_mut(&chat.id) {
                preview.read(None, chat.top_message);
            }
            chat.unread = 0;
        }
        for (chat_id, dialog) in &mut self.filter_dialogs {
            let was_unread =
                dialog.has_unread() || dialog.has_mention();
            dialog.unread_count = 0;
            dialog.unread_mark = false;
            dialog.unread_mentions_count = 0;
            dialog.fake_unread_while_opened = self.selected_chat == Some(*chat_id) && was_unread;
        }
        self.filter_dirty = true;
    }

    fn sync_filter_unread(&mut self, chat_id: i64, unread: i32) {
        let Some(dialog) = self.filter_dialogs.get_mut(&chat_id) else {
            return;
        };
        let was_unread =
            dialog.has_unread() || dialog.has_mention();
        dialog.unread_count = unread.max(0);
        dialog.unread_mark = false;
        if unread <= 0 {
            dialog.unread_mentions_count = 0;
        }
        dialog.fake_unread_while_opened = self.selected_chat == Some(chat_id)
            && (was_unread || dialog.fake_unread_while_opened);
        self.filter_dirty = true;
    }

    pub fn set_interface_scale(&mut self, scale: u16) {
        let effective = ui::scale::effective(&self.context, scale);
        if self.settings.interface_scale_percent == scale && self.interface_scale == effective {
            return;
        }
        self.interface_scale = effective;
        self.settings.interface_scale_percent = scale;
        self.settings_save_after = Some(Instant::now() + Duration::from_millis(500));
        self.context.set_zoom_factor(f32::from(effective) / 100.0);
    }

    pub fn apply_wallpaper(&mut self) -> anyhow::Result<()> {
        let install = self
            .wallpapers
            .install_request(self.settings.wallpaper_source);
        self.wallpapers.apply(
            &self.context,
            self.paths.as_ref(),
            &mut self.settings,
            &mut self.assets.background,
        )?;
        if let Some(request) = install {
            self.send(Command::InstallWallpaper(request));
        }
        self.appearance.wallpaper_enabled = self.settings.wallpaper_enabled;
        self.appearance.wallpaper_tiled = self.settings.wallpaper_tiled;
        self.appearance.wallpaper_opacity_percent = self.settings.wallpaper_opacity_percent;
        Ok(())
    }

    pub fn set_embedded_theme(&mut self, theme: ui::theme::Embedded) {
        if self.settings.embedded_theme == theme && !ui::theme::Embedded::custom() {
            return;
        }
        if !ui::desktop_themes::select_builtin(self,theme) { return; }
        use ui::theme::Embedded::{Night, NightGreen};
        self.settings.day_and_night
            [usize::from(matches!(self.settings.embedded_theme, Night | NightGreen))] =
            self.settings.embedded_theme;
        self.settings.day_and_night[usize::from(matches!(theme, Night | NightGreen))] = theme;
        self.settings.embedded_theme = theme;
        self.apply_theme();
    }

    pub fn set_theme_accent(&mut self, accent: Option<u32>) {
        let slot = self.settings.embedded_theme as usize;
        if self.settings.theme_accents[slot] == accent && !ui::theme::Embedded::custom() {
            return;
        }
        if !ui::desktop_themes::select_builtin(self,self.settings.embedded_theme) { return; }
        self.settings.theme_accents[slot] = accent;
        self.apply_theme();
    }

    pub(crate) fn request_name_color(
        &mut self,
        change: Option<crate::telegram::name_color::Change>,
    ) {
        if self.name_color_request.is_some() {
            return;
        }
        let id = self.next_request_id();
        self.name_color_request = Some(id);
        let account = self.account.id;
        let generation = self.auth_generation;
        self.send(match change {
            Some(change) => Command::SetNameColor {
                account,
                generation,
                id,
                change,
            },
            None => Command::LoadNameColor {
                account,
                generation,
                id,
            },
        });
    }

    pub(crate) fn apply_theme(&mut self) {
        ui::desktop_themes::apply_current(self);
        self.refresh_theme_colors();
        self.settings_save_after = Some(Instant::now() + Duration::from_millis(500));
    }

    pub(crate) fn refresh_theme_colors(&mut self) {
        ui::refresh_theme_textures(&self.context, &mut self.assets);
        self.fallback_avatars.clear();
        self.fallback_avatar_order.clear();
    }

    pub fn set_appearance(&mut self, appearance: ui::appearance::AppearanceState) {
        let appearance = ui::appearance::AppearanceState {
            large_emoji: appearance.large_emoji,
            emoji_input: appearance.emoji_input,
            loop_animated_stickers: appearance.loop_animated_stickers,
            send_with_ctrl_enter: appearance.send_with_ctrl_enter,
            quick_action: appearance.quick_action,
            corner_reply: appearance.corner_reply,
            corner_reaction:appearance.corner_reaction,
            next_channel:appearance.next_channel,
            adaptive_for_wide: appearance.adaptive_for_wide,
            dialog_swipe: appearance.dialog_swipe,
            text_scale_percent: appearance.text_scale_percent.clamp(50, 300),
            wallpaper_opacity_percent: appearance.wallpaper_opacity_percent.min(100),
            wallpaper_enabled: appearance.wallpaper_enabled,
            wallpaper_tiled: appearance.wallpaper_tiled,
        };
        self.appearance = appearance;
        self.settings.text_scale_percent = appearance.text_scale_percent;
        self.settings.wallpaper_opacity_percent = appearance.wallpaper_opacity_percent;
        self.settings.wallpaper_enabled = appearance.wallpaper_enabled;
        self.settings.wallpaper_tiled = appearance.wallpaper_tiled;
        self.settings.large_emoji = appearance.large_emoji;
        self.settings.emoji_input = appearance.emoji_input;
        self.settings.loop_animated_stickers = appearance.loop_animated_stickers;
        self.settings.send_with_ctrl_enter = appearance.send_with_ctrl_enter;
        self.settings.quick_action = appearance.quick_action;
        self.settings.corner_reply = appearance.corner_reply;
        self.settings.corner_reaction=appearance.corner_reaction;
        self.settings.next_channel=appearance.next_channel;
        self.settings.adaptive_for_wide = appearance.adaptive_for_wide;
        self.settings.dialog_swipe = appearance.dialog_swipe;
        self.settings_save_after = Some(Instant::now() + Duration::from_millis(500));
    }

    pub fn set_font_family(&mut self, family: String) {
        self.settings.font_family = family;
        self.settings_save_after = Some(Instant::now() + Duration::from_millis(500));
        self.reload_fonts(None);
    }

    pub fn reload_fonts(&self, preview: Option<(ui::font_picker::Mode, &str)>) {
        ui::font_picker::configure(
            &self.context,
            &self.settings.font_family,
            &self.ayu.mono_font,
            preview,
        );
    }

    pub fn change_regex_filter(&self, change: crate::ayu::filters::Change) -> bool {
        self.local_history
            .as_ref()
            .is_some_and(|db| db.change_filter(change))
    }

    pub fn update_ayu_settings(&mut self, update: impl FnOnce(&mut AyuSettings)) {
        let previous_corners = self.ayu.avatar_corners;
        let previous_hide_all = self.ayu.hide_all_chats_folder;
        let previous_disable_stories = self.ayu.disable_stories;
        let was_filtering_blocked = self.ayu.filters_enabled && self.ayu.hide_from_blocked;
        update(&mut self.ayu);
        self.ayu.validate(ValidationOptions {
            native_translation_available: false,
            max_avatar_corners: 23,
        });
        if !was_filtering_blocked {
            ui::settings_privacy::Overview::load_blocked_for_filters(self);
        }
        if self.ayu.disable_stories != previous_disable_stories {
            self.filter_dirty = true;
        }
        self.ayu_save_after = Some(Instant::now() + Duration::from_millis(500));
        if self.ayu.hide_all_chats_folder != previous_hide_all {
            self.reconcile_active_filter();
        }
        if self.ayu.avatar_corners != previous_corners {
            ui::refresh_corners(self);
            self.avatar_requests.get_mut().clear();
            self.avatar_retry_after.get_mut().clear();
            self.fallback_avatars.clear();
            self.fallback_avatar_order.clear();
            self.send(Command::RefreshAvatars);
        }
    }

    fn persist_ayu_settings(&mut self) {
        self.ayu_save_after = None;
        let Some(paths) = &self.paths else {
            return;
        };
        if let Err(error) = paths.save_ayu_settings(&self.ayu) {
            self.global_error = Some(error.to_string());
        }
    }

    fn persist_app_settings(&mut self) {
        self.settings_save_after = None;
        let Some(paths) = &self.paths else {
            return;
        };
        if let Err(error) = paths.save_settings(&self.settings) {
            self.global_error = Some(error.to_string());
        }
    }

    pub(crate) fn set_language(&mut self, pack: &crate::telegram::language::Pack) -> anyhow::Result<()> {
        let mut settings = self.settings.clone();
        settings.language = pack.choice.clone();
        if let Some(paths) = &self.paths {
            ui::language::persist(paths, pack)?;
            paths.save_settings(&settings)?;
        }
        self.settings = settings;
        self.settings_save_after = None;
        Ok(())
    }

    pub fn credentials_embedded(&self) -> bool {
        self.settings.embedded_credentials
    }

    pub fn save_credentials(&mut self) {
        let api_id = self.login.api_id.trim().parse::<i32>().ok();
        let api_hash = self.login.api_hash.trim().to_owned();
        let new_settings = Settings {
            api_id,
            api_hash,
            embedded_credentials: false,
            dialogs_width_ratio: self.settings.dialogs_width_ratio(),
            ..self.settings.clone()
        };
        if !new_settings.is_complete() {
            self.login.error = Some("Введите положительный API ID и API hash".into());
            return;
        }
        let Some(paths) = &self.paths else {
            self.login.error = Some("Системная папка приложения недоступна".into());
            return;
        };
        if let Err(error) = paths.save_settings(&new_settings) {
            self.login.error = Some(error.to_string());
            return;
        }
        self.settings = new_settings;
        self.login.error = None;
        self.login.step = LoginStep::Qr;
        self.login.show_api = false;
        self.connecting = true;
        self.connection_failed = false;
        if self.worker.is_some() {
            self.send(Command::Reconnect {
                settings: self.settings.clone(),
            });
        } else {
            self.start_worker();
        }
    }

    pub fn retry_connection(&mut self) {
        self.login.error = None;
        self.connecting = true;
        self.connection_failed = false;
        if self.worker.is_some() {
            self.send(Command::Reconnect {
                settings: self.settings.clone(),
            });
        } else {
            self.start_worker();
        }
    }

    pub fn request_code(&mut self) {
        let Some(phone) = self.login.phone_input.international() else {
            self.login.error = Some("Введите корректный международный номер".into());
            return;
        };
        self.login.phone = phone.clone();
        self.login.error = None;
        self.login.pending = true;
        let generation = self.next_auth_generation();
        self.send(Command::RequestCode { phone, generation });
    }

    fn next_auth_generation(&mut self) -> u64 {
        self.auth_generation = self.auth_generation.wrapping_add(1);
        self.auth_generation
    }

    pub fn start_qr(&mut self) {
        if self.connection_failed || self.worker.is_none() {
            self.login.error = Some("Сначала восстановите подключение к Telegram".into());
            return;
        }
        if self.connecting {
            return;
        }
        self.login.step = LoginStep::Qr;
        self.login.error = None;
        self.login.pending = false;
        self.login.password.clear();
        self.login.password_hint = None;
        self.login.qr_payload = None;
        self.login.qr_texture = None;
        let generation = self.next_auth_generation();
        self.send(Command::StartQr {
            generation,
            except_ids: self.accounts.known_ids(),
        });
    }

    pub fn start_passkey(&mut self, parent: isize) {
        if self.login.step != LoginStep::Qr || !self.login.passkeys_enabled
            || self.login.pending || self.connecting || self.connection_failed
            || self.worker.is_none() || parent == 0 {
            return;
        }
        self.login.error = None;
        self.login.pending = true;
        let generation = self.next_auth_generation();
        self.send(Command::StartPasskey { generation, parent });
    }

    pub fn stop_qr(&mut self) {
        if !self.connecting {
            self.next_auth_generation();
            self.send(Command::CancelLogin);
        }
        self.login.pending = false;
        self.login.qr_payload = None;
        self.login.qr_texture = None;
    }

    pub fn sign_in(&mut self) {
        if self.login.code.trim().is_empty() {
            self.login.error = Some("Введите код из Telegram или SMS".into());
            return;
        }
        self.login.error = None;
        self.login.pending = true;
        let generation = self.auth_generation;
        self.send(Command::SignIn {
            code: self.login.code.clone(),
            generation,
        });
    }

    pub fn resend_code(&mut self) {
        if self.login.pending {
            return;
        }
        self.login.error = None;
        self.login.pending = true;
        let generation = self.auth_generation;
        self.send(Command::ResendCode { generation });
    }

    pub fn request_email_code(&mut self) {
        let email = self.login.email_input.trim().to_owned();
        if email.len() < 3 || !email.contains('@') {
            self.login.error = Some("Введите корректный email".into());
            return;
        }
        self.login.error = None;
        self.login.pending = true;
        let generation = self.auth_generation;
        self.send(Command::RequestEmailCode { email, generation });
    }

    pub fn verify_email(&mut self) {
        if self.login.code.is_empty() {
            self.login.error = Some("Введите код из письма".into());
            return;
        }
        self.login.error = None;
        self.login.pending = true;
        let generation = self.auth_generation;
        self.send(Command::VerifyEmail {
            code: self.login.code.clone(),
            generation,
        });
    }

    pub fn sign_up(&mut self) {
        let first_name = self.login.signup_first_name.trim().to_owned();
        if first_name.is_empty() {
            self.login.error = Some("Введите имя".into());
            return;
        }
        if self
            .login
            .signup_terms
            .as_ref()
            .is_some_and(|terms| match terms {
                tl::enums::help::TermsOfService::Service(data) => data.popup,
            })
            && !self.login.terms_accepted
        {
            self.login.error = Some("Примите условия использования Telegram".into());
            return;
        }
        self.login.error = None;
        self.login.pending = true;
        let generation = self.auth_generation;
        self.send(Command::SignUp {
            first_name,
            last_name: self.login.signup_last_name.trim().to_owned(),
            generation,
        });
    }

    pub fn check_password(&mut self) {
        if self.login.password.is_empty() {
            self.login.error = Some("Введите облачный пароль".into());
            return;
        }
        self.login.error = None;
        self.login.pending = true;
        let generation = self.auth_generation;
        let password = std::mem::take(&mut self.login.password);
        self.send(Command::CheckPassword {
            password,
            generation,
        });
    }

    pub fn archive_story_counts(&self) -> (usize, usize) {
        if self.ayu.disable_stories {
            (0, 0)
        } else {
            self.hidden_story_counts
        }
    }

    pub fn dialog_story_counts(&self, id: i64) -> crate::media::stories::StoryCounts {
        if self.ayu.disable_stories {
            return Default::default();
        }
        if id == crate::model::ARCHIVE_ROW_ID {
            let (total, unread) = self.archive_story_counts();
            return crate::media::stories::StoryCounts {
                total,
                unread,
                live: false,
            };
        }
        if self.story_feeds_loaded
            && !self.story_counts.contains_key(&id)
            && self.story_candidates.contains(&id)
        {
            self.request_story_source(id);
        }
        self.story_counts.get(&id).copied().unwrap_or_default()
    }

    pub(crate) fn request_story_source(&self, id: i64) {
        let now = Instant::now();
        let mut requests = self.story_requests.borrow_mut();
        if requests
            .get(&id)
            .is_none_or(|last| now.duration_since(*last) >= Duration::from_secs(60))
        {
            requests.insert(id, now);
            self.send(Command::LoadPeerStories(id));
        }
    }
    pub(crate) fn refresh_story_counts(&mut self) {
        let now = chrono::Utc::now().timestamp();
        self.next_story_expiry = None;
        self.story_counts.clear();
        self.hidden_story_counts = (0, 0);
        self.stories.retain_mut(|entry| {
            let Some(expiry) = entry.expire(now) else {
                return false;
            };
            self.next_story_expiry = Some(
                self.next_story_expiry
                    .map_or(expiry, |previous| previous.min(expiry)),
            );
            let counts = entry.counts();
            self.story_counts.insert(entry.chat_id, counts);
            if entry.hidden && entry.in_strip {
                self.hidden_story_counts.0 += 1;
                self.hidden_story_counts.1 += usize::from(counts.unread > 0);
            }
            true
        });
        self.stories
            .sort_by_cached_key(|entry| std::cmp::Reverse((entry.rank(), entry.chat_id)));
        crate::ui::stories::refresh_sources(self);
        if let Some(expiry) = self.next_story_expiry {
            self.context
                .request_repaint_after(Duration::from_secs((expiry - now) as u64));
        }
        self.filter_dirty = true;
    }
    pub(crate) fn ensure_discovery_chat(&mut self, chat_id: i64) {
        if self
            .chats
            .iter()
            .chain(&self.archived_chats)
            .any(|chat| chat.id == chat_id)
        {
            return;
        }
        let Some((peer, title)) = self
            .top_peers
            .iter()
            .map(|entry| (entry.avatar_peer.clone(), entry.title.clone()))
            .chain(
                self.stories
                    .iter()
                    .map(|entry| (entry.peer.clone(), entry.title.clone())),
            )
            .chain(self.directory.peers.iter().map(|peer| {
                let title = match peer {
                    Peer::User(user) => user.full_name(),
                    _ => peer.name().unwrap_or_default().to_owned(),
                };
                (peer.clone(), title)
            }))
            .chain(
                self.global_search
                    .page
                    .peers
                    .values()
                    .chain(self.call_log.page.peers.values())
                    .map(|peer| {
                        let title = match peer {
                            Peer::User(user) if user.is_self() => "Избранное".to_owned(),
                            Peer::User(user) => user.full_name(),
                            _ => peer.name().unwrap_or_default().to_owned(),
                        };
                        (peer.clone(), title)
                    }),
            )
            .find(|(peer, _)| peer.id().bot_api_dialog_id() == Some(chat_id))
        else {
            if let Some(chat) = self.recent_peers.get(chat_id).cloned() {
                self.upsert_dialog_chat(chat, false);
                self.sort_chats();
            }
            return;
        };
        self.upsert_dialog_chat(crate::telegram::discovery_chat(&peer, title), false);
        self.sort_chats();
    }

    pub fn close_chat(&mut self) {
        self.reply_returns.clear();
        self.channel_tools.leave_log();
        self.channel_tools.pins.leave();
        ui::chats::scheduled::leave(self);
        self.translation.leave_history();
        self.cancel_compose();
        self.channel_tools.discussion_back = None;
        ui::channel_tools::discussion::close(self);
        self.message_report = None;
        self.leave_direct_topics();
        self.leave_forum();
        self.close_emoji_panel();
        self.pending_media_send = None;
        self.voice.cancel_draft();
        self.saved = Default::default();
        self.peer_info = Default::default();
        self.cancel_search_context();
        if let Some(previous) = self.selected_chat.take()
            && let Some(dialog) = self.filter_dialogs.get_mut(&previous)
        {
            dialog.fake_unread_while_opened = false;
        }
        self.watch_open_channel();
        self.trim_inactive_media();
        self.chat_search.clear();
        self.chat_search_active = false;
        self.filter_dirty = true;
    }

    pub fn select_chat(&mut self, chat_id: i64) {
        if (chat_id != crate::model::ARCHIVE_ROW_ID || !self.show_archive)
            && self.focus_chat_window(chat_id)
        {
            return;
        }
        self.channel_tools.leave_log();
        if self.selected_chat == Some(chat_id) && self.forum.sidebar_hidden {
            self.forum.sidebar_hidden = false;
            return;
        }
        if self.selected_chat == Some(chat_id) && ui::channel_tools::discussion::close(self) {
            return;
        }
        if self.selected_chat == Some(chat_id) {
            if self.channel_tools.pins.active(chat_id) {
                ui::channel_tools::pins::close(self);
                return;
            }
            self.channel_tools.pins.leave();
            self.sync_latest_history(chat_id, true, true);
            return;
        }
        self.select_chat_with_history(chat_id, true);
    }

    pub(crate) fn close_forum_panel(&mut self) {
        if self.selected_chat == self.forum.chat {
            if self.forum.all {
                self.forum = Default::default();
            } else {
                self.close_chat();
            }
        } else {
            self.leave_forum();
        }
    }

    fn select_chat_with_history(&mut self, chat_id: i64, load_history: bool) {
        self.select_chat_inner(chat_id, load_history, true);
    }

    fn select_chat_inner(&mut self, chat_id: i64, load_history: bool, mark_parent: bool) {
        if chat_id == crate::model::ARCHIVE_ROW_ID {
            if !self.in_chat_window() {
                self.change_dialog_list(ALL_CHATS_FILTER_ID, !self.show_archive);
            }
            return;
        }
        self.channel_tools.leave_log();
        if self.channel_tools.pins.active(chat_id) {
            ui::channel_tools::pins::stop_search(self);
        }
        self.channel_tools.pins.leave();
        ui::chats::scheduled::leave(self);
        if self.selected_chat == Some(chat_id) {
            return;
        }
        self.cancel_compose();
        self.channel_tools.discussion_back = None;
        ui::channel_tools::discussion::close(self);
        self.message_report = None;
        self.leave_direct_topics();
        self.ensure_discovery_chat(chat_id);
        let next_forum = self.chats.iter().chain(&self.archived_chats)
            .find(|chat| chat.id == chat_id && (chat.forum || chat.community))
            .map(|chat| chat.community);
        if self.forum.sidebar_hidden || (next_forum.is_some() && self.forum.chat != Some(chat_id)) {
            self.leave_forum();
        } else if let Some(forum) = self.forum.chat.filter(|forum| self.selected_chat == Some(*forum)) {
            self.stash_forum_draft(forum);
            self.reset_thread_history(forum);
            self.forum.selected = None;
            self.forum.current = None;
            self.forum.lookup = None;
            self.forum.count = None;
            self.forum.focus_message = None;
        }
        self.close_emoji_panel();
        self.pending_media_send = None;
        self.voice.cancel_draft();
        self.peer_info = Default::default();
        self.cancel_search_context();
        self.saved = Default::default();
        self.reply_returns.clear();
        if let Some(previous) = self.selected_chat.replace(chat_id)
            && let Some(dialog) = self.filter_dialogs.get_mut(&previous)
        {
            dialog.fake_unread_while_opened = false;
        }
        self.watch_open_channel();
        self.trim_inactive_media();
        if let Some(dialog) = self.filter_dialogs.get_mut(&chat_id) {
            dialog.fake_unread_while_opened =
                dialog.has_unread() || dialog.has_mention();
        }
        self.filter_dirty = true;
        self.chat_search_active = false;
        self.chat_search.clear();
        if let Some(community) = next_forum {
            self.forum.chat = Some(chat_id);
            self.forum.community_mode = community;
            self.search.clear();
            self.set_global_search(None);
            if self.forum.topics.is_empty() {
                self.load_forum(false);
            }
            if self.forum.all {
                if let Some(draft) = self.forum_drafts.remove(&(chat_id, 0)) {
                    self.drafts.insert(chat_id, draft);
                }
                if load_history {
                    self.request_initial_history(chat_id);
                }
            }
            self.after_action();
            return;
        }
        if load_history {
            self.request_initial_history(chat_id);
            self.sync_latest_history(chat_id, false, true);
        }
        self.request_cached_saved_authors();
        if mark_parent && self.ayu.ghost_profile(self.account.id as u64).send_read_messages() {
            self.mark_chat_read(chat_id);
        }
        self.after_action();
    }

    // Only warm the history. Read acknowledgements belong to select_chat.
    pub(crate) fn preload_next_channel(&mut self, chat_id: i64) {
        if self.worker.is_some() && self.chats.iter().chain(&self.archived_chats)
            .any(|chat| chat.id==chat_id && chat.broadcast && chat.unread>0)
        {
            self.request_initial_history(chat_id);
        }
    }

    // A dialog preview is a reader of the unfiltered history. It must never
    // select a thread or trigger the read-on-open path for a forum / DM topic.
    pub(crate) fn preload_chat_preview(&mut self, chat_id: i64) {
        if self.worker.is_some() && self.selected_chat != Some(chat_id)
            && !self.forum.in_topics(chat_id) && self.forum.topic_id(chat_id).is_none()
            && self.direct_topics.peer(chat_id, None).is_none()
            && self.discussion(chat_id).is_none()
            && !self.loading_messages.contains(&chat_id)
            && !self.histories.get(&chat_id).is_some_and(|h|h.initialized) {
            self.request_initial_history(chat_id);
        }
    }

    fn request_initial_history(&mut self, chat_id: i64) {
        let topic = self.forum.topic_id(chat_id);
        if self.forum.in_topics(chat_id) && topic.is_none() {
            return;
        }
        if self.direct_topics.peer(chat_id, None).is_none()
            && topic.is_none()
            && (self.ayu.save_deleted_messages || self.ayu.save_messages_history)
            && let Some(local) = &self.local_history
        {
            local.load(self.account.id, chat_id);
        }
        let initialized = self
            .histories
            .get(&chat_id)
            .is_some_and(|history| history.initialized);
        if initialized || !self.loading_messages.insert(chat_id) {
            return;
        }
        let request_id = self.next_request_id();
        self.history_requests
            .insert((chat_id, HistoryDirection::Initial), request_id);
        if let Some(topic) = topic {
            use crate::telegram::forum::HistoryOffset;
            let offset = self.forum.focus_message.map_or(HistoryOffset::Latest, HistoryOffset::Around);
            let mark_read = self.ayu.ghost_profile(self.account.id as u64).send_read_messages();
            self.send(Command::ForumHistory { chat: chat_id, token: request_id, topic, offset, mark_read });
        } else if let Some(topic) = self.direct_topics.peer(chat_id, None) {
            let mark_read = self.ayu.ghost_profile(self.account.id as u64).send_read_messages();
            self.send(Command::DirectHistory { chat: chat_id, token: request_id, topic, before: None, mark_read });
        } else {
            self.send(Command::OpenChat { chat_id, request_id, probe: None });
        }
    }

    fn sync_latest_history(&mut self, chat: i64, probe: bool, quiet: bool) {
        if self.worker.is_none() || self.connecting || self.connection_failed || self.signing_out
            || self.selected_chat != Some(chat) || self.forum.in_topics(chat)
            || self.direct_topics.peer(chat, None).is_some()
            || self.loading_messages.contains(&chat) || self.loading_newer.contains(&chat)
            || self.loading_older.contains(&chat)
        {
            return;
        }
        let Some(history) = self.histories.get(&chat).filter(|history| {
            history.initialized && (!quiet || !history.has_newer)
        }) else {
            return;
        };
        let newest_before_request = history.newest_server_id();
        let request_id = self.next_request_id();
        self.history_requests.insert((chat, HistoryDirection::Initial), request_id);
        self.history_refreshes.insert(chat, HistoryRefresh { newest_before_request, quiet });
        self.loading_messages.insert(chat);
        self.send(Command::OpenChat { chat_id: chat, request_id, probe: probe.then_some(newest_before_request) });
    }

    pub(crate) fn jump_to_latest_history(&mut self, chat: i64) {
        if self.selected_chat != Some(chat) || self.forum.in_topics(chat)
            || self.direct_topics.peer(chat, None).is_some()
        {
            return;
        }
        self.cancel_search_context();
        self.reply_returns.clear();
        for direction in [HistoryDirection::Older, HistoryDirection::Newer] {
            self.history_requests.remove(&(chat, direction));
        }
        self.loading_older.remove(&chat);
        self.loading_newer.remove(&chat);
        self.sync_latest_history(chat, false, false);
    }

    pub(crate) fn watch_open_channel(&self) {
        use grammers_session::types::{PeerId, PeerKind};

        let active = self.channel_tools.discussion.as_ref().and_then(|thread| thread.chat())
            .map(|chat| chat.id).or(self.selected_chat);
        let mut channels:Vec<_> = active.into_iter().chain(self.chat_windows.other_chats())
            .filter_map(PeerId::from_bot_api_dialog_id)
            .filter(|id| id.kind() == PeerKind::Channel).filter_map(PeerId::bare_id).collect();
        channels.sort_unstable();
        channels.dedup();
        self.send(Command::WatchChannels(channels));
    }

    fn sync_history_from_dialogs(&mut self, chats: &[Chat]) {
        self.for_each_child(|app| app.sync_pane_from_dialogs(chats));
        self.sync_pane_from_dialogs(chats);
    }

    fn sync_pane_from_dialogs(&mut self, chats: &[Chat]) {
        self.channel_tools.dialogs_synced(chats);
        if let Some(chat) = self.selected_chat.and_then(|id| chats.iter().find(|chat| chat.id == id))
            && self.histories.get(&chat.id).is_some_and(|history| chat.top_message > history.newest_server_id())
            && self.context.data(|data| data.get_temp::<bool>(egui::Id::unique(("history-at-bottom", chat.id))).unwrap_or(true))
        {
            self.sync_latest_history(chat.id, false, true);
        }
    }

    fn reset_thread_history(&mut self, chat: i64) {
        if self.selected_chat == Some(chat) {
            self.reply_returns.clear();
        }
        self.histories.remove(&chat);
        self.history_refreshes.remove(&chat);
        self.history_requests.retain(|(id, _), _| *id != chat);
        self.loading_messages.remove(&chat);
        self.loading_older.remove(&chat);
        self.loading_newer.remove(&chat);
    }

    fn leave_forum(&mut self) {
        if let Some(chat) = self.forum.chat {
            self.stash_forum_draft(chat);
            self.reset_thread_history(chat);
        }
        self.forum = Default::default();
    }

    fn stash_forum_draft(&mut self, chat: i64) {
        if let Some(topic) = self.forum.topic_id(chat).or(self.forum.all.then_some(0))
            && let Some(text) = self.drafts.remove(&chat)
            && !text.is_empty()
        {
            self.forum_drafts.insert((chat, topic), text);
        }
    }

    pub(crate) fn load_forum(&mut self, more: bool) {
        use crate::telegram::forum::Request;
        let Some(chat) = self.forum.chat else { return };
        if self.forum.pending.is_some() {
            return;
        }
        let cursor = if more {
            let Some(cursor) = self.forum.next else { return };
            Some(cursor)
        } else {
            None
        };
        let token = self.next_request_id();
        self.forum.pending = Some(token);
        self.forum.loading_more = more;
        if !more {
            self.forum.needs_refresh = false;
        }
        self.forum.error = None;
        let request = if self.forum.community_mode {
            Request::Community
        } else {
            Request::List { query: self.forum.query.clone(), cursor }
        };
        self.send(Command::Forum { chat, token, request });
    }

    pub(crate) fn forum_query(&mut self, query: String) {
        self.forum.query = query;
        self.forum.topics.clear();
        self.forum.pending = None;
        self.forum.next = None;
        self.load_forum(false);
    }

    pub(crate) fn edit_forum(&mut self, change: crate::telegram::forum::Change) {
        let Some(chat) = self.forum.chat else { return };
        if self.forum.editing.is_some() { return; }
        let token = self.next_request_id();
        self.forum.editing = Some(token);
        self.forum.error = None;
        self.send(Command::Forum { chat, token, request: crate::telegram::forum::Request::Edit(change) });
    }

    pub(crate) fn load_forum_icons(&mut self, pack: Option<(i64, i64)>) {
        use crate::telegram::forum::Request;
        let Some(chat) = self.forum.chat else { return };
        if self.forum.icons_request.is_some() {
            return;
        }
        let token = self.next_request_id();
        self.forum.icons_request = Some(token);
        self.forum.icons_error = None;
        let request = pack.map_or(Request::Icons, |(id, access_hash)| Request::IconPack { id, access_hash });
        self.send(Command::Forum { chat, token, request });
    }

    pub(crate) fn search_forum_icons(&mut self, query: crate::telegram::forum::IconQuery) {
        let Some(chat) = self.forum.chat else { return };
        if self.forum.icon_search_request.is_some() {
            return;
        }
        let token = self.next_request_id();
        self.forum.icon_search_request = Some((token, query.clone()));
        self.send(Command::Forum {
            chat,
            token,
            request: crate::telegram::forum::Request::SearchIcons(query),
        });
    }

    pub(crate) fn set_forum_view(&mut self, all: bool) {
        let Some(chat) = self.forum.chat else { return };
        if self.forum.mode_request.is_some() || self.sending.contains(&chat) { return; }
        let previous = self.forum.all;
        self.show_forum_messages(all);
        self.forum.mode_initialized = true;
        self.sync_forum_mode(chat, previous);
    }

    pub(crate) fn sync_forum_mode(&mut self, chat: i64, previous: bool) {
        let all = self.forum.all;
        if self.forum.mode_request.is_none() && previous != all {
            let token = self.next_request_id();
            self.forum.mode_request = Some((token, previous));
            self.send(Command::ChannelTools {
                chat, token, request: crate::telegram::channel_tools::Request::ForumMode(all),
            });
        }
    }

    pub(crate) fn show_forum_messages(&mut self, all: bool) {
        let Some(chat) = self.forum.chat else { return };
        if self.selected_chat != Some(chat) {
            self.select_chat(chat);
        }
        if self.sending.contains(&chat) || self.forum.all == all { return; }
        self.cancel_compose();
        self.stash_forum_draft(chat);
        self.forum.selected = None;
        self.forum.current = None;
        self.forum.lookup = None;
        self.forum.focus_message = None;
        self.forum.all = all;
        self.cancel_search_context();
        self.compose_message = None;
        self.close_emoji_panel();
        self.pending_media_send = None;
        self.voice.cancel_draft();
        self.reset_thread_history(chat);
        if all {
            if let Some(text) = self.forum_drafts.remove(&(chat, 0)) {
                self.drafts.insert(chat, text);
            }
            self.request_initial_history(chat);
        } else if self.forum.topics.is_empty() {
            self.load_forum(false);
        }
        self.after_action();
    }

    pub(crate) fn select_forum_topic(&mut self, chat: i64, topic: i32) {
        self.select_forum_topic_at(chat, topic, None);
    }

    pub(crate) fn open_forum_message(&mut self, chat: i64, topic: i32, message: i32) {
        self.select_forum_topic_at(chat, topic, Some(message));
    }

    fn select_forum_topic_at(&mut self, chat: i64, topic: i32, target: Option<i32>) {
        self.select_chat(chat);
        if self.forum.chat != Some(chat)
            || self.sending.contains(&chat)
        {
            return;
        }
        if self.forum.topic_id(chat) == Some(topic) {
            match target {
                Some(message) if self.message(chat, message).is_some() => {
                    self.focus_search_message(chat, message);
                    return;
                }
                None => return,
                _ => {}
            }
        }
        self.cancel_compose();
        self.stash_forum_draft(chat);
        self.close_emoji_panel();
        self.pending_media_send = None;
        self.voice.cancel_draft();
        self.cancel_search_context();
        self.chat_search.clear();
        self.chat_search_active = false;
        let previous = self.forum.all;
        self.forum.all = false;
        self.forum.selected = Some(topic);
        self.forum.current = self.forum.topics.iter().find(|row| row.id == topic).cloned();
        self.forum.count = None;
        self.forum.focus_message = target;
        if let Some(text) = self.forum_drafts.remove(&(chat, topic)) {
            self.drafts.insert(chat, text);
        }
        self.reset_thread_history(chat);
        self.lookup_forum_topic(chat, topic);
        self.request_initial_history(chat);
        self.sync_forum_mode(chat, previous);
        if target.is_none() {
            self.context.data_mut(|data| {
                data.insert_temp(egui::Id::unique(("history-to-bottom", chat)), true);
            });
        }
        self.after_action();
    }

    fn lookup_forum_topic(&mut self, chat: i64, topic: i32) {
        let token = self.next_request_id();
        self.forum.lookup = Some(token);
        self.send(Command::Forum { chat, token, request: crate::telegram::forum::Request::Topic(topic) });
    }

    fn apply_forum(
        &mut self, chat: i64, token: u64,
        result: Result<crate::telegram::forum::Response, String>,
    ) {
        use crate::telegram::forum::Response;
        if self.forum.chat != Some(chat) {
            return;
        }
        if self.forum.icon_search_request.as_ref().is_some_and(|(id, _)| *id == token) {
            let (_, mut query) = self.forum.icon_search_request.take().unwrap();
            let offset = std::mem::take(&mut query.offset);
            let page = match result {
                Ok(Response::IconSearch(page)) => Ok(page),
                Err(error) => Err(error),
                _ => return,
            };
            if offset != 0
                && let Some((key, Ok(current))) = &mut self.forum.icon_search
                && *key == query
            {
                match page {
                    Ok(page) => {
                        current.items.extend(page.items);
                        current.next = page.next;
                    }
                    Err(_) => current.next = None,
                }
            } else {
                self.forum.icon_search = Some((query, page));
            }
            return;
        }
        let first_page = self.forum.pending == Some(token) && !self.forum.loading_more;
        if self.forum.icons_request == Some(token) {
            self.forum.icons_request = None;
            if let Err(error) = result {
                self.forum.icons_error = Some(error);
                return;
            }
        } else if self.forum.pending == Some(token) {
            self.forum.pending = None;
        } else if self.forum.lookup == Some(token) {
            self.forum.lookup = None;
        } else if self.forum.editing == Some(token) {
            self.forum.editing = None;
        } else {
            return;
        }
        match result {
            Ok(Response::List(page)) => {
                if first_page {
                    self.forum.topics.clear();
                }
                self.forum.next = page.next;
                let complete = first_page && self.forum.query.is_empty() && page.next.is_none()
                    && page.topics.iter().all(|row| row.counters.is_some());
                self.merge_topic_counts(chat, page.topics.iter().filter_map(|row| row.counters), complete);
                for mut row in page.topics {
                    self.sync_topic_count(chat, &mut row);
                    self.alerts.seed_topic(chat, row.id, row.notify);
                    if self.forum.selected == Some(row.id) {
                        self.forum.current = Some(row.clone());
                    }
                    if let Some(existing) = self.forum.topics.iter_mut().find(|topic| topic.id == row.id) {
                        *existing = row;
                    } else {
                        self.forum.topics.push(row);
                    }
                }
            }
            Ok(Response::Community(page)) => self.forum.community = Some(page),
            Ok(Response::Icons(catalog)) => self.forum.icons = Some(catalog),
            Ok(Response::IconPack(id, items)) => { self.forum.icon_packs.insert(id, items); }
            Ok(Response::IconSearch(_)) => {}
            Ok(Response::Topic(topic)) => {
                if let Some(mut topic) = topic {
                    self.alerts.seed_topic(chat, topic.id, topic.notify);
                    self.merge_topic_counts(chat, topic.counters, false);
                    self.sync_topic_count(chat, &mut topic);
                    self.forum.current = Some(topic);
                }
            }
            Ok(Response::Edited { deleted, created }) => {
                self.forum.editor = None;
                if let Some(id) = deleted {
                    self.forum_drafts.remove(&(chat, id));
                    if self.forum.selected == Some(id) {
                        self.forum.selected = None;
                        self.forum.current = None;
                        self.forum.lookup = None;
                        self.drafts.remove(&chat);
                        self.reset_thread_history(chat);
                    }
                }
                if let Some(id) = created {
                    self.select_forum_topic(chat, id);
                } else if let Some(id) = self.forum.selected {
                    self.lookup_forum_topic(chat, id);
                }
                self.forum.needs_refresh = true;
            }
            Err(error) => self.forum.error = Some(error),
        }
    }

    fn leave_direct_topics(&mut self) {
        if self.direct_topics.selected.is_some()
            && let Some(chat) = self.direct_topics.chat
        {
            if self.detached_inbox() != Some(chat) {
                self.switch_direct_draft(chat, None);
            }
            self.reset_thread_history(chat);
        }
        self.direct_topics = Default::default();
    }

    // Opening only one unread DM thread must not mark other senders read.
    pub(crate) fn open_direct_preview(&mut self, id: i64, topic: i64) {
        if self.ayu.streamer_mode || self.direct_channel_admin(id) != Some(true)
            || self.sending.contains(&id) || self.focus_chat_window(id)
        {
            return;
        }
        let Some(chat) = self.chats.iter().chain(&self.archived_chats)
            .find(|c| c.id == id && c.direct_messages) else { return };
        let Some(page) = self.direct_previews.ready(id, chat.top_message, chat.unread)
            .filter(|page| page.rows.iter().any(|r| r.id == topic && r.unread && r.top_message == chat.top_message))
        else { return };
        self.select_chat_inner(id, false, false);
        self.direct_topics = page;
        self.select_direct_topic(id, Some(topic));
    }

    pub fn select_direct_topic(&mut self, chat: i64, topic: Option<i64>) {
        if self.direct_topics.chat != Some(chat) || self.direct_topics.selected == topic
            || self.sending.contains(&chat)
        {
            return;
        }
        if self.route_direct_tab(chat, topic) { return; }
        if topic.is_some() && self.direct_topics.peer(chat, topic).is_none() {return;}
        self.cancel_search_context();
        self.cancel_compose();
        self.pending_media_send = None;
        self.voice.cancel_draft();
        self.close_emoji_panel();
        self.switch_direct_draft(chat, topic);
        self.direct_topics.selected = topic;
        self.direct_topics.messages = None;
        self.translation.leave_history();
        self.reset_thread_history(chat);
        self.request_initial_history(chat);
        self.context.data_mut(|data| {
            data.insert_temp(egui::Id::unique(("history-to-bottom", chat)), true);
        });
    }

    fn switch_direct_draft(&mut self, chat: i64, next: Option<i64>) {
        let previous = (chat, self.direct_topics.selected);
        if let Some(entities) = self.composer_emoji.remove(&(chat,None)) {
            self.direct_formatting.insert(previous,entities);
        }
        if let Some(entities) = self.direct_formatting.remove(&(chat,next)) {
            self.composer_emoji.insert((chat,None),entities);
        }
        if let Some(text) = self.drafts.remove(&chat) && !text.is_empty() {
            self.direct_topic_drafts.insert(previous, text);
        }
        if let Some(text) = self.direct_topic_drafts.remove(&(chat, next)) {
            self.drafts.insert(chat, text);
        }
    }

    pub fn set_global_search(&mut self, request: Option<crate::telegram::search::Request>) {
        if self.global_search.request == request {
            return;
        }
        // A different window may still be searching on the same account.
        if let Some(token) = self.global_search.pending.take() {
            self.send(Command::CancelGlobalSearch(token));
        }
        self.global_search.restart(request);
        if self.global_search.request.is_some() {
            self.load_global_search(false);
        }
    }

    pub fn load_global_search(&mut self, more: bool) {
        let Some(request) = self.global_search.request.clone() else {
            return;
        };
        if self.global_search.pending.is_some() || self.worker.is_none() {
            return;
        }
        let cursor = if more {
            let Some(cursor) = self.global_search.page.next.clone() else {
                return;
            };
            Some(cursor)
        } else {
            None
        };
        let request_id = self.next_request_id();
        self.global_search.pending = Some(request_id);
        self.global_search.error = None;
        self.global_search.loading_more = more;
        self.send(Command::SearchGlobal {
            contacts_loaded: self.global_search.page.contacts_loaded,
            request_id,
            request,
            cursor,
        });
    }

    fn cancel_search_context(&mut self) {
        if let Some((chat_id, message_id, token)) = self.pending_search_context.take() {
            self.reply_returns.cancel_pending();
            self.channel_tools.pins.cancel_jump(chat_id, message_id);
            self.loading_messages.remove(&chat_id);
            self.send(Command::CancelSearchMessage(token));
        }
    }

    pub fn open_search_message(&mut self, chat_id: i64, message_id: i32) {
        if self.discussion(chat_id).is_some() {
            ui::channel_tools::discussion::focus_message(self, chat_id, message_id);
            return;
        }
        self.select_chat_with_history(chat_id, false);
        if self.history_refreshes.remove(&chat_id).is_some() {
            self.history_requests.remove(&(chat_id, HistoryDirection::Initial));
            self.loading_messages.remove(&chat_id);
        }
        if self.forum.in_topics(chat_id) && self.message(chat_id, message_id).is_none() {
            if self.forum.community_mode { return; }
            self.show_forum_messages(true);
            if self.forum.in_topics(chat_id) { return; }
        }
        if self.message(chat_id, message_id).is_none()
            && self.direct_topics.chat == Some(chat_id) && self.direct_topics.selected.is_some()
        {
            self.switch_direct_draft(chat_id, None);
            self.direct_topics.selected = None;
            self.reset_thread_history(chat_id);
        }
        self.chat_search.clear();
        self.chat_search_active = false;
        if self.archive_panel.search.take().is_some() {
            self.archive_panel.focus_search=false;
            self.set_global_search(None);
        }
        self.jump_to_search_message(chat_id, message_id);
    }

    pub(crate) fn jump_to_search_message(&mut self, chat_id: i64, message_id: i32) {
        self.cancel_search_context();
        if self.message(chat_id, message_id).is_some() {
            if self.regular_history(chat_id) {
                self.reply_returns.reached(message_id);
            }
            self.focus_search_message(chat_id, message_id);
        } else {
            let request_id = self.next_request_id();
            self.pending_search_context = Some((chat_id, message_id, request_id));
            self.history_requests.retain(|(id, _), _| *id != chat_id);
            self.loading_messages.insert(chat_id);
            self.loading_older.remove(&chat_id);
            self.loading_newer.remove(&chat_id);
            self.send(Command::OpenSearchMessage {
                chat_id,
                message_id,
                request_id,
            });
        }
    }

    pub(crate) fn open_discussion_group_message(&mut self, chat_id: i64, message_id: i32) {
        let Some(thread) = self.discussion(chat_id) else {
            return;
        };
        let Some(group) = thread.chat().cloned() else {
            return;
        };
        let (source, post) = thread.source;
        if !self.chats.iter().chain(&self.archived_chats).any(|chat| chat.id == chat_id) {
            self.upsert_dialog_chat(group, false);
        }
        ui::channel_tools::discussion::close(self);
        self.open_search_message(chat_id, message_id);
        self.channel_tools.discussion_back = Some((chat_id, source, post));
    }

    pub(crate) fn back_to_discussion(&mut self, chat_id: i64) -> bool {
        let Some((_, source, post)) = self.channel_tools.discussion_back.take_if(|(group, _, _)| *group == chat_id) else {
            return false;
        };
        self.select_chat_with_history(source, false);
        ui::channel_tools::discussion::open(self, source, post);
        true
    }

    pub(crate) fn focus_search_message(&self, chat_id: i64, message_id: i32) {
        self.context.data_mut(|data| {
            data.insert_temp(
                egui::Id::unique(("history-target-message", chat_id)),
                message_id,
            )
        });
        self.context.request_repaint();
    }

    pub(crate) fn next_request_id(&mut self) -> u64 {
        self.request_serial = self.request_serial.wrapping_add(1);
        self.request_serial
    }

    pub fn open_call_log(&mut self) {
        // The drawer can be opened before Settings has loaded AppConfig.
        if self.profile.is_none() && self.worker.is_some() {
            self.request_profile();
        }
        self.call_dialog = Default::default();
        self.call_log = crate::telegram::call_log::State {
            open: true,
            ..Default::default()
        };
        self.load_call_log();
    }

    pub fn load_call_log(&mut self) {
        if !self.call_log.open || self.call_log.pending.is_some() || self.worker.is_none() {
            return;
        }
        let offset_id = if let Some(offset) = self.call_log.page.next_offset {
            offset
        } else if self.call_log.page.entries.is_empty() {
            0
        } else {
            return;
        };
        let request_id = self.next_request_id();
        self.call_log.pending = Some(request_id);
        self.call_log.error = None;
        self.send(Command::LoadCallLog {
            request_id,
            offset_id,
        });
    }

    pub fn refresh_chats(&mut self) {
        if self.loading_chats || self.dialog_page_retry_after.is_some_and(|deadline| deadline > Instant::now()) {
            return;
        }
        self.has_more_chats = true;
        self.dialog_page_retry_after = None;
        self.loading_chats = true;
        self.global_error = None;
        self.status_notice = None;
        self.send(Command::RefreshDialogs);
    }

    pub fn load_more_chats(&mut self) {
        if self.loading_chats
            || !self.has_more_chats
            || self
                .dialog_page_retry_after
                .is_some_and(|deadline| deadline > Instant::now())
        {
            return;
        }
        self.loading_chats = true;
        self.send(Command::LoadMoreDialogs);
    }

    pub fn refresh_chat(&mut self, chat_id: i64) {
        if self.loading_messages.contains(&chat_id)
            || self.loading_older.contains(&chat_id)
            || self.loading_newer.contains(&chat_id)
        {
            return;
        }
        self.histories.remove(&chat_id);
        self.request_initial_history(chat_id);
    }

    pub(crate) fn refresh_cleared_history(&mut self, chat: i64) {
        if self.selected_chat == Some(chat) {
            self.reply_returns.clear();
        }
        if self.pending_search_context.is_some_and(|(id, _, _)| id == chat) {
            self.cancel_search_context();
        }
        self.history_requests.retain(|(id, _), _| *id != chat);
        self.loading_messages.remove(&chat);
        self.loading_older.remove(&chat);
        self.loading_newer.remove(&chat);
        self.refresh_chat(chat);
    }

    pub fn load_older(&mut self, chat_id: i64) {
        if self.discussion(chat_id).is_some() {
            ui::channel_tools::discussion::load(self, true);
            return;
        }
        let Some(history) = self.histories.get(&chat_id) else {
            return;
        };
        if !history.initialized
            || !history.has_older
            || self.loading_older.contains(&chat_id)
            || self.loading_messages.contains(&chat_id)
        {
            return;
        }
        let Some(before_id) = history.messages.front().map(|message| message.id) else {
            return;
        };
        self.loading_older.insert(chat_id);
        let request_id = self.next_request_id();
        self.history_requests
            .insert((chat_id, HistoryDirection::Older), request_id);
        if let Some(topic) = self.forum.topic_id(chat_id) {
            self.send(Command::ForumHistory { chat: chat_id, token: request_id, topic, offset: crate::telegram::forum::HistoryOffset::Before(before_id), mark_read: false });
        } else if let Some(topic) = self.direct_topics.peer(chat_id, None) {
            self.send(Command::DirectHistory { chat: chat_id, token: request_id, topic, before: Some(before_id), mark_read: false });
        } else {
            self.send(Command::LoadOlder { chat_id, before_id, request_id });
        }
    }

    pub fn load_newer(&mut self, chat_id: i64) {
        let Some(history) = self.histories.get(&chat_id) else {
            return;
        };
        if !history.initialized
            || !history.has_newer
            || self.loading_newer.contains(&chat_id)
            || self.loading_messages.contains(&chat_id)
        {
            return;
        }
        let after_id = history.newest_server_id();
        if after_id <= 0 {
            return;
        }
        self.loading_newer.insert(chat_id);
        let request_id = self.next_request_id();
        self.history_requests
            .insert((chat_id, HistoryDirection::Newer), request_id);
        if let Some(topic) = self.forum.topic_id(chat_id) {
            self.send(Command::ForumHistory {
                chat: chat_id, token: request_id, topic, mark_read: false,
                offset: crate::telegram::forum::HistoryOffset::After(after_id),
            });
        } else {
            self.send(Command::LoadNewer { chat_id, after_id, request_id });
        }
    }

    pub fn load_media(&mut self, chat_id: i64, message_id: i32, media_id: i64) {
        let key = (chat_id, message_id);
        if self.media_content.contains_key(&key) || self.loading_media.contains(&key) {
            return;
        }
        self.failed_media.remove(&key);
        if let Some(message) = self.message(chat_id, message_id)
            && message.local_deleted
        {
            if message
                .media
                .as_ref()
                .is_some_and(|media| media.archived && media.id == media_id)
            {
                if let Some(local) = &self.local_history {
                    local.load_media(self.account.id, chat_id, message);
                    self.loading_media.insert(key);
                } else {
                    self.failed_media.insert(key);
                }
            } else {
                self.failed_media.insert(key);
            }
            return;
        }
        self.loading_media.insert(key);
        self.send(Command::LoadMedia {
            cacheable: self.message(chat_id,message_id).is_some_and(|m|self.allows_copy(chat_id,m)),
            chat_id,
            message_id,
            media_id,
            // History photos and videos are at most 430 logical pixels per side.
            // Keep one bucket for common display scales so resizing a window does not reload them.
            image_side: if self.context.pixels_per_point() <= 512. / 430. { 512 } else { 860 },
        });
    }

    pub fn download_media(&mut self, chat_id: i64, message_id: i32, media_id: i64) {
        self.download_media_with_dialog(chat_id, message_id, media_id, false);
    }

    pub(crate) fn download_media_with_dialog(&mut self, chat_id: i64, message_id: i32, media_id: i64, ask: bool) {
        self.download_from(chat_id,message_id,media_id,ask,None);
    }

    pub(crate) fn download_from(&mut self,chat_id:i64,message_id:i32,media_id:i64,ask:bool,detached:Option<Box<grammers_client::media::Media>>){
        use crate::storage::downloads::Origin;
        if ui::history_menu::private_content_protected(self, chat_id) || self.worker.is_none() {
            return;
        }
        let Some(manager)=self.downloads.as_ref() else{return;};
        let message=if detached.is_some(){None}else{self.message_for_action(chat_id,message_id)};
        if message.is_some_and(|m| !self.allows_copy(chat_id,m)) {return;}
        let can_forward=message.is_some_and(|m|!m.is_service && m.call.is_none() && !m.local_deleted && m.id>0);
        let caption=message.is_some_and(|m|m.media.is_some()&&!m.text.is_empty());
        // A detached profile track has no message. Several different files may
        // legitimately be downloading from the same profile simultaneously.
        if (message_id!=0 || detached.is_none()) && !self.pending_message_actions.insert((chat_id, message_id)) {
            return;
        }
        let ticket=manager.start(Origin{chat:chat_id,message:message_id,media:media_id,can_forward,caption});
        let mut preferences = self.settings.downloads.clone();
        preferences.ask |= ask;
        self.send(Command::DownloadMedia {
            detached,
            ticket,
            chat_id,
            message_id,
            media_id,
            preferences,
        });
    }

    pub(crate) fn after_action(&mut self) {
        let ghost = self.ayu.ghost_profile(self.account.id as u64);
        if ghost.send_online_packets() || ghost.send_offline_packet_after_online() {
            self.send(Command::AfterAction { account:self.account.id, generation:self.auth_generation });
        }
    }

    fn sync_activity(&mut self, focused:bool, input:Option<Instant>, allow:bool, offline_after:bool) {
        if self.worker.is_none() || self.account.id<=0 || self.connecting || self.connection_failed
            || self.signing_out || self.screen!=Screen::Main {
            self.reported_activity=None;
            return;
        }
        let state=crate::telegram::presence::Input{
            account:self.account.id, generation:self.auth_generation, focused, allow, offline_after,
            last_input:input.or_else(||self.reported_activity.filter(|s|s.focused==focused).map(|s|s.last_input)).unwrap_or_else(Instant::now),
        };
        if state.changed(self.reported_activity) {
            self.send(Command::Presence(state));
            self.reported_activity=Some(state);
        }
    }

    pub fn can_publish(&self, chat: &Chat) -> bool {
        chat.kind != crate::model::ChatKind::Channel
            || self
                .filter_dialogs
                .get(&chat.id)
                .is_some_and(|d| d.can_post_messages)
    }

    pub fn allows_forward(&self, chat: &Chat, message: &Message) -> bool {
        message.id > 0 && message.call.is_none()
            && !message.is_service
            && !message.local_deleted
            && self.allows_copy(chat.id, message)
    }

    pub fn allows_copy(&self, chat_id: i64, message: &Message) -> bool {
        !message.no_forwards
            && !ui::history_menu::private_content_protected(self, chat_id)
            && !self
                .filter_dialogs
                .get(&chat_id)
                .is_some_and(|dialog| dialog.no_forwards)
            && !message
                .media
                .as_ref()
                .is_some_and(|media| media.ttl_seconds.is_some())
    }

    pub fn forwarded_from_broadcast(&self, message: &Message) -> bool {
        message.forwarded_from.as_ref().is_some_and(|forward| {
            !forward.imported
                && (forward.message_id.is_some()
                    || forward.peer_id.is_some_and(|id| {
                        self.chats
                            .iter()
                            .chain(&self.archived_chats)
                            .any(|c| c.id == id && c.broadcast)
                    }))
        })
    }

    pub fn silent_posts(&self, chat_id: i64) -> bool {
        match self.pending_notify.get(&chat_id) {
            Some(ChannelNotifyChange::SilentPosts(value)) => *value,
            _ => self.filter_dialogs.get(&chat_id).is_some_and(|d| {
                d.class == crate::telegram::filters::PeerClass::Broadcast
                    && d.silent_posts.unwrap_or(self.default_channel_silent)
            }),
        }
    }

    pub(crate) fn alert_muted(&self,id:i64,category:crate::telegram::settings_notifications::Category)->bool{
        use crate::telegram::settings_notifications::Category::*;
        let default=match category {
            Private=>self.default_user_mute_until,Groups=>self.default_group_mute_until,Channels=>self.default_channel_mute_until,
        };
        let until=match self.pending_notify.get(&id){
            Some(ChannelNotifyChange::Muted(value))=>return *value,
            Some(ChannelNotifyChange::MutedUntil(value))=>*value,
            Some(ChannelNotifyChange::Reset)=>default,
            _=>self.peer_notify(id).and_then(|d|d.until).unwrap_or(default),
        };
        i64::from(until)>crate::telegram::clock::server_time()
    }

    fn profile_notify_mut(&mut self,id:i64)->Option<&mut crate::telegram::settings_notifications::PeerValues>{
        if self.peer_info.chat!=Some(id){return None}
        Some(&mut self.peer_info.result.as_mut()?.as_mut().ok()?.notify)
    }

    pub(crate) fn peer_notify(&self,id:i64)->Option<crate::telegram::settings_notifications::PeerValues>{
        if let Some(dialog)=self.filter_dialogs.get(&id){
            return Some(crate::telegram::settings_notifications::PeerValues{until:dialog.mute_until,tone:dialog.tone});
        }
        if self.peer_info.chat==Some(id) {
            return self.peer_info.result.as_ref().and_then(|r|r.as_ref().ok()).map(|i|i.notify);
        }
        None
    }

    pub fn channel_muted(&self, chat_id: i64) -> bool {
        match self.pending_notify.get(&chat_id) {
            Some(ChannelNotifyChange::Muted(value)) => *value,
            Some(ChannelNotifyChange::MutedUntil(until)) => i64::from(*until) > chrono::Utc::now().timestamp(),
            _ => self.filter_dialogs.get(&chat_id).is_some_and(|d| d.muted),
        }
    }

    pub fn can_change_notify(&self, chat_id: i64) -> bool {
        self.peer_notify(chat_id).is_some() && !self.pending_notify.contains_key(&chat_id)
    }

    pub fn set_silent_posts(&mut self, chat_id: i64, value: bool) {
        self.set_channel_notify(chat_id, ChannelNotifyChange::SilentPosts(value));
    }

    pub fn set_channel_muted(&mut self, chat_id: i64, value: bool) {
        self.set_channel_notify(chat_id, ChannelNotifyChange::Muted(value));
    }

    pub(crate) fn set_chat_tone(&mut self, chat: i64, tone: crate::telegram::channel_tools::Tone) {
        self.set_channel_notify(chat, ChannelNotifyChange::Sound(tone));
    }

    pub fn mute_channel_for(&mut self, chat_id: i64, seconds: i64) {
        let until = (chrono::Utc::now().timestamp() + seconds).min(i64::from(i32::MAX)) as i32;
        self.set_channel_notify(chat_id, ChannelNotifyChange::MutedUntil(until));
        self.context.request_repaint_after(Duration::from_secs(seconds as u64));
    }

    pub(crate) fn remember_mute_period(&mut self, seconds: i32) {
        let periods = self.settings.notifications.mute_periods.entry(self.account.id.to_string()).or_default();
        if periods.last().copied() != Some(seconds) {
            let last = periods.last().copied();
            periods.clear();
            periods.extend(last);
            periods.push(seconds);
            periods.sort_unstable();
            self.settings_save_after = Some(Instant::now() + Duration::from_millis(500));
        }
    }

    fn set_channel_notify(&mut self, chat_id: i64, change: ChannelNotifyChange) {
        if self.can_change_notify(chat_id) {
            self.change_exception(chat_id, change);
        }
    }

    // getNotifyExceptions can include authorized peers outside the local dialog slice.
    pub(crate) fn change_exception(&mut self, chat_id:i64, change:ChannelNotifyChange) -> bool {
        if chat_id == self.account.id || chat_id == 0 || self.pending_notify.contains_key(&chat_id) {
            return false;
        }
        self.pending_notify.insert(chat_id, change);
        self.send(Command::SetChannelNotify { chat_id, change });
        true
    }

    pub(crate) fn notify_pending(&self, chat_id:i64)->bool{
        self.pending_notify.contains_key(&chat_id)
    }

    // ChatWidget::replyTo: a quoted message must never redirect a
    // monoforum reply to a different sublist. Err means "do not send".
    pub(crate) fn composer_direct(&self,chat:i64)->Result<Option<(i64,grammers_tl_types::enums::InputPeer)>,()> {
        let state=&self.direct_topics;
        if state.chat!=Some(chat) || state.denied {
            return if self.direct_channel_admin(chat)==Some(true){Err(())}else{Ok(None)};
        }
        if self.selected_chat!=Some(chat) || self.direct_channel_admin(chat)==Some(false)
            || self.signing_out || self.passcode.locked() {return Err(());}
        let reply=self.compose_message.as_ref().filter(|(id,_,_)|*id==chat);
        let id=match reply {
            Some((_,message,_)) => {
                let sender=message.topic_peer_id.ok_or(())?;
                if state.selected.is_some_and(|selected|selected!=sender){return Err(());}
                sender
            }
            None=>state.selected.ok_or(())?,
        };
        let peer=state.peer(chat, Some(id)).ok_or(())?;
        if !crate::telegram::direct_actions::matches_sender(chat,id,&peer){return Err(());}
        Ok(Some((id,peer)))
    }

    pub fn start_voice(&mut self, chat_id: i64) -> anyhow::Result<()> {
        anyhow::ensure!(self.composer_direct(chat_id).is_ok(),"Выберите сообщение или чат для ответа");
        anyhow::ensure!(self.worker.is_some(), "Подключение к Telegram недоступно");
        let capture = crate::media::voice::Capture::start(self.settings.audio.input.as_ref())?;
        self.extras.music.pause();
        self.voice.stop_notes();
        self.voice.recording = Some((chat_id, capture));
        Ok(())
    }

    pub fn voice_error(&mut self, message: String) {
        self.status_notice = Some((message, Instant::now()));
    }

    pub(crate) fn send_recording(&mut self,chat_id:i64,recording:crate::telegram::Recording,
        queue:Option<(crate::telegram::attachments::Target,crate::telegram::scheduled::Date)>) {
        if queue.is_some()!=self.scheduled.active(chat_id)
            || queue.is_some_and(|(t,d)|t.chat!=chat_id||!t.queue||t.account!=self.account.id||t.generation!=self.auth_generation
                || !d.valid(chrono::Utc::now().timestamp())){return;}
        let Ok(direct)=self.composer_direct(chat_id) else {return};
        if direct.is_some() && queue.is_some(){return;}
        if self.worker.is_none() || !self.forum_writable(chat_id) || !self.sending.insert(chat_id) {
            return;
        }
        let reply_to = self
            .compose_message
            .as_ref()
            .and_then(|(id, message, mode)| {
                (*id == chat_id && *mode == ComposeMode::Reply).then_some(message.id)
            });
        let ghost = self.ayu.ghost_profile(self.account.id as u64).reduce();
        let schedule_date = ghost
            .use_scheduled_messages
            .then(|| std::time::SystemTime::now() + Duration::from_secs(12));
        self.send(Command::SendVoice {
            author:queue.map_or_else(|| ui::channel_tools::send_as::author(self, chat_id), |(target, _)| target.author),
            account:self.account.id,
            generation:self.auth_generation,
            direct,
            queue,
            details:self.reply_details(chat_id,reply_to),
            chat_id,
            recording,
            reply_to,
            forum: self.composer_topic(chat_id),
            schedule_date,
            silent: self.silent_posts(chat_id) || ghost.send_without_sound,
        });
        self.after_action();
    }

    pub fn play_voice(&mut self, chat_id: i64, message_id: i32) {
        if self.voice.recording.is_some() || self.passcode.locked() || self.signing_out {
            return;
        }
        #[cfg(windows)]
        {
            if self.message_for_action(chat_id,message_id).and_then(|m|m.media.as_ref()).is_some_and(|v|v.round) {
                ui::voice::round::perform(self,(chat_id,message_id),ui::voice::round::Action::Toggle);
                return;
            }
        }
        self.extras.music.pause();
        self.voice.stop_review_playback();
        let key = (chat_id, message_id);
        if let Some((playing, playback)) = self.voice.playing.as_mut()
            && *playing == key
        {
            if let Err(error) = playback.toggle() {
                self.voice_error(error.to_string());
            }
            return;
        }
        if self.voice.pending.is_some_and(|(c,m,_)| (c,m)==key) {
            self.voice.stop_notes();
            return;
        }
        if self.worker.is_none() {return;}
        let Some(media_id)=ui::voice::player::begin(self,key) else{return;};
        #[cfg(windows)]
        {self.voice.round=None;}
        self.voice.playing = None;
        let request_id = self.next_request_id();
        self.voice.pending = Some((chat_id, message_id, request_id));
        let loading = self.voice.transfer();
        self.send(Command::LoadVoice {
            chat_id,
            message_id,
            media_id,
            request_id,
            loading,
        });
    }

    // Buttons send literal text and never consume an unrelated draft or edit.
    pub(crate) fn send_bot_command(&mut self, chat_id: i64, text: String, reply_to: Option<i32>) {
        if text.is_empty() || self.selected_chat != Some(chat_id) || self.sending.contains(&chat_id)
            || !self.forum_writable(chat_id) || !self.chats.iter().any(|c| c.id == chat_id && self.can_publish(c)) {
            return;
        }
        let ghost = self.ayu.ghost_profile(self.account.id as u64).reduce();
        let schedule_date = ghost.use_scheduled_messages
            .then(|| std::time::SystemTime::now() + Duration::from_secs(12));
        let Ok(direct) = self.composer_direct(chat_id) else { return };
        self.sending.insert(chat_id);
        self.send(Command::SendMessage {
            author:ui::channel_tools::send_as::author(self, chat_id),
            chat_id, formatted: crate::text::entities::TextWithEntities::plain(text.clone()), text,
            repeat: None, preview: None, details:None, reply_to, direct, forum: self.composer_topic(chat_id),
            schedule_date, silent: self.silent_posts(chat_id) || ghost.send_without_sound,
        });
        self.after_action();
    }

    pub fn send_message(&mut self, chat_id: i64, text: String) {
        self.send_text_with_sound_option(chat_id, text, false);
    }

    pub(crate) fn track_composer_emoji(&mut self, chat: i64, draft: &str) {
        let key = (chat, self.composer_format_topic(chat));
        if let Some(entities) = self.composer_emoji.get_mut(&key) {
            entities.update(draft);
        }
    }

    pub(crate) fn composer_emoji_preview(&self, chat: i64, draft: &str) -> Option<crate::text::entities::TextWithEntities> {
        self.composer_emoji.get(&(chat, self.composer_format_topic(chat)))?.preview(draft)
    }

    pub(crate) fn insert_composer_emoji(&mut self, ctx: &egui::Context, field: egui::Id, chat: i64, draft: &mut String, item: &crate::telegram::stickers::Item) {
        let key = (chat, self.composer_format_topic(chat));
        let entities = self.composer_emoji.entry(key).or_default();
        Self::insert_field_emoji(ctx,field,draft,entities,item);
    }

    pub(crate) fn insert_field_emoji(ctx:&egui::Context,field:egui::Id,draft:&mut String,entities:&mut crate::text::composer::DraftEmoji,item:&crate::telegram::stickers::Item) {
        use crate::text::offsets::{Utf16Range, utf16_len};
        let alt = &item.emoji;
        if alt.is_empty() { return; }
        let mut editor = egui::text_edit::TextEditState::load(ctx, field).unwrap_or_default();
        let selected = editor.cursor.char_range().map(|range| range.as_sorted_char_range());
        let to_byte = |index: usize| draft.char_indices().nth(index).map_or(draft.len(), |(byte, _)| byte);
        let (start, end) = selected.map_or((draft.len(), draft.len()), |range| (to_byte(range.start.0), to_byte(range.end.0)));
        let offset = utf16_len(&draft[..start]);
        let old = Utf16Range::new(offset, utf16_len(&draft[start..end]));
        let length = utf16_len(alt);
        entities.update(draft);
        draft.replace_range(start..end, alt);
        entities.replace(draft, old, length);
        entities.push(Utf16Range::new(offset, length), item.doc.id());
        let caret = draft[..start + alt.len()].chars().count();
        editor.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(caret))));
        editor.store(ctx, field);
        ctx.memory_mut(|memory| memory.request_focus(field));
    }

    pub(crate) fn forum_writable(&self, chat: i64) -> bool {
        !self.forum.in_topics(chat) || self.forum.current.as_ref().is_some_and(|topic| {
            !topic.closed || topic.mine || self.filter_dialogs.get(&chat)
                .and_then(|dialog| dialog.channel_menu).is_some_and(|rights| rights.manage_topics)
        })
    }

    pub(crate) fn send_text_with_sound_option(&mut self, chat_id: i64, text: String, silent: bool) {
        self.send_draft_text(chat_id,text,silent.then_some(true),None,None);
    }

    pub(crate) fn send_draft_text(&mut self, chat_id: i64, text: String, sound_override: Option<bool>, schedule:Option<i32>, repeat:Option<i32>) {
        if self.scheduled.active(chat_id){return;}
        let text = text.trim().to_owned();
        if text.is_empty() || self.sending.contains(&chat_id) || !self.forum_writable(chat_id) {
            return;
        }
        let forum = self.composer_topic(chat_id);
        let formatted = self.composer_emoji.get(&(chat_id, forum))
            .map_or_else(|| crate::text::composer::parse_outgoing(&text), |draft| draft.outgoing(&text));
        let compose = self
            .compose_message
            .clone()
            .filter(|(id, _, _)| *id == chat_id);
        let preview=ui::chats::draft_page::outgoing(self,chat_id,&formatted);
        if let Some((_, original, ComposeMode::Edit)) = compose {
            if self.composer_direct(chat_id).is_err(){return;}
            if schedule.is_some() || sound_override.is_some(){return;}
            if self
                .pending_message_actions
                .contains(&(chat_id, original.id))
            {
                return;
            }
            // No tags after "Без форматирования" is an intentional edit.
            let entities = crate::telegram::entities::to_tl(&formatted);
            let text = formatted.text;
            self.pending_message_actions.insert((chat_id, original.id));
            self.send(Command::EditMessage {
                preview,
                chat_id,
                message_id: original.id,
                text,
                entities,
            });
            self.after_action();
            return;
        }
        let Ok(direct)=self.composer_direct(chat_id) else {
            self.drafts.insert(chat_id, text);
            self.status_notice = Some(("Выберите сообщение или чат для ответа".into(), Instant::now()));
            return;
        };
        let reply_to = compose.map(|(_, message, _)| message.id);
        let ghost = self.ayu.ghost_profile(self.account.id as u64).reduce();
        let schedule_date = match schedule {
            Some(at) if at > 0 => Some(std::time::UNIX_EPOCH + Duration::from_secs(at as u64)),
            Some(_) => return,
            None => ghost.use_scheduled_messages
                .then(|| std::time::SystemTime::now() + Duration::from_secs(12)),
        };
        if schedule_date.is_none() && self.regular_history(chat_id) {
            self.reply_returns.clear();
        }
        self.sending.insert(chat_id);
        self.set_composer_draft(chat_id, String::new());
        self.send(Command::SendMessage {
            author:ui::channel_tools::send_as::author(self, chat_id),
            details:self.reply_details(chat_id,reply_to),
            preview, repeat,
            chat_id,
            text,
            formatted,
            reply_to,
            direct,
            forum,
            schedule_date,
            silent: sound_override.unwrap_or_else(||self.silent_posts(chat_id) || ghost.send_without_sound),
        });
        self.after_action();
    }

    pub fn choose_photo(&mut self, chat_id: i64) {
        ui::send_files::choose(self, chat_id, Some(true));
    }

    pub fn choose_document(&mut self, chat_id: i64) {
        ui::send_files::choose(self, chat_id, Some(false));
    }


    pub(crate) fn close_emoji_panel(&mut self) {
        self.emoji_panel.change_chat();
        if self.emoji_panel.media.gifs.clear() {
            self.send(Command::CancelGifSearch);
        }
    }

    pub(crate) fn send_edited_photo(
        &mut self,
        chat_id: i64,
        reply_to: Option<i32>,
        forum: Option<i32>,
        image: image::RgbaImage,
        caption: String,
        as_file: bool,
    ) -> bool {
        ui::send_files::edited(self, chat_id, reply_to, forum, image, caption, as_file)
    }

    pub(crate) fn discussion(&self, chat: i64) -> Option<&ui::channel_tools::discussion::Discussion> {
        self.channel_tools.discussion.as_ref().filter(|thread| {
            self.selected_chat == Some(thread.source.0) && thread.chat().is_some_and(|group| group.id == chat)
        })
    }

    pub(crate) fn visible_history(&self, chat: i64) -> Option<&History> {
        self.discussion(chat).map(|thread| &thread.history)
            .or_else(|| self.channel_tools.pins.active(chat).then_some(&self.channel_tools.pins.history))
            .or_else(|| self.histories.get(&chat))
    }

    fn visible_history_mut(&mut self, chat: i64) -> Option<&mut History> {
        if self.discussion(chat).is_some() {
            return self.channel_tools.discussion.as_mut().map(|thread| &mut thread.history);
        }
        if self.channel_tools.pins.active(chat) {
            return Some(&mut self.channel_tools.pins.history);
        }
        self.histories.get_mut(&chat)
    }

    pub(crate) fn composer_format_topic(&self,chat:i64)->Option<i32>{
        let topic=self.composer_topic(chat);
        // Only the local formatting key is negative. The Telegram topic is unchanged.
        if self.scheduled.active(chat){Some(-topic.unwrap_or(0).max(0)-1)}else{topic}
    }
    pub(crate) fn composer_draft(&self,chat:i64)->&str{
        if let Some(draft)=self.scheduled.draft(chat){return draft;}
        self.discussion(chat).map(|t|t.draft.as_str()).or_else(||self.drafts.get(&chat).map(String::as_str)).unwrap_or_default()
    }

    pub(crate) fn take_composer_draft(&mut self, chat: i64) -> String {
        if let Some(draft)=self.scheduled.draft_mut(chat){return std::mem::take(draft);}
        if self.discussion(chat).is_some() && let Some(thread) = &mut self.channel_tools.discussion {
            return std::mem::take(&mut thread.draft);
        }
        self.drafts.remove(&chat).unwrap_or_default()
    }

    pub(crate) fn set_composer_draft(&mut self, chat: i64, draft: String) {
        if let Some(value)=self.scheduled.draft_mut(chat){*value=draft;return;}
        if self.discussion(chat).is_some() && let Some(thread) = &mut self.channel_tools.discussion {
            thread.draft = draft;
        } else {
            self.drafts.insert(chat, draft);
        }
    }

    pub(crate) fn composer_topic(&self, chat: i64) -> Option<i32> {
        self.discussion(chat).and_then(|thread| thread.target.as_ref().map(|target| target.root))
            .or_else(|| self.forum.topic_id(chat))
    }

    pub fn message(&self, chat_id: i64, message_id: i32) -> Option<&Message> {
        if message_id < 0 {return ui::chats::scheduled::message(self,chat_id,message_id);}
        self.visible_history(chat_id)?
            .messages
            .iter()
            .find(|message| message.id == message_id)
    }

    pub(crate) fn reply_details(&self,chat:i64,message:Option<i32>)->Option<crate::telegram::reply::Details>{
        self.reply_data.as_ref().filter(|d| Some(d.message)==message && self.compose_message.as_ref()
            .is_some_and(|(id,m,mode)|*id==chat && m.id==d.message && *mode==ComposeMode::Reply)).cloned()
    }

    pub(crate) fn reply_with(&mut self,chat:i64,source:i64,message:Message,quote:Option<crate::telegram::reply::Quote>){
        if message.local_deleted || message.id<=0 {return;}
        self.cancel_compose();
        self.reply_data=(quote.is_some() || chat!=source)
            .then(||crate::telegram::reply::Details::new(source,message.id,quote));
        self.compose_message=Some((chat,message,ComposeMode::Reply));
    }

    pub fn begin_reply(&mut self, chat_id: i64, message_id: i32) {
        if let Some(message) = self.message(chat_id, message_id).cloned()
            && !message.local_deleted
        {
            self.reply_with(chat_id,chat_id,message,None);
        }
    }

    pub(crate) fn begin_scheduled_edit(&mut self,chat_id:i64,message:Message){
        if self.scheduled.active(chat_id) && message.id<0{
            self.edit_in_composer(chat_id,message);
        }
    }

    pub fn begin_edit(&mut self, chat_id: i64, message_id: i32) {
        if message_id<=0||self.scheduled.active(chat_id){return;}
        if let Some(message) = self.message(chat_id, message_id).cloned()
            && self.discussion(chat_id).and_then(|thread| thread.chat()).into_iter()
                .chain(&self.chats).chain(&self.archived_chats)
                .any(|chat| chat.id == chat_id && self.can_edit_message(chat, &message))
        {
            self.edit_in_composer(chat_id,message);
        }
    }

    fn edit_in_composer(&mut self,chat_id:i64,message:Message){
            self.cancel_compose();
            let key = (chat_id, self.composer_format_topic(chat_id));
            let mut saved = self.composer_emoji.remove(&key).unwrap_or_default();
            saved.update(&self.take_composer_draft(chat_id));
            self.before_edit = Some(saved);
            self.set_composer_draft(chat_id, message.text.clone());
            let mut draft = crate::text::composer::DraftEmoji::from_rich(&message.formatted);
            draft.update(&message.text);
            self.composer_emoji.insert(key, draft);
            self.compose_message = Some((chat_id, message, ComposeMode::Edit));
    }

    pub(crate) fn can_edit_message(&self, chat: &Chat, message: &Message) -> bool {
        let rights = ui::channel_tools::menu_rights(self, chat.id).unwrap_or_default();
        self.revoke_limits.can_edit(chat, message, rights, crate::telegram::clock::server_time())
            && (chat.broadcast || chat.kind == crate::model::ChatKind::Saved
                || self.discussion(chat.id).map_or_else(
                    || self.forum_writable(chat.id),
                    |thread| thread.target.as_ref().is_some_and(|target| target.writable),
                ))
    }

    pub(crate) fn can_pin_message(&self, chat: &Chat, message: &Message) -> bool {
        message.id > 0 && !message.local_deleted && !message.is_service && message.call.is_none()
            && match chat.kind {
                crate::model::ChatKind::Private => ui::channel_tools::can_pin_private(self, chat.id),
                crate::model::ChatKind::Saved => true,
                _ => ui::channel_tools::menu_rights(self, chat.id).is_some_and(|rights| rights.pin_messages),
            }
    }

    pub(crate) fn can_delete_message(&self, chat: &Chat, message: &Message) -> bool {
        use grammers_session::types::{PeerId, PeerKind};
        if message.id <= 0 || message.forum_topic_id == Some(message.id) {
            return false;
        }
        if message.local_deleted {
            return false;
        }
        if PeerId::from_bot_api_dialog_id(chat.id).is_some_and(|id| id.kind() == PeerKind::Channel) {
            let rights = ui::channel_tools::menu_rights(self, chat.id).unwrap_or_default();
            return message.id != 1 && (rights.delete_messages
                || (message.outgoing && !message.is_service && (!chat.broadcast || rights.post_messages)));
        }
        !message.is_service
    }

    pub fn cancel_compose(&mut self) {
        self.reply_data=None;
        self.quote_options=None;
        if let Some((chat_id, _, ComposeMode::Edit)) = self.compose_message.take() {
            let original = self.before_edit.take().unwrap_or_default();
            self.set_composer_draft(chat_id, original.text().to_owned());
            self.composer_emoji.insert((chat_id, self.composer_format_topic(chat_id)),original);
        }
    }

    pub(crate) fn set_message_pinned(&mut self, chat_id: i64, message_id: i32, pinned: bool) {
        let current = self.channel_tools.pins.cached(chat_id, message_id)
            .or_else(|| self.message(chat_id, message_id));
        if !current.is_some_and(|message| {
            message.pinned != pinned && self.chats.iter().chain(&self.archived_chats).any(|chat| {
                chat.id == chat_id && self.can_pin_message(chat, message)
            })
        }) || !self.pending_message_actions.insert((chat_id, message_id)) {
            return;
        }
        self.send(Command::SetPinned {
            chat_id,
            message_id,
            pinned,
        });
    }

    pub(crate) fn vote_poll(&mut self, chat_id: i64, message_id: i32, options: Vec<Vec<u8>>) {
        let valid = self.message(chat_id, message_id).is_some_and(|message| {
            !message.local_deleted && message.poll.as_ref().is_some_and(|poll| {
                !poll.closed && options.iter().all(|option| poll.answers.iter().any(|answer| answer.option == *option))
            })
        });
        if valid && self.worker.is_some() && self.pending_message_actions.insert((chat_id, message_id)) {
            self.send(Command::VotePoll { chat_id, message_id, options });
        }
    }

    pub(crate) fn add_poll_answer(&mut self, chat_id: i64, message_id: i32, text: String) {
        let valid = !text.is_empty()
            && text.encode_utf16().count() <= 100
            && self.message(chat_id, message_id).is_some_and(|message| {
                !message.local_deleted && message.forwarded_from.is_none()
                    && message.poll.as_ref().is_some_and(|poll| poll.open_answers && !poll.closed)
            });
        if valid && self.worker.is_some() && self.pending_message_actions.insert((chat_id, message_id)) {
            self.send(Command::AddPollAnswer { chat_id, message_id, text });
        }
    }


    pub(crate) fn load_saved_tags(&mut self,rename:Option<(crate::reactions::model::ReactionId,String)>){
        if self.account.id<=0 || self.worker.is_none() || rename.is_some() && !self.account.premium{return;}
        self.tag_request=self.next_request_id();
        self.send(Command::SavedTags{account:self.account.id,generation:self.auth_generation,token:self.tag_request,rename});
    }

    pub fn toggle_reaction(
        &mut self,
        chat_id: i64,
        message_id: i32,
        reaction: crate::reactions::model::ReactionId,
    ) {
        if reaction == crate::reactions::model::ReactionId::Paid {
            ui::channel_tools::paid::open(self,(chat_id,message_id),false);
            return;
        }
        if self.worker.is_none() || self
            .pending_message_actions
            .contains(&(chat_id, message_id))
        {
            return;
        }
        let premium = self.account.premium;
        if !premium && chat_id==self.account.id {
            self.open_settings(ui::SettingsPage::Premium);
            return;
        }
        let Some(message) = self.visible_history_mut(chat_id).and_then(|history| {
            history
                .messages
                .iter_mut()
                .find(|item| item.id == message_id)
        }) else {
            return;
        };
        if message.local_deleted {
            return;
        }
        let previous = message.reactions.clone();
        if !matches!(
            message.reactions.toggle(reaction, if premium { 3 } else { 1 }),
            crate::reactions::model::ToggleOutcome::Added
                | crate::reactions::model::ToggleOutcome::Removed
        ) {
            return;
        }
        message.reactions.set_sending(true);
        let chosen = message.reactions.chosen();
        self.sync_pinned_reactions(chat_id, message_id);
        self.pending_message_actions.insert((chat_id, message_id));
        self.send(Command::ToggleReaction {
            chat_id,
            message_id,
            chosen,
            previous,
        });
        self.after_action();
    }

    pub(crate) fn poll_reactions(&mut self, chat_id: i64, mut message_ids: Vec<i32>, now: Instant) {
        if self.worker.is_none() || self.next_reaction_poll.is_some_and(|next| next > now) {
            return;
        }
        let Some(history) = self.visible_history_mut(chat_id) else { return };
        message_ids.retain(|id| {
            history.messages.iter_mut().find(|message| message.id == *id)
                .is_some_and(|message| message.reactions.begin_poll(now))
        });
        if !message_ids.is_empty() {
            self.next_reaction_poll = Some(now + Duration::from_millis(250));
            for &id in &message_ids {
                self.sync_pinned_reactions(chat_id, id);
            }
            self.send(Command::PollReactions { chat_id, message_ids, started: now });
        }
    }

    // The user may switch between the chat and its pinned section while
    // an update is in flight. A message can be cached in just one slice.
    fn reaction_target_mut(&mut self, chat: i64, id: i32) -> Option<&mut Message> {
        let history = if self.discussion(chat).is_some() {
            self.visible_history_mut(chat)?
        } else if self.channel_tools.pins.loaded(chat, id)
            && (self.channel_tools.pins.active(chat)
                || !self.histories.get(&chat).is_some_and(|h| h.ids.contains(&id)))
        {
            &mut self.channel_tools.pins.history
        } else {
            self.histories.get_mut(&chat)?
        };
        history.messages.iter_mut().find(|m| m.id == id)
    }

    pub(crate) fn apply_reaction_update(
        &mut self,
        chat_id: i64,
        message_id: i32,
        update: crate::reactions::model::ReactionsUpdate,
        poll_started: Option<Instant>,
        confirmed: bool,
    ) {
        if confirmed {
            self.pending_message_actions.remove(&(chat_id, message_id));
        }
        let Some(message) = self.reaction_target_mut(chat_id, message_id) else { return };
        if message.local_deleted || poll_started.is_some_and(|started| !message.reactions.is_current_poll(started)) {
            return;
        }
        if confirmed {
            message.reactions.set_sending(false);
        }
        if message.reactions.apply_update(update) == crate::reactions::model::MergeOutcome::NeedsFullRefresh {
            self.send(Command::RefreshMessage { chat_id, message_id });
        }
        self.sync_pinned_reactions(chat_id, message_id);
    }

    fn sync_pinned_reactions(&mut self, chat: i64, id: i32) {
        if self.discussion(chat).is_some() || !self.channel_tools.pins.contains(chat, id) {
            return;
        }
        let Some(reactions) = self.message(chat, id).map(|m| m.reactions.clone()) else { return };
        let other = if self.channel_tools.pins.active(chat) {
            self.histories.get_mut(&chat)
        } else {
            self.channel_tools.pins.stored_mut(chat)
        };
        if let Some(item) = other.and_then(|h| h.messages.iter_mut().find(|m| m.id == id)) {
            item.reactions = reactions;
        }
    }

    pub fn load_reply(&mut self, chat_id: i64, message_id: i32) {
        if self.connection_failed || self.connecting || self.signing_out {
            return;
        }
        if let Some(delay) = self.reply_retries.delay((chat_id, message_id), Instant::now()) {
            self.context.request_repaint_after(delay);
            return;
        }
        if self.reply_previews.contains_key(&(chat_id, message_id))
            || !self.loading_replies.insert((chat_id, message_id))
        {
            return;
        }
        self.send(Command::LoadReply {
            chat_id,
            message_id,
        });
    }

    fn reply_media_id(&self, key: (i64, i32)) -> Option<i64> {
        let preview = self.reply_previews.get(&key)?.as_ref()?;
        preview.message.preview_media_id()
    }

    pub fn request_password_recovery(&mut self) {
        if !self.login.password_has_recovery {
            self.login.error = Some("Для этого аккаунта недоступно восстановление пароля".into());
            return;
        }
        self.login.error = None;
        self.login.pending = true;
        let generation = self.auth_generation;
        self.send(Command::RequestPasswordRecovery { generation });
    }

    pub fn recover_password(&mut self) {
        if self.login.recovery_code.trim().is_empty() {
            self.login.error = Some("Введите код из письма восстановления".into());
            return;
        }
        self.login.error = None;
        self.login.pending = true;
        let generation = self.auth_generation;
        self.send(Command::RecoverPassword {
            code: self.login.recovery_code.trim().to_owned(),
            generation,
        });
    }

    pub fn sign_out(&mut self) {
        if self.signing_out {
            return;
        }
        self.signing_out = true;
        self.pending_media_send = None;
        self.voice = Default::default();
        self.notes = Default::default();
        self.show_logout = false;
        self.show_menu = false;
        self.send(Command::SignOut);
    }

    pub fn select_filter(&mut self, id: i32) {
        if !self.in_chat_window() {
            self.change_dialog_list(id, false);
        }
    }

    // SessionController::setActiveChatsFilter / openFolder. Changing the
    // left column is not a navigation event in the history on the right.
    fn change_dialog_list(&mut self, id: i32, archive: bool) {
        let changed = self.active_filter_id != id || self.show_archive != archive;
        if !ui::chats::has_split_list(self) {
            self.close_chat();
        } else {
            if changed && let Some(peer) = self.selected_chat
                && let Some(dialog) = self.filter_dialogs.get_mut(&peer)
            {
                dialog.fake_unread_while_opened = false;
            }
            if let Some(forum) = self.forum.chat {
                if self.selected_chat == Some(forum) && self.forum.topic_id(forum).is_some() {
                    self.forum.sidebar_hidden = true;
                } else {
                    self.close_forum_panel();
                }
            }
        }
        self.active_filter_id = id;
        self.show_archive = archive;
        self.story_view.expanded = false;
        self.archive_panel.search = None;
        self.archive_panel.focus_search = false;
        self.search.clear();
        self.chat_search_active = false;
        self.chat_search.clear();
        self.set_global_search(None);
        self.filter_dirty = true;
    }

    fn reconcile_active_filter(&mut self) {
        let first_visible = self.filters.iter().find(|f| f.id != ALL_CHATS_FILTER_ID);
        if !self.filters.iter().any(|f| f.id == self.active_filter_id)
            || (self.active_filter_id == ALL_CHATS_FILTER_ID && self.ayu.hide_all_chats_folder)
        {
            self.active_filter_id = if self.ayu.hide_all_chats_folder {
                first_visible.map_or(ALL_CHATS_FILTER_ID, |f| f.id)
            } else {
                ALL_CHATS_FILTER_ID
            };
        }
        self.filter_dirty = true;
    }

    fn folder_badge(&self, id: i32) -> (usize, bool) {
        self.folder_unread_cache
            .get(&id)
            .copied()
            .unwrap_or_default()
            .badge(
                self.settings.include_muted_counter_folders,
                self.ayu.hide_notification_counters,
            )
    }

    pub fn folder_unread(&self, id: i32) -> usize {
        self.folder_badge(id).0
    }
    pub fn folder_unread_muted(&self, id: i32) -> bool {
        self.folder_badge(id).1
    }

    fn main_unread(&self) -> FolderUnread {
        self.folder_unread_cache.get(&ALL_CHATS_FILTER_ID).copied().unwrap_or_default()
    }

    fn session_unread(&self) -> FolderUnread {
        self.main_unread().including_archive(self.archive_unread)
    }

    /// TopBarWidget::updateUnreadBadge removes the open folder before
    /// applying the session notification preferences, not the filter's.
    pub(crate) fn archive_back_badge(&self) -> Option<(String, bool)> {
        if self.ayu.hide_notification_counters || self.ayu.streamer_mode {
            return None;
        }
        let settings = &self.settings.notifications;
        let main = self.main_unread();
        let count = main.global_badge(settings.include_muted_counter, settings.count_unread_messages);
        if count == 0 {
            return None;
        }
        let text = if count > 999 { format!("..{:02}", count % 100) } else { count.to_string() };
        Some((text, main.badge(settings.include_muted_counter, false).1))
    }

    pub(crate) fn window_badge(&self) -> (usize,bool) {
        let notifications = &self.settings.notifications;
        let unread = self.session_unread();
        let count = if self.ayu.hide_notification_badge || self.ayu.streamer_mode || self.screen != Screen::Main {
            0
        } else {
            unread.global_badge(notifications.include_muted_counter, notifications.count_unread_messages)
        };
        (count, unread.badge(notifications.include_muted_counter, false).1)
    }

    fn window_title(&self) -> String {
        let preferences = &self.settings.window_title;
        if self.screen != Screen::Main || self.ayu.streamer_mode {
            return "RAyugram".into();
        }
        let notifications = &self.settings.notifications;
        let count = if preferences.hide_total_unread || self.ayu.hide_notification_counters {
            0
        } else {
            self.session_unread().global_badge(notifications.include_muted_counter, notifications.count_unread_messages)
        };
        let active = self.selected_chat.filter(|_| !preferences.hide_chat_name).and_then(|id| {
            self.chats.iter().chain(&self.archived_chats).find(|chat| chat.id == id)
        });
        let show_account = !preferences.hide_account_name && self.accounts.rows.len() > 1
            && !self.account.name.is_empty();
        let Some(chat) = active else {
            let name = if show_account { self.account.name.as_str() } else { "RAyugram" };
            return if count > 0 { format!("{name} ({count})") } else { name.into() };
        };
        let topic = self.forum.topic_id(chat.id).and_then(|id| {
            self.forum.current.iter().chain(&self.forum.topics).find(|row| row.id == id)
        });
        let (name, counter) = if let Some(topic) = topic {
            (topic.title.as_str(), topic.unread)
        } else {
            let count = self.filter_dialogs.get(&chat.id)
                .map_or(chat.unread, |d| d.display_unread());
            (self.chat_display_title(chat), count)
        };
        let mut title = if counter > 0 && !self.ayu.hide_notification_counters {
            format!("({counter}) {name}")
        } else {
            name.to_owned()
        };
        if show_account {
            title.push_str(" @ ");
            title.push_str(&self.account.name);
        } else if count > 0 {
            title.push_str(" –");
        }
        if count > 0 {
            title.push_str(&format!(" ({count})"));
        }
        title
    }

    pub(crate) fn folder_chat_count(&self, id: i32) -> i32 {
        self.folder_unread_cache.get(&id).map_or(0, |c| c.dialogs as i32)
    }

    fn rebuild_folder_unread(&mut self) {
        self.folder_unread_cache.clear();
        self.archive_unread = FolderUnread::default();
        for chat in &self.archived_chats {
            self.archive_unread.record_dialog(chat.unread, self.filter_dialogs.get(&chat.id));
        }
        for filter in &self.filters {
            let mut counts = FolderUnread::default();
            for (chats, archived) in [(&self.chats, false), (&self.archived_chats, true)] {
                for chat in chats {
                    counts.record(
                        filter,
                        archived,
                        chat.unread,
                        self.filter_dialogs.get(&chat.id),
                    );
                }
            }
            self.folder_unread_cache.insert(filter.id, counts);
        }
    }
    fn load_folder_pages(&mut self) {
        if self
            .filters
            .iter()
            .any(|filter| filter.id != ALL_CHATS_FILTER_ID)
        {
            self.load_more_chats();
        }
    }
    pub fn rebuild_filter(&mut self) {
        self.flush_pending_dialog_refresh(Instant::now());
        if self
            .next_story_expiry
            .is_some_and(|t| t <= chrono::Utc::now().timestamp())
        {
            self.refresh_story_counts();
        }
        if self
            .dialog_page_retry_after
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.dialog_page_retry_after = None;
            self.load_more_chats();
        }
        let now = chrono::Utc::now().timestamp();
        if !self.filter_dirty
            && !self
                .next_folder_mute_expiry
                .is_some_and(|expiry| expiry <= now)
        {
            return;
        }
        let mut next_expiry = None::<i64>;
        for d in self.filter_dialogs.values_mut() {
            use crate::telegram::filters::PeerClass;
            let default = match d.class {
                PeerClass::Broadcast => self.default_channel_mute_until,
                PeerClass::Group | PeerClass::Community => self.default_group_mute_until,
                _ => self.default_user_mute_until,
            };
            let until = i64::from(d.mute_until.unwrap_or(default));
            d.muted = until > now;
            if d.muted && until < i64::from(i32::MAX) {
                next_expiry = Some(next_expiry.map_or(until, |previous| previous.min(until)));
            }
        }
        self.update_forum_badges(now, &mut next_expiry);
        self.next_folder_mute_expiry = next_expiry;
        if let Some(until) = next_expiry {
            self.context
                .request_repaint_after(Duration::from_secs((until - now) as u64));
        }
        let terms = self
            .search
            .split_whitespace()
            .map(str::to_lowercase)
            .collect::<Vec<_>>();
        let filter = self
            .filters
            .iter()
            .find(|filter| filter.id == self.active_filter_id);
        let mut source = if self.show_archive {
            self.archived_chats.iter().collect::<Vec<_>>()
        } else if self.active_filter_id == ALL_CHATS_FILTER_ID {
            self.chats.iter().collect::<Vec<_>>()
        } else {
            self.chats
                .iter()
                .chain(&self.archived_chats)
                .filter(|chat| {
                    filter.is_some_and(|filter| {
                        self.filter_dialogs
                            .get(&chat.id)
                            .is_some_and(|dialog| filter.contains(dialog))
                    })
                })
                .collect::<Vec<_>>()
        };
        if let Some(filter) = filter
            && !self.show_archive
            && self.active_filter_id != ALL_CHATS_FILTER_ID
        {
            source.sort_by(|left, right| {
                match (filter.pinned_index(left.id), filter.pinned_index(right.id)) {
                    (Some(left), Some(right)) => left.cmp(&right),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => right.dialog_timestamp().cmp(&left.dialog_timestamp()),
                }
            });
        }
        if self.settings.experimental.unread_on_top {
            // Keep the existing order within each tier, including a filter's own pins.
            let local_pins = filter.filter(|_| self.active_filter_id != ALL_CHATS_FILTER_ID && !self.show_archive);
            source.sort_by_key(|chat| {
                let pinned = local_pins.map_or(chat.pinned || chat.pin_order.is_some(),
                    |filter| filter.pinned_index(chat.id).is_some());
                if pinned { return 0; }
                let unread = self.filter_dialogs.get(&chat.id).map_or(chat.unread > 0, |d| {
                    d.has_mention() || (!d.unread_muted() && d.has_unread())
                });
                if unread { 1 } else { 2 }
            });
        }
        self.visible_chats = source
            .into_iter()
            .filter(|chat| Self::chat_matches_query(chat, &terms))
            .map(|chat| chat.id)
            .collect();
        if !self.show_archive
            && !ui::archive_preferences::layout(self).in_menu
            && self.active_filter_id == ALL_CHATS_FILTER_ID
            && (!self.archived_chats.is_empty() || self.archive_story_counts().0 > 0)
            && terms.is_empty()
        {
            self.visible_chats.insert(0, crate::model::ARCHIVE_ROW_ID);
        }
        self.rebuild_folder_unread();
        self.filter_dirty = false;
    }

    pub(crate) fn chat_matches_query(chat: &Chat, terms: &[String]) -> bool {
        if terms.is_empty() {
            return true;
        }
        let title = chat.title.to_lowercase();
        let title_words = title.split_whitespace().collect::<Vec<_>>();
        let username = chat.username.as_deref().unwrap_or_default().to_lowercase();
        terms.iter().all(|term| {
            title_words.iter().any(|word| word.starts_with(term)) || username.starts_with(term)
        })
    }

    fn sort_chats(&mut self) {
        crate::chat_ordering::sort_chats(&mut self.chats);
        crate::chat_ordering::sort_chats(&mut self.archived_chats);
        self.filter_dirty = true;
    }

    fn upsert_dialog_chat(&mut self, mut chat: Chat, archived: bool) {
        let (target, other) = if archived {
            (&mut self.archived_chats, &mut self.chats)
        } else {
            (&mut self.chats, &mut self.archived_chats)
        };
        other.retain(|item| item.id != chat.id);
        if let Some(existing) = target.iter_mut().find(|item| item.id == chat.id) {
            if chat.pinned && chat.pin_order.is_none() {
                chat.pin_order = existing.pin_order;
            }
            *existing = chat;
        } else {
            target.push(chat);
        }
    }

    fn update_web_page(&mut self, id: i64, data: Option<&crate::model::WebPageContent>) {
        self.draft_pages.updated(id,data);
        let mut invalidated = HashSet::new();
        let mut update = |chat, message: &mut Message| {
            if message.local_deleted || message.web_page.as_ref().is_none_or(|page| page.id != id) {
                return;
            }
            let before = message.preview_media_id();
            if let (Some(page), Some(data)) = (&mut message.web_page, data) {
                page.pending_until = None;
                page.data = Some(data.clone());
            } else {
                message.web_page = None;
            }
            if before != message.preview_media_id() {
                invalidated.insert((chat, message.id));
            }
        };
        for (&chat, history) in &mut self.histories {
            for message in &mut history.messages {
                update(chat, message);
            }
        }
        for (&(chat, _), entry) in &mut self.reply_previews {
            if let Some(preview) = entry {
                update(chat, &mut preview.message);
            }
        }
        // History and reply cache are shared between windows. Discussion
        // roots and the copy in the reply bar belong to the individual pane.
        let mut pane = |app: &mut Self| {
            let (pinned_chat, pinned) = app.channel_tools.pins.messages_mut();
            for item in &mut pinned.messages { update(pinned_chat, item); }
            if let Some(chat)=app.detached_inbox()
                && let Some(history)=app.histories.get_mut(&chat)
            {
                for item in &mut history.messages {update(chat,item);}
            }
            if let Some((chat, message, _)) = &mut app.compose_message {
                update(*chat, message);
            }
            if let Some(thread) = &mut app.channel_tools.discussion
                && let Some(chat) = thread.chat().map(|chat| chat.id)
            {
                for message in thread.messages_mut() {
                    update(chat, message);
                }
            }
        };
        pane(self);
        self.for_each_child(pane);
        for (chat, message) in invalidated {
            self.invalidate_media(chat, [message]);
        }
    }

    fn invalidate_media(&mut self, chat_id: i64, ids: impl IntoIterator<Item = i32>) {
        for id in ids {
            let key = (chat_id, id);
            self.loading_media.remove(&key);
            self.failed_media.remove(&key);
            self.visible_media.remove(&key);
            if let Some(content) = self.media_content.remove(&key) {
                self.media_bytes = self.media_bytes.saturating_sub(content.byte_size());
                self.media_lru.retain(|cached| *cached != key);
            }
        }
    }

    pub fn touch_media(&mut self, key: (i64, i32)) {
        if !self.media_content.contains_key(&key) {
            return;
        }
        self.visible_media.insert(key);
        self.media_lru.retain(|cached| *cached != key);
        self.media_lru.push_back(key);
    }

    fn request_cached_saved_authors(&self) {
        let chat_id = self.account.id;
        if self.selected_chat == Some(chat_id)
            && let Some(history) = self.histories.get(&chat_id)
        {
            let (first, second) = history.messages.as_slices();
            for slice in [first, second] {
                for page in slice.chunks(crate::telegram::MESSAGE_PAGE_SIZE) {
                    self.request_saved_authors(chat_id, page);
                }
            }
        }
    }

    pub(crate) fn saved_author_sources(
        &self,
        chat_id: i64,
        messages: &[Message],
    ) -> HashMap<i64, i32> {
        let mut sources = HashMap::new();
        if self.account.id <= 0 || chat_id == 0 || self.ayu.streamer_mode {
            return sources;
        }
        for message in messages {
            if message.id <= 0 || message.local_deleted {
                continue;
            }
            // Recent comment authors have the same photo/name dependencies as
            // forwarded peers. Reuse the page resolver for users outside dialogs.
            if let Some(replies) = message.replies.as_ref().filter(|r| r.comments) {
                for &id in replies.recent.iter().take(3) {
                    if id != 0 && id != chat_id && id != self.account.id
                        && !self.ayu_filters.is_blocked(id) && !self.saved_authors.contains_key(&id) {
                        sources.entry(id).or_insert(message.id);
                    }
                }
            }
            let Some(forward) = &message.forwarded_from else {
                continue;
            };
            let saved = chat_id == self.account.id;
            if !saved && forward.imported {
                continue;
            }
            // saved_from_* is the context within Saved Messages, not
            // an additional sender displayed on ordinary forwarded posts.
            for id in [
                forward.peer_id,
                forward.saved_from_sender_id.filter(|_| saved),
                forward.saved_from_peer_id.filter(|_| saved),
            ].into_iter().flatten() {
                if id != 0 && id != chat_id && id != self.account.id
                    && !self.saved_authors.contains_key(&id) {
                    sources.entry(id).or_insert(message.id);
                }
            }
        }
        if !sources.is_empty() {
            for chat in self.chats.iter().chain(&self.archived_chats) {
                sources.remove(&chat.id);
            }
        }
        sources
    }

    pub(crate) fn request_saved_authors(&self, chat_id: i64, messages: &[Message]) {
        let sources = self.saved_author_sources(chat_id, messages);
        if !sources.is_empty() {
            self.send(Command::LoadForwardAuthors {
                account_id: self.account.id,
                generation: self.auth_generation,
                chat_id,
                sources,
            });
        }
    }

    pub fn avatar_for(&self, chat_id: i64) -> Option<&egui::TextureHandle> {
        let source = self.direct_channels.get(&chat_id).map_or(chat_id, |channel| channel.id);
        self.avatars.get(&source)
    }

    pub(crate) fn set_dialog_avatar_viewport(&mut self, visible: std::ops::Range<usize>) {
        if !self.in_archive_window() { self.dialog_avatar_viewport.clear(); }
        self.dialog_avatar_viewport.extend(self.visible_chats[visible].iter().map(|id| {
            self.direct_channels.get(id).map_or(*id, |channel| channel.id)
        }));
    }

    pub fn chat_display_title<'a>(&'a self, chat: &'a Chat) -> &'a str {
        if chat.marks.inaccessible { return "Удалённый аккаунт"; }
        self.direct_channels.get(&chat.id).map_or(&chat.title, |channel| &channel.title)
    }

    pub(crate) fn linked_channel(&self, chat:i64) -> Option<&crate::telegram::LinkedChannel> {
        self.direct_channels.get(&chat)
    }

    pub fn direct_channel_admin(&self, chat: i64) -> Option<bool> {
        self.direct_channels.get(&chat)?.manage_direct
    }

    pub(crate) fn managed_direct_inbox(&self, broadcast: i64) -> Option<i64> {
        self.direct_channels.iter().find_map(|(id, channel)| {
            (channel.id == broadcast && channel.manage_direct == Some(true)).then_some(*id)
        })
    }

    pub fn request_avatar(&self, chat_id: i64) {
        if chat_id == crate::model::ARCHIVE_ROW_ID
            || self.ayu.streamer_mode
            || self.avatar_for(chat_id).is_some()
            || self.worker.is_none()
            || (self.loading_chats && self.filter_dialogs.is_empty())
        {
            return;
        }
        let mut retry = self.avatar_retry_after.borrow_mut();
        if retry.get(&chat_id).is_some_and(|deadline| Instant::now() < *deadline) {
            return;
        }
        retry.remove(&chat_id);
        if self.avatar_requests.borrow_mut().insert(chat_id) {
            self.send(Command::LoadAvatar { chat_id });
        }
    }

    pub fn trim_media(&mut self) {
        while self.media_bytes > MAX_MEDIA_BYTES {
            let Some(index) = self
                .media_lru
                .iter()
                .position(|key| !self.visible_media.contains(key))
            else {
                break;
            };
            let Some(key) = self.media_lru.remove(index) else {
                break;
            };
            if let Some(content) = self.media_content.remove(&key) {
                self.media_bytes = self.media_bytes.saturating_sub(content.byte_size());
            }
        }
        while self.avatar_order.len() > MAX_AVATARS {
            let Some(index) = self.avatar_order.iter().position(|id| !self.dialog_avatar_viewport.contains(id)) else {
                break;
            };
            if let Some(chat_id) = self.avatar_order.remove(index) {
                self.avatars.remove(&chat_id);
            }
        }
    }

    fn trim_inactive_media(&mut self) {
        let selected = self.selected_chat;
        let other_chats: Vec<_> = self.chat_windows.other_chats().collect();
        let mut inactive_bytes: usize = self.media_content.iter()
            .filter(|((chat, _), _)| Some(*chat) != selected && !other_chats.contains(chat))
            .map(|(_, content)| content.byte_size())
            .sum();
        if inactive_bytes <= MAX_INACTIVE_MEDIA_BYTES {
            return;
        }
        self.media_lru.retain(|key| {
            if inactive_bytes <= MAX_INACTIVE_MEDIA_BYTES || Some(key.0) == selected || other_chats.contains(&key.0) {
                return true;
            }
            if let Some(content) = self.media_content.remove(key) {
                let bytes = content.byte_size();
                inactive_bytes = inactive_bytes.saturating_sub(bytes);
                self.media_bytes = self.media_bytes.saturating_sub(bytes);
            }
            self.visible_media.remove(key);
            false
        });
    }

    fn clear_account_data(&mut self) {
        self.chat_windows = Default::default();
        ui::media_view::close(self);
        self.storage_ui.close();
        self.downloads=None;
        self.accounts.downloads.clear();
        self.direct_topics = Default::default();
        self.direct_topic_drafts.clear();
        self.direct_formatting.clear();
        self.history_menu = Default::default();
        self.export_panel = None;
        self.store_settings = Default::default();
        self.dialog_albums = Default::default();
        self.direct_previews = Default::default();
        self.forum_previews.clear();
        self.pending_dialog_refresh = None;
        self.forum = Default::default();
        self.forum_drafts.clear();
        self.channel_tools = Default::default();
        self.channel_settings = Default::default();
        self.pending_open_peer = None;
        self.peer_info = Default::default();
        self.profile_side = Default::default();
        self.directory = Default::default();
        self.translation = Default::default();
        self.emoji_panel = Default::default();
        self.emoji_sets.leave();
        ui::desktop_themes::reset_session(self);
        self.draft_pages=Default::default();
        self.scheduled_cache=Default::default();
        self.scheduled=Default::default();
        self.pending_schedule=None;
        self.wallpapers.clear_gallery();
        crate::ui::stories::close(self);
        self.story_view.expanded = false;
        self.account = Account::default();
        self.peer_qr=None;
        self.profile_bitmap=None;
        self.qr_palettes.clear();
        self.suggestion = Default::default();
        self.profile = None;
        self.profile_loading = false;
        self.settings_account_from_menu = false;
        self.chats.clear();
        self.archived_chats.clear();
        self.filters = vec![ChatFilter::default_filter()];
        self.filter_dialogs.clear();
        self.folder_peers.clear();
        self.pending_notify.clear();
        self.dialog_quick_pending.clear();
        self.default_channel_silent = false;
        self.default_channel_mute_until = 0;
        self.default_group_mute_until = 0;
        self.default_user_mute_until = 0;
        self.active_filter_id = ALL_CHATS_FILTER_ID;
        self.filter_revision = 0;
        self.folder_editor = Default::default();
        self.ayu_filter_ui.sharing.clear();
        self.privacy = Default::default();
        self.privacy_overview = Default::default();
        self.archive_preferences = Default::default();
        self.archive_panel = Default::default();
        self.name_color = Default::default();
        self.name_color_request = None;
        self.saved = Default::default();
        self.favorite_reaction = None;
        self.notifications = Default::default();
        self.notification_settings = Default::default();
        self.alerts = Default::default();
        self.devices = Default::default();
        self.profile_editor = Default::default();
        self.filter_tags_enabled = false;
        self.folder_options = Default::default();
        self.folder_actions = Default::default();
        self.top_peers.clear();
        self.recent_peers = Default::default();

        self.stories.clear();
        self.story_candidates.clear();
        self.story_requests.get_mut().clear();
        self.story_feeds_loaded = false;
        self.refresh_story_counts();
        self.show_archive = false;
        self.visible_chats.clear();
        self.search.clear();
        self.global_search = Default::default();
        self.call_log = Default::default();
        self.calls = Default::default();
        self.pending_search_context = None;
        self.reply_returns.clear();
        self.chat_search.clear();
        self.chat_search_active = false;
        self.histories.clear();
        self.avatars.clear();
        self.saved_authors.clear();
        self.avatar_order.clear();
        self.dialog_avatar_viewport.clear();
        self.avatar_requests.get_mut().clear();
        self.avatar_retry_after.get_mut().clear();
        self.direct_channels.clear();
        self.folder_unread_cache.clear();
        self.archive_unread = FolderUnread::default();
        self.stale_main_dialogs.clear();
        self.dialog_page_retry_after = None;
        self.fallback_avatars.clear();
        self.fallback_avatar_order.clear();
        self.media_content.clear();
        #[cfg(windows)]
        self.autoplay.clear();
        self.media_lru.clear();
        self.media_bytes = 0;
        self.visible_media.clear();
        self.loading_media.clear();
        self.failed_media.clear();
        self.drafts.clear();
        self.composer_emoji.clear();
        self.field_editor = Default::default();
        self.before_edit = None;
        self.reply_data=None;
        self.quote_options=None;
        self.quote_limit=crate::telegram::reply::DEFAULT_LIMIT;
        self.article_limits=Default::default();
        self.articles=Default::default();
        self.compose_message = None;
        self.forwarding = Default::default();
        self.attachments = Default::default();
        self.delete_candidate = None;
        self.revoke_limits=Default::default();
        self.call_dialog=Default::default();
        self.pending_message_actions.clear();
        self.reply_previews.clear();
        self.reply_retries.clear();
        self.loading_replies.clear();
        self.selected_chat = None;
        self.loading_chats = false;
        self.has_more_chats = true;
        self.loading_messages.clear();
        self.loading_older.clear();
        self.loading_newer.clear();
        self.history_requests.clear();
        self.history_refreshes.clear();
        self.sending.clear();
        self.pending_media_send = None;
        self.voice = Default::default();
        self.notes = Default::default();
        self.signing_out = false;
        self.filter_dirty = true;
    }

    fn can_archive_chat(&self, chat_id: i64) -> bool {
        let bot = self
            .chats
            .iter()
            .chain(&self.archived_chats)
            .any(|chat| chat.id == chat_id && chat.bot);
        !bot || self.ayu.save_for_bots
    }

    pub(crate) fn insert_message(&mut self, chat_id: i64, mut message: Message) {
        if message.is_service && message.invoice.is_some()
            && let Some(reply) = &message.reply_to
            && reply.peer_id.is_none_or(|peer|peer==chat_id)
            && let Some(original) = self.visible_history_mut(chat_id)
                .and_then(|h|h.messages.iter_mut().find(|m|m.id==reply.message_id)) {
            crate::telegram::store_settings::bot_payments::Invoice::mark_paid(original, message.id);
        }
        self.request_saved_authors(chat_id, std::slice::from_ref(&message));
        message.reactions.set_self_peer_id(self.account.id);
        self.pending_message_actions.remove(&(chat_id, message.id));
        let old = self
            .histories
            .get(&chat_id)
            .and_then(|history| history.messages.iter().find(|item| item.id == message.id))
            .cloned();
        self.capture_revision(chat_id, old.as_ref(), &message);
        self.channel_tools.pins.edited(chat_id, &message);
        if self.discussion(chat_id).is_some()
            && let Some(thread) = self.channel_tools.discussion.as_mut()
            && thread.update(message.clone())
        {
            let (source, count) = (thread.source, thread.count);
            ui::channel_tools::discussion::update_count(self, source, count);
        }
        if self.forum.in_topics(chat_id)
            && self.forum.topic_id(chat_id) != Some(message.forum_topic_id.unwrap_or(crate::telegram::forum::GENERAL))
        {
            return;
        }
        if self.direct_topics.chat == Some(chat_id)
            && let Some(topic) = self.direct_topics.selected
            && message.topic_peer_id != Some(topic)
        {
            return;
        }
        if let Some(ref old) = old {
            if old.local_deleted {
                return;
            }
            if let Some(media) = &mut message.media {
                media.archived |= old
                    .media
                    .as_ref()
                    .is_some_and(|old_media| old_media.archived);
            }
            if old.preview_media_id() != message.preview_media_id() {
                self.invalidate_media(chat_id, [message.id]);
            }
        }
        if old.is_none() && (message.outgoing || chat_id==self.account.id) && !message.is_service {
            ui::wallpapers::rotation::sent(self,chat_id);
        }
        let removed = self.histories.entry(chat_id).or_default().push(message);
        self.invalidate_media(chat_id, removed);
    }

    pub fn clear_local_deleted(&mut self, chat_id: i64) {
        if let Some(local) = &self.local_history {
            local.clear_deleted(self.account.id, chat_id);
        }
    }

    fn handle_local_history_event(&mut self, event: crate::ayu::database::LocalHistoryEvent) {
        match event {
            crate::ayu::database::LocalHistoryEvent::EditsImported { account_id, counts } => {
                if account_id != self.account.id { return; }
                match counts {
                    Ok(counts) => {
                        self.invalidate_imported_edits();
                        self.status_notice = Some((format!(
                            "История правок. Добавлено {}, пропущено {}", counts.added, counts.skipped
                        ), Instant::now()));
                    }
                    Err(()) => {
                        self.status_notice = None;
                        self.global_error = Some("Не удалось перенести историю. Выберите доступный файл ayudata.db из папки tdata AyuGram.".into());
                    }
                }
            }
            crate::ayu::database::LocalHistoryEvent::DeletedCleared { account_id, chat_id } => {
                if account_id != self.account.id { return; }
                if let Some(history) = self.histories.get_mut(&chat_id) {
                    let removed: Vec<_> = history.messages.iter().filter(|m| m.local_deleted).map(|m| m.id).collect();
                    history.messages.retain(|m| !m.local_deleted);
                    for id in &removed {
                        history.ids.remove(id);
                        history.archived.remove(id);
                    }
                    // A retained post may still be the visible list preview.
                    // Clearing local copies must also clear that text offline.
                    if let Some(row) = self.chats.iter_mut().chain(&mut self.archived_chats)
                        .find(|row| row.id == chat_id && removed.contains(&row.top_message))
                    {
                        row.preview.clear();
                        row.preview_sender = None;
                        row.preview_sender_id = None;
                        row.preview_style = Default::default();
                        row.preview_thumbnail = None;
                        self.queue_dialog_refresh([chat_id]);
                    }
                    self.invalidate_media(chat_id, removed);
                }
                self.status_notice = Some(("Локальная копия удалённых сообщений очищена".into(), Instant::now()));
            }
            crate::ayu::database::LocalHistoryEvent::Loaded {
                account_id,
                chat_id,
                messages,
                revisions,
            } => {
                if account_id != self.account.id || self.direct_topics.peer(chat_id, None).is_some()
                    || self.forum.in_topics(chat_id)
                {
                    return;
                }
                let messages = if self.ayu.save_deleted_messages {
                    messages
                } else {
                    Vec::new()
                };
                let revisions = if self.ayu.save_messages_history && self.can_archive_chat(chat_id) {
                    revisions
                } else {
                    Vec::new()
                };
                self.histories
                    .entry(chat_id)
                    .or_default()
                    .insert_archived(messages, revisions);
            }
            crate::ayu::database::LocalHistoryEvent::Filters(result) => {
                self.ayu_filter_ui.saved(result, &mut self.ayu_filters)
            }
            crate::ayu::database::LocalHistoryEvent::Error(error) => {
                self.global_error = Some(error);
            }
        }
    }

    fn handle_event(&mut self, event: Event) {
        self.handle_session_event(event, !self.passcode.locked());
    }

    fn handle_session_event(&mut self, event: Event, active: bool) {
        if matches!(event, Event::LiveHistoryGap(None)) {
            self.for_each_child(|app| app.apply_session_event(Event::LiveHistoryGap(None), active));
        }
        if let Event::MessagesDeleted { chat_id, ids } = &event {
            self.clear_removed_media(*chat_id, ids);
        }
        // Refresh the contacts and the dialog filters even if the profile
        // that submitted the request has since been closed or moved.
        if let Event::PeerProfilePage {account, chat, result:Ok(page), ..} = &event
            && self.account.id == *account {
            use crate::telegram::peer_info::{Page,contact::Applied};
            if matches!(page,Page::ContactAdded(..)|Page::ContactChanged(Applied::Deleted)) {
                if let Some(row) = self.filter_dialogs.get_mut(chat) {
                    row.class = if matches!(page,Page::ContactAdded(..)) {
                        crate::telegram::filters::PeerClass::Contact
                    } else {
                        crate::telegram::filters::PeerClass::NonContact
                    };
                    self.filter_dirty = true;
                }
                self.queue_dialog_refresh([*chat]);
                ui::directory::refresh_contacts(self);
            }
            if matches!(page,Page::ContactChanged(Applied::PersonalPhoto|Applied::ResetPhoto)){
                ui::peer_info::picture_changed(self,*chat,false);
            }
        }
        self.update_direct_windows(&event, active);
        if let Some(index) = self.window_for_event(&event) {
            self.with_chat_window(index, |app, _| app.apply_session_event(event, active));
        } else {
            self.apply_session_event(event, active);
        }
    }

    fn apply_session_event(&mut self, event: Event, active: bool) {
        // A modal profile and the third column can be showing the same
        // peer and waiting for different pages at the same time.
        if self.profile_side.owns(&event) {
            ui::peer_info::side_event(self,event);
            return;
        }
        match event {
            Event::Scheduled(reply)=>ui::chats::scheduled::receive(self,reply),
            Event::ScheduledChanged(target)=>ui::chats::scheduled::invalidate(self,target),
            Event::Extra(account, reply) => {
                if self.account.id == account { ui::extras::receive(self, reply); }
            }
            Event::ReactionCatalog { account, generation, catalog } => {
                if (account, generation) == (self.account.id, self.auth_generation) {
                    self.reaction_catalog = catalog.ordered;
                    self.emoji_panel.favorites.active = catalog.active;
                    self.emoji_panel.favorites.animations = catalog.animations;
                }
            }
            Event::TagsChanged(account)=>if account==self.account.id{self.load_saved_tags(None);},
            Event::SavedTags{account,generation,token,result}=>{
                if account==self.account.id && generation==self.auth_generation{
                    match result{
                        Ok(update) if self.tag_request==token=>self.saved_tags.apply(update),
                        Err(error)=>self.global_error=Some(error),
                        _=>{}
                    }
                }
            }
            Event::ArticleLimits{account,limits}=>if account==self.account.id{self.article_limits=limits;},
            Event::ReactionLimits{account,unique,stars}=>if account==self.account.id{
                self.channel_tools.default_reaction_limit=unique;
                self.channel_tools.paid.set_maximum(stars);
            },
            Event::QuoteLimit{account,limit}=>if account==self.account.id {self.quote_limit=limit;},
            Event::ComposerEmojiCatalog {account,generation,revision,packs,dictionaries}=>{
                if (account,generation)==(self.account.id,self.auth_generation){
                    self.emoji_panel.catalog_response(revision,packs,dictionaries);
                }
            }
            Event::ComposerEmojiSearch {account,generation,query,result}=>{
                if (account,generation)==(self.account.id,self.auth_generation){
                    self.channel_settings.reaction_search(&query, &result);
                    self.emoji_panel.set_search(query,result);
                }
            }
            Event::CopyMessageLink(link) => {
                self.context.copy_text(link);
                self.status_notice = Some(("Ссылка скопирована".into(), Instant::now()));
            }
            Event::Spoken { account,generation,reply } => {
                if (account,generation)==(self.account.id,self.auth_generation) {
                    ui::voice::notes::receive(self,reply);
                }
            }
            Event::MessageReport { token, result } => ui::message_report::receive(self, token, result),
            Event::DirectTextAccepted { chat, scheduled } => {
                if scheduled{ui::chats::scheduled::modified(self,chat);}
                self.sending.remove(&chat);
                if self.compose_message.as_ref().is_some_and(|(id, _, _)| *id == chat) {
                    self.cancel_compose();
                }
                if !scheduled && self.selected_chat == Some(chat) { self.refresh_chat(chat); }
            }
            Event::DirectResult { account, generation, token, target, result } => {
                if account == self.account.id && generation == self.auth_generation {
                    self.receive_direct_result(token, target, result);
                }
            }
            Event::DirectCount { chat, token, count, read } => {
                if self.history_requests.get(&(chat, HistoryDirection::Initial)) == Some(&token)
                    && self.direct_topics.chat == Some(chat)
                    && let Some(topic) = self.direct_topics.selected
                {
                    self.direct_topics.messages = Some(count);
                    if let Some(row) = self.direct_topics.rows.iter_mut().find(|row| row.id == topic)
                        && read.is_some_and(|id| id >= row.top_message) && row.unread
                    {
                        row.unread = false;
                        self.direct_previews.invalidate(chat);
                        self.queue_dialog_refresh([chat]);
                    }
                }
            }
            Event::DirectTopics { chat, token, result } if self.forwarding.awaiting(chat,token)=>self.forwarding.direct(result),
            Event::DirectTopics { chat, token, result } => {
                if self.direct_previews.awaiting(chat, token) {
                    self.direct_previews.apply(chat, token, result);
                } else {
                    self.direct_topics.apply(chat, token, result);
                }
            }
            Event::Forum { chat, token, result } if self.forwarding.awaiting(chat,token)=>self.forwarding.forum(result),
            Event::Forum { chat, token, result } => self.apply_forum(chat, token, result),
            Event::ForumCount { chat, token, count } => {
                if self.forum.topic_id(chat).is_some()
                    && self.history_requests.get(&(chat, HistoryDirection::Initial)) == Some(&token)
                {
                    self.forum.count = Some(count);
                }
            }
            Event::HistoryMenu { chat, token, result } => ui::history_menu::receive(self, chat, token, result),
            Event::ChannelTools { chat, token, result } => ui::channel_tools::receive(self, chat, token, result),
            Event::PinnedMessagesChanged { chat, messages, pinned } => {
                if let Some(history) = self.histories.get_mut(&chat) {
                    for message in &mut history.messages {
                        if messages.contains(&message.id) { message.pinned = pinned; }
                    }
                }
                ui::channel_tools::invalidate_details(self, chat);
            }
            Event::ChatAppearanceChanged(chat) => self
                .history_menu
                .appearance
                .invalidate(chat, self.selected_chat == Some(chat)),
            Event::Translation(reply) => crate::ui::translation::receive(self, reply),
            Event::PeerInfo {
                account,
                chat,
                token,
                result,
            } => {
                if self.account.id == account
                    && self.peer_info.chat == Some(chat)
                    && self.peer_info.token == token
                {
                    ui::peer_info::receive_info(self, chat, result);
                }
            }
            Event::RevenueStatus { account, generation, chat, status } => {
                ui::peer_info::revenue_status(self, account, generation, chat, status);
            }
            Event::PeerProfilePage { account, chat, token, result } => {
                if self.account.id==account && chat==account && self.extras.music.owns_save(token){
                    if let Some(text)=self.extras.music.save_result(token,result){
                        self.status_notice=Some((text,Instant::now()));
                    }
                }else if self.account.id==account && self.voice.page(chat,token){
                    ui::voice::player::page(self,result);
                }else if self.account.id==account && self.extras.music.owns_page(chat,token){
                    if let Err(message)=self.extras.music.page(result){
                        self.status_notice=Some((message,Instant::now()));
                    }
                }else if self.account.id == account && self.peer_info.chat == Some(chat) {
                    self.peer_info.receive_page(token, result);
                }
            }
            Event::Directory {
                account,
                token,
                result,
            } => crate::ui::directory::receive(self, account, token, result),
            Event::DialogAlbum { account, generation, key, token, preview } => {
                if self.account.id == account && self.auth_generation == generation {
                    self.dialog_albums.receive(key, token, preview);
                }
            }
            Event::ForumPreview {
                account,
                generation,
                chat,
                token,
                topics,
            } => {
                if self.account.id == account
                    && self.auth_generation == generation
                {
                    self.received_forum_preview(chat, token, topics);
                }
            }
            Event::OpenPeer {
                account,
                generation,
                token,
                result,
            } => {
                if self.account.id == account
                    && self.auth_generation == generation
                    && let Some((pending, destination)) = self.pending_open_peer
                    && pending == token
                {
                    self.pending_open_peer = None;
                    match result {
                        Ok(peer) => {
                            let title = match &peer {
                                Peer::User(user) => user.full_name(),
                                peer => peer.name().unwrap_or_default().to_owned(),
                            };
                            let discovered = crate::telegram::discovery_chat(&peer, title);
                            let chat = self.chats.iter().chain(&self.archived_chats)
                                .find(|chat| chat.id == discovered.id)
                                .cloned().unwrap_or(discovered);
                            self.follow_peer_link(chat, destination);
                        }
                        #[cfg(windows)]
                        Err(_) if destination==crate::telegram::directory::Destination::Restore=>{}
                        Err(error) => self.status_notice = Some((error, Instant::now())),
                    }
                }
            }
            Event::StoreSettings {
                account,
                generation,
                token,
                query,
                result,
            } => {
                if account == self.account.id && generation == self.auth_generation {
                    self.store_settings.receive(query, token, result);
                }
            }
            Event::Connecting(monitor) => {
                self.for_each_child(|app| app.channel_tools.connection_started());
                self.channel_tools.connection_started();
                self.network.monitor=monitor;
                self.store_settings = Default::default();
                self.dialog_albums = Default::default();
                self.direct_previews = Default::default();
                self.forum_previews.clear();
                self.pending_dialog_refresh = None;
                self.pending_open_peer = None;
                self.peer_info = Default::default();
                self.directory = Default::default();
                self.translation = Default::default();
                // Each new Telegram connection starts its authentication generation at zero.
                self.auth_generation = 0;
                self.reported_activity=None;
                self.own_presence=None;
                self.suggestion.busy = false;
                self.suggestion.dismissing = false;
                self.pending_notify.clear();
                self.dialog_quick_pending.clear();
                self.connecting = true;
                self.connection_failed = false;
                self.login.pending = false;
                self.login.error = None;
                self.login.qr_payload = None;
                self.login.qr_texture = None;
                self.loading_media.clear();
                self.failed_media.clear();
                self.loading_messages.clear();
                self.loading_older.clear();
                self.loading_newer.clear();
                self.history_requests.clear();
                self.history_refreshes.clear();
                self.sending.clear();
                self.pending_message_actions.clear();
                self.loading_replies.clear();
                self.reply_retries.clear();
                for history in self.histories.values_mut() {
                    for message in &mut history.messages {
                        message.reactions.set_sending(false);
                    }
                }
            }
            Event::Tone {account,generation,reply} => {
                if self.account.id==account && self.auth_generation==generation {
                    crate::ui::settings_notifications::tone_reply(self,reply);
                }
            }
            Event::TonesInvalidated => {
                self.notification_settings.invalidate_tones();
                self.alerts.invalidate_tones();
            }
            Event::NotifyExceptions {account,generation,category,result} => {
                if self.account.id==account && self.auth_generation==generation {
                    self.notification_settings.receive_exceptions(category,result,
                        self.chats.iter().chain(&self.archived_chats),&self.filter_dialogs);
                }
            }
            Event::NotifySettingsChanged {
                chat_id,
                silent,
                mute_until,
                tone,
            } => {
                if let Some(id) = chat_id {
                    let chat=self.chats.iter().chain(&self.archived_chats).find(|c|c.id==id);
                    // RPC replies also arrive through the update stream. A deleted or
                    // forbidden dialog must not reappear after a filtered snapshot.
                    let visible=self.filter_dialogs.get(&id).is_none_or(|d|d.notification_exception);
                    self.notification_settings.push_peer(id,chat,mute_until.filter(|_|visible),tone);
                    if let Some(info)=self.profile_notify_mut(id){
                        info.until=mute_until;
                        info.tone=tone;
                    }
                    if let Some(d) = self.filter_dialogs.get_mut(&id) {
                        d.silent_posts = silent;
                        d.mute_until = mute_until;
                        d.tone = tone;
                        d.muted = mute_until
                            .is_some_and(|end| i64::from(end) > chrono::Utc::now().timestamp());
                    }
                } else {
                    self.default_channel_silent = silent.unwrap_or(false);
                    self.default_channel_mute_until = mute_until.unwrap_or(0);
                }
                self.filter_dirty = true;
            }
            Event::DialogQuick(req, result) => {
                crate::ui::dialog_quick::completed(self, req, result)
            }
            Event::ChannelNotifyResult {
                chat_id,
                change,
                result,
            } => {
                self.pending_notify.remove(&chat_id);
                if result.is_ok() && let Some(info)=self.profile_notify_mut(chat_id){info.apply(change);}
                let chat=self.chats.iter().chain(&self.archived_chats).find(|c|c.id==chat_id);
                if let Some(next)=self.notification_settings.change_finished(chat_id,chat,change,result.is_ok())
                    && !self.change_exception(next,ChannelNotifyChange::Reset){
                    self.notification_settings.stop_resets();
                }
                match result {
                    Ok(()) => {
                        if let Some(dialog) = self.filter_dialogs.get_mut(&chat_id) {
                            match change {
                                ChannelNotifyChange::SilentPosts(value) => {
                                    dialog.silent_posts = Some(value)
                                }
                                ChannelNotifyChange::Muted(value) => {
                                    dialog.mute_until = Some(if value { i32::MAX } else { 0 })
                                }
                                ChannelNotifyChange::MutedUntil(until) => dialog.mute_until = Some(until),
                                ChannelNotifyChange::Sound(tone) => dialog.tone = Some(tone),
                                ChannelNotifyChange::Reset => {
                                    dialog.silent_posts=None;
                                    dialog.mute_until=None;
                                    dialog.tone=None;
                                }
                            }
                        }
                        self.filter_dirty = true;
                    }
                    Err(error) => self.global_error = Some(error),
                }
            }
            Event::LoginCountries { countries, nearest } => {
                self.login.phone_input.refresh(countries, nearest);
            }
            Event::LoginPasskeys(enabled) => {
                if self.screen == Screen::Login {
                    self.login.passkeys_enabled = enabled;
                }
            }
            Event::PasskeyDismissed { generation, error } => {
                if self.screen == Screen::Login && self.login.step == LoginStep::Qr
                    && self.login.pending && generation == self.auth_generation {
                    self.start_qr();
                    if error.is_some() { self.login.error = error; }
                }
            }
            Event::NeedPhone => {
                self.login.passkeys_enabled = false;
                self.accounts.session_ended = true;
                let open_qr = self.connecting && self.login.step == LoginStep::Qr;
                self.clear_account_data();
                self.screen = Screen::Login;
                self.login.step = LoginStep::Phone;
                self.login.pending = false;
                self.login.qr_payload = None;
                self.login.qr_texture = None;
                self.connecting = false;
                if open_qr {
                    self.start_qr();
                }
            }
            Event::QrCode {
                payload,
                generation,
            } => {
                if generation != self.auth_generation || self.login.step != LoginStep::Qr {
                    return;
                }
                if self.login.qr_payload.as_deref() != Some(payload.as_str()) {
                    self.login.qr_payload = Some(payload);
                    self.login.qr_texture = None;
                }
            }
            Event::CodeSent {
                generation,
                code_type,
                length,
                timeout,
            } => {
                if generation != self.auth_generation {
                    return;
                }
                self.login.step = LoginStep::Code;
                self.login.pending = false;
                self.login.code.clear();
                self.login.code_type = Some(code_type);
                self.login.email_pattern = None;
                self.login.code_length = length
                    .map(|length| length.clamp(1, 6) as usize)
                    .unwrap_or(5);
                self.login.code_timeout = timeout;
                self.login.error = None;
            }
            Event::EmailSetupRequired { generation } => {
                if generation != self.auth_generation {
                    return;
                }
                self.login.step = LoginStep::Email;
                self.login.pending = false;
                self.login.error = None;
            }
            Event::EmailCodeSent {
                generation,
                pattern,
                length,
            } => {
                if generation != self.auth_generation {
                    return;
                }
                self.login.step = LoginStep::EmailCode;
                self.login.pending = false;
                self.login.code.clear();
                self.login.code_length = length.clamp(1, 6) as usize;
                self.login.email_pattern = Some(pattern);
                self.login.error = None;
            }
            Event::RecoverySent {
                pattern,
                generation,
            } => {
                if generation != self.auth_generation {
                    return;
                }
                self.login.step = LoginStep::Recovery;
                self.login.pending = false;
                self.login.recovery_email_pattern = Some(pattern);
                self.login.recovery_code.clear();
                self.login.error = None;
            }
            Event::SignUpRequired { terms, generation } => {
                if generation != self.auth_generation {
                    return;
                }
                self.login.step = LoginStep::SignUp;
                self.login.pending = false;
                self.login.signup_terms = terms;
                self.login.terms_accepted = false;
                self.login.error = None;
            }
            Event::PasswordRequired {
                hint,
                has_recovery,
                has_secure_values,
                generation,
            } => {
                if generation != self.auth_generation {
                    return;
                }
                self.login.step = LoginStep::Password;
                self.login.pending = false;
                self.login.password.clear();
                self.login.password_hint = hint;
                self.login.password_has_recovery = has_recovery;
                self.login.password_has_secure_values = has_secure_values;
                self.login.qr_payload = None;
                self.login.qr_texture = None;
            }
            Event::Ready {
                account,
                generation,
            } => {
                if generation != self.auth_generation {
                    return;
                }
                let account_changed = self.account.id != account.id;
                self.accounts.session_ended = false;
                self.account = account;
                self.reported_activity=None;
                self.own_presence=None;
                if account_changed {
                    ui::media_view::close(self);
                    self.storage_ui.close();
                    self.downloads=self.session_path().map(|session|crate::storage::downloads::Manager::new(session,self.account.id));
                } else {
                    ui::media_view::reconnect(self);
                }
                self.profile = None;
                self.profile_loading = false;
                self.avatar_requests.get_mut().clear();
                self.avatar_retry_after.get_mut().clear();
                self.saved_authors.clear();
                self.request_cached_saved_authors();
                if account_changed {
                    self.folder_editor = Default::default();
                    self.profile_editor = Default::default();
                    self.devices = Default::default();
                    self.notifications = Default::default();
                    self.notification_settings = Default::default();
                    self.alerts = Default::default();
                    self.privacy = Default::default();
                    self.privacy_overview = Default::default();
                    self.favorite_reaction = None;
                    self.show_menu = false;
                    self.show_settings = false;
                    self.settings_account_from_menu = false;
                }
                self.alerts.connected();
                if self.login.intro_settings {
                    self.language.close();
                    self.power.close();
                    self.connection_ui=None;
                    self.login.intro_settings=false;
                }
                self.screen = Screen::Main;
                if account_changed {
                    self.ayu_filters.set_blocked([]);
                    self.extras = Default::default();
                }
                ui::settings_privacy::Overview::load_blocked_for_filters(self);
                if !self.ayu.streamer_mode {
                    self.check_phone_suggestion(false);
                }
                if account_changed {
                    self.name_color = Default::default();
                }
                self.name_color_request = None;
                self.request_name_color(None);
                self.send(Command::LoadChannelNotifyDefaults);
                self.send(Command::LoadFavoriteReaction {
                    account: self.account.id,
                    generation: self.auth_generation,
                });
                self.reaction_catalog.clear();
                self.emoji_panel.favorites = Default::default();
                self.saved_tags=Default::default();
                self.load_saved_tags(None);
                self.send(Command::LoadReactionCatalog);
                self.login.pending = false;
                self.login.error = None;
                self.login.password.clear();
                self.login.code.clear();
                self.login.qr_payload = None;
                self.login.qr_texture = None;
                self.connecting = false;
                self.watch_open_channel();
                self.loading_chats = true;
                self.has_more_chats = true;
                if !account_changed && let Some(chat) = self.selected_chat {
                    self.request_initial_history(chat);
                    self.sync_latest_history(chat, false, true);
                }
                if self.settings_page == ui::SettingsPage::Account && self.show_settings {
                    self.request_profile();
                }
            }
            Event::EmojiStatus { account, generation, result } => {
                if account == self.account.id && generation == self.auth_generation {
                    ui::emoji_panel::status::receive(self, result);
                }
            }
            Event::PeerPresence { account, generation, peer, presence } => {
                if account == self.account.id && generation == self.auth_generation {
                    if peer == account {
                        self.own_presence = Some(presence);
                        if let Some(info) = &mut self.profile { info.presence=presence; }
                    }
                    if let Some(chat) = self.chats.iter_mut().chain(&mut self.archived_chats)
                        .find(|c| c.id == peer && !c.bot)
                    {
                        chat.presence = Some(presence);
                    }
                    self.peer_info.update_presence(peer,presence);
                    self.profile_side.update_presence((account,generation),peer,presence);
                    self.chat_windows.update_presence((account,generation),peer,presence);
                    self.privacy.update_presence(peer, presence);
                }
            }
            Event::PeerEmojiStatus { account, generation, peer, status } => {
                if account == self.account.id && generation == self.auth_generation
                    && let Some(chat) = self.chats.iter_mut().chain(&mut self.archived_chats).find(|c| c.id == peer)
                {
                    chat.marks.status = status;
                }
            }
            Event::ProfilePhotoChanged { account, generation, result } => {
                if account == self.account.id && generation == self.auth_generation {
                    ui::media_view::profile::changed(self, result);
                }
            }
            Event::ProfileEdited {
                account,
                generation,
                result,
            } => {
                if generation != self.auth_generation || account != self.account.id {
                    return;
                }
                ui::settings_profile::complete(self, result);
            }
            Event::Websites { account,generation,action,result } => {
                if self.auth_generation==generation && self.account.id==account {
                    ui::settings_devices::receive_websites(self,action,result);
                }
            }
            Event::Devices {
                account,
                generation,
                result,
            } => {
                if generation == self.auth_generation && account == self.account.id {
                    self.devices.pending = false;
                    self.devices.loaded();
                    match result {
                        Ok(data) => {
                            self.devices.snapshot = Some(data);
                            self.devices.error = None;
                        }
                        Err(error) => self.devices.error = Some(error),
                    }
                }
            }
            Event::NotifyCategoryPush { category, values } => {
                let row = &mut self.notifications[category as usize];
                if !row.pending {
                    use crate::telegram::settings_notifications::Category;
                    match category{
                        Category::Private=>self.default_user_mute_until=values.until,
                        Category::Groups=>self.default_group_mute_until=values.until,
                        Category::Channels=>self.default_channel_mute_until=values.until,
                    }
                    self.filter_dirty=true;
                    row.values = Some(values);
                    row.error = None;
                }
            }
            Event::NotifyCategory {
                account,
                generation,
                category,
                result,
            } => {
                if generation == self.auth_generation && account == self.account.id {
                    let row = &mut self.notifications[category as usize];
                    row.pending = false;
                    match result {
                        Ok(values) => {
                            row.values = Some(values);
                            row.error = None;
                            use crate::telegram::settings_notifications::Category;
                            match category {
                                Category::Private => self.default_user_mute_until = values.until,
                                Category::Groups => self.default_group_mute_until = values.until,
                                Category::Channels => {
                                    self.default_channel_mute_until = values.until
                                }
                            };
                            self.filter_dirty = true;
                        }
                        Err(error) => row.error = Some(error),
                    }
                }
            }
            Event::NotifyExtra { account, generation, action, result } => {
                if generation == self.auth_generation && account == self.account.id {
                    self.notification_settings.apply(action, result);
                }
            }
            Event::RevokeLimits{account,generation,limits}=>{
                if account==self.account.id && generation==self.auth_generation{self.revoke_limits=limits;}
            }
            Event::FavoriteReactionSaved { account, generation, value, result } => {
                ui::emoji_panel::favorites::receive(self, account, generation, value, result);
            }
            Event::FavoriteReaction {
                account,
                generation,
                value,
            } => {
                if account == self.account.id && generation == self.auth_generation
                    && !self.emoji_panel.favorites.changed(account, generation) {
                    self.favorite_reaction = Some(value);
                }
            }
            Event::SavedPage {
                account,
                generation,
                id,
                result,
            } => {
                if account == self.account.id && generation == self.auth_generation {
                    if let Ok(crate::telegram::saved::Page::Sources { rows, .. }) = &result {
                        for row in rows {
                            if !self.avatars.contains_key(&row.id) {
                                self.avatar_requests.get_mut().remove(&row.id);
                            }
                        }
                    }
                    self.saved.apply(id, result);
                }
            }
            Event::NameColorLoaded {
                account,
                generation,
                id,
                result,
            } => {
                if account == self.account.id
                    && generation == self.auth_generation
                    && self.name_color_request == Some(id)
                {
                    self.name_color_request = None;
                    self.name_color.loaded(result);
                }
            }
            Event::NameColorSet {
                account,
                generation,
                id,
                result,
            } => {
                if account == self.account.id
                    && generation == self.auth_generation
                    && self.name_color_request == Some(id)
                {
                    self.name_color_request = None;
                    if let Ok(change)=&result
                        && change.status_changed()
                        && let Some(profile)=&mut self.profile
                    {
                        profile.emoji_status=change.status();
                    }
                    let saved=result.is_ok();
                    self.name_color.updated(result);
                    if saved {
                        self.request_name_color(None);
                        self.request_profile();
                    }
                }
            }
            Event::ArchivePreferences {
                account,
                generation,
                id,
                result,
            } => {
                if account == self.account.id && generation == self.auth_generation {
                    self.archive_preferences.receive(id, result);
                }
            }
            Event::Privacy {
                account,
                generation,
                id,
                key,
                result,
            } => {
                if account == self.account.id && generation == self.auth_generation {
                    if key == crate::telegram::settings_privacy::Key::Birthday
                        && let (Some(profile), Ok(snapshot)) = (&mut self.profile, &result)
                    {
                        profile.birthday_contacts_only =
                            Some(crate::telegram::profile::birthday_contacts_only(snapshot));
                    }
                    self.privacy.apply(id, key, result);
                }
            }
            Event::PeerBlocked { account,generation,target,blocked } => {
                if generation==self.auth_generation && account==self.account.id {
                    ui::settings_privacy::Overview::blocked_changed(self,target,blocked);
                }
            }
            Event::PrivacyOverview { account, generation, action, result } => {
                if generation == self.auth_generation && account == self.account.id {
                    use crate::telegram::settings_privacy::OverviewAction;
                    if matches!(action,OverviewAction::Blocked|OverviewAction::ChangeBlocked{..})
                        && ui::settings_privacy::Overview::refresh_stale_list(self) {
                        if let Err(error)=result {self.status_notice=Some((error,Instant::now()));}
                        return;
                    }
                    if let OverviewAction::ChangeBlocked{target,..}=action
                        && let Ok(crate::telegram::settings_privacy::OverviewValues::Blocked(rows))=&result{
                        ui::peer_info::blocked_updated(self,target,rows.iter().any(|row|row.id==target));
                    }
                    if let Ok(crate::telegram::settings_privacy::OverviewValues::Blocked(users)) = &result {
                        self.ayu_filters.set_blocked(users.iter().map(|user| user.id));
                    }
                    if let OverviewAction::RemoveTop(target) | OverviewAction::RemoveTopApp(target) = action {
                        match result {
                            Ok(crate::telegram::settings_privacy::OverviewValues::TopRemoved(id)) if id == target => {
                                if matches!(action,OverviewAction::RemoveTopApp(_)) {
                                    if self.global_search.request.as_ref().is_some_and(|req| req.scope==crate::telegram::search::Scope::Apps && req.query.is_empty()) {
                                        self.global_search.page.my_chats.retain(|&peer|peer!=id);
                                    }
                                } else {
                                    self.top_peers.retain(|entry| entry.chat_id != id);
                                }
                            }
                            Err(error) => self.status_notice = Some((error, Instant::now())),
                            _ => {}
                        }
                        return;
                    }
                    if let (OverviewAction::TopContacts(Some(false)), Err(error)) = (action, &result) {
                        self.status_notice = Some((error.clone(), Instant::now()));
                    }
                    if matches!(result,Ok(crate::telegram::settings_privacy::OverviewValues::TopContacts(false))){
                        self.top_peers.clear();
                    }
                    if let crate::telegram::settings_privacy::OverviewAction::DialogTtl{target, period}=action{
                        ui::settings_privacy::dialog_timer_result(self,target,period,result);
                    } else {
                        self.privacy_overview.apply(action, result);
                    }
                }
            }
            Event::PhoneSuggested { account, generation, result } => {
                if account == self.account.id && generation == self.auth_generation {
                    self.suggestion.busy = false;
                    match result {
                        Ok((visible, expires)) => {
                            self.suggestion.visible = visible;
                            self.suggestion.expires = i64::from(expires);
                        }
                        Err(error) if self.suggestion.dismissing => self.global_error = Some(error),
                        Err(_) => {}
                    }
                    self.suggestion.dismissing = false;
                }
            }
            Event::ProfileLoaded {
                mut profile,
                account_id,
                generation,
            } => {
                if generation != self.auth_generation || account_id != self.account.id {
                    return;
                }
                self.profile_loading = false;
                self.account.name = profile.name.clone();
                self.account.username = profile.username.clone();
                self.account.premium = profile.premium;
                if let Some(presence)=self.own_presence {profile.presence=presence;}
                self.profile = Some(profile);
            }
            Event::ProfileFailed {
                account_id,
                generation,
            } => {
                if generation != self.auth_generation || account_id != self.account.id {
                    return;
                }
                self.profile_loading = false;
            }
            Event::DialogDefaultMute { groups, until } => {
                if groups {
                    self.default_group_mute_until = until;
                } else {
                    self.default_user_mute_until = until;
                }
                self.filter_dirty = true;
            }
            Event::DialogUnread {
                chat_id,
                folder_id,
                mut count,
                mark,
                read_through,
            } => {
                if let Some(max_id)=read_through {
                    self.reconcile_inbox_receipt(chat_id, folder_id, max_id, &mut count);
                    // History::applyInboxReadUpdate ignores replies already covered
                    // by the local read position, including duplicate pushes.
                    if let Some(dialog) = self.filter_dialogs.get_mut(&chat_id) {
                        if max_id <= dialog.read_inbox_max_id {
                            return;
                        }
                        dialog.read_inbox_max_id = max_id;
                    }
                    self.alerts.read_through(chat_id,max_id);
                    self.update_topic_read(chat_id, None, max_id);
                } else if count==Some(0) {
                    self.alerts.read(chat_id);
                }
                if let Some(count) = count
                    && let Some(chat) = self
                        .chats
                        .iter_mut()
                        .chain(&mut self.archived_chats)
                        .find(|c| c.id == chat_id)
                {
                    chat.unread = count.max(0);
                }
                if let Some(dialog) = self.filter_dialogs.get_mut(&chat_id) {
                    if let Some(count) = count {
                        dialog.unread_count = count.max(0);
                    }
                    if let Some(mark) = mark {
                        dialog.unread_mark = mark;
                    }
                }
                self.filter_dirty = true;
            }
            Event::DialogPins { folder_id, pins } => {
                let chats = if folder_id == 1 {
                    &mut self.archived_chats
                } else {
                    &mut self.chats
                };
                for chat in chats {
                    chat.pin_order = pins.get(&chat.id).copied();
                    chat.pinned = chat.pin_order.is_some();
                }
                self.sort_chats();
            }
            Event::CachedDialogs { chats, filters } if self.loading_chats => {
                if self.filter_revision == 0 && let Some((filters, tags)) = filters {
                    self.filter_tags_enabled = self.folder_options.snapshot(tags);
                    self.filters = filters;
                    self.reconcile_active_filter();
                }
                let live: HashSet<_> = self.chats.iter().chain(&self.archived_chats).map(|chat| chat.id).collect();
                self.chats.extend(chats.into_iter().filter(|chat| !live.contains(&chat.id)));
                self.sort_chats();
            }
            Event::CachedDialogs { .. } => {}
            Event::DialogsLoaded {
                mut chats,
                filter_dialogs,
                append,
                has_more,
            } => {
                self.sync_history_from_dialogs(&chats);
                self.merge_dialog_fields(&mut chats, filter_dialogs);
                merge_main_page(
                    &mut self.chats,
                    &mut self.archived_chats,
                    &mut self.stale_main_dialogs,
                    chats,
                    append,
                    has_more,
                );
                self.loading_chats = false;
                self.dialog_page_retry_after = None;
                self.has_more_chats = has_more;
                self.load_folder_pages();
                self.sort_chats();
            }
            Event::MessagesLoaded {
                chat_id,
                mut messages,
                direction,
                has_more,
                request_id,
            } => {
                if self.history_requests.get(&(chat_id, direction)) != Some(&request_id) {
                    return;
                }
                self.history_requests.remove(&(chat_id, direction));
                let refresh = if direction == HistoryDirection::Initial {
                    self.history_refreshes.remove(&chat_id)
                } else {
                    None
                };
                match direction {
                    HistoryDirection::Initial => {
                        self.loading_messages.remove(&chat_id);
                    }
                    HistoryDirection::Older => {
                        self.loading_older.remove(&chat_id);
                    }
                    HistoryDirection::Newer => {
                        self.loading_newer.remove(&chat_id);
                    }
                }
                self.request_saved_authors(chat_id, &messages);
                for message in &mut messages {
                    message.reactions.set_self_peer_id(self.account.id);
                }
                if refresh.is_some() {
                    self.capture_refreshed_edits(chat_id, &messages);
                }
                let history = self.histories.entry(chat_id).or_default();
                let first_page = direction == HistoryDirection::Initial && !history.initialized;
                let removed = match direction {
                    HistoryDirection::Initial => if let Some(refresh) = refresh {
                        let removed = history.reconcile_latest(messages, has_more, refresh.newest_before_request);
                        let newest = history.newest_server_id();
                        if !refresh.quiet && self.selected_chat == Some(chat_id) {
                            self.context.data_mut(|data| data.insert_temp(egui::Id::unique(("history-to-bottom", chat_id)), true));
                        }
                        if newest > 0 && newest != refresh.newest_before_request {
                            self.send(Command::RefreshDialog(chat_id));
                        }
                        removed
                    } else {
                        history.insert_initial(messages, has_more)
                    },
                    HistoryDirection::Older => history.prepend(messages, has_more),
                    HistoryDirection::Newer => history.append(messages, has_more),
                };
                self.invalidate_media(chat_id, removed);
                if first_page && self.selected_chat == Some(chat_id) && self.forum.focus_message.is_none() {
                    self.context.data_mut(|data| data.insert_temp(egui::Id::unique(("history-to-bottom", chat_id)), true));
                }
                if direction == HistoryDirection::Initial && self.forum.topic_id(chat_id).is_some()
                    && let Some(message) = self.forum.focus_message.take()
                {
                    if let Some(history) = self.histories.get_mut(&chat_id) {
                        history.has_newer = true;
                    }
                    if self.message(chat_id, message).is_some() {
                        self.focus_search_message(chat_id, message);
                    }
                }
            }
            Event::HistoryUnchanged { chat_id, request_id } => {
                if self.history_requests.get(&(chat_id, HistoryDirection::Initial)) == Some(&request_id) {
                    self.history_requests.remove(&(chat_id, HistoryDirection::Initial));
                    self.history_refreshes.remove(&chat_id);
                    self.loading_messages.remove(&chat_id);
                }
            }
            Event::DialogJoined { generation, update } => {
                if generation == self.auth_generation {
                    self.apply_join_notice(update);
                }
            }
            Event::DialogPeerChanged { account, generation, chat_id } => {
                if (account, generation) == (self.account.id, self.auth_generation)
                    && self.filter_dialogs.contains_key(&chat_id)
                {
                    self.queue_dialog_refresh([chat_id]);
                }
            }
            Event::LiveHistoryGap(channel) => {
                if let Some(chat) = self.selected_chat.filter(|chat| channel.is_none_or(|id| id == *chat)) {
                    self.channel_tools.history_resumed(chat);
                    if self.forum.in_topics(chat) || self.direct_topics.peer(chat, None).is_some() {
                        if self.forum.topic_id(chat).is_some() || self.direct_topics.peer(chat, None).is_some() {
                            self.refresh_chat(chat);
                        } else {
                            self.forum.needs_refresh = true;
                        }
                    } else {
                        self.sync_latest_history(chat, false, true);
                    }
                } else if let Some(channel) = channel {
                    self.send(Command::RefreshDialog(channel));
                }
            }
            Event::TopicNotify { account, generation, chat, topic, request, values } => {
                if self.account.id == account && self.auth_generation == generation {
                    if self.alerts.set_topic(chat, topic, request, values)
                        && let Some(preview) = self.forum_previews.get_mut(&chat) {
                        preview.set_until(topic, values.until);
                        self.filter_dirty = true;
                    }
                }
            }
            Event::TopicRead { account, generation, chat, topic, max_id } => {
                if self.account.id != account || self.auth_generation != generation {
                    return;
                }
                self.alerts.read_topic(chat, topic, max_id);
                self.update_topic_read(chat, Some(topic), max_id);
            }
            Event::NotificationSlowMode{account,generation,chat,until}=>{
                if self.account.id==account && self.auth_generation==generation{self.alerts.slow(chat,until);}
            }
            Event::NotificationReply{data,result}=>{
                if data.account!=self.account.id||data.generation!=self.auth_generation{return;}
                match result{
                    Ok(message)=>{
                        self.alerts.sent(data.chat);
                        if let Some(msg)=message{self.insert_message(data.chat,msg);}
                        self.send(Command::RefreshDialog(data.chat));
                    }
                    Err(error) if !self.passcode.locked()&&!self.ayu.streamer_mode=>{
                        self.status_notice=Some((error,Instant::now()));
                        self.alerts.failed_reply(data);
                    }
                    Err(_)=>{}
                }
            }
            Event::LiveMessageWithoutPeer { chat_id, message,notification } => {
                crate::ui::notifications::enqueue(self,chat_id,None,&message,notification,active);
                self.insert_message(chat_id, message);
                self.send(Command::RefreshDialog(chat_id));
            }
            Event::MediaLoaded {
                chat_id,
                message_id,
                media_id,
                bytes,
                decoded,
                preview,
            } => {
                let key = (chat_id, message_id);
                if preview && !self.loading_media.contains(&key) {
                    return;
                }
                if !preview {
                    self.loading_media.remove(&key);
                    self.failed_media.remove(&key);
                }
                let current = self.message(chat_id, message_id);
                if current
                    .as_ref()
                    .and_then(|message| message.preview_media_id())
                    .or_else(|| {
                        (chat_id == self.account.id)
                            .then(|| self.saved.media_id(message_id))
                            .flatten()
                    })
                    .or_else(|| self.peer_info.media_id(chat_id, message_id))
                    .or_else(|| self.profile_side.media_id(chat_id, message_id))
                    .or_else(|| self.child_media_id(chat_id, message_id))
                    .or_else(|| self.reply_media_id(key))
                    != Some(media_id)
                {
                    return;
                }
                if !bytes.is_empty()
                    && let Some(message) = current
                    && !message.local_deleted
                    && self.can_archive_chat(chat_id)
                    && (self.ayu.save_deleted_messages || self.ayu.save_messages_history)
                    && let Some(local) = &self.local_history
                {
                    local.store_media(self.account.id, chat_id, message, bytes);
                }
                let backdrop = current.and_then(|m| m.media.as_ref())
                    .filter(|m| !m.round && m.geo.is_none() && m.ttl_seconds.is_none() && m.blurred_thumbnail.is_none()
                        && matches!(m.kind,crate::model::MediaKind::Photo | crate::model::MediaKind::Video | crate::model::MediaKind::Gif))
                    .and_then(|_| decoded.frames.first())
                    .and_then(ui::chats::media_frame::backdrop);
                self.invalidate_media(chat_id, [message_id]);
                if preview {
                    self.loading_media.insert(key);
                }
                if let Some(mut content) =
                    ui::media_content(&self.context, decoded, chat_id, message_id)
                {
                    if let Some(bg) = backdrop {
                        content.bytes = content.bytes.saturating_add(bg.as_raw().len());
                        content.backdrop = Some(bg);
                    }
                    self.media_bytes = self.media_bytes.saturating_add(content.byte_size());
                    self.media_content.insert(key, content);
                    if self.selected_chat == Some(chat_id) {
                        self.touch_media(key);
                    } else {
                        self.media_lru.push_back(key);
                        self.trim_inactive_media();
                    }
                    self.trim_media();
                } else if !preview {
                    self.failed_media.insert(key);
                }
            }
            Event::MediaFailed {
                chat_id,
                message_id,
                media_id,
                error,
            } => {
                let key = (chat_id, message_id);
                self.loading_media.remove(&key);
                let current = self
                    .histories
                    .get(&chat_id)
                    .and_then(|history| history.messages.iter().find(|item| item.id == message_id))
                    .and_then(|message| message.preview_media());
                if current.map(|media| media.id)
                    .or_else(|| self.peer_info.media_id(chat_id, message_id))
                    .or_else(|| self.profile_side.media_id(chat_id, message_id))
                    .or_else(|| self.child_media_id(chat_id, message_id))
                    .or_else(|| self.reply_media_id(key)) == Some(media_id)
                {
                    self.failed_media.insert(key);
                    tracing::debug!(chat_id, message_id, %error, "Could not load media preview");
                }
            }
            Event::AttachmentsFinished { target, scheduled, draft, result } => {
                ui::send_files::finished(self, target, scheduled, draft, result);
            }
            Event::TopPeersLoaded(entries) => {
                if self.privacy_overview.top!=Some(false){self.top_peers = entries;}
            }
            Event::GlobalSearchFinished { request_id, result } => {
                self.global_search.finish(request_id, result);
            }
            Event::GroupCallChanged{account,generation,change}=>{
                if self.account.id == account && self.auth_generation == generation {
                    self.for_each_child(|app| ui::calls::live::changed(app, &change));
                    ui::calls::live::changed(self, &change);
                }
            }
            Event::Call(owner,event) => {
                if self.account.id==owner {ui::calls::receive(self,&self.context.clone(),*event);}
            }
            Event::CallLogReply{request_id,result}=>{
                if self.forwarding.accepts_search(request_id){
                    self.forwarding.receive_search(result);
                }else if self.privacy_overview.accepts_blocked_search(request_id){
                    self.privacy_overview.receive_blocked_search(request_id,result);
                }else if self.privacy.accepts_search(request_id){self.privacy.receive_search(request_id,result);}
                else{ui::call_log::receive(self,request_id,result);}
            }
            Event::CallLogLoaded { request_id, result } => {
                self.call_log.receive(request_id, result);
            }
            Event::VoiceLoaded {
                chat_id,
                message_id,
                request_id,
                result,
            } => {
                if self.voice.pending != Some((chat_id, message_id, request_id)) {
                    return;
                }
                self.voice.pending = None;
                if !ui::voice::player::valid(self,(chat_id,message_id)) {
                    self.voice.stop_notes();
                    return;
                }
                let (speed,gain)=self.settings.music.voice_parameters();
                match result.and_then(|pcm| {
                    crate::media::voice::Playback::note(pcm, self.settings.audio.output.as_ref(),speed,gain)
                        .map_err(|error| error.to_string())
                }) {
                    Ok(playback) => {
                        self.voice.playing = Some(((chat_id, message_id), playback));
                        ui::voice::notes::listened(self,(chat_id,message_id));
                    }
                    Err(error) => self.voice_error(error),
                }
            }
            Event::SearchMessageContext {
                chat_id,
                message_id,
                request_id,
                result,
            } => {
                if self.pending_search_context != Some((chat_id, message_id, request_id)) {
                    return;
                }
                self.pending_search_context = None;
                self.loading_messages.remove(&chat_id);
                match result {
                    Ok((mut messages, has_older, has_newer)) => {
                        self.request_saved_authors(chat_id, &messages);
                        for message in &mut messages {
                            message.reactions.set_self_peer_id(self.account.id);
                        }
                        let history = self.histories.entry(chat_id).or_default();
                        let ids: HashSet<_> = messages.iter().map(|message| message.id).collect();
                        let first = messages.first().map_or(message_id, |message| message.id);
                        let last = messages.last().map_or(message_id, |message| message.id);
                        let archived_in_context = |message: &Message| {
                            (first..=last).contains(&message.id)
                                && history.archived.contains(&message.id)
                        };
                        let removed = history
                            .messages
                            .iter()
                            .filter(|old| !ids.contains(&old.id) && !archived_in_context(old))
                            .map(|message| message.id)
                            .collect::<Vec<_>>();
                        history.messages.retain(archived_in_context);
                        history.ids = history.messages.iter().map(|message| message.id).collect();
                        history.insert_initial(messages, has_older);
                        history.has_newer = has_newer;
                        self.invalidate_media(chat_id, removed);
                        if self.regular_history(chat_id) && self.message(chat_id, message_id).is_some() {
                            self.reply_returns.reached(message_id);
                        } else {
                            self.reply_returns.cancel_pending();
                        }
                        self.focus_search_message(chat_id, message_id);
                    }
                    Err(error) => {
                        self.reply_returns.cancel_pending();
                        self.channel_tools.pins.cancel_jump(chat_id, message_id);
                        self.status_notice = Some((error, Instant::now()));
                        self.request_initial_history(chat_id);
                    }
                }
            }
            Event::StoryMedia(target, result) => {
                if target.matches(self.account.id,self.auth_generation) && self.story_view.matches(target) {
                    self.story_view.receive(target.token, result);
                }
            }
            Event::StoryViews(target,result)=>{
                if target.matches(self.account.id,self.auth_generation) && self.story_view.matches(target) {
                    self.story_view.receive_views(target.token,result);
                }
            }
            Event::StoryCover(target, result) => {
                if target.matches(self.account.id,self.auth_generation) {
                    self.story_view.receive_cover(target.peer, target.id, target.token, result);
                }
            }
            Event::StorySaved { target,result } => {
                if target.matches(self.account.id,self.auth_generation){
                    ui::stories::saved(self,target,result);
                }
            }
            Event::StoryFilePicked {
                account,
                generation,
                peer,
                id,
                path,
            } => {
                if account == self.account.id && generation == self.auth_generation {
                    self.story_view.picked_file(peer, id, path);
                }
            }
            Event::StoryInteraction {
                account,
                generation,
                peer,
                id,
                kind,
                result,
            } => {
                if account == self.account.id && generation == self.auth_generation {
                    match kind {
                        StoryResult::Reply => self.story_view.replied(peer, id, result),
                        StoryResult::Like(value) => self.story_view.liked(peer, id, value, result),
                    }
                }
            }
            Event::StoryManaged {
                account,
                generation,
                peer,
                story,
                action,
                result,
            } => {
                if account == self.account.id && generation == self.auth_generation {
                    ui::stories::managed(self, peer, story, action, result);
                }
            }
            Event::Themes(response) => ui::desktop_themes::receive(self,*response),
            Event::Wallpapers(result) => self
                .wallpapers
                .catalog(result, self.settings.wallpaper_source),
            Event::WallpaperImage(id, small, token, result) => {
                if small {
                    self.history_menu.appearance.thumbnail(&self.context, id, result.as_ref().ok().map(|rendered| rendered.bitmap.clone()));
                }
                self.wallpapers
                    .receive(&self.context, id, small, token, result)
            }
            Event::StickerPage(shelf, page) => self.emoji_panel.media.page(shelf, page),
            Event::GifSearchPage(token, page) => self.emoji_panel.media.gifs.receive(token, page),
            Event::GifThumbnail(key, thumb) => {
                self.emoji_panel
                    .media
                    .gifs
                    .preview(&self.context, key, thumb)
            }
            Event::StickerPacks { account,generation,token,result } => {
                if account==self.account.id && generation==self.auth_generation {
                    ui::emoji_panel::packs::receive(self,token,result.map(|page|*page));
                }
            }
            Event::RecentEmojiDocuments { account, generation, items } => {
                if account == self.account.id && generation == self.auth_generation {
                    ui::emoji_panel::recent::update_custom(&self.context.clone(), self, items);
                }
            }
            Event::EmojiOrigins{account,generation,keys}=>{
                if (account,generation)==(self.account.id,self.auth_generation){self.emoji_panel.manager.remember(keys);}
            }
            Event::LargeEmoji{account,generation,id,item,media,complete}=>{
                if account==self.account.id&&generation==self.auth_generation{
                    self.emoji_panel.large.receive(&self.context,id,item,media,complete);
                }
            }
            Event::StickerThumb(id, text_color, preview) => {
                self.emoji_panel.media.preview(&self.context, id, text_color, preview)
            }
            Event::StickerThumbPreview(id, text_color, preview) => {
                self.emoji_panel.media.preview_while_loading(&self.context, id, text_color, preview);
            }
            Event::StickerChanged(shelf) => self.emoji_panel.invalidate_shelf(shelf),
            Event::StickerSendFailed(target, replace, error) => {
                if target.account!=self.account.id || target.generation!=self.auth_generation{return;}
                let id=target.chat;
                self.sending.remove(&id);
                if let Some(draft)=replace && self.scheduled.active(id)==target.queue && self.composer_topic(id)==target.topic
                    && ui::send_files::draft(self,id).is_empty(){
                    self.set_composer_draft(id,draft);
                }
                self.global_error = Some(error);
            }
            Event::ActiveStoryPeer(id) => {
                self.story_candidates.insert(id);
            }
            Event::PeerStoriesLoaded(id, entry) => {
                self.story_candidates.remove(&id);
                self.story_requests.get_mut().remove(&id);
                if let Some(entry) = entry
                    && !self.story_counts.contains_key(&id)
                {
                    self.stories.push(entry);
                    self.refresh_story_counts();
                }
            }
            Event::StoryChanged(id, story) => {
                if let Some(entry) = self.stories.iter_mut().find(|entry| entry.chat_id == id) {
                    entry.update(&story);
                    self.refresh_story_counts();
                } else if !matches!(*story, tl::enums::StoryItem::Deleted(_)) {
                    self.story_candidates.insert(id);
                    if !self.ayu.disable_stories {
                        self.request_story_source(id);
                    }
                }
            }
            Event::StoriesRead { account, generation, peer, max_id } => {
                if account == self.account.id && generation == self.auth_generation
                    && let Some(entry) = self.stories.iter_mut().find(|entry| entry.chat_id == peer)
                {
                    entry.mark_read(max_id);
                    self.refresh_story_counts();
                }
            }
            Event::StoryStealth { account, generation, token, result } => {
                if account == self.account.id && generation == self.auth_generation && account > 0 {
                    ui::stories::stealth_received(self, token, result);
                }
            }
            Event::StoriesLoaded(entries) => {
                self.story_feeds_loaded = true;
                let listed: HashSet<_> = entries.iter().map(|entry| entry.chat_id).collect();
                self.stories
                    .retain(|entry| !listed.contains(&entry.chat_id));
                let mut seen = HashSet::new();
                self.stories.extend(
                    entries
                        .into_iter()
                        .filter(|entry| seen.insert(entry.chat_id)),
                );
                self.refresh_story_counts();
            }
            Event::FolderSaved { account, generation, token, result } => {
                if account == self.account.id && generation == self.auth_generation {
                    if self.folder_actions.owns(token) {
                        ui::settings_folders::manage::receive(self, token, result);
                    } else if self.folder_options.owns(token) {
                        ui::settings_folders::finish(self, token, result);
                    } else {
                        self.folder_editor.receive(token, result);
                    }
                }
            }
            Event::FiltersLoaded { filters, revision, tags_enabled } => {
                self.filter_tags_enabled = self.folder_options.snapshot(tags_enabled);
                self.folder_peers.retain(|id, _| filters.iter().any(|f| f.is_always(*id)
                    || f.exclude_peers.iter().any(|p| p.chat_id == *id)));
                self.filters = filters;
                self.filter_revision = revision;
                self.reconcile_active_filter();
                self.load_folder_pages();
            }
            Event::FilterDialogsLoaded {
                mut chats,
                editor_only,
                filter_dialogs,
            } => {
                // These peers can still be selected in a saved filter even though
                // Telegram no longer includes them in either dialog list.
                for inactive in editor_only {
                    let chat = inactive.chat;
                    if inactive.withdrawn {
                        self.withdraw_dialog(chat.id);
                    }
                    if self.filters.iter().any(|f| f.is_always(chat.id)
                        || f.exclude_peers.iter().any(|p| p.chat_id == chat.id)) {
                        self.folder_peers.insert(chat.id, chat);
                    }
                }
                self.sync_history_from_dialogs(&chats);
                self.merge_dialog_fields(&mut chats, filter_dialogs);
                for chat in chats {
                    let archived = match self
                        .filter_dialogs
                        .get(&chat.id)
                        .and_then(|dialog| dialog.folder_id)
                    {
                        Some(1) => true,
                        Some(_) => false,
                        None => self.archived_chats.iter().any(|item| item.id == chat.id),
                    };
                    self.stale_main_dialogs.remove(&chat.id);
                    self.folder_peers.remove(&chat.id);
                    self.upsert_dialog_chat(chat, archived);
                }
                self.sort_chats();
            }
            Event::ArchiveLoaded {
                mut chats,
                filter_dialogs,
            } => {
                self.merge_dialog_fields(&mut chats, filter_dialogs);
                let archived_ids = chats.iter().map(|chat| chat.id).collect::<HashSet<_>>();
                self.chats.retain(|chat| !archived_ids.contains(&chat.id));
                self.archived_chats = chats;
                if self.archived_chats.is_empty() && self.archive_story_counts().0 == 0 {
                    self.show_archive = false;
                }
                self.sort_chats();
            }
            Event::SavedAuthors {
                account_id,
                authors,
            } => {
                if self.account.id == account_id {
                    for (id, author) in authors {
                        self.saved_authors.insert(id, author);
                        if self.avatar_requests.get_mut().remove(&id) {
                            self.request_avatar(id);
                        }
                    }
                }
            }
            Event::ViewerMediaLoaded { token, result } => {
                let can_copy = self.media_viewer.as_ref().is_some_and(|viewer| viewer.can_copy(self));
                if let Some(viewer) = self.media_viewer.as_mut() {
                    viewer.receive_media(&self.context, token, result, can_copy);
                }
            }
            Event::ViewerItemsLoaded { token, result } => {
                if let Some(viewer) = self.media_viewer.as_mut() {
                    viewer.receive_items(token, result);
                }
            }
            Event::AvatarResolved { chat_id, channel, result } => {
                use crate::telegram::AvatarResult;
                let source = channel.as_ref().map_or(chat_id, |channel| channel.id);
                if let Some(mut channel) = channel {
                    // A late avatar load cannot restore withdrawn broadcast rights.
                    if self.filter_dialogs.get(&channel.id).and_then(|d| d.channel_menu)
                        .is_some_and(|rights| !rights.manage_direct)
                    {
                        channel.manage_direct = Some(false);
                    }
                    if self.direct_channel_admin(chat_id) != channel.manage_direct
                        && (channel.manage_direct == Some(false)
                            || self.direct_channel_admin(chat_id).is_some())
                    {
                        self.reset_direct_access(chat_id);
                    }
                    self.direct_channels.insert(chat_id, channel);
                }
                match result {
                    AvatarResult::Loaded(image) => {
                        #[cfg(windows)]
                        if self.settings.notifications.native && self.settings.notifications.view!=crate::config::NotifyView::Hidden
                            && !self.ayu.streamer_mode && !self.passcode.locked(){
                            self.alerts.avatar(chat_id,&image);
                        }
                        if let Some(code) = &mut self.peer_qr {
                            code.receive_avatar(source, &image);
                        }
                        if source==self.account.id {
                            self.profile_bitmap=Some((source,std::sync::Arc::new(image.clone())));
                        }
                        self.avatar_requests.get_mut().remove(&chat_id);
                        self.avatar_retry_after.get_mut().remove(&chat_id);
                        if !self.avatars.contains_key(&source)
                            && let Some(texture) = ui::avatar_texture(&self.context, image, source, self.ayu.avatar_corners)
                        {
                            self.avatar_order.push_back(source);
                            self.avatars.insert(source, texture);
                            self.fallback_avatars.remove(&chat_id);
                            self.fallback_avatar_order.retain(|id| *id != chat_id);
                            self.trim_media();
                        }
                    }
                    AvatarResult::Retry | AvatarResult::Absent => {
                        let delay = if matches!(result, AvatarResult::Retry) {
                            Duration::from_secs(5)
                        } else {
                            Duration::from_secs(60)
                        };
                        self.avatar_requests.get_mut().remove(&chat_id);
                        self.avatar_retry_after.get_mut().insert(chat_id, Instant::now() + delay);
                        self.context.request_repaint_after(delay);
                    }
                }
            }
            Event::NewMessage { mut chat, message, notification } => {
                let chat_id = chat.id;
                crate::ui::notifications::enqueue(self,chat_id,Some(&chat),&message,notification,active);
                self.stale_main_dialogs.remove(&chat_id);
                let already_read = self.filter_dialogs.get(&chat_id)
                    .is_some_and(|d| message.id > 0 && message.id <= d.read_inbox_max_id);
                let mark_read = !already_read && active && self.selected_chat == Some(chat_id)
                    && !self.channel_tools.log_open()
                    && !self.forum.in_topics(chat_id)
                    && self.direct_topics.sender(chat_id).is_none()
                    && !message.outgoing
                    && self
                        .ayu
                        .ghost_profile(self.account.id as u64)
                        .send_read_messages();
                let archived = self.archived_chats.iter().any(|item| item.id == chat_id);
                let source = if archived {
                    &mut self.archived_chats
                } else {
                    &mut self.chats
                };
                let known = source.iter().any(|item| item.id == chat_id);
                let unread =
                    if let Some(existing) = source.iter_mut().find(|item| item.id == chat_id) {
                        let newer = message.id > existing.top_message;
                        crate::chat_ordering::merge_live_chat(existing, &chat);
                        if mark_read {
                            existing.unread = 0;
                        } else if message.counts_for_inbox() && newer && !already_read {
                            existing.unread = existing.unread.saturating_add(1);
                        }
                        existing.unread
                    } else {
                        if !message.counts_for_inbox() || mark_read || already_read {
                            chat.unread = 0;
                        } else {
                            chat.unread = chat.unread.max(1);
                        }
                        let unread = chat.unread;
                        source.push(chat);
                        unread
                    };
                if !already_read && !message.outgoing && !mark_read
                    && let Some(preview) = self.forum_previews.get_mut(&chat_id) {
                    preview.incoming(message.forum_topic_id.unwrap_or(crate::telegram::forum::GENERAL), message.id);
                }
                if mark_read {
                    self.update_topic_read(chat_id, None, message.id);
                    self.sync_filter_unread(chat_id, unread);
                } else if let Some(dialog) = self.filter_dialogs.get_mut(&chat_id) {
                    dialog.unread_count = unread;
                }
                self.sort_chats();
                if active && let Some(topic) = self.forum.topic_id(chat_id)
                    && topic == message.forum_topic_id.unwrap_or(crate::telegram::forum::GENERAL)
                    && !message.outgoing
                    && self.ayu.ghost_profile(self.account.id as u64).send_read_messages()
                {
                    self.send(Command::ReadForumTopic { chat: chat_id, topic, message: message.id });
                }
                if self.forum.chat == Some(chat_id) && self.forum.query.is_empty() {
                    self.forum.needs_refresh = true;
                }
                self.insert_message(chat_id, message);
                if !known {
                    self.send(Command::RefreshDialog(chat_id));
                }
                if mark_read {
                    self.mark_chat_read(chat_id);
                }
            }
            Event::ReplyInterrupted { chat_id, message_id, retry_after } => {
                let key = (chat_id, message_id);
                if self.loading_replies.remove(&key) {
                    let pause = self.reply_retries.interrupted(key, Instant::now(), retry_after);
                    self.context.request_repaint_after(pause);
                }
            }
            Event::ReplyLoaded {
                chat_id,
                message_id,
                mut preview,
            } => {
                if !self.loading_replies.remove(&(chat_id, message_id)) {
                    return;
                }
                self.reply_retries.forget((chat_id, message_id));
                if let Some(preview) = &mut preview {
                    preview.message.reactions.set_self_peer_id(self.account.id);
                }
                if self.reply_previews.len() >= MAX_CACHED_MESSAGES * 4
                    && let Some(key) = self.reply_previews.keys().next().copied()
                {
                    self.reply_previews.remove(&key);
                }
                self.reply_previews.insert((chat_id, message_id), preview);
            }
            Event::ReactionUpdated {
                chat_id,
                message_id,
                update,
            } => {
                self.apply_reaction_update(chat_id, message_id, update, None, false);
            }
            Event::ReactionsPolled { chat_id, started, updates } => {
                for (message_id, update) in updates {
                    self.apply_reaction_update(chat_id, message_id, update, Some(started), false);
                }
            }
            Event::ReactionConfirmed { chat_id, message_id, update } => {
                if chat_id==self.account.id{self.load_saved_tags(None);}
                self.apply_reaction_update(chat_id, message_id, update, None, true);
            }
            Event::ReactionRollback {
                chat_id,
                message_id,
                mut reactions,
            } => {
                reactions.set_self_peer_id(self.account.id);
                if let Some(message) = self.reaction_target_mut(chat_id, message_id) {
                    message.reactions = reactions;
                }
                self.sync_pinned_reactions(chat_id, message_id);
                self.pending_message_actions.remove(&(chat_id, message_id));
            }
            Event::ForwardFinished{account,generation,token,result}=>{
                if account==self.account.id && generation==self.auth_generation{
                    ui::forwarding::finished(self,token,result);
                }
            }
            Event::MessageActionFailed {
                chat_id,
                message_id,
                error,
            } => {
                self.pending_message_actions.remove(&(chat_id, message_id));
                if let Some(message) = self.reaction_target_mut(chat_id, message_id) {
                    message.reactions.set_sending(false);
                }
                self.sync_pinned_reactions(chat_id, message_id);
                self.global_error = Some(error);
            }
            Event::WebPageChanged { account, id, data } => {
                if account == self.account.id {
                    self.update_web_page(id, data.as_deref());
                }
            }
            Event::MessageEdited { chat_id, message } => {
                if self.message(chat_id, message.id)
                    .or_else(|| self.channel_tools.pins.cached(chat_id, message.id))
                    .is_some_and(|old| old.edit_date > message.edit_date && !message.edit_hide)
                {
                    return;
                }
                self.dialog_albums.edited(chat_id, message.id, message.grouped_id);
                self.reply_previews.remove(&(chat_id, message.id));
                self.reply_retries.forget((chat_id, message.id));
                self.loading_replies.remove(&(chat_id, message.id));
                let invalidate = self.message(chat_id, message.id).is_some_and(|old| old.pinned != message.pinned)
                    || self.channel_tools.pins.contains(chat_id, message.id) != message.pinned;
                if self
                    .compose_message
                    .as_ref()
                    .is_some_and(|(id, current, mode)| {
                        *id == chat_id && current.id == message.id && *mode == ComposeMode::Edit
                    })
                {
                    self.cancel_compose();
                }
                if self
                    .chats
                    .iter()
                    .chain(&self.archived_chats)
                    .any(|chat| chat.id == chat_id && chat.top_message == message.id)
                {
                    self.send(Command::RefreshDialog(chat_id));
                }
                self.insert_message(chat_id, message);
                // A pin can be the only cached copy of the previous text.
                if invalidate {
                    ui::channel_tools::invalidate_details(self, chat_id);
                }
            }
            Event::MessagesDeleted { chat_id, ids } => {
                let ids = ids.into_iter().collect::<HashSet<_>>();
                if self.selected_chat.is_some_and(|chat| chat_id.map_or_else(
                    || crate::telegram::non_channel_dialog(chat), |peer| peer == chat,
                )) {
                    self.reply_returns.deleted(&ids);
                }
                self.alerts.deleted(chat_id,&ids);
                ui::voice::notes::deleted(self,chat_id,&ids);
                self.dialog_albums.deleted(chat_id, &ids);
                self.call_log.page.entries.retain(|e| {
                    chat_id.is_some_and(|id|id!=e.chat_id) || !ids.contains(&e.message_id)
                });
                self.refresh_after_deletion(chat_id, &ids);
                if let Some(chat_id) = chat_id {
                    if ids.iter().any(|id| self.channel_tools.pins.contains(chat_id, *id)) {
                        ui::channel_tools::invalidate_details(self, chat_id);
                    }
                    for id in &ids {
                        self.pending_message_actions.remove(&(chat_id, *id));
                        self.loading_replies.remove(&(chat_id, *id));
                    self.reply_retries.forget((chat_id, *id));
                        self.reply_previews.remove(&(chat_id, *id));
                        if self
                            .compose_message
                            .as_ref()
                            .is_some_and(|(chat, message, _)| self.reply_data.as_ref().map_or(*chat,|r|r.source)==chat_id && message.id == *id)
                        {
                            self.cancel_compose();
                        }
                    }
                    if self.delete_candidate.as_ref().is_some_and(|d|d.affected(chat_id,&ids)){
                        self.delete_candidate=None;
                    }
                    self.forwarding.deleted(chat_id,&ids);
                    let preserve = self.ayu.save_deleted_messages && self.can_archive_chat(chat_id);
                    if preserve {
                        let snapshots = self
                            .histories
                            .get(&chat_id)
                            .into_iter()
                            .flat_map(|history| &history.messages)
                            .filter(|message| ids.contains(&message.id) && !message.local_deleted)
                            .cloned()
                            .collect::<Vec<_>>();
                        if let Some(local) = &self.local_history {
                            for message in snapshots {
                                local.save_deleted(self.account.id, chat_id, &message);
                            }
                        }
                    }
                    if self.discussion(chat_id).is_some()
                        && let Some(thread) = &mut self.channel_tools.discussion
                    {
                        thread.history.mark_deleted(&ids, preserve);
                    }
                    if let Some(history) = self.histories.get_mut(&chat_id) {
                        history.mark_deleted(&ids, preserve);
                    }
                    if !preserve {
                        self.invalidate_media(chat_id, ids.iter().copied());
                    }
                } else {
                    // Data::Session::processNonChannelMessagesDeleted finds each
                    // loaded message, even after the transport evicts its media.
                    let affected = self.histories.iter().filter(|(chat,_)|crate::telegram::non_channel_dialog(**chat))
                        .filter_map(|(&chat,history)| {
                            let found:Vec<_> = ids.intersection(&history.ids).copied().collect();
                            (!found.is_empty()).then_some((chat,found))
                        }).collect::<Vec<_>>();
                    for (chat,ids) in affected {
                        self.handle_session_event(Event::MessagesDeleted{ chat_id:Some(chat),ids },active);
                    }
                }
            }
            Event::MessageSent {
                chat_id,
                message,
                raw,
            } => {
                self.sending.remove(&chat_id);
                ui::chats::motion::sent(self,chat_id,message.id);
                let active_topic = self.composer_topic(chat_id);
                let draft_empty = self.discussion(chat_id).map_or_else(
                    || self.drafts.get(&chat_id).is_none_or(String::is_empty),
                    |thread| thread.draft.is_empty(),
                );
                if draft_empty {
                    self.composer_emoji.remove(&(chat_id, message.forum_topic_id.or(active_topic)));
                }
                if self
                    .compose_message
                    .as_ref()
                    .is_some_and(|(id, _, mode)| *id == chat_id && *mode == ComposeMode::Reply)
                {
                    self.cancel_compose();
                }
                if let Some(chat) = self
                    .chats
                    .iter_mut()
                    .chain(&mut self.archived_chats)
                    .find(|chat| chat.id == chat_id)
                    && message.id >= chat.top_message
                {
                    crate::telegram::set_dialog_preview(chat, &raw, |_| None);
                    chat.outgoing = true;
                }
                self.sort_chats();
                self.insert_message(chat_id, message);
            }
            Event::DownloadFinished {
                chat_id,
                message_id,
                path,
                warning,
            } => {
                self.pending_message_actions.remove(&(chat_id, message_id));
                if !ui::media_view::saved::downloaded(self,chat_id,message_id,&path) {
                    self.status_notice = Some((format!("Файл сохранён: {}", path.display()), Instant::now()));
                }
                if let Some(error)=warning{self.global_error=Some(error);}
            }
            Event::DownloadCanceled { chat_id, message_id } => {
                self.pending_message_actions.remove(&(chat_id, message_id));
            }
            Event::DownloadFailed {
                chat_id,
                message_id,
                error,
            } => {
                self.pending_message_actions.remove(&(chat_id, message_id));
                self.global_error = Some(error);
            }
            Event::SendFailed {
                chat_id,
                draft,
                error,
            } => {
                self.sending.remove(&chat_id);
                self.set_composer_draft(chat_id, draft);
                self.global_error = Some(error);
            }
            Event::ChatRead { chat_id, snapshot } => self.confirm_read(chat_id, snapshot),
            Event::ChatReadOutbox { chat_id, max_id } => {
                if let Some(chat) = self
                    .chats
                    .iter_mut()
                    .chain(&mut self.archived_chats)
                    .find(|chat| chat.id == chat_id)
                {
                    chat.read_outbox_max_id = chat.read_outbox_max_id.max(max_id);
                }
            }
            Event::DiscussionReadOutbox { chat_id, root, max_id } => {
                if let Some(target) = self.channel_tools.discussion.as_mut()
                    .and_then(|thread| thread.target.as_mut())
                    .filter(|target| target.chat.id == chat_id && target.root == root)
                {
                    target.chat.read_outbox_max_id = target.chat.read_outbox_max_id.max(max_id);
                }
            }
            Event::SignedOut => {
                self.accounts.session_ended = true;
                self.forget_recent(None);
                if let Some(manager)=self.downloads.take(){
                    std::thread::spawn(move||{
                        if let Err(e)=manager.logout(){tracing::warn!("Could not clear temporary downloads on logout: {e}");}
                    });
                }
                if let Some(local) = &self.local_history {
                    local.clear_account(self.account.id);
                }
                self.clear_account_data();
                self.auth_generation = self.auth_generation.wrapping_add(1);
                self.screen = Screen::Login;
                self.login.step = LoginStep::Phone;
                self.login.pending = false;
                self.login.error = None;
                self.login.password.clear();
                self.login.password_hint = None;
                self.login.qr_payload = None;
                self.login.qr_texture = None;
            }
            Event::Error { scope, message } => match scope {
                ErrorScope::Connect => {
                    self.connecting = false;
                    self.connection_failed = true;
                    self.login.pending = false;
                    self.login.error = Some(message);
                }
                ErrorScope::Login => {
                    self.login.pending = false;
                    self.login.error = Some(message);
                }
                ErrorScope::Dialogs { retry_after, flood_wait } => {
                    self.loading_chats = false;
                    self.dialog_page_retry_after = Some(Instant::now() + retry_after);
                    self.context.request_repaint_after(retry_after);
                    if !flood_wait && self.chats.is_empty() {
                        self.global_error = Some(message);
                    }
                }
                ErrorScope::Archive | ErrorScope::Filters => self.global_error = Some(message),
                ErrorScope::Messages {
                    chat_id,
                    direction,
                    request_id,
                } => {
                    if self.history_requests.get(&(chat_id, direction)) != Some(&request_id) {
                        return;
                    }
                    self.history_requests.remove(&(chat_id, direction));
                    let mut quiet = false;
                    match direction {
                        HistoryDirection::Initial => {
                            self.loading_messages.remove(&chat_id);
                            quiet = self.history_refreshes.remove(&chat_id).is_some_and(|request| request.quiet);
                        }
                        HistoryDirection::Older => {
                            self.loading_older.remove(&chat_id);
                        }
                        HistoryDirection::Newer => {
                            self.loading_newer.remove(&chat_id);
                        }
                    }
                    if !quiet {
                        self.global_error = Some(message);
                    }
                }
                ErrorScope::General => {
                    self.signing_out = false;
                    self.global_error = Some(message);
                }
            },
        }
    }
}

impl eframe::App for RAyugramApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.; 4]
    }
    fn logic(&mut self, context: &egui::Context, _frame: &mut eframe::Frame) {
        ui::desktop_themes::sync_system(self,context);
        self.power.sync(context, self.settings.power);
        ui::wallpapers::rotation::tick(self,context);
        ui::emoji_panel::emoji::sets::poll(context,self);
        ui::emoji_panel::recent::sync(context, self);
        if !self.show_settings || self.settings_page != ui::SettingsPage::AudioVideo {
            self.media_settings.leave();
        } else if context.input(|input| !input.focused || input.viewport().minimized == Some(true))
        {
            self.media_settings.stop_tests();
        }
        self.voice
            .cleanup(self.selected_chat, !self.passcode.locked() && context.input(|input| input.focused));
        #[cfg(windows)]
        ui::voice::round::tick(self, context, ui::media_view::parent_window(_frame));
        ui::voice::player::tick(self, context);
        let mut received = false;
        let event_deadline = Instant::now() + Duration::from_millis(5);
        for _ in 0..EVENTS_PER_FRAME {
            match self.event_receiver.try_recv() {
                Ok(event) => {
                    self.handle_event(event);
                    received = true;
                }
                Err(mpsc::error::TryRecvError::Empty) => break,
                Err(mpsc::error::TryRecvError::Disconnected) => {
                    self.global_error = Some("Telegram worker неожиданно остановился".into());
                    break;
                }
            }
            if Instant::now() >= event_deadline {
                break;
            }
        }
        let local_deadline = Instant::now() + Duration::from_millis(3);
        for _ in 0..64 {
            match self.local_event_receiver.try_recv() {
                Ok(event) => {
                    self.handle_local_history_event(event);
                    received = true;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
            }
            if Instant::now() >= local_deadline {
                break;
            }
        }
        if received {
            context.request_repaint();
        }
        ui::channel_tools::paid::tick(self,Instant::now());
        ui::settings_profile::flush_bio(self, context);
        if self
            .worker
            .as_ref()
            .is_some_and(TelegramHandle::is_finished)
        {
            self.connecting = false;
            self.login.pending = false;
            if self.global_error.is_none() {
                self.global_error = Some("Telegram worker неожиданно остановился".into());
            }
        }
        if self
            .ayu_save_after
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.persist_ayu_settings();
        }
        if self
            .settings_save_after
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.persist_app_settings();
        }
        ui::settings_folders::sync(self, !self.show_settings || self.settings_page != ui::SettingsPage::Folders);
        for deadline in [self.ayu_save_after, self.settings_save_after]
            .into_iter()
            .flatten()
        {
            context.request_repaint_after(deadline.saturating_duration_since(Instant::now()));
        }
        if self.connecting
            || self.login.pending
            || self.loading_chats
            || !self.loading_messages.is_empty()
            || !self.loading_media.is_empty()
            || !self.sending.is_empty()
        {
            context.request_repaint_after(std::time::Duration::from_millis(80));
        }
        if self.show_settings
            && self.settings_page == ui::SettingsPage::Account
            && self.profile.is_some()
        {
            context.request_repaint_after(std::time::Duration::from_secs(30));
        }
    }

    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        ui::controls::set_material_switches(root.ctx(), self.ayu.material_switches);
        self.emoji_panel.media.premium = self.account.premium;
        self.emoji_panel.media.search_owner = (self.worker.is_some() && self.account.id>0)
            .then_some((self.account.id,self.auth_generation));
        self.emoji_panel.media.unlimited_recent = self.ayu.unlimited_recent_stickers;
        self.emoji_panel.media.only_added = self.ayu.show_only_added_emojis_and_stickers;
        let (count, muted) = self.window_badge();
        ui::app_icons::update_window(root.ctx(), &self.ayu.app_icon, count, muted);
        let title_id = egui::Id::unique("native-main-window-title");
        let title = self.window_title();
        if root.ctx().data(|data| data.get_temp::<String>(title_id)).as_ref() != Some(&title) {
            root.ctx().send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            root.ctx().data_mut(|data| data.insert_temp(title_id, title));
        }
        #[cfg(target_os = "windows")]
        ui::window::show_caption(root, _frame, self.settings.window_title.native_frame);
        self.store_settings.update_preview_window(
            _frame,
            self.screen == Screen::Main
                && self.show_settings
                && matches!(self.settings_page, ui::SettingsPage::Premium | ui::SettingsPage::Business),
        );
        if self.paths.is_some() {
            crate::crash::update(root, self.ayu.crash_reporting);
        }
        // Panels in both the sign-in screen and the chat layout consume the
        // available area. Keep the client rectangle below the Windows caption.
        let client_rect = root.available_rect_before_wrap();
        match self.screen {
            Screen::Login => ui::show_login(self, root),
            Screen::Main => ui::show_main_with_attach_callbacks(
                self,
                root,
                ui::AttachCallbacks {
                    photo: Some(RAyugramApp::choose_photo),
                    document: Some(RAyugramApp::choose_document),
                },
            ),
        }
        if self.screen == Screen::Main {
            ui::font_picker::show(root, self);
            ui::article::show(root,self);
            ui::history_menu::export::show(root, self);
            // The main window hosts profile-photo forms below its custom caption.
            if self.profile_gallery.is_some() {
                let client = root.new_child(egui::UiBuilder::new().max_rect(client_rect));
                ui::media_view::show(&client, self, _frame);
            } else {
                ui::media_view::show(root, self, _frame);
            }
            // Center the story confirmation in the same client rectangle as
            // its parent profile. The main panels have consumed the root UI.
            if ui::stories::is_open(self) {
                let mut client = root.new_child(egui::UiBuilder::new().max_rect(client_rect));
                ui::window::story_viewport(&mut client, self, _frame);
            }
            ui::calls::show(root,self);
            #[cfg(windows)] ui::tonsite::show(root,self);
        }
        if self.language.visible() {
            let client = root.new_child(egui::UiBuilder::new().max_rect(client_rect));
            ui::language::show(&client, self);
        }
        if self.connection_ui.is_some() || self.peer_qr.is_some() {
            let client = root.new_child(egui::UiBuilder::new().max_rect(client_rect));
            ui::settings_connection::overlay(&client, self);
            ui::peer_qr::overlay(&client, self);
        }
    }
}

impl Drop for RAyugramApp {
    fn drop(&mut self) {
        self.export_panel = None;
        crate::ui::stories::close(self);
        ui::settings_folders::sync(self, true);
        if self.ayu_save_after.is_some() {
            self.persist_ayu_settings();
        }
        if self.settings_save_after.is_some() {
            self.persist_app_settings();
        }
        if let Some(local) = &self.local_history {
            local.shutdown();
        }
    }
}

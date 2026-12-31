use super::{assets, channel_settings, channel_tools, rich_text, theme::color, widgets};
use crate::{
    app::RAyugramApp,
    ayu::settings::PeerIdDisplay,
    model::{Chat, ChatKind},
    telegram::{
        Command,
        directory::{Destination,PeerTarget},
        peer_info::{
            CalendarDay, Category, Info, MediaItem, Member, Overview, Page, Request, title,
        },
        profile,
    },
    text::{
        entities::{Entity, EntityKind, TextWithEntities},
        offsets::Utf16Range,
    },
};
use chrono::{Local, TimeZone};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};
use grammers_session::types::PeerId;
use std::time::{Duration, Instant};

use channel_tools::resource;

pub(super) mod block;
pub(super) mod boosts;
pub(super) mod join_requests;
mod avatar;
mod bot;
pub(in crate::ui) use bot::links as public_links;
mod contact;
mod fields;
mod cover_scroll;
mod business;
mod dates;
pub(super) mod earn;
pub(super) use bot::{PhotoSource, PhotoSelector, community};
mod media;
mod shared;
pub(crate) use shared::{show_shared_window, shared_title};
mod menu;
mod short;
mod side;
pub(super) use side::earned_level;
pub(crate) use side::picture_changed;
pub(crate) use side::revenue_status;
pub(crate) use side::{Side, show_side, side_event};
mod decorations;
mod usernames;
mod similar;
mod common;
mod gifts;
mod playlist;
pub(super) use menu::{ttl_label,ttl_wheel,duration_wheel,MUTE_PERIODS,mute_period_label,mute_period_short,menu_width};
pub(super) use menu::timer::{open_ttl, ttl_notice, tiny_period};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum View {
    #[default]
    Details,
    Media(Category),
    Members,
    Revenue,
    Earn,
    Ttl,
    Similar,
    Common,
    Gifts,
    Playlist,
}

#[derive(Default)]
pub struct State {
    side: bool,
    standalone: bool,
    from_viewer: bool,
    mine: bool,
    pub(super) editing_self: bool,
    business: business::State,
    badge_started: Option<Instant>,
    navigation: Option<Box<shared::Navigation>>,
    pub chat: Option<i64>,
    pub token: u64,
    pub result: Option<Result<Info, String>>,
    // Live updates can overtake users.getFullUser and the profile animation.
    live_presence: Option<profile::Presence>,
    bot: bot::State,
    boosts: Option<Box<boosts::Screen>>,
    join_requests: Option<Box<join_requests::Screen>>,
    pub(super) statistics: Option<Box<channel_tools::statistics::Screen>>,
    profile_date: dates::State,
    scroll: cover_scroll::Scroll,
    photo_editor: Option<Box<avatar::Editor>>,
    contact: Option<Box<contact::Dialog>>,
    contact_action: Option<Box<contact::Prompt>>,
    contact_pending: Option<u64>,
    contact_jump: bool,
    pub(super) contact_notice: Option<(Instant, String)>,
    linked: Option<Chat>,
    from_settings: bool,
    view: View,
    overview_token: Option<u64>,
    overview: Option<Result<Overview, String>>,
    common: common::List,
    gifts: gifts::List,
    playlist: playlist::List,
    pub(super) media: Vec<MediaItem>,
    members: Vec<Member>,
    parent_profile:Option<Box<State>>,
    short: Option<short::Card>,
    gift: Option<decorations::Gift>,
    standalone_gift: bool,
    public_name: usernames::State,
    earn: Option<Box<earn::Screen>>,
    media_next: Option<i32>,
    members_next: Option<i32>,
    media_loaded: bool,
    member_loaded: bool,
    media_pending: Option<u64>,
    member_pending: Option<u64>,
    media_error: Option<String>,
    gallery: media::Gallery,
    member_error: Option<String>,
    member_search: bool,
    member_input: String,
    member_query: String,
    timer: Option<menu::timer::Draft>,
    id_copied_at: Option<Instant>,
    rating_open:bool,
}

impl State {
    pub(crate) fn media_message(&self, chat: i64, id: i32) -> Option<&crate::model::Message> {
        if self.chat != Some(chat) || !matches!(self.view, View::Media(_)) {return None;}
        self.media.iter().map(|item| &item.message).find(|m| m.id == id)
    }

    pub(crate) fn remove_media(&mut self, chat: Option<i64>, ids: &std::collections::HashSet<i32>) {
        if let Some(parent) = &mut self.parent_profile { parent.remove_media(chat, ids); }
        let Some(owner) = self.chat else {return;};
        if !chat.map_or_else(|| crate::telegram::non_channel_dialog(owner), |id|id==owner) {return;}
        self.media.retain(|m| !ids.contains(&m.message.id));
        self.gallery.selected.retain(|id| !ids.contains(id));
        self.gallery.days.retain(|day| !ids.contains(&day.newest_message));
    }

    pub(crate) fn media_id(&self, chat_id: i64, message_id: i32) -> Option<i64> {
        if self.chat != Some(chat_id) {
            return None;
        }
        self.media
            .iter()
            .chain(
                self.gallery
                    .days
                    .iter()
                    .filter_map(|day| day.preview.as_ref()),
            )
            .find(|item| item.message.id == message_id)
            .and_then(|item| {
                item.thumbnail
                    .or_else(|| item.message.media.as_ref().map(|media| media.id))
            })
    }

    pub(super) fn pending_statistics(&mut self, chat: i64, token: u64) -> Option<&mut channel_tools::statistics::Screen> {
        if let Some(screen) = self.statistics.as_deref_mut().and_then(|s| s.pending_job(chat, token)) {
            return Some(screen);
        }
        self.parent_profile.as_deref_mut()?.pending_statistics(chat, token)
    }

    pub(crate) fn awaiting(&self,token:u64)->bool{
        [self.contact_pending, self.common.pending, self.gifts.pending, self.playlist.pending, self.public_name.pending(), self.contact.as_ref().and_then(|form|form.pending),self.profile_date.pending,self.bot.pending,self.overview_token,self.member_pending,self.media_pending,
            self.earn.as_deref().and_then(earn::Screen::token),self.gallery.calendar_pending.map(|(_,t)|t),
            self.short.as_ref().and_then(|c|c.pending),self.gift.as_ref().and_then(|g|g.pending)].contains(&Some(token))
    }

    pub(crate) fn receive_page(&mut self, token: u64, result: Result<Page, String>) {
        if self.contact_pending == Some(token) {
            contact::changed(self, result);
        } else if self.common.pending == Some(token) {
            self.common.receive(result);
        } else if self.gifts.pending == Some(token) {
            self.gifts.receive(result);
            if self.view != View::Gifts && let Some(error) = self.gifts.take_error() {
                self.contact_notice = Some((Instant::now(), error));
            }
        } else if self.playlist.pending == Some(token) {
            self.playlist.receive(result, self.mine, &mut self.result);
        } else if self.public_name.pending() == Some(token) {
            self.public_name.receive(token, result);
        } else if self.contact.as_ref().is_some_and(|form| form.pending == Some(token)) {
            contact::receive(self, result);
        } else if self.profile_date.pending == Some(token) {
            self.profile_date.receive(result);
        } else if let Some(card)=self.short.as_mut().filter(|s|s.pending==Some(token)){
            card.receive(result);
        }else if let Some(gift)=self.gift.as_mut().filter(|s|s.pending==Some(token)){
            gift.receive(result);
        }else if self.bot.pending == Some(token) {
            self.bot.pending = None;
            self.bot.reply = Some(result.and_then(|page|match page {
                Page::Bot(data)=>Ok(data),
                _=>Err("Не удалось получить данные бота".into()),
            }));
        } else if self.overview_token == Some(token) {
            self.overview_token = None;
            self.overview = Some(result.and_then(|page| match page {
                Page::Overview(data) => Ok(data),
                _ => Err("Telegram не вернул сведения о профиле".into()),
            }));
        } else if self.media_pending == Some(token) {
            self.media_pending = None;
            match result {
                Ok(Page::Media(rows, next)) => {
                    self.media_loaded = true;
                    self.media_next = next;
                    for row in rows {
                        if !self
                            .media
                            .iter()
                            .any(|old| old.message.id == row.message.id)
                        {
                            self.media.push(row);
                        }
                    }
                }
                Err(error) => self.media_error = Some(error),
                _ => {}
            }
        } else if let Some((month, pending)) = self.gallery.calendar_pending
            && token == pending
        {
            self.gallery.calendar_pending = None;
            match result {
                Ok(Page::Calendar(days)) => {
                    self.gallery.calendar_loaded.insert(month);
                    self.gallery.days.extend(days);
                }
                Err(error) => {
                    self.gallery.calendar_errors.insert(month, error);
                }
                _ => {}
            }
        } else if self.member_pending == Some(token) {
            self.member_pending = None;
            match result {
                Ok(Page::Members(rows, next)) => {
                    self.member_loaded = true;
                    self.members.extend(rows);
                    self.members_next = next;
                }
                Err(error) => self.member_error = Some(error),
                _ => {}
            }
        } else if let Some(screen) = self.earn.as_mut() {
            screen.receive(token, result);
        }
    }
}

impl State {
    pub(in crate::ui) fn music_edge(&self) -> Option<Color32> {
        self.overview.as_ref()?.as_ref().ok()?.current_cover().map(|c| rgb(c.colors[1]))
    }
    pub(crate) fn update_presence(&mut self, peer:i64, status:profile::Presence) {
        let mut current=Some(self);
        while let Some(state)=current {
            if state.chat==Some(peer) {
                state.live_presence=Some(status);
                if let Some(Ok(details))=&mut state.result {details.presence=Some(status);}
                if let Some(chat)=&mut state.linked {chat.presence=Some(status);}
            }
            current=state.parent_profile.as_deref_mut();
        }
    }

    pub(super) fn in_settings(&self)->bool{ self.from_settings && self.chat.is_some() }
    pub(super) fn dismiss_timer_layer(&mut self) {
        if !self.side && self.chat.is_some() && self.view == View::Details {
            *self = Self::default();
        }
    }
}

fn load(app: &mut RAyugramApp, chat: i64, linked: Option<Chat>) {
    app.peer_info = State {
        chat: Some(chat),
        badge_started: Some(Instant::now()),
        from_settings: app.show_settings && linked.is_some(),
        mine: chat == app.account.id && chat > 0 && linked.is_some(),
        linked,
        ..State::default()
    };
    request_info(app, chat);
}

fn request_info(app: &mut RAyugramApp, chat: i64) {
    let token = app.next_request_id();
    app.peer_info.token = token;
    app.peer_info.result = None;
    app.send(Command::PeerInfo { account: app.account.id, chat, token });
}

pub(super) fn linked_chat(app:&RAyugramApp,id:i64)->Option<Chat>{
    app.peer_info.linked.as_ref().filter(|chat|chat.id==id).cloned()
}

pub(in crate::ui) use playlist::{audio_panel,audio_saved};
pub(super) fn open_playlist(app:&mut RAyugramApp){
    let Some(id)=app.peer_info.chat else{return;};
    if app.ayu.streamer_mode || id<=0{return;}
    app.peer_info.view=View::Playlist;
    playlist::open(app,id);
}

pub(super) fn open_self(app: &mut RAyugramApp) {
    if app.account.id <= 0 { return; }
    if app.profile.is_none() { app.request_profile(); }
    let chat = app.chats.iter().chain(&app.archived_chats)
        .find(|chat| chat.id == app.account.id).cloned()
        .unwrap_or_else(|| Chat::saved(&app.account));
    open_link(app, chat);
}

pub(super) fn back_from_editor(app: &mut RAyugramApp) {
    app.peer_info.editing_self = false;
    super::ayu_settings::close_panel(app);
    if app.peer_info.mine && app.peer_info.chat == Some(app.account.id) {
        let token = app.next_request_id();
        app.peer_info.token = token;
        app.send(Command::PeerInfo { account: app.account.id, chat: app.account.id, token });
    }
}

pub(crate) fn open_link(app: &mut RAyugramApp, mut chat: Chat) {
    if chat.kind == ChatKind::Saved && chat.id == app.account.id {
        chat.title.clone_from(&app.account.name);
        chat.kind = ChatKind::Private;
    }
    load(app, chat.id, Some(chat));
}

pub(super) fn open_member(app:&mut RAyugramApp,user:&crate::telegram::channel_tools::admins::Participant) {
    if let Some(peer)=user.peer.as_ref() {
        let parent=std::mem::take(&mut app.peer_info);
        open_link(app,crate::telegram::discovery_chat(peer,user.title.clone()));
        app.peer_info.parent_profile=Some(Box::new(parent));
    }
}

pub(super) fn open_short_member(app:&mut RAyugramApp,user:&crate::telegram::channel_tools::admins::Participant) {
    if let Some(peer)=user.peer.as_ref(){open_short(app,peer,user.title.clone());}
}

pub(super) fn open_short(app:&mut RAyugramApp,peer:&grammers_client::peer::Peer,title:String){
    let chat=crate::telegram::discovery_chat(peer,title);
    open_card(app,chat,matches!(peer,grammers_client::peer::Peer::User(_)));
}

fn open_card(app:&mut RAyugramApp,chat:Chat,compact:bool){
    let parent=std::mem::take(&mut app.peer_info);
    let id=chat.id;
    open_link(app,chat);
    if parent.chat.is_some(){app.peer_info.parent_profile=Some(Box::new(parent));}
    if compact {
        app.peer_info.short=Some(short::Card::default());
        if id>0 && !app.ayu.streamer_mode{request(app,id,Request::ShortPhoto(0));}
    }
}

pub(super) fn open_story_peer(app:&mut RAyugramApp,chat:Chat) {
    open_card(app,chat,true);
    app.story_view.viewer_card=true;
}

pub(super) fn open_story_card(app:&mut RAyugramApp,id:i64) {
    let chat=if id==app.account.id {
        Some(Chat::saved(&app.account))
    } else {
        app.stories.iter().find(|s|s.chat_id==id).map(|s|crate::telegram::discovery_chat(&s.peer,s.title.clone()))
            .or_else(||app.chats.iter().chain(&app.archived_chats).find(|chat|chat.id==id).cloned())
            .or_else(||linked_chat(app,id))
    };
    if let Some(chat)=chat {open_story_peer(app,chat);}
}

pub(super) fn sync_story_count(state:&mut State,peer:i64,archive_delta:i32,profile_delta:i32){
    if state.chat==Some(peer) && let Some(Ok(overview))=&mut state.overview
        && let Some(n)=&mut overview.stories {
        *n=n.saturating_add(if state.mine{archive_delta}else{profile_delta}).max(0);
    }
    if let Some(parent)=&mut state.parent_profile {
        sync_story_count(parent,peer,archive_delta,profile_delta);
    }
}

pub(super) fn show_boost_statistics(app: &mut RAyugramApp, id: i64) {
    let Some(chat) = app.chats.iter().chain(&app.archived_chats).find(|c| c.id == id)
        .cloned().or_else(|| linked_chat(app, id)) else { return };
    app.peer_info = State {
        standalone: true,
        chat: Some(id),
        linked: Some(chat.clone()),
        ..State::default()
    };
    boosts::open(app, &chat);
}

pub(super) fn show_overview(app:&mut RAyugramApp,chat:Chat,kind:Category) {
    let id=chat.id;
    if app.peer_info.chat==Some(id)&&app.peer_info.view==View::Media(kind){return;}
    app.peer_info=State{chat:Some(id),linked:Some(chat),view:View::Media(kind),
        from_viewer:true,..Default::default()};
    media::load(app,id,kind,0);
}

pub fn open(app: &mut RAyugramApp, chat: i64) {
    if app.peer_info.chat == Some(chat) {
        app.peer_info = State::default();
    } else {
        load(app, chat, None);
    }
}

pub(crate) fn receive_info(app: &mut RAyugramApp, chat: i64, mut result: Result<Info, String>) {
    if app.peer_info.chat==Some(chat)
        && let Some(live)=app.peer_info.live_presence
        && let Ok(details)=&mut result {
        details.presence=Some(live);
    }
    if app.peer_info.timer.is_some_and(|draft| draft.direct) {
        menu::timer::receive(app, chat, result);
        return;
    }
    if let Ok(info) = &result {
        super::channel_tools::sync_members(app, chat, info.members);
        app.extras.update_timer(chat, info.ttl_period.unwrap_or_default());
        if app.peer_info.short.is_some(){
            app.peer_info.result=Some(result);
            return;
        }
        if app.peer_info.mine && chat == app.account.id && let Some(peer) = info.user.as_deref() {
            let mut me = crate::telegram::discovery_chat(peer, app.account.name.clone());
            me.kind = ChatKind::Private;
            app.peer_info.linked = Some(me);
        }
        app.peer_info.badge_started.get_or_insert_with(Instant::now);
        // Use the exact post from users.getFullUser even outside the dialog list.
        if let Some(channel) = info.personal_channel.as_deref()
            && let Some(id) = channel.id().bot_api_dialog_id()
            && let Some(post) = info.personal_post
            && app.message(id, post).is_none()
            && !app.chats.iter().chain(&app.archived_chats).any(|c| c.id == id && c.top_message == post)
        {
            app.load_reply(id, post);
        }
        request(
            app,
            chat,
            if app.peer_info.mine {
                Request::OwnOverview { dark: super::name_color::is_dark(), archive: !app.ayu.disable_stories }
            } else { Request::Overview {
                stories: info.stories_available,
                balance: info.show_balance,
                ton: info.can_view_revenue,
                dark: super::name_color::is_dark(),
            } },
        );
        if info.gift_count > 0 && !app.peer_info.mine && !app.ayu.streamer_mode && app.peer_info.gifts.needs_preview() {
            request(app, chat, Request::Gifts(crate::telegram::peer_info::gifts::Query::Preview));
        }
        if info.members_available && !is_broadcast_or_inbox(app, chat) {
            request_members(app, chat, 0);
        }
    }
    app.peer_info.result = Some(result);
}

pub(crate) fn blocked_updated(app: &mut RAyugramApp, chat:i64, blocked:bool) {
    if app.peer_info.chat == Some(chat)
        && let Some(Ok(info)) = &mut app.peer_info.result {
        if let Some(bot)=info.bot.as_mut(){ bot.blocked=blocked; }
        if let Some(state)=info.block.as_mut().filter(|s|s.id==chat){state.blocked=blocked;}
    }
}

pub(super) fn ttl_updated(app: &mut RAyugramApp, chat: i64, period: i32) {
    app.extras.update_timer(chat,period);
    if let Some(meta)=app.filter_dialogs.get_mut(&chat) {
        meta.history_ttl = period;
    }
    if app.peer_info.chat == Some(chat)
        && let Some(Ok(info)) = &mut app.peer_info.result
    {
        info.ttl_period = Some(period);
    }
}

fn is_broadcast_or_inbox(app: &RAyugramApp, chat: i64) -> bool {
    app.peer_info
        .linked
        .as_ref()
        .filter(|peer| peer.id == chat)
        .or_else(|| {
            app.chats
                .iter()
                .chain(&app.archived_chats)
                .find(|peer| peer.id == chat)
        })
        .is_some_and(|peer| peer.broadcast || peer.direct_messages)
}

fn request(app: &mut RAyugramApp, chat: i64, request: Request) {
    let token = app.next_request_id();
    let state = &mut app.peer_info;
    match &request {
        Request::ContactChange(id,_) => {
            if *id!=chat || state.contact_pending.is_some() {return;}
            state.contact_pending=Some(token);
        }
        Request::CommonGroups(_) => if !state.common.begin(token) {return;},
        Request::Gifts(q) => if !state.gifts.begin(token, q) {return;},
        Request::Playlist(q) => if !state.playlist.begin(token,q) {return;},
        Request::MusicWindow{..} | Request::VoiceWindow{..} => return, // owned by the player
        Request::AddContact(_) => {
            let Some(form) = &mut state.contact else { return };
            if form.pending.is_some() { return; }
            form.pending = Some(token);
        }
        Request::ProfileDate { .. } => state.profile_date.pending = Some(token),
        Request::Bot(_) => {state.bot.pending=Some(token); state.bot.error=None;}
        Request::ShortPhoto(_)=>if let Some(card)=state.short.as_mut(){card.pending=Some(token);},
        Request::CollectibleUsername(name) => state.public_name = usernames::State::loading(token, name.clone()),
        Request::Gift { .. }|Request::GiftValue(_)=>if let Some(gift)=state.gift.as_mut(){gift.pending=Some(token);},
        Request::OwnOverview { .. } | Request::Overview { .. } => {
            state.overview_token = Some(token);
            state.overview = None;
        }
        Request::Media { .. } => {
            state.media_pending = Some(token);
            state.media_error = None;
        }
        Request::Calendar { month, .. } => {
            state.gallery.calendar_pending = Some((*month, token));
        }
        Request::Members { .. } => {
            state.member_pending = Some(token);
            state.member_error = None;
        }
        Request::Earn(query) => {
            let Some(earn) = state.earn.as_mut() else { return };
            if !earn.begin(token, query) { return; }
        }
    }
    app.send(Command::PeerProfilePage {
        account: app.account.id,
        chat,
        token,
        request,
    });
}

pub(super) fn refresh_members(app: &mut RAyugramApp, chat:i64) {
    if app.peer_info.chat==Some(chat) {
        app.peer_info.members.clear();
        app.peer_info.members_next=None;
        app.peer_info.member_loaded=false;
        request_members(app,chat,0);
    }
}

fn request_members(app: &mut RAyugramApp, chat: i64, offset: i32) {
    request(
        app,
        chat,
        Request::Members {
            query: app.peer_info.member_query.clone(),
            offset,
        },
    );
}

enum Action {
    EditSelf,
    Picture(avatar::Choice),
    AddContact,
    EditContact,
    DeleteContact,
    ShareContact,
    Earnings(crate::telegram::peer_info::earn::Query),
    PersonBlock,
    ProfileDate,
    ProfileQr,
    OpenSimilar(i64),
    OpenCommon(i64),
    SimilarPremium,
    Item(i32, media::commands::Choice),
    ForwardMedia(Box<super::forwarding::Handoff>),
    Shared(Category, bool),
    LinkedChannel(i64),
    Bot(bot::Action),
    Close,
    Back,
    Reload,
    OverviewAgain,
    View(View),
    Chat,
    ChannelWindow,
    Member(i64),
    MemberMenu(Box<super::channel_tools::admins::MemberAction>),
    Manage,
    Invite,
    VoiceChat(bool),
    Phone(bool),
    Admins,
    Discussion,
    Direct,
    Gift,
    Collectible(String),
    Present(gifts::Event),
    Track(playlist::Event),
    PublicName(String, usernames::Choice),
    Rating,
    Premium,
    Personal(bool),
    Export,
    Leave,
    Report,
    Folder(super::settings_folders::menu::Choice),
    Statistics,
    Boosts,
    ChannelMenu(channel_settings::Mode),
    Music(super::extras::music::Action),
    SaveTtl(i32),
    GlobalTtl,
    MuteFor(i32),
    Sounds,
    Period,
    Mute(bool),
    Tone(crate::telegram::channel_tools::Tone),
    MemberSearch,
    SubmitMemberSearch,
    LoadMore,
    OpenMessage(i32),
    MediaSearch,
    Zoom(i32),
    Calendar(Option<chrono::NaiveDate>),
    CalendarPicker(Option<chrono::NaiveDate>),
    CalendarViewport {
        month: chrono::NaiveDate,
        offset: f32,
    },
    CalendarLoad(chrono::NaiveDate),
    CalendarJump(i32),
    CopyId(String),
    Preview(i32),
    Publications,
    StoriesViewer,
    Link(rich_text::TextLink),
    Cover(crate::telegram::stickers::Item),
    Thumbnail(i32, i64),
    SeenThumbnail(i32),
}

pub(super) fn end_story_card(app:&mut RAyugramApp) {
    if app.peer_info.short.is_some(){
        app.peer_info=app.peer_info.parent_profile.take().map(|p|*p).unwrap_or_default();
    }
    app.story_view.viewer_card=false;
}
pub(super) fn show_story_card(root:&mut egui::Ui,app:&mut RAyugramApp){
    if let Some(chat)=app.peer_info.linked.clone() && app.peer_info.short.is_some(){
        short::show(root,app,&chat);
    }
    app.story_view.viewer_card=app.peer_info.short.is_some();
}
/// A status clicked in the message list has no profile below its gift dialog.
/// The parent chat only provides context for the account-scoped page request.
pub(super) fn author_status(app: &mut RAyugramApp, chat: i64, slug: Option<String>) {
    if app.ayu.streamer_mode || app.ayu.hide_premium_statuses { return; }
    let Some(slug) = slug else {
        app.open_settings(super::SettingsPage::Premium);
        app.store_settings.emoji_status_preview();
        return;
    };
    let Some(parent) = app.chats.iter().chain(&app.archived_chats)
        .find(|c| c.id == chat).cloned() else { return; };
    app.peer_info = State {
        chat: Some(chat),
        linked: Some(parent),
        standalone_gift: true,
        gift: Some(decorations::Gift::new(slug.clone())),
        ..Default::default()
    };
    request(app, chat, Request::Gift { slug, status_owner: None });
}

pub(super) fn show_overlay(root: &mut egui::Ui, app: &mut RAyugramApp) {
    if app.show_settings && (app.peer_info.editing_self || app.privacy_overview.standalone_timer) {
        return;
    }
    if app.peer_info.short.is_some() && let Some(mut parent)=app.peer_info.parent_profile.take() {
        std::mem::swap(&mut *parent,&mut app.peer_info);
        draw_overlay(root,app,true,false);
        std::mem::swap(&mut *parent,&mut app.peer_info);
        app.peer_info.parent_profile=Some(parent);
    }
    if app.story_view.viewer_card{return;}
    draw_overlay(root,app,false,false);
}

fn profile_body(ui: &mut egui::Ui, app: &mut RAyugramApp, chat: &Chat, width: f32, height: f32, bottom: f32, actions: &mut Vec<Action>) {
    let id = chat.id;
    ui.set_max_size(vec2(width, height));
    ui.set_min_width(width);
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let view = match app.peer_info.view {
        View::Ttl => View::Details,
        view => view,
    };
    if view == View::Details {
        cover_scroll::show(ui, app, chat, height, bottom, actions);
        return;
    }
    let links_search = shared::links_search(&app.peer_info);
    if view==View::Playlist {
        media::commands::prepare(app,chat,Category::Music);
        playlist::sync(app,id);
    }
    if let View::Media(kind) = view {
        media::commands::prepare(app, chat, kind);
    }
    if let View::Media(kind) = view && !app.peer_info.gallery.selected.is_empty() {
        media::commands::header(ui, app, chat, kind, actions);
    } else if view != View::Details {
        let caption = if view==View::Playlist && app.peer_info.mine {
            "Ваш плейлист"
        } else if view == View::Gifts && gifts::picking(app) {
            "Добавить подарки"
        } else if app.peer_info.earn.as_deref().is_some_and(|screen|screen.programs) {
            "Партнёрские программы"
        } else {view_title(view)};
        let header = navigation_bar(ui, caption, &app.peer_info, actions);
        if view == View::Gifts {
            gifts::header(ui, app, header, actions);
        }
        if let View::Media(kind) = view {
            media::toolbar(ui, app, kind, header, actions);
        }
    }
    if matches!(view, View::Earn | View::Revenue) {
        let remaining = (height - if app.peer_info.side {54.} else {56.}).max(64.);
        earn::page(ui, app, chat, remaining, actions);
        return;
    }
    let common_search = view == View::Common && app.peer_info.common.searching();
    if common_search {
        app.peer_info.common.search(ui);
    } else if view == View::Members {
        let focus = std::mem::take(&mut app.peer_info.member_search);
        if media::search_field(
            ui,
            &mut app.peer_info.member_input,
            focus,
            "profile-member-search",
        ) {
            actions.push(Action::SubmitMemberSearch);
        }
    } else if links_search {
        if media::search_field(
            ui,
            &mut app.peer_info.gallery.input,
            false,
            "profile-link-search",
        ) {
            actions.push(Action::MediaSearch);
        }
    }
    let search_height = if view == View::Members || links_search || common_search {
        46.
    } else {
        0.
    };
    let scroll_id = match view {
        View::Media(_) => app.peer_info.gallery.scroll_revision,
        View::Gifts => app.peer_info.gifts.revision,
        View::Playlist => app.peer_info.playlist.revision,
        _ => 0,
    };
    let output = egui::ScrollArea::vertical()
        .id_salt(("profile-page", id, view_title(view), scroll_id))
        .max_height((height - if app.peer_info.side { 54. } else { 56. } - search_height).max(64.))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            match view {
                View::Details => unreachable!(),
                View::Media(kind) => media::page(ui, app, chat, kind, actions),
                View::Members => members_page(ui, app, chat, true, actions),
                View::Revenue | View::Earn => unreachable!(),
                View::Ttl => unreachable!(),
                View::Similar => similar::page(ui, app, id, actions),
                View::Common => common::page(ui, app, actions),
                View::Gifts => gifts::page(ui, app, actions),
                View::Playlist => playlist::page(ui, app, chat, actions),
            }
        });
    if view != View::Details
        && view != View::Similar
        && output.state.clamped_offset().y + output.inner_rect.height() + 100.
            >= output.content_size.y
        && can_load_more(&app.peer_info, view)
    {
        actions.push(Action::LoadMore);
    }
}

fn draw_overlay(root: &mut egui::Ui, app: &mut RAyugramApp, background: bool, side: bool) {
    app.peer_info.side = side;
    if root.input(|i| i.pointer.any_pressed()) || background {
        app.peer_info.profile_date.dismiss();
    }
    let Some(id) = app.peer_info.chat else {
        return;
    };
    let Some(chat) = app.peer_info.linked.clone().or_else(|| {
        app.chats
            .iter()
            .chain(&app.archived_chats)
            .find(|chat| chat.id == id)
            .cloned()
    }) else {
        return;
    };
    if app.peer_info.standalone_gift {
        // AyuGram hides the gift while its short owner card is on top.
        // In particular the Escape for that card must not dismiss both.
        if background { return; }
        decorations::dialog(root,app,&chat);
        if app.peer_info.standalone_gift && app.peer_info.gift.is_none() {
            app.peer_info = State::default();
        }
        return;
    }
    if app.peer_info.short.is_some() {
        short::show(root,app,&chat);
        return;
    }
    if !background && channel_settings::profile_stories(root,app,id,side) {return;}
    if let Some(mut stats)=app.peer_info.statistics.take() {
        if stats.show(root,app,true,side,background) && app.peer_info.chat==Some(chat.id) {
            app.peer_info.statistics=Some(stats);
        }
        return;
    }
    if app.peer_info.join_requests.is_some() {
        join_requests::show(root,app,&chat,background,side);
        return;
    }
    if app.peer_info.boosts.is_some() {
        boosts::show(root,app,&chat,background,side);
        return;
    }
    if !background && bot::receive(app,&chat) {return;}
    if !background && app.peer_info.bot.program_visible() {
        bot::show(root, app, &chat);
        return;
    }
    let body = super::window::body_rect(root);
    let (width, inset) = super::ayu_settings::layer_size(body, 392.);
    // Info::LayerWidget uses equal margins. The upper border is part of
    // the layer, it should not consume another pixel below the content.
    let top = if inset > 0. && matches!(app.peer_info.view, View::Details | View::Common | View::Gifts | View::Playlist | View::Media(_) | View::Earn | View::Revenue) {
        inset + 1.
    } else {
        inset
    };
    let bottom = if matches!(app.peer_info.view, View::Similar | View::Common | View::Earn | View::Revenue) { inset } else { 0. };
    let height = (body.height() - top - bottom).max(120.);
    let modal_id = egui::Id::unique("peer-profile-overlay");
    let mut actions = Vec::new();
    let modal = if app.peer_info.timer.is_some_and(|draft| draft.direct) {
        None
    } else if side {
        let size = root.available_size();
        profile_body(root, app, &chat, size.x, size.y, 0., &mut actions);
        None
    } else {
        Some(egui::Modal::new(modal_id)
            .area(
                egui::Modal::default_area(modal_id)
                    .constrain_to(body)
                    .default_size(vec2(width, height))
                    .anchor(Align2::CENTER_TOP, vec2(0., top)),
            )
            .frame(egui::Frame::new().fill(color("windowBg")).corner_radius(6.))
            .backdrop_color(color("layerBg"))
            .show(root.ctx(), |ui| profile_body(ui, app, &chat, width, height, inset, &mut actions)))
    };
    if background{return;}
    if super::stories::is_open(app) { return; }
    if app.peer_info.mine && app.peer_info.view==View::Details && channel_settings::own_child(root,app) {return;}
    if app.profile_gallery.is_some() || avatar::overlay(root,app,&chat) { return; }
    if earn::overlay(root,app,&chat) { return; }
    if usernames::overlay(root, app, &chat) {
        show_id_toast(root, &mut app.peer_info);
        return;
    }
    if app.peer_info.contact_jump {
        app.peer_info = State::default();
        app.select_discovered_chat(chat);
        return;
    }
    if app.peer_info.contact.is_some() || app.peer_info.contact_action.is_some() {
        if app.peer_info.contact.is_some() {contact::show(root, app, &chat);}
        contact::prompt(root, app, &chat);
        return;
    }
    if matches!(app.peer_info.view, View::Media(_)) && media::commands::warning(root, app) { return; }
    if app.peer_info.gifts.managing() && gifts::overlay(root, app, &chat) { return; }
    if app.peer_info.gift.is_some() || app.peer_info.rating_open{
        decorations::dialog(root,app,&chat);
        show_id_toast(root, &mut app.peer_info);
        return;
    }
    if app.peer_info.view == View::Gifts && gifts::overlay(root, app, &chat) { return; }
    if app.peer_info.view==View::Playlist && playlist::overlay(root,app,&chat){return;}
    if let View::Media(kind) = app.peer_info.view
        && (app.peer_info.gallery.calendar.is_some() || app.media_viewer.is_some())
    {
        let mut overlay_actions = Vec::new();
        media::overlay(root, app, &chat, kind, &mut overlay_actions);
        actions.splice(0..0, overlay_actions);
    } else if app.peer_info.view==View::Ttl {
        menu::timer::dialog(root, app, &chat, &mut actions);
    } else if app.peer_info.bot.dialog.is_some() && app.peer_info.earn.is_none() {
        bot::show(root,app,&chat);
    } else if app.message_report.is_none() && app.delete_candidate.is_none()
        && !app.forwarding.selecting() && !super::history_menu::confirming_profile(app,id)
        && !super::settings_notifications::editing_profile(app,id)
        && app.peer_qr.is_none()
        && let Some(modal) = modal.filter(|m| m.should_close()) {
        if !modal.backdrop_response.clicked() && (app.peer_info.view!=View::Details || app.peer_info.parent_profile.is_some()) {
            // Escape backs out of the shared list even if it has checked
            // rows. The small cross in its toolbar only clears the checks.
            if matches!(app.peer_info.view,View::Media(Category::Voice|Category::Music)) {
                app.peer_info.gallery.selected.clear();
            }
            apply(app,&chat,Action::Back);
        } else if modal.backdrop_response.clicked(){
            apply(app,&chat,Action::Close);
        } else {
            app.peer_info = State::default();
        }
        return;
    }
    show_id_toast(root, &mut app.peer_info);
    for action in actions {
        if app.peer_info.chat != Some(id) {
            break;
        }
        if side && matches!(action, Action::Close) {
            app.profile_side.toggle = true;
            root.ctx().request_repaint();
            break;
        }
        apply(app, &chat, action);
    }
}

fn apply(app: &mut RAyugramApp, chat: &Chat, action: Action) {
    let id = chat.id;
    match action {
        Action::EditSelf => {
            if id == app.account.id && app.peer_info.mine {
                app.peer_info.editing_self = true;
                app.open_settings(super::SettingsPage::Account);
            }
        }
        Action::Picture(avatar::Choice::View) if app.peer_info.mine => super::media_view::profile::open(app),
        Action::Picture(choice) => avatar::apply(app, chat, choice),
        Action::AddContact => contact::open(app, chat),
        Action::EditContact => contact::edit(app,chat),
        Action::DeleteContact => contact::delete(app,chat),
        Action::ShareContact => contact::share(app,chat),
        Action::OpenCommon(id) => common::open(app, id),
        Action::Earnings(query) => request(app, id, Request::Earn(query)),
        Action::PersonBlock => block::activate(app, chat),
        Action::ProfileDate => dates::activate(app, chat),
        Action::OpenSimilar(target) => {
            if let Some(peer) = similar::list(app, id)
                .and_then(|list| list.peers.iter().find(|p| p.id == target)).cloned()
            {
                app.peer_info = State::default();
                app.select_discovered_chat(peer);
            }
        }
        Action::SimilarPremium => {
            if similar::locked(app, id) {
                app.peer_info = State::default();
                app.open_settings(super::SettingsPage::Premium);
            }
        }
        Action::ProfileQr => {
            let info = app.peer_info.result.as_ref().and_then(|r| r.as_ref().ok());
            if let Some(link) = profile_link(chat, info) {
                super::peer_qr::peer(app, chat, &link);
            }
        }
        Action::Item(message, op) => media::commands::apply(app, chat, message, op),
        Action::ForwardMedia(destination) => destination.install(app),
        Action::Bot(action) => bot::apply(app,chat,action),
        Action::PublicName(name, choice) => usernames::apply(app, chat, name, choice),
        Action::Present(event) => gifts::apply_event(app, chat, event),
        Action::Track(event) => playlist::perform(app,chat,event),
        Action::Collectible(slug)=>{
            app.peer_info.gift=Some(decorations::Gift::new(slug.clone()));
            let status_owner = (app.peer_info.mine && app.peer_info.view==View::Details
                && id==app.account.id).then_some(id);
            request(app,id,Request::Gift { slug, status_owner });
        }
        Action::Premium=>{
            app.peer_info=State::default();
            app.open_settings(super::SettingsPage::Premium);
            app.store_settings.emoji_status_preview();
        }
        Action::Rating=>app.peer_info.rating_open=true,
        Action::Personal(window)=>decorations::open_channel(app,window),
        Action::Close => {
            if app.peer_info.in_settings() && app.show_settings {
                super::ayu_settings::close_panel(app);
            }
            app.peer_info = State::default();
        }
        Action::Back if app.peer_info.view == View::Gifts && gifts::picking(app) => {
            gifts::apply_event(app, chat, gifts::Event::Finish(false));
        }
        Action::Back if app.peer_info.view == View::Ttl => menu::timer::cancel(app),
        Action::Back if app.peer_info.view==View::Details=>{
            app.peer_info=app.peer_info.parent_profile.take().map(|p|*p).unwrap_or_default();
            if app.peer_info.chat.is_some() && app.peer_info.view == View::Details {
                app.peer_info.badge_started = Some(Instant::now());
            }
        }
        Action::Back if matches!(app.peer_info.view,View::Media(_)) && !app.peer_info.gallery.selected.is_empty() => {
            app.peer_info.gallery.selected.clear();
        }
        Action::Back if app.peer_info.from_viewer => app.peer_info=Default::default(),
        Action::Back if app.peer_info.earn.as_deref().is_some_and(|screen|screen.programs) => {
            if let Some(screen)=app.peer_info.earn.as_mut(){screen.programs=false;}
        }
        Action::Back => {
            app.peer_info.earn = None;
            app.peer_info.gallery.files = None;
            if app.peer_info.view == View::Members && !app.peer_info.member_query.is_empty() {
                app.peer_info.member_input.clear();
                app.peer_info.member_query.clear();
                app.peer_info.members.clear();
                app.peer_info.member_loaded = false;
                app.peer_info.members_next = None;
                request_members(app, id, 0);
            }
            app.peer_info.view = View::Details;
            app.peer_info.badge_started = Some(Instant::now());
        }
        Action::Reload => request_info(app, id),
        Action::OverviewAgain => {
            let info = app
                .peer_info
                .result
                .as_ref()
                .and_then(|result| result.as_ref().ok());
            request(
                app,
                id,
                if app.peer_info.mine {
                    Request::OwnOverview { dark: super::name_color::is_dark(), archive: !app.ayu.disable_stories }
                } else { Request::Overview {
                    stories: info.is_some_and(|info| info.stories_available),
                    balance: info.is_some_and(|info| info.show_balance),
                    ton: info.is_some_and(|info| info.can_view_revenue),
                    dark: super::name_color::is_dark(),
                } },
            );
        }
        Action::Shared(kind, separate) => {
            if !app.show_shared_media(chat, kind, separate) {
                apply(app, chat, Action::View(View::Media(kind)));
            }
        }
        Action::View(view) => {
            if view == View::Gifts {
                gifts::open(app, id);
            } else if view == View::Common {
                app.peer_info.common = common::List::default();
                common::load(app, id);
            } else if let View::Media(kind) = view {
                app.peer_info.gallery.input.clear();
                app.peer_info.gallery.query.clear();
                media::load(app, id, kind, 0);
            } else if matches!(view, View::Revenue | View::Earn) {
                app.peer_info.earn = Some(Box::default());
                request(app, id, Request::Earn(earn::overview(view)));
            } else if view == View::Members
                && !app.peer_info.member_loaded
                && app.peer_info.member_pending.is_none()
            {
                request_members(app, id, 0);
            } else if view == View::Ttl {
                if !menu::timer::begin(app, chat) { return; }
            }
            app.peer_info.view = view;
        }
        Action::MemberSearch => {
            app.peer_info.member_search = true;
            app.peer_info.view = View::Members;
            if !app.peer_info.member_loaded && app.peer_info.member_pending.is_none() {
                request_members(app, id, 0);
            }
        }
        Action::SubmitMemberSearch => {
            app.peer_info.members.clear();
            app.peer_info.member_loaded = false;
            app.peer_info.members_next = None;
            app.peer_info.member_query = app.peer_info.member_input.trim().to_owned();
            request_members(app, id, 0);
        }
        Action::LoadMore => match app.peer_info.view {
            View::Common => common::load(app, id),
            View::Gifts => gifts::load(app, id),
            View::Playlist => playlist::load(app, id),
            View::Media(kind) => media::request_more(app, id, kind),
            View::Members | View::Details => {
                request_members(app, id, app.peer_info.members_next.unwrap_or(0))
            }
            View::Revenue | View::Earn | View::Similar | View::Ttl => {}
        },
        Action::LinkedChannel(parent) => app.open_peer_link(PeerTarget::Id(parent), Destination::Chat),
        Action::ChannelWindow => {
            if app.peer_info.in_settings() && app.show_settings { super::ayu_settings::close_panel(app); }
            app.peer_info = State::default();
            app.remember_discovered_chat(chat.clone());
            app.open_peer_window(id);
        }
        Action::Chat => {
            if app.peer_info.in_settings() && app.show_settings { super::ayu_settings::close_panel(app); }
            app.peer_info = State::default();
            if app.selected_chat != Some(id) {
                app.select_discovered_chat(chat.clone());
            }
        }
        Action::Member(member) => {
            if let Some(row)=app.peer_info.members.iter().find(|m|m.participant.id==member){
                let user=row.participant.clone();
                open_member(app,&user);
            }
        }
        Action::MemberMenu(action)=>action.apply(app,id),
        Action::Discussion => {
            let peer = app
                .peer_info
                .result
                .as_ref()
                .and_then(|result| result.as_ref().ok())
                .and_then(|info| info.discussion.clone());
            if let Some(peer) = peer {
                app.peer_info = State::default();
                app.open_discovered_peer(&peer);
            }
        }
        Action::Invite => channel_settings::open(app, chat, channel_settings::Mode::Invite),
        Action::Manage => channel_settings::open(app, chat, channel_settings::Mode::Manage),
        Action::VoiceChat(active) => {
            super::calls::group(app,chat.id,chat.broadcast,!active,false);
        }
        Action::Phone(private) => {
            if private {
                app.status_notice=Some((format!("Не удалось позвонить пользователю {} из-за его настроек конфиденциальности.",chat.title),std::time::Instant::now()));
            } else {super::calls::preview(app,chat.id,chat.title.clone());}
        }
        Action::Admins => {
            app.peer_info = State::default();
            if app.selected_chat != Some(id) {
                app.select_discovered_chat(chat.clone());
            }
            channel_tools::open(app, id, channel_tools::Mode::Admins);
        }
        Action::Sounds => super::settings_notifications::open_peer_editor(app,chat,true),
        Action::Period => super::settings_notifications::open_peer_editor(app,chat,false),
        Action::MuteFor(seconds) => app.mute_channel_for(id,i64::from(seconds)),
        Action::Direct => {
            let peer = app
                .peer_info
                .result
                .as_ref()
                .and_then(|result| result.as_ref().ok())
                .and_then(|info| info.direct.clone())
                .or_else(|| channel_tools::direct(app, id).cloned());
            app.peer_info = State::default();
            if let Some(peer) = peer {
                app.open_discovered_peer(&peer);
            } else if let Some(inbox) = app.managed_direct_inbox(id) {
                app.select_chat(inbox);
            }
        }
        Action::Gift => {
            app.peer_info = State::default();
            super::settings_store::gift_to(app, chat);
        }
        Action::Export => {
            app.peer_info = State::default();
            super::history_menu::export(app, chat, app.context.clone());
        }
        Action::Leave => super::history_menu::confirm_leave(app, chat),
        Action::Report => {
            super::history_menu::open_report(app, id);
        }
        Action::Folder(choice) => super::settings_folders::menu::apply(app, id, choice),
        Action::Statistics => channel_tools::statistics::open_profile(app,chat),
        Action::Boosts => boosts::open(app,chat),
        Action::ChannelMenu(channel_settings::Mode::Stories) => channel_settings::open_profile_stories(app,chat,false,app.peer_info.side),
        Action::ChannelMenu(mode) => {
            app.peer_info = State::default();
            channel_settings::open(app, chat, mode);
        }
        Action::Music(action)=>super::extras::music::apply(app,action),
        Action::SaveTtl(period) => menu::timer::save(app, chat, period),
        Action::GlobalTtl => {
            menu::timer::cancel(app);
            app.open_settings(super::SettingsPage::HistoryTtl);
            app.privacy_overview.standalone_timer = true;
        }
        Action::Mute(muted) => app.set_channel_muted(id, muted),
        Action::Tone(tone) => app.set_chat_tone(id, tone),
        action @ (Action::OpenMessage(_) | Action::Link(_)) if app.peer_info.standalone => {
            app.peer_info.navigation = Some(Box::new(shared::Navigation::new(id, action)));
        }
        Action::OpenMessage(message) => {
            app.peer_info = State::default();
            app.open_saved_original(id, message);
        }
        Action::MediaSearch => {
            if let View::Media(kind) = app.peer_info.view
                && app.peer_info.gallery.input.trim() != app.peer_info.gallery.query
            {
                app.peer_info.gallery.query = app.peer_info.gallery.input.trim().to_owned();
                media::load(app, id, kind, 0);
            }
        }
        Action::Zoom(step) => {
            app.settings.profile_media_zoom = step;
            app.peer_info.gallery.jump = app
                .peer_info
                .gallery
                .anchor
                .map(|id| (id, egui::Align::Center));
            app.settings_save_after =
                Some(std::time::Instant::now() + std::time::Duration::from_millis(500));
        }
        Action::Calendar(date) => {
            if matches!(
                app.peer_info.view,
                View::Media(Category::Photos | Category::Videos)
            ) {
                app.peer_info.gallery.set_calendar(date);
            }
        }
        Action::CalendarPicker(date) => app.peer_info.gallery.calendar_picker = date,
        Action::CalendarViewport { month, offset } => {
            app.peer_info.gallery.calendar = Some(month);
            app.peer_info.gallery.calendar_offset = offset;
            app.peer_info.gallery.calendar_scroll_to = None;
        }
        Action::CalendarLoad(month) => {
            if let View::Media(kind) = app.peer_info.view {
                app.peer_info.gallery.calendar_errors.remove(&month);
                media::load_calendar_month(app, id, kind, month);
            }
        }
        Action::CopyId(value) => {
            app.context.copy_text(value);
            app.peer_info.id_copied_at = Some(Instant::now());
        }
        Action::CalendarJump(message) => {
            if let View::Media(kind) = app.peer_info.view {
                app.peer_info.gallery.set_calendar(None);
                if app
                    .peer_info
                    .media
                    .iter()
                    .any(|item| item.message.id == message)
                {
                    app.peer_info.gallery.jump = Some((message, egui::Align::Min));
                } else {
                    media::load(app, id, kind, message.saturating_add(1));
                }
            }
        }
        Action::Preview(message) => super::media_view::open_gallery(app, chat.clone(), message),
        Action::Publications => channel_settings::open_profile_stories(app,chat,true,app.peer_info.side),
        Action::StoriesViewer => {
            super::stories::open(app, id);
        }
        Action::Link(link) => {
            link.open(app);
        }
        Action::Cover(item) => {
            app.emoji_panel.media.request_preview(&item);
            for command in std::mem::take(&mut app.emoji_panel.media.commands) {
                app.send(command);
            }
        }
        Action::Thumbnail(message, media) => {
            if !app.loading_media.contains(&(id, message)) && app.loading_media.len() < 12 {
                app.load_media(id, message, media);
            }
        }
        Action::SeenThumbnail(message) => app.touch_media((id, message)),
    }
}

fn self_sections(ui:&mut egui::Ui,app:&mut RAyugramApp,chat:&Chat,archive:i32,actions:&mut Vec<Action>) {
    let gifts = gifts::total(app).unwrap_or_else(||app.peer_info.result.as_ref().and_then(|r|r.as_ref().ok()).map_or(0,|i|i.gift_count));
    let archive = if app.ayu.disable_stories {0} else {archive};
    let recent=app.stories.iter().find(|v|v.chat_id==chat.id && !app.ayu.disable_stories).map(|v|v.story_ids()).unwrap_or_default();
    if gifts>0 || archive>0 || !recent.is_empty() {
        divider(ui);
        ui.add_space(7.);
        if gifts>0 && row(ui,"menu/gift_premium","Подарки",Some(&gifts.to_string())).clicked(){
            actions.push(Action::View(View::Gifts));
        }
        if archive>0 && row(ui,"info/info_stories_archive","Архив историй",Some(&archive.to_string())).clicked(){
            actions.push(Action::ChannelMenu(channel_settings::Mode::Stories));
        }
        if !recent.is_empty() {
            let response=row(ui,"info/info_stories_recent","Недавние истории",None);
            super::stories::recent_covers(ui,app,response.rect,&recent);
            if response.clicked(){actions.push(Action::StoriesViewer);}
        }
        ui.add_space(1.);
    }
    if !app.ayu.disable_stories { channel_settings::own_stories(ui,app,chat); }
}

fn details(ui: &mut egui::Ui, app: &mut RAyugramApp, chat: &Chat, actions: &mut Vec<Action>) {
    if chat.broadcast { super::extras::load_similar(app, chat.id); }
    let info = app
        .peer_info
        .result
        .as_ref()
        .and_then(|result| result.as_ref().ok());
    let overview = app
        .peer_info
        .overview
        .as_ref()
        .and_then(|result| result.as_ref().ok());
    let mut toggle_phone=false;
    if !app.ayu.streamer_mode && let Some(document)=info.and_then(|i|i.music.as_ref()) {
        if let Some(action)=super::extras::music::button(ui,app,document) {
            actions.push(Action::Music(action));
        }
    }
    let bot = info.and_then(|i|i.bot.as_ref());
    if bot.is_some() && let Some(info)=info && !info.bio.is_empty() && !app.ayu.streamer_mode {
        bio_padded(ui, chat, info, actions, false);
    }
    if let Some(data)=info && !app.ayu.streamer_mode {
        decorations::personal_channel(ui,app,data,actions);
        if let Some(phone)=data.phone.as_deref().filter(|p|!p.is_empty()) {
            let number=profile::format_phone(phone);
            toggle_phone = fields::number(ui, app, chat.id, &number);
        } else if chat.kind==ChatKind::Private && data.username().is_none() && data.bio.is_empty() {
            field(ui,crate::telegram::settings_security::labels::tr("lng_info_mobile_hidden","Скрыт"),"Телефон",false);
        }
    }
    let profile_visible = !app.ayu.streamer_mode;
    if chat.kind != ChatKind::Private && profile_visible {
        usernames::field(ui, chat, info, actions);
    }
    if bot.is_none() && let Some(data) = info.filter(|i| profile_visible && !i.bio.is_empty()) {
        bio_padded(ui, chat, data, actions, false);
    }
    if chat.kind == ChatKind::Private && profile_visible {
        usernames::field(ui, chat, info, actions);
    }
    if let Some(date) = info.filter(|_| profile_visible).and_then(|i| i.birthday.as_ref()) {
        fields::birthday(ui, app, chat, date, actions);
    }
    if let Some(data)=info.filter(|_|profile_visible).and_then(|i|i.business.as_deref()) {
        business::show(ui,&mut app.peer_info.business,data);
    }
    peer_id(ui, app, chat, info, actions);
    let has_app=bot.is_some_and(|b|b.has_app);
    if has_app {
        bot::launch_row(ui, actions);
    } else if chat.broadcast && !(app.peer_info.side && app.selected_chat == Some(chat.id)) {
        ui.add_space(6.);
        let hit = text_action(ui, "ОТКРЫТЬ КАНАЛ", 38.);
        if shared::separate_click(ui, app, &hit) {
            actions.push(Action::ChannelWindow);
        } else if hit.clicked() {
            actions.push(Action::Chat);
        }
        ui.add_space(6.);
    } else if contact::details(app, chat).is_some() {
        // Finish the labelled information block before the main action.
        ui.add_space(6.);
        if text_action(ui, "ДОБАВИТЬ КОНТАКТ", 38.).clicked() {
            actions.push(Action::AddContact);
        }
        ui.add_space(6.);
    } else {
        ui.add_space(if chat.kind == ChatKind::Private && bot.is_none() {
            fields::SECTION_PADDING
        } else { 12. });
    }
    match &app.peer_info.result {
        Some(Err(error)) => error_row(ui, error, Action::Reload, actions),
        None => spinner(ui),
        _ => {}
    }
    if app.peer_info.mine {
        let archive = overview.and_then(|o|o.stories).unwrap_or(0);
        if let Some(Err(error)) = &app.peer_info.overview {
            error_row(ui,error,Action::OverviewAgain,actions);
        }
        if toggle_phone {super::settings_profile::phone::toggle(app);}
        if profile_visible {
            self_sections(ui, app, chat, archive, actions);
        }
        return;
    }
    let similar_count = chat.broadcast.then(|| similar::count(app, chat.id)).unwrap_or(0);
    let common_count = info.filter(|_|profile_visible && chat.id!=app.account.id).map_or(0,|i|i.common_count);
    let gift_count = info.filter(|_|profile_visible).map_or(0,|i|gifts::total(app).unwrap_or(i.gift_count));
    if gift_count > 0 || common_count > 0 || similar_count > 0 || overview.is_some_and(|o| {
        o.stories.is_some_and(|count| count > 0) || !o.counters.is_empty()
    }) {
        if !has_app { divider(ui); }
        ui.add_space(7.);
        if gift_count > 0 { gifts::profile_row(ui, app, gift_count, actions); }
        if let Some(overview) = overview {
            if let Some(count) = overview.stories.filter(|count| *count > 0 && !app.ayu.disable_stories && !app.ayu.streamer_mode) {
                if row(
                    ui,
                    "info/info_media_stories",
                    &count_text(count, ["публикация", "публикации", "публикаций"]),
                    None,
                )
                .clicked()
                {
                    actions.push(Action::Publications);
                }
            }
            for kind in Category::ALL {
                let Some((_, count)) = overview.counters.iter().find(|(item, _)| *item == kind)
                else {
                    continue;
                };
                let (icon, noun) = category_row(kind);
                let hit = row(ui, icon, &count_text(*count, noun), None);
                shared::handle(ui, app, chat, kind, &hit, actions);
            }
        }
        if common_count > 0 && row(
            ui, "info/info_common_groups",
            &count_text(common_count, ["общая группа", "общие группы", "общих групп"]), None,
        ).clicked() {
            actions.push(Action::View(View::Common));
        }
        if similar_count > 0 && row(
            ui,
            "menu/channel",
            &count_text(similar_count, ["похожий канал", "похожих канала", "похожих каналов"]),
            None,
        ).clicked() {
            actions.push(Action::View(View::Similar));
        }
        ui.add_space(7.);
    }
    if let Some(Err(error)) = &app.peer_info.overview {
        error_row(ui, error, Action::OverviewAgain, actions);
    }
    if let Some(info) = info {
        let can_report = info.can_report;
        let balance = overview.and_then(|data| data.balance.as_deref()).filter(|s| info.show_balance && positive_balance(s));
        let ton = overview.and_then(|data| data.ton).filter(|n| info.can_view_revenue && *n > 0);
        if chat.broadcast && info.members.is_some()
            && (info.members_available || info.admins.is_some_and(|n| n > 0) || balance.is_some() || ton.is_some())
        {
            divider(ui);
            // SectionStack surrounds SetupChannelMembersAndManage's own skips.
            ui.add_space(14.);
            if info.members_available
                && let Some(count) = info.members
            {
                let can_invite = info.rights.is_some_and(|rights| rights.invite_members);
                let (rect, response) = profile_row(
                    ui,
                    "info/info_members",
                    &count_text(count, ["подписчик", "подписчика", "подписчиков"]),
                    None,
                    if can_invite { 52. } else { 0. },
                );
                if response.clicked() {
                    actions.push(Action::View(View::Members));
                }
                if can_invite
                    && trailing(ui, rect, "info/info_add_member", "Добавить подписчиков", 0.)
                        .clicked()
                {
                    actions.push(Action::Invite);
                }
            }
            if let Some(count) = info.admins.filter(|count| *count > 0)
                && row(
                    ui,
                    "menu/admin",
                    &count_text(
                        count,
                        ["администратор", "администратора", "администраторов"],
                    ),
                    None,
                )
                .clicked()
            {
                actions.push(Action::Admins);
            }
            if (balance.is_some() || ton.is_some()) && balance_row(ui, balance, ton).clicked() {
                actions.push(Action::View(View::Earn));
            }
            ui.add_space(14.);
        } else if chat.kind == ChatKind::Group && !chat.direct_messages && info.members_available {
            divider(ui);
            members_page(ui, app, chat, false, actions);
            ui.add_space(24.);
            return;
        }
        if let Some(b)=bot {
            bot::actions(ui,chat,b,info,overview,actions);
            if let Some(err)=&app.peer_info.bot.error && app.peer_info.bot.dialog.is_none(){
                ui.colored_label(color("attentionButtonFg"),err);
            }
        }
        let joined = chat.broadcast && !chat.direct_messages && info.rights.is_some_and(|r| r.joined);
        if joined || can_report {
            if chat.broadcast {
                divider(ui);
                ui.add_space(7.);
            } else {
                ui.add_space(8.);
            }
            if joined && row(ui, "info/info_leave", "Покинуть канал", None).clicked() {
                actions.push(Action::Leave);
            }
            if can_report && row(ui, "info/info_report", "Пожаловаться", None).clicked() {
                actions.push(Action::Report);
            }
            if bot.is_none() { ui.add_space(if chat.broadcast {13.} else {7.}); }
        }
        if let Some(b)=bot.filter(|b|b.blockable) {
            if row(ui,if b.blocked {"menu/restart_bot"}else{"info/info_block"},bot::block_label(b),None).clicked() {
                actions.push(Action::Bot(bot::Action::Block));
            }
            ui.add_space(7.);
        }
        if chat.kind==ChatKind::Private {
            block::action_row(ui,app,chat,actions);
            ui.add_space(6.);
        }
    }
    if toggle_phone{super::settings_profile::phone::toggle(app);}
}

fn cover(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    info: Option<&Info>,
    overview: Option<&Overview>,
    cover: Rect,
    actions: &mut Vec<Action>,
) {
    let rights = info
        .and_then(|info| info.rights)
        .or_else(|| channel_tools::menu_rights(app, chat.id));
    let muted = app.alert_muted(chat.id,crate::telegram::settings_notifications::Category::for_chat(chat));
    let mut buttons = Vec::new();
    let bot = info.and_then(|i|i.bot.as_ref());
    if chat.kind == ChatKind::Private && (chat.id != app.account.id || app.peer_info.parent_profile.is_some()) {
        buttons.push(("Чат", "message", Some(Action::Chat)));
    }
    if chat.direct_messages && let Some(parent) = app.linked_channel(chat.id) {
        buttons.push(("Канал", "message", Some(Action::LinkedChannel(parent.id))));
    }
    if chat.id != app.account.id
        && (app.can_change_notify(chat.id) || rights.is_some_and(|rights| rights.joined))
    {
        buttons.push(("Звук", if muted { "unmute" } else { "mute" }, None));
    }
    if !app.peer_info.side && let Some(data)=info.filter(|data|data.calls_available && super::calls::can_call(app,chat)) {
        buttons.push(("Звонок","call",Some(Action::Phone(data.calls_private))));
    }
    if !chat.direct_messages && info.is_some_and(|info| info.discussion.is_some()) {
        buttons.push(("Обсуждение", "message", Some(Action::Discussion)));
    }
    if bot.is_some_and(|b| b.editable) {
        buttons.push(("Управление","manage",Some(Action::Bot(bot::Action::Edit))));
    } else if !chat.direct_messages && rights.is_some_and(|rights| rights.manage) {
        buttons.push(("Управление", "manage", Some(Action::Manage)));
    }
    if !chat.direct_messages && let Some(access)=rights.filter(|r|r.active_call || r.manage_call) {
        buttons.push((if chat.broadcast {"Трансляция"} else {"Видеочат"}, "live_stream", Some(Action::VoiceChat(access.active_call))));
    }
    // Info::Profile::TopBar::setupActions stops at three actions, before More.
    use crate::telegram::settings_security::labels::tr;
    if menu::can_gift(app,chat,info) && !rights.is_some_and(|r|r.creator) {
        buttons.push((tr("lng_profile_action_short_gift","Подарок"),"gift",Some(Action::Gift)));
    }
    if matches!(chat.kind,ChatKind::Channel|ChatKind::Group)
        && rights.is_some_and(|r|r.joined) {
        buttons.push((tr("lng_profile_action_short_leave","Покинуть"),"leave",Some(Action::Leave)));
    }
    buttons.truncate(3);
    if !app.peer_info.side {
        buttons.push(("Ещё", "more", None));
    }
    if app.peer_info.mine { buttons.clear(); }
    let progress = cover_scroll::Labels::new(&app.peer_info, cover).progress;
    let photo = cover_scroll::photo_at(cover, progress);
    let background = overview.filter(|_| !app.ayu.streamer_mode).and_then(Overview::current_cover);
    let collectible = decorations::user(info)
        .and_then(|user| user.emoji_status.as_ref())
        .or_else(|| info.and_then(|i| i.channel_status.as_ref()))
        .filter(|_| !app.ayu.streamer_mode)
        .and_then(|status| match status {
            grammers_tl_types::enums::EmojiStatus::Collectible(s)
                if s.until.is_none_or(|end| i64::from(end) > crate::telegram::clock::server_time()) => Some(s),
            _ => None,
        });
    let colors = collectible.map(|s| [s.center_color, s.edge_color]).or_else(|| background.map(|c| c.colors));
    let inks = decorations::Inks::new(
        colors,
        collectible.map(|s| s.text_color),
        background.map_or(&[], |c| c.palette.as_slice()),
    );
    let radius = egui::CornerRadius { nw: 6, ne: 6, ..egui::CornerRadius::ZERO };
    let radius = if app.peer_info.side { egui::CornerRadius::ZERO } else { radius };
    if let Some([top, bottom]) = colors {
        rounded_gradient(ui, cover, rgb(top), rgb(bottom), radius);
    } else {
        ui.painter().rect_filled(cover, radius, color("windowBgOver"));
    }
    if progress > 0. && !app.ayu.streamer_mode
        && let Some(emoji) = overview.and_then(Overview::current_pattern)
    {
        if app.emoji_panel.media.can_request_preview(emoji) {
            actions.push(Action::Cover(emoji.clone()));
        }
        let avatar_center = photo.center();
        let pattern = collectible.map(|s| pattern_ink(rgb(s.pattern_color), rgb(s.edge_color)));
        for (offset, size) in cover_pattern_points() {
            let rect = Rect::from_center_size(avatar_center + offset * progress, Vec2::splat(size * progress));
            let distance = 1. - (offset.length() / 160.).min(1.);
            let bottom = 1. - ((offset.y - 48.) / 56.).clamp(0., 1.);
            let alpha = (255. * 0.5 * 0.6 * distance * bottom).round() as u8;
            let tint = if let Some(ink)=pattern {
                ink.gamma_multiply(0.5*distance*bottom)
            } else if colors.is_some() {
                Color32::from_black_alpha(alpha.saturating_mul(2) / 5)
            } else {
                let gray = if super::name_color::is_dark() {
                    128
                } else {
                    77
                };
                Color32::from_rgba_unmultiplied(gray, gray, gray, alpha)
            };
            app.emoji_panel
                .media
                .paint_loaded_preview(ui, emoji, rect, false, false, tint.gamma_multiply(progress));
        }
    }
    if progress > 0. {
        widgets::chat_avatar(ui, app, photo, chat);
    }
    if progress > 0. && !app.ayu.streamer_mode {
        let mut stories = false;
        if !app.ayu.disable_stories {
            let counts=app.dialog_story_counts(chat.id);
            if counts.total>0 {
                stories = true;
                profile_outline(ui,photo,counts,colors.map(|pair|rgb(pair[1])));
            }else if info.and_then(|i|i.user.as_deref()).is_some_and(crate::media::stories::has_recent_stories) {
                app.request_story_source(chat.id);
            }
        }
        let own_photo = app.peer_info.mine && app.profile.as_ref().is_some_and(|p| p.has_photo);
        avatar::button(ui, photo, info.and_then(|i| i.picture.as_ref()), own_photo, stories, actions);
    }
    decorations::name(ui, app, chat, info, cover, inks, actions);
    let presence=visible_presence(ui,app,chat,info);
    let status = if chat.bot {
        bot.and_then(|b|b.monthly).filter(|n|*n>0).map(|n|format!("{} в месяц",count_text(n,["пользователь","пользователя","пользователей"]))).unwrap_or_else(||super::chats::chat_status(chat).0)
    } else if let Some(presence) = presence {
        profile::full_presence_text(&presence, Local::now(), app.ayu.show_message_seconds)
            .unwrap_or_default()
    } else if let Some(number) = app.linked_channel(chat.id)
        .and_then(|parent| app.chats.iter().chain(&app.archived_chats).find(|c|c.id == parent.id))
        .and_then(|channel|channel.members_count)
        .or_else(|| info.and_then(|info| info.members)).or(chat.members_count) {
        if chat.broadcast || chat.direct_messages {
            count_text(number, ["подписчик", "подписчика", "подписчиков"])
        } else {
            count_text(number, ["участник", "участника", "участников"])
        }
    } else {
        super::chats::chat_status(chat).0
    };
    let active=matches!(presence,Some(profile::Presence::Online{expires}) if i64::from(expires)>crate::telegram::clock::server_time());
    decorations::status(ui, app, info, cover, inks, active, &status, actions);
    if app.peer_info.in_settings() || app.peer_info.parent_profile.is_some() {
        back_button(ui,cover,true,actions);
    }
    if app.peer_info.mine && super::ayu_settings::header_button(
        ui, Rect::from_min_size(cover.right_top()-vec2(88.,0.), vec2(40.,56.)),
        "Редактировать", "profile-edit-self", 10., Vec2::splat(20.), resource!("menu/edit"), true,
    ).clicked() {
        actions.push(Action::EditSelf);
    }
    close_button(ui, cover, true, actions);
    let button_height = cover_scroll::action_height(cover.height());
    if buttons.is_empty() || button_height <= 0. {
        return;
    }
    let width = ((cover.width() - 36. - (buttons.len() - 1) as f32 * 10.) / buttons.len() as f32).floor();
    for (i, (label, icon, action)) in buttons.into_iter().enumerate() {
        let pos = cover.left_bottom() + vec2(18. + i as f32 * (width + 10.), -16. - button_height);
        let response = cover_button(
            ui,
            Rect::from_min_size(pos, vec2(width, button_height)),
            label,
            icon,
            colors.is_some(),
        );
        match (icon, action) {
            ("more", _) => menu::more(&response, app, chat, info, rights, actions),
            (_, Some(action)) if response.clicked() => actions.push(action),
            (_, None) => menu::sound(&response, app, chat.id, muted, actions),
            _ => {}
        }
    }
}

// Ui::CreateTopBgGradient centers the radial fill 55 px above the cover midpoint.
pub(super) fn gradient(ui:&egui::Ui,rect:Rect,center:Color32,edge:Color32){
    rounded_gradient(ui,rect,center,edge,egui::CornerRadius::ZERO);
}

fn rounded_gradient(ui:&egui::Ui,rect:Rect,center:Color32,edge:Color32,radius:egui::CornerRadius){
    if !ui.is_rect_visible(rect){return;}
    ui.painter().rect_filled(rect,radius,edge);
    if center==edge{return}
    let origin=rect.center()-vec2(0.,55.);
    let radius=rect.height()*0.5;
    let mut mesh=egui::Mesh::default();
    mesh.colored_vertex(origin,center);
    for i in 0..=64 {
        mesh.colored_vertex(origin+Vec2::angled(i as f32*std::f32::consts::TAU/64.)*radius,edge);
        if i>0 {mesh.add_triangle(0,i,i+1);}
    }
    ui.painter_at(rect).add(mesh);
}

pub(super) fn pattern_ink(ink:Color32,edge:Color32)->Color32{
    let blended=ink.lerp_to_gamma(Color32::BLACK,if super::name_color::is_dark(){140./255.}else{160./255.});
    let luminance=|color:Color32|{
        let [r,g,b,_]=egui::Rgba::from(color).to_array();
        0.2126*r+0.7152*g+0.0722*b+0.05
    };
    let bg=luminance(edge);
    let contrast=|c|{let v=luminance(c);bg.max(v)/bg.min(v)};
    if contrast(blended)>contrast(ink){blended}else{ink}
}

pub(super) fn profile_outline(ui:&egui::Ui,rect:Rect,counts:crate::media::stories::StoryCounts,edge:Option<Color32>){
    let outline=rect.expand(5.);
    if edge.is_none() || counts.live {
        super::chats::paint_story_outline(ui.painter(),outline,outline.width()/2.,counts,false,false);
        return;
    }
    let ink=edge.unwrap().lerp_to_gamma(Color32::WHITE,0.5);
    let count=counts.total.min(50);
    let step=std::f32::consts::TAU/count as f32;
    let gap=if count==1{0.}else{(4./outline.width()).min(0.4*step)};
    let steps=(120/count).max(4);
    for i in 0..count{
        let active=i<counts.unread;
        let points=(0..=steps).map(|n|{
            let t=step*i as f32-std::f32::consts::FRAC_PI_2+gap+(step-2.*gap)*n as f32/steps as f32;
            outline.center()+Vec2::angled(t)*outline.width()*0.5
        }).collect();
        let stroke=if active{egui::Stroke::new(3.,ink)}else{egui::Stroke::new(1.5,ink.gamma_multiply(0.5))};
        ui.painter().add(egui::Shape::line(points,stroke));
    }
}

fn rgb(value: i32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

// The rings use the userpic-relative padding and point sizes in GenerateAnimatedPattern.
pub(super) fn cover_pattern_points() -> [(Vec2, f32); 18] {
    let half = 40.;
    let quarter = 20.;
    let padding = |value: f32| value * 0.8;
    let near_x = half + padding(16.);
    let near_y = quarter + padding(8.);
    let middle_x = half + padding(48.);
    let middle_y = middle_x - padding(12.);
    let diagonal_x = middle_x * 120_f32.to_radians().cos().abs();
    let outer_x = middle_x + padding(8.);
    let outer_y = near_x * 160_f32.to_radians().cos().abs();
    let far_x = half + padding(96.);
    [
        (vec2(0., -half - padding(24.)), 20.),
        (vec2(0., half + padding(24.)), 20.),
        (vec2(-near_x, -near_y), 23.),
        (vec2(near_x, -near_y), 18.),
        (vec2(-near_x, near_y), 24.),
        (vec2(near_x - 4., near_y), 24.),
        (vec2(-middle_x, 0.), 19.),
        (vec2(middle_x, 0.), 19.),
        (vec2(-diagonal_x, -middle_y), 17.),
        (vec2(diagonal_x, -middle_y), 17.),
        (vec2(-diagonal_x, middle_y), 20.),
        (vec2(diagonal_x, middle_y), 20.),
        (vec2(-outer_x, -outer_y), 20.),
        (vec2(outer_x, -outer_y), 19.),
        (vec2(-outer_x, outer_y), 21.),
        (vec2(outer_x, outer_y), 18.),
        (vec2(-far_x, 0.), 19.),
        (vec2(far_x, 0.), 19.),
    ]
}

fn cover_button(
    ui: &egui::Ui,
    rect: Rect,
    label: &str,
    icon: &str,
    tinted: bool,
) -> egui::Response {
    let response = ui
        .interact(
            rect,
            ui.scope_id().with(("profile-action", icon)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let fill = if tinted {
        Color32::from_black_alpha(if response.hovered() { 64 } else { 41 })
    } else if response.hovered() {
        color("windowBgRipple")
    } else {
        color("windowBg")
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6., fill);
    let svg: Option<&[u8]> = match icon {
        "message" => Some(include_bytes!(
            "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/profile/message.svg"
        )),
        "mute" => Some(include_bytes!(
            "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/profile/mute.svg"
        )),
        "unmute" => Some(include_bytes!(
            "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/profile/unmute.svg"
        )),
        "live_stream" => Some(include_bytes!(
            "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/profile/live_stream.svg"
        )),
        "gift" => Some(include_bytes!(
            "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/profile/gift.svg"
        )),
        "leave" => Some(include_bytes!(
            "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/profile/leave.svg"
        )),
        "call" => Some(include_bytes!(
            "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/profile/call.svg"
        )),
        _ => None,
    };
    let texture = if let Some(bytes) = svg {
        assets::load_svg_mask(ui.ctx(), icon, bytes, 23)
    } else if icon == "manage" {
        assets::load_adaptive_mask(
            ui.ctx(),
            "profile-manage",
            resource!("profile/profile_manage"),
        )
    } else {
        assets::load_adaptive_mask(ui.ctx(), "profile-more", resource!("profile/profile_more"))
    };
    super::paint_icon(
        &painter,
        &texture,
        Rect::from_center_size(rect.center_top() + vec2(0., 17.5), Vec2::splat(23.)),
        if tinted {
            Color32::WHITE
        } else {
            color("windowBoldFg")
        },
    );
    painter.text(
        rect.center_top() + vec2(0., 38.),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(11.),
        if tinted {
            Color32::WHITE
        } else {
            color("windowFg")
        },
    );
    response
}

fn close_button(ui: &egui::Ui, rect: Rect, tinted: bool, actions: &mut Vec<Action>) {
    let center = rect.right_top() + vec2(-28., 28.);
    let hit = Rect::from_center_size(center, Vec2::splat(36.));
    let response = ui
        .interact(hit, ui.scope_id().with("close-profile"), Sense::click())
        .on_hover_text("Закрыть");
    let ink = if tinted {
        Color32::WHITE
    } else if response.hovered() {
        color("windowFg")
    } else {
        color("windowSubTextFg")
    };
    let stroke = Stroke::new(1.4, ink);
    ui.painter()
        .line_segment([center + vec2(-5., -5.), center + vec2(5., 5.)], stroke);
    ui.painter()
        .line_segment([center + vec2(5., -5.), center + vec2(-5., 5.)], stroke);
    if response.clicked() {
        actions.push(Action::Close);
    }
}

fn back_button(ui:&egui::Ui,rect:Rect,tinted:bool,actions:&mut Vec<Action>){
    if back_clicked(ui,rect,tinted) {actions.push(Action::Back);}
}

pub(super) fn back_clicked(ui:&egui::Ui,rect:Rect,tinted:bool)->bool{
    let center = rect.left_top() + vec2(26.,28.);
    let hit = Rect::from_center_size(center, Vec2::splat(36.));
    let response = ui
        .interact(hit, ui.scope_id().with("profile-back"), Sense::click())
        .on_hover_text("Назад");
    let stroke = Stroke::new(1.5, if tinted || response.hovered(){color("windowFg")}else{color("windowSubTextFg")});
    ui.painter()
        .line_segment([center + vec2(-7., 0.), center + vec2(8., 0.)], stroke);
    ui.painter()
        .line_segment([center + vec2(-7., 0.), center + vec2(0., -7.)], stroke);
    ui.painter()
        .line_segment([center + vec2(-7., 0.), center + vec2(0., 7.)], stroke);
    response.clicked()
}

fn navigation_bar(ui: &mut egui::Ui, title: &str, state: &State, actions: &mut Vec<Action>) -> Rect {
    let height = if state.side { 54. } else { 56. };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    if !state.standalone && !state.from_viewer { back_button(ui,rect,false,actions); }
    ui.painter().text(
        rect.left_center() + vec2(if state.standalone || state.from_viewer { 24. } else { 60. }, 0.),
        Align2::LEFT_CENTER,
        title,
        super::theme::semibold(if state.side { 14. } else { 16. }),
        color("windowBoldFg"),
    );
    if !state.side { close_button(ui, rect, false, actions); }
    ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1., color("shadowFg")));
    rect
}

fn primary_name<'a>(chat: &'a Chat, info: Option<&'a Info>) -> Option<&'a str> {
    match info {
        Some(data) => data.username(),
        None => chat.username.as_deref().filter(|s| !s.is_empty()),
    }
}

fn profile_link(chat: &Chat, info: Option<&Info>) -> Option<String> {
    primary_name(chat, info).map(|name| format!("https://t.me/{name}"))
}

fn peer_id(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    info: Option<&Info>,
    actions: &mut Vec<Action>,
) {
    let id = match app.ayu.show_peer_id {
        PeerIdDisplay::Hidden => return,
        PeerIdDisplay::TelegramApi => PeerId::from_bot_api_dialog_id(chat.id)
            .and_then(|id| id.bare_id())
            .unwrap_or(chat.id),
        _ => chat.id,
    };
    if app.ayu.streamer_mode {
        return;
    }
    let dc = info
        .and_then(|info| info.dc)
        .filter(|dc| *dc > 0)
        .map(|dc| {
            let place = match dc {
                1 | 3 => "Miami FL, USA",
                2 | 4 => "Amsterdam, NL",
                5 => "Singapore, SG",
                _ => "Неизвестно",
            };
            format!("DC{dc}, {place}")
        });
    let value = id.to_string();
    let row = fields::identifier(ui, (app.auth_generation, chat.id), &value,
        dc.as_deref().unwrap_or("ID"), actions);
    dates::button(ui, app, chat, info, row, actions);
}

fn show_id_toast(root: &egui::Ui, state: &mut State) {
    if let Some((started, text)) = &state.contact_notice {
        if show_notice(root, *started, text) { state.contact_notice = None; }
        return;
    }
    let Some(started) = state.id_copied_at else {
        return;
    };
    if show_notice(root, started, "ID скопирован в буфер обмена.") {
        state.id_copied_at = None;
    }
}

pub(super) fn show_notice(root: &egui::Ui, started: Instant, message: &str) -> bool {
    let elapsed = started.elapsed();
    let visible_for = Duration::from_millis(1500);
    let fade_in = Duration::from_secs_f32(super::power::interface_duration(root.ctx(), 0.2));
    let fade_out = Duration::from_secs_f32(super::power::interface_duration(root.ctx(), 1.0));
    if elapsed >= visible_for + fade_out {
        return true;
    }
    let opacity = if elapsed < fade_in {
        elapsed.as_secs_f32() / fade_in.as_secs_f32()
    } else if elapsed > visible_for {
        1. - (elapsed - visible_for).as_secs_f32() / fade_out.as_secs_f32()
    } else {
        1.
    };
    let body = super::window::body_rect(root);
    egui::Area::new(egui::Id::unique("peer-id-copied"))
        .order(egui::Order::Tooltip)
        .pivot(Align2::CENTER_CENTER)
        .fixed_pos(body.center())
        .interactable(false)
        .show(root.ctx(), |ui| {
            ui.multiply_opacity(opacity);
            egui::Frame::new()
                .fill(color("toastBg"))
                .corner_radius(8.)
                .inner_margin(egui::Margin {
                    left: 19,
                    right: 19,
                    top: 13,
                    bottom: 12,
                })
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(message)
                            .size(13.)
                            .color(color("toastFg")),
                    );
                });
        });
    if opacity < 1. {
        root.ctx().request_repaint();
    } else {
        root.ctx()
            .request_repaint_after(visible_for.saturating_sub(elapsed));
    }
    false
}

fn field(ui: &mut egui::Ui, text: &str, description: &str, clickable: bool) -> egui::Response {
    // Two 19px lines with infoLabelSkip and infoProfileLabeledPadding.
    let (rect, response)=ui.allocate_exact_size(vec2(ui.available_width(),56.),Sense::click());
    let start = rect.min + vec2(23., 16.);
    ui.painter_at(rect.shrink2(vec2(20., 0.))).text(
        start,
        Align2::LEFT_TOP,
        text,
        FontId::proportional(13.),
        if clickable {
            color("windowActiveTextFg")
        } else {
            color("windowFg")
        },
    );
    ui.painter().text(
        start + vec2(0., 21.),
        Align2::LEFT_TOP,
        description,
        FontId::proportional(13.),
        color("windowSubTextFg"),
    );
    if clickable {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

// Info::Profile::AboutWithEntities and Core::UrlRequiresConfirmation.
fn local_about_link(link: &str) -> bool {
    let parsed = if link.contains("://") {
        reqwest::Url::parse(link)
    } else {
        reqwest::Url::parse(&format!("https://{link}"))
    };
    parsed.ok().and_then(|url| url.domain().map(str::to_owned)).is_some_and(|host| {
        ["telegram.org", "telegram.me", "telegram.dog", "t.me", "telegra.ph",
            "te.legra.ph", "graph.org", "fragment.com", "telesco.pe"]
            .into_iter().any(|base| host == base ||
                host.strip_suffix(base).is_some_and(|s| s.ends_with('.')))
    })
}

fn about_text(chat: &Chat, info: &Info) -> TextWithEntities {
    let value = info.bio.as_str();
    let premium = decorations::user(Some(info)).map_or(chat.marks.premium, |u| u.premium);
    let strip_external = chat.kind == ChatKind::Group
        || (chat.kind == ChatKind::Private && !chat.bot && !premium);
    let mut result = TextWithEntities { text: value.to_owned(), entities: Vec::new() };
    let map = crate::text::offsets::Utf16Map::new(value);
    let mut entities = Vec::new();
    for (bytes, link) in super::chats::draft_page::spans(&result) {
        if (!strip_external || local_about_link(link)) && let Ok(range) = map.range_from_utf8(bytes) {
            entities.push(Entity::new(EntityKind::Url, range));
        }
    }
    let mut offset = 0;
    for word in value.split_whitespace() {
        let Some(bytes) = value[offset..].find(word).map(|index| index + offset) else { break };
        offset = bytes + word.len();
        let link = word.trim_matches(|ch| matches!(
            ch, '(' | ')' | '[' | ']' | ',' | '.' | ';' | ':' | '!' | '?' | '«' | '»'
        ));
        if link.strip_prefix('@').is_some_and(crate::ayu::links::valid_public_username) {
            let start = bytes + word.find(link).unwrap_or(0);
            let range = Utf16Range::new(value[..start].encode_utf16().count(), link.len());
            if !entities.iter().any(|e| e.range.intersection(range).is_some()) {
                entities.push(Entity::new(EntityKind::Mention, range));
            }
        }
    }
    entities.sort_by_key(|e| e.range.offset);
    result.entities = entities;
    result
}

fn bio_padded(ui: &mut egui::Ui, chat: &Chat, data: &Info, actions: &mut Vec<Action>, compact: bool) {
    if !compact && !chat.bot {
        return fields::about(ui, chat, data, actions);
    }
    let value = data.bio.as_str();
    let text = about_text(chat, data);
    egui::Frame::new()
        .inner_margin(if compact {
            egui::Margin {left:24,right:24,top:16,bottom:0}
        } else {
            egui::Margin { left: 22, right: 22, top: 16, bottom: 4 }
        })
        .show(ui, |ui| {
            let galley = rich_text::galley(ui, &text, color("windowFg"), ui.available_width(), false, 13.);
            let (hit,link)=rich_text::show_label(ui,ui.scope_id().with("profile-about"),&text,galley.clone(),&mut false,true);
            if let Some(link)=link {actions.push(Action::Link(link));}
            let mut menu=vec![("Копировать текст",value)];
            let map=crate::text::offsets::Utf16Map::new(value);
            if let Some(entity)=text.entities.iter().find(|e|rich_text::entity_at(&hit,&galley,e,&map)){
                if let Ok(raw)=map.slice(entity.range){
                    menu.push((if matches!(entity.kind,EntityKind::Mention){"Копировать имя пользователя"}else{"Копировать ссылку"},raw));
                }
            }
            short::copy_menu(&hit,&menu);
            if compact { ui.add_space(7.); } else { ui.add_space(3.); }
            ui.label(
                egui::RichText::new(if chat.kind == ChatKind::Private && !chat.bot {
                    "О себе"
                } else {
                    "Информация"
                })
                .size(13.)
                .color(color("windowSubTextFg")),
            );
        });
}

fn divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.), Sense::hover());
    ui.painter().rect_filled(rect, 0., color("windowBgOver"));
}

fn row(ui: &mut egui::Ui, icon: &'static str, label: &str, extra: Option<&str>) -> egui::Response {
    profile_row(ui, icon, label, extra, 0.).1
}

fn positive_balance(s: &str) -> bool {
    !s.starts_with(['-', '−']) && s.contains(['1', '2', '3', '4', '5', '6', '7', '8', '9'])
}

fn balance_row(ui: &mut egui::Ui, amount: Option<&str>, ton: Option<i128>) -> egui::Response {
    let (rect, hit) = profile_row(ui, "menu/earn", "Баланс", None, 0.);
    let mut right = rect.right_center() - vec2(23., 0.);
    if let Some(amount) = amount.filter(|s| !s.is_empty()) {
        let text = ui.painter().text(
            right, Align2::RIGHT_CENTER, amount,
            FontId::proportional(13.), color("windowActiveTextFg"),
        );
        super::settings_store::affiliate_star(ui, Rect::from_center_size(
            text.left_center() - vec2(12., 1.), Vec2::splat(16.),
        ));
        right = text.left_center() - vec2(26., 0.);
    }
    if let Some(n) = ton {
        earn::ton_suffix(ui, n, right);
    }
    hit
}

fn profile_row(
    ui: &mut egui::Ui,
    icon: &'static str,
    label: &str,
    extra: Option<&str>,
    right: f32,
) -> (Rect, egui::Response) {
    let (rect, allocated) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover());
    let response = ui.interact(
        Rect::from_min_max(rect.min, rect.max - vec2(right, 0.)),
        allocated.id.with("profile-row"),
        Sense::click(),
    );
    if response.hovered() {
        ui.painter().rect_filled(rect, 0., color("windowBgOver"));
    }
    paint(ui, icon, rect.left_center() + vec2(36., 0.));
    ui.painter_at(rect.shrink2(vec2(20., 0.))).text(
        rect.left_center() + vec2(79., 0.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.),
        color(if matches!(icon,"info/info_report"|"info/info_block") {
            if response.hovered() { "attentionButtonFgOver" } else { "attentionButtonFg" }
        } else { "windowFg" }),
    );
    if let Some(extra) = extra {
        ui.painter().text(
            rect.right_center() - vec2(22., 0.),
            Align2::RIGHT_CENTER,
            extra,
            FontId::proportional(13.),
            color("windowActiveTextFg"),
        );
    }
    (
        rect,
        response.on_hover_cursor(egui::CursorIcon::PointingHand),
    )
}

fn text_action(ui: &mut egui::Ui, label: &str, height: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 0., color("windowBgOver"));
    }
    ui.painter().text(
        rect.left_center() + vec2(23., 0.),
        Align2::LEFT_CENTER,
        label,
        super::theme::semibold(13.),
        color(if response.hovered() { "lightButtonFgOver" } else { "lightButtonFg" }),
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn trailing(
    ui: &egui::Ui,
    row: Rect,
    icon: &'static str,
    label: &str,
    skip: f32,
) -> egui::Response {
    let center = row.right_center() - vec2(32. + skip, 0.)
        + vec2(0., if icon == "menu/qr_code" { 7. } else { 0. });
    let rect = Rect::from_center_size(center, Vec2::splat(36.));
    let response = ui
        .interact(
            rect,
            ui.scope_id().with((icon, row.min.y.to_bits())),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label);
    if response.hovered() {
        ui.painter()
            .circle_filled(center, 18., color("windowBgOver"));
    }
    paint(ui, icon, center);
    response
}

fn paint(ui: &egui::Ui, icon: &'static str, center: Pos2) {
    let bytes = match icon {
        "info/info_common_groups" => resource!("info/info_common_groups"),
        "info/info_share" => resource!("info/info_share"),
        "info/info_edit" => resource!("info/info_edit"),
        "info/info_delete" => resource!("info/info_delete"),
        "menu/gift_premium" => resource!("menu/gift_premium"),
        "menu/share2" => resource!("menu/share2"),
        "menu/bot_add" => resource!("menu/bot_add"),
        "info/info_block" => resource!("info/info_block"),
        "info/info_information" => resource!("info/info_information"),
        "menu/2sv_off" => resource!("menu/2sv_off"),
        "menu/manage" => resource!("menu/manage"),
        "menu/restart_bot" => resource!("menu/restart_bot"),
        "info/info_report" => resource!("info/info_report"),
        "info/info_media_photo" => resource!("info/info_media_photo"),
        "info/info_media_video" => resource!("info/info_media_video"),
        "info/info_media_file" => resource!("info/info_media_file"),
        "info/info_media_link" => resource!("info/info_media_link"),
        "info/info_media_gif" => resource!("info/info_media_gif"),
        "info/info_media_audio" => resource!("info/info_media_audio"),
        "info/info_media_voice" => resource!("info/info_media_voice"),
        "info/info_media_stories" => resource!("info/info_media_stories"),
        "info/info_stories_archive" => resource!("info/info_stories_archive"),
        "info/info_stories_recent" => resource!("info/info_stories_recent"),
        "menu/create_poll" => resource!("menu/create_poll"),
        "info/info_add_member" => resource!("info/info_add_member"),
        "info/info_search" => resource!("info/info_search"),
        "menu/admin" => resource!("menu/admin"),
        "menu/earn" => resource!("menu/earn"),
        "menu/qr_code" => resource!("menu/qr_code"),
        "menu/channel" => resource!("menu/channel"),
        "info/info_leave" => resource!("info/info_leave"),
        "menu/calendar" => resource!("menu/calendar"),
        _ => resource!("info/info_members"),
    };
    let texture = assets::load_adaptive_mask(ui.ctx(), icon, bytes);
    let tint = if matches!(icon,"info/info_report"|"info/info_block") {
        color("attentionButtonFg")
    } else if matches!(icon, "menu/calendar" | "menu/qr_code") {
        color("windowActiveTextFg")
    } else {
        color("windowBoldFg")
    };
    super::paint_icon(
        ui.painter(),
        &texture,
        Rect::from_center_size(
            center,
            Vec2::splat(if icon.starts_with("info/") { 32. } else { 24. }),
        ),
        tint,
    );
}

fn count_text(count: i32, words: [&str; 3]) -> String {
    let form = match (count % 100, count % 10) {
        (11..=14, _) => 2,
        (_, 1) => 0,
        (_, 2..=4) => 1,
        _ => 2,
    };
    format!("{} {}", super::chats::decimal_count(count),words[form])
}

fn category_row(kind: Category) -> (&'static str, [&'static str; 3]) {
    match kind {
        Category::Photos => (
            "info/info_media_photo",
            ["фотография", "фотографии", "фотографий"],
        ),
        Category::Videos => ("info/info_media_video", ["видео"; 3]),
        Category::Files => ("info/info_media_file", ["файл", "файла", "файлов"]),
        Category::Music => (
            "info/info_media_audio",
            ["аудиофайл", "аудиофайла", "аудиофайлов"],
        ),
        Category::Links => ("info/info_media_link", ["ссылка", "ссылки", "ссылок"]),
        Category::Polls => ("menu/create_poll", ["опрос", "опроса", "опросов"]),
        Category::Voice => (
            "info/info_media_voice",
            [
                "голосовое сообщение",
                "голосовых сообщения",
                "голосовых сообщений",
            ],
        ),
        Category::Gifs => ("info/info_media_gif", ["GIF"; 3]),
    }
}

fn view_title(view: View) -> &'static str {
    match view {
        View::Details => "Информация",
        View::Members => "Участники",
        View::Revenue => crate::telegram::settings_security::labels::tr("lng_bot_earn_title","Баланс звёзд"),
        View::Earn => "Монетизация",
        View::Similar => "Похожие каналы",
        View::Common => "Общие группы",
        View::Gifts => "Подарки",
        View::Playlist => "Плейлист",
        View::Ttl => "Автоудаление сообщений",
        View::Media(Category::Photos) => "Фотографии",
        View::Media(Category::Videos) => "Видео",
        View::Media(Category::Files) => "Файлы",
        View::Media(Category::Music) => "Аудиофайлы",
        View::Media(Category::Links) => "Общие ссылки",
        View::Media(Category::Polls) => "Опросы",
        View::Media(Category::Voice) => "Голосовые сообщения",
        View::Media(Category::Gifs) => "GIF",
    }
}

fn spinner(ui: &mut egui::Ui) {
    ui.add_space(12.);
    ui.vertical_centered(|ui| {
        ui.spinner();
    });
    ui.add_space(12.);
}

fn error_row(ui: &mut egui::Ui, error: &str, retry: Action, actions: &mut Vec<Action>) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(22, 9))
        .show(ui, |ui| {
            ui.label(error);
            if ui.link("Повторить").clicked() {
                actions.push(retry);
            }
        });
}

fn can_load_more(state: &State, view: View) -> bool {
    match view {
        View::Common => state.common.more(),
        View::Gifts => state.gifts.more(),
        View::Playlist => state.playlist.more(),
        View::Media(_) => {
            state.media_next.is_some()
                && state.media_pending.is_none()
                && state.media_error.is_none()
        }
        View::Members => {
            state.members_next.is_some()
                && state.member_pending.is_none()
                && state.member_error.is_none()
        }
        _ => false,
    }
}

fn members_page(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    chat: &Chat,
    separate: bool,
    actions: &mut Vec<Action>,
) {
    if !separate {
        let info = app
            .peer_info
            .result
            .as_ref()
            .and_then(|info| info.as_ref().ok());
        let number = info.and_then(|info| info.members).or(chat.members_count);
        let text = number.map_or_else(
            || "Участники".into(),
            |count| count_text(count, ["участник", "участника", "участников"]).to_uppercase(),
        );
        let can_search = number.is_some_and(|count| count >= 8);
        let can_invite = info
            .and_then(|data| data.rights)
            .is_some_and(|rights| rights.invite_members);
        let (rect, allocated) =
            ui.allocate_exact_size(vec2(ui.available_width(), 64.), Sense::hover());
        let reserve = if can_search && can_invite {
            89.
        } else if can_search || can_invite {
            52.
        } else {
            0.
        };
        let open_list = ui
            .interact(
                Rect::from_min_max(rect.min, rect.max - vec2(reserve, 0.)),
                allocated.id.with("open-members"),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if open_list.hovered() {
            ui.painter()
                .rect_filled(open_list.rect, 0., color("windowBgOver"));
        }
        if open_list.clicked() {
            actions.push(Action::View(View::Members));
        }
        paint(ui, "info/info_members", rect.left_center() + vec2(36., 0.));
        ui.painter().text(
            rect.left_center() + vec2(79., 0.),
            Align2::LEFT_CENTER,
            text,
            super::theme::semibold(13.),
            color("windowFg"),
        );
        if can_search
            && trailing(
                ui,
                rect,
                "info/info_search",
                "Поиск участников",
                if can_invite { 37. } else { 0. },
            )
            .clicked()
        {
            actions.push(Action::MemberSearch);
        }
        if can_invite
            && trailing(ui, rect, "info/info_add_member", "Добавить участников", 0.).clicked()
        {
            actions.push(Action::Invite);
        }
    }
    let now = Local::now();
    let mut members = app.peer_info.members.iter().collect::<Vec<_>>();
    if !chat.broadcast
        && app.peer_info.member_query.is_empty()
        && app.peer_info.members_next.is_none()
    {
        members.sort_by_cached_key(|member| {
            std::cmp::Reverse(member_activity(member, now.timestamp()))
        });
    }
    for member in members {
        let participant=&member.participant;
        let Some(peer)=participant.peer.as_ref() else {continue;};
        let id=participant.id;
        let name=title(peer);
        use crate::telegram::channel_tools::admins::Role;
        let owner=matches!(participant.role,Role::Owner(_));
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 58.), Sense::click());
        if !ui.is_rect_visible(rect) {
            continue;
        }
        if response.hovered() {
            ui.painter().rect_filled(rect, 0., color("windowBgOver"));
        }
        app.request_avatar(id);
        widgets::avatar(
            ui,
            Rect::from_center_size(rect.left_center() + vec2(41., 0.), Vec2::splat(46.)),
            if app.ayu.streamer_mode {
                None
            } else {
                app.avatars.get(&id)
            },
            app.display_text(&name),
            id,
        );
        if !app.ayu.streamer_mode && !app.ayu.disable_stories {
            let status=app.dialog_story_counts(id);
            if status.total>0 {
                let ring=Rect::from_center_size(rect.left_center()+vec2(41.,0.),Vec2::splat(48.));
                super::chats::paint_story_outline(ui.painter(),ring,24.,status,false,false);
            }else if crate::media::stories::has_recent_stories(peer){
                app.request_story_source(id);
            }
        }
        let rank = Some(participant.role.rank())
            .filter(|rank| !rank.is_empty())
            .or(if owner {
                Some("владелец")
            } else if matches!(participant.role,Role::Admin(_)) {
                Some("админ")
            } else {
                None
            });
        let mut right = rect.right() - 20.;
        if let Some(rank) = rank.filter(|_| !app.ayu.streamer_mode) {
            let fg = color(if owner {
                "rankOwnerFg"
            } else {
                "rankAdminFg"
            });
            let badge = ui
                .painter()
                .layout_no_wrap(rank.to_owned(), FontId::proportional(12.), fg);
            let badge_rect = Rect::from_min_size(
                pos2(right - badge.size().x - 10., rect.center().y - 9.),
                vec2(badge.size().x + 10., 18.),
            );
            ui.painter()
                .rect_filled(badge_rect, 6., fg.gamma_multiply(0.16));
            ui.painter()
                .galley(badge_rect.center() - badge.size() * 0.5, badge, fg);
            right = badge_rect.left() - 7.;
        }
        let painter = ui.painter_at(Rect::from_min_max(
            rect.min + vec2(78., 0.),
            pos2(right.max(rect.left() + 79.), rect.bottom()),
        ));
        let name_rect = painter.text(
            rect.min + vec2(79., 11.),
            Align2::LEFT_TOP,
            app.display_text(&name),
            super::theme::semibold(13.),
            color("windowFg"),
        );
        member_badges(ui,app,peer,name_rect,right);
        if let grammers_client::peer::Peer::User(user) = peer
            && let Some((status, online)) =
                profile::presence_text(&profile::presence_from_raw(user.status()), now)
        {
            painter.text(
                rect.min + vec2(79., 31.),
                Align2::LEFT_TOP,
                app.display_text(&status),
                FontId::proportional(13.),
                color(if online {
                    "windowActiveTextFg"
                } else {
                    "windowSubTextFg"
                }),
            );
        }
        let access=member.access.or_else(||app.peer_info.members.first()?.access);
        if let Some(action)=super::channel_tools::admins::profile_menu(&response,participant,access,app.ayu.streamer_mode) {
            actions.push(Action::MemberMenu(Box::new(action)));
        }
        if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            actions.push(Action::Member(id));
        }
    }
    if let Some(error) = &app.peer_info.member_error {
        error_row(ui, error, Action::LoadMore, actions);
    }
    if app.peer_info.member_pending.is_some() {
        spinner(ui);
    }
    if app.peer_info.member_loaded
        && app.peer_info.members.is_empty()
        && app.peer_info.member_pending.is_none()
        && app.peer_info.member_error.is_none()
    {
        ui.label("Участники не найдены");
    }
    if !separate
        && can_load_more(&app.peer_info, View::Members)
        && text_action(ui, "Показать остальных участников", 43.).clicked()
    {
        actions.push(Action::View(View::Members));
    }
}

// Feed just the visible profile / participant rows into the frame's shared emoji cache.
pub(super) fn take_member_documents(ctx:&egui::Context)->Vec<i64> {
    ctx.data_mut(|data|std::mem::take(data.get_temp_mut_or_default::<Vec<i64>>(egui::Id::unique("memberDocuments"))))
}

pub(super) fn member_badges(ui:&egui::Ui,app:&RAyugramApp, peer:&grammers_client::peer::Peer, label:Rect, right:f32) {
    use grammers_tl_types::enums as e;
    if app.ayu.streamer_mode || !ui.is_rect_visible(label) {return;}
    let grammers_client::peer::Peer::User(user)=peer else {return};
    let e::User::User(user)=&user.raw else {return};
    let mut x=label.right()+3.;
    if x+18.>right {return;}
    let center=label.center().y;
    let tint=color("profileVerifiedCheckBg");
    let track=|id|ui.ctx().data_mut(|d|d.get_temp_mut_or_default::<Vec<i64>>(egui::Id::unique("memberDocuments")).push(id));
    let status = user.emoji_status.as_ref().and_then(crate::telegram::emoji_status::current)
        .filter(|(choice,until)|choice.document!=0 && until.is_none_or(|time|i64::from(time)>chrono::Utc::now().timestamp()));
    if !app.ayu.hide_premium_statuses && let Some((choice,_)) = status {
        track(choice.document);
        app.emoji_panel.media.paint_inline_preview(ui,choice.document,Rect::from_center_size(pos2(x+9.,center),Vec2::splat(20.)),
            super::power::effective(ui.ctx()).emoji_status,tint);
        x+=22.;
    } else if user.verified || (user.premium && !app.ayu.hide_premium_statuses) {
        let rect=Rect::from_center_size(pos2(x+9.,center),Vec2::splat(18.));
        let texture=if user.verified {
            assets::load_adaptive_mask(ui.ctx(),"cover-verified",resource!("profile_verified_star"))
        } else {
            assets::load_adaptive_mask(ui.ctx(),"cover-premium",resource!("profile_premium"))
        };
        super::paint_icon(ui.painter(),&texture,rect,tint);
        if user.verified {
            let check=assets::load_adaptive_mask(ui.ctx(),"cover-verified-check",resource!("profile_verified_check"));
            super::paint_icon(ui.painter(),&check,rect,color("profileVerifiedCheckFg"));
        }
        x+=22.;
    }
    if x+18.<=right && let Some(badge)=crate::ayu::badges::lookup(user.id) {
        if let Some(id)=badge.document(){track(id);}
        super::profile_badges::draw(ui,app,&badge,Rect::from_center_size(pos2(x+9.,center),Vec2::splat(18.)),tint);
    }
}

fn member_activity(member: &Member, now: i64) -> i64 {
    let Some(grammers_client::peer::Peer::User(user)) = member.participant.peer.as_ref() else {
        return -1;
    };
    if user.is_bot() || user.id().bare_id_unchecked() == 777_000 {
        return -1;
    }
    const DAY: i64 = 86_400;
    match profile::presence_from_raw(user.status()) {
        profile::Presence::Online { expires } => i64::from(expires),
        profile::Presence::Offline { was_online } => i64::from(was_online),
        profile::Presence::Recently => now - 3 * DAY,
        profile::Presence::LastWeek => now - 7 * DAY,
        profile::Presence::LastMonth => now - 30 * DAY,
        profile::Presence::Unknown => 0,
    }
}

fn month_key(timestamp: i64) -> (i32, u32) {
    use chrono::Datelike;
    Local
        .timestamp_opt(timestamp, 0)
        .single()
        .map_or((0, 0), |value| (value.year(), value.month()))
}

fn month_header(ui: &mut egui::Ui, (year, month): (i32, u32)) {
    let months = [
        "Январь",
        "Февраль",
        "Март",
        "Апрель",
        "Май",
        "Июнь",
        "Июль",
        "Август",
        "Сентябрь",
        "Октябрь",
        "Ноябрь",
        "Декабрь",
    ];
    let Some(name) = month
        .checked_sub(1)
        .and_then(|index| months.get(index as usize))
    else {
        return;
    };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::hover());
    let title = if year == month_key(Local::now().timestamp()).0 {
        (*name).to_owned()
    } else {
        format!("{name} {year} г.")
    };
    ui.painter().text(
        rect.left_center() + vec2(14., 0.),
        Align2::LEFT_CENTER,
        title,
        super::theme::semibold(13.),
        color("windowFg"),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    mod avatars;

    #[test]
    fn live_profile_status_survives_late_peer_response_and_returns_from_a_nested_card(){
        use crate::model::Presence;
        let ctx=egui::Context::default();
        let mut app=RAyugramApp::isolated(&ctx);
        app.account.id=301;
        let other=crate::app::test_dialog(302);
        open_link(&mut app,other);
        let online=Presence::Online{expires:chrono::Utc::now().timestamp() as i32+120};
        app.peer_info.update_presence(302,online);
        receive_info(&mut app,302,Ok(Info{presence:Some(Presence::LastMonth),..Default::default()}));
        for _ in 0..3 {profile_frame(&ctx,&mut app,vec![]);}
        let labels=profile_frame(&ctx,&mut app,vec![]);
        assert!(labels.iter().any(|(text,_)|text=="в сети"),"{labels:?}");
        open_card(&mut app,crate::app::test_dialog(303),true);
        app.peer_info.update_presence(302,Presence::Recently);
        assert_eq!(app.peer_info.live_presence,None);
        let parent=app.peer_info.parent_profile.take().unwrap();
        app.peer_info=*parent;
        let labels=profile_frame(&ctx,&mut app,vec![]);
        assert!(labels.iter().any(|(text,_)|text=="был(а) недавно"),"{labels:?}");
    }


    fn profile_frame(ctx:&egui::Context,app:&mut RAyugramApp,events:Vec<egui::Event>)->Vec<(String,Pos2)>{
        let mut out=ctx.run_ui(egui::RawInput{
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO,vec2(1252.,672.))),
            events,..Default::default()
        },|ui|{
            let mut body=ui.max_rect();
            body.min.y+=24.; // Production show_caption has already consumed this strip.
            let mut content=ui.new_child(egui::UiBuilder::new().max_rect(body));
            crate::ui::show_ayu_settings(app,&mut content,0.);
            show_overlay(&mut content,app);
            crate::ui::history_menu::dialog(&content,app);
            crate::ui::settings_notifications::peer_overlay(&content,app);
            crate::ui::peer_qr::overlay(&content,app);
        });
        out.textures_delta.clear();
        out.shapes.iter().filter_map(|s|match &s.shape {
            egui::Shape::Text(text) if s.clip_rect.contains(text.pos)=>Some((text.galley.job.text.clone(),text.pos+vec2(4.,7.))),
            _=>None
        }).collect()
    }
    fn press(ctx:&egui::Context,app:&mut RAyugramApp,at:Option<Pos2>,button:egui::PointerButton){
        for pressed in [true,false] {
            let events=if let Some(pos)=at{
                vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{button,pos,pressed,modifiers:Default::default()}]
            }else{
                vec![egui::Event::Key{key:egui::Key::Escape,physical_key:None,repeat:false,pressed,modifiers:Default::default()}]
            };
            profile_frame(ctx,app,events);
        }
    }
    #[test]
    fn channel_about_links_follow_the_profile_rules_and_keep_utf16_positions() {
        use crate::text::offsets::Utf16Map;
        let mut chat = crate::app::test_dialog(-1_000_000_000_045);
        chat.kind = ChatKind::Channel;
        chat.broadcast = true;
        chat.bot = false;
        chat.marks.premium = false;
        let info = Info {
            bio: "🐱 @channel, (github.com/AyuGram) t.me/channel https://nottelegram.org/path 1.2.3".into(),
            ..Default::default()
        };
        let values = |chat: &Chat| {
            let text = about_text(chat, &info);
            let map = Utf16Map::new(&text.text);
            text.entities.iter().map(|e| map.slice(e.range).unwrap().to_owned()).collect::<Vec<_>>()
        };
        let channel = values(&chat);
        assert_eq!(channel, ["@channel", "github.com/AyuGram", "t.me/channel", "https://nottelegram.org/path"]);
        let text = about_text(&chat, &info);
        assert!(matches!(rich_text::link(&Utf16Map::new(&text.text), &text.entities[1]),
            Some(rich_text::TextLink::External(url)) if url == "https://github.com/AyuGram"));
        chat.kind = ChatKind::Group;
        chat.broadcast = false;
        assert_eq!(values(&chat), ["@channel", "t.me/channel"]);
        chat.kind = ChatKind::Private;
        assert_eq!(values(&chat), ["@channel", "t.me/channel"]);
        chat.marks.premium = true;
        assert_eq!(values(&chat), channel);
        chat.marks.premium = false;
        chat.bot = true;
        assert_eq!(values(&chat), channel);
    }

    #[test]
    fn retry_failed_profile_keeps_parent_and_uses_a_fresh_request() {
        use egui::PointerButton::{Primary, Secondary};
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.account.id = 1;
        app.screen = crate::app::Screen::Main;
        let mut chat = crate::app::test_dialog(19);
        chat.kind = ChatKind::Private;
        chat.title = "Member".into();
        open_link(&mut app, chat);
        app.peer_info.parent_profile = Some(Box::new(State { chat: Some(-55), ..State::default() }));
        let initial = app.peer_info.token;
        receive_info(&mut app, 19, Err("Истекло время ожидания ответа Telegram".into()));
        profile_frame(&ctx, &mut app, vec![]);
        let retry = profile_frame(&ctx, &mut app, vec![]).into_iter()
            .find(|(label, _)| label == "Повторить").unwrap().1;
        press(&ctx, &mut app, Some(retry), Secondary);
        assert_eq!(app.peer_info.token, initial);
        assert!(matches!(app.peer_info.result, Some(Err(_))));
        press(&ctx, &mut app, Some(retry), Primary);
        assert_ne!(app.peer_info.token, initial);
        assert!(app.peer_info.result.is_none());
        assert_eq!(app.peer_info.chat, Some(19));
        assert_eq!(app.peer_info.parent_profile.as_deref().unwrap().chat, Some(-55));
        receive_info(&mut app, 19, Ok(Info::default()));
        assert!(matches!(app.peer_info.result, Some(Ok(_))));
        press(&ctx, &mut app, None, Primary);
        assert_eq!(app.peer_info.chat, Some(-55));
    }

    #[test]
    fn public_profile_links_have_independent_actions_and_modal_lifetime() {
        use grammers_tl_types::types::{fragment::CollectibleInfo, Username};
        use egui::PointerButton::{Primary,Secondary};
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.account.id = 1;
        let mut chat = crate::app::test_dialog(-1_000_000_000_045);
        chat.kind = ChatKind::Channel;
        chat.broadcast = true;
        chat.title = "Channel".into();
        chat.username = Some("old".into());
        assert_eq!(profile_link(&chat,None).as_deref(), Some("https://t.me/old"));
        assert_eq!(profile_link(&chat, Some(&Info::default())), None);
        open_link(&mut app, chat.clone());
        let entry = |name: &str, editable| Username {
            active: true, editable, username: name.into(), expired: false, deletable: false,
        };
        let data = Info {
            usernames: vec![entry("first", false), entry("second", true)],
            bio: "Title".into(),
            ..Default::default()
        };
        assert_eq!(profile_link(&chat, Some(&data)).as_deref(), Some("https://t.me/first"));
        app.peer_info.result = Some(Ok(data));
        let draw = |a: &mut RAyugramApp| {
            profile_frame(&ctx, a, Vec::new());
            profile_frame(&ctx, a, Vec::new())
        };
        let find = |labels: &[(String, Pos2)], t: &str| labels.iter()
            .find(|(s,_)| s == t).unwrap_or_else(|| panic!("missing {t} {labels:?}")).1;
        let labels = draw(&mut app);
        let first = find(&labels, "t.me/first");
        let second = find(&labels, "@second");
        assert!(first.y < second.y && second.y < find(&labels,"Title").y);
        app.screen = crate::app::Screen::Main;
        let qr = pos2(790., (first.y + second.y) / 2.);
        press(&ctx, &mut app, Some(qr), Secondary);
        assert!(app.peer_qr.is_none());
        press(&ctx, &mut app, Some(qr), Primary);
        assert!(app.peer_qr.is_some());
        find(&draw(&mut app), "Получить QR-код");
        press(&ctx, &mut app, None, Primary);
        draw(&mut app);
        assert!(app.peer_qr.is_none());
        assert_eq!(app.peer_info.chat, Some(chat.id));
        press(&ctx, &mut app, Some(second), Primary);
        assert!(app.peer_info.contact_notice.as_ref().unwrap().1.contains("Имя пользователя"));
        for (at, command) in [(first, "Копировать имя пользователя"), (second, "Копировать ссылку"), (first, "Поделиться")] {
            press(&ctx, &mut app, Some(at), Secondary);
            let rows = draw(&mut app);
            let choices = ["Копировать имя пользователя","Копировать ссылку","Поделиться"].map(|s| find(&rows, s));
            assert!(choices.windows(2).all(|w| w[0].y < w[1].y));
            press(&ctx, &mut app, Some(find(&rows, command)), Primary);
            draw(&mut app);
            assert!(!app.peer_info.public_name.open());
            if command == "Поделиться" {
                assert!(app.forwarding.selecting());
                app.forwarding.close_picker();
            } else {
                assert!(app.peer_info.contact_notice.as_ref().unwrap().1.contains(if at == first { "Имя" } else { "Ссылка" }));
            }
            assert_eq!(app.peer_info.chat, Some(chat.id));
        }
        press(&ctx, &mut app, Some(first), Primary);
        let token = app.peer_info.public_name.pending().expect("collectible lookup");
        assert!(app.peer_info.awaiting(token));
        app.peer_info.receive_page(token + 900, Ok(Page::CollectibleUsername(None)));
        assert_eq!(app.peer_info.public_name.pending(), Some(token));
        let result = || Ok(Page::CollectibleUsername(Some(Box::new(CollectibleInfo {
            purchase_date: 1_740_000_000, currency: "USD".into(), amount: 7471,
            crypto_currency: "TON".into(), crypto_amount: 104_000_000_000,
            url: "https://fragment.com/username/first".into(),
        }))));
        app.peer_info.receive_page(token, result());
        let labels = draw(&mut app);
        assert!(app.peer_info.public_name.open());
        assert!(labels.iter().any(|(s, _)| s.contains("104,00 ($74.71)")), "{labels:?}");
        let copy = find(&labels, "Копировать ссылку");
        let more = find(&labels, "Подробнее");
        assert!((copy.y - more.y - 48.).abs() < 1.);
        press(&ctx, &mut app, Some(copy), Primary);
        assert!(app.peer_info.public_name.open());
        assert_eq!(app.peer_info.contact_notice.as_ref().unwrap().1, "Ссылка скопирована");
        press(&ctx, &mut app, None, Primary);
        assert!(!app.peer_info.public_name.open());
        assert_eq!(app.peer_info.chat, Some(chat.id));
        app.peer_info.contact_notice = None;
        app.peer_info.public_name = usernames::State::loading(101, "first".into());
        app.peer_info.receive_page(101, Err("timeout".into()));
        draw(&mut app);
        assert!(app.peer_info.contact_notice.is_none());
        app.peer_info.public_name = usernames::State::loading(102, "first".into());
        app.peer_info.receive_page(102, Ok(Page::CollectibleUsername(None)));
        draw(&mut app);
        assert_eq!(app.peer_info.contact_notice.as_ref().unwrap().1, "Ссылка скопирована");
        app.peer_info.contact_notice = None;
        app.peer_info.public_name = usernames::State::loading(103, "first".into());
        app.peer_info.receive_page(103, result());
        app.ayu.streamer_mode = true;
        let labels = draw(&mut app);
        assert!(!app.peer_info.public_name.open());
        assert!(!labels.iter().any(|(s,_)| s.contains("first") || s.contains("@second")));
        assert!(app.peer_info.contact_notice.is_none());
    }

    #[test]
    fn recommendations_keep_profile_navigation_clicks_and_telegram_counts() {
        use crate::telegram::extras::Recommendations;
        use egui::PointerButton::{Primary, Secondary};
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.account.id = 7;
        app.screen = crate::app::Screen::Main;
        let mut source = crate::app::test_dialog(-1_000_000_000_045);
        source.kind = ChatKind::Channel;
        source.broadcast = true;
        let mut new = source.clone();
        new.id -= 1;
        new.title = "New Channel".to_owned();
        new.members_count = Some(1615);
        open_link(&mut app, source.clone());
        app.peer_info.result = Some(Ok(Info::default()));
        app.extras.similar.insert(source.id, Recommendations { peers: vec![new.clone()], more: 32 });
        app.ayu.local_premium = false;
        app.account.premium = false;
        assert!(similar::locked(&app, source.id));
        assert_eq!(similar::count(&app, source.id), 33);
        let draw = |a: &mut RAyugramApp| {
            profile_frame(&ctx, a, vec![]);
            profile_frame(&ctx, a, vec![])
        };
        let find = |rows: &[(String, Pos2)], name: &str| rows.iter()
            .find(|(s, _)| s == name).unwrap_or_else(|| panic!("missing {name} {rows:?}")).1;
        app.ayu.hide_similar_channels = true;
        assert_eq!(similar::count(&app, source.id), 0);
        assert!(!draw(&mut app).iter().any(|(s, _)| s.contains("похожих")));
        apply(&mut app, &source, Action::OpenSimilar(new.id));
        assert!(app.selected_chat.is_none());
        app.ayu.hide_similar_channels = false;
        let at = find(&draw(&mut app), "33 похожих канала");
        press(&ctx, &mut app, Some(at), Secondary);
        assert!(app.peer_info.view == View::Details);
        press(&ctx, &mut app, Some(at), Primary);
        let rows = draw(&mut app);
        assert!(app.peer_info.view == View::Similar);
        find(&rows, "Похожие каналы");
        find(&rows, "1\u{a0}615 подписчиков");
        find(&rows, "ПОКАЗАТЬ БОЛЬШЕ КАНАЛОВ");
        press(&ctx, &mut app, Some(find(&rows, "New Channel")), Secondary);
        assert!(app.selected_chat.is_none());
        press(&ctx, &mut app, None, Primary);
        assert!(app.peer_info.view == View::Details);
        assert_eq!(app.peer_info.chat, Some(source.id));
        app.account.premium = true;
        assert!(!similar::locked(&app, source.id));
        app.extras.similar.get_mut(&source.id).unwrap().more = 0;
        let at = find(&draw(&mut app), "1 похожий канал");
        press(&ctx, &mut app, Some(at), Primary);
        let rows = draw(&mut app);
        assert!(!rows.iter().any(|(s, _)| s.contains("БОЛЬШЕ КАНАЛОВ")));
        press(&ctx, &mut app, Some(find(&rows, "New Channel")), Primary);
        assert_eq!(app.selected_chat, Some(new.id));
        assert!(app.peer_info.chat.is_none());
    }
    #[test]
    fn person_from_log_hides_phone_and_confirms_only_the_current_profile() {
        use crate::telegram::peer_info::block::State as Flags;
        use crate::ui::history_menu::{busy,confirming_profile};
        use egui::PointerButton::{Primary, Secondary};
        let ctx=egui::Context::default();
        let mut app=RAyugramApp::isolated(&ctx);
        app.account.id=1;
        app.selected_chat=Some(-1_000_000_000_045);
        let mut chat=crate::app::test_dialog(42);
        chat.title="Участник".into();
        open_link(&mut app,chat.clone());
        app.peer_info.result=Some(Ok(Info{
            block:Some(Flags{id:42,name:chat.title.clone(),blocked:false,report_spam:false}),
            ..Default::default()
        }));
        let draw=|a:&mut RAyugramApp|{
            profile_frame(&ctx,a,vec![]);
            profile_frame(&ctx,a,vec![])
        };
        let labels=draw(&mut app);
        let find=|t:&str|labels.iter().find(|(s,_)|s==t).unwrap_or_else(||panic!("{t} {labels:?}")).1;
        assert!(find("Скрыт").y < find("Телефон").y);
        let at=find("Заблокировать");
        press(&ctx,&mut app,Some(at),Secondary);
        assert!(!confirming_profile(&app,42));
        for escape in [true,false] {
            press(&ctx,&mut app,Some(at),Primary);
            let prompts=draw(&mut app);
            assert!(confirming_profile(&app,42));
            assert!(!confirming_profile(&app,app.selected_chat.unwrap()));
            assert!(prompts.iter().any(|(s,_)|s=="Заблокировать Участник"));
            assert!(!prompts.iter().any(|(s,_)|s=="Пожаловаться на спам"));
            let cancel=prompts.iter().find(|(s,_)|s=="Отмена").unwrap().1;
            press(&ctx,&mut app,(!escape).then_some(cancel),Primary);
            draw(&mut app);
            assert_eq!(app.peer_info.chat,Some(42));
            assert!(!confirming_profile(&app,42) && !busy(&app));
        }
        if let Some(Ok(info))=&mut app.peer_info.result{
            info.block.as_mut().unwrap().report_spam=true;
        }
        press(&ctx,&mut app,Some(at),Primary);
        assert!(draw(&mut app).iter().any(|(s,_)|s=="Пожаловаться на спам"));
        blocked_updated(&mut app,42,true);
        let rows=draw(&mut app);
        assert!(rows.iter().any(|(s,_)|s=="Разблокировать"));
        assert!(!confirming_profile(&app,42) && !busy(&app));
        if let Some(Ok(info))=&mut app.peer_info.result{info.bio="Текст".into();}
        assert!(!draw(&mut app).iter().any(|(s,_)|s=="Скрыт"));
    }
    #[test]
    fn profile_from_exception_preserves_settings_and_confirms_the_right_channel(){
        use crate::telegram::channel_tools::MenuRights;
        use egui::PointerButton::{Primary,Secondary};
        let ctx=egui::Context::default();
        let mut app=RAyugramApp::isolated(&ctx);
        app.show_settings=true;
        app.settings_page=crate::ui::SettingsPage::Notifications;
        app.account.id=1;
        app.selected_chat=Some(55);
        let mut chat=crate::app::test_dialog(-1_000_000_000_045);
        chat.title="Проверка".into();
        chat.kind=ChatKind::Channel;
        chat.broadcast=true;
        open_link(&mut app,chat.clone());
        app.peer_info.result=Some(Ok(Info{
            rights:Some(MenuRights{joined:true,..Default::default()}),
            gifts_available:true,members:Some(42570),..Default::default()
        }));
        let draw=|a:&mut RAyugramApp|{
            profile_frame(&ctx,a,vec![]);
            profile_frame(&ctx,a,vec![])
        };
        let labels=draw(&mut app);
        let find=|t:&str|labels.iter().find(|(s,_)|s==t).unwrap_or_else(||panic!("{t} {labels:?}")).1;
        let order=["Звук","Подарок","Покинуть","Ещё"].map(find);
        assert!(order.windows(2).all(|w|w[0].x<w[1].x));
        assert!((find("42\u{a0}570 подписчиков").y-194.).abs()<4.,"{labels:?}");
        press(&ctx,&mut app,Some(order[2]),Secondary);
        assert!(!crate::ui::history_menu::confirming_profile(&app,chat.id));
        let leave = find("Покинуть канал");
        press(&ctx, &mut app, Some(leave), Secondary);
        assert!(!crate::ui::history_menu::confirming_profile(&app,chat.id));
        for (escape, at) in [(false,order[2]),(true,leave)] {
            press(&ctx,&mut app,Some(at),Primary);
            let prompts=draw(&mut app);
            assert!(crate::ui::history_menu::confirming_profile(&app,chat.id));
            assert!(!crate::ui::history_menu::confirming_profile(&app,55));
            let cancel=prompts.iter().find(|(s,_)|s=="Отмена").expect("confirmation");
            press(&ctx,&mut app,(!escape).then_some(cancel.1),Primary);
            draw(&mut app);
            assert!(!crate::ui::history_menu::confirming_profile(&app,chat.id));
            assert!(!crate::ui::history_menu::busy(&app));
            assert_eq!(app.peer_info.chat,Some(chat.id));
        }
        press(&ctx,&mut app,Some(pos2(456.,79.)),Primary);
        assert_eq!(app.peer_info.chat,None);
        assert_eq!(app.selected_chat,Some(55));
        assert!(app.show_settings);
        assert_eq!(app.settings_page,crate::ui::SettingsPage::Notifications);
    }

    #[test]
    fn profile_notification_editors_pop_one_layer_and_only_save_the_target() {
        use crate::telegram::{
            channel_tools::{MenuRights, Tone},
            settings_notifications::{ExtraAction, ExtraValues, PeerValues},
        };
        use crate::ui::settings_notifications::editing_profile;
        use egui::PointerButton::{Primary, Secondary};
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.show_settings = true;
        app.settings_page = crate::ui::SettingsPage::Notifications;
        app.account.id = 1;
        app.selected_chat = Some(55);
        let id = -1_000_000_000_045;
        let mut chat = crate::app::test_dialog(id);
        chat.kind = ChatKind::Channel;
        chat.broadcast = true;
        open_link(&mut app, chat);
        app.peer_info.result = Some(Ok(Info {
            rights: Some(MenuRights { joined: true, ..Default::default() }),
            notify: PeerValues { until: Some(i32::MAX), tone: Some(Tone::Ringtone(654)) },
            ..Default::default()
        }));
        let draw = |a: &mut RAyugramApp| {
            profile_frame(&ctx, a, vec![]);
            profile_frame(&ctx, a, vec![])
        };
        let click = |a: &mut RAyugramApp, label: &str, button| {
            let labels = draw(a);
            let pos = labels.iter().rfind(|(s, _)| s == label)
                .unwrap_or_else(|| panic!("missing {label}: {labels:?}")).1;
            press(&ctx, a, Some(pos), button);
        };
        let esc = |a: &mut RAyugramApp| press(&ctx, a, None, Primary);
        let visible = |a: &mut RAyugramApp, label: &str| draw(a).iter().any(|(s, _)| s == label);
        click(&mut app, "Звук", Secondary);
        assert!(visible(&mut app, "Включить уведомления"));
        click(&mut app, "Выключить на время…", Primary);
        assert!(editing_profile(&app, id));
        assert!(visible(&mut app, "15 минут"));
        let wheel = ctx.memory(|m|m.area_rect(egui::Id::unique("notify-mute-duration"))).unwrap();
        assert_eq!(wheel.size(), vec2(320., 302.));
        press(&ctx, &mut app, Some(wheel.right_top() + vec2(-24., 24.)), Primary);
        click(&mut app, "Настроить", Primary);
        assert!(visible(&mut app, "часов"));
        assert!(visible(&mut app, "8"));
        assert!(!visible(&mut app, "15 минут"));
        esc(&mut app);
        assert!(visible(&mut app, "15 минут"));
        esc(&mut app);
        assert!(!editing_profile(&app, id));
        assert_eq!(app.peer_info.chat, Some(id));
        assert!(!app.notify_pending(id));
        for save in [false, true] {
            click(&mut app, "Звук", Secondary);
            click(&mut app, "Выбрать звук", Primary);
            app.notification_settings.apply(ExtraAction::Tones,
                Ok(ExtraValues::Tones(vec![(654, "Мелодия".into())])));
            assert!(editing_profile(&app, id));
            assert!(visible(&mut app, "Громкость"));
            let volume = draw(&mut app).into_iter().find(|(s, _)| s=="100%").unwrap().1;
            press(&ctx, &mut app, Some(volume - vec2(145., 0.)), Primary);
            assert!(!visible(&mut app, "100%"));
            assert!(app.settings.notifications.volumes.is_empty());
            click(&mut app, "Мелодия", Secondary);
            assert!(visible(&mut app, "Удалить"));
            esc(&mut app);
            assert!(visible(&mut app, "Без звука"));
            assert!(!visible(&mut app, "Удалить"));
            click(&mut app, "Без звука", Primary);
            // The native slider collapses over 200 ms. Drive the actual
            // transition through its final frame before testing geometry.
            for _ in 0..14 {
                profile_frame(&ctx, &mut app, vec![]);
            }
            assert!(!visible(&mut app, "Громкость"));
            click(&mut app, if save { "Сохранить" } else { "Отмена" }, Primary);
            draw(&mut app);
            assert!(!editing_profile(&app, id));
            assert_eq!(app.peer_info.chat, Some(id));
            assert_eq!(app.selected_chat, Some(55));
            assert!(!app.notify_pending(55));
            assert_eq!(app.notify_pending(id), save);
            assert_eq!(app.settings.notifications.volumes.len(), usize::from(save));
        }
    }

    #[test]
    fn profile_grows_when_telegram_details_arrive() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let mut chat = super::super::chats::tests::private_chat(-1_000_000_000_042);
        chat.kind = ChatKind::Group;
        app.peer_info.chat = Some(chat.id);
        app.peer_info.linked = Some(chat);

        let frame = |app: &mut RAyugramApp| {
            for _ in 0..3 {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(802., 800.))),
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |ui| show_overlay(ui, app));
                output.textures_delta.clear();
            }
            ctx.memory(|memory| memory.area_rect(egui::Id::unique("peer-profile-overlay")))
                .unwrap()
        };

        let initial = frame(&mut app);
        assert!(initial.height() < 500.);
        app.peer_info.result = Some(Ok(Info {
            bio: "Описание группы.\n".repeat(30),
            ..Info::default()
        }));
        let loaded = frame(&mut app);
        assert_eq!(loaded.top(), initial.top());
        assert!(loaded.height() > 730., "{loaded:?}");
        assert!(loaded.bottom() <= 801., "{loaded:?}");
    }
}

fn visible_presence(ui:&egui::Ui,app:&RAyugramApp,chat:&Chat,info:Option<&Info>)->Option<profile::Presence>{
    if chat.bot || chat.id<=0 {return None;}
    let status=app.own_presence.filter(|_|chat.id==app.account.id)
        .or_else(||app.peer_info.live_presence.filter(|_|app.peer_info.chat==Some(chat.id)))
        .or_else(||info.and_then(|i|i.presence))
        .or(chat.presence);
    if let Some(profile::Presence::Online{expires})=status {
        let Some(expiry) = crate::telegram::clock::local_time(i64::from(expires)) else {return status;};
        let remaining=expiry.timestamp_millis()-Local::now().timestamp_millis();
        if remaining>0 {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(remaining as u64));
        }
    }
    status
}

//! Ayu controls whose availability depends on a particular peer, selection or account.
use super::{assets, channel_tools::resource, history_menu, theme::color};
use crate::{
    app::RAyugramApp as App,
    ayu::settings::ContextMenuVisibility as Visibility,
    model::{Chat, ChatKind, Message},
    telegram::{
        Command,
        extras::{Bot, Recommendations, Repeat, Reply, Request},
        stickers::Item,
    },
};
use eframe::egui::{self, Color32, Rect, Vec2};
use grammers_tl_types::{enums::AiComposeTone, types::SponsoredMessage};
use std::collections::{BTreeMap, BTreeSet};

#[cfg(windows)]
mod mini;
#[cfg(windows)]
pub(super) use mini::caption::Caption as PanelCaption;

/// Window::Theme::WebViewParams. Resolve the current accent on the UI thread.
pub(super) fn web_theme() -> String {
    let roles = [
        ("bg_color", "windowBg"),
        ("secondary_bg_color", "boxDividerBg"),
        ("text_color", "windowFg"),
        ("hint_color", "windowSubTextFg"),
        ("link_color", "windowActiveTextFg"),
        ("button_color", "windowBgActive"),
        ("button_text_color", "windowFgActive"),
        ("header_bg_color", "windowBg"),
        ("accent_text_color", "lightButtonFg"),
        ("section_bg_color", "lightButtonBg"),
        ("section_header_text_color", "windowActiveTextFg"),
        ("subtitle_text_color", "windowSubTextFg"),
        ("destructive_text_color", "attentionButtonFg"),
        ("bottom_bar_bg_color", "windowBg"),
    ];
    let mut params = serde_json::Map::new();
    for (key, role) in roles {
        let [r,g,b,_] = color(role).to_srgba_unmultiplied();
        params.insert(key.into(), format!("#{r:02x}{g:02x}{b:02x}").into());
    }
    serde_json::Value::Object(params).to_string()
}

#[test]
fn web_view_receives_desktop_palette() {
    let params: serde_json::Value = serde_json::from_str(&web_theme()).unwrap();
    let map = params.as_object().unwrap();
    assert_eq!(map.len(), 14);
    assert_eq!(map["bg_color"], map["header_bg_color"]);
    assert!(map.values().all(|v| v.as_str().is_some_and(|s| s.starts_with('#') && s.len()==7)));
}

pub(crate) mod music;
pub(super) mod attach;
mod shot;
#[cfg(windows)]
pub(crate) mod tray;
type Hidden = BTreeMap<i64, BTreeSet<i32>>;
use crate::telegram::bots::{Session, Source, WebApp};

pub(super) struct MiniApp {
    pub web: WebApp,
    pub(super) report: Option<super::message_report::Report>,
    // As in AttachWebView::open, the launch origin is part of the instance key.
    // None denotes a launch from the side menu.
    source: Option<Source>,
    pub session: Option<(Session, std::time::Instant)>,
    #[cfg(windows)]
    child: Option<mini::Child>,
}

pub(super) fn activate_app(app: &App, bot: i64, source: Option<Source>) -> bool {
    let Some(_instance) = app.extras.apps.iter().find(|i| i.web.bot == bot && i.source == source) else {
        return false;
    };
    #[cfg(windows)]
    if let Some(child) = &_instance.child { child.activate(app); }
    true
}

pub(super) fn open_app(app: &mut App, web: WebApp, source: Option<Source>, session: Option<Session>) {
    if activate_app(app, web.bot, source) { return; }
    app.extras.apps.push(MiniApp {
        web, source, report: None,
        session: session.map(|s| (s, std::time::Instant::now() + std::time::Duration::from_secs(50))),
        #[cfg(windows)]
        child: None,
    });
}
#[derive(Default)]
pub(crate) struct State {
    pub music: music::Music,
    pub(super) keyboard: super::chats::bot_keyboard::State,
    hidden: Option<Hidden>,

    pub confirm_url: Option<String>,
    pub shot: Option<(Chat, Vec<i32>)>,
    capture: Option<shot::Capture>,
    pub(super) rendering_shot: bool,
    pub bots: Option<Vec<Bot>>,
    pub(super) attach: attach::Menu,
    refresh: Vec<(std::time::Instant, Request)>,
    pub launch: Option<Bot>,
    pub(super) apps: Vec<MiniApp>,
    greeting: Option<Item>,
    greeting_requested: bool,
    info: BTreeMap<i64, (i32, bool)>,
    tones: Option<Vec<AiComposeTone>>,
    rewrite: Option<(i64, Option<i32>, String, String)>,
    pub similar: BTreeMap<i64, Recommendations>,
    joined: BTreeSet<i64>,
    last_active: i64,
    other_online: i64,
    delays: Option<(i32, i32, i32)>,
    sponsored: BTreeMap<i64, Option<SponsoredMessage>>,
}
impl State {
    pub(crate) fn lock(&mut self) {
        self.apps.clear();
        self.capture=None;
        self.shot=None;
        self.launch=None;
    }
    pub fn has_drawer_bots(&self) -> bool {
        self.bots.as_ref().is_some_and(|bots| !bots.is_empty())
    }
    pub fn hidden(&self, chat: i64, id: i32) -> bool {
        self.hidden
            .as_ref()
            .and_then(|h| h.get(&chat))
            .is_some_and(|ids| ids.contains(&id))
    }
}
pub(super) fn request(app: &App, req: Request) {
    app.send(Command::Extra(app.account.id, req))
}
pub(crate) fn receive(app: &mut App, result: Result<Reply, String>) {
    let reply = match result {
        Ok(r) => r,
        Err(e) => {
            app.global_error = Some(e);
            return;
        }
    };
    match reply {
        Reply::Keyboard(reply) => super::chats::bot_keyboard::receive(app, reply),
        Reply::Done => (),
        Reply::Unavailable(req) => {
            let delay = std::time::Duration::from_secs(60);
            app.extras
                .refresh
                .push((std::time::Instant::now() + delay, req));
            app.context.request_repaint_after(delay);
        }
        Reply::Cover(token,id,image)=>app.extras.music.received_cover(&app.context,token,id,image),
        Reply::Music(token,id, file) => {
            if app.extras.music.token!=token{return;}
            let file=match file{
                Ok(file)=>file,
                Err(e)=>{app.extras.music.failed();app.global_error=Some(e);return;}
            };
            #[cfg(windows)]
            {
                let result=app.store_settings.window.ok_or_else(||"Окно плеера недоступно".to_owned())
                  .and_then(|hwnd|app.extras.music.play(id,file,hwnd,app.settings.music).map_err(|e|e.to_string()));
                if let Err(error)=result{app.extras.music.failed();app.global_error=Some(error);}
            }
            #[cfg(not(windows))]
            {let _=(file,id);app.extras.music.failed();}
        }
        Reply::OtherOnline(ts) => app.extras.other_online = i64::from(ts) * 1000,
        Reply::Delays(timeout, cloud, default) => {
            app.extras.delays = Some((timeout, cloud, default))
        }
        Reply::Joined(chat) => {
            app.extras.joined.insert(chat);
        }
        Reply::Author(id, author) => {
            if app.selected_chat != Some(id) && app.discussion(id).is_none() {
                return;
            }
            app.channel_tools.search = Default::default();
            app.channel_tools.search.author = Some((id, author));
            app.channel_tools.search.focus = true;
            app.chat_search_active = true;
            app.chat_search.clear();
        }
        Reply::Similar(id, list) => {
            app.extras.similar.insert(id, list);
        }
        Reply::Sponsored(id, ad) => {
            app.extras.sponsored.insert(id, ad);
        }
        Reply::Drawer(lists) => attach::loaded(app,lists),
        Reply::RefreshDrawer => attach::invalidate(app),
        Reply::JoinRequests { chat, count } => {
            super::channel_settings::join_request_count(app, chat, count);
            super::peer_info::join_requests::changed(&mut app.peer_info, chat);
        }
        Reply::MenuIcon(token,id,image) => attach::icon(app,token,id,image),
        Reply::BotRemoved(id) => attach::removed(app,id),
        Reply::Launch(web) => open_app(app, web, None, None),
        Reply::Greeting(item) => app.extras.greeting = item,
        Reply::ComposeInfo(id, ttl, gift) => {
            app.extras.info.insert(id, (ttl, gift));
        }
        Reply::Preview(generation,token,result) if generation == app.auth_generation =>
            if !super::channel_settings::poll_preview(app,token,&result) {
                super::chats::draft_page::received(app,token,result);
            },
        Reply::Preview(..) => (),
        Reply::Tones(list) => app.extras.tones = Some(list),
        Reply::Styled(generation,token,result) => if app.auth_generation==generation{
            super::chats::field::style::receive(app,token,result);
        },
        Reply::Rewrite(chat, topic, text, new) => {
            app.extras.rewrite = Some((chat, topic, text, new))
        }
    }
}
pub(super) fn tick(root: &egui::Ui, app: &mut App) {
    if app.account.id <= 0 {
        return;
    }

    super::chats::bot_keyboard::tick(app);
    if app.extras.hidden.is_none()
        && let Some(path) = app.hidden_path()
    {
        match std::fs::read(path) {
            Ok(raw) => match serde_json::from_slice(&raw) {
                Ok(hidden) => app.extras.hidden = Some(hidden),
                Err(e) => {
                    app.global_error = Some(e.to_string());
                    return;
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                app.extras.hidden = Some(Hidden::default())
            }
            Err(e) => {
                app.global_error = Some(e.to_string());
                return;
            }
        }
    }
    let now = std::time::Instant::now();
    let state = &mut app.extras;
    state.refresh.retain(|(when, req)| {
        if *when > now {
            return true;
        }
        match req {
            Request::ComposeInfo(id) => {
                state.info.remove(id);
            }
            Request::Greeting => state.greeting_requested = false,
            Request::Tones => state.tones = None,
            Request::Sponsored(id) => {
                state.sponsored.remove(id);
            }
            Request::Similar(id) => {
                state.similar.remove(id);
            }
            Request::Drawer => {
                state.attach.pending=false;
                state.bots=None;
            },
            _ => (),
        }
        false
    });
    // A hidden bot still has to be discoverable in the appearance settings.
    if app.show_settings || (app.show_menu && app.ayu.show_bots_in_drawer)
        || (!app.show_menu && app.selected_chat.is_some() && app.ayu.show_attach_button_in_message_field) {
        attach::ensure_loaded(app);
    }
    if let Some(id) = app.selected_chat
        && let Some(chat) = app.chats.iter().find(|c| c.id == id)
    {
        if chat.broadcast && !app.ayu.disable_ads && !app.extras.sponsored.contains_key(&id) {
            app.extras.sponsored.insert(id, None);
            request(app, Request::Sponsored(id));
        }
        if ordinary_user(chat)
            && !app.ayu.disable_greeting_sticker
            && app
                .visible_history(id)
                .is_some_and(|h| h.initialized && h.messages.is_empty())
        {
            if !app.extras.greeting_requested {
                app.extras.greeting_requested = true;
                request(app, Request::Greeting);
            }
            if let Some(item) = &app.extras.greeting {
                app.emoji_panel.media.request_preview(item);
            }
        }
    }

    if root.input(|i| i.viewport().focused.unwrap_or(i.focused)) {
        app.extras.last_active = chrono::Utc::now().timestamp_millis();
    }
    if let Some(chat) = app.selected_chat
        && app.extras.joined.contains(&chat)
        && app.chats.iter().any(|c| c.id == chat && c.broadcast)
    {
        load_similar(app, chat);
    }
}

pub(super) enum Action {
    Music(music::Action),
    Hide(i64, Vec<i32>),
    Filter(i64, String),
    Request(Request),
    Greeting(i64, Item),
}
pub(super) fn apply(app: &mut App, action: Action) {
    match action {
        Action::Music(act) => music::apply(app,act),
        Action::Request(req) => request(app, req),
        Action::Greeting(chat, item) => super::send_confirmation::document(app, chat, item, false),
        Action::Filter(chat, s) => app.ayu_filter_ui.from_selection(chat, s),
        Action::Hide(id, ids) => {
            let (Some(path), Some(mut hidden)) = (app.hidden_path(), app.extras.hidden.clone())
            else {
                return;
            };
            hidden.entry(id).or_default().extend(ids);
            match serde_json::to_vec(&hidden)
                .map_err(std::io::Error::other)
                .and_then(|data| crate::storage::atomic::write_atomic(&path, &data))
            {
                Ok(()) => app.extras.hidden = Some(hidden),
                Err(e) => app.global_error = Some(e.to_string()),
            }
        }
    }
}
fn visible(v: Visibility, m: egui::Modifiers) -> bool {
    match v {
        Visibility::Visible => true,
        Visibility::Hidden => false,
        Visibility::VisibleWithModifier => m.shift || m.ctrl,
    }
}
pub(super) fn menu(
    ui: &mut egui::Ui,
    app: &App,
    chat: &Chat,
    msg: &Message,
    mods: egui::Modifiers,
) -> Option<Action> {
    let s = &app.ayu;
    if msg.id <= 0 {
        return None;
    }
    macro_rules! row {
        ($icon:literal,$label:literal) => {{
            let texture = assets::load_adaptive_mask(
                ui.ctx(),
                concat!("ayu-context-", $icon),
                resource!($icon),
            );
            super::chats::menu_row(ui, Some(&texture), $label, color("windowFg"))
        }};
    }
    if s.filters_enabled
        && visible(s.show_add_filter_in_context_menu, mods)
        && !s.streamer_mode
        && let Some(sel) = super::fragment::current(ui.ctx(), (app.account.id, chat.id, msg.id))
        && sel.over && !sel.body.is_empty() && msg.text.contains(&sel.body.text)
        && row!("menu/add_to_folder", "Добавить фильтр").clicked()
    {
        return Some(Action::Filter(chat.id, sel.body.text));
    }
    if chat.kind != ChatKind::Saved
        && app.extras.hidden.is_some()
        && visible(s.show_hide_message_in_context_menu, mods)
        && row!("menu/clear", "Скрыть").clicked()
    {
        let ids = msg
            .grouped_id
            .and_then(|group| {
                Some(
                    app.visible_history(chat.id)?
                        .messages
                        .iter()
                        .filter(|m| m.grouped_id == Some(group))
                        .map(|m| m.id)
                        .collect(),
                )
            })
            .unwrap_or_else(|| vec![msg.id]);
        return Some(Action::Hide(chat.id, ids));
    }
    if matches!(chat.kind, ChatKind::Group | ChatKind::Channel)
        && !chat.broadcast
        && visible(s.show_user_messages_in_context_menu, mods)
        && let Some(id) = msg.sender_id
        && row!("menu/auto_delete", "Сообщения пользователя").clicked()
    {
        return Some(Action::Request(Request::Author(
            chat.id,
            id,
            msg.sender.clone().unwrap_or_else(|| id.to_string()),
        )));
    }
    if !chat.broadcast
        && !msg.is_service
        && !msg.local_deleted
        && app.forum_writable(chat.id)
        && app.allows_forward(chat, msg)
        && visible(s.show_repeat_message_in_context_menu, mods)
        && row!("ayu/repeat", "Повторить сообщение").clicked()
    {
        let ghost = s.ghost_profile(app.account.id as u64).reduce();
        let plain = ui.input(|i| i.modifiers.shift);
        let reply = msg
            .reply_to
            .as_ref()
            .filter(|_| plain || app.discussion(chat.id).is_some())
            .map(|r| r.message_id);
        return Some(Action::Request(Request::Repeat(Repeat {
            chat: chat.id,
            message: msg.id,
            topic: app.composer_topic(chat.id),
            reply,
            no_quote: plain || (app.discussion(chat.id).is_some() && !chat.forum),
            schedule: ghost
                .use_scheduled_messages
                .then(|| chrono::Utc::now().timestamp() as i32 + 12),
            silent: ghost.send_without_sound,
        })));
    }
    if visible(s.show_message_details_in_context_menu, mods) {
        let b = row!("menu/info", "Детали");
        history_menu::arrow(ui, b.rect);
        history_menu::submenu(ui, &b, |ui| {
            ui.set_width(286.);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            details(ui, msg, !s.streamer_mode);
        });
    }
    None
}

// AyuGram ContextActionWithSubText uses a separate second line and copies
// its unabridged value, including when the displayed value is elided.
fn details(ui: &mut egui::Ui, msg: &Message, copy: bool) {
    macro_rules! line {
        ($icon:literal, $label:literal, $value:expr) => {{
            let icon = assets::load_adaptive_mask(
                ui.ctx(),
                concat!("ayu-detail-", $icon),
                resource!($icon),
            );
            let value = $value;
            let (rect, b) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 43.), egui::Sense::click());
            let hover = b.hovered() || b.is_pointer_button_down_on();
            if hover {
                ui.painter().rect_filled(
                    rect,
                    0.,
                    color(if b.is_pointer_button_down_on() {
                        "windowBgRipple"
                    } else {
                        "windowBgOver"
                    }),
                );
            }
            super::paint_icon(
                ui.painter(),
                &icon,
                Rect::from_center_size(rect.left_center() + Vec2::new(27., 0.), Vec2::splat(24.)),
                color("windowBoldFg"),
            );
            let left = rect.min + Vec2::new(54., 4.);
            ui.painter().text(
                left,
                egui::Align2::LEFT_TOP,
                $label,
                egui::FontId::proportional(13.),
                color(if hover { "windowFgOver" } else { "windowFg" }),
            );
            let font = egui::FontId::proportional(12.);
            let (display, _) = super::appearance::elided_text(
                ui,
                &value,
                font.clone(),
                color("windowSubTextFg"),
                rect.width() - 71.,
            );
            ui.painter().text(
                left + Vec2::new(0., 18.),
                egui::Align2::LEFT_TOP,
                display,
                font,
                color(if hover {
                    "windowSubTextFgOver"
                } else {
                    "windowSubTextFg"
                }),
            );
            if b.clicked() && copy {
                ui.ctx().copy_text(value);
                ui.close();
            }
        }};
    }
    let date = |ts| {
        crate::telegram::clock::local_time(ts)
            .map(|d| d.format("%d.%m.%Y в %H:%M:%S").to_string())
            .unwrap_or_default()
    };
    if let Some(v) = msg.views.filter(|v| *v > 0) {
        line!("menu/show_in_chat", "Кол-во просмотров", v.to_string());
    }
    if let Some(v) = msg.forwards.filter(|v| *v > 0) {
        line!("menu/view_replies", "Кол-во пересылок", v.to_string());
    }
    if msg.views.unwrap_or(0) > 0 || msg.forwards.unwrap_or(0) > 0 {
        history_menu::separator(ui);
    }
    line!("menu/info", "ID", msg.id.to_string());
    line!("menu/calendar", "Дата", date(msg.timestamp));
    if let Some(ts) = msg.edit_date.filter(|_| !msg.edit_hide) {
        line!("menu/edit", "Дата изменения", date(ts));
    }
    if let Some(ts) = msg.forwarded_from.as_ref().and_then(|f| f.original_date) {
        line!("menu/auto_delete", "Дата пересылки", date(ts));
    }
    if let Some(m) = &msg.media {
        let mime = m.mime_type.as_ref().filter(|s| !s.is_empty());
        let name = m.file_name.as_ref().filter(|s| !s.is_empty());
        if m.file_size.is_some()
            || mime.is_some()
            || name.is_some()
            || m.resolution.is_some()
            || m.dc_id.is_some()
        {
            history_menu::separator(ui);
        }
        if let Some(n) = m.file_size {
            line!(
                "menu/download",
                "Размер файла",
                crate::media::presentation::format_file_size(n)
            );
        }
        if let Some(s) = mime {
            line!("menu/all_media", "Тип медиа", s.clone());
        }
        if let Some(s) = name {
            line!("ayu/edits_history", "Название файла", s.clone());
        }
        if let Some((w, h)) = m.resolution {
            line!("menu/stats", "Разрешение", format!("{w}x{h}"));
        }
        if let Some(dc) = m.dc_id {
            let city = match dc {
                1 | 3 => "Miami FL, USA",
                2 | 4 => "Amsterdam, NL",
                5 => "Singapore, SG",
                _ => "UNKNOWN",
            };
            line!(
                "menu/boosts",
                "Датацентр",
                if dc < 1 {
                    "DC_UNKNOWN".to_owned()
                } else {
                    format!("DC{dc}, {city}")
                }
            );
        }
    }
}

pub(crate) fn confirm(root: &egui::Ui, key: &str, text: &str, label: &str) -> Option<bool> {
    let result = egui::Modal::new(egui::Id::unique(key))
        .frame(super::chats::popup_frame())
        .show(root.ctx(), |ui| {
            ui.set_width(364.);
            history_menu::confirmation_text(ui, text);
            history_menu::footer(ui, label, false, true, false, true)
        });
    if result.inner.0 {
        Some(true)
    } else if result.inner.1 || result.should_close() {
        Some(false)
    } else {
        None
    }
}
pub(super) fn show(root: &egui::Ui, app: &mut App) {
    super::chats::bot_keyboard::dialogs(root, app);
    if let Some(bot) = app.extras.launch.take() && !activate_app(app, bot.id, None) {
        let ok = if bot.disclaimer {
            confirm(
                root,
                "launch-bot",
                &format!(
                    "Запустить мини-приложение «{}»?\nОно получит доступ к Вашей общедоступной информации.",
                    bot.title
                ),
                "Запустить",
            )
        } else {
            Some(true)
        };
        match ok {
            Some(true) => request(app, Request::Launch(bot, app.ayu.spoof_webview_as_android, web_theme())),
            None => app.extras.launch = Some(bot),
            _ => (),
        }
    }
    let invoice_result = super::settings_store::show_invoice(root, app);
    #[cfg(windows)]
    mini::show(root, app, invoice_result);
    #[cfg(not(windows))]
    let _ = invoice_result;
    if let Some((key, peer)) = app.selected_chat.and_then(|chat| {
        let key = egui::Id::unique(("joined-similar", app.account.id, chat)).with("selected");
        root.data(|d| d.get_temp::<Chat>(key)).map(|c| (key, c))
    }) {
        root.data_mut(|d| d.remove::<Chat>(key));
        app.select_discovered_chat(peer);
    }
    if let Some((chat, topic, draft, result)) = app.extras.rewrite.take() {
        if app.selected_chat == Some(chat) && app.composer_topic(chat) == topic {
            match confirm(root, "ai-compose-review", &result, "Применить") {
                Some(true) => {
                    let current = app.take_composer_draft(chat);
                    app.set_composer_draft(chat, if draft == current { result } else { current });
                }
                None => app.extras.rewrite = Some((chat, topic, draft, result)),
                _ => (),
            }
        }
    }
    if let Some(url) = app.extras.confirm_url.clone()
        && let Some(ok) = confirm(
            root,
            "ayu-open-url",
            &format!("Перейти по ссылке?\n{url}"),
            "Открыть",
        )
    {
        app.extras.confirm_url = None;
        if ok {
            root.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
    }
    shot::show(root, app);
}

impl State {
    pub fn update_timer(&mut self, id: i64, ttl: i32) {
        if let Some(info) = self.info.get_mut(&id) {
            info.0 = ttl;
        }
    }
}
fn ordinary_user(chat: &Chat) -> bool {
    chat.kind == ChatKind::Private && !chat.bot && chat.id != 777000
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Control {
    Scheduled,
    Timer(i32),
    Gift,
    Ai,
}
pub(super) fn controls(
    app: &mut App,
    chat: &Chat,
    text: &str,
    blocked: bool,
    width: f32,
    ui: &egui::Ui,
) -> Vec<Control> {
    if blocked || app.account.id <= 0 || width < 110. {
        return vec![];
    }
    let s = &app.ayu;
    let timer = s.show_auto_delete_button_in_message_field;
    let gift = s.show_gift_button_in_message_field && ordinary_user(chat);
    let mut out = vec![];
    if text.is_empty() && (timer || gift) && chat.kind != ChatKind::Saved {
        if let Some(&(ttl, allowed)) = app.extras.info.get(&chat.id) {
            if timer && ttl > 0 {
                out.push(Control::Timer(ttl))
            }
            if gift && allowed {
                out.push(Control::Gift)
            }
        } else {
            app.extras.info.insert(chat.id, (0, false));
            request(app, Request::ComposeInfo(chat.id));
        }
    }
    let ai=s.show_ai_editor_button_in_message_field;
    if super::chats::scheduled::toggle_visible(app,chat.id){
        let before_gift=out.iter().position(|c|*c==Control::Gift).unwrap_or(out.len());
        out.insert(before_gift,Control::Scheduled);
    }
    if ai
        && !text.trim().is_empty()
        && text.encode_utf16().count() <= if app.account.premium { 8192 } else { 4096 }
        && ui
            .painter()
            .layout(
                text.to_owned(),
                egui::FontId::proportional(13.),
                color("windowFg"),
                width - 10.,
            )
            .rows
            .len()
            >= 3
    {
        if let Some(tones) = &app.extras.tones {
            if !tones.is_empty() {
                out.push(Control::Ai)
            }
        } else {
            app.extras.tones = Some(vec![]);
            request(app, Request::Tones);
        }
    }
    out.truncate(((width - 60.) / 44.) as usize);
    out
}
pub(super) fn bound_style(app:&App,slug:&str)->Option<AiComposeTone>{
    app.extras.tones.iter().flatten().find(|tone|matches!(tone,AiComposeTone::Tone(t) if t.slug==slug)).cloned()
}
pub(super) fn paint_control(
    ui: &mut egui::Ui,
    app: &mut App,
    chat: &Chat,
    text: &str,
    control: Control,
    rect: Rect,
) {
    let key = ui
        .scope_id()
        .with(("compose-extra", chat.id, std::mem::discriminant(&control)));
    let b = ui
        .interact(rect, key, egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let tint = color(if b.hovered() {
        "historyComposeIconFgOver"
    } else {
        "historyComposeIconFg"
    });
    let area = Rect::from_center_size(rect.center(), Vec2::splat(24.));
    match control {
        Control::Ai => {
            super::ayu_settings::ai_icon(
                ui,
                rect.center(),
                (20. * ui.ctx().pixels_per_point()).ceil() as u32,
                tint,
            );
            let mut rewrite=None;
            let mut bind=None;
            egui::Popup::menu(&b.on_hover_text("ИИ-редактор")).show(|ui| {
                for tone in app.extras.tones.iter().flatten() {
                    let item=super::chats::menu_row(ui,None,&tone.title(),color("windowFg"));
                    if item.clicked(){
                        rewrite=Some(tone.clone());
                        ui.close();
                    }else if item.secondary_clicked() && let AiComposeTone::Tone(t)=tone && !t.slug.is_empty(){
                        bind=Some((t.slug.clone(),ui.input(|i|i.pointer.interact_pos()).unwrap_or(item.rect.center())));
                    }
                }
            });
            if let Some(tone)=rewrite{
                request(app,Request::Rewrite(chat.id,app.composer_topic(chat.id),text.into(),tone));
            }
            super::chats::field::style::context(ui,app,key,bind);
        }
        Control::Scheduled=>{
            let clock=assets::load_adaptive_mask(ui.ctx(),"scheduled-toggle",resource!("chat/input_scheduled"));
            let dot=assets::load_adaptive_mask(ui.ctx(),"scheduled-dot",resource!("chat/input_scheduled_dot"));
            super::paint_icon(ui.painter(),&clock,area,tint);
            super::paint_icon(ui.painter(),&dot,area,color("attentionButtonFg"));
            if b.on_hover_text(if chat.kind==ChatKind::Saved{"Напоминания"}else{"Отложенные сообщения"}).clicked(){
                app.scheduled.requested=Some(chat.id);
            }
        }
        Control::Gift => {
            let icon =
                assets::load_adaptive_mask(ui.ctx(), "input-gift", resource!("chat/input_gift"));
            super::paint_icon(ui.painter(), &icon, area, tint);
            if b.on_hover_text("Отправить подарок").clicked() {
                super::settings_store::gift_to(app, chat);
            }
        }
        Control::Timer(ttl) => {
            let icon = assets::load_adaptive_mask(
                ui.ctx(),
                "input-timer",
                resource!("chat/input_autodelete"),
            );
            super::paint_icon(ui.painter(), &icon, area, tint);
            // historyMessagesTTL and Ui::IconButtonWithText.
            ui.painter().text(
                rect.min + egui::vec2(21., 20.), egui::Align2::LEFT_TOP,
                super::peer_info::tiny_period(ttl), super::theme::semibold(10.), tint,
            );
            if b.clicked() {
                super::peer_info::open_ttl(app, chat, ttl);
            }
        }
    }
}
pub(super) fn greeting(ui: &mut egui::Ui, app: &App, chat: &Chat) -> Option<Item> {
    if app.ayu.disable_greeting_sticker || !ordinary_user(chat) {
        return None;
    }
    let item = app.extras.greeting.as_ref()?;
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() / 2. - 110.).max(0.));
        ui.strong("Здесь пока нет сообщений");
        ui.label("Отправьте сообщение или нажмите на стикер ниже.");
        let (rect, button) = ui.allocate_exact_size(Vec2::splat(160.), egui::Sense::click());
        let ready = app.emoji_panel.media.paint_loaded_preview(
            ui,
            item,
            rect,
            super::power::effective(ui.ctx()).chat_stickers,
            true,
            Color32::WHITE,
        );
        (ready
            && button
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked())
        .then(|| item.clone())
    })
    .inner
}
pub(super) fn has_unseen_sponsored(ui:&egui::Ui,app:&App,chat:i64)->bool{
    if app.ayu.disable_ads {return false;}
    app.extras.sponsored.get(&chat).and_then(Option::as_ref).is_some_and(|ad|{
        let id = egui::Id::unique(("sponsored", app.account.id, chat, &ad.random_id));
        ui.data(|d|d.get_temp::<bool>(id)).is_none()
    })
}
pub(super) fn sponsored(ui: &mut egui::Ui, app: &App, chat: &Chat) {
    let Some(Some(ad)) = app.extras.sponsored.get(&chat.id) else {
        return;
    };
    let id = egui::Id::unique(("sponsored", app.account.id, chat.id, &ad.random_id));
    let card = egui::Frame::new()
        .fill(color("msgInBg"))
        .corner_radius(14.)
        .inner_margin(11.)
        .show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(408.));
            ui.horizontal_wrapped(|ui| {
                ui.strong(&ad.title);
                ui.label(
                    egui::RichText::new(if ad.recommended {
                        "Рекомендация"
                    } else {
                        "Реклама"
                    })
                    .color(color("windowActiveTextFg")),
                );
            });
            ui.label(&ad.message);
            if reqwest::Url::parse(&ad.url)
                .is_ok_and(|u| matches!(u.scheme(), "https" | "http") && u.host_str().is_some())
                && ui.link(&ad.button_text).clicked()
            {
                request(app, Request::Click(ad.random_id.clone()));
                ui.ctx().open_url(egui::OpenUrl::new_tab(ad.url.clone()));
            }
        });
    if ui.clip_rect().contains(card.response.rect.center())
        && !ui.is_sizing_pass()
        && ui.input(|i| i.focused)
        && ui.data(|d| d.get_temp::<bool>(id)).is_none()
    {
        ui.data_mut(|d| d.insert_temp(id, true));
        request(app, Request::Seen(ad.random_id.clone()));
    }
}
pub(super) fn load_similar(app: &mut App, id: i64) {
    if app.ayu.hide_similar_channels || app.extras.similar.contains_key(&id) {
        return;
    }
    app.extras.similar.insert(id, Recommendations::default());
    request(app, Request::Similar(id));
}


impl State {
    pub(crate) fn delay(&self, now: i64, forward: bool, disabled: bool) -> std::time::Duration {
        let (timeout, cloud, default) = self.delays.unwrap_or((300000, 30000, 1500));
        let minimum = if forward { 500 } else { 100 };
        let ms = if disabled {
            minimum
        } else if self.other_online > self.last_active
            && self.other_online + i64::from(timeout) > now
        {
            cloud
        } else if self.other_online >= now {
            default
        } else {
            minimum
        };
        std::time::Duration::from_millis(ms.max(0) as u64)
    }
}
pub(super) fn joined_channels(ui: &mut egui::Ui, app: &App, chat: i64) {
    if app.ayu.hide_similar_channels || !app.extras.joined.contains(&chat) {
        return;
    }
    let Some(peers) = app
        .extras
        .similar
        .get(&chat)
        .map(|list| &list.peers)
        .filter(|list| !list.is_empty())
    else {
        return;
    };
    let key = egui::Id::unique(("joined-similar", app.account.id, chat));
    let mut expanded = ui
        .data(|d| d.get_temp::<bool>(key))
        .unwrap_or(!app.ayu.collapse_similar_channels);
    if ui.selectable_label(expanded, "Похожие каналы").clicked() {
        expanded = !expanded;
        ui.data_mut(|d| d.insert_temp(key, expanded));
    }
    if expanded {
        egui::ScrollArea::horizontal().show(ui, |ui| {
            ui.horizontal(|ui| {
                for item in peers {
                    let (rect, b) =
                        ui.allocate_exact_size(Vec2::new(94., 90.), egui::Sense::click());
                    super::chats::paint_search_avatar(
                        ui,
                        app,
                        item,
                        rect.center_top() + Vec2::new(0., 34.),
                        56.,
                    );
                    ui.painter_at(rect).text(
                        rect.center_bottom() - Vec2::new(0., 6.),
                        egui::Align2::CENTER_BOTTOM,
                        &item.title,
                        egui::FontId::proportional(12.),
                        color("windowFg"),
                    );
                    if b.clicked() {
                        ui.data_mut(|d| d.insert_temp(key.with("selected"), item.clone()));
                    }
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::chats::tests::{private_chat, text_message};
    use egui::{Modifiers, Shape};
    fn setup() -> (egui::Context, App) {
        let ctx = egui::Context::default();
        let mut app = App::isolated(&ctx);
        app.account.id = 42;
        app.extras.hidden = Some(Default::default());
        (ctx, app)
    }
    #[test]
    fn onboarding_suggestions_ads_and_bot_queries_follow_settings() {
        let (ctx, mut app) = setup();
        let mut channel = private_chat(-31);
        channel.broadcast = true;
        app.chats = vec![channel, private_chat(15)];
        app.selected_chat = Some(-31);
        app.show_settings = false;
        app.show_menu = true;
        let frame = |app: &mut App| {
            let mut out = ctx.run_ui(Default::default(), |ui| {
                tick(ui, app);
                joined_channels(ui, app, -31);
            });
            out.textures_delta.clear();
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Text(t) => Some(t.galley.job.text.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        receive(&mut app, Ok(Reply::Joined(-31)));
        app.ayu.disable_ads = true;
        app.ayu.show_bots_in_drawer = false;
        app.ayu.hide_similar_channels = true;
        frame(&mut app);
        assert!(app.extras.sponsored.is_empty());
        assert!(app.extras.bots.is_none() && app.extras.similar.is_empty());
        app.ayu.disable_ads = false;
        app.ayu.show_bots_in_drawer = true;
        app.ayu.hide_similar_channels = false;
        frame(&mut app);
        assert!(app.extras.sponsored.contains_key(&-31));
        assert!(app.extras.bots.is_some() && app.extras.similar.contains_key(&-31));
        receive(&mut app, Ok(Reply::Similar(-31, Recommendations { peers: vec![private_chat(-32)], more: 0 })));
        app.ayu.collapse_similar_channels = true;
        let labels = frame(&mut app);
        assert!(labels.iter().any(|t| t == "Похожие каналы"));
        assert!(!labels.iter().any(|t| t == "Test"));
        app.ayu.collapse_similar_channels = false;
        assert!(frame(&mut app).iter().any(|t| t == "Test"));
        app.ayu.hide_similar_channels = true;
        assert!(!frame(&mut app).iter().any(|t| t == "Похожие каналы"));
        app.selected_chat = Some(15);
        app.histories.entry(15).or_default().initialized = true;
        app.ayu.disable_greeting_sticker = true;
        frame(&mut app);
        assert!(!app.extras.greeting_requested);
        app.ayu.disable_greeting_sticker = false;
        frame(&mut app);
        assert!(app.extras.greeting_requested);
    }
    #[test]
    fn details_show_positive_counts_before_id_and_skip_hidden_edit_dates() {
        let (ctx, _app) = setup();
        let mut msg = text_message(123);
        msg.views = Some(22);
        msg.forwards = Some(0);
        msg.edit_date = Some(msg.timestamp + 7);
        msg.edit_hide = true;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            ui.set_width(286.);
            details(ui, &msg, true);
        });
        out.textures_delta.clear();
        let rows = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Text(t) => Some(t.galley.job.text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            &rows[..5],
            &["Кол-во просмотров", "22", "ID", "123", "Дата"]
        );
        assert_eq!(rows.len(), 6);
    }
    #[test]
    fn notifications_respect_other_session_and_forward_minimum() {
        let mut state = State::default();
        assert_eq!(state.delay(1000000, false, false).as_millis(), 100);
        state.last_active = 900000;
        state.other_online = 990000;
        state.delays = Some((300000, 17700, 1800));
        assert_eq!(state.delay(1000000, false, false).as_millis(), 17700);
        assert_eq!(state.delay(1000000, false, true).as_millis(), 100);
        assert_eq!(state.delay(1000000, true, true).as_millis(), 500);
        state.other_online = 1001000;
        state.last_active = 1001001;
        assert_eq!(state.delay(1000000, false, false).as_millis(), 1800);
    }
    #[test]
    fn actual_extra_menu_obeys_visibility_peer_and_selection() {
        let (ctx, mut app) = setup();
        let mut chat = private_chat(-15);
        chat.kind = ChatKind::Group;
        let mut message = text_message(7);
        message.sender_id = Some(50);
        message.text = "🎶 текст".into();
        app.ayu.filters_enabled = true;
        app.ayu.show_hide_message_in_context_menu = Visibility::Visible;
        app.ayu.show_message_details_in_context_menu = Visibility::VisibleWithModifier;
        app.ayu.show_repeat_message_in_context_menu = Visibility::Visible;
        app.ayu.show_user_messages_in_context_menu = Visibility::Visible;
        app.ayu.show_add_filter_in_context_menu = Visibility::Visible;
        let render = |app: &App, chat: &Chat, mods| {
            let mut out = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(286.);
                menu(ui, app, chat, &message, mods);
            });
            out.textures_delta.clear();
            out.shapes
                .iter()
                .filter_map(|s| {
                    if let Shape::Text(t) = &s.shape {
                        Some(t.galley.job.text.clone())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        };
        let normal = render(&app, &chat, Modifiers::NONE);
        assert_eq!(
            normal,
            ["Скрыть", "Сообщения пользователя", "Повторить сообщение"]
        );
        crate::ui::fragment::store(&ctx,crate::ui::fragment::Selected {
            key: (42, -15, 7),offset:2,over:true,
            body:crate::text::entities::TextWithEntities::plain("текст")
        });
        for m in [Modifiers::CTRL, Modifiers::SHIFT] {
            let rows = render(&app, &chat, m);
            assert!(rows.iter().any(|s| s == "Детали"));
            assert!(rows.iter().any(|s| s == "Добавить фильтр"));
        }
        app.ayu.filters_enabled = false;
        app.ayu.show_message_details_in_context_menu = Visibility::Hidden;
        chat.broadcast = true;
        chat.kind = ChatKind::Channel;
        assert_eq!(render(&app, &chat, Modifiers::CTRL), ["Скрыть"]);
        chat.kind = ChatKind::Saved;
        assert!(render(&app, &chat, Modifiers::CTRL).is_empty());
    }
    #[test]
    fn timers_gifts_and_editor_follow_server_data() {
        let (ctx, mut app) = setup();
        let chat = private_chat(54);
        let get = |app: &mut App, text: &str, blocked: bool| {
            let mut rows = vec![];
            ctx.run_ui(Default::default(), |ui| {
                rows = controls(app, &chat, text, blocked, 500., ui)
            })
            .textures_delta
            .clear();
            rows
        };
        app.ayu.show_auto_delete_button_in_message_field = true;
        app.ayu.show_gift_button_in_message_field = true;
        app.ayu.show_ai_editor_button_in_message_field = true;
        assert!(get(&mut app, "", false).is_empty());
        receive(&mut app, Ok(Reply::ComposeInfo(54, 86400, true)));
        assert_eq!(
            get(&mut app, "", false),
            [Control::Timer(86400), Control::Gift]
        );
        assert!(get(&mut app, "", true).is_empty());
        app.extras.update_timer(54, 0);
        assert_eq!(get(&mut app, "", false), [Control::Gift]);
        app.ayu.show_gift_button_in_message_field = false;
        app.extras.update_timer(54, 30);
        app.ayu.show_auto_delete_button_in_message_field = false;
        assert!(get(&mut app, "", false).is_empty());
        let text = "a\nb\nc";
        assert!(get(&mut app, text, false).is_empty());
        let tone = grammers_tl_types::types::AiComposeToneDefault {
            tone: "test".into(),
            title: "Test".into(),
            emoji_id: 1,
        };
        receive(&mut app, Ok(Reply::Tones(vec![tone.into()])));
        assert_eq!(get(&mut app, text, false), [Control::Ai]);
        assert!(get(&mut app, "a", false).is_empty());
        app.ayu.show_ai_editor_button_in_message_field = false;
        assert!(get(&mut app, text, false).is_empty());
    }
    #[test]
    fn hidden_link_prompts_or_emits_open_url_command_only() {
        let (ctx, mut app) = setup();
        let url = "https://example.org/".to_string();
        for disabled in [false, true] {
            app.ayu.disable_open_link_warning = disabled;
            app.extras.confirm_url = None;
            let mut out = ctx.run_ui(Default::default(), |_| {
                super::super::rich_text::TextLink::HiddenUrl(url.clone()).open(&mut app);
            });
            out.textures_delta.clear();
            assert_eq!(app.extras.confirm_url.is_some(), !disabled);
            assert_eq!(
                out.platform_output
                    .commands
                    .iter()
                    .any(|c| matches!(c,egui::OutputCommand::OpenUrl(u) if u.url==url)),
                disabled
            );
        }
    }
}

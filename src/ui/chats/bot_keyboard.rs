//! Bot controls from history_widget, history_view_element, chat_helpers/bot_keyboard and api_bot.
#[cfg(test)]
#[path = "bot_keyboard/tests.rs"]
mod tests;
use super::{MainAction, compose_field_id, ellipsize, paint_search_avatar};
use crate::{
    app::RAyugramApp as App,
    model::{Chat, ChatKind, Message},
    telegram::{
        bots::{Launch, Menu, Reply, Request, Source},
        directory::{Destination, PeerTarget},
        extras::Request as Extra,
    },
    ui::{
        assets::load_adaptive_mask,
        bubble::AyuBubbleSettings,
        channel_tools::resource,
        extras, history_menu, paint_icon, rich_text,
        theme::{color, semibold},
    },
};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Vec2};
use grammers_tl_types::{
    enums::{self as e, InlineButtonType as I, ReplyMarkup as R},
    types as t,
};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

#[derive(Default)]
pub(in crate::ui) struct State {
    menus: HashMap<i64, (Instant, Menu)>,
    loading: HashSet<i64>,
    pending: HashMap<(i64, i32), (usize, usize)>,
    contact: Option<(i64, i32)>,
    sharing: HashSet<i64>,
    launch: Option<Launch>,
    launching: Option<(i64, Source)>,
    alert: Option<String>,
    toast: Option<(String, Instant)>,
    current: Option<i64>,
    pub(in crate::ui) popup: bool,
    filter: String,
    cursor: usize,
    dismissed: Option<String>,
    keyboards: HashMap<i64, (i32, bool)>,
}
fn send(app: &App, r: Request) {
    extras::request(app, Extra::Keyboard(r));
}

pub(in crate::ui) fn tick(app: &mut App) {
    let state = &mut app.extras.keyboard;
    if state.current != app.selected_chat {
        state.current = app.selected_chat;
        state.popup = false;
        state.dismissed = None;
        state.filter.clear();
        state.cursor = 0;
        state.launch = None;
        state.contact = None;
    }
    let mut due = Vec::new();
    for instance in &mut app.extras.apps {
        if let Some((s, at)) = &mut instance.session {
            if *at <= Instant::now() {
                *at = Instant::now() + Duration::from_secs(50);
                due.push(Request::Prolong(s.clone()));
            }
            app.context.request_repaint_after(at.saturating_duration_since(Instant::now()));
        }
    }
    for r in due { send(app, r); }
}
pub(in crate::ui) fn open_link(app: &mut App, url: String, verified: bool) {
    use crate::text::{
        entities::{Entity, EntityKind},
        offsets::{Utf16Map, Utf16Range},
    };
    let map = Utf16Map::new("");
    if let Some(mut link) = rich_text::link(
        &map,
        &Entity {
            range: Utf16Range::new(0, 0),
            kind: EntityKind::TextUrl { url },
            local: false,
        },
    ) {
        if verified && let rich_text::TextLink::HiddenUrl(s) = link {
            link = rich_text::TextLink::External(s);
        }
        link.open(app);
    }
}
fn toast(app: &mut App, text: String) {
    app.extras.keyboard.toast = Some((text, Instant::now() + Duration::from_secs(3)));
}

pub(in crate::ui) fn receive(app: &mut App, r: Reply) {
    let state = &mut app.extras.keyboard;
    match r {
        Reply::Menu(id, menu) => {
            state.loading.remove(&id);
            let now = Instant::now();
            if let Some(menu) = menu {
                state
                    .menus
                    .insert(id, (now + Duration::from_secs(300), menu));
            } else {
                state.menus.entry(id).or_insert((now, Menu::default())).0 =
                    now + Duration::from_secs(30);
            }
        }
        Reply::Changed(id, b) => {
            if let Some((expires, m)) = state.menus.get_mut(&id) {
                m.web = if let e::BotMenuButton::Button(btn) = b {
                    Some(btn)
                } else {
                    None
                };
                *expires = Instant::now();
            }
        }
        Reply::Answer(chat, id, result) => {
            state.pending.remove(&(chat, id));
            if app.selected_chat != Some(chat) {
                return;
            }
            match result {
                Ok(a) => {
                    if let Some(text) = a.message.filter(|v| !v.is_empty()) {
                        if a.alert {
                            state.alert = Some(text)
                        } else {
                            toast(app, text)
                        }
                    } else if let Some(url) = a.url {
                        open_link(app, url, false);
                    }
                }
                Err(e) => state.alert = Some(e),
            }
        }
        Reply::Contact(chat, result) => {
            state.sharing.remove(&chat);
            match result {
                Ok(Some(m)) => app.insert_message(chat, *m),
                Err(e) if app.selected_chat == Some(chat) => state.alert = Some(e),
                _ => {}
            }
        }
        Reply::Opened(chat, result) => {
            let Some((requested, source)) = state.launching.take() else { return };
            if requested != chat || (source != Source::Main && app.selected_chat != Some(chat) && app.discussion(chat).is_none()) {
                return;
            }
            match result {
                Ok((web, session)) => {
                    if source==Source::Attachment&&session.as_ref().is_some_and(|s|
                        s.context.topic!=app.composer_topic(chat)){return}
                    extras::open_app(app, web, Some(source), session)
                }
                Err(e) => app.extras.keyboard.alert = Some(e),
            }
        }
        Reply::Closed(id) => {
            app.extras.apps.retain(|instance| !instance.session.as_ref().is_some_and(|(s, _)| s.query == id));
        }
        Reply::Alive => {}
    }
}

fn contact_target(app: &App, id: i64, msg: i32) -> Option<&Chat> {
    if app.selected_chat != Some(id)
        || id <= 0
        || msg <= 0
        || app.extras.keyboard.sharing.contains(&id)
    {
        return None;
    }
    let chat = app
        .chats
        .iter()
        .find(|c| c.id == id && c.bot && c.kind == ChatKind::Private && app.can_publish(c))?;
    let (key, k) = latest(app, chat)?;
    let R::ReplyKeyboardMarkup(m) = &k.markup else {
        return None;
    };
    (key == msg
        && k.bot == id
        && m.rows.iter().any(|e::KeyboardButtonRow::Row(row)| {
            row.buttons
                .iter()
                .any(|e::KeyboardButton::Button(b)| matches!(b.r#type, e::ButtonType::RequestPhone))
        }))
    .then_some(chat)
}

pub(in crate::ui) fn dialogs(ui: &egui::Ui, app: &mut App) {
    if let Some((chat, reply_to)) = app.extras.keyboard.contact.take()
        && let Some(target) = contact_target(app, chat, reply_to)
    {
        let q = format!(
            "Поделиться Вашим номером телефона с ботом «{}»?",
            target.title
        );
        match extras::confirm(ui, "keyboard-contact", &q, "Поделиться") {
            None => app.extras.keyboard.contact = Some((chat, reply_to)),
            Some(true) => {
                let ghost = app.ayu.ghost_profile(app.account.id as u64).reduce();
                app.extras.keyboard.sharing.insert(chat);
                send(
                    app,
                    Request::ShareContact {
                        chat,
                        reply_to,
                        silent: app.silent_posts(chat) || ghost.send_without_sound,
                        schedule: ghost
                            .use_scheduled_messages
                            .then(|| std::time::SystemTime::now() + Duration::from_secs(12)),
                    },
                );
            }
            Some(false) => {}
        }
    }
    if let Some(mut l) = app.extras.keyboard.launch.take() {
        let q = format!(
            "Запустить мини-приложение «{}»?\nОно получит доступ к Вашей общедоступной информации.",
            l.title
        );
        let confirmation=if l.context.activate {
            let r=egui::Modal::new(egui::Id::unique("enable-attach-bot")).frame(super::popup_frame()).show(ui.ctx(),|ui|{
                ui.set_width(364.);
                history_menu::confirmation_text(ui,&format!("Добавить «{}» в меню вложений?",l.title));
                if l.context.request_writing{
                    crate::ui::controls::checkbox(ui,ui.scope_id().with("bot-allow"),&mut l.context.allow_writing,"Разрешить боту отправлять сообщения",true);
                }
                history_menu::footer(ui,"Добавить",false,true,false,true)
            });
            if r.inner.0{Some(true)}else if r.inner.1||r.should_close(){Some(false)}else{None}
        }else{extras::confirm(ui,"keyboard-web",&q,"Запустить")};
        match confirmation {
            None => app.extras.keyboard.launch = Some(l),
            Some(true) if (app.selected_chat == Some(l.chat)||app.discussion(l.chat).is_some())
                && (l.source!=Source::Attachment || app.composer_topic(l.chat)==l.context.topic) => {
                app.extras.keyboard.launching = Some((l.chat, l.source));
                send(app, Request::Open(l))
            }
            _ => {}
        }
    }
    if let Some(s) = &app.extras.keyboard.alert {
        let modal = egui::Modal::new(egui::Id::unique("bot-alert"))
            .frame(super::popup_frame())
            .show(ui.ctx(), |ui| {
                ui.set_width(364.);
                history_menu::confirmation_text(ui, s);
                history_menu::footer(ui, "ОК", false, false, false, true).0
            });
        if modal.inner || modal.should_close() {
            app.extras.keyboard.alert = None;
        }
    }
    if let Some((s, until)) = &app.extras.keyboard.toast {
        if let Some(left) = until.checked_duration_since(Instant::now()) {
            let p = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::unique("bot-toast"),
            ));
            let g = p.layout(
                s.clone(),
                FontId::proportional(13.),
                Color32::WHITE,
                (ui.ctx().content_rect().width() - 64.).clamp(80., 380.),
            );
            let rect = Rect::from_center_size(ui.ctx().content_rect().center(), g.size());
            p.rect_filled(
                rect.expand2(Vec2::new(16., 12.)),
                8.,
                Color32::from_black_alpha(195),
            );
            p.galley(rect.min, g, Color32::WHITE);
            ui.ctx().request_repaint_after(left);
        } else {
            app.extras.keyboard.toast = None;
        }
    }
}
pub(super) enum Action {
    Buy(i64, i32),
    Callback(i64, i32, usize, usize, Option<Vec<u8>>),
    Web(Launch),
    Url(String, bool),
    Profile(i64),
    Copy(String),
    Command(i64, String, Option<i32>),
    Poll(Chat, Option<bool>),
    Location,
    Contact(i64, i32),
}
pub(super) fn apply(app: &mut App, a: Action) {
    match a {
        Action::Buy(chat, id) => {
            if let Some(m) = app.message(chat, id).or_else(||app.channel_tools.pins.cached(chat,id))
                && enabled(&I::Buy, m)
                && let Some(invoice) = m.invoice.clone()
                && ((m.is_service && invoice.receipt == Some(id)) || inline(m).is_some_and(|k|
                    k.rows.iter().any(|e::KeyboardInlineButtonRow::Row(row)| row.buttons.iter()
                        .any(|e::KeyboardInlineButton::Button(b)| matches!(b.r#type, I::Buy)))))
            {
                let source = crate::telegram::store_settings::bot_payments::Source::Message { chat, id, invoice };
                crate::ui::settings_store::open_invoice(app, source);
            }
        }
        Action::Callback(chat, id, row, col, data) => {
            if let std::collections::hash_map::Entry::Vacant(v) =
                app.extras.keyboard.pending.entry((chat, id))
            {
                v.insert((row, col));
                send(app, Request::Callback { chat, id, data });
            }
        }
        Action::Web(l) => {
            if app.extras.keyboard.launching.is_none() && !extras::activate_app(app, l.bot, Some(l.source)) {
                app.extras.keyboard.launch = Some(l);
            }
        }
        Action::Url(url, verified) => open_link(app, url, verified),
        Action::Profile(id) => app.open_peer_link(PeerTarget::Id(id), Destination::Profile),
        Action::Copy(text) => {
            app.context.copy_text(text);
            toast(app, "Текст скопирован".into());
        }
        Action::Command(chat, text, reply) => app.send_bot_command(chat, text, reply),
        Action::Poll(chat, quiz) => crate::ui::channel_settings::open_bot_poll(app, &chat, quiz),
        Action::Contact(id, msg) => {
            if contact_target(app, id, msg).is_some() {
                app.extras.keyboard.contact = Some((id, msg));
            }
        }
        Action::Location => {
            app.extras.keyboard.alert =
                Some("Отправка геопозиции недоступна в Telegram Desktop.".into())
        }
    }
}
pub(in crate::ui) fn open_main(app: &mut App, id: i64, title: String) {
    if app.extras.keyboard.launching.is_some() || extras::activate_app(app, id, Some(Source::Main)) {
        return;
    }
    app.extras.keyboard.launching = Some((id, Source::Main));
    send(app, Request::Open(Launch {
        chat: id, bot: id, title, url: String::new(), source: Source::Main,
        context:Default::default(),
        android: app.ayu.spoof_webview_as_android, theme: extras::web_theme(),
    }));
}

pub(super) fn launch_attached(app:&App,chat:i64,attachment:&crate::telegram::extras::attach::Attachment)->Action{
    let bot=&attachment.bot;
    let reply=app.compose_message.as_ref()
        .filter(|(id,_,mode)|*id==chat&&*mode==crate::app::ComposeMode::Reply)
        .map(|(_,m,_)|m.id);
    Action::Web(Launch{
        chat,bot:bot.id,title:bot.title.clone(),source:Source::Attachment,
        url:String::new(),android:app.ayu.spoof_webview_as_android,theme:extras::web_theme(),
        context:crate::telegram::bots::WebContext{
            registered:Some(bot.input.clone()),topic:app.composer_topic(chat),reply,
            silent:app.silent_posts(chat)||app.ayu.ghost_profile(app.account.id as u64).reduce().send_without_sound,
            activate:attachment.inactive,request_writing:attachment.write,allow_writing:false,
        }
    })
}

fn launch(app: &App, chat: &Chat, bot: i64, url: &str, source: Source) -> Action {
    let bot = if bot > 0 { bot } else { chat.id };
    let title = app
        .chats
        .iter()
        .find(|c| c.id == bot)
        .unwrap_or(chat)
        .title
        .clone();
    Action::Web(Launch {
        context:Default::default(),
        chat: chat.id,
        bot,
        title,
        url: url.into(),
        source,
        android: app.ayu.spoof_webview_as_android,
        theme: extras::web_theme(),
    })
}

fn pinned_button(m: &Message) -> Option<&t::KeyboardInlineButton> {
    let [e::KeyboardInlineButtonRow::Row(row)] = inline(m)?.rows.as_slice() else { return None; };
    let [e::KeyboardInlineButton::Button(button)] = row.buttons.as_slice() else { return None; };
    (!button.text.trim().is_empty() && enabled(&button.r#type, m)).then_some(button)
}

pub(in crate::ui) fn pinned_label(m: &Message) -> Option<&str> {
    pinned_button(m).map(|button| button.text.as_str())
}

pub(in crate::ui) fn activate_pin(app: &mut App, chat: &Chat, id: i32) {
    let Some(message) = app.channel_tools.pins.cached(chat.id, id) else { return };
    if let Some(button) = pinned_button(message)
        && !app.extras.keyboard.pending.contains_key(&(chat.id, id))
        && let Some(action) = pressed(app, chat, message, &button.r#type, 0, 0)
    {
        apply(app, action);
    }
}

pub(super) fn inline(m: &Message) -> Option<&t::ReplyInlineMarkup> {
    if m.local_deleted {
        return None;
    }
    inline_markup(m.keyboard.as_deref()?)
}
pub(in crate::ui) fn inline_markup(
    keyboard: &crate::telegram::bots::Keyboard,
) -> Option<&t::ReplyInlineMarkup> {
    match &keyboard.markup {
        R::ReplyInlineMarkup(k) if !k.rows.is_empty() => Some(k),
        _ => None,
    }
}
// msgBotKbButton in chat.style. The first margin separates the keyboard from the bubble.
const GAP: f32 = 2.;
const BUTTON: f32 = 36.;
pub(in crate::ui) fn height(k: &t::ReplyInlineMarkup) -> f32 {
    (BUTTON + GAP) * k.rows.len() as f32
}
pub(in crate::ui) fn natural_width(ui: &egui::Ui, k: &t::ReplyInlineMarkup) -> f32 {
    let mut max = 0f32;
    for e::KeyboardInlineButtonRow::Row(row) in &k.rows {
        let mut w = 0f32;
        for e::KeyboardInlineButton::Button(b) in &row.buttons {
            w = w.max(
                ui.painter()
                    .layout_no_wrap(b.text.clone(), semibold(13.), Color32::WHITE)
                    .size()
                    .x
                    + 20.,
            );
        }
        max = max.max((w + GAP) * row.buttons.len() as f32 - GAP);
    }
    max
}
fn cell(row: Rect, count: usize, i: usize, gap: f32) -> Rect {
    let step = (row.width() + gap) / count as f32;
    let x = row.left() + (i as f32 * step).round();
    let right = if i + 1 == count {
        row.right()
    } else {
        row.left() + ((i + 1) as f32 * step).round() - gap
    };
    Rect::from_min_max(
        Pos2::new(x, row.top()),
        Pos2::new(right.max(x), row.bottom()),
    )
}
pub(super) fn button_url(m: &Message, bounds: Rect, pos: Pos2) -> Option<String> {
    let markup = inline(m)?;
    let top = bounds.bottom() - height(markup);
    for (r, e::KeyboardInlineButtonRow::Row(line)) in markup.rows.iter().enumerate() {
        let row = Rect::from_min_size(
            Pos2::new(bounds.left(), top + GAP + r as f32 * (BUTTON + GAP)),
            Vec2::new(bounds.width(), BUTTON),
        );
        if !row.contains(pos) {
            continue;
        }
        for (c, e::KeyboardInlineButton::Button(b)) in line.buttons.iter().enumerate() {
            if cell(row, line.buttons.len(), c, GAP).contains(pos) {
                return match &b.r#type {
                    I::Url(u) => Some(u.url.clone()),
                    I::WebView(u) => Some(u.url.clone()),
                    I::UrlAuth(u) => Some(u.url.clone()),
                    _ => None,
                };
            }
        }
    }
    None
}
fn background(style: Option<&e::KeyboardButtonStyle>, inline: bool) -> Color32 {
    let s = style.map(|e::KeyboardButtonStyle::Style(s)| s);
    color(match s {
        Some(s) if s.bg_danger => {
            if inline {
                "botKbInlineDangerBg"
            } else {
                "botKbDangerBg"
            }
        }
        Some(s) if s.bg_primary => {
            if inline {
                "botKbInlinePrimaryBg"
            } else {
                "botKbPrimaryBg"
            }
        }
        Some(s) if s.bg_success => {
            if inline {
                "botKbInlineSuccessBg"
            } else {
                "botKbSuccessBg"
            }
        }
        _ => {
            if inline {
                "msgServiceBg"
            } else {
                "botKbBg"
            }
        }
    })
}
fn icon(ctx: &egui::Context, b: &I) -> Option<egui::TextureHandle> {
    macro_rules! get {
        ($file:literal) => {
            load_adaptive_mask(ctx, $file, resource!($file))
        };
    }
    Some(match b {
        I::WebView(_) => get!("inline_button_web"),
        I::Url(_) | I::UrlAuth(_) => get!("inline_button_url"),
        I::Copy(_) => get!("inline_button_copy"),
        I::SwitchInline(_) => get!("inline_button_switch"),
        I::Buy => get!("inline_button_card"),
        _ => return None,
    })
}
fn button_text(
    ui: &egui::Ui,
    app: &App,
    rect: Rect,
    text: &str,
    style: Option<&e::KeyboardButtonStyle>,
    inline: bool,
    enabled: bool,
    actions: &mut Vec<MainAction>,
) {
    let fg = color(if inline { "msgServiceFg" } else { "botKbColor" }).gamma_multiply(if enabled {
        1.
    } else {
        0.55
    });
    let custom = style.and_then(|e::KeyboardButtonStyle::Style(s)| s.icon);
    let extra = if custom.is_some() { 22. } else { 0. };
    let font = semibold(if inline { 13. } else { 15. });
    let txt = ellipsize(ui, text, font.clone(), (rect.width() - 12. - extra).max(1.));
    let p = ui.painter_at(rect);
    let g = p.layout_no_wrap(txt, font, fg);
    let at = rect.center() - Vec2::new((g.size().x + extra) * 0.5, g.size().y * 0.5);
    if let Some(id) = custom {
        actions.push(MainAction::VisibleInlineEmoji(id));
        let icon = Rect::from_center_size(Pos2::new(at.x + 9., rect.center().y), Vec2::splat(18.));
        app.emoji_panel.media.paint_inline_preview(
            ui,
            id,
            icon,
            crate::ui::power::effective(ui.ctx()).emoji_chat,
            fg,
        );
    }
    p.galley(at + Vec2::new(extra, 0.), g, fg);
}
fn enabled(b: &I, m: &Message) -> bool {
    if matches!(b, I::Buy) {
        return m.id > 0 && !m.local_deleted && m.invoice.is_some();
    }
    matches!(b,I::Callback(x) if !x.requires_password)
        || matches!(
            b,
            I::Game | I::Copy(_) | I::WebView(_) | I::Url(_) | I::UrlAuth(_) | I::UserProfile(_)
        )
}
fn pressed(app: &App, chat: &Chat, m: &Message, b: &I, row: usize, col: usize) -> Option<Action> {
    let bot = m.keyboard.as_ref()?.bot;
    Some(match b {
        I::Callback(x) if !x.requires_password => {
            Action::Callback(chat.id, m.id, row, col, Some(x.data.clone()))
        }
        I::Buy if enabled(b, m) => Action::Buy(chat.id, m.id),
        I::Game => Action::Callback(chat.id, m.id, row, col, None),
        _ => return standalone(app, chat, bot, b),
    })
}

// Inline keyboards in history_admin_log are copied from the server message,
// but the log view has a local, non-history id. As in api_bot.cpp, only
// actions independent of a server message can be dispatched from a snapshot.
fn standalone(app: &App, chat: &Chat, bot: i64, b: &I) -> Option<Action> {
    Some(match b {
        I::Url(u) => Action::Url(u.url.clone(), chat.id == bot && chat.verified),
        I::UrlAuth(u) => Action::Url(u.url.clone(), false),
        I::UserProfile(u) => Action::Profile(u.user_id),
        I::Copy(c) => Action::Copy(c.copy_text.clone()),
        I::WebView(w) => launch(app, chat, bot, &w.url, Source::Inline),
        _ => return None,
    })
}
fn history_scope(chat: i64, message: i32) -> egui::Id {
    egui::Id::unique(("bot-inline", chat, message))
}

pub(super) fn paint_inline(
    ui: &mut egui::Ui,
    app: &App,
    chat: &Chat,
    m: &Message,
    k: &t::ReplyInlineMarkup,
    bubble: Rect,
    actions: &mut Vec<MainAction>,
) {
    let scope = history_scope(chat.id, m.id);
    paint_buttons(
        ui,
        app,
        chat,
        Origin::History(m),
        scope,
        k,
        bubble,
        actions,
        |_, _, _| {},
    );
}

enum Origin<'a> {
    History(&'a Message),
    Snapshot(i64),
}

pub(in crate::ui) fn paint_snapshot(
    ui: &mut egui::Ui,
    app: &mut App,
    chat: &Chat,
    scope: egui::Id,
    keyboard: &crate::telegram::bots::Keyboard,
    bubble: Rect,
    context: impl Fn(&egui::Response, &App, &I),
) {
    let Some(k) = inline_markup(keyboard) else {
        return;
    };
    let mut actions = Vec::new();
    paint_buttons(
        ui,
        app,
        chat,
        Origin::Snapshot(keyboard.bot),
        scope,
        k,
        bubble,
        &mut actions,
        context,
    );
    for action in actions {
        match action {
            MainAction::VisibleInlineEmoji(id) => app.emoji_panel.media.include_dialog_emoji([id]),
            MainAction::Bot(action) => apply(app, action),
            _ => unreachable!("inline keyboards only queue button actions and visible emoji"),
        }
    }
}

fn paint_buttons(
    ui: &mut egui::Ui,
    app: &App,
    chat: &Chat,
    origin: Origin<'_>,
    scope: egui::Id,
    k: &t::ReplyInlineMarkup,
    bubble: Rect,
    actions: &mut Vec<MainAction>,
    context: impl Fn(&egui::Response, &App, &I),
) {
    let style = AyuBubbleSettings::new(
        app.ayu.message_bubble_radius as u8,
        app.ayu.wide_multiplier as f32,
        app.ayu.remove_message_tail,
    );
    let pending = match origin {
        Origin::History(m) => app.extras.keyboard.pending.get(&(chat.id, m.id)),
        Origin::Snapshot(_) => None,
    };
    for (r, e::KeyboardInlineButtonRow::Row(line)) in k.rows.iter().enumerate() {
        let row = Rect::from_min_size(
            bubble.left_bottom() + Vec2::new(0., GAP + r as f32 * (BUTTON + GAP)),
            Vec2::new(bubble.width(), BUTTON),
        );
        if !ui.is_rect_visible(row) {
            continue;
        }
        for (c, e::KeyboardInlineButton::Button(b)) in line.buttons.iter().enumerate() {
            let rect = cell(row, line.buttons.len(), c, GAP);
            let available = match origin {
                Origin::History(m) => enabled(&b.r#type, m),
                Origin::Snapshot(_) => !matches!(b.r#type, I::Disabled),
            };
            let active = available && !app.extras.rendering_shot;
            let resp = ui.interact(
                rect,
                scope.with((r, c)),
                if active {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            let last = r + 1 == k.rows.len();
            let small = style.radius_small();
            let radii = egui::CornerRadius {
                nw: small,
                ne: small,
                sw: if last && c == 0 {
                    style.radius_large()
                } else {
                    small
                },
                se: if last && c + 1 == line.buttons.len() {
                    style.radius_large()
                } else {
                    small
                },
            };
            let p = ui.painter_at(rect);
            p.rect_filled(rect, radii, background(b.style.as_ref(), true));
            if active && resp.hovered() {
                p.rect_filled(
                    rect,
                    radii,
                    color(if resp.is_pointer_button_down_on() {
                        "msgBotKbRippleBg"
                    } else {
                        "msgBotKbOverBgAdd"
                    }),
                );
            }
            button_text(
                ui,
                app,
                rect,
                &b.text,
                b.style.as_ref(),
                true,
                available,
                actions,
            );
            let badge =
                Rect::from_min_size(rect.right_top() + Vec2::new(-14., 4.), Vec2::splat(10.));
            if pending == Some(&(r, c)) {
                egui::Spinner::new()
                    .size(10.)
                    .color(color("msgBotKbIconFg"))
                    .paint_at(ui, badge);
            } else if let Some(icon) = icon(ui.ctx(), &b.r#type) {
                paint_icon(&p, &icon, badge, color("msgBotKbIconFg"));
            }
            if !active {
                continue;
            }
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            let tip = match &b.r#type {
                I::Url(s) => Some(&s.url),
                I::UrlAuth(s) => Some(&s.url),
                I::WebView(w) => Some(&w.url),
                I::Copy(t) => Some(&t.copy_text),
                _ => None,
            };
            if let Some(s) = tip {
                resp.clone().on_hover_text(s);
            }
            context(&resp, app, &b.r#type);
            if resp.clicked()
                && let Some(a) = match origin {
                    Origin::History(m) => pressed(app, chat, m, &b.r#type, r, c),
                    Origin::Snapshot(bot) => standalone(app, chat, bot, &b.r#type),
                }
            {
                actions.push(MainAction::Bot(a));
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Controls {
    pub menu: Option<(String, Option<String>, f32)>,
    pub toggle: bool,
    pub expanded: bool,
    pub hint: Option<String>,
    key: i32,
}
impl Controls {
    pub fn width(&self) -> f32 {
        self.menu.as_ref().map_or(0., |(_, _, w)| *w + 8.)
    }
}
fn filtered<'a>(menu: &'a Menu, filter: &str) -> Vec<&'a t::BotCommand> {
    let filter = filter.trim_start_matches('/').to_ascii_lowercase();
    menu.commands
        .iter()
        .filter(|c| c.command.starts_with(&filter))
        .collect()
}
pub(super) fn start(
    ui: &mut egui::Ui,
    app: &App,
    chat: &Chat,
    actions: &mut Vec<MainAction>,
) -> bool {
    if !chat.bot
        || chat.top_message > 0
        || !app
            .visible_history(chat.id)
            .is_some_and(|h| h.initialized && h.messages.is_empty())
    {
        return false;
    }
    egui::Panel::bottom(("start-bot", chat.id))
        .exact_size(46.)
        .frame(egui::Frame::new().fill(color("windowBg")))
        .show(ui, |ui| {
            let r = ui.available_rect_before_wrap();
            let res = ui
                .interact(r, ui.scope_id().with("start"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if res.hovered() {
                ui.painter().rect_filled(r, 0., color("windowBgOver"));
            }
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                "ЗАПУСТИТЬ",
                semibold(14.),
                color("windowActiveTextFg"),
            );
            if res.clicked() {
                actions.push(MainAction::Bot(Action::Command(
                    chat.id,
                    "/start".into(),
                    None,
                )));
            }
        });
    true
}

fn latest(
    app: &App,
    chat: &Chat,
) -> Option<(i32, std::sync::Arc<crate::telegram::bots::Keyboard>)> {
    let h = app.visible_history(chat.id)?;
    if h.has_newer {
        return None;
    }
    let topic = app.composer_topic(chat.id);
    let m = h.messages.iter().rev().find(|m| {
        !m.outgoing
            && !m.local_deleted
            && topic.is_none_or(|id| m.forum_topic_id == Some(id))
            && m.keyboard
                .as_ref()
                .is_some_and(|k| !matches!(k.markup, R::ReplyInlineMarkup(_)))
    })?;
    let k = m.keyboard.clone()?;
    if matches!(&k.markup, R::ReplyKeyboardHide(_)) {
        return None;
    }
    if matches!(&k.markup,R::ReplyKeyboardMarkup(k) if k.single_use)
        || matches!(&k.markup, R::ReplyKeyboardForceReply(_))
    {
        if h.messages
            .iter()
            .rev()
            .take_while(|x| x.id > m.id)
            .any(|x| {
                x.outgoing
                    && (chat.kind == ChatKind::Private
                        || x.reply_to.as_ref().is_some_and(|p| p.message_id == m.id))
            })
        {
            return None;
        }
    }
    Some((m.id, k))
}
pub(super) fn prepare(
    ui: &mut egui::Ui,
    app: &mut App,
    chat: &Chat,
    draft: &mut String,
    disabled: bool,
    actions: &mut Vec<MainAction>,
) -> Controls {
    let mut controls = Controls::default();
    if disabled || chat.broadcast || app.discussion(chat.id).is_some() {
        return controls;
    }
    let id = chat.id;
    if chat.bot {
        let state = &mut app.extras.keyboard;
        if state
            .menus
            .get(&id)
            .is_none_or(|(at, _)| *at <= Instant::now())
            && state.loading.insert(id)
        {
            send(app, Request::Menu(id));
        }
        if let Some((_, menu)) = app.extras.keyboard.menus.get(&id) {
            if menu.web.is_some() || !menu.commands.is_empty() {
                let mut text = menu
                    .web
                    .as_ref()
                    .map(|w| w.text.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Меню");
                if draft.encode_utf16().count() > 10
                    && let Some(emoji) = text.char_indices().find_map(|(i, _)| {
                        crate::ui::emoji_panel::emoji::find(&text[i..])
                            .map(|e| &text[i..i + e.byte_len as usize])
                    })
                {
                    text = emoji;
                }
                let text = ellipsize(ui, text, semibold(13.), 136.);
                let w = ui
                    .painter()
                    .layout_no_wrap(text.clone(), semibold(13.), Color32::WHITE)
                    .size()
                    .x
                    .ceil()
                    + 24.;
                controls.menu = Some((text, menu.web.as_ref().map(|w| w.url.clone()), w));
            }
        }
    }
    let Some((key, k)) = latest(app, chat) else {
        return controls;
    };
    let last = app
        .extras
        .keyboard
        .keyboards
        .get(&id)
        .copied()
        .filter(|(n, _)| *n == key);
    controls.key = key;
    let markup = match &k.markup {
        R::ReplyKeyboardMarkup(k) => k,
        R::ReplyKeyboardForceReply(k) => {
            if last.is_none()
                && app.compose_message.is_none()
                && let Some(m) = app.message(id, key).cloned()
            {
                app.compose_message = Some((id, m, crate::app::ComposeMode::Reply));
                app.extras.keyboard.keyboards.insert(id, (key, false));
            }
            if app
                .compose_message
                .as_ref()
                .is_some_and(|(c, m, _)| *c == id && m.id == key)
            {
                controls.hint = k.placeholder.clone();
            }
            return controls;
        }
        _ => return controls,
    };
    if markup.rows.is_empty() {
        return controls;
    }
    controls.expanded = last.map_or(draft.is_empty(), |(_, v)| v);
    controls.toggle = !controls.expanded || !markup.persistent;
    app.extras
        .keyboard
        .keyboards
        .insert(id, (key, controls.expanded));
    if !controls.expanded {
        return controls;
    }
    controls.hint = markup.placeholder.clone();
    let max = (ui.available_height() - 100.).clamp(0., super::COMPOSE_FIELD_MAX_HEIGHT - 36.);
    let natural = markup.rows.len() as f32 * 48. + 10.;
    let h = if markup.resize { natural.min(max) } else { max };
    if h < 1. {
        return controls;
    }
    egui::Panel::bottom(("reply-kb", id))
        .exact_size(h)
        .frame(egui::Frame::new().fill(color("windowBg")))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            egui::ScrollArea::vertical()
                .id_salt(("reply-kb", id, key))
                .show(ui, |ui| {
                    let gap = 10.;
                    let height = ((h - gap) / markup.rows.len() as f32 - gap).max(38.);
                    ui.add_space(gap);
                    for (r, e::KeyboardButtonRow::Row(line)) in markup.rows.iter().enumerate() {
                        let (row, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), height),
                            Sense::hover(),
                        );
                        for (c, e::KeyboardButton::Button(b)) in line.buttons.iter().enumerate() {
                            use e::ButtonType as B;
                            let rect =
                                cell(row.shrink2(Vec2::new(gap, 0.)), line.buttons.len(), c, gap);
                            let active = matches!(
                                b.r#type,
                                B::Default
                                    | B::RequestGeoLocation
                                    | B::SimpleWebView(_)
                                    | B::RequestPoll(_)
                            ) || (matches!(b.r#type, B::RequestPhone)
                                && contact_target(app, id, key).is_some());
                            let resp = ui.interact(
                                rect,
                                ui.scope_id().with((r, c)),
                                if active {
                                    Sense::click()
                                } else {
                                    Sense::hover()
                                },
                            );
                            let bg = if resp.is_pointer_button_down_on() {
                                color("botKbDownBg")
                            } else {
                                background(b.style.as_ref(), false)
                            };
                            ui.painter().rect_filled(rect, 6., bg);
                            button_text(
                                ui,
                                app,
                                rect,
                                &b.text,
                                b.style.as_ref(),
                                false,
                                active,
                                actions,
                            );
                            if active
                                && resp
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                            {
                                let a = match &b.r#type {
                                    B::Default => Action::Command(
                                        id,
                                        b.text.clone(),
                                        (chat.kind != ChatKind::Private).then_some(key),
                                    ),
                                    B::RequestPhone => Action::Contact(id, key),
                                    B::RequestGeoLocation => Action::Location,
                                    B::SimpleWebView(w) => {
                                        launch(app, chat, k.bot, &w.url, Source::Simple)
                                    }
                                    B::RequestPoll(p) => Action::Poll(chat.clone(), p.quiz),
                                    _ => continue,
                                };
                                actions.push(MainAction::Bot(a));
                                if markup.single_use {
                                    app.extras.keyboard.keyboards.insert(id, (key, false));
                                }
                            }
                        }
                        ui.add_space(gap);
                    }
                });
        });
    controls
}

pub(super) fn paint_controls(
    ui: &mut egui::Ui,
    app: &mut App,
    chat: &Chat,
    controls: &Controls,
    row: Rect,
    top: f32,
    right: f32,
    actions: &mut Vec<MainAction>,
) {
    let id = chat.id;
    if controls.toggle {
        let rect = Rect::from_min_size(
            Pos2::new(row.right() - right, top),
            Vec2::new(super::COMPOSE_BUTTON_WIDTH, 46.),
        );
        let r = ui.interact(rect, ui.scope_id().with("bot-kb-toggle"), Sense::click());
        let texture = if controls.expanded {
            load_adaptive_mask(
                ui.ctx(),
                "bot-kb-hide",
                resource!("chat/input_bot_keyboard_hide"),
            )
        } else {
            load_adaptive_mask(
                ui.ctx(),
                "bot-kb-show",
                resource!("chat/input_bot_keyboard"),
            )
        };
        paint_icon(
            ui.painter(),
            &texture,
            Rect::from_center_size(rect.center(), Vec2::splat(40.)),
            color(if r.hovered() {
                "historyComposeIconFgOver"
            } else {
                "historyComposeIconFg"
            }),
        );
        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            app.extras
                .keyboard
                .keyboards
                .insert(id, (controls.key, !controls.expanded));
            app.extras.keyboard.popup = false;
            ui.memory_mut(|m| m.request_focus(compose_field_id(id)));
        }
    }
    if let Some((text, url, w)) = &controls.menu {
        let rect = Rect::from_min_size(Pos2::new(row.left() + 8., top + 8.), Vec2::new(*w, 30.));
        let resp = ui
            .interact(rect, egui::Id::unique(("bot-menu", id)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let bg = if resp.is_pointer_button_down_on() {
            "activeButtonBgRipple"
        } else if resp.hovered() {
            "activeButtonBgOver"
        } else {
            "activeButtonBg"
        };
        ui.painter().rect_filled(rect, 15., color(bg));
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            semibold(13.),
            color("activeButtonFg"),
        );
        if resp.clicked() {
            if let Some(url) = url {
                actions.push(MainAction::Bot(launch(app, chat, id, url, Source::Menu)));
            } else {
                let state = &mut app.extras.keyboard;
                state.popup = !state.popup;
                state.cursor = 0;
                state.dismissed = None;
                ui.memory_mut(|m| m.request_focus(compose_field_id(id)));
            }
        }
    }
}

pub(super) fn suggestions(
    ui: &egui::Ui,
    app: &mut App,
    chat: &Chat,
    draft: &mut String,
    disabled: bool,
    actions: &mut Vec<MainAction>,
) {
    if !chat.bot || disabled || ui.memory(|m| m.top_modal_layer().is_some()) {
        return;
    }
    let id = chat.id;
    let field = compose_field_id(id);
    let state = &mut app.extras.keyboard;
    if state.dismissed.as_ref() != Some(draft) {
        state.dismissed = None;
    }
    let typed = draft.starts_with('/')
        && !draft.contains(char::is_whitespace)
        && ui.memory(|m| m.has_focus(field))
        && state.dismissed.is_none();
    if !(state.popup || typed) {
        return;
    }
    let filter = if typed { draft.as_str() } else { "/" };
    if state.filter != filter {
        state.filter = filter.into();
        state.cursor = 0;
    }
    let Some((_, menu)) = app.extras.keyboard.menus.get(&id) else {
        return;
    };
    let list = filtered(menu, filter);
    if list.is_empty() {
        app.extras.keyboard.popup = false;
        return;
    }
    let mut index = app.extras.keyboard.cursor.min(list.len() - 1);
    let mut picked = None;
    let mut tab = false;
    let mut scroll = false;
    let mut close = false;
    ui.input_mut(|i| {
        let mut key = |k| i.consume_key(egui::Modifiers::NONE, k);
        if key(egui::Key::Escape) {
            close = true;
        } else if key(egui::Key::ArrowDown) {
            index = (index + 1) % list.len();
            scroll = true
        } else if key(egui::Key::ArrowUp) {
            index = (index + list.len() - 1) % list.len();
            scroll = true
        } else if key(egui::Key::Enter) {
            picked = Some(index);
        } else if key(egui::Key::Tab) {
            picked = Some(index);
            tab = true;
        }
    });
    let mut area = ui.available_rect_before_wrap();
    area.max.y -= super::COMPOSE_BUTTON_HEIGHT;
    let size = Vec2::new(
        area.width(),
        (40. * list.len() as f32).min(180.).min(area.height()),
    );
    let rect = Rect::from_min_size(area.left_bottom() - Vec2::new(0., size.y), size);
    if ui.input(|i| {
        i.pointer.any_pressed()
            && i.pointer
                .interact_pos()
                .is_some_and(|p| !rect.contains(p) && p.y < area.bottom())
    }) {
        close = true;
    }
    if !close {
        egui::Area::new(egui::Id::unique(("bot-menu-commands", id)))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .default_size(size)
            .movable(false)
            .show(ui.ctx(), |ui| {
                ui.set_min_size(size);
                ui.set_max_size(size);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.painter().rect_filled(
                    Rect::from_min_size(ui.min_rect().min, size),
                    0.,
                    color("windowBg"),
                );
                egui::ScrollArea::vertical()
                    .id_salt((id, filter))
                    .max_height(size.y)
                    .show(ui, |ui| {
                        for (i, c) in list.iter().enumerate() {
                            let (r, resp) =
                                ui.allocate_exact_size(Vec2::new(size.x, 40.), Sense::click());
                            if scroll && i == index {
                                resp.scroll_to_me(None);
                            }
                            if !ui.is_rect_visible(r) {
                                continue;
                            }
                            if resp.hovered()
                                && !scroll
                                && ui.input(|i| i.pointer.delta() != Vec2::ZERO)
                            {
                                index = i;
                            }
                            if i == index {
                                ui.painter().rect_filled(r, 0., color("windowBgOver"));
                            }
                            paint_search_avatar(
                                ui,
                                app,
                                chat,
                                r.left_center() + Vec2::new(24., 0.),
                                32.,
                            );
                            let p = ui.painter_at(r);
                            let title = p.text(
                                r.left_center() + Vec2::new(49., 0.),
                                Align2::LEFT_CENTER,
                                format!("/{}", c.command),
                                semibold(13.),
                                color("windowFg"),
                            );
                            let desc = ellipsize(
                                ui,
                                &c.description,
                                FontId::proportional(13.),
                                (r.right() - title.right() - 20.).max(1.),
                            );
                            p.text(
                                title.right_center() + Vec2::new(6., 0.),
                                Align2::LEFT_CENTER,
                                desc,
                                FontId::proportional(13.),
                                color("windowSubTextFg"),
                            );
                            if resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                picked = Some(i);
                            }
                        }
                    });
            });
    }
    let selected = picked.map(|i| format!("/{}", list[i].command));
    let state = &mut app.extras.keyboard;
    state.cursor = index;
    if close || picked.is_some() {
        state.popup = false;
        state.dismissed = Some(draft.clone());
    }
    if let Some(s) = selected {
        if tab {
            *draft = format!("{s} ");
        } else if !app.sending.contains(&id) {
            if typed {
                draft.clear();
            }
            actions.push(MainAction::Bot(Action::Command(id, s, None)));
        }
        ui.memory_mut(|m| m.request_focus(field));
    }
}

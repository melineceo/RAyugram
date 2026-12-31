use crate::ui::theme::color as palette_color;
mod cocoon;
pub(super) mod languages;
mod menu;
#[cfg(test)]
mod tests;
pub(super) mod tracker;
use super::{appearance, rich_text, theme::semibold};
use crate::{
    app::RAyugramApp,
    ayu::settings::TranslationProvider,
    model::Message,
    telegram::{
        Command,
        translation::{Reply, Request, Value},
    },
    text::entities::TextWithEntities,
};
use eframe::egui::{self, Rect, Sense, Vec2};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub(super) button: bool,
    pub(super) chats: bool,
    pub(super) skip: Vec<String>,
    target: Option<String>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            button: false,
            chats: true,
            skip: vec!["ru".into()],
            target: None,
        }
    }
}

#[derive(Default)]
pub struct State {
    chat: Option<i64>,
    enabled: bool,
    language: String,
    provider: TranslationProvider,
    saved_modes: HashMap<i64, (bool, String)>,
    hidden: Option<bool>,
    peer_request: Option<(u64, bool)>,
    undo_until: Option<Instant>,
    retry_check: Option<Instant>,
    tracker: tracker::Tracker,
    cache: HashMap<i32, (TextWithEntities, TextWithEntities)>,
    pending: Option<(u64, Vec<(i32, TextWithEntities)>)>,
    failed: HashSet<i32>,
    error: Option<String>,
    message: Option<i32>,
    selection: Option<TextWithEntities>,
    choosing: Option<super::language::Picker>,
    about: bool,
    explicit: bool,
    skip: Option<(String, super::language::Picker)>,
    ignore: Option<String>,
}

impl State {
    pub(crate) fn leave_history(&mut self) {
        // Re-opening the same history may paint an entirely different range.
        // Keep the user's mode and in-flight peer settings, not the old sample.
        self.tracker = Default::default();
    }

    pub fn active(&self, chat: i64) -> bool {
        self.chat == Some(chat) && self.enabled && self.hidden == Some(false)
    }
    fn cached(&self, message: &Message) -> Option<&TextWithEntities> {
        self.cache
            .get(&message.id)
            .filter(|(original, _)| *original == message.formatted)
            .map(|(_, text)| text)
    }
    pub fn displayed(&self, chat: i64, message: &Message) -> Option<&TextWithEntities> {
        self.active(chat).then(|| self.cached(message)).flatten()
    }
    fn clear_results(&mut self) {
        self.cache.clear();
        self.pending = None;
        self.failed.clear();
        self.error = None;
    }
}

fn send(app: &RAyugramApp, chat: i64, request: Request) {
    app.send(Command::Translation {
        account: app.account.id,
        chat,
        request,
    });
}

pub fn receive(app: &mut RAyugramApp, reply: Reply) {
    let state = &mut app.translation;
    if reply.account != app.account.id || Some(reply.chat) != state.chat {
        return;
    }
    if let Some((token, writing)) = state.peer_request
        && token == reply.token
    {
        state.peer_request = None;
        match reply.result {
            Ok(Value::Hidden(hidden)) => {
                state.hidden = Some(hidden);
                if app.peer_info.chat == Some(reply.chat)
                    && let Some(Ok(info)) = &mut app.peer_info.result
                {
                    info.hidden_translation = hidden;
                }
                if hidden {
                    state.enabled = false;
                }
                if writing && hidden {
                    state.undo_until = Some(Instant::now() + Duration::from_secs(4));
                    if let Some(ignored) = state.ignore.as_ref()
                        && !app.settings.translation.skip.contains(ignored)
                    {
                        app.settings.translation.skip.push(ignored.clone());
                        app.settings_save_after = Some(Instant::now() + Duration::from_millis(500));
                    }
                } else if writing {
                    state.ignore = None;
                    state.undo_until = None;
                }
            }
            Err(error) if writing => {
                state.ignore = None;
                app.global_error = Some(error);
            }
            _ => state.retry_check = Some(Instant::now() + Duration::from_secs(30)),
        }
    } else if state.pending.as_ref().is_some_and(|p| p.0 == reply.token) {
        let (_, items) = state.pending.take().unwrap();
        match reply.result {
            Ok(Value::Text(texts)) => {
                for ((id, original), translation) in items.into_iter().zip(texts) {
                    state.cache.insert(id, (original, translation));
                }
            }
            Err(error) => {
                state.failed.extend(items.into_iter().map(|(id, _)| id));
                if state.message.is_none() {
                    app.global_error = Some(error.clone());
                }
                state.error = Some(error);
            }
            _ => (),
        }
    }
}

pub fn offer_message(app: &RAyugramApp, chat: i64, m: &Message) -> bool {
    let prefs = &app.settings.translation;
    prefs.button
        && !app.ayu.streamer_mode
        && !m.local_deleted
        && !m.is_service
        && !m.text_is_card_title()
        && m.id > 0
        && (m.text.encode_utf16().take(100).count() == 100
            || m.text.chars().take(100).any(char::is_alphabetic))
        && app.translation.displayed(chat, m).is_none()
        && languages::recognize(&m.text).is_none_or(|lang| !prefs.skip.contains(&lang))
}

fn default_target(app: &RAyugramApp, offered: Option<&str>) -> String {
    let prefs = &app.settings.translation;
    let code = prefs
        .target
        .as_deref()
        .unwrap_or_else(|| app.settings.language.code());
    if offered == Some(code)
        && let Some(first) = prefs.skip.first()
    {
        first.clone()
    } else {
        code.to_owned()
    }
}

fn set_chat(app: &mut RAyugramApp, chat: i64) {
    if app.translation.chat != Some(chat) {
        let mut modes = std::mem::take(&mut app.translation.saved_modes);
        if let Some(old) = app.translation.chat {
            modes.insert(
                old,
                (app.translation.enabled, app.translation.language.clone()),
            );
        }
        let (enabled, language) = modes
            .remove(&chat)
            .unwrap_or_else(|| (false, default_target(app, None)));
        app.translation = State {
            chat: Some(chat),
            language,
            enabled,
            saved_modes: modes,
            provider: app.ayu.translation_provider,
            ..Default::default()
        };
    }
    if app.translation.provider != app.ayu.translation_provider {
        app.translation.provider = app.ayu.translation_provider;
        app.translation.clear_results();
    }
}

pub(super) fn offer_selection(app: &RAyugramApp, s: &TextWithEntities) -> bool {
    let prefs = &app.settings.translation;
    prefs.button
        && !app.ayu.streamer_mode
        && (s.text.encode_utf16().count() >= 100 || s.text.chars().any(char::is_alphabetic))
        && languages::recognize(&s.text).is_none_or(|lang| !prefs.skip.contains(&lang))
}

pub(super) fn open_selection(app: &mut RAyugramApp, chat: i64, id: i32, part: TextWithEntities) {
    if !offer_selection(app, &part)
        || !app
            .message(chat, id)
            .is_some_and(|m| app.allows_copy(chat, m))
    {
        return;
    }
    set_chat(app, chat);
    app.translation.selection = Some(part);
    app.translation.message = Some(id);
    app.translation.error = None;
    app.translation.failed.remove(&-id);
    app.translation.cache.remove(&-id);
}

pub fn open_message(app: &mut RAyugramApp, chat: i64, id: i32) {
    app.translation.selection = None;
    set_chat(app, chat);
    app.translation.message = Some(id);
    app.translation.failed.remove(&id);
    request_text(app, chat, &[id]);
}

pub fn request_text(app: &mut RAyugramApp, chat: i64, ids: &[i32]) {
    let state = &app.translation;
    if state.chat != Some(chat) || state.pending.is_some() || app.ayu.streamer_mode {
        return;
    }
    let mut items = Vec::new();
    let mut length = 0;
    for &id in ids {
        if let Some(m) = app.message(chat, id)
            && id > 0
            && !m.local_deleted
            && !m.is_service
            && !m.text_is_card_title()
            && !state.failed.contains(&id)
            && (!m.text.is_empty()
                && (state.message == Some(id) || m.text.chars().any(char::is_alphabetic)))
            && state.cached(m).is_none()
        {
            length += m.text.encode_utf16().count();
            items.push((id, m.formatted.clone()));
            if items.len() >= 20 || length >= 24 * 1024 {
                break;
            }
        }
    }
    if items.is_empty() {
        return;
    }
    let external = (state.provider != TranslationProvider::Telegram).then(|| {
        (
            state.provider,
            items.iter().map(|(_, text)| text.clone()).collect(),
        )
    });
    let token = app.next_request_id();
    let ids = items.iter().map(|(id, _)| *id).collect();
    app.translation.pending = Some((token, items));
    send(
        app,
        chat,
        Request::Text {
            token,
            ids,
            selection: None,
            external,
            language: app.translation.language.clone(),
        },
    );
}

fn offered_language(
    samples: impl Iterator<Item = Option<String>>,
    skip: &[String],
) -> Option<String> {
    let mut counts = std::collections::BTreeMap::new();
    let mut total = 0;
    let mut foreign = 0;
    for sample in samples {
        total += 1;
        if let Some(lang) = sample
            && !skip.contains(&lang)
        {
            *counts.entry(lang).or_insert(0) += 1;
            foreign += 1;
        }
    }
    if total < 6 || foreign < (total * 6 / 10).max(6) {
        return None;
    }
    counts
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map(|(lang, _)| lang)
}

pub fn bar(ui: &mut egui::Ui, app: &mut RAyugramApp, chat: i64, automatic: bool) {
    set_chat(app, chat);
    if app.ayu.streamer_mode || !app.settings.translation.chats {
        app.translation.enabled = false;
        app.translation.tracker = Default::default();
        return;
    }
    let Some(history) = app.histories.get(&chat) else {
        return;
    };
    let mut tracker = std::mem::take(&mut app.translation.tracker);
    tracker.seed(app, chat, automatic);
    tracker.update(ui.ctx(), &app.settings.translation.skip);
    let offered = tracker.offered.clone();
    if !app.translation.explicit && !app.translation.enabled && app.translation.message.is_none() {
        let target = default_target(app, offered.as_deref());
        if app.translation.language != target {
            app.translation.language = target;
            app.translation.clear_results();
        }
    }
    let state = &mut app.translation;
    state.tracker = tracker;
    state
        .cache
        .retain(|id, _| *id < 0 || history.ids.contains(id));
    if offered.is_none() && !state.enabled {
        return;
    }
    if state.hidden.is_none()
        && state.peer_request.is_none()
        && state.retry_check.is_none_or(|t| t <= Instant::now())
    {
        let token = app.next_request_id();
        app.translation.peer_request = Some((token, false));
        send(app, chat, Request::Check(token));
    }
    if app.translation.hidden != Some(false) {
        return;
    }
    egui::Panel::top(("translate-bar", chat))
        .exact_size(36.)
        .frame(egui::Frame::new().fill(palette_color("windowBg")))
        .show(ui, |ui| {
            let rect = ui.available_rect_before_wrap();
            let settings = Rect::from_min_size(
                egui::pos2(rect.right() - 46., rect.top()),
                Vec2::new(46., 36.),
            );
            let button = Rect::from_min_max(rect.min, egui::pos2(settings.left(), rect.bottom()));
            let text = if app.translation.enabled {
                "Показать оригинал".into()
            } else {
                format!("Перевод ({})", languages::name(&app.translation.language))
            };
            let galley = ui.painter().layout_no_wrap(
                text,
                semibold(13.),
                palette_color("windowActiveTextFg"),
            );
            let left = (rect.center().x - (galley.size().x + 24.) / 2.)
                .min(settings.left() - galley.size().x - 24.)
                .max(rect.left());
            let icon = &app.assets.menu[&super::assets::MenuIcon::Translate];
            super::paint_icon(
                ui.painter(),
                icon,
                Rect::from_center_size(egui::pos2(left + 12., rect.center().y), Vec2::splat(24.)),
                palette_color("windowActiveTextFg"),
            );
            let pos = egui::pos2(left + 24., rect.center().y - galley.size().y / 2.);
            ui.painter_at(button)
                .galley(pos, galley, palette_color("windowActiveTextFg"));
            ui.painter().hline(
                rect.x_range(),
                rect.bottom() - 0.5,
                egui::Stroke::new(1., palette_color("sideBarBg")),
            );
            if ui
                .interact(
                    button,
                    egui::Id::unique(("translate-history", chat)),
                    Sense::click(),
                )
                .clicked()
            {
                app.translation.enabled = !app.translation.enabled;
                app.translation.failed.clear();
                app.translation.error = None;
            }
            let icon = appearance::source_texture(
                ui,
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/customize.png"
                ),
            );
            let response = ui
                .interact(settings, ui.scope_id().with("options"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.is_pointer_button_down_on()
                || egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response))
            {
                ui.painter().circle_filled(
                    settings.center() - egui::vec2(1., 0.),
                    16.,
                    palette_color("lightButtonBgOver"),
                );
            }
            super::paint_icon(
                ui.painter(),
                &icon,
                Rect::from_center_size(settings.center(), Vec2::splat(24.)),
                palette_color("windowActiveTextFg"),
            );
            menu::show(ui, app, chat, &response, offered.as_deref());
        });
}

pub(crate) fn set_hidden(app: &mut RAyugramApp, chat: i64, hidden: bool) {
    set_chat(app, chat);
    if app.translation.peer_request.is_some() {
        return;
    }
    let token = app.next_request_id();
    app.translation.peer_request = Some((token, true));
    send(app, chat, Request::SetHidden(token, hidden));
}

fn changed(app: &mut RAyugramApp) {
    app.settings_save_after = Some(Instant::now() + Duration::from_millis(500));
}

pub(super) fn preferences_changed(app: &mut RAyugramApp) {
    changed(app);
    app.translation.enabled = false;
    app.translation.saved_modes.clear();
}

pub fn dialog(root: &mut egui::Ui, app: &mut RAyugramApp) {
    if app.selected_chat != app.translation.chat || app.ayu.streamer_mode {
        app.translation.message = None;
        app.translation.choosing = None;
        app.translation.about = false;
        app.translation.skip = None;
        return;
    }
    if let Some(chat) = app.selected_chat {
        menu::undo(root, app, chat);
        if let Some((_, picker)) = &mut app.translation.skip {
            if let Some(done) = picker.show(root) {
                let (ignored, picker) = app.translation.skip.take().unwrap();
                if done {
                    app.settings.translation.skip = picker.chosen();
                    preferences_changed(app);
                    if !app.settings.translation.skip.contains(&ignored) {
                        set_hidden(app, chat, false);
                    }
                }
            }
            return;
        }
    }
    if app.translation.about {
        if cocoon::show(root, app) {
            app.translation.about = false;
        }
        return;
    }
    if let Some(picker) = &mut app.translation.choosing {
        if let Some(done) = picker.show(root) {
            let picker = app.translation.choosing.take().unwrap();
            if done && let Some(code) = picker.chosen().into_iter().next() {
                app.settings.translation.target = Some(code.clone());
                changed(app);
                app.translation.explicit = true;
                if app.translation.language != code {
                    app.translation.language = code;
                    app.translation.clear_results();
                }
            }
        }
        return;
    }
    let (Some(chat), Some(id)) = (app.translation.chat, app.translation.message) else {
        return;
    };
    let selection = app.translation.selection.clone();
    // Keep fragment results separate from whole-message translations, even
    // when both requests for this same message finish in different frames.
    let key = if selection.is_some() { -id } else { id };
    if let Some(s) = selection.as_ref() {
        if !app
            .message(chat, id)
            .is_some_and(|m| app.allows_copy(chat, m))
        {
            app.translation.message = None;
            app.translation.selection = None;
            return;
        }
        if app.translation.pending.is_none()
            && !app.translation.failed.contains(&key)
            && !app
                .translation
                .cache
                .get(&key)
                .is_some_and(|(original, _)| original == s)
        {
            let token = app.next_request_id();
            app.translation.pending = Some((token, vec![(key, s.clone())]));
            let provider = app.translation.provider;
            send(
                app,
                chat,
                Request::Text {
                    token,
                    ids: vec![key],
                    language: app.translation.language.clone(),
                    selection: Some(s.clone()),
                    external: (provider != TranslationProvider::Telegram)
                        .then(|| (provider, vec![s.clone()])),
                },
            );
        }
    } else {
        request_text(app, chat, &[id]);
    }
    let Some(message) = app.message(chat, id) else {
        app.translation.message = None;
        return;
    };
    let mut choose = false;
    let mut retry = false;
    let mut link = None;
    let modal = egui::Modal::new(egui::Id::unique("message-translation")).show(root.ctx(), |ui| {
        ui.set_width(340.0_f32.min((root.ctx().content_rect().width() - 40.).max(180.)));
        ui.heading("Перевод");
        egui::ScrollArea::vertical()
            .max_height(380.)
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new("Оригинал").color(palette_color("windowActiveTextFg")),
                );
                let selectable = app.allows_copy(chat, message);
                let original = selection.as_ref().unwrap_or(&message.formatted);
                link = translation_text(ui, original, ("original", chat, key), selectable);
                ui.separator();
                if ui
                    .link(languages::name(&app.translation.language))
                    .clicked()
                {
                    choose = true;
                }
                if let Some((_, text)) = app
                    .translation
                    .cache
                    .get(&key)
                    .filter(|(s, _)| s == original)
                {
                    if let Some(found) =
                        translation_text(ui, text, ("translated", chat, id), selectable)
                    {
                        link = Some(found);
                    }
                } else if let Some(error) = &app.translation.error {
                    ui.label(error);
                    retry = ui.button("Повторить").clicked();
                } else {
                    ui.spinner();
                }
            });
        if ui.button("ОК").clicked() {
            ui.close();
        }
    });
    if retry {
        app.translation.failed.remove(&key);
        app.translation.error = None;
    }
    if choose {
        app.translation.choosing = Some(super::language::Picker::new(
            app,
            Some(&app.translation.language),
        ));
    }
    if modal.should_close() || link.is_some_and(|link| link.open(app)) {
        app.translation.message = None;
        app.translation.selection = None;
        if key < 0 {
            app.translation.cache.remove(&key);
        }
    }
}

fn translation_text(
    ui: &mut egui::Ui,
    text: &TextWithEntities,
    key: (&str, i64, i32),
    selectable: bool,
) -> Option<rich_text::TextLink> {
    let id = ui.scope_id().with(key);
    let mut reveal = ui.data(|d| d.get_temp(id).unwrap_or(false));
    let galley = rich_text::galley(
        ui,
        text,
        palette_color("windowFg"),
        ui.available_width(),
        reveal,
        13.,
    );
    rich_text::show(ui, id, text, galley, &mut reveal, selectable)
}

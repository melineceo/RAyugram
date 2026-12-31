//! LanguageBox, including the signed-out variant and the separate draft
//! used by ChooseLanguageBox. A cancelled language request never applies.
#[cfg(test)]
mod tests;
mod view;
use crate::{
    app::{RAyugramApp as App, Screen},
    config::AppPaths,
    storage::atomic::write_atomic,
    telegram::{
        Command,
        language::{Choice, Data, Language, Pack, Reply, Request},
    },
};
use eframe::egui;
use std::{
    borrow::Cow,
    cell::RefCell,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tokio::sync::oneshot::{self, error::TryRecvError};

static RESTART: AtomicBool = AtomicBool::new(false);
thread_local! {
    static ACTIVE: RefCell<Option<Pack>> = const{RefCell::new(None)};
}
pub(crate) fn restart_requested() -> bool {
    RESTART.load(Ordering::Acquire)
}

pub(crate) fn persist(paths: &AppPaths, pack: &Pack) -> anyhow::Result<()> {
    if pack.choice.code() != "ru" {
        let data = serde_json::to_vec(pack)?;
        write_atomic(
            &paths.settings.with_file_name("desktop-language.json"),
            &data,
        )?;
    }
    Ok(())
}
pub(crate) fn restore(paths: &AppPaths, choice: &mut Choice) {
    ACTIVE.with_borrow_mut(|active| {
        if choice.code() == "ru" {
            *choice = Choice::default();
            *active = None;
            return;
        }
        if active.as_ref().is_some_and(|p| &p.choice == choice) {
            return;
        }
        let path = paths.settings.with_file_name("desktop-language.json");
        *active = path
            .metadata()
            .ok()
            .filter(|m| m.len() < 16 * 1024 * 1024)
            .and_then(|_| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<Pack>(&bytes).ok())
            .filter(|p| p.choice == *choice && !p.strings.is_empty());
        if active.is_none() {
            *choice = Choice::default();
        }
    });
}

// Used at the point of painting UI labels. Preserve the original routing
// and search IDs regardless of the current translated caption.
pub(super) fn text(fallback: &str) -> Cow<'_, str> {
    let key = match fallback {
        "Настройки" => "lng_menu_settings",
        "Язык" => "lng_languages",
        "Вход по номеру телефона" => "lng_intro_qr_phone",
        "Вход с ключом доступа" => "lng_intro_qr_passkey",
        "Показать кнопку «Перевести»" => "lng_translate_settings_show",
        "Переводить чаты целиком" => "lng_translate_settings_chat",
        "Не переводить" => "lng_translate_settings_choose",
        "Уведомления и звуки" => "lng_settings_section_notify",
        "Звук и камера" => "lng_settings_section_devices",
        "Заряд батареи и анимация" => "lng_settings_power_menu",
        "Продвинутые настройки" => "lng_settings_advanced",
        "Добавить аккаунт" => "lng_menu_add_account",
        "Отмена" => "lng_cancel",
        "Сохранить" => "lng_settings_save",
        "ОК" => "lng_box_ok",
        "Поиск" => "lng_participant_filter",
        _ => "",
    };
    key_text(key, fallback)
}
pub(super) fn key_text<'a>(key: &str, fallback: &'a str) -> Cow<'a, str> {
    ACTIVE
        .with_borrow(|p| {
            p.as_ref().and_then(|pack| {
                pack.strings
                    .get(key)
                    .filter(|s| !s.contains('{'))
                    .or_else(|| pack.labels.get(fallback))
                    .cloned()
            })
        })
        .map(Cow::Owned)
        .unwrap_or(Cow::Borrowed(fallback))
}
#[derive(Default)]
pub struct State {
    opened: bool,
    list: Vec<Language>,
    filter: view::Search,
    skip: Option<Picker>,
    pending: Option<(Request, oneshot::Receiver<Reply>)>,
    confirmation: Option<Pack>,
    error: Option<(String, Request)>,
}
pub(super) struct Picker {
    filter: view::Search,
    chosen: Vec<String>,
    initial: Vec<String>,
    current: String,
    single: bool,
}
impl Picker {
    pub(super) fn new(app: &App, target: Option<&str>) -> Self {
        let mut initial = app.settings.translation.skip.clone();
        if let Some(code) = target
            && !initial.iter().any(|s| s == code)
        {
            initial.push(code.into());
        }
        Self {
            filter: Default::default(),
            chosen: initial.clone(),
            initial,
            current: app.settings.language.code().into(),
            single: target.is_some(),
        }
    }
    pub(super) fn show(&mut self, root: &egui::Ui) -> Option<bool> {
        view::choose_translation(root, self)
    }
    pub(super) fn chosen(self) -> Vec<String> {
        self.chosen
    }
}
impl State {
    pub fn visible(&self) -> bool {
        self.opened
    }
    pub fn close(&mut self) {
        self.opened = false;
        self.filter = Default::default();
        self.skip = None;
        self.pending = None;
        self.confirmation = None;
        self.error = None;
    }
}
pub fn open(app: &mut App) {
    if app.language.opened {
        return;
    }
    app.language.opened = true;
    if app.language.list.is_empty() {
        load(app, Request::List);
    }
}
fn load(app: &mut App, req: Request) {
    let (tx, rx) = oneshot::channel();
    app.language.error = None;
    app.language.pending = Some((req.clone(), rx));
    app.send(Command::Language {
        request: req,
        reply: tx,
    });
}
fn poll(app: &mut App, ctx: &egui::Context) {
    let Some((req, rx)) = app.language.pending.as_mut() else {
        return;
    };
    let result = match rx.try_recv() {
        Ok(v) => v,
        Err(TryRecvError::Empty) => {
            ctx.request_repaint_after(Duration::from_millis(50));
            return;
        }
        Err(TryRecvError::Closed) => Err("Не удалось установить соединение.".to_owned()),
    };
    let req = req.clone();
    app.language.pending = None;
    match result {
        Ok(Data::List(mut list)) => {
            let current = app.settings.language.code();
            list.sort_by_key(|item| item.choice.code != current);
            app.language.list = list;
        }
        Ok(Data::Loaded(p)) => {
            if app.screen == Screen::Main || app.accounts.can_return {
                app.language.confirmation = Some(p);
            } else {
                apply(app, ctx, p, false);
            }
        }
        Err(message) => app.language.error = Some((message, req)),
    }
}
fn apply(app: &mut App, ctx: &egui::Context, pack: Pack, restart: bool) {
    if let Err(error) = app.set_language(&pack) {
        app.language.error = Some((error.to_string(), Request::List));
        return;
    }
    app.language.close();
    app.language.list.clear();
    ACTIVE.with_borrow_mut(|p| *p = (pack.choice.code() != "ru").then_some(pack));
    ctx.request_repaint();
    if restart && app.worker.is_some() && !cfg!(test) {
        RESTART.store(true, Ordering::Release);
        #[cfg(windows)]
        super::extras::tray::quit(ctx);
        #[cfg(not(windows))]
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}
pub fn show(root: &egui::Ui, app: &mut App) {
    poll(app, root.ctx());
    if !app.language.visible() {
        return;
    }
    if let Some(pack) = &app.language.confirmation {
        let next = pack
            .strings
            .get("lng_sure_save_language")
            .map(String::as_str)
            .unwrap_or("Для смены языка приложение перезапустится");
        if let Some(yes) = view::confirm(root, next) {
            let pack = app.language.confirmation.take().unwrap();
            if yes {
                apply(app, root.ctx(), pack, true);
            }
        }
        return;
    }
    let mut state = std::mem::take(&mut app.language);
    let mut request = None;
    if let Some(skip) = &mut state.skip {
        if let Some(done) = skip.show(root) {
            if done && skip.chosen != app.settings.translation.skip {
                app.settings.translation.skip = std::mem::take(&mut skip.chosen);
                super::translation::preferences_changed(app);
            }
            state.skip = None;
            state.filter.focus = true;
        }
    } else {
        match view::choose(root, app, &mut state) {
            view::Action::Load(lang) => request = Some(Request::Load(lang)),
            view::Action::Retry => request = state.error.take().map(|(_, req)| req),
            view::Action::Close => state.close(),
            view::Action::Skip => {
                state.skip = Some(Picker::new(app, None));
            }
            view::Action::None => {}
        }
    }
    app.language = state;
    if let Some(req) = request {
        load(app, req);
    }
}

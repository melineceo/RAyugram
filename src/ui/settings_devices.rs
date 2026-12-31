//! Device sessions and website authorizations are deliberately kept separate.
//! See settings_active_sessions.cpp, settings_websites.cpp and api_authorizations.cpp.
use crate::{
    app::RAyugramApp,
    model::{format_day, format_message_time},
    telegram::{
        Command,
        settings_devices::{
            self as api, Action, Devices,
            websites::{Action as WebAction, List, Login},
        },
    },
    ui::{
        SettingsPage,
        appearance::{
            self, divider_text, elided_text, paint_left_elided, source_texture, subsection_title,
        },
        assets::MenuIcon,
        calls::join,
        channel_settings::{footer_button_style, modal_footer_button},
        paint_icon,
        theme::{color, semibold},
        widgets,
    },
};
use chrono::{Datelike, Local};
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Vec2, pos2, vec2};
use grammers_tl_types::types::Authorization;
use std::time::{Duration, Instant};
mod dialogs;
mod icons;
use icons::Kind;

macro_rules! menu {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/",
            $name,
            "@2x.png"
        ))
    };
}
use menu;
const REFRESH: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct State {
    pub snapshot: Option<Devices>,
    pub pending: bool,
    pub error: Option<String>,
    last: Option<Instant>,
    sites: Option<List>,
    sites_pending: bool,
    sites_error: Option<String>,
    sites_last: Option<Instant>,
    popup: Option<dialogs::Popup>,
}

impl State {
    pub(crate) fn close(&mut self) {
        self.popup = None;
    }
    pub(crate) fn refresh(&mut self, page: SettingsPage) {
        if page != SettingsPage::Websites {
            self.error = None;
        }
        if page != SettingsPage::Devices {
            self.sites_error = None;
        }
    }
    pub(crate) fn loaded(&mut self) {
        self.last = Some(Instant::now());
    }
    fn fresh(&self, web: bool) -> bool {
        if web {
            self.sites_pending
                || self.sites_error.is_some()
                || self.sites_last.is_some_and(|t| t.elapsed() < REFRESH)
        } else {
            self.pending || self.error.is_some() || self.last.is_some_and(|t| t.elapsed() < REFRESH)
        }
    }
}

pub(super) fn request(app: &mut RAyugramApp, action: Action) {
    if app.devices.pending || app.worker.is_none() {
        return;
    }
    app.devices.pending = true;
    app.devices.error = None;
    app.send(Command::Devices {
        account: app.account.id,
        generation: app.auth_generation,
        action,
    });
}
fn request_web(app: &mut RAyugramApp, action: WebAction) {
    if app.devices.sites_pending || app.worker.is_none() {
        return;
    }
    app.devices.sites_pending = true;
    app.devices.sites_error = None;
    app.send(Command::Websites {
        account: app.account.id,
        generation: app.auth_generation,
        action,
    });
}
pub(crate) fn receive_websites(
    app: &mut RAyugramApp,
    action: WebAction,
    result: Result<List, String>,
) {
    let state = &mut app.devices;
    state.sites_pending = false;
    state.sites_last = Some(Instant::now());
    if matches!(action, WebAction::Disconnect { block: true, .. }) {
        app.privacy_overview.invalidate_blocked();
    }
    match result {
        Ok(mut data) => {
            state.sites_error = data.block_error.take();
            if data.logins.is_empty()
                && state.sites_error.is_none()
                && app.settings_page == SettingsPage::Websites
            {
                state.close();
                app.settings_page = SettingsPage::Privacy;
            }
            state.sites = Some(data);
        }
        Err(error) => state.sites_error = Some(error),
    }
}

pub(super) fn privacy_rows(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    if !app.devices.fresh(true) {
        request_web(app, WebAction::Load);
    }
    if !app.devices.fresh(false) {
        request(app, Action::Load);
    }
    let count = app
        .devices
        .sites
        .as_ref()
        .map_or(0, |data| data.logins.len());
    if (count > 0 || app.devices.sites_error.is_some())
        && appearance::source_settings_row(
            ui,
            menu!("ip_address"),
            "Авторизованные сайты",
            (count > 0).then(|| count.to_string()).as_deref(),
            true,
        )
        .clicked()
    {
        app.open_settings(SettingsPage::Websites);
    }
    let count = app
        .devices
        .snapshot
        .as_ref()
        .map(Devices::count)
        .filter(|&n| n > 0)
        .map(|n| n.to_string());
    if appearance::settings_row(
        ui,
        &app.assets,
        MenuIcon::Devices,
        "Активные сеансы",
        count.as_deref(),
        true,
    )
    .clicked()
    {
        app.open_settings(SettingsPage::Devices);
    }
}

pub fn show(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    let web = app.settings_page == SettingsPage::Websites;
    if !app.devices.fresh(web) && app.devices.popup.is_none() {
        if web {
            request_web(app, WebAction::Load);
        } else {
            request(app, Action::Load);
        }
    }
    let mut state = std::mem::take(&mut app.devices);
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let error = if web {
        &state.sites_error
    } else {
        &state.error
    };
    let mut retry = false;
    if let Some(error) = error {
        divider_text(ui, error);
        retry = appearance::no_icon_settings_row(ui, "Повторить", None, true).clicked();
    }
    if let Some(last) = if web { state.sites_last } else { state.last }
        && let Some(remaining) = REFRESH.checked_sub(last.elapsed())
    {
        ui.ctx().request_repaint_after(remaining);
    }
    let popup = if web {
        state.sites.as_ref().and_then(|s| websites(ui, app, s))
    } else {
        state.snapshot.as_ref().and_then(|s| sessions(ui, app, s))
    };
    if popup.is_some() {
        state.popup = popup;
    }
    if (web && state.sites_pending && state.sites.is_none())
        || (!web && state.pending && state.snapshot.is_none())
    {
        ui.centered_and_justified(|ui| ui.spinner());
    }
    app.devices = state;
    if retry {
        if web {
            request_web(app, WebAction::Load);
        } else {
            request(app, Action::Load);
        }
    }
}
pub(super) use dialogs::overlay;

fn active(created: i32, last: i32) -> i64 {
    i64::from(if last == 0 { created } else { last })
}
fn active_short(timestamp: i64) -> String {
    let Some(then) = crate::telegram::clock::local_time(timestamp) else {
        return String::new();
    };
    let now = Local::now();
    if then.date_naive() == now.date_naive() {
        format_message_time(timestamp)
    } else if then.year() == now.year() && then.iso_week() == now.iso_week() {
        ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"][then.weekday().num_days_from_monday() as usize]
            .into()
    } else {
        then.format("%d.%m.%Y").to_string()
    }
}
fn app_label(s: &Authorization) -> String {
    let desktop = matches!(s.api_id, 2040 | 17349 | 611335);
    let name = match s.api_id {
        17349 => "Telegram Desktop (GitHub)",
        2040 | 611335 => "Telegram Desktop",
        _ => s.app_name.as_str(),
    };
    let version = if desktop {
        if let Ok(v) = s.app_version.parse::<u32>()
            && v.to_string() == s.app_version
        {
            let major = format!("{}.{}", v / 1_000_000, v / 1000 % 1000);
            if v % 1000 == 0 {
                major
            } else {
                format!("{major}.{}", v % 1000)
            }
        } else {
            s.app_version.clone()
        }
    } else {
        s.app_version[s.app_version.find('(').unwrap_or(0)..].to_owned()
    };
    format!("{name} {version}").trim().to_owned()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Device(i64),
    Site { hash: i64, bot: i64 },
    OtherDevices,
    AllSites,
}
enum Art {
    Device(Kind),
    Bot(i64),
}
struct Row {
    key: Key,
    art: Art,
    name: String,
    subtitle: String,
    info: String,
    system: Option<String>,
    official: Option<bool>,
    ip: String,
    place: String,
    active: i64,
    current: bool,
}
fn joined(texts: &[&str], sep: &str) -> String {
    texts
        .iter()
        .copied()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(sep)
}
impl Row {
    fn device(s: &Authorization, custom: &str) -> Self {
        let name = if s.current {
            api::device_model(custom)
        } else {
            s.device_model.clone()
        };
        let active = active(s.date_created, s.date_active);
        Self {
            key: Key::Device(if s.current { 0 } else { s.hash }),
            art: Art::Device(Kind::detect(
                s.api_id,
                &name,
                &s.platform,
                &s.system_version,
            )),
            name,
            subtitle: format!("{} в {}", format_day(active), format_message_time(active)),
            info: app_label(s),
            system: Some(s.system_version.clone()),
            official: Some(s.official_app),
            ip: s.ip.clone(),
            place: s.country.clone(),
            active,
            current: s.current,
        }
    }
    fn site(login: &Login) -> Self {
        let s = &login.entry;
        Self {
            key: Key::Site {
                hash: s.hash,
                bot: s.bot_id,
            },
            art: Art::Bot(s.bot_id),
            name: login.name.clone(),
            subtitle: s.domain.clone(),
            info: joined(&[&s.browser, &s.platform], ", "),
            system: None,
            official: None,
            ip: s.ip.clone(),
            place: s.region.clone(),
            active: active(s.date_created, s.date_active),
            current: false,
        }
    }
    fn avatar(
        &self,
        ui: &mut egui::Ui,
        app: &RAyugramApp,
        at: egui::Pos2,
        opened: Option<Instant>,
    ) {
        match self.art {
            Art::Device(kind) => kind.paint(ui, at, opened),
            Art::Bot(id) => {
                app.request_avatar(id);
                let size = if opened.is_some() { 70. } else { 32. };
                widgets::avatar(
                    ui,
                    Rect::from_center_size(at, Vec2::splat(size)),
                    app.avatar_for(id),
                    app.display_text(&self.name),
                    id,
                );
            }
        }
    }
    fn show(
        self,
        ui: &mut egui::Ui,
        app: &RAyugramApp,
        r: Rect,
        hit: egui::Response,
    ) -> Option<dialogs::Popup> {
        let web = matches!(self.art, Art::Bot(_));
        let over = hit.hovered();
        if over {
            ui.painter().rect_filled(r, 0., color("windowBgOver"));
        }
        let (left, top, dy) = if web {
            (64., 15., 20.)
        } else {
            (78., 20., 21.)
        };
        self.avatar(
            ui,
            app,
            r.min + if web { vec2(34., 26.) } else { vec2(42., 31.) },
            None,
        );
        let info = if web {
            joined(&[&self.subtitle, &self.info], ", ")
        } else {
            self.info.clone()
        };
        let where_ = if self.current {
            self.place.clone()
        } else {
            joined(&[&self.place, &active_short(self.active)], " • ")
        };
        for (i, text) in [&self.name, &info, &where_].into_iter().enumerate() {
            let y = r.top() + top + dy * i as f32;
            let line = Rect::from_min_max(pos2(r.left(), y - 10.), pos2(r.right(), y + 10.));
            paint_left_elided(
                ui,
                line,
                app.display_text(text),
                if i == 0 {
                    semibold(13.)
                } else {
                    FontId::proportional(13.)
                },
                color(if i == 2 {
                    "windowSubTextFg"
                } else {
                    "windowFg"
                }),
                r.left() + left,
                r.right() - if self.current { 22. } else { 50. },
            );
        }
        if !self.current {
            let target =
                Rect::from_center_size(pos2(r.right() - 28., r.top() + 25.), Vec2::splat(34.));
            let close = ui
                .interact(target, hit.id.with("disconnect"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let mask = source_texture(
                ui,
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/simple_close@2x.png"
                ),
            );
            paint_icon(
                ui.painter(),
                &mask,
                Rect::from_center_size(target.center(), Vec2::splat(10.)),
                color(if close.hovered() {
                    "smallCloseIconFgOver"
                } else {
                    "smallCloseIconFg"
                }),
            );
            if close.clicked() {
                return Some(dialogs::Popup::confirm(self));
            }
        }
        if hit.clicked() {
            Some(dialogs::Popup::Details(self, Instant::now()))
        } else {
            None
        }
    }
}
fn list_row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    web: bool,
    get: impl FnOnce() -> Row,
) -> Option<dialogs::Popup> {
    let (r, hit) = ui.allocate_exact_size(
        vec2(ui.available_width(), if web { 72. } else { 84. }),
        Sense::click(),
    );
    if ui.is_rect_visible(r) {
        get().show(
            ui,
            app,
            r,
            hit.on_hover_cursor(egui::CursorIcon::PointingHand),
        )
    } else {
        None
    }
}
fn terminate(ui: &mut egui::Ui, text: &str) -> bool {
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::click());
    crate::ui::settings_search::highlight(ui, text, r);
    if hit.hovered() {
        ui.painter().rect_filled(r, 0., color("windowBgOver"));
    }
    let fg = color("attentionButtonFg");
    paint_icon(
        ui.painter(),
        &source_texture(ui, menu!("block")),
        Rect::from_center_size(r.left_center() + vec2(39., 0.), Vec2::splat(24.)),
        fg,
    );
    paint_left_elided(
        ui,
        r,
        text,
        FontId::proportional(13.),
        fg,
        r.left() + 78.,
        r.right() - 16.,
    );
    ui.add_space(6.);
    hit.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}
fn websites(ui: &mut egui::Ui, app: &RAyugramApp, sites: &List) -> Option<dialogs::Popup> {
    if sites.logins.is_empty() {
        return None;
    }
    ui.add_space(4.);
    let mut clicked =
        terminate(ui, "Отключить все сайты").then(|| dialogs::Popup::all(Key::AllSites));
    divider_text(
        ui,
        "Вы можете использовать свой аккаунт для авторизации на сайтах, которые поддерживают вход через Telegram.",
    );
    ui.add_space(13.);
    subsection_title(ui, "Авторизованные сайты");
    ui.add_space(4.);
    for login in &sites.logins {
        clicked = list_row(ui, app, true, || Row::site(login)).or(clicked);
    }
    clicked
}
fn ttl(days: i32) -> String {
    if days == 7 {
        "1 нед.".into()
    } else {
        super::settings_privacy::ttl_label(days)
    }
}
fn sessions(ui: &mut egui::Ui, app: &RAyugramApp, data: &Devices) -> Option<dialogs::Popup> {
    let mut clicked = None;
    let custom = &app.settings.custom_device_model;
    ui.add_space(13.);
    let at = ui.next_widget_position();
    subsection_title(ui, "Это устройство");
    let link = Rect::from_min_size(pos2(ui.max_rect().right() - 135., at.y), vec2(113., 35.));
    let hit = ui
        .interact(link, ui.scope_id().with("rename-session"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let bounds = ui.painter().text(
        link.right_center(),
        Align2::RIGHT_CENTER,
        "Переименовать",
        FontId::proportional(13.),
        color("windowActiveTextFg"),
    );
    if hit.hovered() {
        ui.painter().hline(
            bounds.x_range(),
            bounds.bottom() - 1.,
            (1., color("windowActiveTextFg")),
        );
    }
    if hit.clicked() {
        clicked = Some(dialogs::Popup::Rename(custom.clone(), true));
    }
    ui.add_space(4.);
    for s in data.sessions.iter().filter(|s| s.current) {
        clicked = list_row(ui, app, false, || Row::device(s, custom)).or(clicked);
    }
    ui.add_space(6.);
    if data.sessions.iter().any(|s| !s.current) {
        if terminate(ui, "Завершить все другие сеансы") {
            clicked = Some(dialogs::Popup::all(Key::OtherDevices));
        }
        divider_text(ui, "Выйти на всех устройствах, кроме текущего.");
    }
    for pending in [true, false] {
        let mut others = data
            .sessions
            .iter()
            .filter(|s| !s.current && s.password_pending == pending)
            .peekable();
        if others.peek().is_none() {
            if !pending {
                divider_text(
                    ui,
                    "Вы можете войти в Telegram с тем же номером телефона на других мобильных устройствах, планшетах и компьютерах. Все Ваши данные мгновенно синхронизируются.",
                );
            }
            continue;
        }
        ui.add_space(13.);
        subsection_title(
            ui,
            if pending {
                "Незавершённые попытки входа"
            } else {
                "Активные сеансы"
            },
        );
        ui.add_space(4.);
        for s in others {
            clicked = list_row(ui, app, false, || Row::device(s, custom)).or(clicked);
        }
        ui.add_space(6.);
        if pending {
            divider_text(
                ui,
                "Устройства выше не имеют доступа к Вашим сообщениям. Код был введён верно, но пароль указан неверно.",
            );
        } else {
            divider_text(
                ui,
                "Официальные приложения Telegram доступны для Android, iPhone, iPad, Windows, macOS и Linux.",
            );
            ui.add_space(13.);
            subsection_title(ui, "Автозавершение");
            if appearance::no_icon_settings_row(
                ui,
                "Если сеанс неактивен",
                Some(&ttl(data.ttl)),
                true,
            )
            .clicked()
            {
                clicked = Some(dialogs::Popup::Ttl(data.ttl));
            }
            ui.add_space(6.);
        }
    }
    clicked
}

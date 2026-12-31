//! Native SeparatePanel for Telegram mini apps. The WebView lives on its own
//! viewport, so moving, expanding and returning from checkout keep the same page.
use super::*;
use crate::telegram::{bots::WebApp, store_settings::bot_payments};
use crate::ui::{chats::bot_keyboard, message_report, settings_store};
use serde_json::{Value, json};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{SW_HIDE, SW_SHOW, SetForegroundWindow, ShowWindow},
};
mod bridge;
pub(super) mod caption;
mod panel;
use bridge::{Bridge, Event};
use panel::{Action, Panel};

pub(super) struct Child {
    view: Option<Bridge>,
    panel: Panel,
    caption: caption::Caption,
    hwnd: isize,
    viewport: egui::ViewportId,
    initial: Rect,
    fullscreen: bool,
    invoice: Option<String>,
    hidden_for_payment: bool,
    close: bool,
}

fn size(wide: bool, tall: bool, area: Vec2) -> Vec2 {
    Vec2::new(
        if wide { 512. } else { 384. },
        if tall { 782. } else { 694. },
    )
    .min((area - Vec2::splat(24.)).max(Vec2::splat(96.)))
}

fn foreground(hwnd: isize) {
    if hwnd != 0 {
        unsafe {
            SetForegroundWindow(hwnd as HWND);
        }
    }
}

impl Child {
    pub(super) fn activate(&self, app: &App) {
        if self.hidden_for_payment {
            foreground(app.store_settings.window.unwrap_or_default());
        } else {
            use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, SW_RESTORE};
            unsafe {
                if IsIconic(self.hwnd as HWND) != 0 {
                    ShowWindow(self.hwnd as HWND, SW_RESTORE);
                }
            }
            foreground(self.hwnd);
        }
    }
    fn new(root: &egui::Ui, app: &App, parent: isize, web: &WebApp) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let work = crate::ui::media_view::work_area(parent, root.ctx().pixels_per_point())
            .unwrap_or_else(|| root.ctx().content_rect());
        let center = root
            .input(|i| i.viewport().outer_rect)
            .map_or(work.center(), |r| r.center());
        let dim = size(
            app.ayu.increase_webview_width,
            app.ayu.increase_webview_height,
            work.size(),
        ) + Vec2::splat(18.);
        let initial = Rect::from_min_size(
            (center - dim / 2.)
                .clamp(work.min, (work.max - dim).max(work.min))
                .round(),
            dim,
        );
        Self {
            view: None,
            panel: Panel::default(),
            caption: Default::default(),
            hwnd: 0,
            viewport: egui::ViewportId::from_hash_of((
                "mini-app",
                NEXT.fetch_add(1, Ordering::Relaxed),
            )),
            initial,
            fullscreen: web.fullscreen,
            invoice: None,
            hidden_for_payment: false,
            close: false,
        }
    }
    fn emit(&self, name: &str, data: Value) {
        if let Some(view) = &self.view {
            view.emit(name, data);
        }
    }
    fn request_close(&mut self) {
        self.panel.menu = false;
        if self.panel.confirm {
            self.panel.asking = true;
        } else {
            self.close = true;
        }
    }
    fn invoice_closed(&mut self, status: &str) {
        if let Some(slug) = self.invoice.take() {
            self.emit("invoice_closed", json!({"slug":slug,"status":status}));
            self.hide_for_payment(false);
            foreground(self.hwnd);
        }
    }
    fn hide_for_payment(&mut self, hidden: bool) {
        if self.hidden_for_payment != hidden {
            self.hidden_for_payment = hidden;
            unsafe {
                ShowWindow(self.hwnd as HWND, if hidden { SW_HIDE } else { SW_SHOW });
            }
            if !hidden {
                foreground(self.hwnd);
            }
        }
    }
    fn escape(&mut self, ctx: &egui::Context) {
        if self.panel.menu {
            self.panel.menu = false;
        } else if self.panel.asking {
            self.panel.asking = false;
        } else if self.panel.popup.take().is_some() {
            self.emit("popup_closed", json!({}));
        } else if self.fullscreen {
            self.set_full(ctx, false);
        } else if self.panel.back {
            self.emit("back_button_pressed", json!({}));
        } else {
            self.request_close();
        }
    }
    fn set_full(&mut self, ctx: &egui::Context, on: bool) {
        self.panel.menu = false;
        if self.fullscreen != on {
            if on && let Some(rect) = ctx.input(|i| i.viewport().outer_rect) {
                self.initial = rect;
            }
            self.fullscreen = on;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
        self.emit("fullscreen_changed", json!({"is_fullscreen":on}));
    }

    fn event(&mut self, ctx: &egui::Context, app: &mut App, parent: isize, event: Event) {
        match event {
            Event::Close => self.close = true,
            Event::Escape => self.escape(ctx),
            Event::Dismiss => self.panel.menu = false,
            Event::Reload => self.reload(app),
            Event::Ready => self.emit(
                "fullscreen_changed",
                json!({"is_fullscreen":self.fullscreen}),
            ),
            Event::Full(on) => self.set_full(ctx, on),
            Event::Invoice(slug) => {
                if self.panel.blocked()
                    || !settings_store::open_mini_invoice(app, &slug, self.viewport)
                {
                    self.emit("invoice_closed", json!({"slug":slug,"status":"failed"}));
                } else {
                    self.panel.menu = false;
                    self.invoice = Some(slug);
                    ctx.request_repaint_of(egui::ViewportId::ROOT);
                }
            }
            Event::Header(v) => self.panel.header = panel::requested_color(&v),
            Event::Body(v) => self.panel.body = panel::requested_color(&v),
            Event::Bottom(v) => self.panel.bottom = panel::requested_color(&v),
            Event::Settings(on) => self.panel.settings = on,
            Event::Back(on) => self.panel.back = on,
            Event::Confirm(on) => self.panel.confirm = on,
            Event::Button(secondary, args) => self.panel.buttons[secondary as usize] = args,
            Event::Popup(args) => {
                if !self.panel.blocked() && valid_popup(&args) {
                    self.panel.menu = false;
                    self.panel.popup = Some(args);
                } else {
                    self.emit("popup_closed", json!({}));
                }
            }
            Event::Link(url, tg) => {
                if !self.panel.blocked() {
                    foreground(parent);
                    bot_keyboard::open_link(app, url, tg);
                    ctx.request_repaint_of(egui::ViewportId::ROOT);
                }
            }
        }
    }
    fn reload(&mut self, app: &mut App) {
        if self.view.as_ref().is_some_and(|v| v.reload().is_err()) {
            app.global_error = Some("Не удалось обновить страницу".into());
        } else {
            self.panel = Panel::default();
        }
    }
    fn action(
        &mut self,
        ctx: &egui::Context,
        app: &mut App,
        parent: isize,
        web: &WebApp,
        action: Action,
        report: &mut Option<message_report::Report>,
    ) {
        let open = |url: String| {
            if bridge::valid(&url) {
                ctx.open_url(egui::OpenUrl::new_tab(url));
            }
        };
        let bot = |app: &mut App| {
            if app.selected_chat != Some(web.bot) {
                app.select_chat(web.bot);
            }
            foreground(parent);
        };
        match action {
            Action::Settings => self.emit("settings_button_pressed", json!({})),
            Action::Open => bot(app),
            Action::Reload => self.reload(app),
            Action::Terms => open(bot_payments::label(
                "lng_mini_apps_tos_url",
                0,
                "https://telegram.org/tos/mini-apps",
                &[],
            )),
            Action::Privacy => {
                if let Some(url) = web.privacy_url.as_ref().filter(|u| bridge::valid(u)) {
                    open(url.clone());
                } else if web.privacy_command {
                    bot(app);
                    app.send_bot_command(web.bot, "/privacy".into(), None);
                } else {
                    open(bot_payments::label(
                        "lng_profile_bot_privacy_url",
                        0,
                        "https://telegram.org/privacy-tpa",
                        &[],
                    ));
                }
            }
            Action::Report => {
                *report = message_report::Report::start(app, web.bot, vec![]);
            }
            Action::Back => self.emit("back_button_pressed", json!({})),
            Action::Close => self.request_close(),
            Action::Accept => self.close = true,
            Action::Button(idx) => self.emit(
                if idx == 0 {
                    "main_button_pressed"
                } else {
                    "secondary_button_pressed"
                },
                json!({}),
            ),
            Action::Cancel if self.panel.asking => self.panel.asking = false,
            Action::Cancel | Action::Popup(_) => {
                let Some(popup) = self.panel.popup.take() else {
                    return;
                };
                let data = if let Action::Popup(idx) = action {
                    json!({"button_id":popup["buttons"][idx]["id"]})
                } else {
                    json!({})
                };
                self.emit("popup_closed", data);
            }
        }
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }

    fn frame(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut App,
        parent: isize,
        web: &WebApp,
        title: &str,
        taken: &[isize],
        report: &mut Option<message_report::Report>,
    ) -> anyhow::Result<()> {
        let ctx = ui.ctx().clone();
        let hwnd = crate::ui::window::thread_window_except(parent, self.hwnd, title, taken);
        if hwnd == 0 {
            ctx.request_repaint();
            return Ok(());
        }
        if self.hwnd != hwnd {
            self.hwnd = hwnd;
            self.view = None;
        }
        let paying = self.invoice.is_some();
        if paying {
            let external = settings_store::invoice_viewport(app) != self.viewport;
            self.hide_for_payment(external);
            if external {
                return Ok(());
            }
        }
        if ui.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if paying {
                // CancelClose keeps the host alive during an in-flight payment.
                ctx.request_repaint();
            } else if report.is_some() {
                *report = None;
                return Ok(());
            } else {
                self.request_close();
            }
        }
        if !paying
            && report.is_none()
            && !self.panel.blocked()
            && ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.escape(&ctx);
        }
        if !paying
            && report.is_none()
            && !self.panel.blocked()
            && ui.input(|i| {
                i.key_pressed(egui::Key::F5) || (i.modifiers.command && i.key_pressed(egui::Key::R))
            })
        {
            self.reload(app);
        }
        for _ in 0..128 {
            if paying || report.is_some() {
                break;
            }
            if self.close || self.invoice.is_some() {
                return Ok(());
            }
            let Some(event) = self.view.as_ref().and_then(|v| v.events.try_recv().ok()) else {
                break;
            };
            self.event(&ctx, app, parent, event);
        }
        if self.close || (!paying && self.invoice.is_some()) {
            return Ok(());
        }
        let mut rect = ctx.content_rect();
        if !self.fullscreen {
            rect = rect.shrink(9.).translate(egui::vec2(0., -1.));
        }
        if rect.width() < 96. || rect.height() < 120. {
            return Ok(());
        }
        let drag = (!self.fullscreen && !self.panel.menu && !self.panel.blocked()).then(|| {
            Rect::from_min_max(
                rect.min + egui::vec2(if self.panel.back { 60. } else { 0. }, 0.),
                egui::pos2(rect.right() - 104., rect.top() + 62.),
            )
        });
        self.caption.update(ui, hwnd, drag);
        let (r, mut cuts, action) = self.panel.draw(ui, web, rect, self.fullscreen);
        if !paying
            && report.is_none()
            && let Some(action) = action
        {
            self.action(&ctx, app, parent, web, action, report);
        }
        if let Some(flow) = report {
            if flow.selecting(web.bot) {
                foreground(parent);
            }
            if let Some(toast) = message_report::panel(ui, app, report, rect) {
                cuts.push(bridge::Cut::Toast(toast));
            }
        }
        if paying && let Some(status) = settings_store::show_invoice(ui, app) {
            self.invoice_closed(status);
            ctx.request_repaint();
        }
        if self.close || ctx.will_discard() {
            return Ok(());
        }
        if self.view.is_none() {
            self.view = Some(Bridge::open(&ctx, hwnd, r, &web.url, self.fullscreen)?);
        }
        self.view.as_mut().unwrap().layout(
            ctx.pixels_per_point(),
            r,
            cuts,
            !self.panel.blocked()
                && !report.as_ref().is_some_and(message_report::Report::has_dialog)
                && self.invoice.is_none(),
        )
    }
}

fn valid_popup(args: &Value) -> bool {
    args["message"]
        .as_str()
        .is_some_and(|s| !s.is_empty() && s.chars().count() <= 256)
        && args["buttons"].as_array().is_some_and(|buttons| {
            (1..=3).contains(&buttons.len())
                && buttons.iter().all(|b| {
                    b["id"].as_str().is_some_and(|s| s.len() <= 64)
                        && match b["type"].as_str().unwrap_or("default") {
                            "cancel" | "ok" | "close" => true,
                            "destructive" | "default" => b["text"]
                                .as_str()
                                .is_some_and(|s| !s.is_empty() && s.chars().count() <= 64),
                            _ => false,
                        }
                })
        })
}

pub(super) fn show(root: &egui::Ui, app: &mut App, status: Option<&str>) {
    let Some(parent) = app.store_settings.window.filter(|h| *h != 0) else {
        return;
    };
    if app.extras.apps.is_empty() {
        return;
    }
    let mut apps = std::mem::take(&mut app.extras.apps);
    let mut taken = Vec::with_capacity(apps.len());
    for instance in &mut apps {
        let web = &instance.web;
        let child = instance
            .child
            .get_or_insert_with(|| Child::new(root, app, parent, web));
        if let Some(status) = status {
            child.invoice_closed(status);
        }
        let title = format!(
            "Мини-приложение: {}",
            web.title
                .chars()
                .filter(|c| !c.is_control())
                .take(110)
                .collect::<String>()
        );
        let mut builder = egui::ViewportBuilder::default()
            .with_title(title.clone())
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_fullscreen(child.fullscreen)
            .with_taskbar(true)
            .with_active(true);
        if child.fullscreen {
            if let Some(monitor) =
                crate::ui::window::monitor_index(if child.hwnd != 0 { child.hwnd } else { parent })
            {
                builder = builder.with_monitor(monitor);
            }
        } else {
            builder = builder
                .with_inner_size(child.initial.size())
                .with_position(child.initial.min);
        }
        let result = root
            .ctx()
            .show_viewport_immediate(child.viewport, builder, |ui, class| {
                anyhow::ensure!(class != egui::ViewportClass::EmbeddedWindow);
                child.frame(ui, app, parent, web, &title, &taken, &mut instance.report)
            });
        if result.is_err() {
            app.global_error = Some("Не удалось открыть мини-приложение".into());
            child.close = true;
        }
        taken.push(child.hwnd);
        if child.close {
            root.ctx().request_repaint();
        }
    }
    apps.retain(|a| a.child.as_ref().is_some_and(|c| !c.close));
    app.extras.apps = apps;
}

#[test]
fn independent_geometry_switches() {
    for wide in [false, true] {
        for tall in [false, true] {
            let r = size(wide, tall, Vec2::new(1920., 1080.));
            assert_eq!(
                (r.x, r.y),
                (
                    384. + 128. * u8::from(wide) as f32,
                    694. + 88. * u8::from(tall) as f32
                )
            );
            assert_eq!(
                size(wide, tall, Vec2::new(300., 500.)),
                Vec2::new(276., 476.)
            );
        }
    }
}
#[test]
fn popups_require_real_actions() {
    assert!(valid_popup(
        &json!({"message":"Hello","buttons":[{"id":"1","type":"ok"}]})
    ));
    assert!(!valid_popup(&json!({"message":"Hello","buttons":[]})));
    assert!(!valid_popup(
        &json!({"message":"Hello","buttons":[{"id":"1","type":"default","text":""}]})
    ));
}

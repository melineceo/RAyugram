//! The single-chat export lives in a separate panel. It can outlive a chat
//! window but cannot be reused by another account or login generation.
pub(in crate::ui) mod bar;
mod calendar;
mod controls;
#[cfg(test)]
mod tests;

use super::{Chat, Command, RAyugramApp, Reply, Request, can_export, color, semibold};
use crate::ui::{channel_settings::modal_footer_button as footer, language::key_text as tr};
use crate::{
    storage::{atomic::write_atomic, protected},
    telegram::history_menu::export::{
        Control, Dialog, Done, Format, Job, Kind, Options, Progress, size_mb,
    },
};
use chrono::{DateTime, Local, NaiveDate, Timelike};
use eframe::egui::{self, Align2, FontId, Key, Pos2, Rect, Sense, Ui, Vec2, vec2};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::Duration,
};

const SIZE: Vec2 = vec2(364., 499.);
// Ui::SeparatePanel uses callShadowExtend (left, top, right, bottom).
const INSET: Vec2 = vec2(9., 8.);
const OUTER: Vec2 = vec2(SIZE.x + 18., SIZE.y + 18.);

fn initial_position(parent: Rect, work: Option<Rect>) -> Pos2 {
    let at = (parent.center() - OUTER * 0.5).floor();
    work.map_or(at, |area| {
        at.clamp(area.min, (area.max - OUTER).max(area.min))
    })
}

/// Position text at the same integral top edge as lib_ui's FlatLabel and
/// Checkbox. Use the drawn advance for any adjacent clickable spans as well.
fn label(
    ui: &Ui,
    point: Pos2,
    side: Align2,
    text: impl Into<String>,
    font: FontId,
    ink: egui::Color32,
) -> Rect {
    let run = crate::ui::theme::pixel_text(ui.painter().layout_no_wrap(text.into(), font, ink));
    let size = run.size();
    let p = side.anchor_size(point, size).min.floor();
    ui.painter().galley(p, run, ink);
    Rect::from_min_size(p, size)
}

enum Phase {
    Setup,
    Running { token: u64, control: Arc<Control> },
    Finished(Done),
    Error(String),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    From,
    Till,
}
impl End {
    fn get(self, options: &Options) -> Option<i64> {
        match self {
            Self::From => options.from,
            Self::Till => options.till,
        }
    }
    fn set(self, options: &mut Options, t: Option<i64>) {
        match self {
            Self::From => {
                options.from = t.map(|t| options.till.filter(|&b| b <= t).map_or(t, |b| b - 600))
            }
            Self::Till => {
                options.till = t.map(|t| options.from.filter(|&a| a >= t).map_or(t, |a| a + 600))
            }
        }
    }
    fn local(self, options: &Options) -> Option<DateTime<Local>> {
        DateTime::from_timestamp(self.get(options)?, 0).map(|t| t.with_timezone(&Local))
    }
}

enum Popup {
    Format(Format),
    Date(calendar::Calendar),
    Time {
        end: End,
        day: NaiveDate,
        parts: [String; 2],
    },
    Stop,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Wait,
    Close,
    Start,
    Choose,
    Reveal,
    Stop,
}

pub(crate) struct Panel {
    dialog: Dialog,
    options: Options,
    phase: Phase,
    popup: Option<Popup>,
    initial: Option<Pos2>,
    visible: bool,
    stopping: bool,
    raise: bool,
    picker: Option<mpsc::Receiver<Option<PathBuf>>>,
    preferences: Option<PathBuf>,
    dirty: bool,
}

fn binding(account: i64) -> String {
    format!("RAyugram::chat-export:v1:{account}")
}
fn load(path: &Path, account: i64) -> Option<Options> {
    let bytes = protected::small_file(path, 65536).ok()?;
    let plain = protected::open(binding(account).as_bytes(), &bytes).ok()?;
    let mut options: Options = serde_json::from_slice(&plain).ok()?;
    if !options.folder.is_absolute() {
        options.folder = Options::default().folder;
    }
    options.size = options.size.min(99);
    options.from = None;
    options.till = None;
    Some(options)
}

impl Drop for Panel {
    fn drop(&mut self) {
        if let Phase::Running { control, .. } = &self.phase {
            control.cancel();
        }
        self.persist();
    }
}

impl Panel {
    fn new(dialog: Dialog, preferences: Option<PathBuf>, initial: Option<Pos2>) -> Self {
        let options = preferences
            .as_deref()
            .and_then(|p| load(p, dialog.account))
            .unwrap_or_default();
        Self {
            dialog,
            options,
            preferences,
            initial,
            phase: Phase::Setup,
            popup: None,
            picker: None,
            visible: true,
            stopping: false,
            raise: true,
            dirty: false,
        }
    }
    fn persist(&mut self) {
        if !self.dirty {
            return;
        }
        let Some(path) = self.preferences.as_ref() else {
            return;
        };
        let mut options = self.options.clone();
        if options.folder == Options::default().folder {
            options.folder.clear();
        }
        // Date limits belong to the conversation that opened this panel.
        options.from = None;
        options.till = None;
        if let Ok(bytes) = serde_json::to_vec(&options)
            && let Ok(bundle) = protected::seal(binding(self.dialog.account).as_bytes(), &bytes)
            && write_atomic(path, &bundle).is_ok()
        {
            self.dirty = false;
        }
    }
    pub(super) fn awaits(&self, chat: i64, id: u64) -> bool {
        self.dialog.chat == chat && matches!(self.phase,Phase::Running{token,..} if token==id)
    }
    fn choose(&mut self, ctx: &egui::Context) {
        let (send, receive) = mpsc::channel();
        self.picker = Some(receive);
        let ctx = ctx.clone();
        let initial = self.options.folder.clone();
        std::thread::spawn(move || {
            let path = rfd::FileDialog::new()
                .set_title("Выберите путь для экспорта")
                .set_directory(initial)
                .pick_folder();
            let _ = send.send(path);
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        });
    }
    fn poll(&mut self) {
        let Some(picker) = &self.picker else {
            return;
        };
        match picker.try_recv() {
            Ok(Some(path)) => {
                self.options.folder = path;
                self.dirty = true;
            }
            Err(mpsc::TryRecvError::Empty) => return,
            _ => {}
        }
        self.picker = None;
        self.raise = true;
    }
    fn start(&mut self, app: &mut RAyugramApp) {
        let chat = self.dialog.chat;
        if app.worker.is_none()
            || !self
                .dialog
                .matches(app.account.id, app.auth_generation, chat)
            || app.signing_out
            || app.passcode.locked()
            || app.ayu.streamer_mode
        {
            self.phase = Phase::Error("Проверьте подключение к Telegram.".into());
            return;
        }
        if !app
            .chats
            .iter()
            .chain(&app.archived_chats)
            .find(|c| c.id == chat)
            .is_some_and(|c| can_export(app, c))
        {
            self.phase = Phase::Error("Нет доступа к экспорту истории чата.".into());
            return;
        }
        self.persist();
        let token = app.next_request_id();
        let control = Arc::new(Control::default());
        self.phase = Phase::Running {
            token,
            control: control.clone(),
        };
        let request = Command::HistoryMenu {
            chat,
            token,
            request: Request::Export(Box::new(Job {
                dialog: self.dialog.clone(),
                options: self.options.clone(),
                control,
            })),
        };
        if !app
            .worker
            .as_ref()
            .is_some_and(|worker| worker.try_send(request))
        {
            self.phase = Phase::Error(
                "Не удалось запустить экспорт. Проверьте подключение к Telegram.".into(),
            );
        }
    }
    fn title(&self) -> String {
        match &self.phase {
            Phase::Setup if self.dialog.topic.is_some() => {
                tr("lng_export_header_topic", "Настройки экспорта темы")
            }
            Phase::Setup => tr("lng_export_header_chats", "Настройки экспорта"),
            Phase::Error(_) => tr("lng_export_title", "Экспорт данных Telegram"),
            _ => tr("lng_export_progress_title", "Экспорт данных"),
        }
        .into_owned()
    }
    fn cancel(&mut self) {
        if let Phase::Running { control, .. } = &self.phase {
            self.stopping = true;
            control.cancel();
            self.visible = false;
        }
    }
    fn action(&mut self, app: &mut RAyugramApp, ctx: &egui::Context, action: Action) -> bool {
        match action {
            Action::Close => {
                if !matches!(self.phase, Phase::Running { .. }) {
                    return false;
                }
                self.visible = false;
            }
            Action::Start => self.start(app),
            Action::Stop => self.cancel(),
            Action::Choose => self.choose(ctx),
            Action::Reveal => {
                if let Phase::Finished(done) = &self.phase {
                    let file = done.path.join(if self.options.format == Format::Json {
                        "result.json"
                    } else {
                        "messages.html"
                    });
                    #[cfg(windows)]
                    std::thread::spawn(move || {
                        let _ = crate::storage::downloads::opener::reveal_file(&file);
                    });
                    #[cfg(not(windows))]
                    {
                        #[cfg(target_os = "macos")]
                        let _ = std::process::Command::new("open")
                            .arg("-R")
                            .arg(file)
                            .spawn();
                        #[cfg(not(target_os = "macos"))]
                        let _ = std::process::Command::new("xdg-open")
                            .arg(&done.path)
                            .spawn();
                    }
                    return false;
                }
            }
            Action::Wait => {}
        }
        true
    }

    fn contents(&mut self, ui: &mut Ui, rect: Rect) -> Action {
        let closed = ui.input(|i| i.viewport().close_requested());
        if closed {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        let escape = !egui::Popup::is_any_open(ui.ctx())
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        ui.painter().rect_filled(rect, 6., color("boxBg"));
        let header = Rect::from_min_size(rect.min, vec2(rect.width(), 61.));
        let grab = ui.interact(
            Rect::from_min_max(rect.min, header.max - vec2(54., 0.)),
            ui.scope_id().with("move"),
            Sense::drag(),
        );
        if grab.drag_started_by(egui::PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        label(
            ui,
            rect.min + vec2(22., 29.),
            Align2::LEFT_CENTER,
            self.title(),
            semibold(18.),
            color("boxTitleFg"),
        );
        let close = crate::ui::settings_privacy::security::form::close_button(
            ui,
            header.translate(vec2(-6., 5.)),
        );
        if self.picker.is_none() && (closed || close) {
            self.popup = None;
            return Action::Close;
        }
        if escape && self.picker.is_none() {
            if let Some(Popup::Date(calendar)) = &mut self.popup
                && calendar.back()
            {
                return Action::Wait;
            }
            return if self.popup.take().is_some() {
                Action::Wait
            } else {
                Action::Close
            };
        }
        let mut content = ui.new_child(egui::UiBuilder::new().id_salt("body").max_rect(rect));
        if self.popup.is_some() || self.picker.is_some() {
            content.disable();
            content.set_opacity(1.);
        }
        let event = match &self.phase {
            Phase::Setup => controls::settings(
                &mut content,
                rect,
                &mut self.options,
                &mut self.popup,
                &mut self.dirty,
            ),
            Phase::Running { control, .. } => {
                let progress = control.snapshot();
                let stop = controls::progress(&mut content, rect, &self.dialog.title, &progress);
                if stop {
                    self.popup = Some(Popup::Stop);
                }
                Action::Wait
            }
            Phase::Finished(done) => controls::finished(&mut content, rect, done),
            Phase::Error(error) => controls::error(&mut content, rect, error),
        };
        if self.popup.is_some() {
            return controls::popup(ui, rect, self);
        }
        event
    }
}

pub(super) fn open(app: &mut RAyugramApp, chat: &Chat, ctx: &egui::Context) {
    if let Some(panel) = &mut app.export_panel {
        panel.visible = true;
        panel.raise = true;
    } else {
        let account = app.account.id;
        let title = app.chat_display_title(chat).to_owned();
        let dialog = Dialog::new(
            account,
            app.auth_generation,
            chat,
            title,
            app.forum.topic_id(chat.id),
        );
        let prefs = app
            .paths
            .as_ref()
            .map(|p| p.session.with_file_name(format!("export-{account}.bin")));
        let parent = ctx.input(|i| i.viewport().inner_rect.or(i.viewport().outer_rect));
        #[cfg(windows)]
        let work = crate::ui::window::work_area(ctx);
        #[cfg(not(windows))]
        let work = None;
        let position = parent.map(|parent| initial_position(parent, work));
        app.export_panel = Some(Box::new(Panel::new(dialog, prefs, position)));
    }
    ctx.request_repaint_of(egui::ViewportId::ROOT);
}

pub(super) fn receive(app: &mut RAyugramApp, result: Result<Reply, String>) {
    let Some(panel) = &mut app.export_panel else {
        return;
    };
    if !panel
        .dialog
        .matches(app.account.id, app.auth_generation, panel.dialog.chat)
        || panel.stopping && result.is_err()
    {
        app.export_panel = None;
        return;
    }
    panel.phase = match result {
        Ok(Reply::Exported(done)) => Phase::Finished(done),
        Err(error) => Phase::Error(error),
        _ => return,
    };
    panel.popup = None;
    panel.visible = true;
    panel.raise = true;
}

pub(crate) fn show(root: &Ui, app: &mut RAyugramApp) {
    let Some(mut panel) = app.export_panel.take() else {
        return;
    };
    if !panel
        .dialog
        .matches(app.account.id, app.auth_generation, panel.dialog.chat)
        || app.ayu.streamer_mode
        || app.passcode.locked()
        || app.signing_out
    {
        return;
    }
    if matches!(panel.phase, Phase::Running { .. })
        && app.worker.as_ref().is_none_or(|w| w.is_finished())
    {
        if panel.stopping {
            return;
        }
        panel.phase = Phase::Error("Соединение прервано. Повторите экспорт.".into());
        panel.popup = None;
        panel.visible = true;
        panel.raise = true;
    }
    if !panel.visible {
        app.export_panel = Some(panel);
        return;
    }
    panel.poll();
    let ctx = root.ctx();
    let mut builder = egui::ViewportBuilder::default()
        .with_title(panel.title())
        .with_decorations(false)
        .with_resizable(false)
        .with_taskbar(false)
        .with_transparent(true)
        .with_inner_size(OUTER);
    if let Some(position) = panel.initial {
        builder = builder.with_position(position);
    }
    let id =
        egui::ViewportId::from_hash_of(("export-history", panel.dialog.account, panel.dialog.chat));
    let mut action = Action::Wait;
    ctx.show_viewport_immediate(id, builder, |ui, _| {
        if std::mem::take(&mut panel.raise) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        let rect = Rect::from_min_size(ui.ctx().content_rect().min + INSET, SIZE);
        let shadow = egui::Shadow {
            offset: [0, 1],
            blur: INSET.x as u8,
            spread: 0,
            color: egui::Color32::from_black_alpha(65),
        };
        ui.painter().add(shadow.as_shape(rect, 6.));
        action = panel.contents(ui, rect);
    });
    if matches!(panel.phase, Phase::Running { .. }) {
        ctx.request_repaint_after(Duration::from_millis(160));
    }
    if panel.action(app, ctx, action) {
        app.export_panel = Some(panel);
    }
}

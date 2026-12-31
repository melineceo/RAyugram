//! AyuGram ShowReportFlowBox. Options are opaque Telegram bytes, not local reasons.
use super::{
    history_menu::{footer, reason, text_layout},
    settings_store::business::header,
    theme::{color, semibold},
};
use crate::{
    app::RAyugramApp as App,
    telegram::{Command, store_settings::bot_payments::label},
};
use eframe::egui::{self, Rect, Vec2};
use grammers_tl_types::enums::{MessageReportOption, ReportResult};
use std::time::{Duration, Instant};

#[derive(Default, Clone)]
struct Input {
    option: Vec<u8>,
    title: String,
    comment: String,
}
struct Step {
    result: ReportResult,
    title: String,
    comment: String,
    focus: bool,
    invalid: bool,
}
impl Report {
    pub(crate) fn awaiting(&self, token:u64) -> bool { self.pending==Some(token) }
}

pub(crate) struct Report {
    key: egui::Id,
    chat: i64,
    messages: Vec<i32>,
    story_session: Option<(i64, u64)>,
    pending: Option<u64>,
    input: Input,
    pages: Vec<Step>,
    selecting: bool,
    art: header::State,
    notice: Option<(String, Instant)>,
}
fn tr(key: &str, fallback: &str) -> String {
    label(key, 0, fallback, &[])
}

impl Report {
    pub(super) fn new(chat: i64, messages: Vec<i32>, token: u64) -> Self {
        Self {
            key: egui::Id::unique(("report-selected", token)),
            chat,
            messages,
            story_session: None,
            pending: Some(token),
            input: Input::default(),
            pages: vec![],
            selecting: false,
            art: Default::default(),
            notice: None,
        }
    }
    pub(super) fn start(app: &mut App, chat: i64, messages: Vec<i32>) -> Option<Self> {
        app.worker.as_ref()?;
        let token = app.next_request_id();
        let report = Self::new(chat, messages, token);
        app.send(report.command(token));
        Some(report)
    }
    pub(super) fn story(app: &mut App, chat: i64, story: i32) -> Option<Self> {
        app.worker.as_ref()?;
        if story <= 0 || chat == app.account.id { return None; }
        let token = app.next_request_id();
        let mut report = Self::new(chat, vec![story], token);
        report.story_session = Some((app.account.id, app.auth_generation));
        app.send(report.command(token));
        Some(report)
    }

    fn command(&self, token: u64) -> Command {
        Command::ReportMessage {
            chat: self.chat,
            messages: self.messages.clone(),
            story_session: self.story_session,
            token,
            option: self.input.option.clone(),
            comment: self.input.comment.clone(),
        }
    }
    fn send(&mut self, app: &mut App, input: Input) {
        if self.pending.is_some() {
            return;
        }
        let token = app.next_request_id();
        self.pending = Some(token);
        self.input = input;
        self.notice = None;
        app.send(self.command(token));
    }
    fn accept(&mut self, result: Result<ReportResult, String>) {
        self.pending = None;
        match result {
            Ok(ReportResult::Reported) => {
                self.pages.clear();
                self.notice = Some((
                    tr("lng_report_thanks", "Спасибо за Вашу жалобу!"),
                    Instant::now(),
                ));
            }
            Ok(stage) => {
                let title = match &stage {
                    ReportResult::ChooseOption(p) if !p.title.is_empty() => p.title.clone(),
                    _ => self.input.title.clone(),
                };
                self.pages.push(Step {
                    result: stage,
                    title,
                    comment: String::new(),
                    focus: true,
                    invalid: false,
                });
            }
            Err(e) if e == "MESSAGE_ID_REQUIRED" && self.messages.is_empty() => {
                self.selecting = true;
            }
            Err(e) => self.notice = Some((e, Instant::now())),
        }
    }
    #[cfg(windows)]
    pub(super) fn has_dialog(&self) -> bool {
        !self.pages.is_empty()
    }

    pub(super) fn selecting(&self, chat: i64) -> bool {
        self.selecting && self.chat == chat
    }
    fn comment(&mut self) -> Option<Input> {
        let page = self.pages.last_mut()?;
        let ReportResult::AddComment(step) = &page.result else {
            return None;
        };
        if self.pending.is_some() {
            return None;
        }
        if !step.optional && page.comment.trim().is_empty() {
            page.invalid = true;
            page.focus = true;
            return None;
        }
        Some(Input {
            title: page.title.clone(),
            option: step.option.clone(),
            comment: page.comment.chars().take(512).collect(),
        })
    }
    fn back(&mut self) {
        self.pages.pop();
        if let Some(page) = self.pages.last_mut() {
            page.focus = true;
        }
    }
    fn draw(&mut self, ui: &mut egui::Ui, height: f32) -> Action {
        let pending = self.pending.is_some();
        let back = self.pages.len() > 1 && !pending;
        let page = self.pages.last_mut().unwrap();
        let fg = color("boxTitleFg");
        let title = text_layout(
            ui,
            &page.title,
            semibold(16.),
            fg,
            ui.available_width() - 48.,
            22.,
        );
        let (heading, _) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), (26. + title.size().y).max(48.)),
            egui::Sense::hover(),
        );
        ui.painter()
            .galley(heading.min + Vec2::new(24., 13.), title, fg);
        let mut action = Action::Stay;
        let mut submit = false;
        let details = matches!(page.result, ReportResult::AddComment(_));
        let scroll = egui::ScrollArea::vertical()
            .id_salt(("report", page.title.as_str(), details))
            .max_height((height - heading.height() - 74.).clamp(34., 492.))
            .auto_shrink([false, true]);
        scroll.show(ui, |ui| match &page.result {
            ReportResult::ChooseOption(stage) => {
                for MessageReportOption::Option(option) in &stage.options {
                    if reason(ui, &option.text, !pending).clicked() {
                        action = Action::Send(Input {
                            option: option.option.clone(),
                            title: option.text.clone(),
                            comment: String::new(),
                        });
                    }
                }
            }
            ReportResult::AddComment(stage) => {
                let optional = stage.optional;
                let (area, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 120.),
                    egui::Sense::hover(),
                );
                header::paint(
                    ui,
                    &mut self.art,
                    header::Art::ReportDetails,
                    Rect::from_center_size(area.center(), Vec2::splat(120.)),
                );
                submit = comment_field(ui, page, optional, pending);
            }
            ReportResult::Reported => unreachable!(),
        });
        let text = if details {
            tr("lng_report_button", "Пожаловаться")
        } else {
            "Закрыть".into()
        };
        let (ok, _, previous) = footer(ui, &text, false, false, back, !pending || !details);
        if previous {
            return Action::Back;
        }
        if (ok || submit) && !details {
            return Action::Close;
        }
        if (ok || submit)
            && let Some(input) = self.comment()
        {
            return Action::Send(input);
        }
        action
    }
}

fn comment_field(ui: &mut egui::Ui, page: &mut Step, optional: bool, pending: bool) -> bool {
    let hint = if optional {
        tr("lng_report_details_optional", "Комментарий (необязательно)")
    } else {
        tr("lng_report_details_non_optional", "Добавьте комментарий")
    };
    let submit = egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(24, 16))
        .show(ui, |ui| {
            let response = ui.add_enabled(
                !pending,
                egui::TextEdit::multiline(&mut page.comment)
                    .hint_text(hint)
                    .font(egui::FontId::proportional(14.))
                    .frame(egui::Frame::NONE)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .char_limit(512),
            );
            if page.focus && !pending {
                response.request_focus();
                page.focus = false;
            }
            if response.changed() {
                page.invalid = false;
            }
            let active = response.has_focus();
            let ink = if page.invalid {
                "attentionButtonFg"
            } else if active {
                "windowActiveTextFg"
            } else {
                "windowSubTextFg"
            };
            ui.painter().hline(
                response.rect.x_range(),
                response.rect.bottom() + 2.,
                egui::Stroke::new(if active { 2. } else { 1. }, color(ink)),
            );
            active && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter))
        })
        .inner;
    egui::Frame::new()
        .fill(color("boxDividerBg"))
        .inner_margin(egui::Margin::symmetric(22, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let about = tr(
                "lng_report_details_message_about",
                "Ваш комментарий поможет модераторам Telegram рассмотреть жалобу.",
            );
            ui.label(
                egui::RichText::new(about)
                    .size(13.)
                    .color(color("windowSubTextFg")),
            );
        });
    submit
}

enum Action {
    Stay,
    Back,
    Close,
    Send(Input),
}

pub(crate) fn receive(app: &mut App, token: u64, result: Result<ReportResult, String>) {
    if let Some(report) = app.story_view.report.as_mut().filter(|r| r.awaiting(token)) {
        report.accept(result);
        return;
    }
    if let Some(report) = app.channel_settings.archive_report().filter(|r| r.awaiting(token)) {
        report.accept(result);
        return;
    }
    let reports = app
        .message_report
        .iter_mut()
        .chain(app.extras.apps.iter_mut().filter_map(|a| a.report.as_mut()));
    if let Some(report) = reports.into_iter().find(|r| r.pending == Some(token)) {
        report.accept(result);
    }
}
pub(super) fn open(app: &mut App, chat: i64, messages: Vec<i32>) {
    if !messages.is_empty() && messages.iter().all(|id| *id > 0) && app.selected_chat == Some(chat)
    {
        app.message_report = Report::start(app, chat, messages);
    }
}
pub(super) fn open_peer(app: &mut App, chat: i64) {
    app.message_report = Report::start(app, chat, vec![]);
}

pub(super) fn show(root: &egui::Ui, app: &mut App) {
    let mut slot = app.message_report.take();
    let _ = panel(root, app, &mut slot, super::window::body_rect(root));
    app.message_report = slot;
}
pub(super) fn panel(
    root: &egui::Ui,
    app: &mut App,
    slot: &mut Option<Report>,
    body: Rect,
) -> Option<Rect> {
    let report = slot.as_mut()?;
    let mut toast = None;
    let ctx = root.ctx();
    if report.selecting {
        app.peer_info = Default::default();
        if ctx.viewport_id() != egui::ViewportId::ROOT {
            app.select_chat(report.chat);
            app.message_report = slot.take();
            ctx.request_repaint_of(egui::ViewportId::ROOT);
            return toast;
        }
        if app.selected_chat != Some(report.chat) {
            app.select_chat(report.chat);
        }
        return toast;
    }
    if let Some((text, start)) = &report.notice {
        if start.elapsed() < Duration::from_secs(4) {
            let message = text_layout(
                root,
                text,
                egui::FontId::proportional(14.),
                egui::Color32::WHITE,
                (body.width() - 70.).min(320.),
                19.,
            );
            let rect = Rect::from_center_size(body.center(), message.size() + egui::vec2(36., 24.));
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::unique("report-toast"),
            ));
            toast = Some(rect);
            painter.rect_filled(rect, 8., egui::Color32::from_black_alpha(215));
            painter.galley(
                rect.min + egui::vec2(18., 12.),
                message,
                egui::Color32::WHITE,
            );
            ctx.request_repaint_after(Duration::from_secs(4).saturating_sub(start.elapsed()));
        } else {
            report.notice = None;
        }
    }
    if report.pages.is_empty() {
        if report.pending.is_none() && report.notice.is_none() {
            *slot = None;
        }
        return toast;
    }
    let id = egui::Id::unique(("report-flow", ctx.viewport_id(), report.pages.len()));
    let modal = egui::Modal::new(id)
        .area(egui::Modal::default_area(id).anchor(
            egui::Align2::CENTER_CENTER,
            body.center() - ctx.content_rect().center(),
        ))
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(ctx, |ui| {
            ui.set_width(320f32.min((body.width() - 20.).max(1.)));
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            report.draw(ui, body.height())
        });
    match modal.inner {
        Action::Stay if modal.should_close() => *slot = None,
        Action::Back => report.back(),
        Action::Close => *slot = None,
        Action::Send(input) => report.send(app, input),
        Action::Stay => {}
    }
    toast
}

type Selection = std::collections::BTreeSet<i32>;
pub(super) fn selection_header(ui: &mut egui::Ui, app: &mut App, chat: i64) -> bool {
    let Some(report) = app.message_report.as_ref().filter(|r| r.selecting(chat)) else {
        return false;
    };
    let mut cancel = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    egui::Panel::top(("report-header", chat))
        .exact_size(54.)
        .frame(egui::Frame::new().fill(color("windowBg")))
        .show(ui, |ui| {
            let r = ui.max_rect();
            ui.painter().text(
                r.left_center() + egui::vec2(17., 0.),
                egui::Align2::LEFT_CENTER,
                tr("lng_report_select_messages", "Выберите сообщения"),
                semibold(14.),
                color("windowBoldFg"),
            );
            cancel |= super::history_menu::footer_button(
                ui,
                r,
                r.right() - 6.,
                "Отмена",
                false,
                true,
                true,
            )
            .0;
        });
    if cancel {
        ui.data_mut(|d| d.remove::<Selection>(report.key));
        app.message_report = None;
    }
    true
}
pub(super) fn selection_bar(ui: &mut egui::Ui, app: &mut App, chat: i64) -> bool {
    let Some(report) = app.message_report.as_ref().filter(|r| r.selecting(chat)) else {
        return false;
    };
    let ids = ui
        .data(|d| d.get_temp::<Selection>(report.key))
        .unwrap_or_default();
    let valid = !ids.is_empty()
        && ids.iter().all(|id| {
            app.message(chat, *id)
                .is_some_and(|m| !m.outgoing && !m.local_deleted)
        });
    let title = if ids.is_empty() {
        tr("lng_report_messages_none", "Выберите сообщения")
    } else {
        label(
            "lng_report_messages_count",
            ids.len() as i64,
            "Пожаловаться ({count})",
            &[],
        )
    };
    let clicked = egui::Panel::bottom(("report-submit", chat))
        .exact_size(46.)
        .frame(egui::Frame::new().fill(color("windowBg")))
        .show(ui, |ui| {
            let r = ui.max_rect();
            let resp = ui.interact(
                r,
                ui.scope_id().with("submit"),
                if valid {
                    egui::Sense::click()
                } else {
                    egui::Sense::hover()
                },
            );
            if valid && resp.hovered() {
                ui.painter().rect_filled(r, 0., color("windowBgOver"));
            }
            ui.painter().text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                title.to_uppercase(),
                semibold(14.),
                color(if valid {
                    "windowActiveTextFg"
                } else {
                    "windowSubTextFg"
                }),
            );
            resp.clicked()
        })
        .inner;
    if clicked
        && valid
        && let Some(mut report) = app.message_report.take()
    {
        ui.data_mut(|d| d.remove::<Selection>(report.key));
        report.messages = ids.into_iter().collect();
        report.selecting = false;
        report.send(app, report.input.clone());
        app.message_report = Some(report);
    }
    true
}
pub(super) fn select(
    response: &egui::Response,
    app: &App,
    chat: i64,
    message: &crate::model::Message,
) -> bool {
    let Some(r) = app.message_report.as_ref().filter(|r| r.selecting(chat)) else {
        return false;
    };
    if message.id <= 0 || message.outgoing || message.local_deleted {
        return true;
    }
    let clicked = response.container_clicked();
    let selected = response.ctx.data_mut(|d| {
        let ids = d.get_temp_mut_or_default::<Selection>(r.key);
        if clicked && !ids.remove(&message.id) && ids.len() < 100 {
            ids.insert(message.id);
        }
        ids.contains(&message.id)
    });
    if selected {
        response.ctx.layer_painter(response.layer_id).rect_filled(
            response.rect,
            8.,
            color("windowBgActive").gamma_multiply(0.28),
        );
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_tl_types::types;
    #[test]
    fn story_report_keeps_session_and_reason_separate_from_message_ids() {
        let mut report = Report::new(-1000000000015, vec![73], 8);
        assert!(matches!(report.command(8), Command::ReportMessage { story_session: None, .. }));
        report.story_session = Some((19,7));
        report.input.option = vec![0,255];
        assert!(matches!(report.command(9), Command::ReportMessage {
            chat:-1000000000015, story_session:Some((19,7)), messages, option, token:9, ..
        } if messages == vec![73] && option == vec![0,255]));
    }

    fn choices() -> ReportResult {
        types::ReportResultChooseOption {
            title: "Причина".into(),
            options: vec![
                types::MessageReportOption {
                    text: "Другое".into(),
                    option: vec![0, 255, 42],
                }
                .into(),
            ],
        }
        .into()
    }
    fn details(optional: bool) -> ReportResult {
        types::ReportResultAddComment {
            optional,
            option: vec![0, 255, 6],
        }
        .into()
    }
    #[test]
    fn reasons_wrap_at_the_same_width_as_the_desktop_box() {
        let ctx = egui::Context::default();
        crate::ui::install_theme(&ctx);
        let mut output = ctx.run_ui(Default::default(), |ui| {
            ui.set_width(320.);
            for (label, height) in [
                ("Жестокое обращение с детьми", 33.),
                ("Не нарушает закон, но надо удалить", 52.),
            ] {
                assert_eq!(reason(ui, label, true).rect.height(), height, "{label}");
            }
        });
        output.textures_delta.clear();
    }

    #[test]
    fn nested_reasons_keep_opaque_ids_and_comment_limits() {
        let mut report = Report::new(42, vec![8], 57);
        report.accept(Ok(choices()));
        report.input.title = "Другое".into();
        report.accept(Ok(details(false)));
        assert_eq!(report.pages[1].title, "Другое");
        assert!(report.comment().is_none());
        assert!(report.pages[1].invalid);
        report.pages[1].comment = "я".repeat(600);
        let comment = report.comment().unwrap();
        assert_eq!(comment.option, [0, 255, 6]);
        assert_eq!(comment.comment.chars().count(), 512);
        report.back();
        assert_eq!(report.pages[0].title, "Причина");
        report.accept(Ok(details(true)));
        assert!(report.comment().unwrap().comment.is_empty());
    }
    #[test]
    fn stale_responses_cannot_close_another_report() {
        let ctx = egui::Context::default();
        let mut app = App::isolated(&ctx);
        app.message_report = Some(Report::new(42, vec![21], 123));
        crate::ui::extras::open_app(
            &mut app,
            crate::telegram::bots::WebApp {
                bot: 7,
                ..Default::default()
            },
            None,
            None,
        );
        app.extras.apps[0].report = Some(Report::new(7, vec![], 456));
        receive(&mut app, 456, Ok(choices()));
        receive(&mut app, 456, Ok(ReportResult::Reported));
        assert_eq!(app.extras.apps[0].report.as_ref().unwrap().pages.len(), 1);
        let r = app.message_report.as_ref().unwrap();
        assert_eq!(r.pending, Some(123));
        assert!(
            matches!(r.command(123),Command::ReportMessage{chat:42,messages,..} if messages==vec![21])
        );
        receive(&mut app, 123, Ok(ReportResult::Reported));
        assert!(app.message_report.as_ref().unwrap().notice.is_some());
    }
    #[test]
    fn required_messages_retry_preserves_exact_reason_and_text() {
        let mut r = Report::new(7, vec![], 12);
        r.input = Input {
            option: vec![255, 0],
            title: "Причина".into(),
            comment: "Текст".into(),
        };
        r.accept(Err("MESSAGE_ID_REQUIRED".into()));
        assert!(r.selecting(7));
        assert!(!r.selecting(42));
        r.messages = vec![80, 81];
        assert!(
            matches!(r.command(13),Command::ReportMessage{chat:7,messages,option,comment,..}
            if messages==vec![80,81]&&option==vec![255,0]&&comment=="Текст")
        );
    }
}

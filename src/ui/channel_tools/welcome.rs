//! Separate history and input, mirroring History::WelcomeMessagesWidget.
//! No template id, draft, reply, or pending upload belongs to the main chat.
use crate::{
    app::RAyugramApp as App,
    telegram::{
        Command, channel_settings as settings,
        channel_tools::{AdminAccess, Page as ToolPage, Request as ToolRequest},
        group_admin::{
            self,
            welcome::{File, Page, Request},
        },
        settings_security::labels::{counted, tr},
    },
    text::{composer::DraftEmoji, entities::TextWithEntities},
    ui::{
        appearance, assets, channel_settings,
        chats::{
            self,
            field::{FormInput, FormKind},
        },
        emoji_panel, rich_text,
        send_files::welcome::Attachment,
        theme::{color, semibold},
    },
};
use eframe::egui::{self, Align2, CursorIcon, FontId, Id, Rect, Sense, Vec2, pos2, vec2};
use grammers_tl_types::types::EphemeralMessage;
use std::{collections::BTreeSet, time::Instant};

mod compose;
mod history;
#[cfg(test)]
mod tests;

#[derive(Default)]
struct Draft {
    text: String,
    marks: DraftEmoji,
    input: FormInput,
}
impl Draft {
    fn outgoing(&mut self) -> TextWithEntities {
        self.marks.update(&self.text);
        self.marks.outgoing(self.text.trim())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operation {
    Load,
    Send,
    Edit,
    Remove,
}

pub(super) struct Screen {
    pub(super) chat: i64,
    account: (i64, u64),
    items: Vec<EphemeralMessage>,
    pending: Option<(u64, Operation)>,
    limit: Option<usize>,
    error: Option<String>,
    confirm: Option<Vec<i32>>,
    removing: Vec<i32>,
    selected: BTreeSet<i32>,
    draft: Draft,
    edit: Option<(i32, Draft)>,
    focus: bool,
    attachment: Attachment,
    scroll_bottom: bool,
    view: history::View,
    selector: emoji_panel::WindowState,
}

fn wrap(request: Request) -> ToolRequest {
    ToolRequest::Settings(
        settings::Request::Group(group_admin::Request::Welcome(request)),
        None,
    )
}
fn rich(item: &EphemeralMessage) -> TextWithEntities {
    crate::telegram::entities::from_tl(&item.message, item.entities.as_deref().unwrap_or_default())
}

impl Screen {
    pub(super) fn new(app: &mut App, chat: i64) -> Self {
        let mut s = Self {
            chat,
            account: (app.account.id, app.auth_generation),
            items: Vec::new(),
            pending: None,
            limit: None,
            error: None,
            confirm: None,
            removing: vec![],
            selected: BTreeSet::new(),
            draft: Draft::default(),
            edit: None,
            focus: true,
            attachment: Attachment::default(),
            scroll_bottom: true,
            view: Default::default(),
            selector: Default::default(),
        };
        s.send(app, Request::List);
        s
    }
    pub(super) fn matches(&self, app: &App, chat: i64) -> bool {
        self.chat == chat
            && self.account == (app.account.id, app.auth_generation)
            && !app.signing_out
    }
    pub(super) fn expects(&self, chat: i64, token: u64) -> bool {
        self.chat == chat
            && (self.pending.is_some_and(|p| p.0 == token) || self.view.expects(token))
    }
    fn at_limit(&self) -> bool {
        self.limit.is_some_and(|max| self.items.len() >= max)
    }
    fn send(&mut self, app: &mut App, request: Request) {
        if !self.matches(app, self.chat) || self.pending.is_some() {
            return;
        }
        let op = match &request {
            Request::List => Operation::Load,
            Request::Send { .. } if self.at_limit() || self.limit.is_none() => return,
            Request::Send { .. } => Operation::Send,
            Request::Edit { id, .. } | Request::Remove(id)
                if !self.items.iter().any(|m| m.id == *id) =>
            {
                return;
            }
            Request::Edit { .. } => Operation::Edit,
            Request::Clear | Request::Remove(_) => Operation::Remove,
        };
        if app.worker.is_none() {
            self.fail(app, op, "Нет соединения с Telegram".into());
            return;
        }
        let token = app.next_request_id();
        self.pending = Some((token, op));
        self.error = None;
        app.send(Command::ChannelTools {
            chat: self.chat,
            token,
            request: wrap(request),
        });
    }
    fn fail(&mut self, app: &mut App, op: Operation, error: String) {
        self.removing.clear();
        if op == Operation::Load {
            self.error = Some(error);
        } else {
            app.status_notice = Some((error, Instant::now()));
            self.focus = true;
        }
    }
    pub(super) fn receive(&mut self, app: &mut App, token: u64, result: Result<ToolPage, String>) {
        if self.view.expects(token) {
            self.view.receive(app, token, result);
            return;
        }
        let Some((_, op)) = self.pending.take_if(|p| p.0 == token) else {
            return;
        };
        match result {
            Ok(ToolPage::Settings(settings::Page::Group(group_admin::Page::Welcome(
                Page::List { items, limit },
            )))) if op == Operation::Load => {
                self.items = items;
                self.limit = Some(limit);
                self.selected
                    .retain(|id| self.items.iter().any(|m| m.id == *id));
                if self
                    .edit
                    .as_ref()
                    .is_some_and(|(id, _)| !self.items.iter().any(|m| m.id == *id))
                {
                    self.edit = None;
                }
                self.view.reset();
            }
            Ok(ToolPage::Settings(settings::Page::Group(group_admin::Page::Welcome(
                Page::Changed,
            )))) if op != Operation::Load => {
                if let Some(id) = self.removing.pop() {
                    self.send(app, Request::Remove(id));
                    return;
                }
                if op == Operation::Send {
                    self.draft = Draft::default();
                    self.scroll_bottom = true;
                }
                self.edit = None;
                self.selected.clear();
                self.focus = true;
                self.send(app, Request::List);
            }
            Err(error) => self.fail(app, op, error),
            _ => self.fail(app, op, "Не удалось загрузить приветствия.".into()),
        }
        app.context.request_repaint();
    }
    fn begin_edit(&mut self, id: i32) {
        if self.pending.is_some() || self.attachment.active() {
            return;
        }
        let Some(item) = self
            .items
            .iter()
            .find(|m| m.id == id && history::editable(m))
        else {
            return;
        };
        self.edit = Some((
            id,
            Draft {
                text: item.message.clone(),
                marks: DraftEmoji::from_rich(&rich(item)),
                input: Default::default(),
            },
        ));
        self.focus = true;
    }
    fn back(&mut self) -> bool {
        if !self.selected.is_empty() {
            self.selected.clear();
            false
        } else if self.edit.take().is_some() {
            self.focus = true;
            false
        } else {
            true
        }
    }
    fn blocked(&self, ui: &egui::Ui, app: &App) -> bool {
        self.confirm.is_some()
            || self.attachment.active()
            || crate::ui::media_view::is_modal(app)
            || self
                .edit
                .as_ref()
                .map_or(&self.draft, |e| &e.1)
                .input
                .active()
            || app.peer_info.chat.is_some()
            || app.show_settings
            || app.show_menu
            || app.channel_tools.admins.is_some()
            || ui.memory(|m| m.top_modal_layer().is_some())
            || egui::Popup::is_any_open(ui.ctx())
            || app.emoji_panel.manager.active()
    }
    fn header(&mut self, ui: &mut egui::Ui, app: &mut App) -> bool {
        let r = ui.available_rect_before_wrap();
        let id = ui.scope_id().with("welcome-bar");
        let y = r.center().y;
        let arrow =
            assets::load_adaptive_mask(ui.ctx(), "welcome-back", super::resource!("title_back"));
        let back = ui
            .interact(
                Rect::from_min_size(r.min, vec2(52., 54.)),
                id.with("back"),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        assets::paint_icon(
            ui.painter(),
            &arrow,
            Rect::from_center_size(pos2(r.left() + 27., y), Vec2::splat(16.)),
            color(if back.hovered() {
                "menuIconFgOver"
            } else {
                "menuIconFg"
            }),
        );
        let title = if self.selected.is_empty() {
            tr("lng_welcome_messages_title", "Приветствие").to_owned()
        } else {
            format!("Выбрано: {}", self.selected.len())
        };
        ui.painter().text(
            pos2(r.left() + 52., y),
            Align2::LEFT_CENTER,
            title,
            semibold(14.),
            color("windowFg"),
        );
        if back.clicked() {
            return self.back();
        }
        let slot = |x: f32| Rect::from_center_size(pos2(r.right() - x, y), vec2(40., 54.));
        if !self.selected.is_empty() {
            if super::toolbar_button(
                ui,
                slot(24.),
                "Удалить",
                "welcome-remove",
                super::resource!("menu/delete"),
            )
            .clicked()
            {
                self.confirm = Some(self.selected.iter().copied().collect());
            }
            if !app.ayu.streamer_mode
                && self
                    .items
                    .iter()
                    .filter(|m| self.selected.contains(&m.id))
                    .all(|m| !m.noforwards && !m.message.is_empty())
                && super::toolbar_button(
                    ui,
                    slot(64.),
                    "Копировать",
                    "welcome-copy",
                    super::resource!("menu/copy"),
                )
                .clicked()
            {
                ui.ctx().copy_text(
                    self.items
                        .iter()
                        .filter(|m| self.selected.contains(&m.id))
                        .map(|m| m.message.as_str())
                        .collect::<Vec<_>>()
                        .join("\n\n"),
                );
                self.selected.clear();
            }
            return false;
        }
        if app.ayu.quick_admin_shortcuts {
            let access = super::admin_access(app, self.chat);
            if access == AdminAccess::Log
                && chats::history_toolbar_button(
                    ui,
                    slot(60.),
                    "Недавние действия",
                    "welcome-log",
                    super::resource!("ayu/top_bar_recent_actions"),
                    vec2(4., 11.),
                )
                .clicked()
            {
                super::open(app, self.chat, super::Mode::Log);
            }
            if access != AdminAccess::None
                && chats::history_toolbar_button(
                    ui,
                    slot(if access == AdminAccess::Log {
                        100.
                    } else {
                        60.
                    }),
                    "Администраторы",
                    "welcome-admin",
                    super::resource!("ayu/top_bar_admins"),
                    vec2(4., 11.),
                )
                .clicked()
            {
                super::open(app, self.chat, super::Mode::Admins);
            }
        }
        let menu = chats::chat_menu_button(ui, slot(24.), id.with("more"));
        egui::Popup::menu(&menu)
            .align(egui::RectAlign::BOTTOM_END)
            .gap(0.)
            .frame(chats::popup_frame())
            .show(|ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                ui.set_width(156.);
                let trash = assets::load_adaptive_mask(
                    ui.ctx(),
                    "welcome-delete",
                    super::resource!("menu/delete"),
                );
                if chats::menu_row(
                    ui,
                    Some(&trash),
                    tr("lng_welcome_messages_delete_all", "Удалить все"),
                    color("attentionButtonFg"),
                )
                .clicked()
                {
                    self.confirm = Some(vec![]);
                    ui.close();
                }
            });
        false
    }
    pub(super) fn show(&mut self, ui: &mut egui::Ui, app: &mut App) -> bool {
        // WelcomeMessagesWidget sets commonTabbedPanel=false. Keep its
        // selection, search field and Escape handling separate from history.
        self.selector.exchange(&mut app.emoji_panel);
        let keep = self.show_owned(ui, app);
        self.selector.exchange(&mut app.emoji_panel);
        keep
    }
    fn show_owned(&mut self, ui: &mut egui::Ui, app: &mut App) -> bool {
        let blocked = self.blocked(ui, app);
        if !blocked && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            if app.emoji_panel.open
                && ui.memory(|m| m.focused().is_some_and(|id| id != self.field_id()))
            {
                ui.memory_mut(|m| m.request_focus(self.field_id()));
            } else if self.back() {
                return false;
            }
        }
        if !blocked
            && !self.selected.is_empty()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Delete))
        {
            self.confirm = Some(self.selected.iter().copied().collect());
        }
        let frame = egui::Frame::new().fill(color("windowBg"));
        if egui::Panel::top(("welcome-header", self.chat))
            .exact_size(54.)
            .frame(frame)
            .show(ui, |ui| self.header(ui, app))
            .inner
        {
            return false;
        }
        self.compose(ui, app);
        self.history(ui, app);
        true
    }
    pub(super) fn dialog(&mut self, root: &egui::Ui, app: &mut App) {
        if crate::ui::media_view::is_modal(app) {
            return;
        }
        if self.attachment.active() {
            if let Some(request) =
                self.attachment
                    .show(root, app, self.chat, &self.draft.text, &self.draft.marks)
            {
                self.send(app, request);
            }
            if !self.attachment.active() {
                self.focus = true
            }
            return;
        }
        if self
            .edit
            .as_mut()
            .map_or(&mut self.draft, |e| &mut e.1)
            .input
            .nested(root)
        {
            return;
        }
        let Some(ids) = &self.confirm else { return };
        let text = match ids.len() {
            0 => tr(
                "lng_welcome_messages_delete_all_sure",
                "Вы уверены, что хотите удалить все приветственные сообщения?",
            )
            .to_owned(),
            1 => "Удалить это сообщение?".to_owned(),
            n => counted(
                "lng_selected_delete_sure",
                n,
                [
                    "Удалить {count} сообщение?",
                    "Удалить {count} сообщения?",
                    "Удалить {count} сообщений?",
                ],
            ),
        };
        let mut cancel = false;
        let mut confirm = false;
        let modal =
            crate::ui::calls::join::dialog(root, "welcome-remove-confirm").show(root.ctx(), |ui| {
                ui.set_width(320.);
                ui.spacing_mut().item_spacing.y = 0.;
                let mut job = egui::text::LayoutJob::default();
                job.wrap.max_width = 272.;
                job.append(
                    &text,
                    0.,
                    egui::TextFormat {
                        font_id: FontId::proportional(14.),
                        line_height: Some(22.),
                        color: color("boxTextFg"),
                        ..Default::default()
                    },
                );
                let g = ui.painter().layout_job(job);
                let body = ui
                    .allocate_exact_size(vec2(320., g.size().y + 30.), Sense::hover())
                    .0;
                ui.painter()
                    .galley(body.min + vec2(24., 16.), g, color("boxTextFg"));
                let footer = ui.allocate_exact_size(vec2(320., 54.), Sense::hover()).0;
                let (pressed, left) = channel_settings::footer_button_style(
                    ui,
                    footer,
                    footer.right() - 10.,
                    "Удалить",
                    self.pending.is_none(),
                    true,
                );
                confirm = pressed;
                cancel =
                    channel_settings::modal_footer_button(ui, footer, left - 6., "Отмена", true).0;
            });
        if confirm {
            self.removing = self.confirm.take().unwrap_or_default();
            let request = self.removing.pop().map_or(Request::Clear, Request::Remove);
            self.send(app, request);
        } else if cancel || modal.should_close() {
            self.confirm = None;
            self.focus = true
        }
    }
}

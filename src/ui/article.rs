//! Separate article window, opened by the same shortcut in a history and in
//! scheduled messages. Geometry from iv/iv.style and iv_editor_window.cpp.
use crate::{
    app::{ComposeMode, RAyugramApp as App},
    model::Chat,
    telegram::{
        Command,
        article::{
            self, Block, BlockKind as D, Button, Destination, Field, File, Format, List, Page, byte,
        },
        attachments, reply,
        scheduled::{Date, Target},
    },
    ui::{
        assets,
        chats::scheduled,
        emoji_panel,
        forwarding::{Options, schedule},
        send_files,
        settings_store::business::picker as geo,
        theme::{color, semibold},
        window,
    },
};
use eframe::egui::{
    self, Align2, Color32, FontId, Key, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2,
};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;
mod body;
mod controls;
mod dialog;
mod document;
mod math;
mod menu;
#[cfg(test)]
mod tests;
use dialog::Dialog;
use document::{Caret, Document};
use menu::Menu;

#[derive(Default)]
pub(crate) struct State {
    windows: Vec<Editor>,
    // Unsaved rich blocks never become plain messages just because the user
    // dismissed a viewport. They remain local to this account and topic.
    drafts: Vec<(Source, Document)>,
}
#[derive(Clone, Debug, PartialEq)]
struct Source {
    author: Option<crate::telegram::channel_tools::send_as::Author>,
    target: Target,
    topic: Option<i32>,
    direct: Option<(i64, grammers_tl_types::enums::InputPeer)>,
    queue: bool,
    edit: Option<i32>,
    reply: Option<i32>,
    details: Option<reply::Details>,
    original: String,
    formatted: crate::text::entities::TextWithEntities,
}
fn available(app: &App, chat: i64) -> Option<&Chat> {
    app.chats
        .iter()
        .chain(&app.archived_chats)
        .find(|c| c.id == chat)
        .filter(|c| {
            app.can_publish(c)
                && (!c.direct_messages || app.direct_channel_admin(chat) == Some(true))
                && !c.community
        })
}
impl Source {
    fn current(app: &App) -> Option<Self> {
        let chat = app.selected_chat?;
        if app.account.id <= 0
            || !app.article_limits.enabled
            || app.signing_out
            || app.ayu.streamer_mode
            || app.voice.has_draft()
            || app.chat_search_active
            || app.sending.contains(&chat)
            || app.channel_tools.discussion.is_some()
            || !app.forum_writable(chat)
            || app.pending_schedule.is_some()
            || app.field_editor.active()
            || app.scheduled.editing()
            || send_files::restrictions(app, chat).other
        {
            return None;
        }
        available(app, chat)?;
        let target = Target {
            account: app.account.id,
            generation: app.auth_generation,
            chat,
        };
        let topic = app.composer_topic(chat);
        let queue = app.scheduled.active(chat);
        let direct = app.composer_direct(chat).ok()?;
        if direct.is_some() && (queue || topic.is_some()) {
            return None;
        }
        let (mut edit, mut reply) = (None, None);
        if let Some((id, m, mode)) = &app.compose_message
            && *id == chat
        {
            match mode {
                ComposeMode::Reply if m.id > 0 && !queue => reply = Some(m.id),
                ComposeMode::Edit if m.media.is_none() && !m.edit_forbidden && !m.local_deleted => {
                    if queue {
                        scheduled::article_date(app, chat, m.id)?;
                    }
                    if (m.id < 0) != queue || m.id == 0 {
                        return None;
                    }
                    edit = Some(m.id);
                }
                _ => return None,
            }
        }
        let original = app.composer_draft(chat).to_owned();
        let formatted = app
            .composer_emoji
            .get(&(chat, app.composer_format_topic(chat)))
            .map_or_else(
                || crate::text::composer::parse_outgoing(&original),
                |d| d.outgoing(&original),
            );
        if edit.is_none()
            && formatted.text.encode_utf16().count() > if app.account.premium { 8192 } else { 4096 }
        {
            return None;
        }
        Some(Self {
            target,
            topic,
            author: edit.is_none().then(|| crate::ui::channel_tools::send_as::author(app, chat)).flatten(),
            direct,
            queue,
            edit,
            reply,
            details: app.reply_details(chat, reply),
            original,
            formatted,
        })
    }
    fn same_session(&self, app: &App) -> bool {
        !app.signing_out
            && self.target.account == app.account.id
            && self.target.generation == app.auth_generation
    }
    fn same_thread(&self, s: &Self) -> bool {
        self.target == s.target
            && self.queue == s.queue
            && self.topic == s.topic
            && self.direct == s.direct
            && self.edit == s.edit
    }
    fn clear_unchanged(&self, app: &mut App) {
        if Self::current(app).as_ref() != Some(self) {
            return;
        }
        let chat = self.target.chat;
        app.set_composer_draft(chat, String::new());
        app.composer_emoji
            .remove(&(chat, app.composer_format_topic(chat)));
        if self.reply.is_some() || self.edit.is_some() {
            app.cancel_compose();
        }
    }
    fn options(&self, app: &App, opts: Options) -> Result<(bool, Option<Date>), String> {
        let chat = self.target.chat;
        if !self.same_session(app) || available(app, chat).is_none() || app.ayu.streamer_mode
            || (self.direct.is_some() != (app.direct_channel_admin(chat) == Some(true)))
        {
            return Err("Чат недоступен.".into());
        }
        if let Some(key) = self.edit {
            if self.queue {
                let d = scheduled::article_date(app, chat, key)
                    .ok_or("Сообщение изменено или удалено.")?;
                return Ok((d.silent, Some(d)));
            }
            let m = app.message(chat, key).ok_or("Сообщение удалено.")?;
            if m.edit_forbidden || m.local_deleted || m.media.is_some() {
                return Err("Сообщение недоступно для редактирования.".into());
            }
            return Ok((false, None));
        }
        let (silent, default) = send_files::options(app, chat, opts);
        // Never fall back to an immediate or ghost-mode send if the user
        // closed the schedule picker or switched to the main history.
        let at = if self.queue {
            Some(opts.schedule.ok_or("Выберите время отправки.")?)
        } else {
            default
        };
        let date = at.map(|at| Date {
            at,
            repeat: opts.repeat,
            silent,
        });
        if date.is_some_and(|d| !d.valid(chrono::Utc::now().timestamp())) {
            return Err("Выберите время отправки в будущем.".into());
        }
        Ok((silent, date))
    }
}

pub(in crate::ui) fn from_attachment_menu(app: &App, chat: i64) -> bool {
    app.selected_chat == Some(chat) && !app.scheduled.active(chat) && Source::current(app).is_some()
}

pub(in crate::ui) fn shortcut(app: &mut App) -> bool {
    let Some(source) = Source::current(app) else {
        return false;
    };
    if let Some(w) = app
        .articles
        .windows
        .iter_mut()
        .find(|w| w.source.same_thread(&source))
    {
        w.raise = true;
        return true;
    }
    let doc = app
        .articles
        .drafts
        .iter()
        .position(|(s, _)| s == &source)
        .map(|i| app.articles.drafts.remove(i).1)
        .unwrap_or_else(|| Document::new(Page::from_message(&source.formatted)));
    app.articles.windows.push(Editor::new(source, doc));
    true
}
#[derive(Default)]
struct Search {
    query: String,
    focus: bool,
    count: usize,
}
#[derive(Clone, Copy, PartialEq)]
enum End {
    Keep,
    Discard,
    Posted,
}
#[derive(Clone, Copy, PartialEq)]
enum Pending {
    Publish(bool),
    Generate,
}
struct Editor {
    source: Source,
    doc: Document,
    raise: bool,
    #[cfg(windows)]
    hwnd: isize,
    end: Option<End>,
    menu: Option<Menu>,
    dialog: Option<Dialog>,
    when: Option<schedule::When>,
    search: Option<Search>,
    emoji: bool,
    pending: Option<(Pending, oneshot::Receiver<article::Outcome>)>,
    files: Option<std::sync::mpsc::Receiver<Result<Vec<File>, String>>>,
    notice: Option<(String, Instant)>,
    map: Option<geo::Picker>,
    random: i64,
}
impl Editor {
    fn new(source: Source, mut doc: Document) -> Self {
        doc.focus = true;
        Self {
            source,
            doc,
            raise: true,
            #[cfg(windows)]
            hwnd: 0,
            end: None,
            menu: None,
            dialog: None,
            when: None,
            search: None,
            emoji: false,
            pending: None,
            files: None,
            notice: None,
            map: None,
            random: uuid::Uuid::new_v4().as_u64_pair().1 as i64,
        }
    }
    fn inform(&mut self, s: impl Into<String>) {
        self.notice = Some((s.into(), Instant::now()));
    }
    fn remember(self, app: &mut App) {
        if self.end != Some(End::Keep)
            || !self.source.same_session(app)
            || self.doc.page == Page::from_message(&self.source.formatted)
        {
            return;
        }
        let mut source = self.source;
        // If the ordinary composer still holds the same draft we can move a
        // lossless plain-text edit back, preserving emoji and entity ranges.
        if source.edit.is_none()
            && Source::current(app).as_ref() == Some(&source)
            && let Some(body) = self
                .doc
                .page
                .simple(if app.account.premium { 8192 } else { 4096 })
        {
            let chat = source.target.chat;
            app.set_composer_draft(chat, body.text.clone());
            app.composer_emoji.insert(
                (chat, app.composer_format_topic(chat)),
                crate::text::composer::DraftEmoji::from_rich(&body),
            );
            return;
        }
        if self.doc.page.empty() {
            return;
        }
        if let Some(c) = Source::current(app)
            && c.same_thread(&source)
            && c.formatted == source.formatted
        {
            source = c;
        }
        app.articles.drafts.retain(|(s, _)| s != &source);
        app.articles.drafts.push((source, self.doc));
    }
    fn request(&mut self, app: &mut App, kind: Pending, operation: article::Operation) {
        if self.pending.is_some() || !self.source.same_session(app) {
            return;
        }
        if app.worker.is_none() {
            self.inform("Нет соединения с Telegram.");
            return;
        }
        let (reply, rx) = oneshot::channel();
        app.send(Command::Article(article::Request {
            target: self.source.target,
            operation,
            reply,
        }));
        self.pending = Some((kind, rx));
    }
    fn schedule(&mut self, app: &App) {
        if self.source.edit.is_none() {
            self.when = Some(schedule::When::new(app, &[self.source.target.chat]));
        }
    }
    fn submit(&mut self, app: &mut App, opts: Options, plain: bool) {
        if self.pending.is_some() || self.files.is_some() {
            return;
        }
        if self.source.queue && self.source.edit.is_none() && opts.schedule.is_none() {
            self.schedule(app);
            return;
        }
        if self.doc.page.empty() {
            self.doc.focus = true;
            return;
        }
        let (silent, date) = match self.source.options(app, opts) {
            Ok(v) => v,
            Err(e) => {
                self.inform(e);
                return;
            }
        };
        if !plain
            && self
                .doc
                .page
                .simple(if app.account.premium { 8192 } else { 4096 })
                .is_none()
        {
            if !app.account.premium {
                if self.doc.page.flatten(4096).is_some() {
                    self.dialog = Some(Dialog::Premium(opts));
                } else {
                    self.inform("Для отправки статьи требуется Telegram Premium.");
                }
                return;
            }
            if let Err(e) = self.doc.page.validate(&app.article_limits) {
                self.inform(e);
                return;
            }
        }
        let chat = self.source.target.chat;
        let post = article::Post {
            author: self.source.author,
            page: self.doc.page.clone(),
            topic: self.source.topic,
            direct: self.source.direct.clone(),
            queue: self.source.queue,
            edit: self.source.edit.and_then(i32::checked_abs),
            reply_to: self.source.reply,
            details: self.source.details.clone(),
            premium: app.account.premium,
            restrictions: send_files::restrictions(app, chat),
            limits: app.article_limits.clone(),
            random: self.random,
            date,
            silent,
            plain,
        };
        self.request(
            app,
            Pending::Publish(date.is_some()),
            article::Operation::Post(Box::new(post)),
        );
    }
    fn poll(&mut self, app: &mut App, ctx: &egui::Context) {
        if let Some((kind, mut rx)) = self.pending.take() {
            match rx.try_recv() {
                Ok(Ok(article::ResultKind::Posted)) => {
                    if kind == Pending::Publish(true) {
                        scheduled::modified(app, self.source.target.chat);
                    }
                    self.source.clear_unchanged(app);
                    self.end = Some(End::Posted);
                }
                Ok(Ok(article::ResultKind::Generated(page))) => {
                    if let Some(Dialog::Generate { preview, .. }) = self.dialog.as_mut() {
                        *preview = Some(page);
                    }
                }
                Ok(Err(error)) => self.inform(error),
                Err(oneshot::error::TryRecvError::Closed) => {
                    self.inform("Соединение с Telegram прервано.")
                }
                Err(oneshot::error::TryRecvError::Empty) => self.pending = Some((kind, rx)),
            }
        }
        if let Some(files) = self.files.take() {
            match files.try_recv() {
                Ok(Ok(items)) => {
                    let restrictions = send_files::restrictions(app, self.source.target.chat);
                    if self.doc.page.files().count() + items.len() > app.article_limits.media {
                        self.inform(format!("Максимум вложений — {}.", app.article_limits.media));
                    } else if let Some(e) = items
                        .iter()
                        .find_map(|f| restrictions.permits(&f.item, f.way(), false).err())
                    {
                        self.inform(e);
                    } else {
                        for item in items {
                            self.doc.add(Block {
                                kind: D::Attachment(item),
                                ..Block::default()
                            });
                        }
                    }
                }
                Ok(Err(err)) => self.inform(err),
                Err(std::sync::mpsc::TryRecvError::Empty) => self.files = Some(files),
                Err(_) => self.inform("Не удалось открыть файл."),
            }
        }
        if self.files.is_some() || self.pending.is_some() {
            ctx.request_repaint_after(Duration::from_millis(65));
        }
    }
    fn pick_files(&mut self, app: &App, kind: menu::Attach) {
        if self.files.is_some() {
            return;
        }
        let premium = app.account.premium;
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let dialog = rfd::FileDialog::new().set_title("Выбор файлов");
            let dialog = match kind {
                menu::Attach::Photos => dialog.add_filter(
                    "Фото или видео",
                    &[
                        "jpg", "jpeg", "png", "webp", "gif", "mp4", "m4v", "mov", "webm", "mkv",
                    ],
                ),
                menu::Attach::Audio => dialog.add_filter(
                    "Аудиофайл",
                    &["mp3", "wav", "flac", "m4a", "ogg", "opus", "aac"],
                ),
                menu::Attach::File => dialog,
            }
            .add_filter("Все файлы", &["*"]);
            let result = dialog.pick_files().map_or_else(
                || Ok(vec![]),
                |paths| {
                    attachments::prepare(paths, premium).map(|files| {
                        files
                            .into_iter()
                            .map(|item| File {
                                item: std::sync::Arc::new(item),
                                spoiler: false,
                                as_file: kind == menu::Attach::File,
                            })
                            .collect()
                    })
                },
            );
            let _ = tx.send(result);
        });
        self.files = Some(rx);
    }
    fn close(&mut self, ctx: &egui::Context) {
        if matches!(self.pending, Some((Pending::Publish(_), _))) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            return;
        }
        self.end = Some(End::Keep);
    }
    fn client_frame(&mut self, ui: &mut Ui, app: &mut App) {
        // The custom caption consumes 24px but leaves max_rect unchanged.
        // Center modal boxes in the editor's client area below it.
        let mut body =
            ui.new_child(egui::UiBuilder::new().max_rect(ui.available_rect_before_wrap()));
        self.frame(&mut body, app);
    }
    fn frame(&mut self, ui: &mut Ui, app: &mut App) {
        let r = ui.available_rect_before_wrap();
        ui.painter().rect_filled(r, 0., color("windowBg"));
        if ui.input(|i| i.viewport().close_requested()) {
            self.close(ui.ctx());
            return;
        }
        let blocked = self.dialog.is_some()
            || self.map.is_some()
            || self.when.is_some()
            || self.pending.is_some()
            || self.files.is_some();
        if !blocked {
            self.keys(ui, app);
        }
        let mut surface = ui.new_child(egui::UiBuilder::new().max_rect(r));
        if blocked {
            surface.disable();
        }
        if self.emoji && r.width() < 670. {
            self.emoji = false;
        }
        let content = if self.emoji {
            Rect::from_min_max(r.min, r.max - vec2(308., 0.))
        } else {
            r
        };
        self.controls(&mut surface, app, content);
        self.body(
            &mut surface,
            app,
            Rect::from_min_max(
                content.min + vec2(0., if self.search.is_some() { 113. } else { 63. }),
                content.max - vec2(0., 62.),
            ),
        );
        if self.emoji {
            self.emoji_column(
                &mut surface,
                app,
                Rect::from_min_max(content.right_top(), r.max),
            );
        }
        self.show_menu(ui, app);
        self.dialogs(ui, app);
        if let Some((s, when)) = &self.notice {
            if when.elapsed() < Duration::from_secs(3) {
                let galley = ui.painter().layout(
                    s.clone(),
                    FontId::proportional(13.),
                    Color32::WHITE,
                    r.width() - 60.,
                );
                let box_r = Rect::from_center_size(r.center(), galley.size() + vec2(24., 16.));
                let painter = ui.ctx().layer_painter(egui::LayerId::new(
                    egui::Order::Tooltip,
                    ui.scope_id().with("article-notice"),
                ));
                painter.rect_filled(box_r, 8., Color32::from_black_alpha(198));
                painter.galley(box_r.min + vec2(12., 8.), galley, Color32::WHITE);
                ui.ctx().request_repaint_after(
                    Duration::from_secs(3) - when.elapsed().min(Duration::from_secs(3)),
                );
            } else {
                self.notice = None;
            }
        }
        if self.files.is_some() || self.pending.is_some() {
            ui.put(
                Rect::from_center_size(r.center(), Vec2::splat(32.)),
                egui::Spinner::new(),
            );
        }
    }
}

pub(crate) fn show(root: &Ui, app: &mut App) {
    if app.articles.windows.is_empty() {
        return;
    }
    let ctx = root.ctx();
    #[cfg(windows)]
    let parent = ctx
        .data(|d| {
            d.get_temp::<(usize, std::thread::ThreadId)>(egui::Id::unique("main-caption-window"))
        })
        .filter(|(_, t)| *t == std::thread::current().id())
        .map_or(0, |(h, _)| h as isize);
    let mut editors = std::mem::take(&mut app.articles.windows);
    for mut editor in editors.drain(..) {
        if !editor.source.same_session(app) {
            emoji_panel::close_article_picker(app, editor.random);
            continue;
        }
        editor.poll(app, ctx);
        if editor.end.is_some() {
            emoji_panel::close_article_picker(app, editor.random);
            editor.remember(app);
            continue;
        }
        let chat = editor.source.target.chat;
        let id = egui::ViewportId::from_hash_of((
            "article",
            app.account.id,
            chat,
            editor.source.queue,
            editor.source.topic,
            editor.source.direct.as_ref().map(|p| p.0),
            editor.source.edit,
        ));
        let title = if app.ayu.streamer_mode {
            "RAyugram".to_string()
        } else {
            let name = app
                .chats
                .iter()
                .chain(&app.archived_chats)
                .find(|c| c.id == chat)
                .map_or("", |c| app.chat_display_title(c));
            format!("Статья · {name}")
        };
        let native = app.settings.window_title.native_frame;
        #[cfg(windows)]
        let offset = window::child_height_adjustment(parent, native);
        #[cfg(not(windows))]
        let offset = 0.;
        let builder = egui::ViewportBuilder::default()
            .with_title(&title)
            .with_inner_size([462. + if editor.emoji { 308. } else { 0. }, 599. + offset])
            .with_min_inner_size([384., 480. + offset])
            .with_resizable(true);
        ctx.show_viewport_immediate(id, builder, |ui, class| {
            if std::mem::take(&mut editor.raise) {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            #[cfg(windows)]
            if parent != 0 && class != egui::ViewportClass::EmbeddedWindow {
                let taken = app
                    .articles
                    .windows
                    .iter()
                    .map(|w| w.hwnd)
                    .chain([parent])
                    .collect::<Vec<_>>();
                editor.hwnd =
                    window::show_chat_caption(ui, parent, editor.hwnd, &title, &taken, native);
            }
            editor.client_frame(ui, app);
        });
        if editor.end.is_some() {
            emoji_panel::close_article_picker(app, editor.random);
            editor.remember(app);
        } else {
            app.articles.windows.push(editor);
        }
    }
}

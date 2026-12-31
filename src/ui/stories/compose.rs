use super::{
    visuals::{Symbol, control},
    *,
};
use std::path::PathBuf;
type Key = (i64, i32);
#[derive(Default)]
pub(super) struct State {
    emoji: bool,
    category: usize,
    pub(super) forward: bool,
    picking: Option<Key>,
    file: Option<(Key, PathBuf, bool)>,
    capture: Option<crate::media::voice::Capture>,
    voice: Option<(Key, crate::media::voice::Recording)>,
}
impl State {
    pub(super) fn sent(&mut self, key: Key) {
        if self.file.as_ref().is_some_and(|v| v.0 == key) {
            self.file = None;
        }
        if self.voice.as_ref().is_some_and(|v| v.0 == key) {
            self.voice = None;
        }
    }
    pub fn leave(&mut self) {
        self.emoji = false;
        self.forward = false;
        self.capture = None;
        self.picking = None;
        self.file = None;
        self.voice = None;
    }
    pub fn modal(&self) -> bool {
        self.emoji
            || self.forward
            || self.picking.is_some()
            || self.file.is_some()
            || self.voice.is_some()
    }
    pub fn escape(&mut self, ctx: &egui::Context) -> bool {
        if self.emoji
            || self.forward
            || self.file.is_some()
            || self.capture.is_some()
            || self.voice.is_some()
        {
            self.leave();
            true
        } else if ctx.memory(|m| m.has_focus(egui::Id::unique("story-reply-text"))) {
            ctx.memory_mut(|m| m.surrender_focus(egui::Id::unique("story-reply-text")));
            true
        } else {
            false
        }
    }
}
impl Viewer {
    pub fn picked_file(&mut self, peer: i64, id: i32, path: Option<PathBuf>) {
        let key = (peer, id);
        if self.composer.picking != Some(key) {
            return;
        }
        self.composer.picking = None;
        if self.queue.get(self.index) != Some(&key) {
            return;
        }
        self.composer.file = path.map(|p| {
            let photo = p.extension().and_then(|s| s.to_str()).is_some_and(|e| {
                matches!(
                    e.to_ascii_lowercase().as_str(),
                    "jpg" | "jpeg" | "png" | "webp"
                )
            });
            (key, p, photo)
        });
    }
}

pub(super) fn show(ui: &mut egui::Ui, app: &mut RAyugramApp, field: Rect, key: Key) -> bool {
    let (peer, id) = key;
    // A click dismissing the action list, viewer list or a modal must
    // never reach the heart, Send, record, share or download controls.
    let v = &app.story_view;
    let blocked = v.actions
        || v.audience.open
        || v.viewer_card
        || v.confirm_delete
        || v.report.is_some()
        || v.caption.full
        || v.composer.forward
        || v.composer.file.is_some()
        || v.composer.voice.is_some()
        || v.composer.picking.is_some();
    let mut footer = ui.new_child(egui::UiBuilder::new().id_salt("story-footer"));
    if blocked {
        footer.disable();
        footer.set_opacity(1.);
    }
    let ui = &mut footer;
    let Some(content) = &app.story_view.content else {
        return false;
    };
    let counts_only = content.channel || peer == 777000;
    let can_reply = content.can_reply;
    let liked = content.liked;
    let can_share = content.shareable().is_some();
    let own = peer == app.account.id;
    let sending = app.story_view.writing.contains_key(&key);
    let mut focus = false;
    let mut send = false;
    let mut attach = false;
    let mut like = false;
    let bg = super::super::theme::color("groupCallMembersBg");
    let text = super::super::theme::color("groupCallMembersFg");
    let mut corner = super::menu::position(ui, field);
    let size = egui::vec2(46., 54.);
    corner.x -= 46.;
    if can_share {
        if control(ui, corner, size, Symbol::Share, "Переслать историю") {
            app.story_view.composer.forward = true;
        }
        corner.x -= 46.;
    }
    if content.can_download && control(ui, corner, size, Symbol::Download, "Скачать") {
        super::save::begin(app, key, false);
    }
    if super::views::footer(ui, app, field, key) && !app.story_view.liking.contains_key(&key) {
        like = true;
    }
    if !own && !can_reply && !counts_only {
        let c = field.right_center() - egui::vec2(21., 0.);
        ui.painter().circle_filled(c, 21., bg);
        like = control(
            ui,
            c,
            Vec2::splat(42.),
            if liked { Symbol::Liked } else { Symbol::Like },
            "Реакция",
        ) && !app.story_view.liking.contains_key(&key);
    }
    let mut record_start = false;
    let mut record_finish = false;
    if can_reply && !own {
        let input = field;
        ui.painter().rect_filled(input, 21., bg);
        let on_left = egui::pos2(input.left() + 21., input.center().y);
        let on_right = egui::pos2(input.right() - 21., input.center().y);
        if let Some(c) = &app.story_view.composer.capture {
            ui.painter().text(
                input.center(),
                Align2::CENTER_CENTER,
                format!(
                    "Запись  {:02}:{:02}",
                    c.duration() as u32 / 60,
                    c.duration() as u32 % 60
                ),
                egui::FontId::proportional(14.),
                text,
            );
            if control(
                ui,
                on_left,
                Vec2::splat(36.),
                Symbol::Close,
                "Отменить запись",
            ) {
                app.story_view.composer.capture = None;
            }
            record_finish = control(
                ui,
                on_right,
                Vec2::splat(36.),
                Symbol::Send,
                "Завершить запись",
            );
            focus = true;
        } else {
            attach = control(
                ui,
                on_left,
                Vec2::splat(40.),
                Symbol::Attach,
                "Прикрепить файл",
            ) && !sending;
            let emoji = egui::pos2(on_right.x - 36., on_right.y);
            if control(ui, emoji, Vec2::splat(36.), Symbol::Emoji, "Эмодзи") {
                app.story_view.composer.emoji = !app.story_view.composer.emoji;
            }
            let heart = emoji - egui::vec2(36., 0.);
            like = control(
                ui,
                heart,
                Vec2::splat(36.),
                if liked { Symbol::Liked } else { Symbol::Like },
                if liked {
                    "Убрать реакцию"
                } else {
                    "Нравится"
                },
            ) && !app.story_view.liking.contains_key(&key);
            let draft = app.story_view.drafts.entry(key).or_default();
            let r = ui.put(
                Rect::from_min_max(
                    input.min + egui::vec2(42., 8.),
                    egui::pos2(heart.x - 18., input.bottom() - 5.),
                ),
                egui::TextEdit::singleline(draft)
                    .id(egui::Id::unique("story-reply-text"))
                    .frame(egui::Frame::NONE)
                    .hint_text(
                        egui::RichText::new("Ответить сообщением…")
                            .color(super::super::theme::color("groupCallMemberInactiveIcon")),
                    )
                    .text_color(text),
            );
            focus =
                r.has_focus() || r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if draft.trim().is_empty() {
                record_start = control(
                    ui,
                    on_right,
                    Vec2::splat(38.),
                    Symbol::Record,
                    "Записать голосовой ответ",
                ) && !sending;
            } else {
                send = !blocked
                    && !sending
                    && (control(
                        ui,
                        on_right,
                        Vec2::splat(38.),
                        Symbol::Send,
                        "Отправить ответ",
                    ) || (focus && ui.input(|i| i.key_pressed(egui::Key::Enter))));
            }
        }
    }
    if attach {
        app.story_view.composer.picking = Some(key);
        app.attach_story_reply(peer, id);
    }
    if record_start {
        match crate::media::voice::Capture::start(app.settings.audio.input.as_ref()) {
            Ok(c) => app.story_view.composer.capture = Some(c),
            Err(e) => app.story_view.write_error = Some((key, e.to_string())),
        }
    }
    if record_finish && let Some(c) = app.story_view.composer.capture.take() {
        match c.finish() {
            Ok(r) => app.story_view.composer.voice = Some((key, r)),
            Err(e) => app.story_view.write_error = Some((key, e.to_string())),
        }
    }
    if !blocked && like {
        app.story_view.liking.insert(key, !liked);
        app.like_story(peer, id, !liked);
    }
    if app.story_view.composer.emoji {
        let popup = egui::Area::new(egui::Id::unique("story-emoji-popup"))
            .order(egui::Order::Foreground)
            .pivot(Align2::RIGHT_BOTTOM)
            .fixed_pos(egui::pos2(field.right(), field.top() - 4.))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(245.);
                    ui.horizontal(|ui| {
                        for (i, s) in ["🙂", "🐾", "🍎", "⚽", "🚘", "💡", "🔣"]
                            .iter()
                            .enumerate()
                        {
                            ui.selectable_value(&mut app.story_view.composer.category, i, *s);
                        }
                    });
                    egui::ScrollArea::vertical()
                        .id_salt(("story-emoji", app.story_view.composer.category))
                        .max_height(175.)
                        .show(ui, |ui| {
                            let ids = crate::ui::emoji_panel::emoji::section_indices(
                                app.story_view.composer.category,
                            );
                            ui.horizontal_wrapped(|ui| {
                                for index in ids.iter().copied() {
                                    if let Some(s) = crate::ui::emoji_panel::emoji::text(index)
                                        && ui.button(s).clicked()
                                    {
                                        app.story_view.drafts.entry(key).or_default().push_str(s);
                                        app.story_view.composer.emoji = false;
                                    }
                                }
                            });
                        });
                });
            });
        if popup.response.clicked_elsewhere()
            && !field.contains(ui.input(|i| i.pointer.interact_pos().unwrap_or(Pos2::ZERO)))
        {
            app.story_view.composer.emoji = false;
        }
    }
    if let Some((_, path, as_photo)) = app.story_view.composer.file.as_mut() {
        let mut cancel = false;
        let mut submit = None;
        let m = egui::Modal::new(egui::Id::unique("story-file-confirm")).show(ui.ctx(), |ui| {
            ui.heading("Ответить файлом");
            ui.label(path.file_name().unwrap_or_default().to_string_lossy());
            if path.extension().and_then(|s| s.to_str()).is_some_and(|e| {
                matches!(
                    e.to_ascii_lowercase().as_str(),
                    "jpg" | "jpeg" | "png" | "webp"
                )
            }) {
                ui.checkbox(as_photo, "Отправить как фото");
            }
            ui.text_edit_singleline(app.story_view.drafts.entry(key).or_default());
            ui.horizontal(|ui| {
                cancel = ui.button("Отмена").clicked();
                if ui
                    .add_enabled(!sending, egui::Button::new("Отправить"))
                    .clicked()
                {
                    submit = Some((path.clone(), *as_photo));
                }
            });
        });
        if cancel || m.should_close() {
            app.story_view.composer.file = None;
        }
        if let Some((path, as_photo)) = submit {
            let text = app.story_view.drafts.get(&key).cloned().unwrap_or_default();
            app.story_view.writing.insert(key, text.clone());
            app.file_story_reply(peer, id, text, path, as_photo);
        }
    } else if let Some((_, recording)) = &app.story_view.composer.voice {
        let mut cancel = false;
        let mut submit = None;
        let m = egui::Modal::new(egui::Id::unique("story-voice-confirm")).show(ui.ctx(), |ui| {
            ui.heading("Голосовой ответ");
            ui.label(format!(
                "Длительность: {} сек.",
                recording.duration_seconds()
            ));
            ui.horizontal(|ui| {
                cancel = ui.button("Отмена").clicked();
                if ui
                    .add_enabled(!sending, egui::Button::new("Отправить"))
                    .clicked()
                {
                    submit = Some(recording.clone());
                }
            });
        });
        if cancel || m.should_close() {
            app.story_view.composer.voice = None;
        }
        if let Some(voice) = submit {
            app.story_view.writing.insert(key, String::new());
            app.voice_story_reply(peer, id, voice);
        }
    } else if send {
        let draft = app.story_view.drafts.get(&key).cloned().unwrap_or_default();
        if !draft.trim().is_empty() {
            app.story_view.writing.insert(key, draft.clone());
            app.reply_to_story(peer, id, draft);
        }
    }
    if let Some((k, error)) = &app.story_view.write_error
        && *k == key
    {
        ui.painter().text(
            egui::pos2(field.center().x, field.top() - 4.),
            Align2::CENTER_BOTTOM,
            error,
            egui::FontId::proportional(12.),
            Color32::WHITE,
        );
    }
    focus || app.story_view.composer.capture.is_some() || sending || app.story_view.composer.modal()
}

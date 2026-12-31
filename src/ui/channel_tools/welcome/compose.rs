use super::*;
use crate::telegram::attachments::Item;

impl Screen {
    pub(super) fn field_id(&self) -> Id {
        Id::unique((
            "welcome-field",
            self.account,
            self.chat,
            self.edit.as_ref().map(|e| e.0),
        ))
    }
    pub(super) fn submit(&mut self, app: &mut App) {
        if self.pending.is_some() || self.limit.is_none() || self.error.is_some() {
            return;
        }
        let editing = self.edit.as_ref().map(|e| e.0);
        let draft = self.edit.as_mut().map_or(&mut self.draft, |e| &mut e.1);
        let text = draft.outgoing();
        let caption = editing
            .and_then(|id| self.items.iter().find(|m| m.id == id))
            .is_some_and(history::has_caption);
        if text.text.trim().is_empty() && !caption {
            if let Some(id) = editing {
                self.confirm = Some(vec![id]);
            }
            return;
        }
        let max = if caption {
            crate::telegram::MAX_ATTACHMENT_CAPTION_UTF16 * if app.account.premium { 2 } else { 1 }
        } else {
            4096
        };
        let remove = text.text.encode_utf16().count().saturating_sub(max);
        if remove > 0 {
            app.status_notice = Some((
                counted(
                    "lng_edit_limit_reached",
                    remove,
                    [
                        "Сократите текст на {count} символ.",
                        "Сократите текст на {count} символа.",
                        "Сократите текст на {count} символов.",
                    ],
                ),
                Instant::now(),
            ));
            return;
        }
        let request = if let Some(id) = editing {
            Request::Edit { id, text }
        } else {
            Request::Send {
                text,
                file: None,
                random_id: uuid::Uuid::new_v4().as_u64_pair().1 as i64,
            }
        };
        self.send(app, request);
    }
    fn paste(&mut self, app: &mut App) {
        #[cfg(windows)]
        if let Ok(paths) = clipboard_win::get_clipboard::<Vec<std::path::PathBuf>, _>(
            clipboard_win::formats::FileList,
        ) && !paths.is_empty()
        {
            if paths.len() == 1 {
                self.attachment.pick(app, self.chat, Some(paths), None)
            } else {
                app.status_notice = Some((
                    tr("lng_send_media_invalid_files", "Не удалось выбрать файл.").into(),
                    Instant::now(),
                ))
            }
            return;
        }
        if let Some(image) = arboard::Clipboard::new()
            .ok()
            .and_then(|mut c| c.get_image().ok())
            && let Some(image) = image::RgbaImage::from_raw(
                image.width as u32,
                image.height as u32,
                image.bytes.into_owned(),
            )
        {
            self.attachment.open(
                app,
                self.chat,
                Item::from_image(image),
                Some(true),
                &self.draft.text,
                &self.draft.marks,
            );
        }
    }
    pub(super) fn compose(&mut self, ui: &mut egui::Ui, app: &mut App) {
        let id = self.field_id();
        let editing = self.edit.is_some();
        let restricted = !editing && self.at_limit();
        let enabled = self.limit.is_some()
            && self.pending.is_none()
            && self.error.is_none()
            && self.confirm.is_none()
            && !self.attachment.active()
            && self.selected.is_empty()
            && !app.show_menu
            && !app.show_settings
            && !crate::ui::media_view::is_modal(app)
            && app.channel_tools.admins.is_none();
        let frame = egui::Frame::new()
            .fill(color("windowBg"))
            .inner_margin(egui::Margin::symmetric(2, 0));
        egui::Panel::bottom(("welcome-bottom", self.chat))
            .frame(frame)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                if restricted {
                    let r = ui
                        .allocate_exact_size(vec2(ui.available_width(), 46.), Sense::hover())
                        .0;
                    let limit = counted(
                        "lng_business_limit_reached",
                        self.limit.unwrap_or_default(),
                        [
                            "Достигнут лимит в {count} сообщение.",
                            "Достигнут лимит в {count} сообщения.",
                            "Достигнут лимит в {count} сообщений.",
                        ],
                    );
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        limit,
                        FontId::proportional(13.),
                        color("windowSubTextFg"),
                    );
                    return;
                }
                if !enabled {
                    ui.disable();
                }
                let has_focus = ui.memory(|m| m.has_focus(id));
                if enabled
                    && !self.blocked(ui, app)
                    && !editing
                    && has_focus
                    && self.draft.text.is_empty()
                    && !app.emoji_panel.open
                    && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp))
                    && let Some(last) = self.items.last()
                {
                    self.begin_edit(last.id);
                    ui.ctx().request_repaint();
                    return;
                }
                if enabled && !editing && self.draft.input.paste_attachment(ui, id) {
                    self.paste(app);
                }
                if let Some((edit_id, _)) = &self.edit {
                    let edit_bar = ui
                        .allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover())
                        .0;
                    let icon = assets::load_adaptive_mask(
                        ui.ctx(),
                        "welcome-edit",
                        super::super::resource!("menu/edit"),
                    );
                    assets::paint_icon(
                        ui.painter(),
                        &icon,
                        Rect::from_center_size(
                            edit_bar.left_center() + vec2(22., 0.),
                            Vec2::splat(24.),
                        ),
                        color("windowActiveTextFg"),
                    );
                    ui.painter().text(
                        edit_bar.min + vec2(48., 12.),
                        Align2::LEFT_CENTER,
                        "Редактирование",
                        semibold(13.),
                        color("windowActiveTextFg"),
                    );
                    let desc = self
                        .items
                        .iter()
                        .find(|m| m.id == *edit_id)
                        .map(|m| m.message.lines().next().unwrap_or_default())
                        .unwrap_or_default();
                    let clip = Rect::from_min_max(edit_bar.min, edit_bar.max - vec2(50., 0.));
                    ui.painter_at(clip).text(
                        edit_bar.min + vec2(48., 30.),
                        Align2::LEFT_CENTER,
                        desc,
                        FontId::proportional(13.),
                        color("windowFg"),
                    );
                    if super::super::toolbar_button(
                        ui,
                        Rect::from_center_size(
                            edit_bar.right_center() - vec2(22., 0.),
                            Vec2::splat(40.),
                        ),
                        "Отмена",
                        "welcome-close-edit",
                        super::super::resource!("menu/cancel"),
                    )
                    .clicked()
                    {
                        self.edit = None;
                        self.focus = true;
                        ui.ctx().request_repaint();
                        return;
                    }
                }
                let draft = self.edit.as_mut().map_or(&mut self.draft, |e| &mut e.1);
                let show_attach = !editing && app.ayu.show_attach_button_in_message_field;
                let smile = app.ayu.show_emoji_button_in_message_field;
                if enabled && smile && !draft.input.active() && !egui::Popup::is_any_open(ui.ctx())
                {
                    if let Some(item) = emoji_panel::welcome(
                        ui,
                        app,
                        self.chat,
                        id,
                        &mut draft.text,
                        &mut draft.marks,
                    ) {
                        app.emoji_panel.open = false;
                        if !editing {
                            let file = File::Existing(item.doc.to_raw_input_media().into());
                            self.send(
                                app,
                                Request::Send {
                                    text: Default::default(),
                                    file: Some(Box::new(file)),
                                    random_id: uuid::Uuid::new_v4().as_u64_pair().1 as i64,
                                },
                            );
                            return;
                        }
                    }
                }
                let mode = if editing {
                    FormKind::Description
                } else {
                    FormKind::Welcome
                };
                if enabled
                    && self.focus
                    && !ui.is_sizing_pass()
                    && !ui.input(|i| i.pointer.any_click())
                    && !draft.input.active()
                {
                    ui.memory_mut(|m| m.request_focus(id));
                    self.focus = false;
                }
                draft.input.before(
                    ui,
                    app,
                    id,
                    &mut draft.text,
                    &mut draft.marks,
                    mode,
                    usize::MAX,
                );
                let send_key = chats::compose_submit(
                    ui,
                    id,
                    enabled && ui.memory(|m| m.has_focus(id)),
                    draft.input.active() || egui::Popup::is_any_open(ui.ctx()),
                    app.appearance.send_with_ctrl_enter,
                );
                let fg = color("windowFg");
                let font = FontId::proportional(13.);
                let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, w: f32| {
                    if let Some(rich) = draft.marks.preview(buf.as_str()) {
                        rich_text::galley_with_emoji(
                            ui,
                            &rich,
                            &rich_text::TextColors::from_text(fg),
                            w,
                            true,
                            13.,
                            &app.emoji_panel.media,
                        )
                    } else {
                        ui.painter()
                            .layout(buf.as_str().into(), font.clone(), fg, w)
                    }
                };
                let width = ui.available_width();
                let left = if show_attach { 44. } else { 0. };
                let right = if smile { 88. } else { 44. };
                let text_width = (width - left - right - 8.).max(24.);
                let height = layouter(ui, &draft.text, text_width).size().y.max(20.);
                let row = ui
                    .allocate_exact_size(
                        vec2(width, (height + 8.).clamp(28., 224.) + 18.),
                        Sense::hover(),
                    )
                    .0;
                let text_rect = Rect::from_min_size(
                    row.min + vec2(left + 4., 13.),
                    vec2(text_width, row.height() - 26.),
                );
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(text_rect));
                child.spacing_mut().interact_size.y = 18.;
                let out = egui::ScrollArea::vertical()
                    .id_salt(id.with("scroll"))
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(&mut child, |ui| {
                        egui::TextEdit::multiline(&mut draft.text)
                            .id(id)
                            .font(font.clone())
                            .frame(egui::Frame::NONE)
                            .desired_width(text_width)
                            .desired_rows(1)
                            .text_color(fg)
                            .layouter(&mut layouter)
                            .show(ui)
                    })
                    .inner;
                draft.marks.update(&draft.text);
                let field = Rect::from_min_max(row.min + vec2(left, 0.), row.max - vec2(right, 0.));
                draft.input.after(ui, &out, field, &draft.marks, mode);
                if draft.text.is_empty() {
                    ui.painter_at(field).text(
                        field.left_center() + vec2(6., 0.),
                        Align2::LEFT_CENTER,
                        tr(
                            "lng_welcome_messages_placeholder",
                            "Приветственное сообщение",
                        ),
                        font,
                        color(if out.response.has_focus() {
                            "placeholderFgActive"
                        } else {
                            "placeholderFg"
                        }),
                    );
                } else if let Some(t) = draft.marks.preview(&draft.text) {
                    child.shrink_clip_rect(text_rect);
                    for (doc, r) in rich_text::inline_emoji_rects(&t, &out.galley, true) {
                        let dest = r.translate(out.galley_pos.to_vec2());
                        if child.is_rect_visible(dest) {
                            app.emoji_panel.media.include_dialog_emoji([doc]);
                        }
                        app.emoji_panel.media.paint_inline_preview(
                            &child,
                            doc,
                            dest,
                            crate::ui::power::effective(ui.ctx()).emoji_panel,
                            fg,
                        );
                    }
                }
                let r = |x: f32| Rect::from_min_size(pos2(x, row.bottom() - 46.), vec2(44., 46.));
                let button = |r: Rect, id: Id| {
                    ui.interact(r, id, Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand)
                };
                let ink = |b: &egui::Response| {
                    color(if b.hovered() {
                        "menuIconFgOver"
                    } else {
                        "menuIconFg"
                    })
                };
                if show_attach {
                    let b = button(r(row.left()), id.with("attach"));
                    assets::paint_icon(
                        ui.painter(),
                        &app.assets.attach,
                        Rect::from_center_size(b.rect.center(), Vec2::splat(40.)),
                        ink(&b),
                    );
                    if b.clicked() {
                        self.attachment.pick(app, self.chat, None, None);
                    }
                }
                if smile {
                    let b = button(
                        r(row.right() - 88.),
                        Id::unique(("history-emoji", self.chat)),
                    );
                    let tint = if emoji_panel::is_open(app) {
                        color("windowBgActive")
                    } else {
                        ink(&b)
                    };
                    assets::paint_icon(
                        ui.painter(),
                        &app.assets.smile,
                        Rect::from_center_size(b.rect.center(), Vec2::splat(40.)),
                        tint,
                    );
                    ui.painter()
                        .circle_stroke(b.rect.center(), 10., (1.5, tint));
                    if b.clicked() {
                        app.emoji_panel.open_owned(ui.ctx());
                    }
                }
                let send = button(r(row.right() - 44.), id.with("send"));
                let icon = editing.then(|| {
                    assets::load_adaptive_mask(
                        ui.ctx(),
                        "welcome-save",
                        super::super::resource!("chat/input_save"),
                    )
                });
                assets::paint_icon(
                    ui.painter(),
                    icon.as_ref().unwrap_or(&app.assets.send),
                    Rect::from_center_size(send.rect.center(), Vec2::splat(24.)),
                    color("windowBgActive"),
                );
                if enabled && (send_key || send.clicked()) {
                    self.submit(app);
                }
            });
    }
}

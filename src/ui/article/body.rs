use super::*;
use crate::ui::scroll;
use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use menu::Which;

fn edit_id(ui: &Ui, b: usize, f: usize) -> egui::Id {
    ui.scope_id().with(("article-input", b, f))
}
fn font(kind: &D, field: usize) -> FontId {
    match kind {
        D::Heading(n) => semibold(match n {
            1 => 26.,
            2 => 22.,
            3 => 20.,
            4 => 18.,
            5 => 16.,
            _ => 14.,
        }),
        D::Details { .. } if field == 0 => semibold(14.),
        D::Code(_) => FontId::monospace(13.),
        D::Footer => FontId::proportional(12.),
        D::Table(t) if field > 0 && t.cells[field - 1].header => semibold(13.),
        _ => FontId::proportional(13.),
    }
}
pub(super) fn layout(
    ui: &Ui,
    field: &Field,
    kind: &D,
    f: usize,
    width: f32,
    align: egui::Align,
) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    job.halign = align;
    let font = font(kind, f);
    let size = font.size;
    let tone = color(if matches!(kind,D::Footer|D::Quote{..} if f>0) {
        "windowSubTextFg"
    } else {
        "windowFg"
    });
    let mut start = 0;
    let mut runs = field.runs();
    if runs.is_empty() {
        runs.push((0..0, vec![]));
    }
    for (range, formats) in runs {
        let mut style = TextFormat {
            font_id: font.clone(),
            color: tone,
            line_height: Some((size + 5.).max(18.)),
            ..Default::default()
        };
        for mark in formats {
            match mark {
                Format::Bold => style.font_id = semibold(size),
                Format::Italic => style.italics = true,
                Format::Strike => style.strikethrough = Stroke::new(1., tone),
                Format::Underline => style.underline = Stroke::new(1., tone),
                Format::Spoiler => style.background = tone.linear_multiply(0.24),
                Format::Sub | Format::Super => {
                    style.font_id = FontId::proportional(size * 0.78);
                    style.valign = if matches!(mark, Format::Super) {
                        egui::Align::TOP
                    } else {
                        egui::Align::BOTTOM
                    };
                }
                Format::Link(_) | Format::Mention(_) | Format::Date(..) => {
                    style.color = color("windowFgActive")
                }
                Format::Button(b) => {
                    style.color = super::dialog::button_color(b.color);
                    style.background = style.color.linear_multiply(0.15);
                }
                Format::Mark => style.background = color("windowFgActive").linear_multiply(0.38),
                Format::Code => {
                    style.font_id = FontId::monospace(size);
                    style.color = color("windowFgActive");
                }
                Format::Math => style.italics = true,
                Format::Emoji(_) => {}
            }
        }
        let end = start + byte(&field.text[start..], range.len());
        job.append(&field.text[start..end], 0., style);
        start = end;
    }
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}
fn height(ui: &Ui, f: &Field, kind: &D, index: usize, width: f32) -> f32 {
    if f.text.is_empty() {
        return font(kind, index).size + 5.;
    }
    layout(ui, f, kind, index, width, egui::Align::LEFT)
        .size()
        .y
        .max(18.)
}
impl Editor {
    fn input(&mut self, ui: &mut Ui, b: usize, f: usize, r: Rect, hint: &str, align: egui::Align) {
        let id = edit_id(ui, b, f);
        let active = self.doc.caret.block == b && self.doc.caret.field == f;
        // A field earlier in layout order may still own egui's focus when
        // Enter/Tab or undo moved the document cursor to a later block.
        // It must not consume that block's keystroke or steal the cursor.
        if self.doc.focus && !active && ui.is_enabled() {
            ui.memory_mut(|m| m.surrender_focus(id));
        }
        let focus = active && self.doc.focus && self.menu.is_none() && ui.is_enabled();
        let block = &self.doc.page.blocks[b];
        let kind = &block.kind;
        let field = &block.fields[f];
        let mut value = field.text.clone();
        let font = font(kind, f);
        if focus {
            let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            let c = self.doc.caret.range.clone();
            state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(c.start),
                CCursor::new(c.end),
            )));
            state.clear_undoer();
            egui::TextEdit::store_state(ui.ctx(), id, state);
            if self.search.is_none() {
                ui.memory_mut(|m| m.request_focus(id));
            }
            self.doc.focus = false;
            ui.scroll_to_rect(r, None);
        }
        if !ui.is_rect_visible(r) && !focus && !ui.memory(|m| m.has_focus(id)) {
            return;
        }
        let mut sub = ui.new_child(egui::UiBuilder::new().id_salt(("line", b, f)).max_rect(r));
        sub.set_clip_rect(r.expand(2.).intersect(ui.clip_rect()));
        let menu_press = ui.rect_contains_pointer(r)
            && ui.input(|i| i.pointer.secondary_down() || i.pointer.secondary_clicked());
        let mut layouter = |ui: &Ui, draft: &dyn egui::TextBuffer, w: f32| {
            let mut next;
            let current = if field.text == draft.as_str() {
                field
            } else {
                next = field.clone();
                next.reconcile(draft.as_str().to_string(), &[], usize::MAX);
                &next
            };
            let mut result = layout(ui, current, kind, f, w, align);
            if active && (menu_press || self.menu.is_some() || self.search.is_some()) {
                let c = self.doc.caret.range.clone();
                let selection = CCursorRange::two(CCursor::new(c.start), CCursor::new(c.end));
                egui::text_selection::visuals::paint_text_selection(
                    &mut result,
                    ui.visuals(),
                    &selection,
                    None,
                );
            }
            result
        };
        let output = egui::TextEdit::multiline(&mut value)
            .id(id)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .interactive(!menu_press && self.menu.is_none())
            .font(font.clone())
            .hint_text(
                egui::RichText::new(hint)
                    .font(font)
                    .color(color("placeholderFg")),
            )
            .align(Align2([align, egui::Align::Min]))
            .desired_width(r.width())
            .desired_rows(1)
            .layouter(&mut layouter)
            .show(&mut sub);
        if output.response.changed() || output.response.has_focus() && self.search.is_none() {
            let cursor = output
                .cursor_range
                .map(|v| {
                    let [a, z] = v.sorted_cursors();
                    a.index.0..z.index.0
                })
                .unwrap_or_else(|| {
                    let n = value.chars().count();
                    n..n
                });
            if !active {
                self.doc.select(Caret {
                    block: b,
                    field: f,
                    range: cursor.clone(),
                });
            }
            if output.response.changed() {
                self.doc.typed(value, cursor);
                ui.ctx().request_repaint();
            } else {
                self.doc.select(Caret {
                    block: b,
                    field: f,
                    range: cursor,
                });
            }
        }
        if output.response.clicked() {
            self.search = None;
        }
    }
    fn context(&mut self, ui: &Ui, b: usize, f: usize, rect: Rect, which: Which) {
        let Some(p) = ui.input(|i| {
            i.pointer
                .secondary_clicked()
                .then(|| i.pointer.interact_pos())
                .flatten()
        }) else {
            return;
        };
        if !ui.is_enabled() || !rect.intersect(ui.clip_rect()).contains(p) || self.menu.is_some() {
            return;
        }
        if self.doc.caret.block != b || self.doc.caret.field != f {
            self.doc.move_to(b, f, 0);
        }
        if which == Which::Text && self.doc.selected().is_empty() {
            return;
        }
        self.menu = Some(Menu::new(which, p + vec2(5., 0.)));
    }
    fn table(&mut self, ui: &mut Ui, b: usize, area: Rect, mut y: f32, t: &article::Table) -> f32 {
        let w = area.width() / t.cols as f32;
        let margin = if t.compact { 4. } else { 8. };
        for (row, styles) in t.cells.chunks(t.cols).enumerate() {
            let start = 1 + row * t.cols;
            let block = &self.doc.page.blocks[b];
            let height = styles
                .iter()
                .enumerate()
                .map(|(i, _)| {
                    height(
                        ui,
                        &block.fields[start + i],
                        &block.kind,
                        start + i,
                        (w - 12.).max(8.),
                    )
                })
                .fold(18., f32::max);
            let h = height + margin * 2. + 1. + if row == 0 { 2. } else { 0. };
            for (i, cell) in styles.iter().enumerate() {
                let field = start + i;
                let r = Rect::from_min_size(pos2(area.left() + w * i as f32, y), vec2(w, h));
                let tint = if cell.header {
                    0.09
                } else if t.striped && row % 2 == 1 {
                    0.04
                } else {
                    0.0
                };
                if tint > 0. {
                    ui.painter()
                        .rect_filled(r, 0., color("windowFg").linear_multiply(tint));
                }
                if t.bordered {
                    ui.painter().rect_stroke(
                        r,
                        0.,
                        Stroke::new(1., color("windowFg").linear_multiply(0.16)),
                        egui::StrokeKind::Middle,
                    );
                }
                let horizontal = match cell.horizontal {
                    1 => egui::Align::Center,
                    2 => egui::Align::RIGHT,
                    _ => egui::Align::LEFT,
                };
                let size = super::body::height(
                    ui,
                    &self.doc.page.blocks[b].fields[field],
                    &self.doc.page.blocks[b].kind,
                    field,
                    (w - 12.).max(8.),
                );
                let pad = match cell.vertical {
                    1 => (h - size) / 2.,
                    2 => h - size - margin,
                    _ => margin,
                };
                let field_rect =
                    Rect::from_min_size(r.min + vec2(6., pad), vec2((w - 12.).max(4.), size));
                let hint = if cell.header {
                    "Заголовок"
                } else {
                    "Ячейка"
                };
                self.input(ui, b, field, field_rect, hint, horizontal);
                self.context(ui, b, field, r, Which::Cells);
                if ui.rect_contains_pointer(r)
                    && !field_rect
                        .contains(ui.input(|i| i.pointer.interact_pos()).unwrap_or_default())
                    && ui.input(|i| i.pointer.primary_clicked())
                    && ui.is_enabled()
                {
                    self.doc.move_to(b, field, usize::MAX);
                }
            }
            y += h;
        }
        y
    }
    fn attachment(&mut self, ui: &Ui, b: usize, r: Rect, file: &File) {
        let item = &file.item;
        if let Some(image) = item.preview.as_ref()
            && !file.as_file
        {
            let key = ui
                .scope_id()
                .with(("article-preview", std::sync::Arc::as_ptr(image) as usize));
            let old = ui.ctx().data(|m| m.get_temp::<egui::TextureHandle>(key));
            let texture = old.unwrap_or_else(|| {
                let texture = ui.ctx().load_texture(
                    "iv-attachment",
                    (**image).clone(),
                    egui::TextureOptions::LINEAR,
                );
                ui.ctx().data_mut(|m| m.insert_temp(key, texture.clone()));
                texture
            });
            ui.painter().add(egui::Shape::image(
                texture.id(),
                r,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            ));
            if file.spoiler {
                ui.painter()
                    .rect_filled(r, 4., color("windowSubTextFg").linear_multiply(0.9));
            }
        } else {
            ui.painter().rect_filled(r, 6., color("windowBgOver"));
            controls::icon(
                ui,
                "attach",
                r.left_center() + vec2(23., 0.),
                color("windowFgActive"),
            );
            ui.painter().with_clip_rect(r).text(
                r.left_center() + vec2(48., 0.),
                Align2::LEFT_CENTER,
                &item.name,
                semibold(13.),
                color("windowBoldFg"),
            );
        }
        self.context(ui, b, 0, r, Which::Attachment);
    }
    fn flow(&mut self, ui: &mut Ui, app: &mut App) {
        let panel = ui.available_rect_before_wrap();
        let w = (panel.width() - 40.).min(422.).max(120.);
        let x = panel.center().x - w / 2.;
        let mut y = panel.top() + 11.;
        let mut trailing = None;
        let mut target = None;
        for b in 0..self.doc.page.blocks.len() {
            let kind = self.doc.page.blocks[b].kind.clone();
            let count = self.doc.page.blocks[b].fields.len();
            let start = y;
            if let D::Table(t) = &kind {
                let h = height(ui, &self.doc.page.blocks[b].fields[0], &kind, 0, w);
                self.input(
                    ui,
                    b,
                    0,
                    Rect::from_min_size(pos2(x, y), vec2(w, h)),
                    "",
                    egui::Align::Center,
                );
                y += h + 6.;
                y = self.table(ui, b, Rect::from_min_size(pos2(x, y), vec2(w, 1.)), y, t);
            } else if matches!(kind, D::Divider) {
                ui.painter()
                    .hline(x..=x + w, y + 8., Stroke::new(1., color("windowSubTextFg")));
                y += 18.;
            } else {
                if let D::Attachment(file) = &kind {
                    let h = if !file.as_file && file.item.preview.is_some() && file.item.width > 0 {
                        (w * file.item.height as f32 / file.item.width as f32).clamp(40., 340.)
                    } else {
                        48.
                    };
                    let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
                    self.attachment(ui, b, r, file);
                    y += h + 8.;
                } else if let D::Map(point) = &kind {
                    let r = Rect::from_min_size(pos2(x, y), vec2(w, 200.));
                    geo::article_map(ui, app, r, *point);
                    self.context(ui, b, 0, r, Which::Attachment);
                    y += 208.;
                }
                let mut frame = None;
                if matches!(kind, D::Quote { .. } | D::Code(_) | D::Details { .. }) {
                    frame = Some(ui.painter().add(egui::Shape::Noop));
                    y += 9.;
                }
                for f in 0..count {
                    if f > 0 && matches!(kind, D::Details { open: false }) {
                        break;
                    }
                    let mut indent = 0.;
                    let mut align = egui::Align::LEFT;
                    let mut hint = "";
                    let mut right = 0.;
                    match &kind {
                        D::List(which, flags) => {
                            indent = 28.;
                            let at = pos2(x + 12., y + 9.);
                            match which {
                                List::Bullets => {
                                    ui.painter().circle_filled(at, 2.5, color("windowFg"));
                                }
                                List::Ordered => {
                                    ui.painter().text(
                                        at,
                                        Align2::CENTER_CENTER,
                                        format!("{}.", f + 1),
                                        semibold(13.),
                                        color("windowFg"),
                                    );
                                }
                                List::Check => {
                                    let hit = ui.interact(
                                        Rect::from_center_size(at, Vec2::splat(22.)),
                                        ui.scope_id().with(("task", b, f)),
                                        Sense::click(),
                                    );
                                    let checked = flags.get(f) == Some(&true);
                                    controls::icon(
                                        ui,
                                        if checked {
                                            "task_checked"
                                        } else {
                                            "task_unchecked"
                                        },
                                        at,
                                        color("windowFgActive"),
                                    );
                                    if hit.clicked() {
                                        self.doc.change();
                                        if let D::List(_, v) = &mut self.doc.page.blocks[b].kind {
                                            v[f] = !checked;
                                        }
                                    }
                                }
                            }
                        }
                        D::Quote { pull, .. } => {
                            indent = 12.;
                            right = 12.;
                            if *pull {
                                align = egui::Align::Center;
                            }
                            if f > 0 {
                                hint = "Автор";
                                align = egui::Align::RIGHT;
                            }
                        }
                        D::Code(_) => {
                            indent = 10.;
                            right = 10.;
                        }
                        D::Details { open } => {
                            indent = 26.;
                            right = 10.;
                            if f == 0 {
                                hint = "Заголовок";
                                let at = pos2(x + 11., y + 10.);
                                let hit = ui.interact(
                                    Rect::from_center_size(at, Vec2::splat(22.)),
                                    ui.scope_id().with(("details", b)),
                                    Sense::click(),
                                );
                                if *open {
                                    controls::icon(ui, "next", at, color("windowFgActive"));
                                } else {
                                    ui.painter().add(egui::Shape::line(
                                        vec![
                                            at - vec2(3., 5.),
                                            at + vec2(2., 0.),
                                            at + vec2(-3., 5.),
                                        ],
                                        Stroke::new(1., color("windowFgActive")),
                                    ));
                                }
                                if hit.clicked() {
                                    self.doc.change();
                                    self.doc.page.blocks[b].kind = D::Details { open: !*open };
                                    self.doc.move_to(b, 0, 0);
                                }
                                let label = if *open {
                                    "свёрнутый вид"
                                } else {
                                    "развёрнутый вид"
                                };
                                let r = Rect::from_min_size(pos2(x + w - 115., y), vec2(110., 20.));
                                ui.painter().text(
                                    r.right_center(),
                                    Align2::RIGHT_CENTER,
                                    label,
                                    FontId::proportional(12.),
                                    color("windowSubTextFg"),
                                );
                                if ui
                                    .interact(
                                        r,
                                        ui.scope_id().with(("details-state", b)),
                                        Sense::click(),
                                    )
                                    .clicked()
                                {
                                    self.doc.change();
                                    self.doc.page.blocks[b].kind = D::Details { open: !*open };
                                    self.doc.move_to(b, 0, 0);
                                }
                                right = 122.;
                            }
                        }
                        D::Math => {
                            let r = Rect::from_min_size(pos2(x, y), vec2(w, 58.));
                            let text = &self.doc.page.blocks[b].fields[f].text;
                            math::draw(ui, r, text, color("windowFg"));
                            if ui
                                .interact(r, ui.scope_id().with(("formula", b)), Sense::click())
                                .clicked()
                            {
                                self.doc.move_to(b, 0, 0);
                                self.formula();
                            }
                            self.context(ui, b, f, r, Which::Attachment);
                            y += 58.;
                            continue;
                        }
                        D::Buttons(btns) => {
                            let r = Rect::from_min_size(pos2(x, y), vec2(w, 36.));
                            let hue = dialog::button_color(btns[f].color);
                            ui.painter().rect_filled(r, 6., hue.linear_multiply(0.19));
                            ui.painter().text(
                                r.center(),
                                Align2::CENTER_CENTER,
                                &self.doc.page.blocks[b].fields[f].text,
                                semibold(13.),
                                hue,
                            );
                            if ui
                                .interact(r, ui.scope_id().with(("button", b, f)), Sense::click())
                                .clicked()
                            {
                                self.doc.move_to(b, f, 0);
                                self.button();
                            }
                            self.context(ui, b, f, r, Which::Attachment);
                            y += 40.;
                            continue;
                        }
                        D::Attachment(_) | D::Map(_) => {
                            hint = "Подпись";
                            align = egui::Align::Center;
                        }
                        _ => (),
                    }
                    let width = (w - indent - right).max(24.);
                    let h = height(ui, &self.doc.page.blocks[b].fields[f], &kind, f, width);
                    let r = Rect::from_min_size(pos2(x + indent, y), vec2(width, h));
                    self.input(ui, b, f, r, hint, align);
                    self.context(ui, b, f, r, Which::Text);
                    y += h + if f + 1 < count { 6. } else { 0. };
                }
                if let Some(index) = frame {
                    y += 9.;
                    let rect = Rect::from_min_max(pos2(x, start), pos2(x + w, y));
                    if matches!(kind, D::Details { .. }) {
                        ui.painter().hline(
                            rect.x_range(),
                            rect.bottom(),
                            Stroke::new(1., color("shadowFg")),
                        );
                    } else {
                        ui.painter().set(
                            index,
                            egui::Shape::rect_filled(rect, 6., color("windowBgOver")),
                        );
                        if matches!(kind, D::Quote { .. }) {
                            ui.painter().vline(
                                x + 1.,
                                rect.y_range(),
                                Stroke::new(3., color("windowFgActive")),
                            );
                        }
                    }
                }
            }
            if self.doc.caret.block == b {
                target = Some(Rect::from_min_max(pos2(x, start), pos2(x + w, y)));
            }
            if b + 1 == self.doc.page.blocks.len() {
                trailing = Some(y);
            }
            y += 10.;
        }
        if self.search.is_some()
            && self.doc.focus
            && let Some(rect) = target
        {
            ui.scroll_to_rect(rect, Some(egui::Align::Center));
            self.doc.focus = false;
        }
        if let Some(last) = trailing
            && ui.is_enabled()
            && self.menu.is_none()
            && let Some(pos) = ui.input(|i| {
                i.pointer
                    .primary_clicked()
                    .then(|| i.pointer.interact_pos())
                    .flatten()
            })
            && pos.y > last + 1.
            && ui.clip_rect().contains(pos)
        {
            let b = self.doc.page.blocks.len() - 1;
            self.doc
                .move_to(b, self.doc.page.blocks[b].fields.len() - 1, usize::MAX);
            if matches!(
                self.doc.block().kind,
                D::Table(_) | D::Math | D::Buttons(_) | D::Attachment(_) | D::Map(_) | D::Divider
            ) {
                self.doc.add(Block::default());
            }
            self.search = None;
            ui.ctx().request_repaint();
        }
        ui.allocate_space(vec2(panel.width(), (y - panel.top() + 10.).max(1.)));
    }
    pub(super) fn body(&mut self, ui: &mut Ui, app: &mut App, r: Rect) {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt("article-scroll"));
        child.set_clip_rect(r.intersect(ui.clip_rect()));
        let scroll = scroll::vertical(&child, "article", false)
            .auto_shrink([false; 2])
            .show(&mut child, |ui| self.flow(ui, app));
        scroll::overlay(ui, &scroll, scroll::Kind::History);
    }
}

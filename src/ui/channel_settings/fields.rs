//! Shared input behavior in boxes/create_poll_box and edit_todo_list_box.
use crate::{
    app::RAyugramApp,
    telegram::channel_settings::{FormField as Key, FormText},
    text::{
        composer::DraftEmoji,
        offsets::{Utf16Range, utf16_len},
    },
    ui::{
        appearance, assets,
        emoji_panel::{self, EmojiChoice},
        power, rich_text,
        theme::{color, semibold},
    },
};
use eframe::egui::{self, Align2, FontId, Id, Rect, Sense, Vec2, pos2, vec2};
use std::sync::atomic::{AtomicU64, Ordering};

pub(in crate::ui) struct Fields {
    id: Id,
    keys: std::collections::BTreeMap<usize, Id>,
    next: usize,
    focus: Option<Key>,
    active: Key,
    picker: Option<Key>,
    selection: Option<egui::text::CCursorRange>,
    scroll_end: bool,
    backspace: Option<usize>,
    invalid: Option<Key>,
    formatting: std::collections::BTreeMap<Key, crate::ui::chats::field::FormInput>,
}

impl Default for Fields {
    fn default() -> Self {
        // A new form must not inherit the previous draft's undo stack.
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self {
            id: Id::unique(("form-field", NEXT.fetch_add(1, Ordering::Relaxed))),
            keys: Default::default(),
            next: 0,
            focus: Some(Key::Title),
            active: Key::Title,
            picker: None,
            selection: None,
            scroll_end: false,
            backspace: None,
            invalid: None,
            formatting: Default::default(),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Style {
    Title,
    ListTitle,
    Description,
    Answer,
    Task,
    Solution,
}
impl Style {
    fn geometry(self) -> (f32, f32, f32, f32) {
        // Inset, first baseline centre, height, emoji button centre from right edge.
        match self {
            Self::Title => (24., 24., 46., 24.),
            Self::ListTitle => (24., 18., 46., 24.),
            Self::Description => (24., 24., 51., 57.),
            Self::Answer => (55., 21., 41., 57.),
            Self::Task => (24., 22., 43., 55.),
            Self::Solution => (24., 23., 50., 69.),
        }
    }
}

pub(super) fn heading(ui: &mut egui::Ui, label: &str, height: f32, y: f32) {
    let r = ui
        .allocate_exact_size(vec2(ui.available_width(), height), Sense::hover())
        .0;
    ui.painter_at(r).text(
        r.min + vec2(22., y),
        Align2::LEFT_CENTER,
        label,
        semibold(14.),
        color("lightButtonFg"),
    );
}
pub(super) fn info(ui: &mut egui::Ui, text: &str, minimum: f32) {
    let fg = color("windowSubTextFg");
    let galley = ui.painter().layout(
        text.into(),
        FontId::proportional(13.),
        fg,
        (ui.available_width() - 44.).max(40.),
    );
    let h = minimum.max(24. + 18. * galley.rows.len() as f32);
    let rect = ui
        .allocate_exact_size(vec2(ui.available_width(), h), Sense::hover())
        .0;
    ui.painter().rect_filled(rect, 0., color("windowBgOver"));
    ui.painter_at(rect)
        .galley(rect.min + vec2(22., 10.), galley, fg);
}

impl Fields {
    fn key_id(&mut self, key: Key) -> Id {
        if let Key::Item(index) = key {
            *self.keys.entry(index).or_insert_with(|| {
                self.next += 1;
                self.id.with(Key::Item(self.next))
            })
        } else {
            self.id.with(key)
        }
    }

    pub(super) fn remap(&mut self, marks: &mut FormText, map: impl Fn(usize) -> Option<usize>) {
        self.keys = std::mem::take(&mut self.keys)
            .into_iter()
            .filter_map(|(i, id)| map(i).map(|j| (j, id)))
            .collect();
        if let Key::Item(index) = self.active {
            self.active = Key::Item(map(index).unwrap_or(index));
        }
        self.picker = None;
        self.invalid = None;
        marks.remap(map);
    }

    pub(super) fn focus(&mut self, which: Key) {
        self.focus = Some(which);
        self.picker = None;
        self.selection = None;
    }
    pub(super) fn invalid(&mut self, which: Key) {
        self.invalid = Some(which);
        self.focus(which);
    }
    pub(super) fn end(&mut self) {
        self.scroll_end = true;
    }
    pub(super) fn after(&mut self, ui: &egui::Ui) {
        if std::mem::take(&mut self.scroll_end) {
            ui.scroll_to_cursor(Some(egui::Align::Max));
        }
        if self.focus.is_some() {
            ui.ctx().request_repaint();
        }
    }
    pub(super) fn take_remove(&mut self) -> Option<usize> {
        self.backspace.take()
    }

    pub(super) fn formatting_open(&self) -> bool {
        self.formatting.values().any(|input| input.active())
    }

    pub(super) fn formatting_dialog(&mut self, root: &egui::Ui) -> bool {
        self.formatting.values_mut().any(|input| input.nested(root))
    }

    pub(super) fn navigate(
        &mut self,
        ui: &egui::Ui,
        title: &str,
        items: &[String],
        poll: bool,
        quiz: bool,
    ) {
        let id = self.key_id(self.active);
        if !quiz { self.formatting.remove(&Key::Solution); }
        if self.picker.is_some() || self.formatting_open()
            || !ui.is_enabled()
            || !ui.memory(|m| m.has_focus(id) || m.had_focus_last_frame(id))
        {
            return;
        }
        let mut order = vec![Key::Title];
        if poll {
            order.push(Key::Description);
        }
        order.extend((0..items.len()).map(Key::Item));
        if quiz {
            order.push(Key::Solution);
        }
        let Some(i) = order.iter().position(|k| *k == self.active) else {
            return;
        };
        let back = matches!(self.active,Key::Item(n) if items[n].is_empty());
        let nav=ui.input_mut(|input|{
            let pos=input.events.iter().position(|e|matches!(e,egui::Event::Key{key,pressed:true,modifiers,..} if
                *key==egui::Key::Tab || (*key==egui::Key::Enter && !modifiers.shift && self.active!=Key::Solution)
                || (back && *key==egui::Key::Backspace)))?;
            if let egui::Event::Key{key,modifiers,..}=input.events.remove(pos){Some((key,modifiers.shift))}else{None}
        });
        let next = match nav {
            Some((egui::Key::Tab, true)) => order[(i + order.len() - 1) % order.len()],
            Some((egui::Key::Tab, false)) => order[(i + 1) % order.len()],
            Some((egui::Key::Backspace, _)) => {
                if let Key::Item(n) = self.active
                    && n + 1 < items.len()
                {
                    self.backspace = Some(n);
                }
                order[i - 1]
            }
            Some((egui::Key::Enter, _)) => match self.active {
                Key::Title
                    if title.trim().is_empty() || (poll && utf16_len(title.trim()) > 255) =>
                {
                    Key::Title
                }
                Key::Item(n) if items[n].trim().is_empty() || n + 1 == items.len() => self.active,
                _ => order.get(i + 1).copied().unwrap_or(self.active),
            },
            _ => return,
        };
        self.focus(next);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn input(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut RAyugramApp,
        key: Key,
        style: Style,
        marks: &mut FormText,
        text: &mut String,
        hint: &str,
        limit: usize,
    ) -> Rect {
        let id = self.key_id(key);
        let request = self.focus == Some(key) && ui.is_enabled();
        if request {
            ui.memory_mut(|m| m.request_focus(id));
            // A click that opened the layer belongs to the previous UI. egui
            // may relinquish focus at the end of that frame (click outside).
            if !ui.is_sizing_pass() && !ui.input(|i| i.pointer.any_click()) {
                self.focus = None;
            }
            self.active = key;
        }
        let active = ui.memory(|m| m.has_focus(id)) || self.picker == Some(key);
        let data = marks.edit(key);
        let max = if matches!(style, Style::Task) { usize::MAX } else { limit.saturating_add(99) };
        use crate::ui::chats::field::FormKind;
        let kind = if matches!(style, Style::Solution) { FormKind::Solution } else { FormKind::Description };
        let rich = matches!(style, Style::Description | Style::Solution);
        let edited = rich && self.formatting.entry(key).or_default()
            .before(ui, app, id, text, data, kind, max);
        let (left, baseline, height, emoji) = style.geometry();
        let mut width =
            (ui.available_width() - left - emoji - if active { 19. } else { -13. }).max(32.);
        let warn = match style {
            Style::Answer | Style::Task => 30,
            Style::Title if limit == 255 => 80,
            Style::Title | Style::ListTitle => 10,
            Style::Solution => 60,
            Style::Description => 0,
        };
        let remaining = limit as i64 - utf16_len(text) as i64;
        let count = warn > 0 && remaining < warn;
        if count {
            width = (width - 26.).max(32.);
        }
        let fg = color("windowFg");
        let font = FontId::proportional(14.);
        let colors = rich_text::TextColors::from_text(fg);
        let mut layouter = |ui: &egui::Ui, buffer: &dyn egui::TextBuffer, w: f32| {
            if let Some(rich) = data.preview(buffer.as_str()) {
                rich_text::galley_with_emoji(
                    ui,
                    &rich,
                    &colors,
                    w,
                    true,
                    14.,
                    &app.emoji_panel.media,
                )
            } else {
                ui.painter()
                    .layout(buffer.as_str().into(), font.clone(), fg, w)
            }
        };
        let prior = layouter(ui, text, width);
        let extra = (prior.size().y - 20.).max(0.);
        let row = ui
            .allocate_exact_size(vec2(ui.available_width(), height + extra), Sense::hover())
            .0;
        let rect = Rect::from_min_size(
            row.min + vec2(left, baseline - 10.),
            vec2(width, 21. + extra),
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.shrink_clip_rect(rect);
        child.spacing_mut().interact_size.y = 20.;
        let out = egui::TextEdit::multiline(text)
            .id(id)
            .font(font.clone())
            .margin(0.)
            .align(Align2::LEFT_TOP)
            .frame(egui::Frame::NONE)
            .desired_rows(1)
            .desired_width(width)
            .char_limit(max)
            .text_color(fg)
            .lock_focus(true)
            .layouter(&mut layouter)
            .show(&mut child);
        let hit = &out.response.response;
        if hit.has_focus() {
            self.active = key;
            self.selection = out.cursor_range;
        }
        // Qt's media button only handles a left click. Right clicks over
        // the clip or thumbnail continue to the underlying input field.
        let clip = matches!(style, Style::Description | Style::Answer | Style::Solution).then(|| {
            let offset = if matches!(style, Style::Solution) {36.} else {25.};
            let slot = Rect::from_center_size(pos2(row.right() - offset, row.top() + baseline), Vec2::splat(28.));
            ui.interact(slot, ui.scope_id().with(("poll-paperclip", key)), Sense::click())
        });
        let trigger = clip.map(|c|hit.union(c));
        let target = trigger.as_ref().unwrap_or(hit);
        let edited = if rich {
            data.update(text);
            self.formatting.entry(key).or_default().after(ui, &out, target.rect, data, kind);
            edited
        } else {
            appearance::input_menu::show(target, text, max)
        };
        if edited || hit.changed() {
            self.invalid = None;
            ui.ctx().request_repaint();
        }
        data.update(text);
        if text.is_empty() {
            ui.painter_at(rect).text(
                row.min + vec2(left, baseline),
                Align2::LEFT_CENTER,
                hint,
                font,
                color(if self.invalid == Some(key) {
                    "attentionButtonFg"
                } else if active {
                    "placeholderFgActive"
                } else {
                    "placeholderFg"
                }),
            );
        } else if let Some(rich) = data.preview(text) {
            for (document, slot) in rich_text::inline_emoji_rects(&rich, &out.galley, true) {
                let dest = slot.translate(out.galley_pos.to_vec2());
                if child.is_rect_visible(dest) {
                    app.emoji_panel.media.paint_inline_preview(
                        &child,
                        document,
                        dest,
                        power::effective(ui.ctx()).emoji_panel,
                        fg,
                    );
                }
            }
        }
        if count {
            ui.painter_at(row).text(
                pos2(rect.right() + 24., row.top() + baseline),
                Align2::RIGHT_CENTER,
                remaining.to_string(),
                FontId::proportional(12.),
                color(if remaining < 0 {
                    "attentionButtonFg"
                } else {
                    "windowSubTextFg"
                }),
            );
        }
        if (request || hit.gained_focus()) && !ui.clip_rect().contains_rect(row) {
            ui.scroll_to_rect(row, None);
        }
        if active {
            self.emoji(
                ui,
                app,
                pos2(row.right() - emoji, row.top() + baseline),
                key,
                text,
                data,
                max,
                false,
            );
        }
        row
    }
    pub(in crate::ui) fn note_id(&self) -> Id {
        self.id.with(Key::Description)
    }

    pub(in crate::ui) fn picker_open(&self) -> bool {
        self.picker.is_some()
    }

    pub(in crate::ui) fn note_emoji(
        &mut self, ui: &mut egui::Ui, app: &mut RAyugramApp, at: egui::Pos2,
        selection: Option<egui::text::CCursorRange>, text: &mut String, data: &mut DraftEmoji,
    ) {
        if let Some(selection) = selection {
            self.selection = Some(selection);
        }
        self.emoji(ui, app, at, Key::Description, text, data, usize::MAX, true);
    }

    fn emoji(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut RAyugramApp,
        at: egui::Pos2,
        key: Key,
        text: &mut String,
        data: &mut DraftEmoji,
        max: usize,
        note: bool,
    ) {
        let owner = self.key_id(key);
        let hit = ui
            .interact(
                Rect::from_center_size(at, Vec2::splat(30.)),
                owner.with("smile"),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let tint = color(if hit.hovered() || self.picker == Some(key) {
            "lightButtonFg"
        } else {
            "menuIconFg"
        });
        assets::paint_icon(
            ui.painter(),
            &app.assets.smile,
            Rect::from_center_size(at, Vec2::splat(40.)),
            tint,
        );
        ui.painter()
            .circle_stroke(at, 10., egui::Stroke::new(1.5, tint));
        if !ui.is_enabled() {
            self.picker = None;
            return;
        }
        if hit.clicked() && self.picker == Some(key) {
            self.picker = None;
        } else if hit.clicked()
            || hit.secondary_clicked()
            || hit.hovered() && ui.input(|i| i.pointer.is_moving())
        {
            self.picker = Some(key);
        }
        if self.picker != Some(key) {
            return;
        }
        let mut open = true;
        // The reference compares the toggle's top (not the pointer or
        // the field centre) with the midpoint of the box's outer widget.
        let screen = ui.ctx().content_rect();
        let below = !note || hit.rect.top() < screen.center().y;
        let available = if below {
            screen.bottom() - hit.rect.bottom()
        } else {
            hit.rect.top() - screen.top()
        };
        let popup = egui::Popup::from_response(&hit)
            .anchor(hit.rect.translate(vec2(50., 0.)))
            .align(if below { egui::RectAlign::BOTTOM_END } else { egui::RectAlign::TOP_END });
        let popup = if note { popup.align_alternatives(&[]) } else { popup };
        let popup = popup
            .gap(10.)
            .width(345.)
            .open_bool(&mut open)
            .frame(
                egui::Frame::new()
                    .fill(color("windowBg"))
                    .corner_radius(8)
                    .shadow(ui.visuals().popup_shadow),
            )
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(345.);
                if note {
                    emoji_panel::pick_note_emoji(ui, app, owner, available, below)
                } else {
                    let height = (ui.ctx().content_rect().height() - 180.).clamp(182., 322.);
                    emoji_panel::pick_field_emoji(ui, app, owner, height)
                }
            });
        let away = popup.as_ref().is_some_and(|p| {
            ui.input(|i| {
                i.pointer.hover_pos().is_some_and(|pt| {
                    !hit.rect.expand(12.).contains(pt) && !p.response.rect.expand(12.).contains(pt)
                })
            })
        });
        let choice = popup.and_then(|p| p.inner);
        if choice.is_some() || away || !open {
            self.picker = None;
            if (choice.is_some() || !note) && !ui.input(|i| i.pointer.any_pressed()) {
                ui.memory_mut(|m| m.request_focus(owner));
            }
        }
        let Some(choice) = choice else { return };
        let (fallback, document) = match choice {
            EmojiChoice::Plain(i) => (
                emoji_panel::emoji::text(i).unwrap_or_default().to_owned(),
                None,
            ),
            EmojiChoice::Custom(item) => {
                if !app.account.premium {
                    app.open_settings(crate::ui::SettingsPage::Premium);
                    app.store_settings.animated_emoji_preview();
                    return;
                }
                let value = (item.emoji.clone(), Some(item.doc.id()));
                emoji_panel::recent::custom(ui.ctx(), app, item);
                value
            }
        };
        if fallback.is_empty() {
            return;
        }
        let mut state = egui::TextEdit::load_state(ui.ctx(), owner).unwrap_or_default();
        let sel = self.selection.or_else(|| state.cursor.char_range());
        let byte = |n: usize| text.char_indices().nth(n).map_or(text.len(), |(i, _)| i);
        let (a, b) = sel
            .map(|r| {
                let [a, b] = r.sorted_cursors();
                (byte(a.index.0), byte(b.index.0))
            })
            .unwrap_or((text.len(), text.len()));
        let old = Utf16Range::new(utf16_len(&text[..a]), utf16_len(&text[a..b]));
        let len = utf16_len(&fallback);
        if utf16_len(text) - old.length + len > max {
            return;
        }
        text.replace_range(a..b, &fallback);
        data.replace(text, old, len);
        if let Some(id) = document {
            data.push(Utf16Range::new(old.offset, len), id);
        }
        let cursor = text[..a + fallback.len()].chars().count();
        self.selection = Some(egui::text::CCursorRange::one(egui::text::CCursor::new(
            cursor,
        )));
        state.cursor.set_char_range(self.selection);
        state.store(ui.ctx(), owner);
        ui.ctx().request_repaint();
    }
}

pub(super) fn split_lines(text: &mut String) -> Vec<String> {
    if !text.contains('\n') {
        return Vec::new();
    }
    let parts = text.split('\n').map(str::trim).collect::<Vec<_>>();
    let mut lines = parts
        .iter()
        .enumerate()
        .filter(|(i, s)| !s.is_empty() || i + 1 == parts.len())
        .map(|(_, s)| s.to_string());
    let Some(first) = lines.next() else {
        return Vec::new();
    };
    let rest = lines.collect::<Vec<_>>();
    if !rest.is_empty() {
        *text = first;
    }
    rest
}

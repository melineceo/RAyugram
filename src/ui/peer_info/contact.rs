//! EditContactBox. Keep this draft separate from the composer and import.
mod actions;
use super::*;
use crate::telegram::peer_info::contact::{self as api, Details, Submission};
use crate::telegram::settings_security::labels::{counted, tr};
use crate::text::composer::{ComposerDocument, DraftEmoji, MarkdownTokenKind};
use crate::ui::{
    calls::join,
    channel_settings::fields::Fields,
    chats::field::{FormInput, FormKind},
    controls, power,
    theme::semibold,
};
pub(super) use actions::{Prompt, changed, delete, prompt, share, shareable};

pub(super) struct Dialog {
    draft: Details,
    owner: (i64, u64),
    name: String,
    share: bool,
    first: Input,
    last: Input,
    note: Input,
    picker: Fields,
    focus: Option<Field>,
    invalid: Option<Field>,
    notice: Option<(Instant, String)>,
    pub(super) pending: Option<u64>,
    tools: actions::Tools,
}

#[derive(Default)]
struct Input {
    edit: FormInput,
    marks: DraftEmoji,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Field {
    First,
    Last,
    Note,
}

pub(super) fn details<'a>(app: &'a RAyugramApp, chat: &Chat) -> Option<&'a Details> {
    if app.ayu.streamer_mode
        || chat.id == app.account.id
        || chat.kind != ChatKind::Private
        || app
            .filter_dialogs
            .get(&chat.id)
            .is_some_and(|d| d.class == crate::telegram::filters::PeerClass::Contact)
    {
        return None;
    }
    app.peer_info
        .result
        .as_ref()?
        .as_ref()
        .ok()?
        .contact
        .as_deref()
        .filter(|d| d.user == chat.id && !d.existing)
}

pub(super) fn existing<'a>(app: &'a RAyugramApp, chat: &Chat) -> Option<&'a Details> {
    if app.ayu.streamer_mode
        || chat.kind != ChatKind::Private
        || chat.id == app.account.id
        || app.peer_info.chat != Some(chat.id)
    {
        return None;
    }
    app.peer_info
        .result
        .as_ref()?
        .as_ref()
        .ok()?
        .contact
        .as_deref()
        .filter(|d| d.user == chat.id && d.existing)
}

pub(super) fn edit(app: &mut RAyugramApp, chat: &Chat) {
    if let Some(draft) = existing(app, chat).cloned() {
        show_form(app, draft);
    }
}

pub(super) fn open(app: &mut RAyugramApp, chat: &Chat) {
    if let Some(draft) = details(app, chat).cloned() {
        show_form(app, draft);
    }
}

fn show_form(app: &mut RAyugramApp, draft: Details) {
    let empty = draft.first.trim().is_empty() && draft.last.trim().is_empty();
    let name = if draft.first.trim().is_empty() {
        &draft.last
    } else {
        &draft.first
    }
    .clone();
    let note = Input {
        marks: DraftEmoji::from_rich(&draft.note),
        ..Default::default()
    };
    app.peer_info.contact = Some(Box::new(Dialog {
        owner: (app.account.id, app.auth_generation),
        draft,
        name,
        share: false,
        first: Default::default(),
        last: Default::default(),
        note,
        picker: Default::default(),
        focus: Some(if empty { Field::First } else { Field::Last }),
        invalid: None,
        notice: None,
        pending: None,
        tools: Default::default(),
    }));
}

pub(super) fn receive(state: &mut State, result: Result<Page, String>) {
    if let Ok(Page::ContactAdded(first, last)) = result {
        let form = state.contact.take();
        let editing = form.as_ref().is_some_and(|f| f.draft.existing);
        if let Some(Ok(info)) = &mut state.result
            && let Some(draft) = info.contact.as_deref_mut()
        {
            draft.first = first.clone();
            draft.last = last.clone();
            draft.existing = true;
            draft.offer_share = false;
            if let Some(mut form) = form {
                let limit = form.draft.note.text.chars().count();
                form.pending = None;
                if let Some(data) = form.prepare(limit) {
                    draft.note = data.details.note;
                }
            }
        }
        let label = format!("{first} {last}").trim().to_owned();
        if let Some(peer) = state.linked.as_mut() {
            peer.title = label.clone();
        }
        if editing {
            return;
        }
        state.contact_notice = Some((
            Instant::now(),
            tr(
                "lng_new_contact_add_done",
                "{user} теперь в Ваших контактах",
            )
            .replace("{user}", if first.is_empty() { &label } else { &first }),
        ));
    } else if let Some(form) = state.contact.as_mut() {
        form.pending = None;
        form.notice = Some((
            Instant::now(),
            result
                .err()
                .unwrap_or_else(|| "Не удалось добавить контакт".into()),
        ));
    }
}

impl Dialog {
    fn nested(&self) -> bool {
        self.picker.picker_open()
            || self.tools.active()
            || self.first.edit.active()
            || self.last.edit.active()
            || self.note.edit.active()
    }

    fn prepare(&mut self, limit: usize) -> Option<Submission> {
        if self.pending.is_some() {
            return None;
        }
        if self.draft.first.trim().is_empty() && self.draft.last.trim().is_empty() {
            self.focus = Some(Field::First);
            self.invalid = self.focus;
            return None;
        }
        let text = &self.draft.note.text;
        let extra = api::excess(text, limit);
        if extra > 0 {
            self.focus = Some(Field::Note);
            self.invalid = self.focus;
            self.notice = Some((
                Instant::now(),
                counted(
                    "lng_contact_notes_limit_reached",
                    extra,
                    [
                        "Сократите заметку на {count} символ.",
                        "Сократите заметку на {count} символа.",
                        "Сократите заметку на {count} символов.",
                    ],
                ),
            ));
            return None;
        }
        let mut details = self.draft.clone();
        self.note.marks.update(text);
        // Notes support a subset of the composer markup. Leave unsupported
        // delimiters and whitespace intact, including after a rich paste.
        details.note.entities = self
            .note
            .marks
            .spans()
            .iter()
            .filter(|e| api::allowed(&e.kind))
            .cloned()
            .collect();
        if let Ok(mut doc) = ComposerDocument::from_rich(details.note.clone()) {
            use MarkdownTokenKind::*;
            doc.markdown
                .retain(|m| matches!(m.kind, Bold | Italic | Underline | Strike | Spoiler));
            if let Ok(note) = doc.apply_markdown() {
                details.note = note;
            }
        }
        Some(Submission {
            details,
            share_phone: self.share,
            limit,
        })
    }

    fn cover(&self, ui: &mut egui::Ui, app: &mut RAyugramApp, chat: &Chat, frame: Rect) {
        let at = frame.min;
        let photo = Rect::from_center_size(at + vec2(55., 54.), Vec2::splat(72.));
        app.request_avatar(chat.id);
        widgets::avatar(ui, photo, app.avatar_for(chat.id), &chat.title, chat.id);
        let width = frame.width() - 128.;
        let (label, _) = crate::ui::appearance::elided_text(
            ui,
            &chat.title,
            semibold(16.),
            color("windowFg"),
            width,
        );
        let name = ui.painter().text(
            at + vec2(109., 44.),
            Align2::LEFT_CENTER,
            label,
            semibold(16.),
            color("windowFg"),
        );
        let hit = ui.interact(
            name,
            ui.scope_id().with("contact-cover-name"),
            Sense::click(),
        );
        short::copy_menu(&hit, &[("Копировать имя", &chat.title)]);
        let hidden = self.draft.phone.is_empty();
        let phone = if hidden {
            "Номер скрыт".to_owned()
        } else {
            profile::format_phone(&self.draft.phone)
        };
        let slot = ui.painter().text(
            at + vec2(109., 66.),
            Align2::LEFT_CENTER,
            &phone,
            FontId::proportional(13.),
            color("windowSubTextFg"),
        );
        if !hidden {
            let hit = ui.interact(
                slot,
                ui.scope_id().with("contact-cover-phone"),
                Sense::click(),
            );
            short::copy_menu(&hit, &[("Копировать номер телефона", &phone)]);
        }
    }
}

struct InputSlot {
    id: egui::Id,
    bounds: Rect,
    label: &'static str,
    focus: bool,
    invalid: bool,
    note: bool,
}

impl Input {
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut RAyugramApp,
        text: &mut String,
        slot: InputSlot,
    ) -> (bool, bool, Option<egui::text::CCursorRange>) {
        let InputSlot {
            id,
            bounds,
            label,
            focus,
            invalid,
            note,
        } = slot;
        if focus && ui.is_enabled() {
            ui.memory_mut(|m| m.request_focus(id));
            ui.scroll_to_rect(bounds, None);
        }
        let (kind, max) = if note {
            (FormKind::ContactNote, usize::MAX)
        } else {
            (FormKind::Name, api::NAME_LIMIT)
        };
        let edited = self
            .edit
            .before(ui, app, id, text, &mut self.marks, kind, max);
        let enter = !note
            && ui.is_enabled()
            && ui.memory(|m| m.has_focus(id))
            && !self.edit.active()
            && !egui::Popup::is_any_open(ui.ctx())
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        let fg = color("windowFg");
        let font = FontId::proportional(14.);
        let colors = rich_text::TextColors::from_text(fg);
        let mut layout = |ui: &egui::Ui, b: &dyn egui::TextBuffer, w: f32| {
            if note && let Some(data) = self.marks.preview(b.as_str()) {
                rich_text::galley_with_emoji(
                    ui,
                    &data,
                    &colors,
                    w,
                    true,
                    14.,
                    &app.emoji_panel.media,
                )
            } else {
                ui.painter().layout(
                    b.as_str().to_owned(),
                    font.clone(),
                    fg,
                    if note { w } else { f32::INFINITY },
                )
            }
        };
        // notesFieldWithEmoji reserves a separate 30 px control. The
        // surrounding InputField must not also open its context menu there.
        let mut edit_bounds = bounds;
        if note {
            edit_bounds.max.x -= 30.;
        }
        let r = Rect::from_min_max(
            edit_bounds.min + vec2(0., 23.),
            edit_bounds.max - vec2(0., 4.),
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(r)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.shrink_clip_rect(r);
        child.visuals_mut().selection.bg_fill = color("msgInBgSelected");
        child.visuals_mut().selection.stroke.color = color("historyTextInFgSelected");
        child.spacing_mut().interact_size.y = 20.;
        let edit = if note {
            egui::TextEdit::multiline(&mut *text)
        } else {
            egui::TextEdit::singleline(&mut *text)
        };
        let out = edit
            .id(id)
            .font(font.clone())
            .text_color(fg)
            .margin(0.)
            .frame(egui::Frame::NONE)
            .desired_rows(1)
            .desired_width(r.width())
            .char_limit(max)
            .layouter(&mut layout)
            .show(&mut child);
        self.marks.update(text);
        self.edit.after(ui, &out, edit_bounds, &self.marks, kind);
        let focused = out.response.has_focus() || focus;
        let up = focused || !text.is_empty();
        let ink = color(if invalid {
            "attentionButtonFg"
        } else if focused {
            "windowActiveTextFg"
        } else {
            "windowSubTextFg"
        });
        ui.painter().text(
            bounds.min + vec2(0., if up { 13. } else { 33. }),
            Align2::LEFT_CENTER,
            label,
            semibold(if up { 13. } else { 14. }),
            ink,
        );
        let line = if focused || invalid { 2. } else { 1. };
        ui.painter().rect_filled(
            Rect::from_min_max(bounds.left_bottom() - vec2(0., line), bounds.max),
            0.,
            color(if invalid {
                "attentionButtonFg"
            } else if focused {
                "activeLineFg"
            } else {
                "inputBorderFg"
            }),
        );
        if note && let Some(rich) = self.marks.preview(text) {
            for (doc, slot) in rich_text::inline_emoji_rects(&rich, &out.galley, true) {
                let dest = slot.translate(out.galley_pos.to_vec2());
                if child.is_rect_visible(dest) {
                    app.emoji_panel.media.paint_inline_preview(
                        &child,
                        doc,
                        dest,
                        power::effective(ui.ctx()).emoji_panel,
                        fg,
                    );
                }
            }
        }
        (enter, edited || out.response.changed(), out.cursor_range)
    }
}

type Label = std::sync::Arc<egui::Galley>;

fn paragraph(ui: &egui::Ui, value: String, width: f32) -> Label {
    let mut job = egui::text::LayoutJob::simple(
        value,
        FontId::proportional(13.),
        color("windowSubTextFg"),
        width,
    );
    if let Some(section) = job.sections.first_mut() {
        section.format.line_height = Some(18.);
    }
    ui.painter().layout_job(job)
}

struct Layout {
    hint: Option<Label>,
    phone: Option<Label>,
    share: Option<Label>,
    extra: f32,
    height: f32,
    width: f32,
}

impl Layout {
    fn new(ui: &egui::Ui, form: &Dialog, width: f32) -> Self {
        let w = width - 38.;
        let phone = (!form.draft.existing && form.draft.phone.is_empty()).then(|| {
            paragraph(
                ui,
                format!(
                    "Номер телефона будет виден, когда {} добавит Вас в контакты.",
                    form.name
                ),
                w,
            )
        });
        let share = form.draft.offer_share.then(|| {
            paragraph(
                ui,
                format!(
                    "Вы можете разрешить {} видеть Ваш номер телефона.",
                    form.name
                ),
                w,
            )
        });
        let note = ui.painter().layout(
            form.draft.note.text.clone(),
            FontId::proportional(14.),
            color("windowFg"),
            w - 35.,
        );
        let extra = if note.rows.len() <= 1 {
            0.
        } else {
            (note.size().y - note.rows[0].rect().height()).max(0.)
        };
        let hint = actions::Tools::hint(ui, &form.draft, width);
        let height = 365.
            + extra
            + actions::Tools::height(&form.draft, hint.as_ref())
            + phone.as_ref().map_or(0., |g| g.size().y + 15.)
            + share.as_ref().map_or(0., |g| g.size().y + 52.);
        Self {
            hint,
            phone,
            share,
            extra,
            height,
            width,
        }
    }
}

fn limit_of(app: &RAyugramApp) -> usize {
    app.profile
        .as_ref()
        .map_or(api::DEFAULT_NOTE_LIMIT, |p| p.contact_note_limit)
}

impl Dialog {
    fn body(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut RAyugramApp,
        chat: &Chat,
        layout: &Layout,
    ) -> bool {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let frame = ui
            .allocate_exact_size(vec2(layout.width, layout.height), Sense::hover())
            .0;
        let at = frame.min;
        let width = frame.width();
        self.cover(ui, app, chat, frame);
        let owner = self.picker.note_id();
        let mut submit = false;
        let focus = self.focus;
        if !ui.is_sizing_pass() && !ui.input(|i| i.pointer.any_click()) {
            self.focus = None;
        }
        for (key, id, pos, label) in [
            (Field::First, owner.with("first"), 112., "Имя"),
            (Field::Last, owner.with("last"), 177., "Фамилия"),
            (Field::Note, owner, 263., "Заметка"),
        ] {
            let note = key == Field::Note;
            let bounds = Rect::from_min_size(
                at + vec2(19., pos),
                vec2(width - 38., if note { 50. + layout.extra } else { 51. }),
            );
            let slot = InputSlot {
                id,
                bounds,
                label,
                focus: focus == Some(key),
                invalid: self.invalid == Some(key),
                note,
            };
            let (field, text) = match key {
                Field::First => (&mut self.first, &mut self.draft.first),
                Field::Last => (&mut self.last, &mut self.draft.last),
                Field::Note => (&mut self.note, &mut self.draft.note.text),
            };
            let (enter, changed, selection) = field.show(ui, app, text, slot);
            if changed {
                self.invalid = None;
                self.notice = None;
                ui.ctx().request_repaint();
            }
            if note {
                let p = bounds.right_bottom() - vec2(15., 17.);
                self.picker
                    .note_emoji(ui, app, p, selection, text, &mut field.marks);
                let remaining = limit_of(app) as i64 - text.chars().count() as i64;
                if layout.extra > 0. && !text.is_empty() {
                    let color = color(if remaining < 0 {
                        "attentionButtonFg"
                    } else {
                        "windowSubTextFg"
                    });
                    let label = if remaining < 0 {
                        format!("−{}", (-remaining).min(999))
                    } else {
                        remaining.to_string()
                    };
                    ui.painter().text(
                        p - vec2(0., 25.),
                        Align2::CENTER_CENTER,
                        label,
                        FontId::proportional(11.),
                        color,
                    );
                }
            }
            if enter {
                if self.draft.first.trim().is_empty() && self.draft.last.trim().is_empty() {
                    self.focus = Some(Field::First);
                } else if key == Field::First {
                    self.focus = Some(Field::Last);
                } else {
                    submit = true;
                }
                ui.ctx().request_repaint();
            }
        }
        crate::ui::appearance::paint_divider(
            ui,
            Rect::from_min_size(at + vec2(0., 244.), vec2(width, 8.)),
        );
        let strip = Rect::from_min_size(at + vec2(0., 323. + layout.extra), vec2(width, 42.));
        crate::ui::appearance::paint_divider(ui, strip);
        ui.painter().text(
            strip.min + vec2(22., 17.),
            Align2::LEFT_CENTER,
            "Заметку видите только Вы.",
            FontId::proportional(13.),
            color("windowSubTextFg"),
        );
        let mut y = strip.bottom();
        self.tools
            .paint(ui, app, &self.draft, pos2(at.x, y), layout);
        y += actions::Tools::height(&self.draft, layout.hint.as_ref());
        if let Some(label) = &layout.phone {
            ui.painter().galley(
                pos2(at.x + 19., y + 10.),
                label.clone(),
                color("windowSubTextFg"),
            );
            y += label.size().y + 15.;
        }
        if let Some(label) = &layout.share {
            let area = Rect::from_min_size(pos2(at.x + 11., y + 2.), vec2(width + 22., 38.));
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(area)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            controls::checkbox(
                &mut child,
                owner.with("share"),
                &mut self.share,
                "Показать номер телефона",
                true,
            );
            ui.painter().galley(
                pos2(at.x + 19., y + 47.),
                label.clone(),
                color("windowSubTextFg"),
            );
        }
        submit
    }
}

pub(super) fn show(root: &mut egui::Ui, app: &mut RAyugramApp, chat: &Chat) {
    let Some(mut form) = app.peer_info.contact.take() else {
        return;
    };
    if form.owner != (app.account.id, app.auth_generation)
        || form.draft.user != chat.id
        || app.ayu.streamer_mode
    {
        return;
    }
    // A side profile occupies only the third column, but boxes use the
    // full content area of that same window, below its title bar.
    let mut body = crate::ui::window::body_rect(root);
    if app.peer_info.side {
        let viewport = root.ctx().content_rect();
        body.min.x = viewport.min.x;
        body.max.x = viewport.max.x;
    }
    let layout = Layout::new(root, &form, (body.width() - 20.).clamp(230., 364.));
    let size = vec2(
        layout.width,
        (layout.height + 102.).min(body.height() - 22.).max(180.),
    );
    // BoxLayerWidget handles Escape even with an active emoji search.
    // Text context menus keep their own independent Escape handling.
    if form.picker.picker_open()
        && !form.note.edit.active()
        && !form.first.edit.active()
        && !form.last.edit.active()
        && root.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        root.ctx().request_repaint();
        crate::ui::emoji_panel::release_query(root);
        return;
    }
    let nested = form.nested() || egui::Popup::is_any_open(root.ctx());
    let id = form.picker.note_id().with("edit-contact");
    let mut cancel = false;
    let mut save = false;
    let modal = egui::Modal::new(id)
        .area(
            egui::Modal::default_area(id)
                .default_size(size)
                .constrain_to(body),
        )
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(root.ctx(), |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let frame = ui.allocate_exact_size(size, Sense::hover()).0;
            join::heading(
                ui,
                frame,
                if form.draft.existing {
                    "Изменить контакт"
                } else {
                    "Новый контакт"
                },
            );
            let area = Rect::from_min_max(frame.min + vec2(0., 48.), frame.max - vec2(0., 54.));
            let mut content = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(area)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            content.shrink_clip_rect(area);
            if form.pending.is_some() || app.peer_info.contact_pending.is_some() {
                content.disable();
            }
            save = egui::ScrollArea::vertical()
                .id_salt(id)
                .auto_shrink([false, false])
                .show(&mut content, |ui| form.body(ui, app, chat, &layout))
                .inner;
            let (done, back) = join::footer(
                ui,
                frame,
                "Готово",
                form.pending.is_none() && app.peer_info.contact_pending.is_none(),
            );
            save |= done;
            cancel = back;
        });
    if let Some((at, msg)) = &form.notice
        && super::show_notice(root, *at, msg)
    {
        form.notice = None;
    }
    if app.peer_info.contact_action.is_some()
        || app.peer_info.contact_pending.is_some()
        || form.tools.overlay(root, app, chat)
    {
        app.peer_info.contact = Some(form);
        return;
    }
    if cancel || (!nested && !form.nested() && modal.should_close()) {
        root.ctx().request_repaint();
        return;
    }
    let valid = if form.draft.existing {
        existing(app, chat)
    } else {
        details(app, chat)
    };
    let data = if save && valid.is_some() {
        root.ctx().request_repaint();
        form.prepare(limit_of(app))
    } else {
        None
    };
    app.peer_info.contact = Some(form);
    if let Some(data) = data {
        request(app, chat.id, Request::AddContact(Box::new(data)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::TelegramHandle;
    use egui::{
        Event,
        PointerButton::{self, Primary, Secondary},
    };

    fn seed(ctx: &egui::Context) -> RAyugramApp {
        let mut app = RAyugramApp::isolated(ctx);
        app.account.id = 11;
        let mut peer = crate::app::test_dialog(42);
        peer.title = "Тест".into();
        app.peer_info.chat = Some(peer.id);
        app.peer_info.linked = Some(peer);
        app.peer_info.side = true;
        app.peer_info.result = Some(Ok(Info {
            contact: Some(Box::new(Details {
                user: 42,
                first: "Тест".into(),
                offer_share: true,
                ..Default::default()
            })),
            ..Default::default()
        }));
        app
    }

    fn frame(
        ctx: &egui::Context,
        app: &mut RAyugramApp,
        events: Vec<Event>,
    ) -> Vec<(String, Pos2)> {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1252., 1048.))),
                events,
                ..Default::default()
            },
            |ui| {
                let area = Rect::from_min_max(pos2(960., 24.), pos2(1252., 1048.));
                let mut column = ui.new_child(egui::UiBuilder::new().max_rect(area));
                column.shrink_clip_rect(area);
                super::super::draw_overlay(&mut column, app, false, true);
            },
        );
        out.textures_delta.clear();
        out.shapes
            .into_iter()
            .filter_map(|shape| match shape.shape {
                egui::Shape::Text(t) if shape.clip_rect.contains(t.pos) => {
                    Some((t.galley.text().to_owned(), t.pos + vec2(4., 7.)))
                }
                _ => None,
            })
            .collect()
    }

    fn locate(ctx: &egui::Context, app: &mut RAyugramApp, what: &str) -> Pos2 {
        for _ in 0..2 {
            frame(ctx, app, vec![]);
        }
        let labels = frame(ctx, app, vec![]);
        labels
            .iter()
            .find(|(label, _)| label == what)
            .unwrap_or_else(|| panic!("{what}: {labels:?}"))
            .1
    }

    fn press(ctx: &egui::Context, app: &mut RAyugramApp, at: Option<Pos2>, button: PointerButton) {
        for pressed in [true, false] {
            let events = if let Some(pos) = at {
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]
            } else {
                vec![Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    repeat: false,
                    pressed,
                    modifiers: Default::default(),
                }]
            };
            frame(ctx, app, events);
        }
        for _ in 0..3 {
            frame(ctx, app, vec![]);
        }
    }

    #[test]
    fn edit_contact_reserves_full_delete_row_and_expands_photo_hint_for_long_names() {
        let ctx = egui::Context::default();
        let mut app = seed(&ctx);
        let d = app
            .peer_info
            .result
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .contact
            .as_mut()
            .unwrap();
        d.existing = true;
        d.can_suggest = true;
        d.birthday_set = true;
        d.offer_share = false;
        d.phone = "000".into();
        let e = locate(&ctx, &mut app, "Изменить контакт");
        press(&ctx, &mut app, Some(e), Primary);
        let cancel = locate(&ctx, &mut app, "Отмена");
        let find_delete = |app: &mut RAyugramApp| {
            frame(&ctx, app, vec![])
                .into_iter()
                .find(|(label, p)| label == "Удалить контакт" && p.x < 900.)
                .unwrap()
                .1
        };
        let delete = find_delete(&mut app);
        assert!(
            (cancel.y - delete.y - 52.).abs() <= 3.,
            "{cancel:?}, {delete:?}"
        );
        app.peer_info.contact.as_mut().unwrap().draft.first = "Очень длинное имя ".repeat(4);
        let below = locate(&ctx, &mut app, "Отмена");
        let delete = find_delete(&mut app);
        assert!(below.y > cancel.y && below.y - delete.y >= 48.);
        press(&ctx, &mut app, Some(delete), Secondary);
        assert!(app.peer_info.contact_action.is_none());
        press(&ctx, &mut app, Some(delete), Primary);
        assert!(app.peer_info.contact_action.is_some());
        // Both the editor and the confirmation are painted. Exercise the
        // top dialog, whose footer sits above the editor's fixed footer.
        for _ in 0..2 {
            frame(&ctx, &mut app, vec![]);
        }
        let cancel = frame(&ctx, &mut app, vec![])
            .into_iter()
            .find(|(s, p)| s == "Отмена" && p.y < below.y - 70.)
            .unwrap()
            .1;
        press(&ctx, &mut app, Some(cancel), Primary);
        assert!(app.peer_info.contact_action.is_none());
        assert!(app.peer_info.contact.is_some());
    }

    #[test]
    fn existing_contact_has_three_actions_and_cancel_preserves_private_data() {
        let ctx = egui::Context::default();
        let mut app = seed(&ctx);
        let d = app
            .peer_info
            .result
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .contact
            .as_mut()
            .unwrap();
        d.existing = true;
        d.can_suggest = true;
        d.offer_share = false;
        d.phone = "000".into();
        d.note.text = "private".into();
        let (worker, mut rx) = TelegramHandle::capture();
        app.worker = Some(worker);
        let share = locate(&ctx, &mut app, "Поделиться контактом");
        let edit = locate(&ctx, &mut app, "Изменить контакт");
        let delete = locate(&ctx, &mut app, "Удалить контакт");
        assert_eq!(edit.y - share.y, 38.);
        assert_eq!(delete.y - edit.y, 38.);
        press(&ctx, &mut app, Some(edit), Secondary);
        assert!(app.peer_info.contact.is_none());
        press(&ctx, &mut app, Some(edit), Primary);
        let cancel = locate(&ctx, &mut app, "Отмена");
        assert!(app.peer_info.contact.as_ref().unwrap().draft.existing);
        press(&ctx, &mut app, Some(cancel), Primary);
        assert!(app.peer_info.contact.is_none());
        let delete = locate(&ctx, &mut app, "Удалить контакт");
        press(&ctx, &mut app, Some(delete), Primary);
        let cancel = locate(&ctx, &mut app, "Отмена");
        assert!(app.peer_info.contact_action.is_some());
        press(&ctx, &mut app, Some(cancel), Primary);
        assert!(app.peer_info.contact_action.is_none());
        let share = locate(&ctx, &mut app, "Поделиться контактом");
        press(&ctx, &mut app, Some(share), Primary);
        assert!(app.forwarding.selecting());
        assert!(
            !std::iter::from_fn(|| rx.try_recv().ok()).any(|command| matches!(
                command,
                Command::ShareLink(_)
                    | Command::PeerProfilePage {
                        request: Request::ContactChange(..) | Request::AddContact(_),
                        ..
                    }
            ))
        );
    }

    #[test]
    fn profile_menu_escape_and_cancel_keep_the_contact_private() {
        let ctx = egui::Context::default();
        let mut app = seed(&ctx);
        let (worker, mut rx) = TelegramHandle::capture();
        app.worker = Some(worker);
        let button = locate(&ctx, &mut app, "ДОБАВИТЬ КОНТАКТ");
        press(&ctx, &mut app, Some(button), Secondary);
        assert!(app.peer_info.contact.is_none());
        press(&ctx, &mut app, Some(button), Primary);
        let title = locate(&ctx, &mut app, "Новый контакт");
        assert!(
            (469.0..=475.).contains(&title.x) && (246.0..267.).contains(&title.y),
            "{title:?}"
        );
        assert!(!app.peer_info.contact.as_ref().unwrap().share);
        let name = locate(&ctx, &mut app, "Имя");
        press(&ctx, &mut app, Some(name + vec2(21., 19.)), Secondary);
        let items = frame(&ctx, &mut app, vec![]);
        assert!(
            items.iter().any(|(label, _)| label == "Выбрать всё"),
            "{items:?}"
        );
        assert!(!items.iter().any(|(label, _)| label == "Форматирование"));
        press(&ctx, &mut app, None, Primary);
        let note = locate(&ctx, &mut app, "Заметка");
        press(&ctx, &mut app, Some(note), Secondary);
        locate(&ctx, &mut app, "Форматирование");
        press(&ctx, &mut app, None, Primary);
        let cancel = locate(&ctx, &mut app, "Отмена");
        press(&ctx, &mut app, Some(cancel), Primary);
        assert!(app.peer_info.contact.is_none());
        assert_eq!(app.peer_info.chat, Some(42));
        assert!(
            !std::iter::from_fn(|| rx.try_recv().ok()).any(|cmd| matches!(
                cmd,
                Command::PeerProfilePage {
                    request: Request::AddContact(_),
                    ..
                }
            ))
        );
    }

    #[test]
    fn note_emoji_keyboard_search_and_escape_return_to_the_profile() {
        let ctx = egui::Context::default();
        let mut app = seed(&ctx);
        let chat = app.peer_info.linked.clone().unwrap();
        open(&mut app, &chat);
        let note = locate(&ctx, &mut app, "Заметка");
        press(&ctx, &mut app, Some(pos2(774., note.y)), Secondary);
        let query = locate(&ctx, &mut app, "Поиск");
        press(&ctx, &mut app, Some(query), Primary);
        frame(&ctx, &mut app, vec![Event::Text("heart".into())]);
        let found = locate(&ctx, &mut app, "heart");
        assert!((found.y - query.y).abs() < 4., "search should own the text");
        press(&ctx, &mut app, None, Primary);
        assert!(app.peer_info.contact.is_none());
        assert_eq!(app.peer_info.chat, Some(42));
    }

    #[test]
    fn smile_opens_above_the_note_without_a_second_menu_and_escape_never_saves() {
        let ctx = egui::Context::default();
        let mut app = seed(&ctx);
        let chat = app.peer_info.linked.clone().unwrap();
        open(&mut app, &chat);
        let note = locate(&ctx, &mut app, "Заметка");
        let smile = pos2(774., note.y);
        press(&ctx, &mut app, Some(smile), Secondary);
        let dialog = app.peer_info.contact.as_ref().unwrap();
        assert!(dialog.picker.picker_open());
        assert!(!dialog.note.edit.active());
        let labels = frame(&ctx, &mut app, vec![]);
        assert!(!labels.iter().any(|(label, _)| label == "Форматирование"));
        let query = labels
            .iter()
            .find(|(label, _)| label == "Поиск")
            .expect("emoji search");
        assert!(query.1.y < note.y - 250., "{query:?}");
        press(&ctx, &mut app, Some(smile), Primary);
        assert!(!app.peer_info.contact.as_ref().unwrap().picker.picker_open());
        press(&ctx, &mut app, Some(smile), Secondary);
        press(&ctx, &mut app, None, Primary);
        assert!(app.peer_info.contact.is_none());
        assert_eq!(app.peer_info.chat, Some(42));
    }

    #[test]
    fn explicit_submit_is_routed_once_and_failure_keeps_the_same_draft() {
        let ctx = egui::Context::default();
        let mut app = seed(&ctx);
        let (worker, mut rx) = TelegramHandle::capture();
        app.worker = Some(worker);
        let chat = app.peer_info.linked.clone().unwrap();
        open(&mut app, &chat);
        let share = locate(&ctx, &mut app, "Показать номер телефона");
        press(&ctx, &mut app, Some(share), Secondary);
        assert!(!app.peer_info.contact.as_ref().unwrap().share);
        press(&ctx, &mut app, Some(share), Primary);
        assert!(app.peer_info.contact.as_ref().unwrap().share);
        let send = locate(&ctx, &mut app, "Готово");
        press(&ctx, &mut app, Some(send), Primary);
        press(&ctx, &mut app, Some(send), Primary);
        let mut commands = std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|cmd| match cmd {
            Command::PeerProfilePage {
                account: 11,
                chat: 42,
                token,
                request: Request::AddContact(data),
            } => Some((token, data)),
            _ => None,
        });
        let (token, data) = commands.next().expect("explicit save");
        assert!(data.share_phone && data.details.phone.is_empty() && data.details.user == 42);
        assert!(commands.next().is_none());
        assert!(app.peer_info.awaiting(token));
        app.peer_info
            .receive_page(token + 1, Ok(Page::ContactAdded("Чужой".into(), "".into())));
        assert!(app.peer_info.awaiting(token));
        app.peer_info.receive_page(token, Err("offline".into()));
        let form = app.peer_info.contact.as_ref().unwrap();
        assert!(form.pending.is_none() && form.share && form.notice.is_some());
        // Paint the re-enabled button before the next pointer press.
        let retry = locate(&ctx, &mut app, "Готово");
        press(&ctx, &mut app, Some(retry), Primary);
        let next = app.peer_info.contact.as_ref().unwrap().pending.unwrap();
        assert_ne!(next, token);
        app.peer_info
            .receive_page(next, Ok(Page::ContactAdded("Тест".into(), "".into())));
        assert!(app.peer_info.contact.is_none());
        assert!(details(&app, &chat).is_none());
    }

    #[test]
    fn only_note_styles_are_applied_and_code_stays_literal() {
        let ctx = egui::Context::default();
        let mut app = seed(&ctx);
        let chat = app.peer_info.linked.clone().unwrap();
        open(&mut app, &chat);
        let form = app.peer_info.contact.as_mut().unwrap();
        form.draft.note.text = "  **Тест** и `код`  ".into();
        assert!(form.prepare(7).is_none());
        let note = form.prepare(128).unwrap().details.note;
        assert_eq!(note.text, "  Тест и `код`  ");
        assert_eq!(note.entities.len(), 1);
        assert_eq!(note.entities[0].kind, EntityKind::Bold);
        assert_eq!(note.entities[0].range, Utf16Range::new(2, 4));
    }

    #[test]
    fn a_draft_cannot_follow_a_different_session_or_sender() {
        let ctx = egui::Context::default();
        let mut app = seed(&ctx);
        let chat = app.peer_info.linked.clone().unwrap();
        open(&mut app, &crate::app::test_dialog(51));
        assert!(app.peer_info.contact.is_none());
        open(&mut app, &chat);
        assert!(app.peer_info.contact.is_some());
        app.auth_generation += 1;
        frame(&ctx, &mut app, vec![]);
        assert!(app.peer_info.contact.is_none());
        app.ayu.streamer_mode = true;
        assert!(details(&app, &chat).is_none());
    }
}

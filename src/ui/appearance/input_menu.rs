//! The plain text field menu. Formatting is specific to the chat composer.
//! Never attach this helper to credential or password fields.
use crate::ui::theme::color;
use eframe::egui::{
    self, Align2, FontId, Response, Sense, Vec2,
    text::{CCursor, CCursorRange},
    vec2,
};

#[derive(Clone, Copy, PartialEq)]
pub(in crate::ui) enum Action {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Delete,
    Select,
}
use Action::*;

pub(in crate::ui) fn choices(
    response: &Response,
    at: egui::Pos2,
    undo: bool,
    redo: bool,
    selected: bool,
    paste: bool,
    all: bool,
) -> Option<Action> {
    let mut chosen = None;
    egui::Popup::context_menu(response)
        .at_position(at)
        .width(156.)
        .frame(crate::ui::chats::popup_frame().inner_margin(egui::Margin::symmetric(0, 8)))
        .show(|ui| {
            ui.set_width(156.);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for (a, label, hint, enabled) in [
                (Undo, "Отменить", "Ctrl+Z", undo),
                (Redo, "Повторить", "Ctrl+Y", redo),
                (Cut, "Вырезать", "Ctrl+X", selected),
                (Copy, "Копировать", "Ctrl+C", selected),
                (Paste, "Вставить", "Ctrl+V", paste),
                (Delete, "Удалить", "", selected),
                (Select, "Выбрать всё", "Ctrl+A", all),
            ] {
                if matches!(a, Cut | Select) {
                    let (r, _) = ui.allocate_exact_size(vec2(156., 11.), Sense::hover());
                    ui.painter()
                        .hline(r.x_range(), r.center().y, (1., color("menuSeparatorFg")));
                }
                let (r, hit) = ui.allocate_exact_size(vec2(156., 33.), Sense::click());
                let over = enabled && hit.hovered();
                if over {
                    ui.painter().rect_filled(r, 0., color("windowBgOver"));
                }
                let ink = |normal, hover| {
                    color(if !enabled {
                        "menuFgDisabled"
                    } else if over {
                        hover
                    } else {
                        normal
                    })
                };
                ui.painter().text(
                    r.left_center() + vec2(17., 0.),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(13.),
                    ink("windowFg", "windowFgOver"),
                );
                ui.painter().text(
                    r.right_center() - vec2(17., 0.),
                    Align2::RIGHT_CENTER,
                    hint,
                    FontId::proportional(13.),
                    ink("windowSubTextFg", "windowSubTextFgOver"),
                );
                if enabled && (hit.clicked() || hit.secondary_clicked()) {
                    chosen = Some(a);
                    ui.close();
                }
            }
        });
    chosen
}

fn paste_available() -> bool {
    #[cfg(all(windows, not(test)))]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn IsClipboardFormatAvailable(format: u32) -> i32;
        }
        // Ask Windows about CF_UNICODETEXT only. Read the contents on Paste.
        unsafe { IsClipboardFormatAvailable(13) != 0 }
    }
    #[cfg(any(not(windows), test))]
    {
        true
    }
}

fn apply(
    action: Action,
    range: &mut CCursorRange,
    text: &mut String,
    limit: usize,
    paste: Option<&str>,
    multiline: bool,
) {
    let cursor = range.as_sorted_char_range();
    let count = text.chars().count();
    let start = cursor.start.0.min(count);
    let end = cursor.end.0.min(count);
    if action == Select {
        *range = CCursorRange::two(CCursor::new(0), CCursor::new(count));
    } else if matches!(action, Cut | Delete | Paste) {
        let Some(insert) = (if action == Paste { paste } else { Some("") }) else {
            return;
        };
        let replaced: String = insert
            .chars()
            .map(|c| {
                if !multiline && matches!(c, '\r' | '\n') {
                    ' '
                } else {
                    c
                }
            })
            .take(limit.saturating_sub(count - (end - start)))
            .collect();
        let offset = |i| {
            text.char_indices()
                .nth(i)
                .map_or(text.len(), |(index, _)| index)
        };
        text.replace_range(offset(start)..offset(end), &replaced);
        *range = CCursorRange::one(CCursor::new(start + replaced.chars().count()));
    }
}

type Step = (CCursorRange, String);
type Log = egui::util::undoer::Undoer<Step>;

// Native egui snapshots include the caret. Moving it is not a text edit
// in a Desktop input, so never expose cursor-only points in the menu.
fn step(history: &mut Log, current: &Step, action: Action) -> Option<Step> {
    let mut point = current.clone();
    loop {
        let next = match action {
            Undo => history.undo(&point),
            Redo => history.redo(&point),
            _ => return None,
        }?;
        if next.1 != current.1 {
            return Some(next.clone());
        }
        point.clone_from(next);
    }
}

// These editors live for the lifetime of a single dialog. Use the same
// history for shortcuts and mouse commands, and discard it with the draft.
// A plain selection must not clear the redo stack.
#[derive(Default)]
pub(in crate::ui) struct History {
    log: Log,
    point: Option<Step>,
}

impl History {
    fn observe(&mut self, time: f64, selection: CCursorRange, text: &str) {
        if self.point.as_ref().is_none_or(|p| p.1 != text) {
            self.point = Some((selection, text.to_owned()));
        }
        if let Some(point) = &self.point {
            self.log.feed_state(time, point);
        }
    }

    pub(in crate::ui) fn checkpoint(&mut self) {
        if let Some(point) = &self.point {
            self.log.add_undo(point);
        }
    }

    pub(in crate::ui) fn field(
        &mut self,
        response: &Response,
        text: &mut String,
        limit: usize,
        multiline: bool,
    ) -> bool {
        menu(response, text, limit, multiline, Some(self))
    }
}

fn shortcut(response: &Response) -> Option<Action> {
    let ctx = &response.ctx;
    if !response.has_focus() || !response.enabled() || egui::Popup::is_any_open(ctx) {
        return None;
    }
    ctx.input_mut(|i| {
        let cmd = egui::Modifiers::COMMAND;
        if i.consume_key(cmd | egui::Modifiers::SHIFT, egui::Key::Z)
            || i.consume_key(cmd, egui::Key::Y)
        {
            Some(Redo)
        } else if i.consume_key(cmd, egui::Key::Z) {
            Some(Undo)
        } else {
            None
        }
    })
}

pub(in crate::ui) fn show(response: &Response, text: &mut String, limit: usize) -> bool {
    menu(response, text, limit, false, None)
}

fn menu(
    response: &Response,
    text: &mut String,
    limit: usize,
    multiline: bool,
    mut tracked: Option<&mut History>,
) -> bool {
    let ctx = &response.ctx;
    let popup = egui::Popup::default_response_id(response);
    let open = egui::Popup::is_id_open(ctx, popup);
    let secondary = response.hovered()
        && ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary));
    let active = response.has_focus() || secondary || response.secondary_clicked() || open;
    if !active
        && tracked
            .as_ref()
            .is_none_or(|history| history.point.is_some())
    {
        return false;
    }
    let Some(mut state) = egui::TextEdit::load_state(ctx, response.id) else {
        return false;
    };
    let selection_key = response.id.with("plain-edit-selection");
    let keyboard = if let Some(history) = tracked.as_deref_mut() {
        // TextEdit receives the key first. Empty its native stack after each
        // pass so it never performs a second undo of its own.
        state.clear_undoer();
        if history.point.is_none() {
            ctx.data_mut(|d| d.remove::<CCursorRange>(selection_key));
        }
        shortcut(response)
    } else {
        None
    };
    // egui puts the caret at any pointer press. Desktop keeps the selected
    // range under a context click. Retain only character indices, never text.
    if (secondary || open)
        && let Some(previous) = ctx.data(|d| d.get_temp::<CCursorRange>(selection_key))
    {
        let span = previous.as_sorted_char_range();
        if span.end.0 <= text.chars().count()
            && (open
                || (!previous.is_empty()
                    && state
                        .cursor
                        .char_range()
                        .is_some_and(|r| (span.start..=span.end).contains(&r.primary.index))))
        {
            state.cursor.set_char_range(Some(previous));
            state.clone().store(ctx, response.id);
        }
    }
    let selection = state
        .cursor
        .char_range()
        .unwrap_or_else(|| CCursorRange::one(CCursor::new(text.chars().count())));
    if let Some(history) = tracked.as_deref_mut() {
        history.observe(ctx.input(|i| i.time), selection, text);
    }
    if !response.secondary_clicked() && !open && keyboard.is_none() {
        ctx.data_mut(|d| d.insert_temp(selection_key, selection));
        return false;
    }
    if response.secondary_clicked() {
        ctx.data_mut(|d| d.insert_temp(selection_key, selection));
    }
    let snapshot = tracked
        .as_ref()
        .and_then(|h| h.point.clone())
        .unwrap_or_else(|| (selection, text.clone()));
    let managed = tracked.is_some();
    let mut native = state.undoer();
    let history = tracked.as_deref_mut().map_or(&mut native, |h| &mut h.log);
    let selected = !selection.is_empty();
    let key = response.id.with("edit-popup-pointer");
    if response.secondary_clicked() {
        let position = response
            .interact_pointer_pos()
            .unwrap_or(response.rect.center())
            + vec2(5., 0.);
        ctx.data_mut(|d| d.insert_temp(key, (position, paste_available())));
        response.request_focus();
    }
    let chosen = if keyboard.is_some() {
        keyboard
    } else {
        let Some((at, paste)) = ctx.data(|d| d.get_temp::<(egui::Pos2, bool)>(key)) else {
            return false;
        };
        // For managed fields the log contains only actual text changes.
        let undo = history.has_undo(&snapshot)
            && (managed || step(&mut history.clone(), &snapshot, Undo).is_some());
        let redo = history.has_redo(&snapshot)
            && (managed || step(&mut history.clone(), &snapshot, Redo).is_some());
        choices(response, at, undo, redo, selected, paste, !text.is_empty())
    };
    let Some(action) = chosen else { return false };

    let mut cursor = selection;
    if matches!(action, Undo | Redo) {
        if let Some((range, value)) = step(history, &snapshot, action) {
            cursor = range;
            *text = value;
        }
    } else {
        if matches!(action, Cut | Copy) {
            let range = cursor.as_sorted_char_range();
            ctx.copy_text(
                text.chars()
                    .skip(range.start.0)
                    .take(range.end.0 - range.start.0)
                    .collect(),
            );
        }
        let source = (action == Paste)
            .then(|| {
                arboard::Clipboard::new()
                    .and_then(|mut c| c.get_text())
                    .ok()
            })
            .flatten();
        if matches!(action, Paste | Delete | Cut) {
            history.add_undo(&snapshot);
        }
        let source = source.map(|s| s.replace("\r\n", "\n").replace('\r', "\n"));
        apply(
            action,
            &mut cursor,
            text,
            limit,
            source.as_deref(),
            multiline,
        );
    }
    if let Some(h) = tracked {
        h.observe(ctx.input(|i| i.time), cursor, text);
    } else {
        state.set_undoer(native);
    }
    state.cursor.set_char_range(Some(cursor));
    state.store(ctx, response.id);
    ctx.data_mut(|d| d.insert_temp(selection_key, cursor));
    response.request_focus();
    *text != snapshot.1
}

#[cfg(test)]
#[test]
fn plain_input_menu_preserves_unicode_selection_and_limit() {
    let mut text = String::from("Имя🦊");
    let mut cursor = CCursorRange::two(CCursor::new(4), CCursor::new(2));
    apply(Paste, &mut cursor, &mut text, 4, Some("ена"), false);
    assert_eq!(text, "Имен");
    apply(Select, &mut cursor, &mut text, 4, None, false);
    let range = cursor.as_sorted_char_range();
    assert_eq!(range.start.0..range.end.0, 0..4);
    apply(Delete, &mut cursor, &mut text, 4, None, false);
    assert!(text.is_empty());
    apply(Paste, &mut cursor, &mut text, 4, Some("А\nБ"), true);
    assert_eq!(text, "А\nБ");
}

#[test]
#[cfg(test)]
fn native_menu_skips_cursor_only_undo_points() {
    let at = |index, text: &str| (CCursorRange::one(CCursor::new(index)), text.to_owned());
    let mut log = Log::default();
    log.add_undo(&at(5, "канал"));
    log.add_undo(&at(0, "канал"));
    assert_eq!(step(&mut log.clone(), &at(2, "канал"), Undo), None);
    let edited = at(6, "канал🦊");
    let old = step(&mut log, &edited, Undo).unwrap();
    assert_eq!(old.1, "канал");
    assert_eq!(step(&mut log, &old, Redo), Some(edited));
}

#[cfg(test)]
#[test]
fn dialog_undo_and_redo_survive_select_all_but_not_reopening_the_editor() {
    use egui::{Event, Key, Modifiers};
    let ctx = egui::Context::default();
    let id = egui::Id::unique("peer-editor-test");
    let mut history = History::default();
    let mut text = "канал".to_owned();
    let frame = |history: &mut History, text: &mut String, events| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                let response = ui.add(egui::TextEdit::singleline(text).id(id));
                response.request_focus();
                history.field(&response, text, 32, false);
            },
        );
        output.textures_delta.clear();
    };
    let ctrl = |key| Event::Key {
        key,
        physical_key: None,
        modifiers: Modifiers::COMMAND,
        pressed: true,
        repeat: false,
    };
    frame(&mut history, &mut text, vec![]);
    frame(&mut history, &mut text, vec![ctrl(Key::A)]);
    assert!(!history.log.has_undo(history.point.as_ref().unwrap()));
    frame(&mut history, &mut text, vec![Event::Text("бот🐱".into())]);
    assert_eq!(text, "бот🐱");
    frame(&mut history, &mut text, vec![ctrl(Key::Z)]);
    assert_eq!(text, "канал");
    frame(&mut history, &mut text, vec![ctrl(Key::A)]);
    assert!(history.log.has_redo(history.point.as_ref().unwrap()));
    frame(&mut history, &mut text, vec![ctrl(Key::Y)]);
    assert_eq!(text, "бот🐱");
    history = History::default();
    text = "другой канал".into();
    frame(&mut history, &mut text, vec![]);
    frame(&mut history, &mut text, vec![ctrl(Key::Z)]);
    assert_eq!(text, "другой канал");
}

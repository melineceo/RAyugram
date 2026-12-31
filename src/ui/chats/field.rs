//! Desktop InputField integration. The selection, menu and undo stack belong
//! to one composer in one viewport, even when the same account has several.
pub(in crate::ui) mod clipboard;
pub(in crate::ui) mod dialogs;
mod menu;
mod form;
pub(in crate::ui) use form::{FormInput, FormKind};
pub(crate) mod spelling;
pub(in crate::ui) mod style;

use super::{ComposeMode, RAyugramApp as App};
use crate::text::{
    composer::DraftEmoji,
    entities::{EntityKind, TextWithEntities},
    offsets::{Utf16Map, Utf16Range, utf16_len},
};
use crate::ui::{send_files, theme::color};
use eframe::egui::{
    self, Id, Key, Ui,
    text::{CCursor, CCursorRange},
    text_edit::TextEditState,
};
use egui::util::undoer::Undoer;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Action {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Delete,
    Format,
    All,
    Dictionary(spelling::Change),
    Correct(usize),
    Bold,
    Italic,
    Underline,
    Strike,
    Quote,
    Code,
    Spoiler,
    Link,
    Date,
    Clear,
}
impl Action {
    fn shortcut(k: Key, m: egui::Modifiers) -> Option<Self> {
        if m.alt || !(m.command || m.ctrl) {
            return None;
        }
        Some(match (k, m.shift) {
            (Key::Z, false) => Self::Undo,
            (Key::Z, true) | (Key::Y, false) => Self::Redo,
            (Key::B, false) => Self::Bold,
            (Key::I, false) => Self::Italic,
            (Key::U, false) => Self::Underline,
            (Key::X, true) => Self::Strike,
            (Key::Period, true) => Self::Quote,
            (Key::M, true) => Self::Code,
            (Key::P, true) => Self::Spoiler,
            (Key::K, false) => Self::Link,
            (Key::D, true) => Self::Date,
            (Key::N, true) => Self::Clear,
            _ => return None,
        })
    }
    fn style(self) -> Option<EntityKind> {
        Some(match self {
            Self::Bold => EntityKind::Bold,
            Self::Italic => EntityKind::Italic,
            Self::Underline => EntityKind::Underline,
            Self::Strike => EntityKind::Strike,
            Self::Quote => EntityKind::Blockquote { collapsed: false },
            Self::Code => EntityKind::Code,
            Self::Spoiler => EntityKind::Spoiler,
            _ => return None,
        })
    }
}
#[derive(Clone)]
struct Snapshot {
    draft: DraftEmoji,
    cursor: CCursorRange,
}
// Cursor moves alone must never create undo points.
impl PartialEq for Snapshot {
    fn eq(&self, other: &Self) -> bool {
        self.draft == other.draft
    }
}
impl Snapshot {
    fn range(&self) -> Utf16Range {
        let text = self.draft.text();
        let [a, b] = self.cursor.sorted_cursors();
        let start = text.chars().take(a.index.0).map(char::len_utf16).sum();
        let length = text
            .chars()
            .skip(a.index.0)
            .take(b.index.0 - a.index.0)
            .map(char::len_utf16)
            .sum();
        Utf16Range::new(start, length)
    }
    fn select(&mut self, r: Utf16Range) {
        let map = Utf16Map::new(self.draft.text());
        let Ok(bytes) = map.range_to_utf8(r) else {
            return;
        };
        let at = |b| CCursor::new(self.draft.text()[..b].chars().count());
        self.cursor = if self.cursor.is_sorted() {
            CCursorRange::two(at(bytes.end), at(bytes.start))
        } else {
            CCursorRange::two(at(bytes.start), at(bytes.end))
        };
    }
    fn enabled(&self, a: Action, undo: &Undoer<Self>, paste: bool) -> bool {
        match a {
            Action::All => !self.draft.text().is_empty(),
            Action::Dictionary(_) | Action::Correct(_) => true,
            Action::Undo => undo.has_undo(self),
            Action::Redo => undo.has_redo(self),
            Action::Paste => paste,
            Action::Link | Action::Format => true,
            Action::Date => {
                !self.cursor.is_empty()
                    || self
                        .draft
                        .link_at(self.range())
                        .is_some_and(|e| matches!(e.kind, EntityKind::FormattedDate { .. }))
            }
            Action::Clear => {
                !self.cursor.is_empty()
                    && self
                        .draft
                        .spans()
                        .iter()
                        .any(|e| e.range.intersection(self.range()).is_some())
            }
            _ => !self.cursor.is_empty(),
        }
    }
    fn replace(&mut self, r: Utf16Range, content: TextWithEntities) {
        if let Some(end) = self.draft.splice(r, content) {
            self.select(Utf16Range::new(end, 0));
        }
    }
    fn store_cursor(&self, ui: &Ui, id: Id) {
        let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
        state.cursor.set_char_range(Some(self.cursor));
        state.clear_undoer();
        state.store(ui.ctx(), id);
        ui.memory_mut(|m| m.request_focus(id));
    }
    fn store(&self, ui: &Ui, id: Id, app: &mut App, chat: i64, text: &mut String) {
        self.store_cursor(ui, id);
        let target = (chat, app.composer_format_topic(chat));
        *text = self.draft.text().to_owned();
        app.composer_emoji.insert(target, self.draft.clone());
        ui.ctx().request_repaint();
    }
}
#[derive(PartialEq, Eq)]
struct Target {
    account: i64,
    generation: u64,
    chat: i64,
    topic: Option<i32>,
    direct: Option<i64>,
    editing: Option<i32>,
}
impl Target {
    fn new(app: &App, chat: i64) -> Self {
        Self {
            account: app.account.id,
            generation: app.auth_generation,
            chat,
            topic: app.composer_format_topic(chat),
            direct: app.direct_topics.selected,
            editing: app
                .compose_message
                .as_ref()
                .filter(|(id, _, mode)| *id == chat && *mode == ComposeMode::Edit)
                .map(|(_, m, _)| m.id),
        }
    }
}
#[derive(Default)]
pub(crate) struct State {
    target: Option<Target>,
    undo: Undoer<Snapshot>,
    popup: Option<menu::Menu>,
    dialog: Option<dialogs::Editor>,
    restore: Option<Snapshot>,
    pending: Option<Action>,
    menu_cursor: Option<CCursorRange>,
    spelling: spelling::State,
    styled: Option<style::Pending>,
}
impl State {
    pub(super) fn menu_selection(&self) -> Option<CCursorRange> {
        self.menu_cursor.filter(|r| !r.is_empty())
    }
    pub(super) fn menu_open(&self) -> bool {
        self.popup.is_some()
    }
    pub(crate) fn active(&self) -> bool {
        self.popup.is_some() || self.dialog.is_some()
    }
    fn run(
        &mut self,
        ui: &Ui,
        app: &mut App,
        chat: Option<i64>,
        s: &mut Snapshot,
        a: Action,
        paste: Option<String>,
    ) {
        if !s.enabled(a, &self.undo, true) {
            return;
        }
        if let Action::Dictionary(change)=a {
            self.spelling.change(app,change,s);
            return;
        }
        let range = s.range();
        if !matches!(a, Action::Undo | Action::Redo | Action::All | Action::Copy) {
            self.undo.add_undo(s);
        }
        match a {
            Action::Undo => {
                if let Some(old) = self.undo.undo(s) {
                    *s = old.clone();
                }
            }
            Action::Redo => {
                if let Some(new) = self.undo.redo(s) {
                    *s = new.clone();
                }
            }
            Action::Cut | Action::Copy | Action::Delete => {
                if a != Action::Delete
                    && let Some(value) = s.draft.selection(range)
                {
                    clipboard::copy(ui.ctx(), &value, app.account.id);
                }
                if a != Action::Copy {
                    s.replace(range, TextWithEntities::default());
                }
            }
            Action::Paste => {
                let value = match chat {
                    Some(chat) => clipboard::paste(app, chat, s.draft.text(), paste),
                    None => clipboard::paste_text(app, None, paste),
                };
                if let Some(value) = value {
                    s.replace(range, value);
                }
            }
            Action::All => s.cursor = CCursorRange::select_all_str(s.draft.text()),
            Action::Link | Action::Date => {
                self.dialog = dialogs::Editor::new(s.clone(), a == Action::Date);
            }
            Action::Format => {}
            Action::Correct(n) => if let Some(word)=self.spelling.word.take() {word.replace(s,n);},
            _ => {
                if let Some(new) = s.draft.toggle(range, a.style()) {
                    s.select(new);
                }
            }
        }
    }
}
fn cursor(ui: &Ui, id: Id, text: &str) -> CCursorRange {
    TextEditState::load(ui.ctx(), id)
        .and_then(|s| s.cursor.char_range())
        .unwrap_or_else(|| CCursorRange::one(CCursor::end_of_str(text)))
}

pub(super) fn before(ui: &Ui, app: &mut App, chat: i64, id: Id, text: &mut String) -> bool {
    let mut changed = false;
    let mut st = std::mem::take(&mut app.field_editor);
    let spelling=cfg!(windows)&&app.settings.system_spellcheck;
    if !spelling {st.spelling=Default::default();}
    let target = Target::new(app, chat);
    if st.target.as_ref() != Some(&target) {
        st = State {
            target: Some(target),
            ..Default::default()
        };
        let mut edit = TextEditState::load(ui.ctx(), id).unwrap_or_default();
        edit.clear_undoer();
        edit.cursor
            .set_char_range(Some(CCursorRange::one(CCursor::end_of_str(text))));
        edit.store(ui.ctx(), id);
    }
    let key = (chat, app.composer_format_topic(chat));
    let draft = app.composer_emoji.entry(key).or_default();
    draft.update(text);
    let mut snap = Snapshot {
        draft: draft.clone(),
        cursor: cursor(ui, id, text),
    };
    // Egui relinquishes the text field's focus while pressing a menu row.
    // Keep the original range through the following release, including a
    // press and release delivered in the same event batch.
    if st.popup.is_none() && ui.input(|i| i.pointer.secondary_pressed()) {
        st.menu_cursor = Some(snap.cursor);
    }
    st.undo.feed_state(ui.input(|i| i.time), &snap);
    if let Some(result)=style::take_result(app,&mut st,&snap){
        st.undo.add_undo(&snap);
        st.restore=Some(result);
        changed=true;
    }
    if let Some(menu) = st.popup.as_mut() {
        menu.keys(ui, &snap, &st.undo);
    }
    if st.restore.is_some() && ui.memory(|m| m.top_modal_layer().is_some()) {
        // The closing dialog still owns focus until egui finishes this frame.
        ui.ctx().request_repaint();
    } else if let Some(result) = st.restore.take() {
        result.store(ui, id, app, chat, text);
    } else {
        let mut action = st.pending.take();
        let mut paste = None;
        if action.is_none()
            && !st.active()
            && ui.memory(|m| m.has_focus(id) && m.top_modal_layer().is_none())
            && !egui::Popup::is_any_open(ui.ctx())
            && !app.emoji_panel.manager.active()
        {
            ui.input_mut(|input| {
                if input
                    .events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Ime(_)))
                {
                    return;
                }
                input.events.retain(|e| {
                    if spelling && matches!(e,egui::Event::Key{key:Key::Space,pressed:true,modifiers,..} if modifiers.ctrl){
                        st.spelling.keyboard=true;
                        return false;
                    }
                    if action.is_some() {
                        return true;
                    }
                    action = match e {
                        egui::Event::Copy => Some(Action::Copy),
                        egui::Event::Cut => Some(Action::Cut),
                        egui::Event::Paste(v) if !v.is_empty() => {
                            paste = Some(v.clone());
                            Some(Action::Paste)
                        }
                        egui::Event::Key {
                            key,
                            pressed: true,
                            modifiers,
                            ..
                        } => Action::shortcut(*key, *modifiers),
                        _ => None,
                    };
                    action.is_none()
                })
            });
        }
        if let Some(a) = action {
            st.run(ui, app, Some(chat), &mut snap, a, paste);
            changed = snap.draft.text() != text
                && matches!(a, Action::Paste | Action::Cut | Action::Delete | Action::Correct(_));
            snap.store(ui, id, app, chat, text);
        }
    }
    app.field_editor = st;
    changed
}

pub(super) fn after(
    ui: &Ui,
    app: &mut App,
    chat: i64,
    output: &egui::text_edit::TextEditOutput,
    rect: egui::Rect,
    text: &str,
) {
    let Some(draft) = app.composer_emoji.get(&(chat, app.composer_format_topic(chat))) else {
        return;
    };
    let state = &mut app.field_editor;
    if state.dialog.is_some() {
        return;
    }
    let context = ui.input(|i| i.pointer.secondary_down() || i.pointer.secondary_clicked())
        && ui.rect_contains_pointer(rect);
    let requested = context && ui.input(|i| i.pointer.secondary_clicked());
    let new_menu = if cfg!(windows) && app.settings.system_spellcheck {
        state.spelling.watch(ui,draft,output,rect);
        state.spelling.menu(ui,draft,output,requested,&app.settings.spelling_words)
    } else if requested {
        ui.input(|i|i.pointer.interact_pos()).map(menu::Menu::new)
    } else {None};
    context_menu(state, ui, output, text, draft, context, new_menu);
}

fn context_menu(
    state: &mut State,
    ui: &Ui,
    output: &egui::text_edit::TextEditOutput,
    text: &str,
    draft: &DraftEmoji,
    context: bool,
    new_menu: Option<menu::Menu>,
) {
    let id = output.response.id;
    if (state.popup.is_some() || context)
        && let Some(range) = state.menu_cursor
    {
        let mut edit = output.state.clone();
        edit.cursor.set_char_range(Some(range));
        edit.store(ui.ctx(), id);
    }
    let open=new_menu.is_some();
    if let Some(menu)=new_menu {
        state.popup = Some(menu);
        egui::Popup::open_id(ui.ctx(), id.with("field-menu"));
        output.response.request_focus();
    }
    if let Some(menu) = state.popup.as_mut() {
        let snap = Snapshot {
            draft: draft.clone(),
            cursor: cursor(ui, id, text),
        };
        let (choice, done) = menu.show(ui, id, &snap, &state.undo, open);
        if !done {
            output.response.request_focus();
        }
        if done {
            // Escape can surrender keyboard focus at the end of this frame.
            // Reapply the range once the popup is no longer consuming events.
            if choice.is_none() && menu.dismissed_by_escape() {
                state.restore = Some(snap);
            }
            state.popup = None;
            state.menu_cursor = None;
            state.pending = choice;
            egui::Popup::close_id(ui.ctx(), id.with("field-menu"));
            if choice.is_some() || !ui.input(|i| i.pointer.any_pressed()) {
                output.response.request_focus();
            }
            ui.ctx().request_repaint();
        }
    }
}

pub(super) fn overlay(ui: &Ui, app: &mut App) {
    spelling::finish(app);
    let Some(mut dialog) = app.field_editor.dialog.take() else {
        return;
    };
    let Some(scope) = app.field_editor.target.as_ref() else {
        return;
    };
    if *scope != Target::new(app, scope.chat) {
        return;
    }
    if let Some(result) = dialog.show(ui) {
        app.field_editor.restore = Some(result);
        ui.ctx().request_repaint();
    } else {
        app.field_editor.dialog = Some(dialog);
    }
}

//! Polls and contact fields use InputField edit commands but have
//! no composer target. Each field owns its selection, undo and link editor.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum FormKind {
    Description,
    Welcome,
    Solution,
    Name,
    ContactNote,
}

impl FormKind {
    fn allows(self, action: Action) -> bool {
        use Action::*;
        match self {
            Self::Description | Self::Welcome => true,
            Self::Solution => action != Quote,
            Self::Name => matches!(action, Undo | Redo | Cut | Copy | Paste | Delete | All),
            Self::ContactNote => {
                Self::Name.allows(action)
                    || matches!(action, Bold | Italic | Underline | Strike | Spoiler | Clear)
            }
        }
    }
}

#[derive(Default)]
pub(in crate::ui) struct FormInput(State);

impl FormInput {
    pub(in crate::ui) fn paste_attachment(&mut self,ui:&Ui,id:Id)->bool{
        if !ui.is_enabled(){return false}
        let keyboard= !self.0.active() && ui.memory(|m|m.has_focus(id)) && ui.input(|i|
            (i.modifiers.command && i.key_pressed(egui::Key::V)) ||
            (i.modifiers.shift && i.key_pressed(egui::Key::Insert)));
        if !(keyboard || self.0.pending==Some(Action::Paste)) || clipboard::text_available() || !clipboard::available(){ return false; }
        if self.0.pending==Some(Action::Paste){
            self.0.pending=None;
            return true;
        }
        if self.0.active() || !ui.memory(|m|m.has_focus(id)){ return false; }
        ui.input_mut(|i|i.consume_key(egui::Modifiers::CTRL,egui::Key::V) ||
            i.consume_key(egui::Modifiers::SHIFT,egui::Key::Insert))
    }

    pub(in crate::ui) fn active(&self) -> bool {
        self.0.active() || self.0.pending.is_some() || self.0.restore.is_some()
    }

    pub(in crate::ui) fn nested(&mut self, root: &Ui) -> bool {
        let Some(dialog) = self.0.dialog.as_mut() else {
            return false;
        };
        if let Some(result) = dialog.show(root) {
            self.0.restore = Some(result);
            self.0.dialog = None;
            root.ctx().request_repaint();
        }
        true
    }

    pub(in crate::ui) fn before(
        &mut self,
        ui: &Ui,
        app: &mut App,
        id: Id,
        text: &mut String,
        draft: &mut DraftEmoji,
        kind: FormKind,
        max: usize,
    ) -> bool {
        let state = &mut self.0;
        draft.update(text);
        let mut snap = Snapshot {
            draft: draft.clone(),
            cursor: cursor(ui, id, text),
        };
        if state.popup.is_none() && ui.input(|i| i.pointer.secondary_pressed()) {
            state.menu_cursor = Some(snap.cursor);
        }
        state.undo.feed_state(ui.input(|i| i.time), &snap);
        if let Some(menu) = state.popup.as_mut() {
            menu.keys(ui, &snap, &state.undo);
        }
        if let Some(restore) = state.restore.take() {
            snap = restore;
        } else {
            let mut action = state.pending.take();
            let mut paste = None;
            if action.is_none()
                && !state.active()
                && ui.is_enabled()
                && ui.memory(|m| m.has_focus(id))
                && !egui::Popup::is_any_open(ui.ctx())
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
                    });
                });
            }
            let Some(action) = action else { return false };
            if !kind.allows(action) {
                return false;
            }
            state.run(ui, app, None, &mut snap, action, paste);
        }
        if snap.draft.text().chars().count() > max {
            let end = snap
                .draft
                .text()
                .chars()
                .take(max)
                .map(char::len_utf16)
                .sum::<usize>();
            snap.replace(
                Utf16Range::new(end, utf16_len(snap.draft.text()) - end),
                Default::default(),
            );
        }
        // A rich clipboard can contain links or block entities even if that
        // operation was absent from this field's formatting submenu.
        if matches!(kind, FormKind::Name | FormKind::ContactNote) {
            let mut rich = TextWithEntities {
                text: snap.draft.text().to_owned(),
                entities: snap.draft.spans().to_vec(),
            };
            if kind == FormKind::Name {
                rich.text = rich.text.replace(['\r', '\n', '\u{2028}', '\u{2029}'], " ");
                rich.entities.clear();
            } else {
                rich.entities
                    .retain(|e| crate::telegram::peer_info::contact::allowed(&e.kind));
            }
            snap.draft = DraftEmoji::from_rich(&rich);
        }
        let changed = snap.draft != *draft;
        snap.store_cursor(ui, id);
        *text = snap.draft.text().to_owned();
        *draft = snap.draft;
        ui.ctx().request_repaint();
        changed
    }

    pub(in crate::ui) fn after(
        &mut self,
        ui: &Ui,
        output: &egui::text_edit::TextEditOutput,
        area: egui::Rect,
        draft: &DraftEmoji,
        kind: FormKind,
    ) {
        if self.0.dialog.is_some() {
            return;
        }
        let context = ui.is_enabled()
            && ui.input(|i| i.pointer.secondary_down() || i.pointer.secondary_clicked())
            && ui.rect_contains_pointer(area);
        let popup = if context && ui.input(|i| i.pointer.secondary_clicked()) {
            ui.input(|i| i.pointer.interact_pos())
                .map(|p| menu::Menu::for_form(p, kind))
        } else {
            None
        };
        context_menu(&mut self.0, ui, output, draft.text(), draft, context, popup);
    }
}

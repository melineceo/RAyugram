//! Ui::InputField's edit menu uses defaultMenu, without the history icons.
use super::*;
use crate::ui::{history_menu, window};
use Action::*;
use super::spelling::Change;
use egui::{Align2, FontId, Pos2, Rect, Sense, pos2, vec2};

const NAME_EDIT: &[Action] = &[Undo, Redo, Cut, Copy, Paste, Delete, All];
const NOTE_STYLES: &[Action] = &[Bold, Italic, Underline, Strike, Spoiler, Clear];
const EDIT: &[Action] = &[Undo, Redo, Cut, Copy, Paste, Delete, Format, All];
const STYLES: &[Action] = &[
    Bold, Italic, Underline, Strike, Quote, Code, Spoiler, Link, Date, Clear,
];
// Poll solutions enable the text styles but omit block quotations.
const SOLUTION_STYLES: &[Action] = &[
    Bold, Italic, Underline, Strike, Code, Spoiler, Link, Date, Clear,
];
const ROW: f32 = 33.;
const SKIP: f32 = 11.;
const MARGIN: f32 = 8.;
const SHADOW: f32 = 5.;

impl Action {
    fn label(self, editing: bool) -> (&'static str, &'static str) {
        match self {
            Undo => ("Отменить", "Ctrl+Z"),
            Redo => ("Повторить", "Ctrl+Y"),
            Cut => ("Вырезать", "Ctrl+X"),
            Copy => ("Копировать", "Ctrl+C"),
            Paste => ("Вставить", "Ctrl+V"),
            Delete => ("Удалить", ""),
            Format => ("Форматирование", ""),
            All => ("Выбрать всё", "Ctrl+A"),
            Dictionary(Change::Add) => ("Добавить в словарь",""),
            Dictionary(Change::Remove) => ("Удалить из словаря",""),
            Dictionary(Change::Ignore) => ("Пропустить слово",""),
            Correct(_) => ("",""),
            Bold => ("Жирный", "Ctrl+B"),
            Italic => ("Курсив", "Ctrl+I"),
            Underline => ("Подчёркнутый", "Ctrl+U"),
            Strike => ("Зачёркнутый", "Ctrl+Shift+X"),
            Quote => ("Цитата", "Ctrl+Shift+."),
            Code => ("Моноширинный", "Ctrl+Shift+M"),
            Spoiler => ("Скрытый", "Ctrl+Shift+P"),
            Link => (
                if editing {
                    "Изменить ссылку"
                } else {
                    "Добавить ссылку"
                },
                "Ctrl+K",
            ),
            Date => ("Дата", "Ctrl+Shift+D"),
            Clear => ("Без форматирования", "Ctrl+Shift+N"),
        }
    }
    fn separated(self) -> bool {
        matches!(self, Cut | Format | All | Link | Clear | Dictionary(Change::Add|Change::Remove) | Correct(0))
    }
}
fn height(actions: &[Action]) -> f32 {
    2. * MARGIN
        + actions.len() as f32 * ROW
        + actions.iter().skip(1).filter(|a| a.separated()).count() as f32 * SKIP
}
fn place(bounds: Rect, at: Pos2, parent: Option<Rect>) -> Rect {
    let actions = if parent.is_some() { STYLES } else { EDIT };
    position(bounds,at,parent,vec2(if parent.is_some(){245.}else{174.},height(actions)))
}
fn position(bounds:Rect,at:Pos2,parent:Option<Rect>,size:egui::Vec2)->Rect{
    let size=size.min(bounds.size());
    let x = if at.x + size.x > bounds.right() {
        // Position by the outer window, including both five-pixel margins.
        // A left-opening submenu overlaps the parent's edge in PopupMenu.
        parent
            .map(|r| r.left() + 2. * SHADOW - size.x)
            .filter(|x| *x >= bounds.left())
            .unwrap_or(at.x - 2. * SHADOW - size.x)
    } else {
        at.x
    };
    let y = if parent.is_none() && at.y + size.y > bounds.bottom() {
        at.y - size.y
    } else {
        at.y
    };
    Rect::from_min_size(pos2(x, y).min(bounds.max - size).max(bounds.min), size)
}

// A native menu is rendered in a child viewport. Unlike Popup::show, this
// doesn't renew the popup in the field's viewport, so egui would discard the
// owner after two frames. Never revive it if another menu has taken over.
fn keep_owner(ctx: &egui::Context, id: Id) -> bool {
    if !egui::Popup::is_id_open(ctx, id) {
        return false;
    }
    egui::Popup::open_id(ctx, id);
    true
}

fn floating_id(owner: egui::ViewportId, id: Id, nested: bool) -> egui::ViewportId {
    egui::ViewportId::from_hash_of((owner, id, nested))
}

// PopupMenu::childHiding raises the immediate parent. Focusing the chat
// instead would leave part of a detached edit menu underneath the chat.
fn focus_target(
    owner: egui::ViewportId,
    id: Id,
    detached_parent: bool,
    closing_all: bool,
) -> egui::ViewportId {
    if detached_parent && !closing_all {
        floating_id(owner, id, false)
    } else {
        owner
    }
}

pub(super) struct Menu {
    at: Pos2,
    child: bool,
    actions: Vec<Action>,
    styles: &'static [Action],
    suggestions: Vec<String>,
    key: Option<Action>,
    activated: bool,
    escape: bool,
    paste: bool,
    focus: window::MenuFocus,
}
impl Menu {
    pub(super) fn dismissed_by_escape(&self) -> bool {
        self.escape
    }

    pub(super) fn new(at: Pos2) -> Self {
        Self {
            at: at + vec2(SHADOW, 0.),
            actions: EDIT.to_vec(),
            styles: STYLES,
            suggestions: vec![],
            child: false,
            key: None,
            activated: false,
            escape: false,
            paste: clipboard::available(),
            focus: Default::default(),
        }
    }

    pub(super) fn for_form(at: Pos2, kind: FormKind) -> Self {
        let mut menu = Self::new(at);
        match kind {
            FormKind::Name => { menu.actions = NAME_EDIT.to_vec(); menu.styles = &[]; }
            FormKind::ContactNote => menu.styles = NOTE_STYLES,
            FormKind::Solution => menu.styles = SOLUTION_STYLES,
            FormKind::Welcome => return menu,
            FormKind::Description => {}
        }
        menu.paste = clipboard::text_available();
        menu
    }

    pub(super) fn spelling(&mut self,word:&spelling::Word,keyboard:bool) {
        if keyboard {self.actions.clear();}
        if word.added {self.actions.push(Dictionary(Change::Remove));}
        else {
            self.actions.extend([Dictionary(Change::Add),Dictionary(Change::Ignore)]);
            self.suggestions=word.suggestions.clone();
            self.actions.extend((0..self.suggestions.len()).map(Correct));
            if keyboard && !self.suggestions.is_empty(){self.key=Some(Correct(0));}
        }
    }

    // Menus consume navigation ahead of the text edit (including Return).
    pub(super) fn keys(&mut self, ui: &Ui, s: &Snapshot, undo: &Undoer<Snapshot>) {
        ui.input_mut(|i| {
            i.events.retain(|e| {
                let egui::Event::Key {
                    key, pressed: true, ..
                } = e
                else {
                    return true;
                };
                let rows = if self.child { self.styles } else { &self.actions };
                let key=if *key==Key::Space && matches!(e,egui::Event::Key{modifiers,..} if modifiers.ctrl)
                    && self.actions.iter().any(|a|matches!(a,Dictionary(_))){
                    &Key::ArrowDown
                }else{key};
                let choices: Vec<_> = rows
                    .iter()
                    .copied()
                    .filter(|&a| s.enabled(a, undo, self.paste))
                    .collect();
                match key {
                    Key::Escape | Key::ArrowLeft if self.child => {
                        self.child = false;
                        self.key = Some(Format);
                    }
                    Key::Escape => self.escape = true,
                    Key::ArrowDown | Key::ArrowUp if !choices.is_empty() => {
                        let n = choices.len();
                        let selected = choices.iter().position(|&a| Some(a) == self.key);
                        self.key = Some(
                            choices[if *key == Key::ArrowDown {
                                selected.map_or(0, |i| (i + 1) % n)
                            } else {
                                (selected.unwrap_or(0) + n - 1) % n
                            }],
                        );
                    }
                    Key::ArrowRight | Key::Enter if self.key == Some(Format) => {
                        self.child = true;
                        self.key = self.styles
                            .iter()
                            .copied()
                            .find(|&a| s.enabled(a, undo, self.paste));
                    }
                    Key::Enter => self.activated = true,
                    _ => return true,
                }
                false
            })
        });
    }

    // The reference uses the work area of the clicked monitor. Keep the
    // in-window popup when it fits, create a transient viewport only at an
    // edge. Its rows use the same selection snapshot and undo history.
    #[allow(clippy::too_many_arguments)]
    fn rows(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        nested: bool,
        s: &Snapshot,
        undo: &Undoer<Snapshot>,
        editing: bool,
        format_y: &mut f32,
        choice: &mut Option<Action>,
    ) {
        let actions = if nested { self.styles } else { &self.actions };
        let moved = ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO);
        ui.set_width(rect.width());
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        egui::ScrollArea::vertical()
            .max_height(rect.height() - 2. * MARGIN)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                for (index,&a) in actions.iter().enumerate() {
                    if index!=0 && a.separated() {
                        let (line, _) =
                            ui.allocate_exact_size(vec2(rect.width(), SKIP), Sense::hover());
                        ui.painter().hline(
                            line.x_range(),
                            line.center().y,
                            (1., color("menuSeparatorFg")),
                        );
                    }
                    let enabled = s.enabled(a, undo, self.paste);
                    let (r, resp) = ui.allocate_exact_size(vec2(rect.width(), ROW), Sense::click());
                    if a == Format {
                        *format_y = r.top() - MARGIN;
                    }
                    let clicked = resp.clicked() || resp.secondary_clicked();
                    if resp.hovered() && (moved || clicked) {
                        self.key = enabled.then_some(a);
                        if !nested {
                            self.child = a == Format;
                        }
                    }
                    let hover = enabled && (self.key == Some(a) || (a == Format && self.child));
                    if hover {
                        ui.painter().rect_filled(r, 0., color("windowBgOver"));
                        if self.key == Some(a) && !moved {
                            resp.scroll_to_me(None);
                        }
                    }
                    let (label, hint) = if let Correct(n)=a{(self.suggestions[n].as_str(),"")}else{a.label(editing)};
                    let fg = if !enabled {
                        "menuFgDisabled"
                    } else if hover {
                        "windowFgOver"
                    } else {
                        "windowFg"
                    };
                    let secondary = if !enabled {
                        "menuFgDisabled"
                    } else if hover {
                        "windowSubTextFgOver"
                    } else {
                        "windowSubTextFg"
                    };
                    ui.painter().text(
                        r.left_center() + vec2(17., 0.),
                        Align2::LEFT_CENTER,
                        label,
                        FontId::proportional(13.),
                        color(fg),
                    );
                    if a == Format {
                        history_menu::arrow(ui, r);
                    } else if !hint.is_empty() {
                        ui.painter().text(
                            r.right_center() - vec2(17., 0.),
                            Align2::RIGHT_CENTER,
                            hint,
                            FontId::proportional(12.),
                            color(secondary),
                        );
                    }
                    if clicked && enabled && a != Format {
                        *choice = Some(a);
                    }
                }
            });
    }

    #[allow(clippy::too_many_arguments)]
    fn floating(
        &mut self,
        owner: &Ui,
        id: Id,
        origin: Pos2,
        rect: Rect,
        nested: bool,
        s: &Snapshot,
        undo: &Undoer<Snapshot>,
        editing: bool,
        format_y: &mut f32,
        choice: &mut Option<Action>,
    ) -> bool {
        let inset = egui::Vec2::splat(SHADOW);
        let position = origin + rect.min.to_vec2() - inset;
        let builder = egui::ViewportBuilder::default()
            .with_title("RAyugram")
            .with_resizable(false)
            .with_decorations(false)
            .with_taskbar(false)
            .with_transparent(true)
            .with_active(false)
            .with_inner_size(rect.size() + 2. * inset)
            .with_position(position)
            .with_visible(true);
        let key = floating_id(owner.ctx().viewport_id(), id, nested);
        owner.ctx().show_viewport_immediate(key, builder, |ui, _| {
            let focused = ui.input(|i| i.focused);
            if ui.input(|i| i.viewport().close_requested()) {
                self.escape = true;
            }
            if focused {
                self.keys(ui, s, undo);
                if std::mem::take(&mut self.activated) {
                    *choice = self
                        .key
                        .filter(|&a| a != Format && s.enabled(a, undo, self.paste));
                }
            }
            let content = Rect::from_min_size(ui.max_rect().min + inset, rect.size());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(content));
            let mut anchor = 0.;
            super::super::popup_frame()
                .inner_margin(egui::Margin::symmetric(0, 8))
                .show(&mut child, |ui| {
                    self.rows(ui, content, nested, s, undo, editing, &mut anchor, choice)
                });
            if !nested {
                *format_y = rect.top() + anchor - content.top();
            }
            focused
        })
    }

    pub(super) fn show(
        &mut self,
        ui: &Ui,
        id: Id,
        s: &Snapshot,
        undo: &Undoer<Snapshot>,
        opening: bool,
    ) -> (Option<Action>, bool) {
        let id = id.with("field-menu");
        if self.escape || !keep_owner(ui.ctx(), id) {
            return (None, true);
        }
        // Called from the bottom panel: its max_rect is only the height of the input.
        let mut bounds = ui.ctx().content_rect();
        bounds.min.y += 2. * window::dialog_offset(ui.ctx()).y;
        let owner_bounds = bounds;
        let origin = ui.input(|i| i.viewport().inner_rect.map(|r| r.min));
        let desktop = if cfg!(windows) && !ui.ctx().embed_viewports() {
            origin.and_then(|o| {
                let screen_point = o + self.at.to_vec2();
                crate::ui::notifications::overlay::displays(ui.ctx())
                    .into_iter()
                    .find(|d| d.work.contains(screen_point))
                    .map(|d| (o, d.work.translate(-o.to_vec2())))
            })
        } else {
            None
        };
        if let Some((_, work)) = desktop {
            bounds = work;
        }
        let base = if self.actions==EDIT {
            place(bounds,self.at,None)
        }else{
            let mut width=if self.actions.contains(&All) && self.actions!=NAME_EDIT {174f32}else{156f32};
            for suggestion in &self.suggestions {
                width=width.max(34.+ui.painter().layout_no_wrap(suggestion.clone(),FontId::proportional(13.),color("windowFg")).size().x);
            }
            position(bounds,self.at,None,vec2(width,height(&self.actions)))
        };
        let mut focused = ui.input(|i| i.focused);
        let detached_parent = desktop.is_some() && !owner_bounds.contains_rect(base);
        let mut outside_owner = false;
        let mut choice = None;
        if std::mem::take(&mut self.activated) {
            choice = self
                .key
                .filter(|&a| a != Format && s.enabled(a, undo, self.paste));
        }
        let mut format_y = base.top() + 6. * ROW + 2. * SKIP;
        let editing = s
            .draft
            .link_at(s.range())
            .is_some_and(|e| matches!(e.kind, EntityKind::TextUrl { .. }));

        let mut sub = None;
        for nested in [false, true] {
            if nested && !self.child {
                break;
            }

            let rect = if nested {
                let panel = position(bounds, pos2(base.right(), format_y), Some(base), vec2(245., height(self.styles)));
                sub = Some(panel);
                panel
            } else {
                base
            };
            if let Some((origin, _)) = desktop
                && (detached_parent || !owner_bounds.contains_rect(rect))
            {
                outside_owner = true;
                focused |= self.floating(
                    ui,
                    id,
                    origin,
                    rect,
                    nested,
                    s,
                    undo,
                    editing,
                    &mut format_y,
                    &mut choice,
                );
                continue;
            }
            let popup = egui::Popup::new(
                if nested { id.with("format") } else { id },
                ui.ctx().clone(),
                rect.min,
                ui.layer_id(),
            )
            .align(egui::RectAlign::BOTTOM_START)
            .align_alternatives(&[])
            .gap(0.)
            .close_behavior(egui::PopupCloseBehavior::IgnoreClicks)
            .frame(super::super::popup_frame().inner_margin(egui::Margin::symmetric(0, 8)))
            .width(rect.width());
            let popup = if nested {
                popup.open(true)
            } else {
                popup.open_memory(None)
            };
            popup.show(|ui| {
                self.rows(
                    ui,
                    rect,
                    nested,
                    s,
                    undo,
                    editing,
                    &mut format_y,
                    &mut choice,
                )
            });
        }
        let outside = !opening
            && ui.input(|i| {
                i.pointer.any_pressed()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|p| !base.contains(p) && !sub.is_some_and(|r| r.contains(p)))
            });
        let closing_all = choice.is_some() || self.escape;
        if outside_owner && (closing_all || (sub.is_some() && !self.child)) {
            let target = focus_target(ui.ctx().viewport_id(), id, detached_parent, closing_all);
            ui.ctx().send_viewport_cmd_to(target, egui::ViewportCommand::Focus);
        }
        let lost_focus = desktop.is_some() && self.focus.left_chain(ui, focused || opening);
        (
            choice,
            outside || self.escape || lost_focus || choice.is_some(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_edit_menu_survives_repaints_until_dismissed_or_replaced() {
        let ctx = egui::Context::default();
        let field = Id::unique("field-owner");
        let other = Id::unique("other-owner");
        for pass in 0..7 {
            let mut out = ctx.run_ui(Default::default(), |ui| {
                let ctx = ui.ctx();
                match pass {
                    0 => egui::Popup::open_id(ctx, field),
                    1..=4 => assert!(keep_owner(ctx, field)),
                    5 => {
                        egui::Popup::open_id(ctx, other);
                        assert!(!keep_owner(ctx, field));
                        assert!(egui::Popup::is_id_open(ctx, other));
                    }
                    _ => {
                        egui::Popup::close_id(ctx, other);
                        assert!(!keep_owner(ctx, field));
                        assert!(!egui::Popup::is_any_open(ctx));
                    }
                }
            });
            out.textures_delta.clear();
        }
    }

    #[test]
    fn closing_detached_submenu_raises_parent_until_final_escape() {
        let owner = egui::ViewportId::from_hash_of("separate chat");
        let field = Id::unique("field-menu");
        let parent = floating_id(owner, field, false);
        assert_ne!(parent, owner);
        assert_ne!(parent, floating_id(owner, field, true));
        assert_eq!(focus_target(owner, field, true, false), parent);
        assert_eq!(focus_target(owner, field, true, true), owner);
        assert_eq!(focus_target(owner, field, false, false), owner);
    }

    #[test]
    fn input_menu_metrics_and_edge_flipping() {
        let bounds = Rect::from_min_size(pos2(0., 24.), vec2(802., 632.));
        let parent = place(bounds, pos2(735., 632.), None);
        assert_eq!(parent.size(), vec2(174., 313.));
        let child = place(
            bounds,
            pos2(parent.right(), parent.top() + 220.),
            Some(parent),
        );
        assert_eq!(child.size(), vec2(245., 368.));
        assert_eq!(parent.right(), 725.);
        assert_eq!(child.right(), parent.left() + 10.);
        let right = place(bounds, pos2(301., 100.), None);
        assert_eq!(right.left(), 301.);
        let wide = Rect::from_min_size(Pos2::ZERO, vec2(1252., 672.));
        let left = place(wide, pos2(1127. + SHADOW, 648.), None);
        assert_eq!(left.left(), 948.);
        assert_eq!(place(wide, pos2(left.right(), 555.), Some(left)).left(), 713.);
        assert_eq!(child.bottom(), bounds.bottom());
    }
}

//! Selection belongs to the audit log and never points into the chat's
//! message map (a log event id is 64 bit and may represent deleted text).
use super::*;
use crate::{
    text::{
        entities::{EntityKind, TextWithEntities as Text},
        offsets::Utf16Map,
    },
    ui::{assets::MenuIcon, chats, fragment, history_menu, rich_text},
};
use egui::{
    Galley, Response,
    text_selection::{CCursorRange, TextCursorState},
};
use std::sync::Arc;

type Key = (i64, bool);

#[derive(Default)]
pub(super) struct Selection {
    focus: Option<Key>,
    cursor: TextCursorState,
    origin: Option<egui::Pos2>,
    value: Option<Text>,
}

impl Selection {
    pub(super) fn start_frame(&mut self, ui: &egui::Ui, app: &App, blocked: bool) {
        if app.ayu.streamer_mode {
            *self = Self::default();
            return;
        }
        if blocked {
            return;
        }
        if ui.input(|i| i.pointer.primary_pressed() && !i.modifiers.shift) {
            *self = Self::default();
        } else if let Some(value) = self.value.as_ref()
            && !ui.ctx().egui_wants_keyboard_input()
            && ui.input_mut(|i| {
                let before = i.events.len();
                i.events.retain(|e| !matches!(e, egui::Event::Copy));
                i.events.len() != before
            })
        {
            chats::field::clipboard::copy(ui.ctx(), value, app.account.id);
        }
    }

    pub(super) fn paint(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut App,
        id: Id,
        at: egui::Pos2,
        text: &Text,
        galley: &Arc<Galley>,
        key: Key,
        reveals: &mut HashSet<Key>,
        protected: bool,
        target: &mut Option<moderation::Target>,
    ) -> bool {
        let mut revealed = reveals.contains(&key);
        let allow = !protected && (revealed || !rich_text::hidden_spoilers(text));
        let response = ui.interact(
            Rect::from_min_size(at, galley.size()),
            id.with("text"),
            if allow {
                Sense::click_and_drag()
            } else {
                Sense::click()
            },
        );
        let mut display = galley.clone();
        let mut over = false;
        if allow {
            let press = ui.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::PointerButton {
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        pos,
                        ..
                    } => Some(*pos),
                    _ => None,
                })
            });
            if let Some(start) = press.filter(|&pos| {
                response.interact_rect.contains(pos)
                    && ui.ctx().layer_id_at(pos) == Some(response.layer_id)
                    && ui.is_enabled()
            }) {
                if self.focus != Some(key) {
                    self.cursor = Default::default();
                    self.focus = Some(key);
                    self.value = None;
                }
                self.origin = (!ui.input(|i| i.modifiers.shift)).then_some(start);
            }
            if self.focus == Some(key) {
                let mut changed = fragment::interact(ui, &response, galley, &mut self.cursor);
                // A fast drag may have no intermediate frame with the button held.
                // In that case egui never sets its drag flag for the release.
                if ui.input(|i| i.pointer.primary_released())
                    && let Some(start) = self.origin.take()
                    && let Some(end) = ui.input(|i| i.pointer.interact_pos())
                    && start.distance(end) > 3.
                    && !self.cursor.range(galley).is_some_and(|r| !r.is_empty())
                {
                    self.cursor.set_char_range(Some(CCursorRange::two(
                        galley.cursor_from_pos(start - at),
                        galley.cursor_from_pos(end - at),
                    )));
                    changed = true;
                }
                if let Some(range) = self.cursor.range(galley).filter(|r| !r.is_empty()) {
                    if changed || self.value.is_none() {
                        self.value = text.slice(fragment::range(&text.text, range)).ok();
                    }
                    over = ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| {
                        if !response.interact_rect.contains(p) {
                            return false;
                        }
                        let [a, b] = range.sorted_cursors();
                        let c = galley.cursor_from_pos(p - at);
                        c.index >= a.index && c.index <= b.index
                    });
                    fragment::paint(ui, &mut display, range, false);
                } else {
                    self.value = None;
                }
            }
            response.clone().on_hover_cursor(CursorIcon::Text);
        }
        ui.painter().galley(at, display, color("windowFg"));
        let (response, link) = rich_text::label_action(
            ui,
            id,
            text,
            galley.clone(),
            &mut revealed,
            response,
            color("windowSubTextFg"),
        );
        if let Some(link) = link {
            link.open(app);
        }
        if response.secondary_clicked() && !over && (revealed || !rich_text::hidden_spoilers(text))
        {
            let map = Utf16Map::new(&text.text);
            if let Some(entity) = text.entities.iter().find(|e| {
                matches!(e.kind, EntityKind::MentionName(_))
                    && rich_text::entity_at(&response, galley, e, &map)
            }) {
                *target = moderation::Target::entity(&response, &entity.kind, None);
            }
        }
        if allow && !text.text.is_empty() {
            let selected = self.value.as_ref().filter(|_| self.focus == Some(key));
            context(&response, app, text, Some(galley), selected, over);
        }
        revealed && reveals.insert(key)
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
enum Target {
    Message,
    Selected,
    Link(rich_text::context::CopyLink),
}

pub(super) fn context(
    r: &Response,
    app: &App,
    text: &Text,
    g: Option<&Galley>,
    selected: Option<&Text>,
    over: bool,
) {
    let popup = egui::Popup::default_response_id(r);
    let Some(at) = history_menu::context_anchor(r, popup) else {
        return;
    };
    let key = popup.with("log-copy-target");
    if r.secondary_clicked() {
        let target = if over && selected.is_some() {
            Target::Selected
        } else if let Some(entity) = g.and_then(|g| rich_text::context::hovered(r, g, text, true)) {
            let Some(link) = rich_text::context::CopyLink::for_entity(text, entity) else {
                r.ctx.data_mut(|d| d.remove::<Target>(key));
                return;
            };
            Target::Link(link)
        } else {
            Target::Message
        };
        r.ctx.data_mut(|d| d.insert_temp(key, target));
    }
    let Some(target) = r.ctx.data(|d| d.get_temp::<Target>(key)) else {
        return;
    };
    let (label, min_width) = match &target {
        Target::Message => (tr("lng_context_copy_text", "Копировать текст"), 182.),
        Target::Selected => (
            tr("lng_context_copy_selected", "Копировать выделенное"),
            226.,
        ),
        Target::Link(copy) => (copy.label, 156.),
    };
    if copy_menu(r, app, at, label, min_width) {
        match target {
            Target::Message => chats::field::clipboard::copy(&r.ctx, text, app.account.id),
            Target::Selected => {
                if let Some(value) = selected {
                    chats::field::clipboard::copy(&r.ctx, value, app.account.id);
                }
            }
            Target::Link(copy) => r.ctx.copy_text(copy.value),
        }
    }
}

// ReplyMarkupClickHandler::getUrlButton and admin_log_inner::showContextMenu.
fn button_copy(
    button: &grammers_tl_types::enums::InlineButtonType,
) -> Option<(&'static str, f32, &[u8])> {
    use grammers_tl_types::enums::InlineButtonType as I;
    let url = match button {
        I::Callback(value) if !value.requires_password => {
            return Some((
                tr("ayu_ContextCopyCallbackData", "Скопировать callback-данные"),
                255.,
                &value.data,
            ));
        }
        I::Url(value) => &value.url,
        I::UrlAuth(value) => &value.url,
        I::WebView(value) => &value.url,
        _ => return None,
    };
    Some((
        tr("lng_context_copy_link", "Копировать ссылку"),
        156.,
        url.as_bytes(),
    ))
}

pub(super) fn button_context(
    r: &Response,
    app: &App,
    button: &grammers_tl_types::enums::InlineButtonType,
) {
    let popup = egui::Popup::default_response_id(r);
    if let Some(at) = history_menu::context_anchor(r, popup)
        && let Some((label, min_width, bytes)) = button_copy(button)
        && copy_menu(r, app, at, label, min_width)
    {
        r.ctx.copy_text(String::from_utf8_lossy(bytes).into_owned());
    }
}

fn copy_menu(r: &Response, app: &App, at: egui::Pos2, label: &str, min_width: f32) -> bool {
    let popup = egui::Popup::default_response_id(r);
    let width = chats::natural_menu_width(r, [label]).max(min_width).min(300.);
    let mut point = at + vec2(5., 0.);
    let screen = r.ctx.content_rect();
    if point.x + width > screen.right() {
        point.x = (at.x - width - 5.).max(screen.left());
    }
    if point.y + 44. > screen.bottom() {
        point.y = (at.y - 44.).max(screen.top());
    }
    egui::Popup::context_menu(r)
        .id(popup)
        .at_position(point)
        .style(history_menu::menu_style)
        .width(width)
        .frame(history_menu::history_popup_frame())
        .show(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let hit = chats::menu_row(
                ui,
                Some(&app.assets.menu[&MenuIcon::Copy]),
                label,
                color("windowFg"),
            );
            if hit.clicked() || hit.secondary_clicked() {
                ui.close();
                true
            } else {
                false
            }
        })
        .is_some_and(|inner| inner.inner)
}

//! OverlayWidget::fillContextMenuActions. The dropdown and context menu
//! must use the very same message and permissions, including on navigation.
use super::*;
use crate::{model::MediaKind, telegram::peer_info::Category};
use egui::{Key, Popup};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Item {
    Cancel,
    Jump,
    Folder,
    CopyText,
    Copy,
    Frame,
    Forward,
    Time(i32),
    Delete,
    Save,
    All(Category),
}
impl Item {
    fn label(self) -> String {
        match self {
            Self::Cancel => "Отменить",
            Self::Jump => "Перейти к сообщению",
            Self::Folder => "Открыть папку с файлом",
            Self::CopyText => "Копировать выделенное",
            Self::Copy => "Копировать",
            Self::Frame => "Копировать кадр",
            Self::Forward => "Переслать",
            Self::Time(t) => {
                return format!("Отправить с {}", crate::ui::forwarding::timestamp_label(t));
            }
            Self::Delete => "Удалить",
            Self::Save => "Сохранить как...",
            Self::All(Category::Photos) => "Показать все фотографии",
            Self::All(_) => "Показать все файлы",
        }
        .to_owned()
    }

    fn icon(self, ui: &egui::Ui) -> egui::TextureHandle {
        macro_rules! mask {
            ($name:literal) => {
                assets::load_adaptive_mask(ui.ctx(), $name, resource!($name))
            };
        }
        match self {
            Self::Cancel => mask!("menu/cancel"),
            Self::Jump => mask!("menu/show_in_chat"),
            Self::Folder => mask!("menu/show_in_folder"),
            Self::CopyText | Self::Copy | Self::Frame => mask!("menu/copy"),
            Self::Forward => mask!("menu/forward"),
            Self::Time(_) => mask!("menu/share2"),
            Self::Delete => mask!("menu/delete"),
            Self::Save => mask!("menu/download"),
            Self::All(_) => mask!("menu/all_media"),
        }
    }
    fn apply(self, ui: &egui::Ui, view: &mut Viewer, action: &mut Option<Action>) {
        *action = Some(match self {
            Self::Cancel => Action::Cancel,
            Self::Jump => Action::ShowMessage,
            Self::Folder => Action::Reveal,
            Self::CopyText => {
                view.recognition.copy_selection(ui.ctx());
                return;
            }
            Self::Frame => {
                view.playback.copy_frame(ui.ctx(), view.rotate);
                return;
            }
            Self::Copy => {
                if let Load::Image(_, Some(copy)) = &view.load {
                    #[cfg(windows)]
                    let image = playback::rotate_image(copy.clone(), view.rotate);
                    #[cfg(not(windows))]
                    let image = copy.clone();
                    ui.ctx().copy_image(image);
                }
                return;
            }
            Self::Forward => Action::Forward,
            Self::Time(t) => Action::ShareAt(t),
            Self::Delete => Action::Delete,
            Self::Save => Action::Download(true),
            Self::All(kind) => Action::Overview(kind),
        })
    }
}
fn choices(app: &RAyugramApp, v: &Viewer, save: bool) -> Vec<Item> {
    let m = &v.message;
    let Some(media) = m.media.as_ref() else {
        return Vec::new();
    };
    let regular = v.detached.is_none() && m.id > 0;
    let web = m.web_page.is_some();
    let row = if regular && !web {
        chats::files::row(app, v.chat.id, m)
    } else {
        None
    };
    let mut choices = Vec::with_capacity(9);
    if row.is_some_and(|r| r.active()) {
        choices.push(Item::Cancel);
    }
    if regular {
        choices.push(Item::Jump);
    }
    if save {
        if media.kind != MediaKind::Photo && row.is_some_and(|r| !r.active()) {
            choices.push(Item::Folder);
        }
        if v.recognition.selected() {
            choices.push(Item::CopyText);
        } else if matches!(v.load, Load::Image(_, Some(_))) {
            choices.push(Item::Copy);
        } else if media.kind != MediaKind::Audio
            && matches!(v.load, Load::Video(_))
            && v.playback.position().is_some()
        {
            choices.push(Item::Frame);
        }
    }
    if regular && app.allows_forward(&v.chat, m) {
        choices.push(Item::Forward);
        if media.kind == MediaKind::Video
            && !media.round
            && !web
            && let Some(p) = v.playback.position()
        {
            choices.push(Item::Time(p.floor() as i32));
        }
    }
    if regular
        && app.can_delete_message(&v.chat, m)
        && !app.pending_message_actions.contains(&(v.chat.id, m.id))
    {
        choices.push(Item::Delete);
    }
    if save {
        choices.push(Item::Save);
    }
    if regular && !web && !m.local_deleted && !v.chat.direct_messages {
        let kind = match media.kind {
            MediaKind::Photo => Category::Photos,
            MediaKind::Video => Category::Videos,
            MediaKind::Gif => Category::Gifs,
            MediaKind::Audio => Category::Music,
            MediaKind::Document => Category::Files,
            _ => return choices,
        };
        choices.push(Item::All(kind));
    }
    choices
}

pub(in crate::ui) trait Choice: Copy {
    fn label(self) -> String;
    fn icon(self, ui: &egui::Ui) -> egui::TextureHandle;
    fn shortcut(self, key: Key) -> bool;
}
impl Choice for Item {
    fn label(self) -> String {
        self.label()
    }
    fn icon(self, ui: &egui::Ui) -> egui::TextureHandle {
        self.icon(ui)
    }
    fn shortcut(self, key: Key) -> bool {
        match key {
            Key::C => matches!(self, Self::CopyText | Self::Copy | Self::Frame),
            Key::S => matches!(self, Self::Save),
            _ => false,
        }
    }
}

pub(in crate::ui) fn more_button(ui: &egui::Ui, center: Pos2) -> egui::Response {
    icon_button(ui, "media-more", center, resource!("mediaview/more"), "Ещё")
}

#[derive(Clone, Copy, Default)]
struct Anchor {
    at: Option<Pos2>,
    dropdown: bool,
    over: bool,
    cursor: Option<usize>,
    away: Option<std::time::Instant>,
}

pub(super) fn is_open(ui: &egui::Ui, view: &Viewer) -> bool {
    Popup::is_id_open(ui.ctx(), ui.scope_id().with(("media-menu", view.media_request)))
}

pub(super) fn draw(
    ui: &egui::Ui,
    app: &RAyugramApp,
    view: &mut Viewer,
    bounds: Rect,
    picture: &egui::Response,
    can_save: bool,
    action: &mut Option<Action>,
) -> (Option<Rect>, bool) {
    if view.sharing {
        return (None, true);
    }
    let id = ui.scope_id().with(("media-menu", view.media_request));
    let more =
        (!view.video_fullscreen).then(|| more_button(ui, bounds.right_bottom() - vec2(23., 27.)));
    let at = picture
        .interact_pointer_pos()
        .filter(|p| picture.secondary_clicked() && p.y > bounds.top() + 32.);
    let (rect, open, choice) = popup(ui, id, bounds, more, true, at, || {
        choices(app, view, can_save)
    });
    if let Some(item) = choice {
        item.apply(ui, view, action);
    }
    (rect, open)
}

// Applied after the base controls and before the next input pass. The
// foreground menu receives its own clicks. Outside clicks dismiss that
// menu without operating the button underneath (OverlayWidget::_menu).
pub(in crate::ui) fn shield(ui: &egui::Ui, bounds: Rect) {
    ui.interact(
        bounds,
        ui.scope_id().with("viewer-modal-block"),
        Sense::click_and_drag(),
    );
}

pub(in crate::ui) fn popup<T: Choice>(
    ui: &egui::Ui,
    id: egui::Id,
    bounds: Rect,
    more: Option<egui::Response>,
    open_on_hover: bool,
    context: Option<Pos2>,
    choices: impl FnOnce() -> Vec<T>,
) -> (Option<Rect>, bool, Option<T>) {
    let mut state = ui.data(|d| d.get_temp::<Anchor>(id)).unwrap_or_default();
    let was_open = Popup::is_id_open(ui.ctx(), id);
    let over = more.as_ref().is_some_and(|r| r.contains_pointer());
    let right = context.is_some();
    let drop = more.as_ref().is_some_and(|r| {
        r.clicked() || r.secondary_clicked() || open_on_hover && over && !state.over && !was_open
    });
    // The popup sits on top of the dots, stealing contains_pointer().
    // Re-arm hover opening only after the pointer actually left the button.
    state.over = more.as_ref().is_some_and(|r| {
        ui.ctx()
            .pointer_hover_pos()
            .is_some_and(|p| r.interact_rect.contains(p))
    });
    if !was_open && (right || drop) {
        state.at = if right {
            context
        } else {
            Some(bounds.max - vec2(10., 10.))
        };
        state.dropdown = !right;
        state.away = None;
        state.cursor = None;
        Popup::open_id(ui.ctx(), id);
    }
    let key = ui.input(|i| {
        if i.events.iter().any(|e| matches!(e, egui::Event::Copy))
            || i.modifiers.command && i.key_pressed(Key::C)
        {
            Some(Key::C)
        } else if i.modifiers.command && i.key_pressed(Key::S) {
            Some(Key::S)
        } else {
            None
        }
    });
    let open = was_open || right || drop;
    if !open && key.is_none() {
        ui.data_mut(|d| d.insert_temp(id, state));
        return (None, false, None);
    }
    let items = choices();
    if let Some(key) = key
        && let Some(&choice) = items.iter().find(|c| c.shortcut(key))
    {
        ui.data_mut(|d| d.insert_temp(id, state));
        Popup::close_id(ui.ctx(), id);
        return (None, open, Some(choice));
    }
    if !open || items.is_empty() || ui.input(|i| i.key_pressed(Key::Escape)) {
        ui.data_mut(|d| d.insert_temp(id, state));
        Popup::close_id(ui.ctx(), id);
        return (None, open, None);
    }
    let ink = color("groupCallMembersFg");
    let font = FontId::proportional(13.);
    let labels = items
        .iter()
        .map(|choice| {
            ui.painter()
                .layout_no_wrap(choice.label(), font.clone(), ink)
        })
        .collect::<Vec<_>>();
    let width = labels
        .iter()
        .map(|g| g.size().x.ceil() + 70.)
        .fold(156f32, f32::max);
    let size = vec2(width, items.len() as f32 * 34. + 16.);
    let mut at = state.at.unwrap_or(bounds.center());
    if state.dropdown {
        at -= size;
    } else {
        at.x += 5.;
        if at.x + width > bounds.right() {
            at.x -= width + 10.;
        }
        if at.y + size.y > bounds.bottom() {
            at.y -= size.y;
        }
    }
    let min = at.max(bounds.min).min((bounds.max - size).max(bounds.min));
    let rect = Rect::from_min_size(min, size);
    if state.dropdown
        && !over
        && !ui
            .ctx()
            .pointer_hover_pos()
            .is_some_and(|p| rect.expand(5.).contains(p))
    {
        if state
            .away
            .get_or_insert_with(std::time::Instant::now)
            .elapsed()
            .as_millis()
            >= 280
        {
            Popup::close_id(ui.ctx(), id);
        } else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
    } else {
        state.away = None;
    }
    let mut selected = None;
    ui.input(|i| {
        if i.pointer.delta() != Vec2::ZERO {
            state.cursor = None;
        }
        let len = items.len();
        if i.key_pressed(Key::ArrowDown) {
            state.cursor = Some(state.cursor.map_or(0, |n| (n + 1) % len));
        }
        if i.key_pressed(Key::ArrowUp) {
            state.cursor = Some(state.cursor.map_or(len - 1, |n| (n + len - 1) % len));
        }
        if i.key_pressed(Key::Enter) {
            selected = state.cursor.and_then(|n| items.get(n)).copied();
        }
    });
    let popup = Popup::new(id, ui.ctx().clone(), min, ui.layer_id())
        .open_memory(None)
        .kind(egui::PopupKind::Menu)
        .align(egui::RectAlign::BOTTOM_START)
        .align_alternatives(&[])
        .gap(0.)
        .width(width)
        .frame(
            egui::Frame::new()
                .fill(color("groupCallMenuBg"))
                .corner_radius(6.)
                .inner_margin(egui::Margin::symmetric(0, 8)),
        )
        .show(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for (n, (&item, label)) in items.iter().zip(labels).enumerate() {
                let (rect, hit) = ui.allocate_exact_size(vec2(width, 34.), Sense::click());
                let hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
                if state.cursor.map_or(hit.hovered(), |sel| sel == n) {
                    ui.painter().rect_filled(
                        rect,
                        0.,
                        color(if hit.is_pointer_button_down_on() {
                            "groupCallMenuBgRipple"
                        } else {
                            "groupCallMenuBgOver"
                        }),
                    );
                }
                assets::paint_icon(
                    ui.painter(),
                    &item.icon(ui),
                    Rect::from_center_size(rect.left_center() + vec2(27., 0.), Vec2::splat(20.)),
                    color("mediaviewMenuFg"),
                );
                ui.painter().galley(
                    rect.left_center() + vec2(54., -label.size().y / 2.),
                    label,
                    ink,
                );
                if hit.clicked() {
                    selected = Some(item);
                    ui.close();
                }
            }
        });
    if selected.is_some() {
        Popup::close_id(ui.ctx(), id);
    }
    ui.data_mut(|d| d.insert_temp(id, state));
    (popup.map(|p| p.response.rect), true, selected)
}

#[cfg(test)]
mod tests;

//! Row menu shared by dialog lists and search suggestions.
use super::*;
use crate::telegram::store_settings::bot_payments::label;
use crate::ui::{assets::MenuIcon, history_menu};

fn id(r: &Response, app: &RAyugramApp, peer: i64, kind: &'static str) -> egui::Id {
    egui::Id::unique((
        r.ctx.viewport_id(),
        "entry",
        kind,
        app.account.id,
        app.auth_generation,
        peer,
    ))
}

pub(super) fn is_open(r: &Response, app: &RAyugramApp, peer: i64, kind: &'static str) -> bool {
    egui::Popup::is_id_open(&r.ctx, id(r, app, peer, kind))
}

pub(super) fn popup(
    r: &Response,
    app: &RAyugramApp,
    peer: i64,
    kind: &'static str,
    width: f32,
    height: f32,
    content: impl FnOnce(&mut egui::Ui),
) {
    // Don't key the popup by virtual row index. A new incoming message can
    // move a different peer under the cursor while the menu is in use.
    let id = id(r, app, peer, kind);
    popup_at(r, id, width, height, content);
}

pub(in crate::ui) fn popup_at(
    r: &Response,
    id: egui::Id,
    width: f32,
    height: f32,
    content: impl FnOnce(&mut egui::Ui),
) {
    let Some(cursor) = history_menu::context_anchor(r,id) else {return;};
    let bounds = r.ctx.content_rect();
    // Window::AddSeparatorAndShiftUp positions the expanded separator at
    // the cursor, with the separate-window command just above it.
    let x = if cursor.x + 5. + width > bounds.right() {
        cursor.x - width - 5.
    } else {
        cursor.x + 5.
    };
    let pos = egui::pos2(
        x.clamp(bounds.left(), (bounds.right() - width).max(bounds.left())),
        (cursor.y - 46.).clamp(bounds.top(), (bounds.bottom() - height).max(bounds.top())),
    );
    egui::Popup::context_menu(r)
        .id(id)
        .at_position(pos)
        .align_alternatives(&[])
        .frame(history_menu::history_popup_frame())
        .style(history_menu::menu_style)
        .show(|ui| {
            ui.set_width(width.min(bounds.width()));
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            content(ui);
        });
}

pub(in crate::ui) fn button(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    icon: MenuIcon,
    title: &str,
    attention: bool,
) -> bool {
    let color = palette_color(if attention {
        "attentionButtonFg"
    } else {
        "windowFg"
    });
    // Qt rounds natural text advances differently. Give fully fitting
    // captions the fraction at the right edge before eliding long names.
    if menu_row_with_padding(ui, app.assets.menu.get(&icon), title, color, 13.).menu_click() {
        ui.close();
        return true;
    }
    false
}

pub(in crate::ui) fn divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 14.), Sense::hover());
    ui.painter().rect_filled(
        rect.shrink2(egui::vec2(0., 4.)),
        0.,
        palette_color("menuSeparatorFg"),
    );
}

pub(in crate::ui) fn new_window(ui: &mut egui::Ui, app: &RAyugramApp) -> bool {
    let title = label("lng_context_new_window", 0, "Открыть в отдельном окне", &[]);
    let clicked = button(ui, app, MenuIcon::NewWindow, &title, false);
    divider(ui);
    clicked
}

fn keyboard_id(ctx: &egui::Context, app: &RAyugramApp) -> egui::Id {
    egui::Id::unique((ctx.viewport_id(),"entries-keyboard-menu",app.account.id,app.auth_generation))
}

pub(in crate::ui) fn keyboard(ui: &egui::Ui, app: &RAyugramApp) -> bool {
    let Some(chat) = crate::ui::dialog_quick::hovered(ui.ctx()) else {return false;};
    if egui::Popup::is_any_open(ui.ctx()) || !ui.is_enabled() {return false;}
    let key = keyboard_id(ui.ctx(),app);
    let frame = ui.ctx().cumulative_frame_nr();
    ui.data_mut(|d|d.insert_temp(key,(chat,frame)));
    ui.ctx().request_repaint();
    true
}

pub(in crate::ui) fn wants(r: &Response, app:&RAyugramApp, peer:i64) -> bool {
    if is_open(r,app,peer,"dialogs"){return true;}
    if !r.enabled() || egui::Popup::is_any_open(&r.ctx){return false;}
    if r.secondary_clicked(){return true;}
    let key = keyboard_id(&r.ctx,app);
    let Some((target,frame)) = r.ctx.data(|d|d.get_temp::<(i64,u64)>(key)) else {return false;};
    if target!=peer || r.ctx.cumulative_frame_nr().saturating_sub(frame)>1 {return false;}
    let id = id(r,app,peer,"dialogs");
    let cursor = r.rect.right_bottom()+egui::vec2(-10.,8.);
    r.ctx.data_mut(|data|{
        data.remove::<(i64,u64)>(key);
        data.insert_temp(id.with("cursor"),cursor);
    });
    egui::Popup::open_id(&r.ctx,id);
    true
}

pub(in crate::ui) fn dialog(r:&Response,app:&mut RAyugramApp,chat:&Chat) {
    let id = id(r,app,chat.id,"dialogs");
    let height = history_menu::entry_height(app,chat);
    popup_at(r,id,260.,height,|ui|{
        if new_window(ui,app){app.open_peer_window(chat.id);}
        history_menu::entry_actions(ui,app,chat);
    });
}

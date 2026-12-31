//! Shared-media actions and selection. Context and header use the same rights.
//! Operate on message IDs instead of row indices, including after a page refresh.
use super::*;
use crate::{
    model::{MediaKind, Message},
    storage::downloads::Row,
    telegram::settings_security::labels::tr,
    ui::{assets::paint_icon, channel_tools::resource, controls, power},
};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::ui::peer_info) enum Choice {
    Jump,
    Play,
    Save,
    Cancel,
    Reveal,
    Open,
    Copy,
    Forward,
    Delete,
    Select,
    Clear,
}

#[derive(Clone, Copy, Default)]
struct Rights {
    forward: bool,
    delete: bool,
}

fn rights(app: &RAyugramApp, chat: &Chat, message: &Message) -> Rights {
    if app.ayu.streamer_mode || message.local_deleted {
        return Rights::default();
    }
    Rights {
        forward: app.allows_forward(chat, message),
        delete: app.can_delete_message(chat, message)
            && !app.pending_message_actions.contains(&(chat.id, message.id)),
    }
}

pub(in crate::ui::peer_info) fn current(app: &RAyugramApp, chat: i64, id: i32) -> Option<&Message> {
    if app.peer_info.chat.is_some() {
        return app.peer_info.media_message(chat, id);
    }
    let post = app.extras.music.source_message(chat, id)?;
    let live = app.message_for_action(chat, id)?;
    // A replacement or deletion may have arrived while the popup was open.
    (!live.local_deleted && document(live).is_some() && document(live) == document(post))
        .then_some(live)
}

fn all(app: &RAyugramApp, chat: &Chat, ids: &BTreeSet<i32>) -> Rights {
    if ids.is_empty() {
        return Rights::default();
    }
    let mut allowed = Rights {
        forward: true,
        delete: true,
    };
    if app.peer_info.chat.is_none() {
        for &id in ids {
            let Some(post) = current(app, chat.id, id) else {
                return Rights::default();
            };
            let row = rights(app, chat, post);
            allowed.forward &= row.forward;
            allowed.delete &= row.delete;
        }
    } else {
        let mut seen = 0;
        for item in app
            .peer_info
            .media
            .iter()
            .filter(|i| ids.contains(&i.message.id))
        {
            let one = rights(app, chat, &item.message);
            allowed.forward &= one.forward;
            allowed.delete &= one.delete;
            seen += 1;
        }
        if seen != ids.len() {
            return Rights::default();
        }
    }
    allowed
}

fn selectable(app: &RAyugramApp, chat: &Chat) -> bool {
    !app.ayu.streamer_mode
        && ((!history_menu::private_content_protected(app, chat.id)
            && !app
                .filter_dialogs
                .get(&chat.id)
                .is_some_and(|d| d.no_forwards))
            || crate::ui::channel_tools::menu_rights(app, chat.id)
                .is_some_and(|r| r.delete_messages))
}

pub(super) fn download<'a>(app: &'a RAyugramApp, chat: i64, msg: &Message) -> Option<&'a Row> {
    let media = msg.media.as_ref()?;
    app.peer_info
        .gallery
        .files
        .as_deref()?
        .shared_row(app.account.id, chat, msg.id, media.id)
}

fn document(msg: &Message) -> Option<i64> {
    msg.media
        .as_ref()
        .filter(|m| m.id != 0 && m.kind != MediaKind::Photo && m.ttl_seconds.is_none())
        .map(|m| m.id)
}

fn choices(app: &RAyugramApp, chat: &Chat, m: &Message, copy: bool) -> Vec<Choice> {
    let ids = &app.peer_info.gallery.selected;
    let selected = ids.contains(&m.id);
    let one = rights(app, chat, m);
    let mut result = vec![Choice::Jump];
    if document(m).is_some() && app.peer_info.view != super::super::View::Media(Category::Links) {
        let row = download(app, chat.id, m);
        if row.is_some_and(Row::active) {
            result.push(Choice::Cancel);
        } else {
            if row.is_some() && !app.ayu.streamer_mode {
                result.push(Choice::Reveal);
            }
            if one.forward && !app.pending_message_actions.contains(&(chat.id, m.id)) {
                result.push(Choice::Save);
            }
        }
    } else if copy && !app.ayu.streamer_mode && app.allows_copy(chat.id, m) {
        result.push(Choice::Copy);
    }
    if selected || ids.is_empty() {
        let rights = if selected { all(app, chat, ids) } else { one };
        if rights.forward {
            result.push(Choice::Forward);
        }
        if rights.delete {
            result.push(Choice::Delete);
        }
    }
    if selected {
        result.push(Choice::Clear);
    } else if selectable(app, chat) {
        result.push(Choice::Select);
    }
    result
}

macro_rules! mask {
    ($ui:expr,$name:literal) => {
        assets::load_adaptive_mask($ui.ctx(), $name, resource!($name))
    };
}
fn details(ui: &egui::Ui, c: Choice, selected: bool) -> (&'static str, egui::TextureHandle) {
    match c {
        Choice::Jump => (
            tr("lng_context_to_msg", "Перейти к сообщению"),
            mask!(ui, "menu/show_in_chat"),
        ),
        Choice::Copy => (
            tr("lng_context_copy_link", "Копировать ссылку"),
            mask!(ui, "menu/copy"),
        ),
        Choice::Reveal => (
            tr("lng_context_show_in_folder", "Открыть папку с файлом"),
            mask!(ui, "menu/show_in_folder"),
        ),
        Choice::Save => (
            tr("lng_context_save_file", "Сохранить как…"),
            mask!(ui, "menu/download"),
        ),
        Choice::Cancel => (
            tr("lng_context_cancel_download", "Отменить загрузку"),
            mask!(ui, "menu/cancel"),
        ),
        Choice::Forward if selected => (
            tr("lng_context_forward_selected", "Переслать выбранное"),
            mask!(ui, "menu/forward"),
        ),
        Choice::Forward => (
            tr("lng_context_forward_msg", "Переслать"),
            mask!(ui, "menu/forward"),
        ),
        Choice::Delete if selected => (
            tr("lng_context_delete_selected", "Удалить выбранное"),
            mask!(ui, "menu/delete"),
        ),
        Choice::Delete => (
            tr("lng_context_delete_msg", "Удалить"),
            mask!(ui, "menu/delete"),
        ),
        Choice::Select => (
            tr("lng_context_select_msg", "Выделить"),
            mask!(ui, "menu/select"),
        ),
        Choice::Clear => (
            tr("lng_context_clear_selection", "Отменить выбор"),
            mask!(ui, "menu/select"),
        ),
        Choice::Open | Choice::Play => unreachable!(),
    }
}

pub(super) fn menu(
    response: &egui::Response,
    app: &RAyugramApp,
    chat: &Chat,
    msg: &Message,
    link: Option<&str>,
    actions: &mut Vec<Action>,
) {
    let Some(popup) = crate::ui::appearance::context_at_pointer(response) else {
        return;
    };
    popup
        .gap(0.)
        .frame(history_menu::history_popup_frame())
        .show(|ui| {
            let selected = app.peer_info.gallery.selected.contains(&msg.id);
            let rows = choices(app, chat, msg, link.is_some_and(|s| !s.is_empty()));
            let entries: Vec<_> = rows
                .into_iter()
                .map(|op| (op, details(ui, op, selected)))
                .collect();
            let ink = color("windowFg");
            let width = entries
                .iter()
                .map(|(_, (label, _))| {
                    let text = ui.painter().layout_no_wrap(
                        (*label).to_owned(),
                        FontId::proportional(13.),
                        ink,
                    );
                    chats::pixel_text_width(&text, ui.ctx().pixels_per_point()) + 71.
                })
                .fold(213., f32::max);
            ui.set_width(width.ceil());
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for (op, (label, icon)) in entries {
                use crate::ui::extras::music::save;
                if op == Choice::Save && save::has_submenu(app, chat.id, msg) {
                    if let Some(act) = save::submenu(ui, app, chat.id, msg) {
                        actions.push(Action::Music(act));
                    }
                    continue;
                }
                let hit = chats::menu_row(ui, Some(&icon), label, ink);
                if hit.clicked() || hit.secondary_clicked() {
                    match op {
                        Choice::Copy => {
                            if let Some(link) = link {
                                ui.ctx().copy_text(link.to_owned());
                            }
                        }
                        Choice::Jump => actions.push(Action::OpenMessage(msg.id)),
                        _ => actions.push(Action::Item(msg.id, op)),
                    }
                    ui.close();
                    break;
                }
            }
        });
}

pub(super) fn mark(ui: &egui::Ui, app: &RAyugramApp, id: i32, tile: Rect, large: bool) {
    let state = &app.peer_info.gallery;
    let selected = state.selected.contains(&id);
    let selecting = !state.selected.is_empty();
    let key = ui.scope_id().with(("media-select", id));
    let duration = power::interface_duration(ui.ctx(), 0.12);
    let visible = ui
        .ctx()
        .animate_bool_with_time(key.with("visible"), selecting, duration);
    if visible <= 0. {
        return;
    }
    let active = ui
        .ctx()
        .animate_bool_with_time(key.with("selected"), selected, duration);
    let radius = if large { 13.5 } else { 9. };
    // Link::paint anchors the small checkbox 5px beyond the thumbnail.
    // Document::paint and the photo grid keep the same margin inside.
    let center = if app.peer_info.chat.is_none()
        || matches!(
            app.peer_info.view,
            super::super::View::Media(Category::Links | Category::Voice | Category::Music)
        ) {
        tile.max - Vec2::splat(5.)
    } else {
        tile.max - Vec2::splat(radius + 6.)
    };
    let p = ui.painter_at(tile.expand(5.));
    if active > 0.
        && !matches!(
            app.peer_info.view,
            super::super::View::Media(Category::Music | Category::Voice)
        )
    {
        p.rect_filled(
            tile,
            if large { 0. } else { 3. },
            color("msgInBgSelected").gamma_multiply(0.32 * active),
        );
    }
    let fill = color("overviewCheckBg").lerp_to_gamma(color("overviewCheckBgActive"), active);
    p.circle(
        center,
        radius,
        fill.gamma_multiply(visible),
        (2., color("overviewCheckBorder").gamma_multiply(visible)),
    );
    if active > 0. {
        let (icon, bounds) = if large {
            (
                mask!(ui, "overview_photo_check"),
                Rect::from_min_size(center - vec2(10.5, 6.5), vec2(20., 14.)),
            )
        } else {
            (
                controls::check_icon(ui),
                Rect::from_min_size(center - vec2(7., 4.), vec2(14., 10.)),
            )
        };
        paint_icon(
            &p,
            &icon,
            bounds,
            color("overviewCheckFgActive").gamma_multiply(active * visible),
        );
    }
}

// A selection consumes the normal click. Target a tile, title, date or
// link exactly once, even if both its row and the child are hovered.
pub(super) fn selecting(app: &RAyugramApp, id: i32, actions: &mut Vec<Action>) -> bool {
    if app.peer_info.gallery.selected.is_empty() {
        return false;
    }
    actions.push(Action::Item(id, Choice::Select));
    true
}

pub(in crate::ui::peer_info) fn header(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    kind: Category,
    actions: &mut Vec<Action>,
) {
    let selected = &app.peer_info.gallery.selected;
    let Some(&first) = selected.first() else {
        return;
    };
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::hover());
    let allowed = all(app, chat, selected);
    let label = super::super::count_text(selected.len() as i32, super::super::category_row(kind).1);
    ui.painter().text(
        bar.left_center() + vec2(53., 0.),
        Align2::LEFT_CENTER,
        label,
        semibold(14.),
        color("windowFg"),
    );
    let mut command = |op: Choice, x: f32| {
        let center = pos2(x, bar.center().y);
        let hit = ui
            .interact(
                Rect::from_center_size(center, Vec2::splat(44.)),
                ui.scope_id().with(("media-command", x.to_bits())),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if hit.hovered() {
            ui.painter()
                .circle_filled(center, 19., color("windowBgOver"));
        }
        let (text, icon) = details(ui, op, true);
        let tint = if hit.hovered() {
            color("windowFg")
        } else {
            color("windowSubTextFg")
        };
        if op == Choice::Clear {
            for delta in [vec2(5., 5.), vec2(5., -5.)] {
                ui.painter()
                    .line_segment([center - delta, center + delta], (1.5, tint));
            }
        } else {
            paint_icon(
                ui.painter(),
                &icon,
                Rect::from_center_size(center, Vec2::splat(24.)),
                tint,
            );
        }
        if hit.clicked() {
            actions.push(Action::Item(first, op));
        }
        hit.on_hover_text(text);
    };
    command(Choice::Clear, bar.left() + 27.);
    let mut right = bar.right() - 28.;
    if allowed.delete {
        command(Choice::Delete, right);
        right -= 46.;
    }
    if allowed.forward {
        command(Choice::Forward, right);
    }
    ui.painter().hline(
        bar.x_range(),
        bar.bottom(),
        Stroke::new(1., color("shadowFg")),
    );
}

pub(in crate::ui::peer_info) fn apply(app: &mut RAyugramApp, chat: &Chat, id: i32, op: Choice) {
    if app.peer_info.chat.is_some_and(|peer| peer != chat.id)
        || app.passcode.locked()
        || app.signing_out
    {
        return;
    }
    let state = &app.peer_info;
    let ids = &state.gallery.selected;
    if op == Choice::Clear {
        app.peer_info.gallery.selected.clear();
        return;
    }
    let Some(message) = current(app, chat.id, id) else {
        return;
    };
    if op == Choice::Select && selectable(app, chat) {
        let ids = &mut app.peer_info.gallery.selected;
        if !ids.remove(&id) && ids.len() < 100 {
            ids.insert(id);
        }
        return;
    }
    if app.ayu.streamer_mode {
        return;
    }
    match op {
        Choice::Play => super::audio::play(app, chat, id),
        Choice::Forward | Choice::Delete => {
            let allowed = if ids.is_empty() {
                rights(app, chat, message)
            } else if ids.contains(&id) {
                all(app, chat, ids)
            } else {
                return;
            };
            let list: Vec<i32> = if ids.is_empty() {
                vec![id]
            } else {
                ids.iter().copied().collect()
            };
            if op == Choice::Forward && allowed.forward {
                crate::ui::forwarding::from_selection(app, chat.id, &list);
            } else if op == Choice::Delete && allowed.delete {
                crate::ui::chats::deletion::open(app, chat.id, &list);
            }
        }
        Choice::Save | Choice::Cancel | Choice::Reveal | Choice::Open => {
            let Some(media) = document(message) else {
                return;
            };
            let row = download(app, chat.id, message);
            if let Some(row) = row.filter(|r| r.active()) {
                if matches!(op, Choice::Cancel | Choice::Open) {
                    row.cancel();
                }
                return;
            }
            if !app.allows_copy(chat.id, message) {
                return;
            }
            if let Some(file) = row
                .map(|row| row.id)
                .filter(|_| matches!(op, Choice::Open | Choice::Reveal))
            {
                if let Some(mut files) = app.peer_info.gallery.files.take() {
                    files.shared_file(app, file, op == Choice::Reveal);
                    app.peer_info.gallery.files = Some(files);
                }
            } else if matches!(op, Choice::Open | Choice::Save) {
                app.download_media_with_dialog(chat.id, id, media, op == Choice::Save);
            }
        }
        _ => {}
    }
}

pub(in crate::ui::peer_info) fn prepare(app: &mut RAyugramApp, chat: &Chat, kind: Category) {
    if !selectable(app, chat) {
        app.peer_info.gallery.selected.clear();
    }
    if app.ayu.streamer_mode
        || app.downloads.is_none()
        || !matches!(
            kind,
            Category::Files | Category::Music | Category::Videos | Category::Gifs | Category::Voice
        )
    {
        app.peer_info.gallery.files = None;
        return;
    }
    let mut files = app.peer_info.gallery.files.take().unwrap_or_default();
    files.update_shared(app);
    app.peer_info.gallery.files = Some(files);
}

pub(in crate::ui::peer_info) fn warning(root: &egui::Ui, app: &mut RAyugramApp) -> bool {
    let Some(mut files) = app.peer_info.gallery.files.take() else {
        return false;
    };
    let shown = files.shared_warning(root, app);
    app.peer_info.gallery.files = Some(files);
    shown
}

pub(super) fn download_icon(
    ui: &egui::Ui,
    app: &RAyugramApp,
    row: Option<&Row>,
    tile: Rect,
    tone: usize,
    art: bool,
    hover: bool,
) {
    let center = tile.center();
    let tint = color("historyFileThumbIconFg");
    let backgrounds = [
        ["msgFile1BgDark", "msgFile1BgOver"],
        ["msgFile2BgDark", "msgFile2BgOver"],
        ["msgFile3BgDark", "msgFile3BgOver"],
        ["msgFile4BgDark", "msgFile4BgOver"],
        ["msgDateImgBg", "msgDateImgBgOver"],
    ];
    let key = backgrounds[if art { 4 } else { tone }][usize::from(hover)];
    let p = ui.painter();
    p.circle_filled(center, 18., color(key));
    let rect = Rect::from_center_size(center, Vec2::splat(24.));
    if let Some(transfer) = row.filter(|r| r.active()) {
        let progress = (transfer.received() as f32 / transfer.total.max(1) as f32).clamp(0.01, 1.);
        let start = -std::f32::consts::FRAC_PI_2;
        let sweep = std::f32::consts::TAU * progress;
        p.add(egui::Shape::line(
            (0..=40)
                .map(|i| center + Vec2::angled(start + sweep * i as f32 / 40.) * 16.)
                .collect(),
            Stroke::new(2., tint),
        ));
        paint_icon(p, &mask!(ui, "history_file_cancel"), rect, tint);
    } else {
        paint_icon(p, &app.assets.history_file_download, rect, tint);
    }
}

#[cfg(test)]
mod tests;

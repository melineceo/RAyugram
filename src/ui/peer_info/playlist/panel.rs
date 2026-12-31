//! The hover list is backed by the active queue, not by the profile dialog.
//! The profile may have been closed or navigated away from since playback began.
use super::super::media::commands::{self, Choice};
use super::*;
use crate::ui::chats;

pub(super) fn open_for_edit(app: &mut RAyugramApp, chat: &Chat) -> bool {
    if app.peer_info.chat.is_some() || app.ayu.streamer_mode || app.show_settings {
        return false;
    }
    let m = &app.extras.music;
    let snapshot = List {
        rows: m.rows().to_vec(),
        saved: m.saved().clone(),
        next: m.cursor(),
        initialized: true,
        revision: m.token,
        ..Default::default()
    };
    open_link(app, chat.clone());
    if app.peer_info.chat != Some(chat.id) {
        return false;
    }
    app.peer_info.view = View::Playlist;
    app.peer_info.playlist = snapshot;
    true
}

pub(in crate::ui) fn audio_panel(
    root: &egui::Ui,
    app: &mut RAyugramApp,
    peer: i64,
    rect: Rect,
    reset: bool,
) {
    if app.ayu.streamer_mode
        || app.show_settings
        || app.peer_info.chat.is_some()
        || peer == 0
        || app.passcode.locked()
        || app.signing_out
    {
        app.extras.music.close_panel();
        return;
    }
    let Some(chat) = music::source(app, peer) else {
        return;
    };
    let n = app.extras.music.rows().len();
    if n <= 1 {
        return;
    }
    let history = app.extras.music.history_queue();
    if reset {
        app.peer_info.gallery.selected.clear();
    }
    commands::prepare(app, &chat, Category::Music);
    let selected = app.extras.music.active_index();
    let selected = if history {
        let m = &app.extras.music;
        app.peer_info
            .gallery
            .selected
            .retain(|i| m.source_message(peer, *i).is_some());
        n - 1 - selected
    } else {
        selected
    };
    let mut actions = vec![];
    let mut more = false;
    let id = root
        .scope_id()
        .with(("player-queue", app.account.id, app.auth_generation, peer));
    egui::Area::new(id)
        .fixed_pos(rect.min)
        .movable(false)
        .order(egui::Order::Foreground)
        .default_size(rect.size())
        .show(root.ctx(), |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            chats::popup_frame().inner_margin(0).show(ui, |ui| {
                ui.set_min_size(rect.size());
                ui.set_max_width(rect.width());
                let mut scroll = crate::ui::scroll::vertical(ui, "songs", false)
                    .auto_shrink([false, false])
                    .max_height((rect.height() - 10.).max(1.));
                if reset {
                    scroll = scroll.vertical_scroll_offset(selected as f32 * row::HEIGHT);
                }
                let out = scroll.show(ui, |ui| {
                    ui.add_space(5.);
                    let (bounds, _) = ui.allocate_exact_size(
                        vec2(ui.available_width(), n as f32 * row::HEIGHT),
                        Sense::hover(),
                    );
                    let visible = bounds.intersect(ui.clip_rect());
                    if visible.is_positive() {
                        let first = ((visible.top() - bounds.top()) / row::HEIGHT) as usize;
                        let last =
                            ((visible.bottom() - bounds.top()) / row::HEIGHT).ceil() as usize;
                        row::paint(
                            ui,
                            app,
                            &chat,
                            bounds,
                            first.min(n)..last.min(n),
                            Surface::Panel,
                            &mut actions,
                        );
                        more = last + 1 >= n;
                    }
                    ui.add_space(5.);
                });
                crate::ui::scroll::overlay(ui, &out, crate::ui::scroll::Kind::Dialogs);
            });
        });
    if more {
        music::extend_queue(app, true);
    }
    for act in actions {
        match act {
            Action::Music(art) => music::apply(app, art),
            Action::Track(event) => {
                if !matches!(event, Event::Play(_) | Event::Download(_)) {
                    app.extras.music.close_panel();
                }
                dispatch(app, &chat, event, Surface::Panel);
                break;
            }
            Action::OpenMessage(id) if history && commands::current(app, peer, id).is_some() => {
                app.extras.music.close_panel();
                app.open_saved_original(peer, id);
                break;
            }
            Action::Item(id, op) if history => {
                if matches!(
                    op,
                    Choice::Forward | Choice::Delete | Choice::Save | Choice::Reveal
                ) {
                    app.extras.music.close_panel();
                }
                commands::apply(app, &chat, id, op);
                break;
            }
            _ => {}
        }
    }
}

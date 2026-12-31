//! Dialogs::Suggestions — frequently contacted peers and per-session recent results.
use super::*;
use crate::telegram::store_settings::bot_payments::label;
use crate::ui::{assets::MenuIcon, chats::entry_menu, history_menu, power, settings_folders};

fn tr(key: &str, fallback: &str) -> String {
    label(key, 0, fallback, &[])
}

pub(super) enum Suggestion {
    Window(i64),
    Info(i64),
    Folder(i64, settings_folders::menu::Choice),
    RemoveRecent(i64),
    RemoveFrequent(i64),
    RemoveApp(i64),
    Clear { frequent: bool },
    Recent(i64),
    Result(i64),
    Top(i64),
    App(i64, String),
}

const CELL: f32 = 66.;
const ROW: f32 = 77.;
const PHOTO: f32 = 46.;

fn has_more(count: usize, width: f32) -> bool {
    count as f32 * CELL > width + CELL * 2. / 3.
}

pub(super) fn recent_chats(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    state: &mut SearchState,
    selected: &mut Option<Suggestion>,
    available_height: f32,
) {
    let start = ui.cursor().top();
    let peers = &app.top_peers;
    if !peers.is_empty() {
        let more = has_more(peers.len(), ui.available_width());
        if !more {
            state.expanded = false;
            state.has_toggled = false;
        }
        let link = more.then(|| {
            if state.expanded {
                tr("lng_recent_frequent_collapse", "Свернуть")
            } else if state.has_toggled {
                tr("lng_recent_frequent_all", "Показать все")
            } else {
                tr("lng_channels_your_more", "Все")
            }
        });
        let (_, response) = section_header(
            ui,
            &tr("lng_recent_frequent", "Частые контакты"),
            link.as_deref(),
        );
        if more && response.clicked() {
            state.expanded = !state.expanded;
            state.has_toggled = true;
        }
        top_peers_strip(ui, app, state, selected);
    }

    let recent = app.recent_peers.list();
    if recent.is_empty() {
        let height = available_height - (ui.cursor().top() - start);
        empty_art(
            ui,
            false,
            height,
            &tr(
                "lng_recent_none",
                "Здесь появятся результаты\nнедавнего поиска.",
            ),
        );
        return;
    }
    if section_header(
        ui,
        &tr("lng_recent_title", "Недавние"),
        Some(&tr("lng_recent_clear", "Очистить")),
    )
    .1
    .clicked()
    {
        state.hide_frequent = false;
        state.confirm_clear = true;
    }
    ui.add_space(4.);
    for saved in recent {
        let chat = find_chat(app, saved.id).unwrap_or(saved);
        if let Some(choice) = recent_row(ui, app, chat, true) {
            *selected = Some(choice);
        }
    }
    ui.add_space(4.);
}

pub(super) fn empty_art(ui: &mut egui::Ui, results: bool, height: f32, title: &str) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height.max(220.)),
        Sense::hover(),
    );
    let center = rect.center().x;
    let top = rect.top() + ((rect.height() - 120.) / 3.).floor();
    if let Some(texture) = super::super::super::peer_search::empty_icon(ui.ctx(), results) {
        paint_icon(
            ui.painter(),
            &texture,
            Rect::from_center_size(egui::pos2(center, top + 60.), Vec2::splat(100.)),
            Color32::WHITE,
        );
    }
    ui.painter().text(
        egui::pos2(center, top + 130.),
        Align2::CENTER_TOP,
        title,
        FontId::proportional(14.),
        palette_color("windowSubTextFg"),
    );
}

fn top_peers_strip(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    state: &SearchState,
    selected: &mut Option<Suggestion>,
) {
    let peers = &app.top_peers;
    let width = ui.available_width();
    let columns = ((width / CELL).floor() as usize).max(1);
    let id = ui.scope_id().with(("top-peers", state.owner));
    let progress = ui.ctx().animate_bool_with_time_and_easing(
        id.with("expand"),
        state.expanded,
        power::interface_duration(ui.ctx(), 0.24),
        |t| 1. - (1. - t).powi(5),
    );
    let rows = peers.len().div_ceil(columns);
    let height = ROW + ((rows - 1) as f32 * ROW * progress).round();
    let step = CELL + (width / columns as f32 - CELL) * progress;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    child.shrink_clip_rect(rect);
    let mut shift = ui.data(|data| data.get_temp::<f32>(id)).unwrap_or_default();
    let max = (peers.len() as f32 * CELL - width).max(0.);
    if state.expanded && progress >= 1. {
        shift = 0.;
    }
    if !state.expanded && max > 0. && ui.rect_contains_pointer(rect) {
        let delta = ui.input(|i| i.smooth_scroll_delta());
        shift -= if delta.x.abs() > delta.y.abs() {
            delta.x
        } else {
            delta.y
        };
    }
    shift = shift.clamp(0., max);
    let offset = (shift * (1. - progress)).round();
    for (index, entry) in peers.iter().enumerate() {
        let (row, col) = if progress > 0. {
            (index / columns, index % columns)
        } else {
            (0, index)
        };
        let cell = Rect::from_min_size(
            rect.min
                + egui::vec2(
                    (col as f32 * step + (step - CELL) * 0.5).round() - offset,
                    row as f32 * ROW,
                ),
            egui::vec2(CELL, ROW),
        );
        if !child.is_rect_visible(cell) {
            continue;
        }
        let response = child
            .interact(
                cell,
                id.with(entry.chat_id),
                if state.expanded {
                    Sense::click()
                } else {
                    Sense::click_and_drag()
                },
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.dragged() && !state.expanded {
            shift = (shift - response.drag_delta().x).clamp(0., max);
            ui.ctx().request_repaint();
        }
        let hover = response.hovered() || response.is_pointer_button_down_on();
        if hover {
            child.painter().rect_filled(
                Rect::from_min_size(cell.min + egui::vec2(3., 3.), egui::vec2(60., 70.)),
                4.,
                palette_color("dialogsBgOver"),
            );
        }
        let data;
        let chat = if let Some(chat) = find_chat(app, entry.chat_id) {
            chat
        } else {
            data = peer_chat(app, &entry.avatar_peer, entry.title.clone());
            &data
        };
        let center = cell.min + egui::vec2(33., 31.);
        paint_search_avatar(&child, app, chat, center, PHOTO);
        if !app.ayu.streamer_mode {
            if chat.is_online() {
                let at = center + egui::vec2(16., 16.);
                let bg = palette_color(if hover { "dialogsBgOver" } else { "dialogsBg" });
                child.painter().circle_filled(at, 7., bg);
                child
                    .painter()
                    .circle_filled(at, 5., palette_color("dialogsOnlineBadgeFg"));
            }
            let badge = super::super::chat_counter(chat, app.filter_dialogs.get(&chat.id));
            if let Some(count) = counter(badge) {
                paint_badge(
                    &child,
                    app,
                    chat,
                    center.x + 23.,
                    center.y - 14.,
                    &count,
                    hover,
                    true,
                );
            }
        }
        let title = ellipsize(
            &child,
            if app.ayu.streamer_mode {
                "…"
            } else {
                &entry.title
            },
            FontId::proportional(11.),
            54.,
        );
        child.painter().text(
            egui::pos2(cell.center().x, cell.top() + 56.),
            Align2::CENTER_TOP,
            title,
            FontId::proportional(11.),
            palette_color("dialogsNameFg"),
        );
        if response.clicked() {
            *selected = Some(Suggestion::Top(entry.chat_id));
        } else if let Some(choice) = menu(&response, app, chat, Source::Frequent) {
            *selected = Some(choice);
        }
    }
    ui.data_mut(|data| data.insert_temp(id, shift));
}

fn counter(badge: Option<i32>) -> Option<String> {
    badge.map(|count| match count {
        0 => " ".into(),
        1000.. => format!("{}K", count / 1000),
        _ => count.to_string(),
    })
}

fn paint_badge(
    ui: &egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    right: f32,
    y: f32,
    count: &str,
    hover: bool,
    outline: bool,
) -> f32 {
    let muted = app.filter_dialogs.get(&chat.id).is_some_and(|d| d.muted);
    let bg = palette_color(match (muted, hover) {
        (true, true) => "dialogsUnreadBgMutedOver",
        (true, false) => "dialogsUnreadBgMuted",
        (false, true) => "dialogsUnreadBgOver",
        (false, false) => "dialogsUnreadBg",
    });
    let galley = ui.painter().layout_no_wrap(
        count.to_owned(),
        semibold(12.),
        palette_color("dialogsUnreadFg"),
    );
    let height = super::super::DIALOG_UNREAD_HEIGHT;
    let w = (galley.size().x + super::super::DIALOG_UNREAD_PADDING * 2.).max(height);
    let badge = Rect::from_center_size(egui::pos2(right - w / 2., y), egui::vec2(w, height));
    if outline {
        ui.painter().rect_filled(
            badge.expand(1.),
            height / 2. + 1.,
            palette_color(if hover { "dialogsBgOver" } else { "dialogsBg" }),
        );
    }
    ui.painter().rect_filled(badge, height / 2., bg);
    ui.painter()
        .galley(badge.center() - galley.size() / 2., galley, Color32::WHITE);
    badge.left()
}

fn recent_status(app: &RAyugramApp, chat: &Chat) -> (String, bool) {
    if chat.kind == ChatKind::Private && !chat.bot && chat.presence.is_none() {
        let known = app
            .directory
            .peers
            .iter()
            .chain(app.top_peers.iter().map(|x| &x.avatar_peer))
            .find(|p| p.id().bot_api_dialog_id() == Some(chat.id));
        if let Some(Peer::User(user)) = known {
            use crate::telegram::profile::{presence_from_raw, presence_text};
            if let Some(status) = presence_text(&presence_from_raw(user.status()), Local::now()) {
                return status;
            }
        }
    }
    crate::ui::chats::chat_status(chat)
}

pub(super) fn recent_row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    recent: bool,
) -> Option<Suggestion> {
    let (row, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), SEARCH_ROW_HEIGHT),
        Sense::click(),
    );
    if !ui.is_rect_visible(row) {
        return None;
    }
    if recent && let Some(choice) = menu(&response, app, chat, Source::Recent) {
        return Some(choice);
    }
    let hover = response.hovered()
        || response.is_pointer_button_down_on()
        || entry_menu::is_open(&response, app, chat.id, "recent");
    if hover {
        ui.painter()
            .rect_filled(row, 0., palette_color("contactsBgOver"));
    }
    let hidden = app.ayu.streamer_mode;
    let x = row.left() + 64.;
    let mut right = row.right() - 10.;
    let mut open_app = false;
    if !hidden && chat.kind != ChatKind::Saved {
        let badge = super::super::chat_counter(chat, app.filter_dialogs.get(&chat.id));
        if let Some(count) = counter(badge) {
            right = paint_badge(ui, app, chat, right, row.center().y, &count, hover, false) - 10.;
        } else if super::super::main_app_available(chat, badge, hidden) {
            let title = tr("lng_profile_open_app_short", "Открыть");
            let w = ui
                .painter()
                .layout_no_wrap(title.clone(), semibold(13.), Color32::WHITE)
                .size()
                .x
                + 18.;
            let button = Rect::from_min_size(
                egui::pos2(row.right() - 16. - w, row.center().y - 10.),
                egui::vec2(w, 20.),
            );
            let over = hover && ui.rect_contains_pointer(button);
            ui.painter().rect_filled(
                button,
                10.,
                palette_color(if over {
                    "activeButtonBgOver"
                } else {
                    "activeButtonBg"
                }),
            );
            ui.painter().text(
                button.center(),
                Align2::CENTER_CENTER,
                title,
                semibold(13.),
                palette_color(if over {
                    "activeButtonFgOver"
                } else {
                    "activeButtonFg"
                }),
            );
            right = button.left() - 10.;
            open_app = response
                .interact_pointer_pos()
                .is_some_and(|p| button.contains(p));
        }
    }
    paint_search_avatar(ui, app, chat, row.min + egui::vec2(31., 28.), 42.);
    let (status, active) = if hidden {
        (String::new(), false)
    } else {
        recent_status(app, chat)
    };
    let w = (right - x).max(1.);
    let title = ellipsize(ui, if hidden { "…" } else { &chat.title }, semibold(13.), w);
    ui.painter().text(
        egui::pos2(x, row.top() + if status.is_empty() { 19. } else { 9. }),
        Align2::LEFT_TOP,
        title,
        semibold(13.),
        palette_color("contactsNameFg"),
    );
    if !status.is_empty() {
        let text = ellipsize(ui, &status, FontId::proportional(13.), w);
        ui.painter().text(
            egui::pos2(x, row.top() + 30.),
            Align2::LEFT_TOP,
            text,
            FontId::proportional(13.),
            palette_color(if active {
                "contactsStatusFgOnline"
            } else if hover {
                "contactsStatusFgOver"
            } else {
                "contactsStatusFg"
            }),
        );
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
        .then(|| {
            if open_app {
                Suggestion::App(chat.id, chat.title.clone())
            } else {
                Suggestion::Recent(chat.id)
            }
        })
}

/// A recent search is local. Top peers are managed separately by contacts.*.
pub(super) fn remove_frequent(app: &RAyugramApp, one: Option<i64>) {
    use crate::telegram::{Command, settings_privacy::OverviewAction};
    let action = match one {
        Some(id) if app.top_peers.iter().any(|entry| entry.chat_id == id) => {
            OverviewAction::RemoveTop(id)
        }
        Some(_) => return,
        None => OverviewAction::TopContacts(Some(false)),
    };
    app.send(Command::PrivacyOverview {
        account: app.account.id,
        generation: app.auth_generation,
        action,
        peer: None,
    });
}

// Dialogs::Suggestions::FillEntryMenu. An explicit menu command to show the
// history doesn't count as picking a new search result.
#[derive(Clone,Copy,PartialEq,Eq)]
pub(super) enum Source { Frequent, Recent, App }
pub(super) fn menu(r: &Response, app: &RAyugramApp, chat: &Chat, source:Source) -> Option<Suggestion> {
    use entry_menu::{button, divider};
    let id = chat.id;
    let frequent=source==Source::Frequent;
    let key = match source { Source::Frequent=>"frequent",Source::Recent=>"recent", Source::App=>"search-app" };
    let folders = settings_folders::menu::available(app, id);
    let mut result = None;
    entry_menu::popup(
        r,
        app,
        id,
        key,
        241.,
        (if folders { 242. } else { 208. }) - if source==Source::App {34.}else{0.},
        |ui| {
            let (open, info, icon) = if chat.community {
                (
                    tr("lng_context_open_community", "Перейти в сообщество"),
                    tr("lng_context_view_community", "Информация о сообществе"),
                    MenuIcon::Community,
                )
            } else if chat.kind == ChatKind::Group {
                (
                    tr("lng_context_open_group", "Перейти в группу"),
                    tr("lng_context_view_group", "Информация о группе"),
                    MenuIcon::Chat,
                )
            } else if chat.kind == ChatKind::Channel {
                (
                    tr("lng_context_open_channel", "Перейти в канал"),
                    tr("lng_context_view_channel", "Описание канала"),
                    MenuIcon::Channel,
                )
            } else {
                (
                    tr("lng_profile_send_message", "Отправить сообщение"),
                    tr("lng_context_view_profile", "Показать профиль"),
                    MenuIcon::Chat,
                )
            };
            if entry_menu::new_window(ui, app) {
                result = Some(Suggestion::Window(id));
            }
            if button(ui, app, icon, &open, false) {
                result = Some(Suggestion::Top(id));
            }
            if folders && let Some(choice) = settings_folders::menu::show(ui, app, chat) {
                result = Some(Suggestion::Folder(id, choice));
            }
            let info_icon = if id > 0 {
                MenuIcon::Profile
            } else {
                MenuIcon::Info
            };
            if button(ui, app, info_icon, &info, false) {
                result = Some(Suggestion::Info(id));
            }
            divider(ui);
            if button(
                ui,
                app,
                MenuIcon::Delete,
                &tr("lng_recent_remove", "Убрать из недавних"),
                true,
            ) {
                result=Some(match source {
                    Source::Frequent=>Suggestion::RemoveFrequent(id),
                    Source::Recent=>Suggestion::RemoveRecent(id),
                    Source::App=>Suggestion::RemoveApp(id),
                });
            }
            if source==Source::App {return;}
            let label = if frequent {
                tr("lng_recent_hide_top", "Убрать все и отключить")
            } else {
                tr("lng_recent_clear_all", "Очистить все")
            };
            if button(ui, app, MenuIcon::Close, &label, true) {
                result = Some(Suggestion::Clear { frequent });
            }
        },
    );
    result
}

pub(super) fn clear_confirmation(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    state: &mut SearchState,
) {
    let ctx = ui.ctx();
    let id = egui::Id::unique(("recent-clear-confirm", state.owner));
    let area = egui::Modal::default_area(id).anchor(Align2::CENTER_CENTER, egui::vec2(0., 12.));
    let modal = egui::Modal::new(id)
        .area(area)
        .frame(
            egui::Frame::new()
                .fill(palette_color("boxBg"))
                .corner_radius(6.),
        )
        .backdrop_color(palette_color("layerBg"))
        .show(ctx, |ui| {
            ui.set_width(320_f32.min((ctx.content_rect().width() - 20.).max(1.)));
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            history_menu::confirmation_text(
                ui,
                &if state.hide_frequent {
                    tr(
                        "lng_recent_hide_sure",
                        "Убрать все частые контакты и отключить подсказки?",
                    )
                } else {
                    tr("lng_recent_clear_sure", "Очистить историю поиска?")
                },
            );
            history_menu::footer(ui, &tr("lng_box_ok", "ОК"), false, true, false, true)
        });
    let accept = modal.inner.0
        || (modal.is_top_modal
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)));
    if accept {
        if state.hide_frequent {
            remove_frequent(app, None);
        } else {
            app.forget_recent(None);
        }
    }
    if accept || modal.inner.1 || modal.should_close() {
        state.confirm_clear = false;
        state.hide_frequent = false;
        ui.memory_mut(|m| m.request_focus(input_id()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn top_peers_expand_only_after_two_thirds_overflow() {
        assert!(!has_more(5, 286.));
        assert!(has_more(5, 285.));
        assert!(!has_more(5, 346.));
        assert!(has_more(6, 346.));
    }
    #[test]
    fn recent_badges_use_compact_counters_and_keep_explicit_marks() {
        assert_eq!(counter(None), None);
        assert_eq!(counter(Some(0)).as_deref(), Some(" "));
        assert_eq!(counter(Some(999)).as_deref(), Some("999"));
        assert_eq!(counter(Some(1999)).as_deref(), Some("1K"));
    }
}

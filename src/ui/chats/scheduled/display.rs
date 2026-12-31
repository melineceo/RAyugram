use super::*;
use crate::model::{Chat, ChatKind, Message, format_day};
use crate::ui::language::key_text;
use crate::ui::{
    assets::MenuIcon,
    channel_settings,
    chats::{self as ch, AttachCallbacks, MainAction, MenuClick},
    history_menu,
    theme::{color, semibold},
};
use eframe::egui::{self, Align2, Rect, Vec2, vec2};

fn header(ui: &mut Ui, app: &mut App, chat: &Chat) -> bool {
    let mut back = false;
    egui::Panel::top(("scheduled-top", chat.id))
        .exact_size(ch::TOP_BAR_HEIGHT)
        .frame(egui::Frame::new().fill(color("windowBg")))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let r = ui.available_rect_before_wrap();
            let arrow = Rect::from_min_size(r.min, vec2(52., ch::TOP_BAR_HEIGHT));
            back = crate::ui::widgets::info_back(ui, arrow, ui.scope_id().with("scheduled-back"))
                .clicked();
            let title = if chat.kind == ChatKind::Saved {
                key_text("lng_reminder_messages", "Напоминания")
            } else {
                key_text("lng_scheduled_messages", "Отложенные сообщения")
            };
            ui.painter().text(
                arrow.right_center(),
                Align2::LEFT_CENTER,
                title,
                semibold(14.),
                color("windowFg"),
            );
            let (poll, tasks) = ch::attach_menu::forms(
                chat,
                app.account.premium,
                crate::ui::send_files::restrictions(app, chat.id),
            );
            if poll || tasks {
                let rect = Rect::from_min_size(
                    r.right_top() - vec2(ch::TOP_BAR_MENU_WIDTH, 0.),
                    vec2(ch::TOP_BAR_MENU_WIDTH, ch::TOP_BAR_HEIGHT),
                );
                let button =
                    ch::chat_menu_button(ui, rect, ui.scope_id().with(("scheduled-menu", chat.id)));
                let w = 167.;
                egui::Popup::menu(&button)
                    .open_memory(button.menu_click().then_some(egui::SetOpenCommand::Toggle))
                    .anchor(rect.right_top() + vec2(-6., 45.))
                    .align(egui::RectAlign::BOTTOM_END)
                    .width(w)
                    .style(history_menu::menu_style)
                    .frame(history_menu::history_popup_frame())
                    .show(|ui| {
                        ui.set_width(w);
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        for (allowed, icon, label, mode) in [
                            (
                                poll,
                                MenuIcon::Poll,
                                "Создать опрос",
                                channel_settings::Mode::Poll,
                            ),
                            (
                                tasks,
                                MenuIcon::Checklist,
                                "Создать список",
                                channel_settings::Mode::Checklist,
                            ),
                        ] {
                            if allowed
                                && ch::menu_row_with_padding(
                                    ui,
                                    app.assets.menu.get(&icon),
                                    label,
                                    color("windowFg"),
                                    9.,
                                )
                                .menu_click()
                            {
                                ui.close();
                                channel_settings::open(app, chat, mode);
                            }
                        }
                    });
            }
        });
    back
}
fn label(message: &Message) -> String {
    if message.timestamp == i64::from(crate::telegram::scheduled::ONLINE) {
        return key_text("lng_scheduled_date_until_online", "Когда будет в сети").into_owned();
    }
    key_text("lng_scheduled_date", "Запланировано на {date}")
        .replace("{date}", &format_day(message.timestamp))
}
fn history(ui: &mut Ui, app: &mut App, chat: &Chat, actions: &mut Vec<MainAction>) {
    let r = ui.available_rect_before_wrap();
    let wide = ch::is_wide_chat(&app.appearance, r.width());
    let x = r.left() + ch::service_width(r.width(), wide) / 2.;
    let y = r.top() + (r.height() - 25.) / 3.;
    let Some(entry) = app.scheduled_cache.entries.get(&chat.id) else {
        return;
    };
    let topic = app.scheduled.view.as_ref().and_then(|v| v.topic);
    let Some(rows) = entry.rows.clone() else {
        if let Some(error) = &entry.error {
            let (galley, size) = ch::day_pill_size(ui, error);
            ch::paint_day_pill_at(ui.painter(), galley, size, x, y, 1.);
            let button = ui.interact(
                Rect::from_center_size(egui::pos2(x, y + size.y / 2.), size),
                ui.scope_id().with("retry"),
                egui::Sense::click(),
            );
            if button
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Повторить")
                .clicked()
            {
                modified(app, chat.id);
            }
        }
        return;
    };
    let filtered = rows.messages.iter().filter(|m| {
        topic.is_none()
            || m.forum_topic_id.unwrap_or(crate::telegram::forum::GENERAL) == topic.unwrap()
    });
    let groups = ch::album::Groups::new(filtered.clone());
    let cells = filtered
        .filter(|m| groups.is_leader_or_single(m))
        .collect::<Vec<_>>();
    if cells.is_empty() {
        ch::paint_day_pill(
            ui,
            &key_text(
                "lng_scheduled_messages_empty",
                "Здесь пока нет отложенных сообщений…",
            ),
            y,
            x,
            1.,
        );
        return;
    }
    let mut local = vec![];
    egui::ScrollArea::vertical()
        .id_salt(("scheduled-list", chat.id, topic))
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.add_space(8.);
            let mut previous = None;
            for (i, &m) in cells.iter().enumerate() {
                let day = label(m);
                let same = previous.is_some_and(|p| label(p) == day);
                if !same {
                    ch::day_separator(ui, &day, wide);
                }
                let joined = same && previous.is_some_and(|p| ch::can_attach(chat, p, m));
                let join_next = cells
                    .get(i + 1)
                    .is_some_and(|p| label(p) == day && ch::can_attach(chat, m, p));
                ch::message_bubble(
                    ui,
                    app,
                    chat,
                    m,
                    joined,
                    join_next,
                    groups.for_leader(m),
                    wide,
                    &mut local,
                );
                previous = Some(m);
            }
            ui.add_space(8.);
        });
    // A scheduled item has a separate, non-history id. Do not expose a
    // regular reply, a vote, a reaction or a read receipt for this id.
    actions.extend(local.into_iter().filter(|action| {
        matches!(
            action,
            MainAction::VisibleInlineEmoji(_)
                | MainAction::VisibleLargeEmoji(_)
                | MainAction::OpenTextLink(_)
                | MainAction::LoadMedia(..)
                | MainAction::DownloadMedia(..)
                | MainAction::TouchMedia(..)
                | MainAction::InlineVideo(_)
                | MainAction::OpenMedia(..)
                | MainAction::PlayVoice(..)
        )
    }));
}

pub(super) fn show(
    ui: &mut Ui,
    app: &mut App,
    chat: &Chat,
    attach: AttachCallbacks,
    actions: &mut Vec<MainAction>,
) {
    // Popup::show can close the dots menu while processing Escape.
    // Remember who owned the event before evaluating the header.
    let menu = egui::Popup::is_any_open(ui.ctx());
    let back = header(ui, app, chat);
    let esc = !menu
        && ui.is_enabled()
        && !app.show_settings
        && !app.show_menu
        && !app.scheduled.editing()
        && app.pending_schedule.is_none()
        && !app.emoji_panel.open
        && !app.field_editor.active()
        && !app.attachments.active()
        && !app.voice.has_draft()
        && app.pending_media_send.is_none()
        && !egui::Popup::is_any_open(ui.ctx())
        && ui.memory(|m| m.top_modal_layer().is_none())
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if esc && app.compose_message.is_some() {
        app.cancel_compose();
    } else if back || esc {
        leave(app);
        return;
    }
    ch::composer(ui, app, chat, attach, actions);
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(color("sideBarBg")))
        .show(ui, |ui| {
            if let Some(texture) = crate::ui::saved_appearance::background(app, chat.id) {
                crate::ui::saved_appearance::paint_background(ui, app, chat.id, texture);
            } else {
                app.wallpapers
                    .rotation
                    .paint(ui, &app.assets.background, &app.appearance);
            }
            history(ui, app, chat, actions);
        });
}

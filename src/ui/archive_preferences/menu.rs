//! Window::Filler::fillArchiveActions, MainMenu::setupArchive and
//! Dialogs::Ui::PaintCollapsedRow. All three entry points share one action list.
use super::{Layout, layout, request, set_layout};
use crate::{
    app::RAyugramApp,
    model::ARCHIVE_ROW_ID,
    telegram::settings_security::labels::tr,
    ui::{
        assets::load_adaptive_mask,
        channel_tools::resource,
        chats, history_menu, peer_info, settings_folders,
        theme::{color, semibold},
    },
};
use eframe::egui::{self, Align2, Rect, Response, Sense, Vec2, vec2};
use std::time::{Duration, Instant};

pub(in crate::ui) const COMPACT_HEIGHT: f32 = 38.;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui) enum Origin {
    List,
    Drawer,
    Header,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Window,
    Divider,
    Collapse,
    Expand,
    MoveToMenu,
    MoveToList,
    Read,
    Search,
    Settings,
    Help,
}

fn actions(origin: Origin, state: Layout, unread: bool) -> Vec<Item> {
    use Item::*;
    let mut rows = Vec::with_capacity(8);
    if origin == Origin::Header {
        rows.push(Search);
    } else {
        rows.extend([Window, Divider]);
        if !state.in_menu {
            rows.push(if state.collapsed { Expand } else { Collapse });
        }
        rows.push(if state.in_menu {
            MoveToList
        } else {
            MoveToMenu
        });
        if unread {
            rows.push(Read);
        }
    }
    rows.extend([Divider, Settings, Help]);
    rows
}

impl Item {
    fn label(self) -> &'static str {
        match self {
            Self::Window => tr("lng_context_new_window", "Открыть в отдельном окне"),
            Self::Divider => "",
            Self::Collapse => tr("lng_context_archive_collapse", "Свернуть"),
            Self::Expand => tr("lng_context_archive_expand", "Показать"),
            Self::MoveToMenu => tr("lng_context_archive_to_menu", "Перенести в главное меню"),
            Self::MoveToList => tr("lng_context_archive_to_list", "Перенести в список чатов"),
            Self::Read => tr("lng_context_mark_read", "Пометить как прочитанное"),
            Self::Search => tr("lng_dlg_filter", "Поиск"),
            Self::Settings => tr("lng_context_archive_settings", "Настройки архива"),
            Self::Help => tr("lng_context_archive_how_does_it_work", "Как это работает?"),
        }
    }

    fn row(self, ui: &mut egui::Ui) -> bool {
        let icon = match self {
            Self::Window => resource!("menu/new_window"),
            Self::Collapse => resource!("menu/collapse"),
            Self::Expand => resource!("menu/expand"),
            Self::MoveToMenu => resource!("menu/move_to_menu"),
            Self::MoveToList => resource!("menu/move_from_menu"),
            Self::Read => resource!("menu/read"),
            Self::Search => resource!("menu/search"),
            Self::Settings => resource!("menu/manage"),
            Self::Help => resource!("menu/faq"),
            Self::Divider => {
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 14.), Sense::hover());
                ui.painter()
                    .rect_filled(rect.shrink2(vec2(0., 4.)), 0., color("menuSeparatorFg"));
                return false;
            }
        };
        let label = self.label();
        let icon = load_adaptive_mask(ui.ctx(), label, icon);
        let r = chats::menu_row_with_padding(ui, Some(&icon), label, color("windowFg"), 13.);
        r.clicked() || r.secondary_clicked()
    }

    fn apply(self, app: &mut RAyugramApp) {
        let state = layout(app);
        match self {
            Self::Window => app.open_peer_window(ARCHIVE_ROW_ID),
            Self::Collapse | Self::Expand => set_layout(
                app,
                Layout {
                    collapsed: self == Self::Collapse,
                    ..state
                },
            ),
            Self::MoveToMenu | Self::MoveToList => {
                let in_menu = self == Self::MoveToMenu;
                set_layout(app, Layout { in_menu, ..state });
                app.archive_panel.toast = in_menu.then(|| Instant::now() + Duration::from_secs(5));
                app.show_menu = false;
            }
            Self::Read => settings_folders::manage::mark_archive(app),
            Self::Search => super::begin_search(app),
            Self::Settings => app.archive_panel.open = true,
            Self::Help => {
                app.show_menu = false;
                app.archive_panel.hint = true;
            }
            Self::Divider => {}
        }
        app.context.request_repaint();
    }
}

pub(in crate::ui) fn show(ui: &egui::Ui, r: &Response, app: &mut RAyugramApp, origin: Origin) {
    let id =
        r.id.with(("archive-menu", app.account.id, r.ctx.viewport_id()));
    let header = origin == Origin::Header;
    let trigger = r.secondary_clicked() || (header && r.clicked());
    let open = egui::Popup::is_id_open(&r.ctx, id);
    if !trigger && !open {
        return;
    }
    if trigger && !open {
        request(app, None);
    }
    let unread = !app.ayu.streamer_mode && app.archive_unread.global_badge(true, false) > 0;
    let rows = actions(origin, layout(app), unread);
    let labels = rows.iter().map(|i| i.label()).collect::<Vec<_>>();
    // Keep the icon, label and trailing inset in sync with Action::row.
    let width = (peer_info::menu_width(ui, 159., &labels) - 3.).min(300.);
    let popup = if header {
        egui::Popup::menu(r)
            .open_memory(trigger.then_some(egui::SetOpenCommand::Toggle))
            .anchor(r.rect.right_top() + vec2(-6., 45.))
            .align(egui::RectAlign::BOTTOM_END)
    } else {
        let Some(at) = history_menu::context_anchor(r, id) else {
            return;
        };
        // AddSeparatorAndShiftUp places the centre of the first separator at the cursor.
        let area = r.ctx.content_rect();
        let height = 10. + rows.len() as f32 * 34. - 2. * (34. - 14.);
        let x = if at.x + 5. + width <= area.right() {
            at.x + 5.
        } else {
            at.x - 5. - width
        };
        let y = (at.y - 46.)
            .min(area.bottom() - height - 5.)
            .max(area.top() + 5.);
        egui::Popup::context_menu(r)
            .at_position(egui::pos2(x.max(area.left() + 5.), y))
            .align_alternatives(&[])
    };
    let mut chosen = None;
    popup
        .id(id)
        .width(width)
        .style(history_menu::menu_style)
        .frame(history_menu::history_popup_frame())
        .show(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for item in rows {
                if item.row(ui) {
                    chosen = Some(item);
                    ui.close();
                }
            }
        });
    if let Some(item) = chosen {
        item.apply(app);
    }
}

pub(in crate::ui) fn unread_badge(ui: &egui::Ui, app: &RAyugramApp, r: Rect, in_menu: bool) {
    let unread = app.archive_unread.global_badge(true, false);
    if unread == 0 {
        return;
    }
    let ink = color("dialogsUnreadFg");
    let text = ui
        .painter()
        .layout_no_wrap(unread.to_string(), semibold(12.), ink);
    let (skip, pad, h) = if in_menu {
        (20., 8., 18.)
    } else {
        (10., 10., 19.)
    };
    let size = vec2((text.size().x + pad).max(h), h);
    let rect = Rect::from_min_size(
        egui::pos2(r.right() - skip - size.x, (r.center().y - h / 2.).floor()),
        size,
    );
    ui.painter()
        .rect_filled(rect, 10., color("dialogsUnreadBgMuted"));
    ui.painter()
        .galley(rect.center() - text.size() / 2., text, ink);
}

pub(in crate::ui) fn collapsed(ui: &mut egui::Ui, app: &RAyugramApp) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), COMPACT_HEIGHT), Sense::click());
    if response.hovered() || response.is_pointer_button_down_on() {
        ui.painter().rect_filled(
            rect,
            0.,
            color(if response.is_pointer_button_down_on() {
                "windowBgRipple"
            } else {
                "dialogsBgOver"
            }),
        );
    }
    ui.painter().text(
        rect.left_center() + vec2(18., 0.),
        Align2::LEFT_CENTER,
        tr("lng_archived_name", "Архив"),
        semibold(13.),
        color("dialogsNameFg"),
    );
    unread_badge(ui, app, rect, false);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archive_context_depends_on_location_and_unread_state() {
        use Item::*;
        let mut layout = Layout::default();
        assert_eq!(
            actions(Origin::List, layout, true),
            [
                Window, Divider, Collapse, MoveToMenu, Read, Divider, Settings, Help
            ]
        );
        layout.collapsed = true;
        assert_eq!(
            actions(Origin::List, layout, false),
            [Window, Divider, Expand, MoveToMenu, Divider, Settings, Help]
        );
        layout.in_menu = true;
        assert_eq!(
            actions(Origin::Drawer, layout, true),
            [Window, Divider, MoveToList, Read, Divider, Settings, Help]
        );
        assert_eq!(
            actions(Origin::Header, layout, true),
            [Search, Divider, Settings, Help]
        );
    }

    #[test]
    fn archive_menu_selects_the_same_action_with_both_mouse_buttons() {
        use egui::{Event, Modifiers, PointerButton, Pos2, RawInput};
        for (origin, item) in [
            (Origin::List, Item::Collapse),
            (Origin::Header, Item::Search),
            (Origin::Drawer, Item::Help),
        ] {
            for button in [PointerButton::Primary, PointerButton::Secondary] {
                let ctx = egui::Context::default();
                let mut app = RAyugramApp::isolated(&ctx);
                app.account.id = 123;
                app.show_archive = origin == Origin::Header;
                if origin == Origin::Drawer {
                    set_layout(
                        &mut app,
                        Layout {
                            in_menu: true,
                            collapsed: false,
                        },
                    );
                }
                let pos = egui::pos2(201., 72.);
                let event = |pos, button, pressed| Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                let mut frame = |events: Vec<Event>| {
                    let mut output = ctx.run_ui(
                        RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(690., 512.))),
                            events,
                            ..Default::default()
                        },
                        |ui| {
                            let (_, row) = ui.allocate_exact_size(vec2(300., 95.), Sense::click());
                            show(ui, &row, &mut app, origin);
                        },
                    );
                    output.textures_delta.clear();
                    output.shapes.iter().find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == item.label() => {
                            Some(t.pos + t.galley.size() / 2.)
                        }
                        _ => None,
                    })
                };
                let trigger = if origin == Origin::Header {
                    button
                } else {
                    PointerButton::Secondary
                };
                frame(vec![]);
                frame(vec![Event::PointerMoved(pos)]);
                frame(vec![event(pos, trigger, true)]);
                frame(vec![event(pos, trigger, false)]);
                let action = frame(vec![]).unwrap_or_else(|| panic!("missing {item:?}"));
                frame(vec![Event::PointerMoved(action)]);
                frame(vec![event(action, button, true)]);
                frame(vec![event(action, button, false)]);
                frame(vec![]);
                assert!(!egui::Popup::is_any_open(&ctx));
                match origin {
                    Origin::Header => {
                        assert_eq!(app.archive_panel.search, Some(super::super::Scope::Archive))
                    }
                    Origin::List => assert!(layout(&app).collapsed),
                    Origin::Drawer => assert!(app.archive_panel.hint),
                }
            }
        }
    }

    #[test]
    fn layout_is_local_to_session_and_moving_preserves_collapse() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.account.id = 1;
        Item::Collapse.apply(&mut app);
        Item::MoveToMenu.apply(&mut app);
        assert!(layout(&app).collapsed && layout(&app).in_menu);
        app.account.id = 2;
        assert_eq!(layout(&app), Layout::default());
        app.account.id = 1;
        Item::MoveToList.apply(&mut app);
        assert!(layout(&app).collapsed && !layout(&app).in_menu);
        Item::Expand.apply(&mut app);
        assert!(app.settings.archive_layout.is_empty());
    }
}

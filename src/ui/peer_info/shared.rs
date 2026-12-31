//! The same profile section can be inline, in the third column, or detached.
//! A detached section owns its requests, selection and scroll position. UI
//! navigation outside the section runs after the parent pane has been restored.
use super::*;
use crate::telegram::settings_security::labels::tr;

impl State {
    pub(in crate::ui) fn detached_media(&self) -> bool {
        self.standalone && matches!(self.view, View::Media(_))
    }

    pub(in crate::ui) fn open_forward_draft(
        &mut self,
        destination: crate::ui::forwarding::Handoff,
    ) {
        if let Some(chat) = self.chat {
            self.navigation = Some(Box::new(Navigation(
                chat,
                Action::ForwardMedia(Box::new(destination)),
            )));
        }
    }
}

pub(crate) struct Navigation(i64, Action);
impl Navigation {
    pub(super) fn new(chat: i64, action: Action) -> Self {
        Self(chat, action)
    }

    pub(crate) fn open(self, app: &mut RAyugramApp) {
        if app.passcode.locked() || app.signing_out {
            return;
        }
        match self.1 {
            Action::OpenMessage(message) => {
                app.peer_info = State::default();
                app.open_saved_original(self.0, message);
            }
            Action::ForwardMedia(destination) => destination.install(app),
            Action::Link(link) => {
                link.open(app);
            }
            _ => return,
        }
        app.context
            .send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
        app.context.request_repaint();
    }
}

pub(crate) fn shared_title(kind: Category) -> &'static str {
    view_title(View::Media(kind))
}

pub(super) fn links_search(state: &State) -> bool {
    state.view == View::Media(Category::Links)
        && (!state.gallery.query.is_empty()
            || !state.gallery.input.is_empty()
            || state.media.len() > 10
            || state
                .overview
                .as_ref()
                .and_then(|r| r.as_ref().ok())
                .is_some_and(|o| {
                    o.counters
                        .iter()
                        .any(|&(kind, count)| kind == Category::Links && count > 10)
                }))
}

pub(super) fn handle(
    ui: &egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    kind: Category,
    hit: &egui::Response,
    actions: &mut Vec<Action>,
) {
    let supported = chat.id != app.account.id;
    if supported && separate_click(ui, app, hit) {
        actions.push(Action::Shared(kind, true));
    } else if hit.clicked() {
        actions.push(Action::Shared(kind, false));
    }
}

pub(super) fn separate_click(ui: &egui::Ui, app: &RAyugramApp, hit: &egui::Response) -> bool {
    let mut separate = hit.middle_clicked() || (hit.clicked() && ui.input(|i| i.modifiers.command));
    hit.clone().on_hover_text(tr(
        "lng_new_window_tooltip_ctrl",
        "Нажмите Ctrl и щёлкните, чтобы открыть в отдельном окне.",
    ));
    egui::Popup::context_menu(hit)
        .gap(5.)
        .frame(crate::ui::history_menu::history_popup_frame())
        .show(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.set_width(241.);
            let item = crate::ui::chats::menu_row_with_padding(
                ui,
                app.assets.menu.get(&assets::MenuIcon::NewWindow),
                tr("lng_context_new_window", "Открыть в отдельном окне"),
                color("windowFg"),
                13.,
            );
            if item.clicked() || item.secondary_clicked() {
                separate = true;
                ui.close();
            }
        });
    separate
}

fn prepare(app: &mut RAyugramApp, chat: &Chat, kind: Category) {
    if app.peer_info.standalone
        && app.peer_info.chat == Some(chat.id)
        && app.peer_info.view == View::Media(kind)
    {
        return;
    }
    app.peer_info = State {
        standalone: true,
        side: true,
        chat: Some(chat.id),
        linked: Some(chat.clone()),
        view: View::Media(kind),
        ..State::default()
    };
    media::load(app, chat.id, kind, 0);
}

pub(crate) fn show_shared_window(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    chat: &Chat,
    kind: Category,
) -> Option<Box<Navigation>> {
    if crate::ui::shortcuts::window_shortcuts(ui.ctx(), app) {
        app.passcode.lock_now();
        ui.ctx().request_repaint();
        return None;
    }
    prepare(app, chat, kind);
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(rect, 0., color("windowBg"));
    let mut body = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    draw_overlay(&mut body, app, false, true);
    // The parent includes the custom caption, the shared list starts below it.
    crate::ui::chats::deletion::show(&mut body, app);
    crate::ui::forwarding::show(&mut body, app);
    app.peer_info.navigation.take()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_at_ten_and_eleven_links() {
        let mut state = State {
            view: View::Media(Category::Links),
            ..Default::default()
        };
        for count in [10, 11] {
            state.overview = Some(Ok(Overview {
                counters: vec![(Category::Links, count)],
                ..Default::default()
            }));
            assert_eq!(links_search(&state), count > 10);
        }
        state.view = View::Media(Category::Photos);
        assert!(!links_search(&state));
    }

    #[test]
    fn shared_section_mouse_buttons_and_ctrl_respect_the_profile_owner() {
        use egui::{Event, Modifiers, PointerButton::*, RawInput};
        for (own, button, ctrl, expected) in [
            (false, Primary, false, Some(false)),
            (false, Primary, true, Some(true)),
            (false, Middle, false, Some(true)),
            (false, Secondary, false, None),
            (true, Primary, true, Some(false)),
            (true, Secondary, false, None),
        ] {
            let ctx = egui::Context::default();
            let mut app = RAyugramApp::isolated(&ctx);
            app.account.id = 123;
            let chat = crate::app::test_dialog(if own { 123 } else { 456 });
            let pos = pos2(124., 32.);
            let modifiers = Modifiers {
                ctrl,
                command: ctrl,
                ..Default::default()
            };
            let mut action = None;
            for pressed in [None, Some(true), Some(false)] {
                let mut events = vec![Event::ModifiersChanged(modifiers), Event::PointerMoved(pos)];
                if let Some(pressed) = pressed {
                    events.push(Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        modifiers,
                    });
                }
                let mut output = ctx.run_ui(
                    RawInput {
                        events,
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(590., 380.))),
                        ..Default::default()
                    },
                    |ui| {
                        let (_, hit) = ui.allocate_exact_size(vec2(290., 65.), Sense::click());
                        let mut actions = vec![];
                        handle(ui, &app, &chat, Category::Links, &hit, &mut actions);
                        if let Some(Action::Shared(Category::Links, separate)) = actions.pop() {
                            action = Some(separate);
                        }
                    },
                );
                output.textures_delta.clear();
            }
            assert_eq!(action, expected);
            assert_eq!(egui::Popup::is_any_open(&ctx), button == Secondary && !own);
        }
    }

    #[test]
    fn detached_section_keeps_its_query_and_rejects_late_responses() {
        let mut app = RAyugramApp::isolated(&egui::Context::default());
        let chat = crate::app::test_dialog(55);
        prepare(&mut app, &chat, Category::Links);
        let links = app.peer_info.media_pending.unwrap();
        assert!(!links_search(&app.peer_info));
        app.peer_info.gallery.query = "search".into();
        prepare(&mut app, &chat, Category::Links);
        assert!(links_search(&app.peer_info));
        assert_eq!(app.peer_info.media_pending, Some(links));
        prepare(&mut app, &chat, Category::Files);
        let files = app.peer_info.media_pending.unwrap();
        assert_ne!(links, files);
        assert!(app.peer_info.gallery.query.is_empty());
        app.peer_info.receive_page(links, Err("old".into()));
        assert!(app.peer_info.media_error.is_none());
        assert_eq!(app.peer_info.media_pending, Some(files));
        assert!(app.selected_chat.is_none());
        apply(&mut app, &chat, Action::OpenMessage(3));
        assert!(app.selected_chat.is_none());
        assert!(app.peer_info.navigation.is_some());
        assert!(app.peer_info.standalone);
    }
}

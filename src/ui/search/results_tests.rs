use super::*;
use crate::{
    app::test_dialog,
    model::ARCHIVE_ROW_ID,
    telegram::search::MessageHit,
    ui::archive_preferences::{self, Scope as ArchiveScope},
};
use egui::{Context, Event, PointerButton, RawInput};

struct Rig {
    ctx: Context,
    app: App,
    selection: Id,
    scroll: Id,
}
impl Rig {
    fn new(all: bool) -> Self {
        let ctx = Context::default();
        let mut app = App::isolated(&ctx);
        app.show_archive = true;
        app.account.id = 123;
        app.archived_chats.push(test_dialog(51));
        archive_preferences::begin_search(&mut app);
        if all {
            app.archive_panel.search = Some(ArchiveScope::All);
        }
        app.chat_search = "тест".to_owned();
        let mut rig = Self {
            ctx,
            app,
            selection: Id::NULL,
            scroll: Id::NULL,
        };
        rig.frame(vec![]);
        rig.rows();
        rig
    }
    fn rows(&mut self) {
        let page = &mut self.app.global_search.page;
        page.messages = (1..=50)
            .map(|id| MessageHit {
                chat_id: 51,
                id,
                preview: format!("тест {id}"),
                ..Default::default()
            })
            .collect();
        page.message_count = Some(50);
        self.frame(vec![]);
    }
    fn frame(&mut self, events: Vec<Event>) -> Vec<MainAction> {
        let mut actions = vec![];
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(862., 506.))),
            events,
            ..Default::default()
        };
        let mut output = self.ctx.run_ui(input, |root| {
            let mut ui = root.new_child(
                egui::UiBuilder::new()
                    .max_rect(Rect::from_min_max(pos2(0., 25.), pos2(260., 505.))),
            );
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let field = Id::unique(("archive-search", ui.ctx().viewport_id()));
            let salt = Id::unique((
                "filtered-dialogs",
                field,
                ui.ctx().viewport_id(),
                self.app.account.id,
                self.app.auth_generation,
            ));
            self.selection = salt.with("selection");
            self.scroll = ui.make_persistent_id(egui::IdSalt::new(&salt));
            actions.clear();
            peer_search::show(
                &mut ui,
                &mut self.app,
                &test_dialog(ARCHIVE_ROW_ID),
                &mut actions,
                true,
            );
        });
        output.textures_delta.clear();
        actions
    }
    fn key(&mut self, key: Key) -> Vec<MainAction> {
        let mut actions = vec![];
        for pressed in [true, false] {
            actions.extend(self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]));
        }
        actions
    }
    fn click(&mut self, x: f32, y: f32, button: PointerButton) -> Vec<MainAction> {
        let pos = pos2(x, y);
        let mut actions = vec![];
        for pressed in [true, false] {
            actions.extend(self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button,
                    modifiers: Modifiers::NONE,
                },
            ]));
        }
        actions.extend(self.frame(vec![]));
        actions
    }
    fn state(&self) -> Selection {
        self.ctx
            .data(|d| d.get_temp::<Selection>(self.selection))
            .unwrap()
    }
}

#[test]
fn hover_arrows_and_page_down_select_messages_skipping_headers() {
    let mut r = Rig::new(false);
    r.frame(vec![Event::PointerMoved(pos2(155., 195.))]);
    assert_eq!(r.state().count, 50);
    assert_eq!(r.state().row, Some(0));
    assert!(r.key(Key::ArrowDown).is_empty());
    assert_eq!(r.state().row, Some(1));
    r.key(Key::PageDown);
    assert_eq!(r.state().row, Some(7));
    let choice = r.key(Key::Enter);
    assert!(matches!(
        choice.as_slice(),
        [MainAction::OpenMessage(51, 8)]
    ));
    r.key(Key::PageUp);
    r.key(Key::ArrowUp);
    r.key(Key::ArrowUp);
    assert_eq!(r.state().row, Some(0));
}

#[test]
fn same_query_after_clear_drops_both_scroll_and_selection() {
    let mut r = Rig::new(false);
    r.key(Key::ArrowDown);
    r.ctx
        .data_mut(|d| d.insert_temp(r.scroll.with("bar-offset"), 800f32));
    r.frame(vec![]);
    let offset = |r: &Rig| {
        egui::scroll_area::State::load(&r.ctx, r.scroll)
            .unwrap()
            .clamped_offset()
            .y
    };
    assert!(offset(&r) > 700.);
    r.key(Key::Escape);
    assert!(r.app.chat_search.is_empty() && r.app.global_search.request.is_none());
    r.frame(vec![Event::Text("тест".into())]);
    r.rows();
    assert_eq!(offset(&r), 0.);
    assert_eq!(r.state().row, None);
    r.app.chat_search = "другой".into();
    assert!(r.key(Key::Enter).is_empty());
    assert_eq!(
        r.app.global_search.request.as_ref().unwrap().query,
        "другой"
    );
}

#[test]
fn found_dialog_precedes_the_message_and_enter_opens_the_chosen_kind() {
    let mut r = Rig::new(true);
    r.app.chats.push(Chat {
        title: "Тестовый диалог".into(),
        ..test_dialog(67)
    });
    r.frame(vec![]);
    assert_eq!(r.state().count, 51);
    r.key(Key::ArrowDown);
    r.key(Key::ArrowDown);
    assert!(matches!(
        r.key(Key::Enter).as_slice(),
        [MainAction::OpenMessage(51, 1)]
    ));
    r.key(Key::ArrowUp);
    assert!(matches!(
        r.key(Key::Enter).as_slice(),
        [MainAction::Select(67)]
    ));
    assert!(r.app.archive_panel.search.is_none());
}

#[test]
fn right_click_does_not_submit_a_message_and_x_depends_on_scope() {
    use PointerButton::*;
    for all in [false, true] {
        let mut r = Rig::new(all);
        assert!(r.click(110., 199., Secondary).is_empty());
        assert!(!egui::Popup::is_any_open(&r.ctx));
        assert!(matches!(
            r.click(110., 199., Primary).as_slice(),
            [MainAction::OpenMessage(51, 1)]
        ));
        r.click(241., 126., Secondary);
        assert!(!r.app.chat_search.is_empty());
        r.click(241., 126., Primary);
        assert!(r.app.chat_search.is_empty());
        assert_eq!(r.app.archive_panel.search, Some(ArchiveScope::All));
        assert_eq!(r.app.archive_panel.empty_scope, all);
    }
}

#[test]
fn chat_type_popup_and_scope_picker_distinguish_mouse_buttons() {
    use PointerButton::*;
    let mut r = Rig::new(false);
    r.click(90., 125., Secondary);
    assert!(!egui::Popup::is_any_open(&r.ctx));
    r.click(90., 125., Primary);
    assert!(egui::Popup::is_any_open(&r.ctx));
    r.click(80., 166., Secondary);
    assert!(egui::Popup::is_any_open(&r.ctx));
    assert_eq!(r.app.archive_panel.search, Some(ArchiveScope::Archive));
    r.click(80., 166., Primary);
    assert_eq!(r.app.archive_panel.search, Some(ArchiveScope::All));
    assert!(!egui::Popup::is_any_open(&r.ctx));
    r.rows();
    r.click(217., 160., Secondary);
    assert!(!egui::Popup::is_any_open(&r.ctx));
    r.click(217., 160., Primary);
    assert!(egui::Popup::is_any_open(&r.ctx));
    r.click(300., 287., Secondary);
    let request = r.app.global_search.request.as_ref().unwrap();
    assert_eq!(request.chat_type, ChatType::Groups);
    assert!(request.include_archived);
    assert!(r.app.global_search.page.messages.is_empty());
    r.rows();
    r.click(215., 160., Primary);
    r.click(300., 185., Primary);
    let request = r.app.global_search.request.as_ref().unwrap();
    assert_eq!(request.chat_type, ChatType::Groups);
    assert!(!request.include_archived);
}

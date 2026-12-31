use super::*;
use crate::{
    app::test_dialog,
    telegram::{channel_tools::MenuRights, filters::test_filter_dialog},
};
use egui::{
    Event, Key, Modifiers,
    PointerButton::{self, Primary, Secondary},
};

#[derive(Default)]
struct Harness {
    ctx: egui::Context,
    state: State,
    bot: Details,
}

impl Harness {
    fn open() -> (Self, RAyugramApp) {
        let mut harness = Self::default();
        harness.state.dialog = Some(Dialog::Invite);
        harness.state.invite = Picker::open();
        let mut app = RAyugramApp::isolated(&harness.ctx);
        app.has_more_chats = false;
        app.loading_chats = false;
        for i in 1..=17 {
            let mut chat = test_dialog(-i);
            chat.kind = ChatKind::Group;
            chat.broadcast = false;
            chat.members_count = Some(i as i32);
            chat.title = if i == 1 {
                "Testa".into()
            } else {
                format!("Group {i}")
            };
            let mut dialog = test_filter_dialog(-i);
            dialog.channel_menu = Some(MenuRights {
                joined: true,
                invite_members: true,
                ..Default::default()
            });
            app.chats.push(chat);
            app.filter_dialogs.insert(-i, dialog);
        }
        for _ in 0..4 {
            assert!(harness.frame(&app, vec![]).0.is_none());
        }
        (harness, app)
    }
    fn frame(
        &mut self,
        app: &RAyugramApp,
        events: Vec<Event>,
    ) -> (Option<Work>, Vec<(String, Rect)>) {
        let mut result = None;
        let mut out = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.))),
                events,
                ..Default::default()
            },
            |root| {
                if self.state.dialog.is_some() {
                    let mut body = root.max_rect();
                    body.min.y += 24.;
                    let item = root
                        .scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                            show(ui, app, &test_dialog(20), &self.bot, &mut self.state)
                        })
                        .inner;
                    if item.is_some() {
                        result = item;
                    }
                }
            },
        );
        out.textures_delta.clear();
        (
            result,
            out.shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) => Some((
                        t.galley.job.text.clone(),
                        Rect::from_min_size(t.pos, t.galley.size()),
                    )),
                    _ => None,
                })
                .collect(),
        )
    }
    fn locate(&mut self, app: &RAyugramApp, label: &str) -> Pos2 {
        for _ in 0..2 {
            assert!(self.frame(app, vec![]).0.is_none());
        }
        let (_, rows) = self.frame(app, vec![]);
        rows.iter()
            .find(|(text, _)| text == label)
            .unwrap_or_else(|| panic!("{label} missing in {rows:?}"))
            .1
            .center()
    }
    fn click(&mut self, app: &RAyugramApp, pos: Pos2, button: PointerButton) -> Option<Work> {
        let mut result = None;
        for step in 0..3 {
            let mut events = vec![Event::PointerMoved(pos)];
            if step != 0 {
                events.push(Event::PointerButton {
                    pos,
                    button,
                    pressed: step == 1,
                    modifiers: Modifiers::NONE,
                });
            }
            result = self.frame(app, events).0.or(result);
        }
        result
    }
    fn key(&mut self, app: &RAyugramApp, key: Key) -> Option<Work> {
        let mut result = None;
        for pressed in [true, false] {
            result = self
                .frame(
                    app,
                    vec![Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    }],
                )
                .0
                .or(result);
        }
        result
    }
}

#[test]
fn group_picker_right_click_is_inert_and_cancel_keeps_the_filter() {
    let (mut h, app) = Harness::open();
    // The query and the title are two independent text shapes. Check both
    // and the status in the same frame after applying the filter.
    assert!(h.frame(&app, vec![Event::Text("testa".into())]).0.is_none());
    assert_eq!(h.state.invite.query, "testa");
    h.locate(&app, "Testa");
    let (_, rows) = h.frame(&app, vec![]);
    let at = |label: &str| rows.iter().find(|(s, _)| s == label).unwrap().1.center();
    let first = at("Testa");
    let status = at("1 участник");
    assert!(
        (at("testa").y - 105.).abs() < 3.
            && (first.y - 155.).abs() < 3.
            && (status.y - 176.).abs() < 3.,
        "{rows:?}"
    );
    assert!(h.click(&app, first, Secondary).is_none());
    assert!(h.state.invite.stage == Stage::List);
    assert!(h.click(&app, first, Primary).is_none());
    h.locate(&app, "Добавить бота в «Testa»?");
    let cancel = h.locate(&app, "Отмена");
    assert!(h.click(&app, cancel, Primary).is_none());
    h.locate(&app, "Testa");
    assert_eq!(h.state.invite.query, "testa");
    assert!(h.key(&app, Key::Escape).is_none());
    assert!(h.state.invite.query.is_empty() && h.state.dialog == Some(Dialog::Invite));
    assert!(h.key(&app, Key::Escape).is_none());
    assert!(h.state.dialog.is_none());
}

#[test]
fn page_navigation_passes_through_first_row_and_stops_at_edges() {
    let (mut h, app) = Harness::open();
    for (key, expected) in [
        (Key::PageUp, None),
        (Key::PageDown, Some(-1)),
        (Key::PageDown, Some(-17)),
        (Key::PageDown, Some(-17)),
        (Key::ArrowUp, Some(-16)),
        (Key::PageUp, Some(-1)),
        (Key::PageUp, None),
    ] {
        assert!(h.key(&app, key).is_none());
        assert_eq!(h.state.invite.selected, expected);
        assert_eq!(h.state.invite.stage, Stage::List);
    }
}

#[test]
fn empty_search_and_keyboard_navigation_never_invite_before_ok() {
    let (mut h, app) = Harness::open();
    assert!(
        h.frame(&app, vec![Event::Text("Testac".into())])
            .0
            .is_none()
    );
    h.locate(&app, "Группы не найдены");
    assert!(h.key(&app, Key::Backspace).is_none());
    assert!(h.key(&app, Key::ArrowDown).is_none());
    assert_eq!(h.state.invite.selected, Some(-1));
    assert!(h.key(&app, Key::Enter).is_none());
    assert!(h.state.invite.stage == Stage::Member);
    let ok = h.locate(&app, "ОК");
    assert!(h.click(&app, ok, Secondary).is_none());
    assert!(matches!(
        h.click(&app, ok, Primary),
        Some(Work::Invite {
            target_id: -1,
            change: None
        })
    ));
}

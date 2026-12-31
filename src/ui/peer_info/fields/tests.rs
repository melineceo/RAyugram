use super::*;
use egui::{
    Context, Event, OutputCommand, PointerButton,
    PointerButton::{Primary, Secondary},
};

const NUMBER: &str = "+7 000 123 4567";
const BIO: &str = "@sample_user текст";
const ID: &str = "456456456";
const ADDRESS: &str = "Office Center";
const PLAIN: &str = "Plain unlinked address";
const URL: &str = "https://maps.google.com/maps?q=1,2&ll=1,2&z=16";
#[derive(Default)]
struct Frame {
    labels: Vec<(String, Pos2)>,
    copies: Vec<String>,
    id: Option<String>,
    toggled: bool,
    open_map: bool,
    link: bool,
}
impl Frame {
    fn at(&self, label: &str) -> Pos2 {
        self.labels
            .iter()
            .find(|(s, _)| s == label)
            .unwrap_or_else(|| panic!("missing {label:?} in {:?}", self.labels))
            .1
    }
    fn has(&self, label: &str) -> bool {
        self.labels.iter().any(|(s, _)| s == label)
    }
}
struct Fixture {
    ctx: Context,
    app: RAyugramApp,
    chat: Chat,
}
impl Fixture {
    fn new(mine: bool) -> Self {
        let ctx = Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.account.id = 1;
        let mut chat = crate::app::test_dialog(if mine { 1 } else { 2 });
        chat.kind = ChatKind::Private;
        let mut f = Self { ctx, app, chat };
        f.redraw();
        f
    }
    fn frame(&mut self, events: Vec<Event>) -> Frame {
        let mut frame = Frame::default();
        let mut out = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(760., 740.))),
                events,
                ..Default::default()
            },
            |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.set_width(392.);
                let mut actions = Vec::new();
                frame.toggled = number(ui, &self.app, self.chat.id, NUMBER);
                about(
                    ui,
                    &self.chat,
                    &Info {
                        bio: BIO.to_owned(),
                        ..Default::default()
                    },
                    &mut actions,
                );
                identifier(
                    ui,
                    (self.app.auth_generation, self.chat.id),
                    ID,
                    "DC",
                    &mut actions,
                );
                frame.open_map = address(ui, ADDRESS, Some(URL)) | address(ui, PLAIN, None);
                for action in actions {
                    match action {
                        Action::CopyId(s) => frame.id = Some(s),
                        Action::Link(_) => frame.link = true,
                        _ => (),
                    }
                }
            },
        );
        out.textures_delta.clear();
        for s in out.shapes {
            if let egui::Shape::Text(t) = s.shape {
                frame
                    .labels
                    .push((t.galley.job.text.clone(), t.pos + vec2(4., 8.)));
            }
        }
        for command in out.platform_output.commands {
            if let OutputCommand::CopyText(t) = command {
                frame.copies.push(t)
            }
        }
        frame
    }
    fn redraw(&mut self) -> Frame {
        self.frame(vec![]);
        self.frame(vec![])
    }
    fn press(&mut self, pos: Pos2, button: PointerButton, pressed: bool) -> Frame {
        self.frame(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Default::default(),
            },
        ])
    }
    fn click(&mut self, pos: Pos2, button: PointerButton) -> Frame {
        self.press(pos, button, true);
        self.press(pos, button, false)
    }
    fn menu(&mut self, pos: Pos2) -> Frame {
        self.click(pos, Secondary);
        self.redraw()
    }
    fn drag(&mut self, a: Pos2, b: Pos2) {
        self.press(a, Primary, true);
        self.frame(vec![Event::PointerMoved(b)]);
        self.press(b, Primary, false);
    }
}

#[test]
fn only_the_value_has_a_phone_menu_and_selected_digits_survive_the_popup() {
    for mine in [false, true] {
        let mut f = Fixture::new(mine);
        let rows = f.redraw();
        let p = rows.at(NUMBER);
        assert_eq!(rows.at(BIO).y - p.y, 56.);
        assert_eq!(rows.at(ID).y - p.y, 112.);
        assert!(!f.menu(rows.at("Телефон")).has("Копировать телефон"));
        assert!(!f.menu(p + vec2(170., 0.)).has("Копировать телефон"));
        let from = p + vec2(8., 0.);
        let to = p + vec2(52., 0.);
        f.drag(from, to);
        let copy = f.frame(vec![Event::Copy]).copies;
        assert!(
            matches!(copy.as_slice(),[s] if !s.is_empty() && s!=NUMBER && NUMBER.contains(s)),
            "{copy:?}"
        );
        let rows = f.menu(p + vec2(26., 0.));
        let at = rows.at("Копировать выделенное");
        assert_eq!(rows.has("Скрыть под спойлер"), mine);
        assert!(!rows.has("Копировать телефон"));
        assert_eq!(f.click(at, Primary).copies, copy);
    }
}

#[test]
fn concealed_numbers_never_reuse_a_visible_selection() {
    let mut f = Fixture::new(true);
    let p = f.redraw().at(NUMBER);
    f.drag(p, p + vec2(74., 0.));
    f.app
        .settings
        .phone_spoiler_accounts
        .insert(f.app.account.id);
    let hidden = f.frame(vec![Event::Copy]);
    assert!(hidden.copies.is_empty() && !hidden.has(NUMBER));
    let menu = f.menu(p);
    assert!(!menu.has("Копировать выделенное") && !menu.has(NUMBER));
    assert!(f.click(menu.at("Скрыть под спойлер"), Primary).toggled);
}
#[test]
fn biography_freezes_the_hovered_mention_while_the_popup_is_open() {
    let mut f = Fixture::new(false);
    let p = f.redraw().at(BIO);
    let rows = f.menu(p + vec2(18., 0.));
    let copy = rows.at("Копировать текст");
    let link = rows.at("Копировать имя пользователя");
    assert_eq!(link.y - copy.y, 33.);
    f.frame(vec![Event::PointerMoved(link)]);
    assert_eq!(f.click(link, Primary).copies, ["@sample_user"]);
}

#[test]
fn identifier_has_separate_click_selection_and_registration_areas() {
    let mut f = Fixture::new(false);
    let p = f.redraw().at(ID);
    let blank = p + vec2(223., 0.);
    assert!(f.click(blank, Primary).id.is_none());
    let menu = f.menu(blank);
    assert_eq!(
        f.click(menu.at("Скопировать ID"), Primary).id.as_deref(),
        Some(ID)
    );
    let mut f = Fixture::new(false);
    let p = f.redraw().at(ID);
    f.drag(p, p + vec2(33., 0.));
    let output = f.frame(vec![Event::Copy]);
    assert!(matches!(output.copies.as_slice(),[part] if part.len()<ID.len() && ID.contains(part)));
    let mut f = Fixture::new(false);
    let p = f.redraw().at(ID);
    assert_eq!(f.click(p, Primary).id.as_deref(), Some(ID));
}
#[test]
fn birthday_only_highlights_the_matching_calendar_day() {
    let b = profile::UserBirthday {
        day: 29,
        month: 2,
        year: Some(2000),
    };
    let day = NaiveDate::from_ymd_opt(2024, 2, 29).unwrap();
    let (before, _, active) = birthday_text(&b, day.pred_opt().unwrap()).unwrap();
    assert!(!active && before.contains("23") && !before.contains('🎂'));
    let (today, _, active) = birthday_text(&b, day).unwrap();
    assert!(active && today.contains("24") && today.contains('🎂'));
    let unknown = profile::UserBirthday { year: None, ..b };
    let (short, _, active) = birthday_text(&unknown, day).unwrap();
    assert!(active && short.contains('🎂') && !short.contains('('));
}

#[test]
fn map_target_is_the_label_and_never_its_caption_or_a_plain_address() {
    let mut f = Fixture::new(false);
    let rows = f.redraw();
    let point = rows.at(ADDRESS);
    for p in [
        rows.at(PLAIN),
        rows.at("Геопозиция"),
        point + vec2(203., 0.),
    ] {
        assert!(!f.click(p, Primary).open_map);
        assert!(!f.menu(p).has("Копировать ссылку"));
    }
    assert!(f.click(point, Primary).open_map);
    let menu = f.menu(point);
    assert!(!menu.has("Копировать текст"));
    let chosen = f.click(menu.at("Копировать ссылку"), Primary);
    assert!(!chosen.open_map);
    assert_eq!(chosen.copies, [URL]);
    let p = rows.at(PLAIN);
    f.drag(p, p + vec2(36., 0.));
    let menu = f.menu(p + vec2(14., 0.));
    let copy = f.click(menu.at("Копировать выделенное"), Primary).copies;
    assert!(matches!(copy.as_slice(),[s] if !s.is_empty() && s!=PLAIN && PLAIN.contains(s)));
}

#[test]
fn full_selection_preserves_the_phone_label_and_esc_keeps_the_highlight() {
    for mine in [false, true] {
        let mut f = Fixture::new(mine);
        let start = f.redraw().at(NUMBER) - vec2(3.9, 0.);
        f.drag(start, start + vec2(152., 0.));
        let menu = f.menu(start + vec2(24., 0.));
        assert!(menu.has("Копировать телефон") && !menu.has("Копировать выделенное"));
        f.frame(vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }]);
        assert!(!f.redraw().has("Копировать телефон"));
        let menu = f.menu(start + vec2(24., 0.));
        assert_eq!(
            f.click(menu.at("Копировать телефон"), Primary).copies,
            [NUMBER]
        );
    }
}

#[test]
fn revealing_concealed_digits_starts_with_a_fresh_cursor_and_expires_on_hide() {
    let mut f = Fixture::new(true);
    let at = f.redraw().at(NUMBER);
    f.drag(at, at + vec2(31., 0.));
    assert!(f.frame(vec![Event::Copy]).copies.len() == 1);
    f.app.settings.phone_spoiler_accounts.insert(1);
    let concealed = f.redraw();
    assert!(!concealed.has(NUMBER));
    assert!(!f.menu(concealed.at("Телефон")).has("Копировать телефон"));
    f.click(at, Primary);
    let revealed = f.frame(vec![Event::Copy]);
    assert!(revealed.has(NUMBER) && revealed.copies.is_empty());
    f.chat.id = 2;
    f.redraw();
    f.chat.id = 1;
    assert!(!f.redraw().has(NUMBER));
}

#[test]
fn biography_link_drag_is_not_plain_text_selection_but_can_be_crossed() {
    let mut f = Fixture::new(false);
    let p = f.redraw().at(BIO);
    let link = p + vec2(15., 0.);
    let end = p + vec2(142., 0.);
    f.drag(link, end);
    assert!(f.frame(vec![Event::Copy]).copies.is_empty());
    assert!(f.click(link, Primary).link);
    f.drag(end - vec2(28., 0.), link);
    let part = f.frame(vec![Event::Copy]).copies;
    assert!(
        matches!(part.as_slice(),[s] if !s.is_empty() && s!=BIO && BIO.contains(s)),
        "{part:?}"
    );
    let menu = f.menu(link + vec2(6., 0.));
    assert!(menu.has("Копировать выделенное") && menu.has("Копировать имя пользователя"));
}

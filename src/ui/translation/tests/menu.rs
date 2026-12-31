use super::*;
use PointerButton::{Primary, Secondary};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2, vec2};

const CHAT: i64 = 313;
struct Scenario {
    ctx: egui::Context,
    app: RAyugramApp,
}
impl Scenario {
    fn new() -> Self {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.selected_chat = Some(CHAT);
        app.account.id = 37;
        set_chat(&mut app, CHAT);
        app.translation.hidden = Some(false);
        for id in 1..=10 {
            let mut m = text_message(id);
            m.outgoing = false;
            m.text = format!("Bonjour {id}");
            m.formatted = TextWithEntities::plain(&m.text);
            app.translation.tracker.recognized(CHAT, &m, "fr");
            let h = app.histories.entry(CHAT).or_default();
            h.ids.insert(id);
            h.messages.push_back(m);
        }
        let mut scenario = Self { ctx, app };
        scenario.rows();
        scenario
    }
    fn draw(&mut self, events: Vec<Event>) -> Vec<(String, Pos2)> {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.))),
            events,
            ..Default::default()
        };
        let mut out = self.ctx.run_ui(input, |root| {
            let mut content = root.new_child(
                egui::UiBuilder::new()
                    .max_rect(Rect::from_min_max(pos2(0., 24.), root.max_rect().max)),
            );
            let mut chat = content.new_child(
                egui::UiBuilder::new()
                    .max_rect(Rect::from_min_max(pos2(333., 79.), root.max_rect().max)),
            );
            bar(&mut chat, &mut self.app, CHAT, false);
            dialog(&mut content, &mut self.app);
        });
        out.textures_delta.clear();
        out.shapes
            .iter()
            .filter_map(|s| {
                if let egui::Shape::Text(t) = &s.shape {
                    let at = t.pos + t.galley.rect.center().to_vec2();
                    s.clip_rect
                        .contains(at)
                        .then(|| (t.galley.job.text.clone(), at))
                } else {
                    None
                }
            })
            .collect()
    }
    fn rows(&mut self) -> Vec<(String, Pos2)> {
        self.draw(vec![]);
        self.draw(vec![])
    }
    fn text(&mut self, label: &str) -> Pos2 {
        let rows = self.rows();
        rows.iter()
            .rev()
            .find(|(s, _)| s == label)
            .unwrap_or_else(|| panic!("Missing {label}: {rows:?}"))
            .1
    }
    fn click(&mut self, at: Pos2, button: PointerButton) {
        for pressed in [true, false] {
            self.draw(vec![
                Event::PointerMoved(at),
                Event::PointerButton {
                    pos: at,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
    }
    fn press(&mut self, label: &str) {
        let at = self.text(label);
        self.click(at, Primary);
    }
    fn escape(&mut self) {
        for pressed in [true, false] {
            self.draw(vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }
    }
    fn menu(&mut self) {
        self.rows();
        self.click(pos2(936., 97.), Primary);
        let point = self.text("Перевод:");
        assert!((point.y - 127.).abs() <= 3., "{point:?}");
        let point = self.text("Скрыть");
        assert!((point.y - 222.).abs() <= 3., "{point:?}");
    }
    fn reply(&mut self, result: Result<Value, String>) {
        let (token, writing) = self.app.translation.peer_request.unwrap();
        assert!(writing);
        receive(
            &mut self.app,
            Reply {
                account: 37,
                chat: CHAT,
                token,
                result,
            },
        );
    }
}

#[test]
fn menu_and_language_search_only_start_translation_on_explicit_click() {
    let mut s = Scenario::new();
    s.click(pos2(936., 97.), Secondary);
    assert!(s.rows().iter().all(|(name, _)| name != "Скрыть"));
    s.menu();
    let label = s.text("Перевод:");
    s.click(label, Secondary);
    assert!(s.app.translation.choosing.is_none());
    if !egui::Popup::is_any_open(&s.ctx) {
        s.menu();
    }
    s.press("Перевод:");
    let english = s.text("English");
    let r=s.ctx.memory(|m|m.area_rect(egui::Id::unique("translation-language"))).unwrap();
    assert_eq!(r.size(),vec2(320.,422.));
    assert!((english.y - 485.).abs() <= 3., "{english:?} {r:?} {:?}",s.rows());
    s.click(pos2(422.,394.),Secondary);
    s.text("Выбрать всё");
    s.escape();
    assert!(s.app.translation.choosing.is_some());
    s.click(pos2(422.,394.),Primary);
    s.draw(vec![Event::Text("англ".into())]);
    assert!((s.text("English").y - 433.).abs() <= 3.);
    s.escape();
    assert!(s.app.translation.choosing.is_none());
    assert_eq!(s.app.settings.translation.target, None);
    s.menu();
    s.press("Перевод:");
    s.press("English");
    assert_eq!(s.app.settings.translation.target.as_deref(), Some("en"));
    s.text("Перевод (английский)");
    assert!(!s.app.translation.active(CHAT));
    assert!(s.app.translation.pending.is_none());
    s.click(pos2(636., 97.), Secondary);
    assert!(!s.app.translation.active(CHAT));
    s.click(pos2(636., 97.), Primary);
    assert!(s.app.translation.active(CHAT));
    s.press("Показать оригинал");
    assert!(!s.app.translation.active(CHAT));
}

#[test]
fn suppression_commits_only_after_success_and_undo_is_bound_to_this_chat() {
    let mut s = Scenario::new();
    let ignore = "Не переводить: французский";
    s.menu();
    s.press(ignore);
    assert_eq!(s.app.settings.translation.skip, ["ru"]);
    s.reply(Err("offline".into()));
    assert!(s.app.translation.ignore.is_none());
    assert_eq!(s.app.settings.translation.skip, ["ru"]);
    s.menu();
    s.press("Скрыть");
    s.reply(Ok(Value::Hidden(true)));
    assert_eq!(s.app.settings.translation.skip, ["ru"]);
    s.press("Отменить");
    s.reply(Ok(Value::Hidden(false)));
    s.menu();
    s.press(ignore);
    s.reply(Ok(Value::Hidden(true)));
    assert_eq!(s.app.settings.translation.skip, ["ru", "fr"]);
    s.press("Настройки");
    s.press("Français");
    s.press("Сохранить");
    assert_eq!(s.app.settings.translation.skip, ["ru"]);
    s.reply(Ok(Value::Hidden(false)));
    s.text("Перевод (русский)");
}

#[test]
fn original_cocoon_art_links_and_popup_are_only_in_telegram_mode() {
    let mut s = Scenario::new();
    s.menu();
    s.press("Как это работает?");
    let title = s.text("Cocoon");
    assert!((title.y - 385.).abs() < 3., "{title:?}");
    let domain = s.text("cocoon.org");
    s.click(domain, Secondary);
    s.text("Копировать ссылку");
    s.escape();
    assert!(s.app.translation.about);
    s.press("ОК");
    assert!(!s.app.translation.about);
    s.app.ayu.translation_provider = TranslationProvider::Native;
    s.menu();
    assert!(s.rows().iter().all(|(s, _)| s != "Как это работает?"));
    s.escape();
    assert!(!s.app.translation.about);
}

//! Input against the real settings layer with a synthetic profile, no network or session.
use super::*;
use crate::{
    telegram::profile::Presence,
    ui::{SettingsPage, show_ayu_settings},
};
use egui::{Event, Key, Modifiers, PointerButton, pos2, vec2};

pub(in crate::ui) struct Scenario {
    pub ctx: egui::Context,
    pub app: RAyugramApp,
}

impl Scenario {
    pub fn new(page: SettingsPage) -> Self {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        assert!(app.worker.is_none());
        app.settings_page = page;
        app.account.id = 42;
        app.account.name = "Пример Тест".into();
        app.profile = Some(UserProfile {
            emoji_status: None,
            name: app.account.name.clone(),
            premium: false,
            verified: false,
            first_name: "Пример".into(),
            last_name: "Тест".into(),
            username: Some("example_user".into()),
            editable_username: Some("example_user".into()),
            phone: None,
            presence: Presence::Recently,
            has_photo: true,
            current_photo: None,
            bio: None,
            conference_limit: 0,
            contact_note_limit: 128,
            ton_explorer: None,
            bio_limit: 70,
            max_bio_length: 70,
            birthday: Some(UserBirthday {
                day: 23,
                month: 12,
                year: None,
            }),
            birthday_contacts_only: Some(true),
            personal_channel: None,
        });
        app.show_settings = true;
        app.settings_animation
            .set_visible(true, Instant::now() - Duration::from_secs(1));
        app.settings_animation.update(&ctx, Instant::now());
        let mut s = Self { ctx, app };
        s.rows();
        s
    }
    pub fn draw(&mut self, events: Vec<Event>) -> Vec<(String, Pos2)> {
        let mut output = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 24.), vec2(960., 1024.))),
                events,
                ..Default::default()
            },
            |root| show_ayu_settings(&mut self.app, root, 0.),
        );
        output.textures_delta.clear();
        output
            .shapes
            .into_iter()
            .filter_map(|s| {
                if let egui::Shape::Text(t) = s.shape {
                    let p = t.pos + t.galley.rect.center().to_vec2();
                    s.clip_rect
                        .contains(p)
                        .then(|| (t.galley.job.text.clone(), p))
                } else {
                    None
                }
            })
            .collect()
    }
    pub fn rows(&mut self) -> Vec<(String, Pos2)> {
        self.draw(vec![]);
        self.draw(vec![])
    }
    pub fn point(&mut self, name: &str) -> Pos2 {
        let rows = self.rows();
        rows.iter()
            .find(|(s, _)| s == name)
            .unwrap_or_else(|| panic!("{name} not found, got {rows:?}"))
            .1
    }
    pub fn click(&mut self, pos: Pos2, button: PointerButton) {
        for pressed in [true, false] {
            self.draw(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
    }
    pub fn key(&mut self, key: Key) {
        for pressed in [true, false] {
            self.draw(vec![Event::Key {
                key,
                pressed,
                repeat: false,
                physical_key: None,
                modifiers: Modifiers::NONE,
            }]);
        }
    }
}

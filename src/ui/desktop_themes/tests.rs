use super::*;
use crate::ui::{SettingsPage, settings_search, show_ayu_settings};
use egui::{Event, Pos2, RawInput, Rect, Vec2};

fn respond(app: &mut App, kind: Pending, result: Result<Update, String>) {
    let (&id, _) = app
        .themes
        .pending
        .iter()
        .find(|&(_, &p)| p == kind)
        .unwrap();
    receive(
        app,
        Response {
            id,
            account: app.account.id,
            generation: app.auth_generation,
            result,
        },
    );
}
#[test]
fn main_and_direct_chat_share_pending_requests_and_retry_only_failed_read() {
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    app.account.id = 42;
    app.ayu.streamer_mode = true;
    app.open_settings(SettingsPage::Main);
    assert!(app.themes.pending.is_empty());
    app.ayu.streamer_mode = false;
    app.open_settings(SettingsPage::Main);
    let before = app.themes.pending.clone();
    assert_eq!(before.len(), 2);
    prefetch(&mut app);
    assert!(app.themes.pending == before);
    respond(&mut app, Pending::Content, Err("offline".into()));
    respond(&mut app, Pending::List, Ok(Update::List(Vec::new())));
    prefetch_list(&mut app);
    assert!(app.themes.busy(Pending::Content) && !app.themes.busy(Pending::List));
    respond(&mut app, Pending::Content, Ok(Update::Content(Some(false))));
    prefetch_list(&mut app);
    assert!(app.themes.pending.is_empty());
    assert!(app.themes.content_visible(&app.ayu));
}

#[test]
fn late_themes_keep_search_centered_unless_the_user_took_over() {
    const LABEL: &str = "Автозамена эмодзи";
    for manual in [false, true] {
        let ctx = egui::Context::default();
        let mut app = App::isolated(&ctx);
        app.account.id = 42;
        app.open_settings(SettingsPage::Chat);
        app.settings_animation
            .set_visible(true, Instant::now() - Duration::from_secs(1));
        app.settings_animation.update(&ctx, Instant::now());
        let frame = |app: &mut App, events: Vec<Event>| {
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960., 1048.))),
                    events,
                    ..Default::default()
                },
                |root| show_ayu_settings(app, root, 0.),
            );
            out.textures_delta.clear();
            out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t)
                    if t.galley.job.text == LABEL && s.clip_rect.contains(t.pos) =>
                {
                    Some(t.pos.y + 8.)
                }
                _ => None,
            })
        };
        frame(&mut app, vec![]);
        settings_search::locate(&ctx, LABEL);
        frame(&mut app, vec![]);
        frame(&mut app, vec![]);
        let center = frame(&mut app, vec![]).unwrap();
        assert!((center - 572.).abs() < 2., "{center}");
        if manual {
            let pos = Pos2::new(641., 397.);
            frame(
                &mut app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        let theme = Theme {
            key: Key { id: 90, hash: 0 },
            title: "Длинное название темы".into(),
            slug: String::new(),
            owner: false,
            emoji: None,
            doc: None,
            settings: vec![],
        };
        respond(&mut app, Pending::List, Ok(Update::List(vec![theme])));
        frame(&mut app, vec![]);
        frame(&mut app, vec![]);
        let y = frame(&mut app, vec![]).unwrap();
        let expected = center + if manual { 214. } else { 0. };
        assert!(
            (y - expected).abs() < 1.,
            "manual={manual} y={y}, expected {expected}"
        );
    }
}

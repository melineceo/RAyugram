use super::*;
use crate::app::{RAyugramApp, history_test_message};
use crate::text::{entities::Entity, offsets::Utf16Range};
use crate::ui::{power, rich_text, theme};
use egui::{Event, PointerButton, pos2};

fn hidden(text: &str, offset: usize, length: usize) -> TextWithEntities {
    TextWithEntities {
        text: text.into(),
        entities: vec![Entity::new(
            EntityKind::Spoiler,
            Utf16Range::new(offset, length),
        )],
    }
}

#[test]
fn spoiler_runs_follow_utf16_across_newlines_wrapping_and_visible_edges() {
    let ctx = Context::default();
    theme::install_theme(&ctx);
    let text = hidden("🔥 a😀\nвг!", 3, 6);
    ctx.run_ui(Default::default(), |ui| {
        let colors = rich_text::TextColors::outgoing();
        let galley = rich_text::galley_with_colors(ui, &text, &colors, 180., false, 13.);
        let mut areas = Vec::new();
        runs(&galley, &text, |r| areas.push(r));
        assert_eq!(areas.len(), 2);
        assert_eq!(
            areas[0].left(),
            galley.rows[0].pos.x + galley.rows[0].glyphs[2].pos.x
        );
        assert_eq!(
            areas[1].right(),
            galley.rows[1].pos.x
                + galley.rows[1].glyphs[1].pos.x
                + galley.rows[1].glyphs[1].advance_width
        );
        let wrapped = hidden("secret text that wraps on a tiny screen", 0, 38);
        let galley = rich_text::galley_with_colors(ui, &wrapped, &colors, 52., false, 13.);
        assert!(galley.rows.len() > 2);
        areas.clear();
        runs(&galley, &wrapped, |r| areas.push(r));
        assert_eq!(areas.len(), galley.rows.len());
        assert!(areas.iter().all(|r| r.is_positive()));
    })
    .textures_delta
    .clear();
}

#[test]
fn spoiler_only_first_left_click_reveals_a_hidden_url_other_buttons_do_nothing() {
    let ctx = Context::default();
    theme::install_theme(&ctx);
    let mut power = power::State::default();
    power.sync(&ctx,power::Preferences {automatic:false,chat_spoiler:false,..Default::default()});
    let url = "https://example.org";
    let mut text = hidden(url, 0, url.len());
    text.entities
        .push(Entity::new(EntityKind::Url, Utf16Range::new(0, url.len())));
    let id = Id::unique("hidden user link");
    let mut visible = false;
    let mut links = 0;
    let mut pos = pos2(0., 0.);
    for button in [
        None,
        Some(PointerButton::Secondary),
        Some(PointerButton::Middle),
        Some(PointerButton::Primary),
        Some(PointerButton::Primary),
    ] {
        let was_visible = visible;
        for pressed in [true, false] {
            let events = button
                .map(|button| {
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ]
                })
                .unwrap_or_default();
            ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    let galley = rich_text::galley_with_colors(
                        ui,
                        &text,
                        &rich_text::TextColors::incoming(),
                        320.,
                        visible,
                        13.,
                    );
                    let (response, link) =
                        rich_text::show_label(ui, id, &text, galley, &mut visible, false);
                    pos = response.rect.center();
                    links += usize::from(link.is_some());
                },
            )
            .textures_delta
            .clear();
        }
        assert_eq!(visible, button == Some(PointerButton::Primary));
        assert_eq!(links, usize::from(was_visible));
    }
}

#[test]
fn spoiler_tiles_are_shared_looped_and_static_when_animation_is_off() {
    let still = mask(Kind::Text, 0, 1);
    assert_eq!(still, mask(Kind::Text, FRAMES, 1));
    assert_ne!(still, mask(Kind::Text, 1, 1));
    assert!(still.pixels.iter().any(|p| p.a() == 0));
    assert!(still.pixels.iter().any(|p| p.a() > 140));
    assert!(
        mask(Kind::Image, 0, 1)
            .pixels
            .iter()
            .filter(|p| p.a() > 0)
            .count()
            < still.pixels.iter().filter(|p| p.a() > 0).count()
    );
    let ctx = Context::default();
    let mut power = power::State::default();
    power.sync(
        &ctx,
        power::Preferences {
            automatic: false,
            interface: true,
            chat_spoiler: false,
            ..Default::default()
        },
    );
    let mut tile = None;
    for time in [0., 1.] {
        let mut frame = ctx.run_ui(
            egui::RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ui| {
                let a = texture(ui.ctx(), Kind::Text);
                let b = texture(ui.ctx(), Kind::Text);
                assert_eq!(a.id(), b.id());
                if let Some(id) = tile {
                    assert_eq!(a.id(), id);
                }
                tile = Some(a.id());
            },
        );
        if time > 0. {
            assert!(
                !frame
                    .textures_delta
                    .set
                    .iter()
                    .any(|(id, _)| Some(*id) == tile)
            );
        }
        frame.textures_delta.clear();
    }
}

#[test]
fn spoiler_reveal_is_scoped_to_view_message_account_and_history_visit() {
    let ctx = Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let message = history_test_message(2);
    app.selected_chat = Some(13);
    app.account.id = 4;
    sync(&ctx, &app);
    let key = message_id(&ctx, 4, 13, &message, Kind::Text);
    reveal(&ctx, key);
    assert_eq!(opacity(&ctx, key, true), 1.);
    ctx.run_ui(
        egui::RawInput {
            time: Some(0.1),
            ..Default::default()
        },
        |_| {},
    )
    .textures_delta
    .clear();
    assert!((opacity(&ctx, key, true) - 0.5).abs() < 0.02);
    ctx.run_ui(
        egui::RawInput {
            time: Some(0.25),
            ..Default::default()
        },
        |_| {},
    )
    .textures_delta
    .clear();
    assert_eq!(opacity(&ctx, key, true), 0.);
    assert_ne!(key, message_id(&ctx, 4, 13, &message, Kind::Image));
    assert_ne!(key, message_id(&ctx, 5, 13, &message, Kind::Text));
    sync(&ctx, &app);
    assert_eq!(key, message_id(&ctx, 4, 13, &message, Kind::Text));
    app.selected_chat = Some(14);
    sync(&ctx, &app);
    app.selected_chat = Some(13);
    sync(&ctx, &app);
    let next = message_id(&ctx, 4, 13, &message, Kind::Text);
    assert_ne!(key, next);
    assert!(!ctx.data(|d| d.get_temp::<bool>(next).unwrap_or(false)));
}

use super::*;
use egui::{Event, PointerButton};

#[test]
fn spoiler_photo_in_album_needs_left_click_before_download_and_gets_covered_on_return() {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let chat = private_chat(42);
    app.selected_chat = Some(chat.id);
    let mut message = text_message(1);
    message.media = Some(
        serde_json::from_value(serde_json::json!({
            "id": 9,"kind":"Photo","width":320,"height":240,"round":false,
            "thumbnail_only":true,"spoiler":true
        }))
        .unwrap(),
    );
    message.media.as_mut().unwrap().blurred_thumbnail =
        Some(std::sync::Arc::new(image::RgbaImage::new(40, 30)));
    let key = || {
        crate::ui::spoiler::message_id(
            &ctx,
            app.account.id,
            chat.id,
            &message,
            crate::ui::spoiler::Kind::Image,
        )
        .with(9i64)
    };
    let mut rect = Rect::NOTHING;
    let mut paint = |app: &RAyugramApp, button: Option<(PointerButton, bool)>| {
        let pos = rect.center();
        let events = button
            .map(|(button, pressed)| {
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        button,
                        pressed,
                        pos,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]
            })
            .unwrap_or_default();
        let mut actions = Vec::new();
        let mut out = ctx.run_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                crate::ui::spoiler::sync(&ctx, app);
                rect = show_media(
                    ui,
                    app,
                    &chat,
                    &message,
                    false,
                    false,
                    false,
                    AyuBubbleSettings::new(16, 1., false),
                    Some(MediaPlacement::new(
                        Vec2::new(188., 129.),
                        egui::CornerRadius::same(11),
                    )),
                    0.,
                    &mut actions,
                )
                .unwrap();
            },
        );
        let textured = out
            .shapes
            .iter()
            .filter(|s| matches!(&s.shape,egui::Shape::Rect(r) if r.brush.is_some()))
            .count();
        out.textures_delta.clear();
        assert_eq!(rect.size(), Vec2::new(188., 129.));
        (actions, textured)
    };
    assert!(paint(&app, None).1 >= 2);
    for button in [
        PointerButton::Middle,
        PointerButton::Secondary,
        PointerButton::Primary,
    ] {
        assert!(paint(&app, Some((button, true))).0.is_empty());
        let (actions, _) = paint(&app, Some((button, false)));
        if button == PointerButton::Primary {
            assert!(matches!(
                actions.as_slice(),
                [MainAction::LoadMedia(42, 1, 9)]
            ));
        } else {
            assert!(actions.is_empty());
        }
        let id = key();
        assert_eq!(
            ctx.data(|d| d.get_temp::<bool>(id).unwrap_or(false)),
            button == PointerButton::Primary
        );
    }
    app.selected_chat = Some(80);
    crate::ui::spoiler::sync(&ctx, &app);
    app.selected_chat = Some(42);
    let (actions, layers) = paint(&app, None);
    assert!(actions.is_empty() && layers >= 2);
    let id = key();
    assert!(!ctx.data(|d| d.get_temp::<bool>(id).unwrap_or(false)));
}

use super::super::tests::{private_chat, text_message};
use super::*;
use crate::{
    model::ChatKind,
    text::{
        entities::{Entity, TextWithEntities},
        offsets::Utf16Range,
    },
};
use egui::{Event, PointerButton, Pos2, Shape};

const URL: &str = "https://example.org/preview";

#[test]
fn link_description_preserves_windows_box_drawing_and_text() {
    let ctx = egui::Context::default();
    let _app = RAyugramApp::isolated(&ctx);
    let mut output = ctx.run_ui(Default::default(), |ui| {
        let input = format!("{}\nпример", "━".repeat(22));
        let galley = paragraph(ui, &input, 391., 3, FontId::proportional(13.), Color32::WHITE, 18.);
        assert_eq!(galley.text(), input);
        assert_eq!(galley.rows.len(), 2);
        if ui.fonts(|f| f.definitions().font_data.contains_key(crate::ui::font_picker::BOX_DRAWING)) {
            let w = galley.rows[0].size.x;
            assert!((w - 286.).abs() < 1., "{w}");
        }
        assert_eq!(galley.rows[1].text(), "пример");
        assert_eq!(galley.rows[1].size.y, 18.);
    });
    output.textures_delta.clear();
}

fn fixture(compact: bool) -> Message {
    let mut message = text_message(9);
    message.text = URL.into();
    message.formatted = TextWithEntities::plain(URL);
    message
        .formatted
        .entities
        .push(Entity::new(EntityKind::Url, Utf16Range::new(0, URL.len())));
    let image = serde_json::from_value(serde_json::json!({
        "id": 90, "kind": "Photo", "round": false, "width": 1200, "height": 600,
        "thumbnail_only": false, "spoiler": false
    }))
    .unwrap();
    message.web_page = Some(Box::new(WebPagePreview {
        id: 8,
        above: false,
        safe: false,
        pending_until: None,
        force_small: Some(compact),
        data: Some(WebPageContent {
            video_poster: false,
            site: "Example".into(),
            title: "Title".into(),
            url: URL.into(),
            description: "A multiline description that should use exactly the available space. "
                .repeat(9),
            image: Some(image),
            default_small: true,
            has_large_media: true,
        }),
    }));
    message
}

fn frame(
    ctx: &egui::Context,
    app: &RAyugramApp,
    message: &Message,
    events: Vec<Event>,
) -> (Vec<MainAction>, egui::FullOutput) {
    let mut chat = private_chat(7);
    chat.kind = ChatKind::Saved;
    let mut actions = Vec::new();
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(627., 740.))),
            events,
            ..Default::default()
        },
        |ui| {
            super::super::message_bubble(
                ui,
                app,
                &chat,
                message,
                false,
                false,
                None,
                false,
                &mut actions,
            );
        },
    );
    output.textures_delta.clear();
    (actions, output)
}

fn click(
    ctx: &egui::Context,
    app: &RAyugramApp,
    msg: &Message,
    pos: Pos2,
    button: PointerButton,
) -> Vec<MainAction> {
    let mut actions = Vec::new();
    for pressed in [true, false] {
        actions.extend(
            frame(
                ctx,
                app,
                msg,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            )
            .0,
        );
    }
    actions
}

#[test]
fn cold_web_page_draws_the_embedded_thumbnail_while_fetching_the_cached_photo() {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let mut msg = fixture(false);
    msg.web_page
        .as_mut()
        .unwrap()
        .data
        .as_mut()
        .unwrap()
        .image
        .as_mut()
        .unwrap()
        .blurred_thumbnail = Some(Arc::new(image::RgbaImage::new(40, 20)));
    let texture = crate::ui::spoiler::inline_texture(
        &ctx,
        Id::unique(("web-page-thumb", app.account.id, 7_i64, msg.id, 90_i64)),
        &image::RgbaImage::new(40, 20),
    );
    for pending in [false, true] {
        if pending {
            app.loading_media.insert((7, msg.id));
        }
        let (actions, output) = frame(&ctx, &app, &msg, vec![]);
        assert_eq!(
            actions
                .iter()
                .any(|a| matches!(a, MainAction::LoadMedia(7, 9, 90))),
            !pending
        );
        assert!(
            output
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, Shape::Mesh(m) if m.texture_id == texture.id()))
        );
    }
}

#[test]
fn web_page_sizes_respect_five_lines_narrow_columns_and_media_position() {
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(Default::default(), |ui| {
        let colors = TextColors::outgoing();
        for compact in [true, false] {
            let message = fixture(compact);
            let page = message.web_page.as_deref().unwrap();
            let card = Card::layout(ui, page, &colors, 13., 408., 120.).unwrap();
            assert_eq!(card.width, 408.);
            assert_eq!(card.text.iter().map(|g| g.rows.len()).sum::<usize>(), 5);
            assert!(card.text.last().unwrap().elided);
            let photo = card.image.unwrap();
            if compact {
                assert_eq!(card.height, 102.);
                assert_eq!(photo, Rect::from_min_size(pos2(311., 5.), Vec2::splat(90.)));
                assert!(card.enlarge(photo).is_none());
            } else {
                assert_eq!(card.height, 302.);
                assert_eq!(
                    photo,
                    Rect::from_min_size(pos2(10., 100.), vec2(391., 195.))
                );
                assert_eq!(card.enlarge(photo).unwrap().size(), Vec2::splat(36.));
            }
            for width in [138., 201., 320.] {
                let card = Card::layout(ui, page, &colors, 13., width, 120.).unwrap();
                let photo = card.image.unwrap();
                assert!(photo.right() <= width && photo.bottom() <= card.height);
                for g in &card.text {
                    let limit = if compact {
                        photo.left() - PHOTO_DELTA
                    } else {
                        width - RIGHT
                    };
                    assert!(LEFT + g.size().x <= limit + 1.);
                }
            }
        }
    });
    out.textures_delta.clear();
}

#[test]
fn web_page_bubble_includes_card_and_separate_date_and_respects_invert_media() {
    for above in [false, true] {
        let ctx = egui::Context::default();
        let app = RAyugramApp::isolated(&ctx);
        let mut msg = fixture(false);
        msg.web_page.as_mut().unwrap().above = above;
        let (actions, output) = frame(&ctx, &app, &msg, vec![]);
        let rect = ctx.read_response(id(7, msg.id)).unwrap().rect;
        let bubble = ctx
            .read_response(Id::unique(("message-menu", 7_i64, msg.id)))
            .unwrap()
            .rect;
        let link = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(text) if text.galley.text() == URL => Some(text.pos),
                _ => None,
            })
            .unwrap();
        assert_eq!(bubble.width(), 430.);
        assert_eq!(rect.width(), 408.);
        assert_eq!(rect.left(), bubble.left() + 11.);
        assert_eq!(rect.height(), 302.);
        if above {
            assert!(rect.bottom() < link.y);
        } else {
            assert!(rect.top() > link.y);
            assert!((bubble.bottom() - rect.bottom() - 26.).abs() <= 1.);
        }
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, MainAction::LoadMedia(7, 9, 90)))
        );
        assert!(bubble.contains_rect(rect));
    }
}

#[test]
fn web_page_movie_has_native_player_menu_and_respects_autoplay() {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    app.account.id = 7;
    let mut msg = fixture(false);
    let data = msg.web_page.as_mut().unwrap().data.as_mut().unwrap();
    let video = data.image.as_mut().unwrap();
    video.kind = MediaKind::Video;
    video.mime_type = Some("video/mp4".into());
    video.width = 720;
    video.height = 1280;
    video.duration = Some(10.9);
    video.file_size = Some(72000);
    video.thumbnail_only = true;
    assert_eq!(video::size(video, 391., 241.), vec2(263., 469.));
    assert_eq!(video::size(video, 391., 241.6), vec2(263., 469.));
    assert!(video::size(video, 130., 339.).x <= 130.);
    let mut chat = private_chat(7);
    chat.kind = ChatKind::Saved;
    app.chats.push(chat);
    app.selected_chat = Some(7);
    app.histories.entry(7).or_default().messages.push_back(msg.clone());
    let (a, _) = frame(&ctx, &app, &msg, vec![]);
    #[cfg(windows)]
    assert!(a.iter().any(|a| matches!(a, MainAction::InlineVideo(_))));
    let rect = ctx.read_response(id(7, msg.id)).unwrap().rect;
    let thumb = rect.left_top() + vec2(90., 205.);
    let title = rect.left_top() + vec2(30., 12.);
    assert_eq!(url_at(&ctx, 7, &msg, thumb), None);
    assert_eq!(url_at(&ctx, 7, &msg, title).as_deref(), Some(URL));
    let actions = click(&ctx, &app, &msg, thumb, PointerButton::Primary);
    assert!(actions.iter().any(|a| matches!(a, MainAction::OpenMedia(7,9))));
    assert!(!actions.iter().any(|a| matches!(a, MainAction::OpenTextLink(_))));
    let actions = click(&ctx, &app, &msg, thumb, PointerButton::Secondary);
    assert!(!actions.iter().any(|a| matches!(a, MainAction::OpenMedia(..) | MainAction::OpenTextLink(_))));
    let _ = frame(&ctx, &app, &msg, vec![]);
    let (_, out) = frame(&ctx, &app, &msg, vec![]);
    let labels = out.shapes.iter().filter_map(|s| match &s.shape {
        Shape::Text(t) => Some(t.galley.text()), _ => None,
    }).collect::<Vec<_>>();
    assert!(labels.contains(&"Сохранить как…"), "{labels:?}");
    assert!(!labels.contains(&"Копировать ссылку") && !labels.contains(&"Копировать текст"));
    app.ayu.streamer_mode = true;
    let (_actions, _) = frame(&ctx, &app, &msg, vec![]);
    #[cfg(windows)]
    assert!(!_actions.iter().any(|a| matches!(a, MainAction::InlineVideo(_))));
}

#[test]
fn web_page_left_right_zoom_and_short_thumbnail_dispatch_distinct_actions() {
    for compact in [false, true] {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.account.id = 7;
        let msg = fixture(compact);
        let mut chat = private_chat(7);
        chat.kind = ChatKind::Saved;
        app.chats.push(chat);
        app.selected_chat = Some(7);
        app.histories
            .entry(7)
            .or_default()
            .messages
            .push_back(msg.clone());
        frame(&ctx, &app, &msg, vec![]);
        let rect = ctx.read_response(id(7, msg.id)).unwrap().rect;
        let thumb = rect.right_top() + vec2(-28., if compact { 24. } else { 122. });
        let actions = click(&ctx, &app, &msg, thumb, PointerButton::Primary);
        assert_eq!(
            actions
                .iter()
                .any(|a| matches!(a, MainAction::OpenMedia(7, 9))),
            !compact
        );
        assert_eq!(
            actions
                .iter()
                .any(|a| matches!(a,MainAction::OpenTextLink(TextLink::External(url)) if url==URL)),
            compact
        );
        let body = rect.center();
        let actions = click(&ctx, &app, &msg, body, PointerButton::Primary);
        assert!(
            actions
                .iter()
                .any(|a| matches!(a,MainAction::OpenTextLink(TextLink::External(url)) if url==URL))
        );
        let actions = click(&ctx, &app, &msg, body, PointerButton::Secondary);
        assert!(
            !actions
                .iter()
                .any(|a| matches!(a, MainAction::OpenTextLink(_) | MainAction::OpenMedia(..)))
        );
        assert_eq!(url_at(&ctx, 7, &msg, body).as_deref(), Some(URL));
        let _ = frame(&ctx, &app, &msg, vec![]);
        let (_, output) = frame(&ctx, &app, &msg, vec![]);
        let labels = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Text(text) => Some(text.galley.text()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(labels.contains(&"Копировать ссылку"), "{labels:?}");
        assert!(!labels.contains(&"Копировать текст"));
    }
}

#[test]
fn web_page_no_preview_in_streamer_mode_or_pending_no_unconfirmed_hidden_link() {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let mut msg = fixture(false);
    assert!(matches!(
        destination(&msg, "https://EXAMPLE.org/preview/"),
        Some(TextLink::External(_))
    ));
    assert!(matches!(
        destination(&msg, "https://other.example.org/"),
        Some(TextLink::HiddenUrl(_))
    ));
    assert!(destination(&msg, "file:///C:/example").is_none());
    assert!(destination(&msg, "javascript:void(0)").is_none());
    app.ayu.streamer_mode = true;
    let (actions, output) = frame(&ctx, &app, &msg, vec![]);
    assert!(
        !actions
            .iter()
            .any(|a| matches!(a, MainAction::LoadMedia(..)))
    );
    assert!(
        !output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape,Shape::Text(t) if t.galley.text().contains("Example")))
    );
    assert!(ctx.read_response(id(7, msg.id)).is_none());
    app.ayu.streamer_mode = false;
    msg.web_page.as_mut().unwrap().data = None;
    frame(&ctx, &app, &msg, vec![]);
    assert!(ctx.read_response(id(7, msg.id)).is_none());
}

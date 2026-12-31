use super::*;
use crate::text::{
    entities::{Entity, EntityKind, TextWithEntities},
    offsets::{Utf16Range, utf16_len},
};
use egui::{Event, FullOutput, Modifiers, OutputCommand, PointerButton as Button};

fn find(out: &FullOutput, label: &str) -> Option<Pos2> {
    out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == label => {
            Some(t.pos + t.galley.rect.center().to_vec2())
        }
        _ => None,
    })
}

#[test]
fn message_link_menu_copies_the_target_only_and_never_opens_it() {
    const CAPTION: &str = "Страница";
    const URL: &str = "https://example.org/test";
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let mut chat = private_chat(-1_000_000_000_128);
    chat.kind = ChatKind::Channel;
    chat.broadcast = true;
    app.selected_chat = Some(chat.id);
    app.chats.push(chat.clone());
    for (button, spoiler) in [
        (Button::Primary, false),
        (Button::Secondary, false),
        (Button::Secondary, true),
    ] {
        let mut post = text_message(if spoiler { 25 } else { 26 });
        post.outgoing = false;
        post.text = CAPTION.into();
        post.formatted = TextWithEntities::plain(CAPTION);
        let range = Utf16Range::new(0, utf16_len(CAPTION));
        post.formatted.entities.push(Entity::new(
            EntityKind::TextUrl {
                url: URL.to_owned(),
            },
            range,
        ));
        if spoiler {
            post.formatted
                .entities
                .push(Entity::new(EntityKind::Spoiler, range));
        }
        let mut actions = vec![];
        let mut render = |events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960., 1048.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.add_space(220.);
                    message_bubble(
                        ui,
                        &app,
                        &chat,
                        &post,
                        false,
                        false,
                        None,
                        false,
                        &mut actions,
                    );
                },
            );
            out.textures_delta.clear();
            out
        };
        render(vec![]);
        let pos = find(&render(vec![]), CAPTION).unwrap();
        let events = |pos, button, pressed| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        for pressed in [true, false] {
            render(events(pos, Button::Secondary, pressed));
        }
        let out = render(vec![]);
        let item = find(&out, "Копировать ссылку");
        if spoiler {
            assert!(item.is_none());
            assert!(find(&out, "Копировать ссылку на сообщение").is_some());
            continue;
        }
        let item = item.expect("inline link action");
        assert!(find(&out, "Копировать текст").is_none());
        assert!(find(&out, "Копировать ссылку на сообщение").is_none());
        render(vec![Event::PointerMoved(item)]);
        render(events(item, button, true));
        let out = render(events(item, button, false));
        let copied: Vec<_> = out
            .platform_output
            .commands
            .iter()
            .filter_map(|cmd| match cmd {
                OutputCommand::CopyText(t) => Some(t.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(copied, [URL]);
        assert!(!actions.iter().any(|a| matches!(
            a,
            MainAction::OpenTextLink(_) | MainAction::CopyMessageLink(..)
        )));
    }
}

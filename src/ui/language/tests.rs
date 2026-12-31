use super::*;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, vec2};

fn setup(signed_in: bool) -> (egui::Context, App) {
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    app.screen = if signed_in {
        Screen::Main
    } else {
        Screen::Login
    };
    app.language.list = [
        ("ru", "Русский", "Russian"),
        ("en", "English", "English"),
        ("af", "Afrikaans", "Afrikaans"),
    ]
    .into_iter()
    .map(|(code, name, english)| Language {
        choice: Choice {
            code: code.into(),
            name: name.into(),
        },
        english: english.into(),
        base: None,
    })
    .collect();
    open(&mut app);
    (ctx, app)
}
fn frame(ctx: &egui::Context, app: &mut App, events: Vec<Event>) -> Vec<(String, Pos2)> {
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::pos2(0., 24.), vec2(960., 1024.))),
            events,
            ..Default::default()
        },
        |root| show(root, app),
    );
    output.textures_delta.clear();
    output
        .shapes
        .into_iter()
        .filter_map(|s| {
            if let egui::Shape::Text(t) = s.shape {
                Some((
                    t.galley.job.text.clone(),
                    t.pos + t.galley.rect.center().to_vec2(),
                ))
            } else {
                None
            }
        })
        .collect()
}
fn get(ctx: &egui::Context, app: &mut App, name: &str) -> Pos2 {
    frame(ctx, app, vec![]);
    let labels = frame(ctx, app, vec![]);
    labels
        .iter()
        .find(|(s, _)| s == name)
        .unwrap_or_else(|| panic!("{name} not in {labels:?}"))
        .1
}
fn click(ctx: &egui::Context, app: &mut App, pos: Pos2, button: PointerButton) {
    for pressed in [true, false] {
        frame(
            ctx,
            app,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
}
fn escape(ctx: &egui::Context, app: &mut App) {
    for pressed in [true, false] {
        frame(
            ctx,
            app,
            vec![Event::Key {
                key: Key::Escape,
                pressed,
                repeat: false,
                physical_key: None,
                modifiers: Modifiers::NONE,
            }],
        );
    }
}

#[test]
fn signed_out_list_has_search_but_no_chat_settings() {
    let (ctx, mut app) = setup(false);
    get(&ctx, &mut app, "Русский");
    let output = frame(&ctx, &mut app, vec![Event::Text("eng".into())]);
    assert!(output.iter().any(|(n, _)| n == "English"), "{output:?}");
    assert!(
        !output
            .iter()
            .any(|(n, _)| n == "Не переводить" || n == "Русский")
    );
    escape(&ctx, &mut app);
    assert!(app.language.visible() && app.language.filter.query.is_empty());
    escape(&ctx, &mut app);
    assert!(!app.language.visible());
}

#[test]
fn disabled_translation_hides_skip_and_draft_commits_only_on_save() {
    use PointerButton::*;
    let (ctx, mut app) = setup(true);
    let p = get(&ctx, &mut app, "Переводить чаты целиком");
    assert!((p.y - 343.).abs() <= 4., "{p:?}");
    click(&ctx, &mut app, p, Secondary);
    assert!(app.settings.translation.chats);
    click(&ctx, &mut app, p, Primary);
    assert!(!app.settings.translation.chats);
    assert!(
        !frame(&ctx, &mut app, vec![])
            .iter()
            .any(|(name, _)| name == "Не переводить")
    );
    let p = get(&ctx, &mut app, "Показать кнопку «Перевести»");
    click(&ctx, &mut app, p, Primary);
    for save in [false, true] {
        let p = get(&ctx, &mut app, "Не переводить");
        click(&ctx, &mut app, p, Secondary);
        assert!(app.language.skip.is_none());
        click(&ctx, &mut app, p, Primary);
        let p = get(&ctx, &mut app, "English");
        click(&ctx, &mut app, p, Primary);
        assert_eq!(app.language.skip.as_ref().unwrap().chosen, ["ru", "en"]);
        assert_eq!(app.settings.translation.skip, ["ru"]);
        if save {
            let p = get(&ctx, &mut app, "Сохранить");
            click(&ctx, &mut app, p, Primary);
        } else {
            escape(&ctx, &mut app);
        }
        assert!(app.language.visible() && app.language.skip.is_none());
    }
    assert_eq!(app.settings.translation.skip, ["ru", "en"]);
}

#[test]
fn closed_or_failed_request_cannot_change_interface_language() {
    let (ctx, mut app) = setup(true);
    let req = Request::Load(app.language.list[1].clone());
    let (tx, rx) = oneshot::channel();
    app.language.pending = Some((req.clone(), rx));
    app.language.close();
    assert!(tx.is_closed());
    let (tx, rx) = oneshot::channel();
    app.language.pending = Some((req.clone(), rx));
    drop(tx);
    poll(&mut app, &ctx);
    assert!(matches!(app.language.error, Some((_, Request::Load(_)))));
    assert_eq!(app.settings.language.code(), "ru");
    let mut pack = Pack::russian();
    pack.choice = app.language.list[1].choice.clone();
    pack.strings
        .insert("lng_menu_settings".into(), "Settings".into());
    let (tx, rx) = oneshot::channel();
    app.language.pending = Some((req, rx));
    assert!(tx.send(Ok(Data::Loaded(pack))).is_ok());
    poll(&mut app, &ctx);
    assert_eq!(app.settings.language.code(), "ru");
    assert!(app.language.confirmation.is_some());
    apply(&mut app, &ctx, Pack::russian(), false);
    assert_eq!(text("Настройки"), "Настройки");
}

//! Local input only, no network worker, credentials or native login calls.
use super::*;
use egui::{Event, Key, Modifiers, PointerButton, pos2, vec2};

fn setup() -> (egui::Context, RAyugramApp) {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    assert!(app.worker.is_none());
    app.screen = crate::app::Screen::Login;
    app.login.step = LoginStep::Qr;
    app.login.passkeys_enabled = true;
    app.store_settings.window = Some(1);
    app.login.qr_payload = Some("tg://login?token=synthetic-layout-test-not-an-account".into());
    #[cfg(windows)]
    {
        app.shell_links.checked = true;
    }
    (ctx, app)
}
fn frame(ctx: &egui::Context, app: &mut RAyugramApp, events: Vec<Event>) -> Vec<(String, Pos2)> {
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 24.), vec2(960., 1024.))),
            events,
            ..Default::default()
        },
        |root| {
            show_login(app, root);
            if app.language.visible() {
                crate::ui::language::show(root, app);
            }
            if app.connection_ui.is_some() {
                crate::ui::settings_connection::overlay(root, app);
            }
        },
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
fn point(ctx: &egui::Context, app: &mut RAyugramApp, name: &str) -> Pos2 {
    frame(ctx, app, vec![]);
    let rows = frame(ctx, app, vec![]);
    rows.iter()
        .find(|(s, _)| s == name)
        .unwrap_or_else(|| panic!("{name:?} not found in {rows:?}"))
        .1
}
fn click(ctx: &egui::Context, app: &mut RAyugramApp, pos: Pos2, button: PointerButton) {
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
fn escape(ctx: &egui::Context, app: &mut RAyugramApp) {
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
fn qr_labels_follow_desktop_geometry_and_gate_passkeys_on_both_capabilities() {
    let (ctx, mut app) = setup();
    for (label, x, y) in [
        ("НАСТРОЙКИ", 890., 52.),
        ("Сканируйте с телефона", 480., 542.),
        ("Вход по номеру телефона", 480., 702.),
        ("Вход с ключом доступа", 480., 729.),
    ] {
        let p = point(&ctx, &mut app, label);
        assert!(
            (p.x - x).abs() <= 5. && (p.y - y).abs() <= 3.,
            "{label} at {p:?}"
        );
    }
    assert!(app.login.qr_texture.is_some());
    for (enabled, hwnd) in [(false, Some(1)), (true, None), (true, Some(0))] {
        app.login.passkeys_enabled = enabled;
        app.store_settings.window = hwnd;
        assert!(
            !frame(&ctx, &mut app, vec![])
                .iter()
                .any(|(s, _)| s == "Вход с ключом доступа")
        );
    }
}

#[test]
fn passkey_link_routes_one_primary_click_to_the_current_window() {
    use crate::telegram::{Command, TelegramHandle};
    let (ctx, mut app) = setup();
    let (capture, mut commands) = TelegramHandle::capture();
    app.worker = Some(capture);
    app.connecting = false;
    app.connection_failed = false;
    let generation = app.auth_generation;
    let key = point(&ctx, &mut app, "Вход с ключом доступа");
    click(&ctx, &mut app, key, PointerButton::Secondary);
    assert!(commands.try_recv().is_err());
    click(&ctx, &mut app, key, PointerButton::Primary);
    assert!(app.login.pending);
    assert!(
        matches!(commands.try_recv(), Ok(Command::StartPasskey { generation: new, parent: 1 })
        if new == generation.wrapping_add(1) && new == app.auth_generation)
    );
    click(&ctx, &mut app, key, PointerButton::Primary);
    assert!(commands.try_recv().is_err());
    assert_eq!(app.login.step, LoginStep::Qr);
}

#[test]
fn intro_settings_nested_escape_and_mouse_routes_keep_qr_and_account_intact() {
    use PointerButton::*;
    let (ctx, mut app) = setup();
    app.accounts.can_return = true;
    let settings = point(&ctx, &mut app, "НАСТРОЙКИ");
    click(&ctx, &mut app, settings, Secondary);
    assert!(!app.login.intro_settings);
    click(&ctx, &mut app, settings, Primary);
    assert!(app.login.intro_settings && !app.login.show_api);
    let lang = point(&ctx, &mut app, "Язык");
    click(&ctx, &mut app, lang, Secondary);
    assert!(!app.language.visible());
    click(&ctx, &mut app, lang, Primary);
    assert!(app.language.visible());
    point(&ctx, &mut app, "ОК");
    escape(&ctx, &mut app);
    assert!(app.login.intro_settings && !app.language.visible());
    let connection = point(&ctx, &mut app, "Тип соединения");
    click(&ctx, &mut app, connection, Secondary);
    assert!(app.connection_ui.is_none());
    click(&ctx, &mut app, connection, Primary);
    point(&ctx, &mut app, "Настройки прокси");
    let close = point(&ctx, &mut app, "Закрыть");
    click(&ctx, &mut app, close, Primary);
    assert!(app.login.intro_settings && app.connection_ui.is_none());
    escape(&ctx, &mut app);
    assert!(!app.login.intro_settings);
    assert!(app.login.qr_texture.is_some());
    assert_eq!(app.login.step, LoginStep::Qr);
    app.accounts.can_return = false;
    let phone = point(&ctx, &mut app, "Вход по номеру телефона");
    click(&ctx, &mut app, phone, Secondary);
    assert_eq!(app.login.step, LoginStep::Qr);
    click(&ctx, &mut app, phone, Primary);
    assert_eq!(app.login.step, LoginStep::Phone);
    assert!(app.login.qr_texture.is_none());
}

#[test]
fn intro_settings_do_not_submit_the_phone_form_in_the_background() {
    let (ctx, mut app) = setup();
    let (capture, mut commands) = crate::telegram::TelegramHandle::capture();
    app.worker = Some(capture);
    app.connecting = false;
    app.connection_failed = false;
    app.login.step = LoginStep::Phone;
    app.login.phone_input.number = "+44 (7700) 900123".into();
    app.login.phone_input.update(false);
    assert!(app.login.phone_input.international().is_some());
    let settings = point(&ctx, &mut app, "НАСТРОЙКИ");
    click(&ctx, &mut app, settings, PointerButton::Primary);
    point(&ctx, &mut app, "Язык");
    for pressed in [true, false] {
        frame(
            &ctx,
            &mut app,
            vec![Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
    }
    assert!(app.login.intro_settings);
    assert!(!app.login.pending && app.login.phone.is_empty());
    assert!(commands.try_recv().is_err());
}

#[test]
fn back_arrow_only_primary_and_escape_trigger_the_qr_back_path() {
    for keyboard in [false, true] {
        let (ctx, mut app) = setup();
        frame(&ctx, &mut app, vec![]);
        let p = pos2(29., 52.);
        click(&ctx, &mut app, p, PointerButton::Secondary);
        assert_eq!(app.login.step, LoginStep::Qr);
        if keyboard {
            escape(&ctx, &mut app);
        } else {
            click(&ctx, &mut app, p, PointerButton::Primary);
        }
        assert_eq!(app.login.step, LoginStep::Phone);
        assert!(app.login.qr_texture.is_none());
    }
}

use super::*;
use egui::{Context, Event, Modifiers, PointerButton, Pos2};

fn example() -> UserBirthday {
    UserBirthday {
        day: 14,
        month: 4,
        year: Some(2000),
    }
}
fn frame(
    ctx: &Context,
    v: &mut UserBirthday,
    events: Vec<Event>,
) -> (Decision, Vec<(String, Pos2)>) {
    let mut result = Decision::Wait;
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 24.), vec2(960., 1024.))),
            events,
            ..Default::default()
        },
        |root| {
            result = dialog(root, 1, v, Some(&example()), false, None, false);
        },
    );
    out.textures_delta.clear();
    (
        result,
        out.shapes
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
            .collect(),
    )
}
fn click(ctx: &Context, v: &mut UserBirthday, pos: Pos2, button: PointerButton) -> Decision {
    let mut decision = Decision::Wait;
    for pressed in [true, false] {
        decision = frame(
            ctx,
            v,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    button,
                    pressed,
                    pos,
                    modifiers: Modifiers::NONE,
                },
            ],
        )
        .0;
    }
    decision
}

#[test]
fn birthday_keeps_february_29_without_year_and_uses_local_calendar() {
    let now = NaiveDate::from_ymd_opt(2026, 4, 22).unwrap();
    assert_eq!(max_date(Some(&example()), now), now);
    assert_eq!(days(None, 2, now), 29);
    assert_eq!(days(Some(2000), 2, now), 29);
    assert_eq!(days(Some(1900), 2, now), 28);
    assert_eq!(days(Some(2026), 4, now), 22);
    assert_eq!(days(Some(2024), 4, now), 30);
    let future = UserBirthday {
        year: Some(2027),
        ..example()
    };
    assert_eq!(max_date(Some(&future), now).year(), 2027);
}

#[test]
fn birthday_both_buttons_move_drum_keys_change_year_and_cancel_discards() {
    let ctx = Context::default();
    let _app = RAyugramApp::isolated(&ctx);
    let mut v = example();
    frame(&ctx, &mut v, vec![]);
    let (_, rows) = frame(&ctx, &mut v, vec![]);
    let locate = |s: &str| {
        rows.iter()
            .find(|(t, _)| t == s)
            .unwrap_or_else(|| panic!("{s} absent {rows:?}"))
            .1
    };
    for (s, x, y) in [
        ("14", 361., 533.),
        ("Апрель", 480., 533.),
        ("2000", 598., 533.),
        ("Сохранить", 599., 660.),
    ] {
        let p = locate(s);
        assert!(
            (p.x - x).abs() <= 5. && (p.y - y).abs() <= 3.,
            "{s} at {p:?}"
        );
    }
    assert_eq!(
        click(&ctx, &mut v, locate("15"), PointerButton::Secondary),
        Decision::Wait
    );
    assert_eq!(v.day, 15);
    click(&ctx, &mut v, locate("13"), PointerButton::Primary);
    assert_eq!(v.day, 14);
    let p = locate("Апрель");
    frame(
        &ctx,
        &mut v,
        vec![
            Event::PointerMoved(p),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                delta: vec2(0., -1.),
                modifiers: Modifiers::NONE,
            },
        ],
    );
    assert_eq!(v.month, 5);
    for (key, year) in [
        (Key::ArrowUp, 1999),
        (Key::PageDown, 2004),
        (Key::ArrowRight, 2005),
    ] {
        for pressed in [true, false] {
            frame(
                &ctx,
                &mut v,
                vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
            );
        }
        assert_eq!(v.year, Some(year));
    }
    assert_eq!(
        click(&ctx, &mut v, locate("Удалить"), PointerButton::Secondary),
        Decision::Wait
    );
    assert_eq!(
        click(&ctx, &mut v, locate("Отмена"), PointerButton::Primary),
        Decision::Cancel
    );
}

#[test]
fn birthday_confirm_and_clear_are_explicit_decisions_only() {
    for (label, expected) in [("Сохранить", Decision::Save), ("Удалить", Decision::Clear)]
    {
        let ctx = Context::default();
        let _app = RAyugramApp::isolated(&ctx);
        let mut v = example();
        frame(&ctx, &mut v, vec![]);
        let p = frame(&ctx, &mut v, vec![])
            .1
            .into_iter()
            .find(|(s, _)| s == label)
            .unwrap()
            .1;
        assert_eq!(click(&ctx, &mut v, p, PointerButton::Primary), expected);
    }
}

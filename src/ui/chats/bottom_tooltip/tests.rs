use super::*;
use crate::ui::chats::{
    InfoDisplay, paint_bottom_info, selection,
    tests::{private_chat, text_message},
};
use egui::{Context, Event, PointerButton, pos2};

#[test]
fn exact_counts_include_only_nonzero_forwards() {
    let mut m = text_message(77);
    assert!(view_label(&m).is_none());
    m.views = Some(-1);
    assert!(view_label(&m).is_none());
    m.views = Some(43);
    m.forwards = Some(3);
    assert_eq!(
        view_label(&m).unwrap(),
        "Просмотрели 43 раза\nПоделились 3 раза"
    );
    m.views = Some(14_011);
    m.forwards = Some(0);
    assert_eq!(view_label(&m).unwrap(), "Просмотрели 14\u{a0}011 раз");
}

#[test]
fn original_dates_signatures_edits_and_ids_are_distinct() {
    let chat = private_chat(42);
    let mut m = text_message(699);
    let base = tooltip_date(m.timestamp).unwrap();
    assert_eq!(
        date_label(&chat, &m, false).unwrap(),
        format!("{base}\nID: 699")
    );
    m.edit_date = Some(m.timestamp + 5);
    m.post_author = Some("long signature".into());
    let edited = date_label(&chat, &m, true).unwrap();
    assert!(edited.contains(&tooltip_date(m.timestamp + 5).unwrap()));
    assert!(edited.ends_with("\nАвтор: long signature\nID: 699"));
    m.edit_hide = true;
    assert_eq!(
        date_label(&chat, &m, false).unwrap(),
        format!("{base}\nID: 699")
    );
    let original = m.timestamp - 3;
    m.forwarded_from = Some(
        serde_json::from_value(
            serde_json::json!({"original_date":original, "saved_date": m.timestamp}),
        )
        .unwrap(),
    );
    let original_line = format!("Исходное: {}", tooltip_date(original).unwrap());
    assert_eq!(
        date_label(&chat, &m, false).unwrap(),
        format!("{base}\n{original_line}\nID: 699")
    );
    let forward = m.forwarded_from.as_mut().unwrap();
    forward.imported = true;
    forward.saved_date = Some(original + 1);
    let imported = date_label(&chat, &m, false).unwrap();
    assert!(imported.contains(&format!("\n\n{base}\n{original_line}\n")));
    assert!(imported.ends_with(&format!("{}\nID: 699", tooltip_date(original + 1).unwrap())));
    m.id = -1;
    assert!(!date_label(&chat, &m, false).unwrap().contains("ID:"));
}

fn pointer(pos: egui::Pos2, button: PointerButton, pressed: bool) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Default::default(),
        },
    ]
}

#[test]
fn tooltip_geometry_follows_windows_metrics_and_bounds() {
    let ctx = Context::default();
    let _app = App::isolated(&ctx);
    let tip = |point, label: &str| {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(960., 1048.))),
                ..Default::default()
            },
            |_| {
                crate::ui::widgets::cursor_tooltip(
                    &ctx,
                    egui::Id::unique("metrics"),
                    point,
                    label.to_owned(),
                )
            },
        );
        out.textures_delta.clear();
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.fill == crate::ui::theme::color("tooltipBg") => {
                    Some(r.rect)
                }
                _ => None,
            })
            .unwrap()
    };
    let date = "21 декабря 2026 г. 23:34:30\nID: 699";
    let views = "Просмотрели 43 раза\nПоделились 3 раза";
    let fwd = "21 декабря 2026 г. 23:34:30\nИсходное: 23 декабря 2026 г. 0:10:31\nID: 699";
    assert_eq!(
        tip(pos2(618., 357.), date),
        Rect::from_min_size(pos2(598., 377.), vec2(174., 42.))
    );
    assert_eq!(tip(pos2(547., 357.), views).size(), vec2(145., 42.));
    assert_eq!(
        tip(pos2(951., 1010.), fwd),
        Rect::from_min_size(pos2(716., 940.), vec2(234., 60.))
    );
    assert_eq!(tip(pos2(50., 50.), "Дата\n\nАвтор").height(), 60.);
    assert_eq!(tip(pos2(50., 50.), &"Автор\n".repeat(25)).height(), 222.);
    assert_eq!(tip(pos2(50., 50.), &"Автор ".repeat(80)).width(), 800.);
}

#[test]
fn date_and_eye_have_independent_hover_timers_and_actions() {
    let ctx = Context::default();
    let mut app = App::isolated(&ctx);
    app.account.id = 7;
    app.selected_chat = Some(42);
    app.appearance.quick_action = crate::ui::appearance::QuickAction::None;
    let chat = private_chat(42);
    let mut m = text_message(699);
    m.outgoing = false;
    m.pinned = true;
    m.views = Some(43);
    m.forwards = Some(3);
    let frame = |time, events, app: &App| {
        let mut out = ctx.run_ui(
            egui::RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(960., 1048.))),
                events,
                ..Default::default()
            },
            |ui| {
                let area = Rect::from_min_max(pos2(349., 198.), pos2(641., 410.));
                let date = paint_bottom_info(
                    ui,
                    app,
                    &chat,
                    &m,
                    area,
                    false,
                    InfoDisplay::Bubble,
                    40.,
                    false,
                );
                if !selection::ids(&ctx, 42).is_empty() {
                    selection::select_body(ui, area, 42, &m);
                }
                selection::date_hit(ui, app, &chat, &m, Some(date), None);
            },
        );
        out.textures_delta.clear();
        out.shapes
            .iter()
            .filter_map(|s| {
                if let egui::Shape::Text(t) = &s.shape {
                    Some(t.galley.text())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let date = pos2(616., 358.);
    let eye = pos2(547., 358.);
    let id = "ID: 699";
    let shares = "Поделились 3 раза";
    frame(0., vec![], &app);
    assert!(!frame(0.1, vec![Event::PointerMoved(eye)], &app).contains(shares));
    assert!(frame(0.46, vec![], &app).contains(shares));
    assert!(!frame(0.48, vec![Event::PointerMoved(date)], &app).contains(shares));
    assert!(!frame(0.82, vec![], &app).contains(id));
    assert!(frame(0.84, vec![], &app).contains(id));
    assert!(!frame(0.87, pointer(date, PointerButton::Secondary, true), &app).contains(id));
    frame(0.89, pointer(date, PointerButton::Secondary, false), &app);
    assert!(selection::ids(&ctx, 42).is_empty());
    frame(1., pointer(eye, PointerButton::Primary, true), &app);
    frame(1.1, pointer(eye, PointerButton::Primary, false), &app);
    assert!(selection::ids(&ctx, 42).is_empty());
    frame(1.6, pointer(date, PointerButton::Primary, true), &app);
    frame(1.7, pointer(date, PointerButton::Primary, false), &app);
    assert_eq!(selection::ids(&ctx, 42), [699].into());
    frame(2.1, vec![], &app);
    frame(2.3, pointer(date, PointerButton::Primary, true), &app);
    frame(2.4, pointer(date, PointerButton::Primary, false), &app);
    assert!(selection::ids(&ctx, 42).is_empty());
    app.ayu.streamer_mode = true;
    frame(3., vec![Event::PointerMoved(eye)], &app);
    assert!(!frame(3.5, vec![], &app).contains(shares));
    app.ayu.streamer_mode = false;
    app.extras.rendering_shot = true;
    frame(4., vec![Event::PointerMoved(date)], &app);
    assert!(!frame(4.6, vec![], &app).contains(id));
}

#[test]
fn time_on_an_album_toggles_the_whole_group() {
    let ctx = Context::default();
    let app = App::isolated(&ctx);
    let chat = private_chat(42);
    let m = text_message(5);
    let part = text_message(6);
    let rect = Rect::from_min_size(pos2(120., 120.), vec2(65., 18.));
    let frame = |events| {
        let mut out = ctx.run_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                selection::date_hit(ui, &app, &chat, &m, Some(rect), Some(&[&m, &part]));
            },
        );
        out.textures_delta.clear();
    };
    frame(vec![]);
    let click = || {
        frame(pointer(rect.center(), PointerButton::Primary, true));
        frame(pointer(rect.center(), PointerButton::Primary, false));
    };
    click();
    assert_eq!(selection::ids(&ctx, 42), [5, 6].into());
    click();
    assert!(selection::ids(&ctx, 42).is_empty());
}

use super::*;
use eframe::egui::{Event, PointerButton, pos2};

struct Window {
    panel: Panel,
    ctx: egui::Context,
    time: f64,
    labels: Vec<(String, Rect)>,
}
impl Window {
    fn new() -> Self {
        let ctx = egui::Context::default();
        crate::ui::theme::install_theme(&ctx);
        let dialog = Dialog {
            account: 4,
            generation: 7,
            chat: 8,
            title: "Канал".into(),
            kind: "personal_chat",
            topic: None,
        };
        let mut this = Self {
            panel: Panel::new(dialog, None, None),
            ctx,
            time: 0.,
            labels: vec![],
        };
        this.frame(vec![]);
        this.frame(vec![]);
        this
    }
    fn frame(&mut self, events: Vec<Event>) -> Action {
        let mut action = Action::Wait;
        self.time += 0.12;
        let rect = Rect::from_min_size(Pos2::ZERO, SIZE);
        let mut output = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                events,
                time: Some(self.time),
                ..Default::default()
            },
            |ui| {
                action = self.panel.contents(ui, rect);
            },
        );
        self.labels = output
            .shapes
            .iter()
            .filter_map(|item| {
                if let egui::Shape::Text(t) = &item.shape {
                    Some((
                        t.galley.text().to_owned(),
                        Rect::from_min_size(t.pos, t.galley.size()),
                    ))
                } else {
                    None
                }
            })
            .collect();
        output.textures_delta.clear();
        action
    }
    fn click(&mut self, x: f32, y: f32, button: PointerButton) -> Action {
        let pos = pos2(x, y);
        self.frame(vec![Event::PointerMoved(pos)]);
        let mut action = Action::Wait;
        for pressed in [true, false] {
            let next = self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button,
                    modifiers: Default::default(),
                },
            ]);
            if next != Action::Wait {
                action = next;
            }
        }
        action
    }
    fn wheel(&mut self, at: Pos2, dy: f32) {
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![
            Event::PointerMoved(at),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., dy),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: Default::default(),
            },
        ]);
        for _ in 0..5 {
            self.frame(vec![]);
        }
    }
    fn find(&self, label: &str) -> Rect {
        self.labels
            .iter()
            .find(|(s, _)| s == label)
            .map(|(_, r)| *r)
            .unwrap_or_else(|| panic!("missing {label}"))
    }
    fn escape(&mut self) -> Action {
        self.frame(vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }])
    }
}

#[test]
fn checkboxes_format_save_cancel_and_background_do_not_cross() {
    use PointerButton::*;
    let mut window = Window::new();
    let defaults = window.panel.options.media;
    for i in 0..7 {
        let y = 80. + 38. * i as f32;
        window.click(32., y, Secondary);
        assert_eq!(window.panel.options.media[i], defaults[i]);
        window.click(100., y, Primary);
        assert_ne!(window.panel.options.media[i], defaults[i]);
    }
    window.click(95., 396., Primary);
    assert!(matches!(
        window.panel.popup,
        Some(Popup::Format(Format::Html))
    ));
    window.click(60., 314., Secondary);
    assert!(matches!(
        window.panel.popup,
        Some(Popup::Format(Format::Html))
    ));
    window.click(60., 314., Primary);
    assert!(matches!(
        window.panel.popup,
        Some(Popup::Format(Format::Both))
    ));
    window.click(174., 359., Primary);
    assert_eq!(window.panel.options.format, Format::Html);
    window.click(95., 396., Primary);
    window.click(64., 276., Primary);
    window.click(270., 359., Primary);
    assert_eq!(window.panel.options.format, Format::Json);
    assert!(window.panel.popup.is_none());
    assert!(window.click(222., 396., Primary) == Action::Choose);
    assert!(window.click(283., 472., Primary) == Action::Start);
    assert!(window.click(161., 472., Primary) == Action::Close);
}

#[test]
fn date_reset_time_clamp_escape_and_stopping_a_running_export() {
    use PointerButton::*;
    let mut w = Window::new();
    w.click(85., 425., Primary);
    assert!(matches!(w.panel.popup, Some(Popup::Date(_))));
    w.click(109., 120., Primary);
    assert!(w.escape() == Action::Wait);
    assert!(matches!(w.panel.popup, Some(Popup::Date(_))));
    w.click(75., 440., Primary);
    assert!(w.panel.popup.is_none());
    assert!(w.panel.options.from.is_none());
    End::From.set(&mut w.panel.options, Some(10000));
    End::Till.set(&mut w.panel.options, Some(9000));
    assert_eq!(w.panel.options.till, Some(10600));
    End::From.set(&mut w.panel.options, Some(11000));
    assert_eq!(w.panel.options.from, Some(10000));
    let control = Arc::new(Control::default());
    w.panel.phase = Phase::Running {
        token: 9,
        control: control.clone(),
    };
    assert!(w.panel.awaits(8, 9) && !w.panel.awaits(10, 9));
    assert!(w.click(334., 29., Primary) == Action::Close);
    assert!(!control.cancelled());
    w.click(180., 449., Primary);
    assert!(matches!(w.panel.popup, Some(Popup::Stop)));
    let action = w.click(279., 342., Primary);
    assert!(action == Action::Stop);
    assert!(!control.cancelled());
    let mut app = RAyugramApp::isolated(&w.ctx);
    assert!(w.panel.action(&mut app, &w.ctx, action));
    assert!(!w.panel.visible && w.panel.stopping);
    assert!(control.cancelled());
}

#[test]
fn hidden_progress_can_be_reopened_in_chats_and_single_column_but_never_crosses_accounts() {
    use egui::PointerButton::*;
    let Window { mut panel, ctx, .. } = Window::new();
    let mut app = RAyugramApp::isolated(&ctx);
    app.account.id = panel.dialog.account;
    app.auth_generation = panel.dialog.generation;
    let control = Arc::new(Control::default());
    panel.phase = Phase::Running {
        token: 1,
        control: control.clone(),
    };
    assert!(panel.action(&mut app, &ctx, Action::Close));
    assert!(!panel.visible && !control.cancelled());
    app.export_panel = Some(Box::new(panel));
    let mut time = 0.;
    let mut draw = |app: &mut RAyugramApp, list: bool, button: Option<egui::PointerButton>| {
        let pos = pos2(60., 17.);
        for pressed in [true, false] {
            let mut events = vec![Event::PointerMoved(pos)];
            if let Some(button) = button {
                events.push(Event::PointerButton {
                    pos,
                    pressed,
                    button,
                    modifiers: Default::default(),
                });
            }
            time += 0.25;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(380., 660.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |root| {
                    bar::show(root, app, list);
                },
            );
            output.textures_delta.clear();
        }
    };
    for list in [true, false] {
        draw(&mut app, list, None);
        draw(&mut app, list, Some(Secondary));
        assert!(!app.export_panel.as_ref().unwrap().visible);
        draw(&mut app, list, Some(Primary));
        let panel = app.export_panel.as_mut().unwrap();
        assert!(panel.visible && panel.raise);
        panel.visible = false;
        panel.raise = false;
    }
    app.auth_generation += 1;
    draw(&mut app, false, None);
    draw(&mut app, false, Some(Primary));
    assert!(!app.export_panel.as_ref().unwrap().visible);
    receive(&mut app, Err("stale".into()));
    assert!(app.export_panel.is_none() && control.cancelled());
}

#[test]
fn transport_failure_and_stop_request_have_different_outcomes() {
    for user_stop in [true, false] {
        let Window { mut panel, ctx, .. } = Window::new();
        let mut app = RAyugramApp::isolated(&ctx);
        app.account.id = panel.dialog.account;
        app.auth_generation = panel.dialog.generation;
        let control = Arc::new(Control::default());
        panel.phase = Phase::Running {
            token: 42,
            control: control.clone(),
        };
        if user_stop {
            panel.cancel();
        } else {
            control.cancel();
        }
        app.export_panel = Some(Box::new(panel));
        receive(&mut app, Err("interrupted".into()));
        if user_stop {
            assert!(app.export_panel.is_none())
        } else {
            assert!(matches!(
                app.export_panel.as_deref(),
                Some(Panel {
                    visible: true,
                    phase: Phase::Error(_),
                    ..
                })
            ))
        }
    }
}

#[test]
fn separate_panel_centres_on_the_client_and_stays_inside_its_own_monitor() {
    let r = Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.));
    assert_eq!(initial_position(r, None), egui::pos2(289., 265.));
    let work = Rect::from_min_max(egui::pos2(-1920., -200.), egui::pos2(0., 848.));
    assert_eq!(initial_position(r, Some(work)), egui::pos2(-382., 265.));
    assert_eq!(
        initial_position(r.translate(vec2(-2900., 1500.)), Some(work)),
        egui::pos2(-1920., 331.)
    );
    assert_eq!(OUTER - INSET - SIZE, vec2(9., 10.));
}

#[test]
fn wrapped_end_time_scrolls_under_fixed_controls_and_wheel_updates_the_correct_field() {
    use PointerButton::*;
    let mut w = Window::new();
    let day = NaiveDate::from_ymd_opt(2020, 12, 28).unwrap();
    let till = NaiveDate::from_ymd_opt(2020, 12, 31).unwrap();
    w.panel.options.from = calendar::unix(day, 12, 58);
    w.panel.options.till = calendar::unix(till, 0, 0);
    w.frame(vec![]);
    w.frame(vec![]);
    let first = w.find("Фотографии");
    let cancel = w.find("Отмена");
    let end = w.find("0:00");
    assert_eq!(end.left(), 22.);
    assert_eq!(end.top() - w.find("12:58").top(), 22.);
    w.wheel(pos2(120., 130.), -300.);
    let date = w.find("0:00");
    assert_eq!(w.find("Отмена"), cancel);
    assert_eq!(first.top() - w.find("Фотографии").top(), 14.);
    assert!(date.bottom() <= SIZE.y - 54.);
    w.click(date.center().x, date.center().y, Primary);
    assert!(matches!(
        w.panel.popup,
        Some(Popup::Time { end: End::Till, .. })
    ));
    w.wheel(pos2(108., 273.), 120.);
    w.wheel(pos2(235., 274.), -120.);
    let Some(Popup::Time { parts, .. }) = &w.panel.popup else {
        panic!("time picker closed")
    };
    assert_eq!(parts, &["1", "50"]);
    w.click(112., 275., Secondary);
    assert!(egui::Popup::is_any_open(&w.ctx));
    w.escape();
    assert!(matches!(w.panel.popup, Some(Popup::Time { .. })));
    w.frame(vec![]);
    let replace_hour = |w: &mut Window, n: &str| {
        w.frame(vec![
            Event::Key {
                key: Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::CTRL | egui::Modifiers::COMMAND,
            },
            Event::Text(n.into()),
        ]);
        let Some(Popup::Time { parts, .. }) = &w.panel.popup else {
            panic!("editing closed the dialog")
        };
        assert_eq!(parts, &[n, "50"], "Escape must return the caret to hours");
    };
    replace_hour(&mut w, "2");
    replace_hour(&mut w, "1");
    w.click(260., 341., Primary);
    assert_eq!(w.panel.options.till, calendar::unix(till, 1, 50));
    assert_eq!(w.panel.options.from, calendar::unix(day, 12, 58));
    w.frame(vec![]);
    assert_eq!(w.find("Отмена"), cancel);
}

#[test]
fn nested_boxes_use_the_body_and_round_towards_its_top_left() {
    let rect = Rect::from_min_size(egui::pos2(9., 9.), SIZE);
    let body = controls::panel_body(rect);
    assert_eq!(body.top(), 70.);
    assert_eq!(body.height(), 437.);
    for (w, h, x, y) in [
        (320., 216., 31., 180.),
        (320., 378., 31., 99.),
        (364., 262., 9., 157.),
        (320., 197., 31., 190.),
    ] {
        let outer = controls::centered_panel(rect, vec2(w, h));
        assert!(body.contains_rect(outer));
        assert_eq!(outer.min, egui::pos2(x, y));
        assert_eq!(outer.size(), vec2(w, h));
        assert!(body.center().y - outer.center().y <= 0.5);
    }
}

#[tokio::test]
async fn skip_is_primary_only_and_an_old_press_cannot_skip_the_next_thumbnail() {
    use PointerButton::*;
    use std::time::Duration;
    let mut w = Window::new();
    let control = Arc::new(Control::default());
    let first = control.begin_file("test.mp4".into(), 1024);
    w.panel.phase = Phase::Running {
        token: 1,
        control: control.clone(),
    };
    w.frame(vec![]);
    let pos = w.find("Пропустить этот файл").center();
    w.click(pos.x, pos.y, Secondary);
    let button = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: Primary,
        modifiers: Default::default(),
    };
    w.frame(vec![button(true)]);
    let second = control.begin_file("test.mp4_thumb.jpg".into(), 128);
    w.frame(vec![button(false)]);
    let ready = |skip: Arc<tokio::sync::Notify>| async move {
        tokio::time::timeout(Duration::from_millis(15), skip.notified())
            .await
            .is_ok()
    };
    assert!(!ready(first).await);
    assert!(!ready(second.clone()).await);
    w.click(pos.x, pos.y, Primary);
    assert!(ready(second).await);
    assert!(!control.cancelled());
}

//! Drive the real modal, with only its outbound command channel replaced.
use super::*;
use crate::telegram::TelegramHandle;
use egui::{Event as Input, PointerButton, Pos2};

const CHAT: i64 = -1_000_000_012_345;
type Labels = Vec<(String, Pos2)>;

fn frame(app: &mut RAyugramApp, events: Vec<Input>) -> Labels {
    let ctx = app.context.clone();
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.))),
            events,
            ..Default::default()
        },
        |ui| super::super::show(ui, app),
    );
    output.textures_delta.clear();
    output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => {
                Some((t.galley.job.text.clone(), t.pos + t.galley.size() * 0.5))
            }
            _ => None,
        })
        .collect()
}

fn locate(labels: &Labels, label: &str) -> Pos2 {
    labels
        .iter()
        .find(|(s, _)| s == label)
        .unwrap_or_else(|| panic!("No {label} in {labels:?}"))
        .1
}

fn click(app: &mut RAyugramApp, pos: Pos2, button: PointerButton) {
    for pressed in [true, false] {
        frame(
            app,
            vec![
                Input::PointerMoved(pos),
                Input::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
        );
    }
}

fn open(
    channel: bool,
) -> (
    RAyugramApp,
    tokio::sync::mpsc::UnboundedReceiver<Command>,
    Labels,
) {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    app.connecting = false;
    let (worker, mut rx) = TelegramHandle::capture();
    app.worker = Some(worker);
    super::super::group(&mut app, CHAT, channel, true, true);
    frame(&mut app, vec![]);
    frame(&mut app, vec![]);
    let labels = frame(&mut app, vec![]);
    assert!(app.calls.choose.as_ref().is_some_and(|c| c.schedule_only));
    assert!(!app.calls.active());
    assert!(rx.try_recv().is_err());
    assert!(
        labels.iter().any(|(label, _)| label.contains(if channel {
            "Подписчики"
        } else {
            "Участники"
        })),
        "{labels:?}"
    );
    assert!(
        !labels
            .iter()
            .any(|(label, _)| label.contains("{duration}") || label == "Продолжить")
    );
    (app, rx, labels)
}

fn time(app: &mut RAyugramApp) -> &mut Schedule {
    app.calls
        .choose
        .as_mut()
        .unwrap()
        .schedule
        .as_mut()
        .unwrap()
}

#[test]
fn direct_schedule_ignores_secondary_clicks_and_cancel_never_starts_a_call() {
    let (mut app, mut rx, labels) = open(true);
    let cancel = locate(&labels, "Отмена");
    click(
        &mut app,
        locate(&labels, "Запланировать"),
        PointerButton::Secondary,
    );
    click(&mut app, cancel, PointerButton::Secondary);
    assert!(app.calls.choose.is_some());
    click(&mut app, cancel, PointerButton::Primary);
    assert!(app.calls.choose.is_none());
    assert!(!app.calls.active());
    assert!(rx.try_recv().is_err());
}

#[test]
fn invalid_group_time_does_not_send_and_valid_time_sends_one_scheduled_create() {
    let (mut app, mut rx, labels) = open(false);
    let submit = locate(&labels, "Запланировать");
    time(&mut app).hour = "27".into();
    click(&mut app, submit, PointerButton::Primary);
    assert!(time(&mut app).invalid);
    assert!(rx.try_recv().is_err());
    let noon = Local::now()
        .date_naive()
        .succ_opt()
        .unwrap()
        .and_hms_opt(12, 15, 0)
        .unwrap();
    let stamp = Local
        .from_local_datetime(&noon)
        .earliest()
        .unwrap()
        .timestamp() as i32;
    let form = time(&mut app);
    form.date = noon.date();
    form.hour = "12".into();
    form.minute = "15".into();
    frame(&mut app, vec![]);
    click(&mut app, submit, PointerButton::Primary);
    assert!(app.calls.choose.is_none());
    assert!(
        matches!(rx.try_recv(), Ok(Command::Call(Action::Start(Target::Group{
        id:CHAT, broadcast:false, create:true, expected:None, join_as:None, schedule:Some(t), ..
    },_,_))) if t==stamp)
    );
    assert!(rx.try_recv().is_err());
}

fn key(app: &mut RAyugramApp, k: egui::Key) {
    for pressed in [true, false] {
        frame(
            app,
            vec![Input::Key {
                key: k,
                physical_key: Some(k),
                pressed,
                repeat: false,
                modifiers: Default::default(),
            }],
        );
    }
}

fn scroll(app: &mut RAyugramApp, p: Pos2, steps: f32) {
    frame(
        app,
        vec![
            Input::PointerMoved(p),
            Input::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                delta: vec2(0., steps),
                modifiers: Default::default(),
            },
        ],
    );
}

#[test]
fn scroll_and_edit_follow_desktop_steps_with_no_implicit_submit() {
    let (mut app, mut rx, _) = open(true);
    let today = Local::now().date_naive();
    let start = time(&mut app);
    start.date = today;
    start.hour = "23".into();
    start.minute = "50".into();
    let labels = frame(&mut app, vec![]);
    let colon = locate(&labels, ":");
    let day = colon - vec2(159., 0.);
    let hour = colon - vec2(15., 0.);
    let minute = colon + vec2(15., 0.);
    scroll(&mut app, day, -1.);
    assert_eq!(time(&mut app).date, today);
    scroll(&mut app, day, 1.);
    assert_eq!(time(&mut app).date, today.succ_opt().unwrap());
    scroll(&mut app, hour, 1.);
    scroll(&mut app, minute, 1.);
    assert_eq!(time(&mut app).hour, "0");
    assert_eq!(time(&mut app).minute, "0");
    scroll(&mut app, minute, -1.);
    assert_eq!(time(&mut app).minute, "50");
    click(&mut app, hour, PointerButton::Secondary);
    frame(&mut app, vec![]);
    let labels = frame(&mut app, vec![]);
    click(
        &mut app,
        locate(&labels, "Выбрать всё"),
        PointerButton::Primary,
    );
    frame(&mut app, vec![Input::Text("2".into())]);
    frame(&mut app, vec![Input::Text("9".into())]);
    assert_eq!(time(&mut app).hour, "2");
    assert_eq!(time(&mut app).minute, "9");
    key(&mut app, egui::Key::Home);
    key(&mut app, egui::Key::Backspace);
    assert!(time(&mut app).hour.is_empty());
    assert_eq!(time(&mut app).minute, "9");
    frame(&mut app, vec![Input::Text("4".into())]);
    assert_eq!(time(&mut app).hour, "4");
    let old_focus = app.context.memory(|m| m.focused());
    key(&mut app, egui::Key::Enter);
    assert_ne!(app.context.memory(|m| m.focused()), old_focus);
    assert!(rx.try_recv().is_err());
    key(&mut app, egui::Key::Enter);
    assert!(matches!(
        rx.try_recv(),
        Ok(Command::Call(Action::Start(
            Target::Group {
                id: CHAT,
                create: true,
                broadcast: true,
                schedule: Some(_),
                join_as: None,
                ..
            },
            _,
            _
        )))
    ));
    assert!(rx.try_recv().is_err());
}

//! In-memory egui frames, without a Telegram worker or a native save dialog.
use super::*;
use egui::{
    Event,
    PointerButton::{self, Primary, Secondary},
};

struct Harness {
    app: App,
    screen: Screen,
}

impl Harness {
    fn new() -> Self {
        let ctx = egui::Context::default();
        let mut screen = Screen::new(
            Preview {
                id: 15,
                chat: -1000000000123,
                name: "Проверка".into(),
                title: "Розыгрыш призов".into(),
                trophy: true,
                date: "21.12.2026 в 23:34".into(),
            },
            Some(2),
        );
        let chart=Chart::parse(r##"{"columns":[["x",1797811200000,1797897600000,1797984000000,1798070400000,1798156800000,1798243200000,1798329600000],["y0",11,16,1,0,4,4,1],["y1",3,0,0,0,0,0,0]],"colors":{"y0":"BLUE#327fe5","y1":"ORANGE#f28c39"},"names":{"y0":"Просмотры","y1":"Поделились"}}"##,Some("zoom".into())).unwrap();
        let post = Post {
            views: 38,
            reactions: 0,
            forwards: 3,
            charts: vec![(Kind::Activity, Arc::new(chart))],
            ..Default::default()
        };
        screen.pending.push((101, Job::Post));
        screen.receive(10, Err("stale".into()));
        assert!(screen.failure.is_none());
        screen.receive(101, Ok(Page::Statistics(Reply::Post(Box::new(post)))));
        let mut h = Self {
            app: App::isolated(&ctx),
            screen,
        };
        for _ in 0..4 {
            h.frame(vec![]);
        }
        h
    }
    fn frame(&mut self, events: Vec<Event>) -> (bool, Vec<(String, Pos2)>) {
        let mut active = false;
        let ctx = self.app.context.clone();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.))),
                events,
                ..Default::default()
            },
            |ui| {
                let mut body = ui.max_rect();
                body.min.y += 24.;
                ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                    let from_profile = matches!(self.screen.subject, Subject::Channel(_))
                        || self.screen.parent.is_some();
                    active = self
                        .screen
                        .show(ui, &mut self.app, from_profile, false, false);
                });
            },
        );
        output.textures_delta.clear();
        let labels = output
            .shapes
            .iter()
            .filter_map(|x| match &x.shape {
                egui::Shape::Text(t) => Some((
                    t.galley.job.text.clone(),
                    t.pos + t.galley.rect.center().to_vec2(),
                )),
                _ => None,
            })
            .collect();
        (active, labels)
    }
    fn click(&mut self, pos: Pos2, button: PointerButton) {
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Default::default(),
            }]);
        }
    }
    fn has(&mut self, label: &str) -> bool {
        self.frame(vec![]).1.iter().any(|(s, _)| s == label)
    }
    fn escape(&mut self) -> bool {
        let key = |pressed| Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Default::default(),
        };
        let open = self.frame(vec![key(true)]).0;
        if open {
            self.frame(vec![key(false)]);
        }
        open
    }
}

#[test]
fn peer_statistics_keep_the_parent_on_escape_and_separate_recent_menus() {
    use crate::telegram::channel_tools::statistics::overview::ValuePair;
    let mut h = Harness::new();
    h.screen.subject = Subject::Channel(true);
    h.screen.preview.id = 0;
    h.screen.post = None;
    let recent = Recent {
        thumbnail: None,
        id: 41,
        story: false,
        views: 37,
        shares: 1,
        reactions: 3,
        title: "Розыгрыш призов".into(),
        date: 1797811200,
        trophy: true,
    };
    let data = Overview {
        broadcast: true,
        period: (1797724800, 1798329600),
        values: vec![ValuePair::default(); 8],
        recent: vec![recent],
        ..Default::default()
    };
    h.screen.pending.push((111, Job::Post));
    h.screen
        .receive(111, Ok(Page::Statistics(Reply::Overview(Box::new(data)))));
    for _ in 0..5 {
        h.frame(vec![]);
    }
    assert!(h.has("Статистика"));
    assert!(h.has("Реакции на истории"));
    assert!(!h.has("Реакции на посты"));
    let at = h
        .frame(vec![])
        .1
        .into_iter()
        .find(|(label, _)| label == "Розыгрыш призов")
        .unwrap()
        .1;
    h.click(at, Secondary);
    assert!(h.has("Перейти к сообщению"));
    assert!(h.escape());
    assert!(!h.has("Перейти к сообщению"));
    h.click(at, Primary);
    assert_eq!(h.screen.subject, Subject::Message);
    assert_eq!(h.screen.preview.id, 41);
    assert!(h.screen.preview.trophy);
    assert!(h.screen.parent.is_some());
    for _ in 0..5 {
        h.frame(vec![]);
    }
    assert!(h.escape());
    assert_eq!(h.screen.subject, Subject::Channel(true));
    assert_eq!(h.screen.summary.as_ref().unwrap().recent.len(), 1);
    assert!(!h.escape());
}

#[test]
fn story_and_message_with_the_same_id_use_different_telegram_methods() {
    assert!(matches!(Subject::Story.query(2), Request::Story(2)));
    assert!(matches!(Subject::Message.query(2), Request::Post(2)));
    assert!(matches!(
        Subject::Channel(false).query(0),
        Request::Overview { broadcast: false }
    ));
}

#[test]
fn reply_matches_peer_token_and_parent_even_if_another_screen_is_open() {
    let mut h = Harness::new();
    let key = h.screen.preview.chat;
    let mut parent = Harness::new().screen;
    parent.subject = Subject::Channel(true);
    parent.pending.push((88, Job::Post));
    h.screen.parent = Some(Box::new(parent));
    h.app.peer_info.statistics = Some(Box::new(h.screen));
    h.app.channel_tools.stats = Some(Harness::new().screen);
    let page = || {
        Ok(Page::Statistics(Reply::Overview(Box::new(Overview {
            broadcast: true,
            ..Default::default()
        }))))
    };
    crate::ui::channel_tools::receive(&mut h.app, key - 1, 88, page());
    assert!(
        h.app
            .peer_info
            .statistics
            .as_mut()
            .unwrap()
            .pending_job(key, 88)
            .is_some()
    );
    crate::ui::channel_tools::receive(&mut h.app, key, 88, page());
    let nested = h.app.peer_info.statistics.as_mut().unwrap();
    assert!(nested.pending_job(key, 88).is_none());
    assert!(nested.parent.as_ref().unwrap().summary.is_some());
    assert!(nested.summary.is_none());
    assert!(
        h.app
            .channel_tools
            .stats
            .as_ref()
            .unwrap()
            .summary
            .is_none()
    );
}

#[test]
fn statistics_source_menu_and_export_are_separate_from_the_modal() {
    let mut h = Harness::new();
    assert!(h.has("Розыгрыш призов"));
    for name in [
        "38",
        "3",
        "Просмотры",
        "Поделились публично",
        "Поделились непублично",
    ] {
        assert!(h.has(name), "{name}");
    }
    h.click(pos2(437., 145.), Primary);
    assert!(!h.has("Перейти к сообщению"));
    h.click(pos2(437., 145.), Secondary);
    assert!(h.has("Перейти к сообщению"), "{:?}", h.frame(vec![]).1);
    assert!(h.escape());
    assert!(!h.has("Перейти к сообщению"));
    h.click(pos2(608., 93.), Primary);
    assert!(h.has("Экспортировать в файл"), "{:?}", h.frame(vec![]).1);
    assert!(h.escape());
    assert!(!h.has("Экспортировать в файл"));
    assert!(!h.escape());
}

#[test]
fn zoom_into_a_single_series_keeps_the_parent_height_and_five_minute_ticks() {
    let mut h = Harness::new();
    let mut detail = (*h.screen.charts[0].overview.data).clone();
    let x = detail.x[1];
    detail.x = (0..380).map(|i| x + i * 300_000).collect();
    detail.lines.truncate(1);
    detail.lines[0].y.resize(detail.x.len(), 0);
    detail.default_zoom = (0, detail.x.len() - 1);
    let ctx = h.app.context.clone();
    let panel = &mut h.screen.charts[0];
    let measure = |panel: &mut Panel| {
        let mut height = 0.;
        let mut labels = Vec::new();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.set_width(392.);
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            let top = ui.cursor().top();
            let _ = panel.show(ui, false);
            height = ui.cursor().top() - top;
        });
        out.textures_delta.clear();
        for shape in out.shapes {
            if let egui::Shape::Text(t) = shape.shape {
                labels.push(t.galley.job.text.clone());
            }
        }
        (height, labels)
    };
    let (overview, labels) = measure(panel);
    assert!(labels.iter().any(|t| t == "Поделились"));
    let caption = date(detail.x[27], Mode::Hour);
    panel.zoom(Arc::new(detail), x);
    let (zoomed, labels) = measure(panel);
    assert!((overview - zoomed).abs() < 0.01, "{overview} {zoomed}");
    assert!(!labels.iter().any(|t| t == "Поделились"));
    assert!(labels.contains(&caption), "{labels:?}");
    assert_eq!(shake_offset(0.), 0.);
    assert_eq!(shake_offset(1. / 6.), 4.);
    assert_eq!(shake_offset(2. / 6.), -4.);
    assert_eq!(shake_offset(1.), 0.);
}

#[test]
fn statistics_mouse_paths_keep_selected_day_until_it_is_dismissed() {
    let mut h = Harness::new();
    let day = pos2(360., 523.);
    let popup = pos2(434., 454.);
    h.frame(vec![Event::PointerMoved(day)]);
    assert_eq!(h.screen.charts[0].overview.point, None);
    h.click(day, Secondary);
    assert_eq!(h.screen.charts[0].overview.point, Some(1));
    h.click(popup, Secondary);
    let points = h.frame(vec![]).1;
    assert_eq!(h.screen.charts[0].overview.point, Some(1), "{points:?}");
    assert!(h.screen.failure.is_none());
    h.click(popup, Primary);
    assert!(
        matches!(h.screen.failure, Some((Job::Zoom(0, 1797897600000), _))),
        "zoom was not requested"
    );
    let chart = h.screen.charts[0].overview.data.clone();
    let x = chart.x[1];
    let series_y = |h: &mut Harness| {
        h.frame(vec![])
            .1
            .into_iter()
            .find(|(text, _)| text == "Поделились")
            .unwrap()
            .1
            .y
    };
    let before = series_y(&mut h);
    h.screen.pending.push((102, Job::Zoom(0, x)));
    assert_eq!(series_y(&mut h), before, "loading must preserve geometry");
    h.screen
        .receive(102, Ok(Page::Statistics(Reply::Zoom(chart))));
    assert!(h.has(&date(x, Mode::Day)));
    assert!(h.has("Уменьшить"));
    h.click(pos2(615., 385.), Primary);
    assert!(h.screen.charts[0].detail.is_none());
    assert_eq!(h.screen.charts[0].overview.point, Some(1));
    h.click(pos2(473., 694.), Secondary);
    assert_eq!(h.screen.charts[0].overview.active, [true, true]);
    h.click(pos2(473., 694.), Primary);
    h.click(pos2(354., 694.), Primary);
    assert_eq!(h.screen.charts[0].overview.active, [true, false]);
    assert_eq!(h.screen.charts[0].overview.point, Some(1));
    h.click(day, Primary);
    assert_eq!(h.screen.charts[0].overview.point, None);
    let mut pos = pos2(308., 645.);
    let down = |pos, pressed| Event::PointerButton {
        pos,
        button: Primary,
        pressed,
        modifiers: Default::default(),
    };
    h.frame(vec![Event::PointerMoved(pos), down(pos, true)]);
    pos.x = 463.;
    h.frame(vec![Event::PointerMoved(pos)]);
    h.frame(vec![down(pos, false)]);
    let range = h.screen.charts[0].overview.range;
    // 392 px panel, 20 px margins and a 10 px handle at either end.
    assert!((range.a - 155. / 332.).abs() < 0.001, "{range:?}");
    assert_eq!(range.b, 1.);
}

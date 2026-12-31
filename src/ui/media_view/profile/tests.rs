use super::*;
mod peer;
use eframe::egui::{Event, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};
use grammers_tl_types::types as t;

fn entry(id: i64) -> Item {
    Arc::new(t::Photo {
        has_stickers: false,
        id,
        access_hash: 17,
        file_reference: vec![],
        date: 1700000000,
        dc_id: 2,
        sizes: vec![],
        video_sizes: None,
    })
}

fn app() -> (egui::Context, RAyugramApp, Gallery) {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    app.account.name = "Profile".into();
    assert!(app.worker.is_none());
    let mut g = Gallery::new(&app, Some(entry(20)));
    g.merge(vec![entry(20), entry(12), entry(9)], 3, None);
    for i in [20, 12, 9] {
        let image = egui::ColorImage::filled([640, 640], egui::Color32::RED);
        g.receive(
            &ctx,
            Ticket::File(i, Kind::Image),
            Ok(Data::Picture {
                image,
                bytes: Some(vec![0].into()),
            }),
        );
    }
    (ctx, app, g)
}
type Rows = Vec<(String, Pos2)>;
fn frame(
    ctx: &egui::Context,
    app: &RAyugramApp,
    g: &mut Gallery,
    events: Vec<Event>,
) -> (Option<Intent>, Rows) {
    let mut action = None;
    let r = Rect::from_min_size(Pos2::ZERO, vec2(800., 600.));
    let mut result = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(r),
            events,
            ..Default::default()
        },
        |root| {
            action = view::draw(root, app, g, r);
        },
    );
    result.textures_delta.clear();
    let rows = result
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
        .collect();
    (action, rows)
}

fn click(
    ctx: &egui::Context,
    app: &RAyugramApp,
    g: &mut Gallery,
    pos: Pos2,
    button: PointerButton,
) -> Option<Intent> {
    let mut a = None;
    for pressed in [true, false] {
        let e = vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                pressed,
                button,
                modifiers: Modifiers::NONE,
            },
        ];
        a = frame(ctx, app, g, e).0.or(a);
    }
    a
}
#[test]
fn photo_history_menu_and_thumbnail_follow_the_selected_item() {
    use PointerButton::*;
    let (ctx, app, mut g) = app();
    frame(&ctx, &app, &mut g, vec![]);
    let (_, rows) = frame(&ctx, &app, &mut g, vec![]);
    let top = rows.iter().find(|(t, _)| t == "Фотография 1 из 3").unwrap();
    assert!((top.1.y - 562.).abs() < 3.);
    assert!(!g.can_promote());
    assert_eq!(
        click(&ctx, &app, &mut g, pos2(756., 300.), Primary),
        Some(Intent::Move(1))
    );
    assert_eq!(
        click(&ctx, &app, &mut g, pos2(483., 546.), Primary),
        Some(Intent::Move(1))
    );
    assert_eq!(
        click(&ctx, &app, &mut g, pos2(731., 573.), Primary),
        Some(Intent::Rotate)
    );
    assert_eq!(
        click(&ctx, &app, &mut g, pos2(685., 573.), Primary),
        Some(Intent::Download(false))
    );
    for i in [0, 1] {
        g.navigate(i);
        assert_eq!(g.can_promote(), i > 0);
        frame(&ctx, &app, &mut g, vec![]);
        assert_eq!(click(&ctx, &app, &mut g, pos2(380., 286.), Secondary), None);
        let (_, rows) = frame(&ctx, &app, &mut g, vec![]);
        let find = |title: &str| rows.iter().find(|(t, _)| t == title).map(|r| r.1);
        assert_eq!(find("Сделать основной").is_some(), i > 0, "{rows:?}");
        assert!(find("Копировать").unwrap().y < find("Удалить").unwrap().y);
        assert!(find("Удалить").unwrap().y < find("Сохранить как...").unwrap().y);
        let title = if i == 0 {
            "Копировать"
        } else {
            "Сделать основной"
        };
        assert_eq!(
            click(&ctx, &app, &mut g, find(title).unwrap(), Primary),
            Some(if i == 0 { Intent::Copy } else { Intent::Set })
        );
    }
}
#[test]
fn profile_with_small_avatar_only_resolves_current_photo_from_first_page() {
    let (_ctx, app, _) = app();
    let mut g = Gallery::new(&app, None);
    g.merge(vec![entry(20), entry(12)], 3, Some(12));
    assert!(!g.can_promote());
    assert_eq!(g.active, Some(20));
    g.merge(vec![entry(9)], 3, None);
    g.navigate(1);
    assert!(g.can_promote());
    assert_eq!(g.active, Some(20));
}
#[test]
fn pagination_deduplicates_pinned_photo_and_drops_distant_pixels_and_requests() {
    let (_ctx, app, mut g) = app();
    g.after = Some(9);
    g.merge(vec![entry(9), entry(8), entry(7)], 5, None);
    assert_eq!(g.items.len(), 5);
    assert_eq!(g.total, 5);
    let (send, recv) = oneshot::channel();
    g.requests.push((Ticket::File(20, Kind::Video), recv));
    g.pending = Some(Intent::Download(false));
    g.navigate(4);
    assert!(send.is_closed());
    assert_eq!(g.pending, None);
    assert!(g.items[..3].iter().all(|e| e.image.is_none()));
    g.write(&app, Action::Remove);
    assert_eq!(g.phase, Phase::View);
}
#[test]
fn avatar_shortcuts_and_click_outside_close_only_the_top_layer() {
    let (ctx, app, mut g) = app();
    frame(&ctx, &app, &mut g, vec![]);
    assert_eq!(
        click(&ctx, &app, &mut g, pos2(777., 573.), PointerButton::Primary),
        None
    );
    frame(&ctx, &app, &mut g, vec![]);
    let key = |key, pressed| {
        vec![Event::Key {
            key,
            physical_key: None,
            modifiers: Modifiers::NONE,
            pressed,
            repeat: false,
        }]
    };
    assert_eq!(
        frame(&ctx, &app, &mut g, key(egui::Key::Escape, true)).0,
        None
    );
    frame(&ctx, &app, &mut g, key(egui::Key::Escape, false));
    assert_eq!(
        frame(&ctx, &app, &mut g, key(egui::Key::ArrowRight, true)).0,
        Some(Intent::Move(1))
    );
    assert_eq!(
        frame(&ctx, &app, &mut g, key(egui::Key::Escape, true)).0,
        Some(Intent::Close)
    );
}

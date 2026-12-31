use super::*;
use egui::{Event, PointerButton, Pos2};
use grammers_tl_types::{Deserializable, Serializable, types::User};

fn person(id: i64) -> Use {
    let pool = grammers_mtsender::SenderPool::new(
        std::sync::Arc::new(grammers_session::storages::MemorySession::default()),
        1,
    );
    let client = grammers_client::Client::new(pool.handle);
    let mut bytes = Vec::new();
    let mut write = |data: &[u8]| bytes.extend_from_slice(data);
    3u32.serialize(&mut write);
    0u32.serialize(&mut write);
    id.serialize(&mut write);
    8i64.serialize(&mut write);
    "Анна".to_owned().serialize(&mut write);
    let raw = User::from_bytes(&bytes).unwrap();
    let peer = Peer::User(grammers_client::peer::User::from_raw(&client, raw.into()));
    Use {
        peer,
        date: 1_735_000_000,
        via_folder: false,
    }
}

#[test]
fn queue_keeps_cursor_across_review_and_stops_a_repeated_page() {
    let a = person(7);
    let b = person(9);
    let mut rows = Rows::default();
    rows.merge(&[a.clone(), b.clone()], false, true);
    rows.remove(&b.peer);
    assert_eq!(rows.cursor.as_ref().unwrap().peer.id(), b.peer.id());
    rows.merge(&[a, b], true, true);
    assert_eq!(rows.items.len(), 2);
    assert!(!rows.more);
    rows.merge(&[], false, false);
    assert!(rows.loaded && rows.items.is_empty());
}

#[test]
fn search_invalidates_old_pages_but_not_a_review_or_its_parent() {
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    let mut s = Screen::new(-1001, true, true);
    let u = person(11);
    s.refresh = false;
    s.all.merge(std::slice::from_ref(&u), false, false);
    s.pending = Some((
        89,
        Request::Pending {
            query: String::new(),
            offset: None,
        },
    ));
    s.searching = true;
    s.input = "Ан".into();
    s.start_query();
    assert!(s.pending.is_none() && s.due.is_some());
    assert!(s.rows().items.is_empty());
    s.results.merge(std::slice::from_ref(&u), false, false);
    s.pending = Some((
        90,
        Request::Review {
            user: u.peer.clone(),
            approve: false,
        },
    ));
    assert!(s.escape() && s.searching && s.input.is_empty());
    assert!(s.escape() && !s.searching && !s.escape());
    assert!(s.reviewing() && s.rows().items.len() == 1);
    let mut parent = State::default();
    parent.join_requests = Some(Box::new(s));
    app.peer_info.parent_profile = Some(Box::new(parent));
    let answer = Ok(ToolPage::Settings(SettingsPage::Group(
        GroupPage::InviteLinks(Page::Reviewed(u.peer, false)),
    )));
    assert!(!receive(&mut app, -1001, 89, &answer));
    assert!(!receive(&mut app, -1002, 90, &answer));
    assert!(receive(&mut app, -1001, 90, &answer));
    assert!(!receive(&mut app, -1001, 90, &answer));
    assert!(
        screen(&mut app.peer_info, -1001)
            .unwrap()
            .rows()
            .items
            .is_empty()
    );
}

#[test]
fn clicking_an_applicant_never_accidentally_approves_or_rejects() {
    let ctx = egui::Context::default();
    let app = App::isolated(&ctx);
    let u = person(11);
    let click = |point: Pos2, button: PointerButton, blocked: bool| {
        let mut action = None;
        for step in 0..3 {
            let mut events = vec![Event::PointerMoved(point)];
            if step != 0 {
                events.push(Event::PointerButton {
                    pos: point,
                    button,
                    pressed: step == 1,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(392.);
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    if let Some(c) = row(ui, &app, &u, false, blocked) {
                        action = Some(c);
                    }
                },
            );
            out.textures_delta.clear();
        }
        action
    };
    let p = PointerButton::Primary;
    assert!(matches!(
        click(egui::pos2(36., 17.), p, false),
        Some(Click::Open(_))
    ));
    let approve = egui::pos2(111., 67.);
    assert!(click(approve, PointerButton::Secondary, false).is_none());
    assert!(matches!(
        click(approve, p, false),
        Some(Click::Review(_, true))
    ));
    assert!(matches!(
        click(egui::pos2(254., 70.), p, false),
        Some(Click::Review(_, false))
    ));
    assert!(!matches!(click(approve, p, true), Some(Click::Review(..))));
}

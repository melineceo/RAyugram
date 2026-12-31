use super::*;
use crate::storage::downloads::{
    Origin,
    tests::{Temp, save},
};

#[test]
fn bar_stays_hidden_until_scrolling_away_then_tracks_the_batch_and_expires() {
    let dir = Temp::new();
    let m = dir.manager(111);
    let origin = Origin {
        chat: -4123,
        message: 44,
        media: 6934,
        can_forward: true,
        caption: false,
    };
    let first = m.start(origin);
    first.begin(dir.0.join("lesson.pdf"), Some(8));
    let mut state = State::default();
    let now = Instant::now();
    let active = m.list().unwrap();
    state.invalidate();
    state.sync(&active, now, |_| true);
    assert!(!state.shown);
    first.update(3);
    state.sync(&active, now, |_| false);
    assert!(state.shown && state.expires.is_none());
    assert_eq!(state.items[0].received(), 3);
    state.sync(&active, now, |_| true);
    assert!(state.shown);
    save(&m, 45, &dir.0.join("biology.pdf"), false);
    state.invalidate();
    state.sync(&m.list().unwrap(), Instant::now(), |_| true);
    assert!(state.shown && state.expires.is_none());
    assert_eq!(state.items.len(), 2);
    let part = dir.0.join("lesson.tmp");
    let path = dir.0.join("lesson.pdf");
    std::fs::write(&part, b"original").unwrap();
    first
        .publish(&part, false, || {
            std::fs::rename(&part, &path)?;
            Ok(path.clone())
        })
        .unwrap()
        .unwrap();
    drop(first);
    let rows = m.list().unwrap();
    let end = rows.iter().filter_map(|r| r.finished).max().unwrap();
    state.invalidate();
    state.sync(&rows, end + Duration::from_secs(4), |_| true);
    assert_eq!(state.expires, Some(end + KEEP));
    assert_eq!(state.items.len(), 2);
    assert!(state.shown);
    state.sync(&rows, end + KEEP, |_| false);
    assert!(!state.shown && state.items.is_empty());
    state.invalidate();
    state.sync(&rows, end + KEEP, |_| false);
    assert!(!state.shown);
    // Finished items restored from a previous instance only belong in search.
    assert!(
        dir.manager(111)
            .list()
            .unwrap()
            .iter()
            .all(|r| r.finished.is_none())
    );
}

#[test]
fn cancelled_transfer_and_departed_account_never_stay_in_the_bar() {
    let dir = Temp::new();
    let m = dir.manager(12);
    let ticket = m.start(Origin {
        chat: 11,
        message: 52,
        media: 34,
        can_forward: true,
        caption: false,
    });
    ticket.begin(dir.0.join("example"), None);
    let mut s = State::default();
    let rows = m.list().unwrap();
    s.invalidate();
    s.sync(&rows, Instant::now(), |_| false);
    assert!(s.shown);
    rows[0].cancel();
    drop(ticket);
    s.invalidate();
    s.sync(&m.list().unwrap(), Instant::now(), |_| false);
    assert!(!s.shown && s.items.is_empty());
    save(&m, 55, &dir.0.join("paper.txt"), false);
    s.invalidate();
    s.sync(&m.list().unwrap(), Instant::now(), |_| false);
    assert!(s.shown);
    s.invalidate();
    s.sync(&[], Instant::now(), |_| false);
    assert!(!s.shown && s.items.is_empty());
}

#[test]
fn single_file_bar_jumps_and_multiple_files_open_downloads_but_secondary_click_does_neither() {
    use egui::{Event, PointerButton};
    let dir = Temp::new();
    for count in 1..=2 {
        let ctx = egui::Context::default();
        let mut a = App::isolated(&ctx);
        a.account.id = count;
        let m = dir.manager(count);
        a.chats.push(crate::app::test_dialog(-4123));
        for n in 1..=count {
            save(
                &m,
                n as i32,
                &dir.0.join(format!("fixture{count}-{n}.pdf")),
                false,
            );
        }
        let mut panel = Box::new(Panel {
            initialized: true,
            rows: m.list().unwrap(),
            ..Default::default()
        });
        panel.bar.invalidate();
        a.downloads = Some(m);
        a.storage_ui.history_files = Some(panel);
        let mut t = 0.;
        let mut frame = |a: &mut App, press: Option<(PointerButton, bool)>| {
            let bounds = Rect::from_min_size(pos2(73., 24.), vec2(260., 632.));
            let pos = pos2(235., 633.);
            let mut events = vec![Event::PointerMoved(pos)];
            if let Some((button, pressed)) = press {
                events.push(Event::PointerButton {
                    button,
                    pressed,
                    pos,
                    modifiers: Default::default(),
                });
            }
            let mut result = (0., false);
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 656.))),
                    events,
                    time: Some(t),
                    ..Default::default()
                },
                |ui| result = bar(ui, a, bounds),
            );
            t += 0.15;
            out.textures_delta.clear();
            result
        };
        frame(&mut a, None);
        assert_eq!(frame(&mut a, None), (HEIGHT, false));
        for down in [true, false] {
            assert_eq!(
                frame(&mut a, Some((PointerButton::Secondary, down))),
                (HEIGHT, false)
            );
        }
        assert!(!a.show_settings && a.selected_chat.is_none());
        frame(&mut a, Some((PointerButton::Primary, true)));
        assert_eq!(
            frame(&mut a, Some((PointerButton::Primary, false))),
            (HEIGHT, true)
        );
        if count == 1 {
            assert_eq!(a.selected_chat, Some(-4123));
        } else {
            assert!(a.show_settings && a.settings_page == SettingsPage::Downloads);
        }
        assert_eq!(frame(&mut a, None), (0., false));
    }
}

use super::*;
use grammers_tl_types::enums::MessageMedia;
use std::sync::Arc;

#[test]
fn published_list_uses_real_pins_but_named_albums_keep_the_wire_order() {
    let mut state = archive();
    state.album = Some(0);
    state.sort();
    assert_eq!(
        state.rows.iter().map(|s| s.id).collect::<Vec<_>>(),
        [5, 6, 4, 3, 2, 1]
    );
    state.album = Some(93);
    state.rows.swap(1, 2);
    state.sort();
    assert_eq!(state.rows[1].id, 4);
    state.apply(&Changed {
        update: Update {
            ids: vec![4],
            action: Action::Profile(false),
        },
        top: None,
    });
    assert_eq!(state.rows[1].id, 4);
    assert!(!state.rows[1].profile);
}

fn archive() -> State {
    let mut state = State::new((6, 4));
    state.append(&Batch {
        rows: (1..=6)
            .map(|id| Story {
                id,
                profile: id > 1,
                own: id % 2 == 0,
                date: 100,
                duration: Some(27),
                albums: vec![],
                forward: None,
                media: Arc::new(MessageMedia::Empty),
            })
            .collect(),
        next: None,
        top: Some(vec![5]),
        rights: Rights {
            edit: true,
            delete: true,
            post: true,
        },
    });
    state
}
#[test]
fn archive_menu_follows_tile_selection_and_mixed_publish_and_pin_states() {
    let mut state = archive();
    let actions = |s: &State, id: i32| {
        menu::entries(s, id)
            .into_iter()
            .map(|(_, e)| e)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        actions(&state, 6),
        [
            Event::Change(Some(6), Action::Profile(false)),
            Event::Change(Some(6), Action::Top(true)),
            Event::Change(Some(6), Action::Delete),
            Event::Report(6),
            Event::Select(6)
        ]
    );
    state.toggle(6);
    state.toggle(5);
    assert_eq!(
        actions(&state, 6),
        [
            Event::Change(None, Action::Profile(false)),
            Event::Change(None, Action::Top(false)),
            Event::Change(None, Action::Delete),
            Event::Clear
        ]
    );
    assert_eq!(actions(&state, 4), [Event::Report(4), Event::Select(4)]);
    state.toggle(1);
    state.rights.delete = false;
    assert_eq!(
        actions(&state, 1),
        [Event::Change(None, Action::Profile(true)), Event::Clear]
    );
    state.clear_selection();
    state.rights.edit = false;
    assert_eq!(
        actions(&state, 6),
        [
            Event::Change(Some(6), Action::Delete),
            Event::Report(6),
            Event::Select(6)
        ]
    );
    assert_eq!(actions(&state, 5), [Event::Report(5), Event::Select(5)]);
}
#[test]
fn archive_pages_overlap_and_changes_preserve_other_admins_top_list() {
    let mut state = archive();
    let rows = state.rows.clone();
    state.append(&Batch {
        rows,
        next: Some(1),
        top: None,
        rights: state.rights,
    });
    assert_eq!(state.rows.len(), 6);
    assert_eq!(state.top.as_deref(), Some(&[5][..]));
    state.toggle(6);
    state.apply(&Changed {
        update: Update {
            ids: vec![6],
            action: Action::Top(true),
        },
        top: Some(vec![6, 5]),
    });
    assert!(state.selected.is_empty());
    state.apply(&Changed {
        update: Update {
            ids: vec![6],
            action: Action::Profile(false),
        },
        top: None,
    });
    assert!(!state.rows[0].profile);
    assert_eq!(state.top.unwrap(), [5]);
}
#[test]
fn archive_cover_tokens_are_separate_from_actions_and_removed_tiles() {
    let mut state = archive();
    let ctx = egui::Context::default();
    let image = Arc::new(egui::ColorImage::filled([2, 2], egui::Color32::RED));
    let ok = Ok(ToolPage::Settings(Page::ArchiveCover(image)));
    state.loading.insert(50, 6);
    assert!(!state.receive_cover(&ctx, 51, &ok));
    assert!(state.receive_cover(&ctx, 50, &ok));
    assert!(state.covers.contains_key(&6));
    state.loading.insert(52, 5);
    state.apply(&Changed {
        update: Update {
            ids: vec![5],
            action: Action::Delete,
        },
        top: None,
    });
    assert!(state.receive_cover(&ctx, 52, &ok));
    assert!(!state.covers.contains_key(&5));
    assert!(state.loading.is_empty());
}

#[test]
fn my_profile_tile_matches_published_and_archived_story_menus() {
    let mut state = archive();
    state.own = true;
    state.inline = true;
    state.album = Some(0);
    let me = grammers_session::types::PeerRef {
        id: grammers_session::types::PeerId::self_user(),
        auth: Default::default(),
    };
    state.rows.iter_mut().find(|r| r.id == 6).unwrap().forward = Some((me, 1));
    let actions = |s: &State| {
        menu::entries(s, 6)
            .into_iter()
            .map(|(_, e)| e)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        actions(&state),
        [
            Event::Change(Some(6), Action::Profile(false)),
            Event::Change(Some(6), Action::Top(true)),
            Event::Forward(6),
            Event::Change(Some(6), Action::Delete),
            Event::Select(6),
        ]
    );
    state.toggle(6);
    assert_eq!(
        actions(&state),
        [
            Event::Change(None, Action::Profile(false)),
            Event::Change(None, Action::Top(true)),
            Event::Change(None, Action::Delete),
            Event::Clear,
        ]
    );
    state.clear_selection();
    state.album = None;
    state.rows.iter_mut().find(|r| r.id == 6).unwrap().profile = false;
    assert_eq!(
        actions(&state),
        [
            Event::Change(Some(6), Action::Profile(true)),
            Event::Change(Some(6), Action::Delete),
            Event::Select(6),
        ]
    );
}

use super::*;
use grammers_tl_types::enums::MessageMedia;
use std::sync::Arc;
fn row(id: i32, albums: Vec<i32>) -> Story {
    Story {
        id,
        date: 100,
        duration: None,
        profile: true,
        own: true,
        forward: None,
        media: Arc::new(MessageMedia::Empty),
        albums,
    }
}

#[test]
fn membership_preserves_deselection_on_overlapping_pages_and_only_sends_current_album_delta() {
    let mut picker = Picker {
        id: 21,
        grid: State {
            picking: true,
            ..State::new((2, 3))
        },
        initial: HashSet::new(),
        error: None,
    };
    let page = Batch {
        rows: vec![row(5, vec![19, 21]), row(4, vec![19]), row(3, vec![21])],
        top: None,
        next: Some(3),
        rights: Rights {
            edit: true,
            delete: false,
            post: false,
        },
    };
    picker.append(&page);
    assert_eq!(picker.changes(), None);
    picker.grid.toggle(5);
    picker.grid.toggle(4);
    picker.append(&page);
    assert_eq!(picker.grid.rows.len(), 3);
    assert_eq!(
        picker.changes(),
        Some(Edit::Items {
            id: 21,
            add: vec![4],
            remove: vec![5]
        })
    );
    assert_eq!(picker.grid.rows[0].albums, [19, 21]);
    picker.grid.toggle(5);
    picker.grid.toggle(4);
    assert_eq!(picker.changes(), None);
}
#[test]
fn shared_links_require_existing_album_and_public_username() {
    let mut b = Browser {
        catalog: Some(Catalog {
            albums: vec![Album {
                id: 1,
                title: "A".into(),
            }],
            can_add: true,
            username: None,
        }),
        ..Default::default()
    };
    assert!(b.link(1).is_none());
    b.catalog.as_mut().unwrap().username = Some("channel".into());
    assert_eq!(b.link(1).as_deref(), Some("https://t.me/channel/a/1"));
    assert!(b.link(2).is_none());
}

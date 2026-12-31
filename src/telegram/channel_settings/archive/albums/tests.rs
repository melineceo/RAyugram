use super::*;
use super::super::t;
#[test]
fn names_use_twelve_utf16_units_after_trimming_like_edit_album_box() {
    assert!(!valid_title(" \n "));
    assert!(valid_title("  1234567890😊  "));
    assert!(!valid_title("12345678901😊"));
}
#[test]
fn missing_or_inconsistent_updates_never_reach_telegram() {
    let known = [1, 4, 7].map(|id| Album {
        id,
        title: id.to_string(),
    });
    assert!(!valid(&Edit::Items {
        id: 4,
        add: vec![4, 7],
        remove: vec![7]
    }));
    assert!(!valid(&Edit::Reorder(vec![4, 4, 1])));
    assert!(!matches_catalog(&Edit::Reorder(vec![1, 4]), &known));
    assert!(matches_catalog(&Edit::Reorder(vec![4, 7, 1]), &known));
    assert!(!matches_catalog(&Edit::Delete(9), &known));
    assert_eq!(
        fields(&Edit::Items {
            id: 4,
            add: vec![77],
            remove: vec![]
        }),
        (None, Some(vec![77]), None, None)
    );
    assert_eq!(
        fields(&Edit::Items {
            id: 4,
            add: vec![55],
            remove: vec![44]
        }),
        (None, Some(vec![55]), Some(vec![44]), None)
    );
    assert_eq!(
        fields(&Edit::Rename(7, "  Лучшее ".into())),
        (Some("Лучшее".into()), None, None, None)
    );
    assert_eq!(
        fields(&Edit::Arrange {
            id: 7,
            order: vec![6, 9]
        }),
        (None, None, None, Some(vec![6, 9]))
    );
}
#[test]
fn album_cursor_is_an_offset_but_published_stories_use_the_last_unpinned_id() {
    let raw = [1, 99, 78, 13].map(|id| e::StoryItem::Deleted(t::StoryItemDeleted { id }));
    assert_eq!(next_offset(&raw, 0, 0, &[1]), Some(13));
    assert_eq!(next_offset(&raw, 0, 13, &[1]), None);
    assert_eq!(next_offset(&raw, 9, 31, &[]), Some(35));
    assert_eq!(next_offset(&[], 9, 35, &[]), None);
}

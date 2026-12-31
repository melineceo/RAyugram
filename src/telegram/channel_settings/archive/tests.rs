use super::*;

fn sample(id: i32, own: bool, profile: bool) -> Story {
    Story {
        id,
        own,
        profile,
        date: 100,
        duration: None,
        albums: vec![],
        forward: None,
        media: Arc::new(e::MessageMedia::Empty),
    }
}

#[test]
fn top_order_matches_desktop_and_preserves_other_admins_pins() {
    assert_eq!(
        plan_pins(&[7, 9], &[5, 7, 8], true, 4).unwrap(),
        [8, 5, 7, 9]
    );
    assert_eq!(plan_pins(&[7, 9, 11], &[9, 8], false, 2).unwrap(), [7, 11]);
    assert!(plan_pins(&[7, 9], &[6, 8], true, 3).is_err());
    assert!(plan_pins(&[9], &[7, 7], true, 3).is_err());
    assert!(plan_pins(&[], &[], true, 3).is_err());
}

#[test]
fn only_current_rights_and_existing_stories_authorize_a_change() {
    let mut rights = Rights {
        edit: true,
        delete: false,
        post: true,
    };
    let mut change = Update {
        ids: vec![2],
        action: Action::Delete,
    };
    let items = [sample(2, true, true), sample(3, false, false)];
    assert!(validate(rights, &change, &items).is_ok());
    change.ids.push(3);
    assert!(validate(rights, &change, &items).is_err());
    rights.delete = true;
    assert!(validate(rights, &change, &items).is_ok());
    change.action = Action::Top(true);
    assert!(validate(rights, &change, &items).is_err());
    change.action = Action::Profile(true);
    assert!(validate(rights, &change, &items).is_ok());
    rights.edit = false;
    assert!(validate(rights, &change, &items).is_err());
    change.ids = vec![4];
    rights.edit = true;
    assert!(validate(rights, &change, &items).is_err());
    assert!(!confirmed(&[2, 3], &[2]));
    assert!(confirmed(&[2, 3], &[3, 2]));
    assert!(!valid_ids(&[0]));
    assert!(!valid_ids(&(1..=101).collect::<Vec<_>>()));
}

#[test]
fn skipped_deleted_and_repeated_archive_pages_always_make_progress() {
    let slice = || t::stories::Stories {
        count: 31,
        stories: vec![
            t::StoryItemSkipped {
                id: 19,
                date: 1,
                expire_date: 2,
                close_friends: false,
                live: false,
            }
            .into(),
            t::StoryItemDeleted { id: 13 }.into(),
        ],
        pinned_to_top: None,
        chats: vec![],
        users: vec![],
    };
    let me = PeerRef {
        id: grammers_session::types::PeerId::self_user(),
        auth: Default::default(),
    };
    let page = batch(me, slice(), 0, Rights::default(), None);
    assert!(page.rows.is_empty());
    assert_eq!(page.next, Some(13));
    assert_eq!(batch(me, slice(), 13, Rights::default(), None).next, None);
}

#[test]
fn archive_controls_are_owner_only_and_forwarding_checks_expiry() {
    use grammers_session::types::PeerId;
    let me = PeerRef {
        id: PeerId::self_user(),
        auth: Default::default(),
    };
    let other = PeerRef {
        id: PeerId::from_bot_api_dialog_id(86).unwrap(),
        auth: Default::default(),
    };
    let rights = Rights::for_user(me);
    assert!(rights.post && rights.delete && rights.edit);
    let rights = Rights::for_user(other);
    assert!(!rights.post && !rights.delete && !rights.edit);
    let mut s = sample(94, true, true);
    assert!(s.share(4).is_none());
    s.forward = Some((me, 48));
    assert_eq!(s.share(49).unwrap().id, 94);
    s.profile = false;
    assert!(s.share(48).is_none());
    assert!(s.share(47).is_some());
}

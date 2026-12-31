use super::*;
use crate::telegram::channel_tools::{channel_rights, rights_tests::channel};
use grammers_tl_types::Serializable;

fn room() -> Room {
    Room {
        account: 14,
        generation: 3,
        chat: PeerId::channel_unchecked(12).bot_api_dialog_id().unwrap(),
    }
}

fn destination() -> PeerRef {
    PeerRef {
        id: PeerId::channel_unchecked(12),
        auth: Default::default(),
    }
}

fn rows() -> [Row; 2] {
    [
        Row {
            author: Author::fixture(room(), None),
            title: String::new(),
            kind: Kind::Personal,
            premium_required: false,
        },
        Row {
            author: Author::fixture(room(), Some(13)),
            title: String::from("channel"),
            kind: Kind::Channel(Some(2)),
            premium_required: true,
        },
    ]
}

#[test]
fn signatures_change_the_fallback_and_read_only_channels_do_not_offer_a_choice() {
    let mut chat = channel();
    chat.broadcast = true;
    chat.signatures = true;
    assert_eq!(channel_rights(&chat).send_as, None);
    chat.creator = true;
    assert_eq!(
        channel_rights(&chat).send_as,
        Some(DefaultAuthor::Anonymous)
    );
    chat.signatures = false;
    assert_eq!(channel_rights(&chat).send_as, None);
    chat.signature_profiles = true;
    assert_eq!(channel_rights(&chat).send_as, Some(DefaultAuthor::Personal));
    chat.left = true;
    assert_eq!(channel_rights(&chat).send_as, None);
    chat.left = false;
    chat.monoforum = true;
    assert_eq!(channel_rights(&chat).send_as, None);
}

#[test]
fn group_comments_need_a_link_or_membership_and_a_writable_thread() {
    let mut chat = channel();
    chat.megagroup = true;
    chat.left = true;
    assert_eq!(channel_rights(&chat).send_as, None);
    chat.has_link = true;
    assert_eq!(channel_rights(&chat).send_as, Some(DefaultAuthor::Personal));
    chat.join_to_send = true;
    assert_eq!(channel_rights(&chat).send_as, None);
    chat.left = false;
    chat.forum = true;
    assert_eq!(channel_rights(&chat).send_as, Some(DefaultAuthor::Personal));
}

#[test]
fn loading_never_builds_a_write_and_ineligible_rows_cannot_be_saved() {
    let peer = destination();
    let rows = rows();
    let mut req = Request {
        room: room(),
        choose: None,
        premium: false,
    };
    assert!(save_request(peer, req, &rows).unwrap().is_none());
    req.choose = Some(rows[1].author.id());
    assert!(save_request(peer, req, &rows).is_err());
    req.premium = true;
    assert!(save_request(peer, req, &rows[..1]).is_err());
    assert!(save_request(rows[1].author.reference, req, &rows).is_err());
    let change = save_request(peer, req, &rows).unwrap().unwrap();
    assert_eq!(change.peer.to_bytes(), e::InputPeer::from(peer).to_bytes());
    assert_eq!(
        change.send_as.to_bytes(),
        e::InputPeer::from(rows[1].author.reference).to_bytes()
    );
    req.choose = Some(room().account);
    assert!(matches!(
        save_request(peer, req, &rows).unwrap().unwrap().send_as,
        e::InputPeer::PeerSelf
    ));
    req.room.generation += 1;
    assert!(save_request(peer, req, &rows).is_err());
}

#[test]
fn a_stale_author_never_reverts_to_a_different_personal_or_channel_identity() {
    let Room {
        account,
        generation,
        chat,
    } = room();
    for row in rows() {
        let author = Some(row.author);
        assert!(
            input(author, account, generation, chat, false)
                .unwrap()
                .is_some()
        );
        assert!(input(author, account + 1, generation, chat, false).is_err());
        assert!(input(author, account, generation + 1, chat, false).is_err());
        assert!(input(author, account, generation, chat + 1, false).is_err());
        assert!(input(author, account, generation, chat, true).is_err());
    }
    assert!(
        input(None, account, generation, chat, true)
            .unwrap()
            .is_none()
    );
}

use super::super::tests::sample;
use super::*;
use grammers_session::types::{PeerAuth, PeerId};

fn channel() -> PeerRef {
    PeerRef {
        id: PeerId::channel(42).unwrap(),
        auth: PeerAuth::from_hash(123),
    }
}

#[test]
fn peer_history_uses_service_message_cursors_instead_of_photo_ids() {
    let request = chat_list(channel(), 52);
    assert!(matches!(request.peer,e::InputPeer::Channel(c) if c.channel_id==42));
    assert_eq!(request.offset_id, 52);
    assert!(matches!(
        request.filter,
        e::MessagesFilter::InputMessagesFilterChatPhotos
    ));
    let mut message = t::MessageService {
        out: false,
        mentioned: false,
        media_unread: false,
        reactions_are_possible: false,
        silent: false,
        post: true,
        legacy: false,
        id: 45,
        from_id: None,
        peer_id: t::PeerChannel { channel_id: 42 }.into(),
        saved_peer_id: None,
        reply_to: None,
        date: 100,
        action: t::MessageActionChatEditPhoto {
            photo: (*sample(6_600_000_000)).clone().into(),
        }
        .into(),
        reactions: None,
        ttl_period: None,
    };
    let edit = message.clone().into();
    message.id = 31;
    message.action = e::MessageAction::ChatDeletePhoto;
    let Data::List {
        photos,
        count,
        after,
    } = parse_chat(vec![edit, message.clone().into()], Some(8), 52)
    else {
        panic!()
    };
    assert_eq!(
        (photos.len(), photos[0].id, count, after),
        (1, 6_600_000_000, 8, Some(31))
    );
    let Data::List { after, .. } = parse_chat(vec![message.into()], Some(8), 31) else {
        panic!()
    };
    assert_eq!(after, None);
}

#[test]
fn changed_owner_permissions_or_photo_block_peer_removal_before_rpc() {
    let mut picture = Picture::chat(channel(), true, true, None);
    picture.current = Some(sample(91));
    let change = Change {
        target: picture.target,
        expected: Some(91),
        edit: Edit::Remove(91),
    };
    assert!(change.validate(&picture).is_ok());
    picture.target.editable = false;
    assert!(change.validate(&picture).is_err());
    picture.target.editable = true;
    picture.target.peer.id = PeerId::channel(54).unwrap();
    assert!(change.validate(&picture).is_err());
    picture.target.peer = channel();
    picture.current = Some(sample(92));
    assert!(change.validate(&picture).is_err());
    let stale = Change {
        target: picture.target,
        expected: Some(92),
        edit: Edit::Remove(91),
    };
    assert!(stale.validate(&picture).is_err());
    let set = Change {
        target: picture.target,
        expected: Some(92),
        edit: Edit::Set(sample(91)),
    };
    assert!(set.validate(&picture).is_ok());
    picture.target.peer.id = PeerId::user(42).unwrap();
    assert!(!picture.target.can_change());
}

#[test]
fn photo_report_keeps_peer_input_and_reason_separate_from_chat_reports() {
    use e::ReportReason::InputReportReasonCopyright as Copyright;
    let mut p = Picture::chat(channel(), true, false, None);
    let make = |comment| Change {
        target: p.target,
        expected: None,
        edit: Edit::Report {
            photo: sample(99),
            reason: Copyright,
            comment,
        },
    };
    let valid = make("🦀".repeat(256));
    assert!(valid.validate(&p).is_ok());
    assert!(make("🦀".repeat(257)).validate(&p).is_err());
    p.target.personal = Some(99);
    assert!(valid.validate(&p).is_err());
    p.target.personal = None;
    p.target.editable = true;
    assert!(valid.validate(&p).is_err());
    let req = report(channel(), &sample(99), Copyright, "isolated".into());
    assert!(matches!(req.reason, Copyright));
    assert_eq!(req.message, "isolated");
    assert!(matches!(req.peer,e::InputPeer::Channel(t) if t.channel_id==42));
    assert!(
        matches!(req.photo_id,e::InputPhoto::Photo(p) if p.id==99 && p.access_hash==17 && p.file_reference==[2,3])
    );
}

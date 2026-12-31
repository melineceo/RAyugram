use super::*;
use crate::telegram::channel_tools::admins::{Right, Rights};

pub(in crate::telegram) fn chat() -> t::Chat {
    t::Chat {
        id: 73,
        creator: true,
        left: false,
        deactivated: false,
        call_active: true,
        call_not_empty: false,
        noforwards: false,
        title: "Ordinary".into(),
        photo: e::ChatPhoto::Empty,
        participants_count: 1,
        date: 0,
        version: 1,
        migrated_to: None,
        admin_rights: None,
        default_banned_rights: Some(
            t::ChatBannedRights {
                change_info: true,
                ..unrestricted()
            }
            .into(),
        ),
    }
}

fn peer(id: i64) -> PeerRef {
    let raw: e::InputPeer = t::InputPeerChat { chat_id: id }.into();
    PeerRef::from(&raw)
}

fn full_chat() -> t::ChatFull {
    t::ChatFull {
        can_set_username: true,
        has_scheduled: false,
        translations_disabled: false,
        has_welcome_messages: false,
        id: 73,
        about: "About".into(),
        participants: t::ChatParticipants {
            chat_id: 73,
            version: 1,
            participants: vec![
                t::ChatParticipantCreator {
                    user_id: 1,
                    rank: Some("Owner".into()),
                }
                .into(),
            ],
        }
        .into(),
        chat_photo: None,
        notify_settings: t::PeerNotifySettings {
            show_previews: None,
            silent: None,
            mute_until: None,
            ios_sound: None,
            android_sound: None,
            other_sound: None,
            stories_muted: None,
            stories_hide_sender: None,
            stories_ios_sound: None,
            stories_android_sound: None,
            stories_other_sound: None,
        }
        .into(),
        exported_invite: None,
        bot_info: None,
        pinned_msg_id: None,
        folder_id: None,
        call: None,
        ttl_period: None,
        groupcall_default_join_as: None,
        theme_emoticon: None,
        requests_pending: None,
        recent_requesters: None,
        available_reactions: Some(t::ChatReactionsAll { allow_custom: true }.into()),
        reactions_limit: Some(3),
    }
}

fn manage(c: t::Chat) -> Result<Manage> {
    settings(peer(73), full_chat(), &[c.into()])
}

#[test]
fn basic_creator_sees_only_available_settings_and_correct_counts() {
    let c = chat();
    let rights = chat_rights(&c);
    assert!(rights.manage && rights.edit_info && rights.manage_call && rights.invite_members);
    let original = manage(c).unwrap();
    let g = original.group.as_ref().unwrap();
    assert!(original.creator && original.edit_type && !original.broadcast);
    assert_eq!(
        (g.topics, g.history_hidden),
        (Some(Topics::Disabled), Some(true))
    );
    assert_eq!((g.members, g.admins), (Some(1), Some(1)));
    assert!(g.restrictions.is_some() && g.invites && g.reactions.is_some());
    assert_eq!(g.welcome, Some(false));
    assert!(!g.appearance && !g.view_removed && g.community.is_none());
    assert!(Changes::between(&original, &original).is_empty());
}

#[test]
fn basic_editor_does_not_infer_privileges_from_group_membership() {
    let mut c = chat();
    c.creator = false;
    assert!(manage(c.clone()).is_err());
    c.admin_rights = Some(Rights::from_flags(&[Right::Ban]).into_raw());
    let admin = manage(c.clone()).unwrap();
    let group = admin.group.unwrap();
    assert!(group.restrictions.is_some() && group.view_admins && group.view_members);
    assert!(!admin.info && !admin.edit_type && !group.invites && group.history_hidden.is_none());
    assert!(group.reactions.is_none() && group.topics.is_none() && group.welcome.is_none());
    c.admin_rights = None;
    c.default_banned_rights = None;
    let ordinary = manage(c).unwrap();
    let group = ordinary.group.unwrap();
    assert!(ordinary.info && !ordinary.creator && !ordinary.edit_type);
    assert!(group.restrictions.is_none() && group.reactions.is_none() && !group.invites);
}

#[test]
fn basic_inactive_wrong_or_migrated_chat_is_not_editable() {
    let mut c = chat();
    assert!(settings(peer(74), full_chat(), &[c.clone().into()]).is_err());
    assert!(settings(peer(73), full_chat(), &[]).is_err());
    c.left = true;
    assert!(manage(c.clone()).is_err());
    c.left = false;
    c.deactivated = true;
    assert!(manage(c.clone()).is_err());
    c.deactivated = false;
    c.migrated_to = Some(
        t::InputChannel {
            channel_id: 91,
            access_hash: 21,
        }
        .into(),
    );
    assert!(manage(c.clone()).is_err());
    let chats = [c.into()];
    assert_eq!(destination(&chats, 73), Some(91));
    assert_eq!(destination(&chats, 74), None);
}

#[test]
fn basic_no_migration_for_ordinary_edits_or_unmodified_settings() {
    let original = manage(chat()).unwrap();
    let mut draft = original.clone();
    draft.title = "Renamed".into();
    draft.about.clear();
    draft.protected = true;
    draft
        .group
        .as_mut()
        .unwrap()
        .restrictions
        .as_mut()
        .unwrap()
        .rights
        .send_photos = true;
    assert!(!needs_upgrade(&Changes::between(&original, &draft)));
    let mut slow = draft.clone();
    slow.group
        .as_mut()
        .unwrap()
        .restrictions
        .as_mut()
        .unwrap()
        .slowmode = 10;
    assert!(needs_upgrade(&Changes::between(&original, &slow)));
    for change in [
        Changes {
            topics: Some(Topics::Tabs),
            ..Default::default()
        },
        Changes {
            topics: Some(Topics::List),
            ..Default::default()
        },
        Changes {
            public_name: Some("ExampleName".into()),
            ..Default::default()
        },
        Changes {
            history_hidden: Some(false),
            ..Default::default()
        },
    ] {
        assert!(needs_upgrade(&change));
    }
}

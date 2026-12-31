use super::*;
use admins::{Access, Right, Rights};
use grammers_tl_types::{Deserializable, Serializable};

pub(in crate::telegram) fn channel() -> t::Channel {
    // A minimal TL channel with no optional fields, as delivered in a dialogs page.
    let mut raw = Vec::new();
    let mut write = |bytes: &[u8]| raw.extend_from_slice(bytes);
    0u32.serialize(&mut write);
    0u32.serialize(&mut write);
    12i64.serialize(&mut write);
    String::from("channel").serialize(&mut write);
    e::ChatPhoto::Empty.serialize(&mut write);
    1i32.serialize(&mut write);
    t::Channel::from_bytes(&raw).unwrap()
}

fn check(channel: &t::Channel, invite: bool, add_admin: bool) {
    let menu = channel_rights(channel);
    assert_eq!(menu.invite_members, invite);
    assert_eq!(menu.bot_admin.is_some(), add_admin);
    let access = Access::for_channel(channel);
    assert_eq!(access.is_some_and(|a| a.invite), invite);
    assert_eq!(access.is_some_and(|a| a.can_add), add_admin);
    assert_eq!(menu.bot_admin, access.filter(|a| a.can_add));
}

#[test]
fn broadcast_menu_and_admin_editor_read_grants_without_reentering_each_other() {
    let mut raw = channel();
    raw.broadcast = true;
    check(&raw, false, false);
    raw.admin_rights = Some(Rights::from_flags(&[Right::AddAdmins]).into_raw());
    check(&raw, false, true);
    raw.admin_rights = Some(Rights::from_flags(&[Right::Invite]).into_raw());
    check(&raw, true, false);
    raw.creator = true;
    check(&raw, true, true);
    raw.left = true;
    check(&raw, false, false);
}

#[test]
fn group_invites_take_default_and_individual_restrictions_into_account() {
    let mut raw = channel();
    raw.megagroup = true;
    check(&raw, true, false);
    let mut restrictions = crate::telegram::group_admin::unrestricted();
    restrictions.invite_users = true;
    raw.default_banned_rights = Some(restrictions.clone().into());
    check(&raw, false, false);
    raw.admin_rights = Some(Rights::from_flags(&[Right::AddAdmins]).into_raw());
    check(&raw, true, true);
    raw.admin_rights = None;
    raw.default_banned_rights = None;
    raw.banned_rights = Some(restrictions.into());
    check(&raw, false, false);
    raw.banned_rights = None;
    raw.monoforum = true;
    check(&raw, false, false);
}

#[test]
fn participants_outside_dialogs_keep_their_full_profile_reference() {
    use grammers_session::types::{PeerAuth, PeerInfo};
    let mut peers = std::collections::HashMap::new();
    let user = |auth| PeerInfo::User { id: 12, auth, bot: None, is_self: None };
    remember_profile(&mut peers, user(None));
    assert!(peers.is_empty());
    remember_profile(&mut peers, user(Some(PeerAuth::default())));
    let mut linked = channel();
    linked.access_hash = Some(23);
    remember_profile(&mut peers, PeerInfo::from(&linked));
    linked.min = true;
    linked.access_hash = Some(99);
    remember_profile(&mut peers, PeerInfo::from(&linked));
    remember_profile(&mut peers, user(None));
    assert_eq!(peers.len(), 2);
    assert_eq!(peers[&12].id, PeerId::user_unchecked(12));
    let channel_ref = peers[&-1_000_000_000_012];
    assert_eq!(channel_ref.id, PeerId::channel_unchecked(12));
    let e::InputChannel::Channel(c) = e::InputChannel::from(channel_ref) else { panic!() };
    assert_eq!(c.access_hash, 23);
}


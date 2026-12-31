use super::*;
fn choices() -> ReactionOptions {
    ReactionOptions {
        active: defaults(),
        max: 11,
        level: 1,
        custom_limit: 2,
    }
}
fn all() -> e::ChatReactions {
    t::ChatReactionsAll { allow_custom: true }.into()
}

#[test]
fn group_subset_uses_defaults_and_never_submits_channel_supplements() {
    let mut draft = Draft::new(Some(&(all(), Some(6))), None);
    assert!(draft.selection().is_none());
    draft.loaded(choices());
    assert_eq!(draft.selection(), Some((all(), None, None)));
    draft.set_mode(Mode::Some);
    assert_eq!(draft.field.ids(), defaults());
    draft.field.insert(
        [ReactionId::CustomEmoji(55), ReactionId::Paid],
        &choices(),
        false,
    );
    assert_eq!(draft.field.ids(), defaults());
    assert!(
        matches!(draft.save(),Some(Action::Request(Request::Group(Edit::SaveReactions{
        available:e::ChatReactions::Some(list),limit:None,paid:None
    }))) if list.reactions.len()==2)
    );
    draft.set_mode(Mode::Off);
    assert_eq!(
        draft.selection(),
        Some((e::ChatReactions::None, None, None))
    );
    draft.set_mode(Mode::Some);
    assert_eq!(draft.field.ids(), defaults());
}

#[test]
fn channel_limit_paid_and_custom_reactions_are_serialized_together() {
    let mut draft = Draft::new(Some(&(e::ChatReactions::None, Some(15))), Some(false));
    draft.loaded(choices());
    assert_eq!(
        draft.selection(),
        Some((e::ChatReactions::None, Some(11), Some(false)))
    );
    draft.set_mode(Mode::Some);
    assert!(
        matches!(draft.selection(),Some((e::ChatReactions::All(a),Some(11),Some(false))) if !a.allow_custom)
    );
    draft.field.set_paid(true);
    draft.limit = 4;
    assert!(!draft.field.insert(
        [ReactionId::CustomEmoji(55), ReactionId::CustomEmoji(55)],
        &choices(),
        true
    ));
    let Some((e::ChatReactions::Some(v), Some(4), Some(true))) = draft.selection() else {
        panic!()
    };
    assert_eq!(v.reactions.len(), 4);
    assert_eq!(v.reactions[0], e::Reaction::Paid);
    assert_eq!(
        reaction_from_tl(&v.reactions[3]),
        Some(ReactionId::CustomEmoji(55))
    );
    draft.set_mode(Mode::Off);
    assert_eq!(
        draft.selection(),
        Some((e::ChatReactions::None, Some(4), Some(false)))
    );
    draft.set_mode(Mode::Some);
    assert_eq!(draft.field.ids()[0], ReactionId::Paid);
    draft.field.set_paid(false);
    assert_eq!(draft.field.ids().len(), 3);
}

#[test]
fn custom_limit_drops_excess_and_level_routes_to_boosts_instead_of_a_write() {
    let mut draft = Draft::new(Some(&(all(), None)), Some(false));
    draft.loaded(choices());
    assert_eq!(draft.limit, 5);
    assert!(
        draft
            .field
            .insert((1..=5).map(ReactionId::CustomEmoji), &choices(), true)
    );
    assert_eq!(draft.custom(), 2);
    assert!(draft.selection().is_none());
    assert!(matches!(draft.save(), Some(Action::AskBoost(Reason::Reactions(2)))));
    draft.set_mode(Mode::Off);
    assert!(matches!(
        draft.save(),
        Some(Action::Request(Request::Group(Edit::SaveReactions {
            available: e::ChatReactions::None,
            ..
        })))
    ));
}

#[test]
fn paid_only_and_duplicate_star_do_not_enable_the_entire_catalog() {
    let some = t::ChatReactionsSome {
        reactions: vec![e::Reaction::Paid, e::Reaction::Paid],
    };
    for available in [e::ChatReactions::None, some.into()] {
        let mut draft = Draft::new(Some(&(available, None)), Some(true));
        draft.loaded(choices());
        assert_eq!(draft.field.ids(), &[ReactionId::Paid]);
        draft.field.set_paid(false);
        assert_eq!(
            draft.selection(),
            Some((e::ChatReactions::None, Some(5), Some(false)))
        );
    }
}

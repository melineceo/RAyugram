use super::*;
use crate::telegram::{
    channel_tools::admins::{Admin, Exception},
    group_admin::permissions::Bans,
    profile::Presence,
};
use egui::{
    Event,
    PointerButton::{self, Primary, Secondary},
    pos2,
};
use grammers_session::types::{PeerId, PeerRef};

fn participant(role: Role) -> Participant {
    Participant {
        id: 34,
        reference: Some(PeerRef {
            id: PeerId::user(34).unwrap(),
            auth: Default::default(),
        }),
        peer: None,
        invited_by_me: false,
        exception: None,
        outside: false,
        title: "Тест".into(),
        usernames: vec![],
        role,
        is_self: false,
        bot_reads_messages: Some(true),
        presence: Presence::Unknown,
        promoted_by: None,
        can_edit: true,
    }
}
fn admin(access: Access) -> Editor {
    Editor::new(
        participant(Role::Admin(Admin {
            rights: access.allowed,
            rank: String::new(),
        })),
        Some(access),
    )
}
fn channel() -> Access {
    let mut a = Access::for_test(Rights::from_flags(&[
        Right::Info,
        Right::Post,
        Right::Edit,
        Right::Delete,
        Right::AddAdmins,
        Right::Ban,
        Right::PostStories,
        Right::EditStories,
        Right::DeleteStories,
        Right::Welcome,
    ]));
    a.group = false;
    a.invite = true;
    a
}

#[test]
fn bot_grants_preserve_an_existing_rank_and_ask_before_new_promotions() {
    use super::bot::{BotGrant, GrantAction};
    let mut access = channel();
    access.group = true;
    let requested = Rights::from_flags(&[Right::Delete]);
    let person = participant(Role::Member(String::new()));
    let grant = BotGrant::new(person.clone(), access, requested).unwrap();
    assert!(matches!(
        grant.submit(false, false),
        Some(GrantAction::Review)
    ));
    let Some(GrantAction::Apply(new)) = grant.approve(false) else {
        panic!()
    };
    assert!(new.rights.unwrap().has(Right::Delete));
    let existing = participant(Role::Admin(Admin {
        rights: Rights::from_flags(&[Right::Info]),
        rank: "robot".into(),
    }));
    let grant = BotGrant::new(existing.clone(), access, requested).unwrap();
    let Some(GrantAction::Apply(existing_change)) = grant.submit(false, false) else {
        panic!()
    };
    assert_eq!(existing_change.rank.as_deref(), Some("robot"));
    assert!(existing_change.rights.unwrap().has(Right::Delete));
    assert!(existing_change.rights.unwrap().has(Right::Info));
    let Some(GrantAction::Apply(private)) = grant.approve(true) else {
        panic!()
    };
    assert!(private.rank.is_none());
    let mut inaccessible = existing;
    inaccessible.can_edit = false;
    assert!(BotGrant::new(inaccessible, access, requested).is_none());
    access.can_add = false;
    assert!(BotGrant::new(person, access, requested).is_none());
}

struct Harness {
    ctx: egui::Context,
    app: RAyugramApp,
}
impl Harness {
    fn new() -> Self {
        let ctx = egui::Context::default();
        let app = RAyugramApp::isolated(&ctx);
        Self { ctx, app }
    }
    fn frame(
        &self,
        edit: &mut Editor,
        access: Access,
        events: Vec<Event>,
    ) -> (Option<Action>, Vec<(String, Rect)>) {
        let mut action = None;
        let mut out = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(960., 1048.))),
                events,
                ..Default::default()
            },
            |ui| {
                ui.set_width(
                    if edit.confirm_remove
                        || edit.mode != Mode::Rights
                        || apply_prompt(edit, Some(access)).is_some()
                    {
                        320.
                    } else {
                        WIDTH
                    },
                );
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                action = super::edit(ui, &self.app, edit, Some(access), 1002., false, None);
            },
        );
        out.textures_delta.clear();
        let labels = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((
                    t.galley.job.text.clone(),
                    Rect::from_min_size(t.pos, t.galley.size()),
                )),
                _ => None,
            })
            .collect();
        (action, labels)
    }
    fn locate(&self, edit: &mut Editor, access: Access, text: &str) -> Rect {
        let (_, labels) = self.frame(edit, access, vec![]);
        labels
            .iter()
            .find(|(label, _)| label == text)
            .unwrap_or_else(|| panic!("{text} missing: {labels:?}"))
            .1
    }
    fn click(
        &self,
        edit: &mut Editor,
        access: Access,
        text: &str,
        x: Option<f32>,
        button: PointerButton,
    ) -> Option<Action> {
        let r = self.locate(edit, access, text);
        let pos = pos2(x.unwrap_or(r.center().x), r.center().y);
        let mut action = None;
        for step in 0..3 {
            let mut events = vec![Event::PointerMoved(pos)];
            if step > 0 {
                events.push(Event::PointerButton {
                    pos,
                    button,
                    pressed: step == 1,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            action = self.frame(edit, access, events).0.or(action);
        }
        action
    }
}

#[test]
fn expanding_moves_the_form_only_when_the_buttons_would_be_clipped() {
    let mut editor = admin(channel());
    let body = Rect::from_min_max(pos2(0., 24.), pos2(960., 1048.));
    assert_eq!(editor.position_rights(body, 763.), 154.);
    assert_eq!(editor.position_rights(body, 877.), 154.);
    assert_eq!(editor.position_rights(body, 991.), 46.);
    assert_eq!(editor.position_rights(body, 763.), 46.);
    let shorter = Rect::from_min_max(body.min, pos2(960., 964.));
    assert!(editor.top(shorter).is_none());
    assert_eq!(editor.position_rights(shorter, 894.), 47.);
    assert_eq!(editor.position_rights(body, 894.), 89.);
    assert_eq!(editor.position_rights(body, 1002.), 35.);
    assert_eq!(editor.position_rights(body, 894.), 35.);
}

#[test]
fn publication_and_story_headers_expand_independently_and_nested_boxes_are_live() {
    let h = Harness::new();
    let a = channel();
    let mut edit = admin(a);
    let grants = edit.rights;
    let posts = "Управление публикациями";
    let stories = "Управление историями";
    h.locate(&mut edit, a, "Права администратора");
    h.locate(&mut edit, a, "Отправка приветствий");
    let old = h.locate(&mut edit, a, stories).center().y;
    h.click(&mut edit, a, posts, None, Secondary);
    assert_eq!(edit.expanded, [false; 2]);
    h.click(&mut edit, a, posts, None, Primary);
    assert_eq!(edit.expanded, [true, false]);
    assert_eq!(edit.rights, grants);
    assert!((h.locate(&mut edit, a, stories).center().y - old - 114.).abs() <= 1.);
    h.click(&mut edit, a, stories, None, Primary);
    assert_eq!(edit.expanded, [true; 2]);
    h.click(&mut edit, a, "Изменение чужих публикаций", None, Secondary);
    assert_eq!(edit.rights, grants);
    h.click(&mut edit, a, "Изменение чужих публикаций", None, Primary);
    assert!(edit.rights.has(Right::Post) && !edit.rights.has(Right::Edit));
    h.locate(&mut edit, a, "2/3");
    h.click(&mut edit, a, posts, Some(328.), Primary);
    for r in [Right::Post, Right::Edit, Right::Delete] {
        assert!(!edit.rights.has(r));
    }
    assert!(edit.rights.has(Right::PostStories));
    h.click(&mut edit, a, posts, Some(328.), Primary);
    assert_eq!(edit.rights, grants);
    assert_eq!(edit.expanded, [true; 2]);
    let again = admin(a);
    assert_eq!(again.expanded, [false; 2]);
}

#[test]
fn limited_administrator_cannot_grant_or_remove_a_locked_right() {
    let h = Harness::new();
    let mut a = channel();
    let mut edit = admin(a);
    a.allowed.set(Right::Edit, false);
    h.click(&mut edit, a, "Управление публикациями", None, Primary);
    h.click(&mut edit, a, "Изменение чужих публикаций", None, Primary);
    assert!(edit.locked_notice.is_some() && edit.rights.has(Right::Edit));
    h.click(&mut edit, a, "Управление публикациями", Some(328.), Primary);
    assert!(edit.rights.has(Right::Edit) && !edit.rights.has(Right::Post));
    edit.user.can_edit = false;
    let grants = edit.rights;
    h.click(&mut edit, a, "Изменение профиля канала", None, Primary);
    assert_eq!(edit.rights, grants);
    let (_, labels) = h.frame(&mut edit, a, vec![]);
    assert!(
        !labels
            .iter()
            .any(|(s, _)| s == "Разжаловать" || s == "Сохранить")
    );
}

#[test]
fn external_promotion_is_confirmed_before_editing_and_save_is_a_separate_click() {
    let h = Harness::new();
    let mut a = channel();
    let mut user = participant(Role::Member(String::new()));
    user.outside = true;
    let mut edit = Editor::new(user.clone(), Some(a));
    assert!(apply_prompt(&edit, Some(a)).unwrap().1);
    assert!(matches!(
        h.click(&mut edit, a, "Отмена", None, Primary),
        Some(Action::Back)
    ));
    assert!(!edit.acknowledged);
    assert!(h.click(&mut edit, a, "ОК", None, Primary).is_none());
    assert!(edit.acknowledged && apply_prompt(&edit, Some(a)).is_none());
    h.locate(&mut edit, a, "Добавить администратора");
    assert!(matches!(
        h.click(&mut edit, a, "Сохранить", None, Primary),
        Some(Action::Submit(Request::Apply(Change {
            outside: true,
            rights: Some(_),
            ..
        })))
    ));
    a.invite = false;
    let mut denied = Editor::new(user.clone(), Some(a));
    assert!(matches!(
        h.click(&mut denied, a, "ОК", None, Primary),
        Some(Action::Back)
    ));
    assert!(!denied.acknowledged);
    user.outside = false;
    user.exception = Some(Exception {
        removed: false,
        bans: Bans::default(),
        until: 0,
        since: 7,
        by: 1,
    });
    assert!(promotion_gate(&user, a).unwrap().1);
    a.allowed.set(Right::Ban, false);
    assert!(!promotion_gate(&user, a).unwrap().1);
}

#[test]
fn dismiss_and_kick_are_separate_confirmations_with_different_requests() {
    let h = Harness::new();
    let a = channel();
    let mut edit = admin(a);
    assert!(matches!(
        h.click(&mut edit, a, "Разжаловать", None, Primary),
        Some(Action::Remove)
    ));
    edit.confirm_remove = true;
    assert!(matches!(
        h.click(&mut edit, a, "Отмена", None, Primary),
        Some(Action::Back)
    ));
    assert!(matches!(
        h.click(&mut edit, a, "Удалить", None, Primary),
        Some(Action::Submit(Request::Apply(Change {
            rights: None,
            rank: None,
            ..
        })))
    ));
    edit.confirm_remove = false;
    edit.mode = Mode::Demote;
    assert!(matches!(
        h.click(&mut edit, a, "Удалить", None, Primary),
        Some(Action::Submit(Request::Apply(Change { rights: None, .. })))
    ));
    edit.mode = Mode::Kick;
    assert!(matches!(
        h.click(&mut edit, a, "Удалить", None, Primary),
        Some(Action::Submit(Request::Remove { .. }))
    ));
}

#[test]
fn broadcast_owner_can_close_with_save_but_never_edit_or_demote_self() {
    let h = Harness::new();
    let a = Access::for_owner_test(false);
    let mut user = participant(Role::Owner(Admin {
        rights: a.allowed,
        rank: String::new(),
    }));
    user.is_self = true;
    user.bot_reads_messages = None;
    let mut edit = Editor::new(user, Some(a));
    h.click(&mut edit, a, "Изменение профиля канала", None, Primary);
    assert_eq!(edit.rights, a.allowed);
    assert!(edit.locked_notice.is_some());
    let (_, labels) = h.frame(&mut edit, a, vec![]);
    assert!(!labels.iter().any(|(s, _)| s == "Разжаловать"));
    assert!(matches!(
        h.click(&mut edit, a, "Сохранить", None, Primary),
        Some(Action::Back)
    ));
}

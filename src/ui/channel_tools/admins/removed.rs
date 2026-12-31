//! ParticipantsBoxController::Role::Kicked and Role::Restricted share
//! the remove link. Only the add-participant picker asks for confirmation.
use super::*;
use egui::{CursorIcon, vec2};

fn link() -> &'static str {
    tr("lng_profile_delete_removed", "Удалить")
}
pub(super) fn link_width(ui: &egui::Ui) -> f32 {
    ui.painter()
        .layout_no_wrap(
            link().into(),
            FontId::proportional(13.),
            color("windowActiveTextFg"),
        )
        .size()
        .x
        .ceil()
}

pub(super) fn restore(user: &Participant, access: Option<Access>, invite: bool) -> Option<Action> {
    let a = access?;
    let previous = user.exception?;
    if a.basic
        || !a.can_restrict(user)
        || (invite && (!previous.removed || !a.group || !a.invite || user.id <= 0))
    {
        return None;
    }
    Some(Action::Submit(Request::Restore {
        user: user.reference?,
        previous,
        invite,
    }))
}

pub(super) fn remove_link(
    ui: &mut egui::Ui,
    response: &egui::Response,
    user: &Participant,
    access: Option<Access>,
    kind: Kind,
) -> Option<Action> {
    let row = response.rect;
    // The caller has already resolved selected vs hovered, including keyboard navigation.
    let a = access?;
    let action = match kind {
        Kind::Admins if a.can_edit(user) && matches!(user.role, Role::Admin(_)) => {
            Action::Demote(user.clone())
        }
        Kind::Roster(_) if user.id > 0 && a.can_restrict(user) => Action::Kick(user.clone()),
        Kind::Exceptions | Kind::Removed => restore(user, access, false)?,
        _ => return None,
    };
    let width = link_width(ui);
    let r = Rect::from_center_size(
        row.right_top() + vec2(-24. - width / 2., 19.),
        vec2(width + 4., 20.),
    );
    let hit = ui
        .interact(r, response.id.with(("unban", user.id)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let ink = color("windowActiveTextFg");
    let label = ui.painter_at(row).text(
        r.center(),
        Align2::CENTER_CENTER,
        link(),
        FontId::proportional(13.),
        ink,
    );
    if hit.hovered() {
        ui.painter_at(row).hline(
            label.x_range(),
            label.bottom() - 1.,
            egui::Stroke::new(1., ink),
        );
    }
    hit.clicked().then_some(action)
}

pub(super) fn about(ui: &mut egui::Ui, access: Option<Access>) {
    let description = if access.is_some_and(|a| a.group) {
        tr(
            "lng_group_removed_list_about",
            "Пользователи, исключённые из группы администраторами, не смогут вернуться по ссылкам-приглашениям.",
        )
    } else {
        tr(
            "lng_channel_removed_list_about",
            "Пользователи, исключённые из канала администраторами, не смогут вернуться по ссылкам-приглашениям.",
        )
    };
    let mut job = egui::text::LayoutJob::simple(
        description.into(),
        FontId::proportional(13.),
        color("windowSubTextFg"),
        (ui.available_width() - 48.).max(40.),
    );
    job.halign = egui::Align::Center;
    job.sections[0].format.line_height = Some(18.);
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let r = full_row(ui, galley.size().y + 32.);
    ui.painter_at(r).galley(
        r.center_top() + vec2(0., 16.),
        galley,
        egui::Color32::PLACEHOLDER,
    );
}

pub(super) fn confirm(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    edit: &Editor,
    access: Option<Access>,
    pending: bool,
    error: Option<&str>,
) -> Option<Action> {
    let user = &edit.user;
    let demote = edit.confirm_remove || edit.mode == participant::Mode::Demote;
    let ban = edit.mode == participant::Mode::Ban;
    let allowed = access.is_some_and(|a| {
        if demote {
            a.can_edit(user) && matches!(user.role, Role::Admin(_))
        } else {
            a.can_kick(user)
        }
    });
    let first = match user.peer.as_ref() {
        Some(grammers_client::peer::Peer::User(u)) => u.first_name().unwrap_or(&user.title),
        _ => &user.title,
    };
    let text=if !allowed {
        tr("lng_error_cant_ban_admin","Нельзя заблокировать этого пользователя, поскольку он администратор группы, а у Вас нет прав на его понижение.")
    } else if demote {
        tr("lng_profile_sure_remove_admin","Удалить {user} из списка администраторов?")
    } else if ban && !matches!(user.role,Role::Member(_)) {
        tr("lng_sure_ban_admin","Этот пользователь — администратор. Вы уверены, что хотите ограничить его права?")
    } else if access.is_some_and(|a|a.group) {
        tr("lng_profile_sure_kick","Удалить {user} из группы?")
    } else {
        tr("lng_profile_sure_kick_channel","Удалить {user} из канала?")
    }.replace("{user}",app.display_text(first));
    let label = if ban || !allowed {
        "ОК"
    } else {
        tr("lng_box_remove", "Удалить")
    };
    match confirmation(ui, &text, allowed, label, pending, error) {
        Some(true) if allowed => Some(Action::Submit(removal_request(user, demote)?)),
        Some(_) => Some(Action::Back),
        None => None,
    }
}

pub(super) fn removal_request(user: &Participant, demote: bool) -> Option<Request> {
    let reference = user.reference?;
    let previous = user.role.clone();
    if demote {
        matches!(previous, Role::Admin(_)).then_some(Request::Apply(Change {
            user: reference,
            previous,
            outside: user.outside,
            exception: user.exception,
            rights: None,
            rank: None,
        }))
    } else {
        Some(Request::Remove {
            user: reference,
            previous,
            outside: user.outside,
        })
    }
}

pub(super) fn confirmation(
    ui: &mut egui::Ui,
    text: &str,
    allowed: bool,
    label: &str,
    pending: bool,
    error: Option<&str>,
) -> Option<bool> {
    invite_confirmation(ui, text, allowed, label, pending, error, None)
}

// Ui::ConfirmBox uses boxLabel and Windows measures Open Sans by integral
// advances. Preserve the existing sections for names and complex scripts.
fn label_lines(ui: &egui::Ui, text: &str, font: &FontId, width: f32) -> String {
    if text.starts_with(' ')
        || text.ends_with(' ')
        || text.contains("  ")
        || text.chars().any(|ch| {
            !(ch.is_ascii_graphic() || ch == ' ' || ('\u{0400}'..='\u{052f}').contains(&ch))
        })
    {
        return text.to_owned();
    }
    let scale = ui.ctx().pixels_per_point();
    ui.fonts_mut(|fonts| {
        let mut result = String::with_capacity(text.len());
        let mut used = 0.;
        let mut advance = |ch| (fonts.glyph_width(font, ch) * scale).round();
        let space = advance(' ');
        for word in text.split(' ') {
            let size = word.chars().map(&mut advance).sum::<f32>();
            if used > 0. {
                if used + space + size > width * scale {
                    result.push('\n');
                    used = 0.;
                } else {
                    result.push(' ');
                    used += space;
                }
            }
            result.push_str(word);
            used += size;
        }
        result
    })
}

pub(in crate::ui) fn invite_confirmation(
    ui: &mut egui::Ui,
    text: &str,
    allowed: bool,
    label: &str,
    pending: bool,
    error: Option<&str>,
    bold: Option<&str>,
) -> Option<bool> {
    let font = FontId::proportional(14.);
    let width = (ui.available_width() - 48.).max(40.);
    let label_text = if bold.is_some() {
        text.to_owned()
    } else {
        label_lines(ui, text, &font, width)
    };
    let mut job = egui::text::LayoutJob::simple(label_text, font, color("boxTextFg"), width);
    job.sections[0].format.line_height = Some(22.);
    if let Some(name) = bold.filter(|v| !v.is_empty())
        && let Some(start) = text.find(name)
    {
        let fmt = job.sections[0].format.clone();
        job.sections.clear();
        job.text.clear();
        job.append(&text[..start], 0., fmt.clone());
        job.append(
            name,
            0.,
            egui::TextFormat {
                font_id: semibold(14.),
                ..fmt.clone()
            },
        );
        job.append(&text[start + name.len()..], 0., fmt);
    }
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let r = full_row(ui, galley.size().y + 30.);
    ui.painter()
        .galley(r.min + vec2(24., 22.), galley, egui::Color32::PLACEHOLDER);
    if let Some(err) = error {
        message(ui, err, "attentionButtonFg");
    }
    let footer = full_row(ui, FOOTER);
    let (ok, left) = button_at(ui, footer, footer.right() - 10., label, false, !pending);
    if allowed && button_at(ui, footer, left - 6., "Отмена", false, !pending).0 {
        return Some(false);
    }
    // Enter dismisses an information box. A destructive action must still
    // come from the actual button, never from a key held in the picker.
    let dismiss = !allowed
        && !pending
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
    (ok || dismiss).then_some(allowed)
}

pub(super) fn actor_text(user: &Participant, since: i32) -> (&'static str, String) {
    let text = match user.exception {
        Some(e) if e.removed => tr(
            "lng_rights_chat_banned_by",
            "Заблокировал(а): {user} {date}.",
        ),
        Some(_) => tr(
            "lng_rights_chat_restricted_by",
            "Ограничил(а): {user} {date}.",
        ),
        None => tr(
            "lng_rights_about_by",
            "Назначил(а) администратором: {user} {date}.",
        ),
    };
    let date = format!(
        "{} в {}",
        crate::model::format_day(since.into()),
        crate::model::format_message_time(since.into())
    );
    (text, date)
}

pub(super) fn attribution(ui: &mut egui::Ui, user: &Participant) -> Option<Action> {
    let actor = user.promoted_by.as_ref().filter(|a| a.date > 0)?;
    let (text, date) = actor_text(user, actor.date);
    let c = color("windowFg");
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = (ui.available_width() - 24.).max(40.);
    let mut cursor = text;
    // Make substituted values bold without interpreting markup in a name.
    while !cursor.is_empty() {
        let (part, strong) = if let Some(rest) = cursor.strip_prefix("{user}") {
            cursor = rest;
            (&actor.title[..], true)
        } else if let Some(rest) = cursor.strip_prefix("{date}") {
            cursor = rest;
            (&date[..], true)
        } else {
            let index = cursor
                .char_indices()
                .skip(1)
                .find(|(_, c)| *c == '{')
                .map_or(cursor.len(), |(i, _)| i);
            let part = &cursor[..index];
            cursor = &cursor[index..];
            (part, false)
        };
        let mut format = egui::TextFormat::simple(
            if strong {
                semibold(11.)
            } else {
                FontId::proportional(11.)
            },
            c,
        );
        format.line_height = Some(16.);
        job.append(part, 0., format);
    }
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let split = full_row(ui, 10.);
    ui.painter().hline(
        split.x_range(),
        split.center().y,
        egui::Stroke::new(1., color("menuSeparatorFg")),
    );
    let (rect, hit) = ui.allocate_exact_size(
        vec2(ui.available_width(), galley.size().y + 8.),
        Sense::click(),
    );
    let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
    if hit.hovered() {
        ui.painter().rect_filled(rect, 0., color("windowBgOver"));
    }
    ui.painter()
        .galley(rect.min + vec2(12., 4.), galley, egui::Color32::PLACEHOLDER);
    (hit.clicked() || hit.secondary_clicked()).then(|| Action::Actor(actor.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::channel_tools::admins::Exception;
    use crate::telegram::profile::Presence;
    use egui::{Event, Modifiers, PointerButton, pos2};
    use grammers_session::types::{PeerId, PeerRef};
    fn target() -> Participant {
        Participant {
            id: 42,
            reference: Some(PeerRef {
                id: PeerId::user(42).unwrap(),
                auth: Default::default(),
            }),
            title: "Один".into(),
            peer: None,
            usernames: vec![],
            is_self: false,
            invited_by_me: false,
            can_edit: false,
            role: Role::Member(String::new()),
            bot_reads_messages: None,
            presence: Presence::Unknown,
            promoted_by: None,
            outside: false,
            exception: Some(Exception {
                bans: Default::default(),
                removed: true,
                by: 124,
                until: 0,
                since: 80,
            }),
        }
    }
    fn access(group: bool) -> Access {
        let mut a = Access::for_test(Rights::from_flags(&[Right::Ban, Right::Invite]));
        a.group = group;
        a.invite = true;
        a
    }
    #[test]
    fn restore_never_turns_into_an_implicit_invitation_and_requires_rights() {
        let mut row = target();
        assert!(restore(&row, None, false).is_none());
        assert!(restore(&row, Some(access(false)), true).is_none());
        assert!(matches!(
            restore(&row, Some(access(false)), false),
            Some(Action::Submit(Request::Restore { invite: false, .. }))
        ));
        assert!(matches!(
            restore(&row, Some(access(true)), true),
            Some(Action::Submit(Request::Restore { invite: true, .. }))
        ));
        row.is_self = true;
        assert!(restore(&row, Some(access(true)), false).is_none());
        row.is_self = false;
        let no_rights = Access::for_test(Rights::default());
        assert!(restore(&row, Some(no_rights), false).is_none());
        assert!(!Kind::Removed.can_add(no_rights));
    }
    #[test]
    fn removed_row_click_link_and_picker_actions_are_distinct() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let mut row = target();
        let mut panel = Panel::with_list(-22, Kind::Removed, ListState::default());
        panel.access = Some(access(false));
        panel.admin_list.rows.push(row.clone());
        row.exception = None;
        let mut frame = |panel: &mut Panel, events| {
            let mut action = None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800., 800.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(WIDTH);
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    action = list_view(ui, &mut app, panel, 594.);
                },
            );
            out.textures_delta.clear();
            action
        };
        let mut click = |panel: &mut Panel, x: f32, y: f32, button| {
            let pos = pos2(x, y);
            frame(panel, vec![Event::PointerMoved(pos)]);
            frame(panel, vec![Event::PointerMoved(pos)]);
            let mut result = None;
            for pressed in [true, false] {
                result = frame(
                    panel,
                    vec![Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        modifiers: Modifiers::NONE,
                    }],
                )
                .or(result);
            }
            result
        };
        assert!(matches!(
            click(&mut panel, 114., 126., PointerButton::Primary),
            Some(Action::Profile(_))
        ));
        assert!(matches!(
            click(&mut panel, 305., 121., PointerButton::Primary),
            Some(Action::Submit(Request::Restore { invite: false, .. }))
        ));
        assert!(matches!(
            click(&mut panel, 60., 567., PointerButton::Primary),
            Some(Action::Pick)
        ));
        let mut picker = Search {
            candidates: true,
            ..Default::default()
        };
        picker.list.rows.push(row);
        panel.picker = Some(picker);
        assert!(click(&mut panel, 107., 126., PointerButton::Secondary).is_none());
        assert!(matches!(
            click(&mut panel, 107., 126., PointerButton::Primary),
            Some(Action::Kick(_))
        ));
        assert!(matches!(
            click(&mut panel, 314., 567., PointerButton::Primary),
            Some(Action::Back)
        ));
        // The same hover link demotes in the administrator list and kicks
        // in the roster. A click on the name must open the editor instead.
        let mut manager = access(false);
        manager.allowed.set(Right::AddAdmins, true);
        let mut member = target();
        member.exception = None;
        member.can_edit = true;
        member.role = Role::Admin(crate::telegram::channel_tools::admins::Admin {
            rights: manager.allowed,
            rank: String::new(),
        });
        let mut admins = Panel::with_list(-22, Kind::Admins, ListState::default());
        admins.access = Some(manager);
        admins.admin_list.rows.push(member.clone());
        assert!(matches!(
            click(&mut admins, 114., 126., PointerButton::Primary),
            Some(Action::Edit(_))
        ));
        assert!(matches!(
            click(&mut admins, 305., 121., PointerButton::Primary),
            Some(Action::Demote(_))
        ));
        let mut roster = Panel::with_list(-22, Kind::Roster(true), ListState::default());
        roster.access = Some(manager);
        roster.admin_list.rows.push(member);
        assert!(matches!(
            click(&mut roster, 305., 121., PointerButton::Primary),
            Some(Action::Kick(_))
        ));
        admins.admin_list.rows[0].can_edit = false;
        assert!(matches!(
            click(&mut admins, 305., 121., PointerButton::Primary),
            Some(Action::Edit(_))
        ));
    }
    #[test]
    fn exclusion_requires_explicit_confirm_and_esc_can_return_to_same_picker() {
        let ctx = egui::Context::default();
        let app = RAyugramApp::isolated(&ctx);
        let mut user = target();
        user.exception = None;
        let mut candidate = Editor::new(user.clone(), Some(access(false)));
        candidate.mode = participant::Mode::Ban;
        let click = |x: f32, allowed: Option<Access>, pending: bool| {
            let pos = pos2(x, 79.);
            let mut result = None;
            for step in 0..3 {
                let mut events = vec![Event::PointerMoved(pos)];
                if step > 0 {
                    events.push(Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: step == 1,
                        modifiers: Modifiers::NONE,
                    });
                }
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        ui.set_width(320.);
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        result = confirm(ui, &app, &candidate, allowed, pending, None);
                    },
                );
                out.textures_delta.clear();
            }
            result
        };
        assert!(matches!(
            click(209., Some(access(false)), false),
            Some(Action::Back)
        ));
        assert!(click(285., Some(access(false)), true).is_none());
        assert!(matches!(
            click(285., Some(access(false)), false),
            Some(Action::Submit(Request::Remove { outside: false, .. }))
        ));
        assert!(!matches!(click(285., None, false), Some(Action::Submit(_))));
        let mut panel = Panel::with_list(-24, Kind::Removed, ListState::default());
        panel.picker = Some(Search {
            query: "Test".into(),
            ..Default::default()
        });
        let mut edit = Editor::new(user, Some(access(false)));
        edit.mode = participant::Mode::Ban;
        panel.edit = Some(edit);
        assert!(!panel.back());
        assert_eq!(panel.picker.as_ref().unwrap().query, "Test");
        assert!(!panel.back());
        assert!(panel.back());
    }
}

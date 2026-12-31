//! ParticipantsBoxController, EditAdminBox and EditCustomRankBox.
use super::*;
use crate::ui::{channel_tools::resource, chats::menu_row, controls};
use egui::vec2;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(super) enum Mode {
    Rights,
    Tag,
    Kick,
    Demote,
    Ban,
}

pub(super) fn click(user: Participant, roster: bool, access: Option<Access>) -> Action {
    if !roster
        || (!matches!(user.role, Role::Member(_))
            && access.is_some_and(|access| access.own_admin(&user) || access.can_edit(&user)))
    {
        Action::Edit(user)
    } else if access.is_some_and(|a| a.exceptions() && a.can_restrict(&user)) {
        Action::Restrict(user)
    } else {
        Action::Profile(user)
    }
}

#[derive(Clone, Copy)]
enum Item {
    Profile,
    Tag,
    Edit,
    Restrict,
    Kick,
    Restore,
    InviteBack,
}

fn entries(user: &Participant, access: Option<Access>) -> Vec<(Item, &'static str)> {
    let mut items = vec![];
    if user.peer.is_some() {
        let label = match user.peer.as_ref() {
            Some(grammers_client::peer::Peer::Channel(_)) => "Показать канал",
            Some(grammers_client::peer::Peer::Group(_)) => "Показать группу",
            _ => "Показать профиль",
        };
        items.push((Item::Profile, label));
    }
    if let Some(access) = access {
        if user.id > 0 && access.can_tag(user) {
            items.push((
                Item::Tag,
                match (user.is_self, user.role.rank().is_empty()) {
                    (true, true) => "Добавить тег",
                    (true, false) => "Изменить тег",
                    (false, true) => "Добавить тег участника",
                    (false, false) => "Изменить тег участника",
                },
            ));
        }
        if user.exception.is_some_and(|entry| entry.removed) {
            if access.group && access.can_restrict(user) {
                if access.invite && user.id > 0 {
                    items.push((Item::InviteBack, "Добавить в группу"));
                }
                items.push((Item::Restore, tr("lng_profile_delete_removed", "Удалить")));
            }
            return items;
        }
        if access.own_admin(user) || access.can_edit(user) {
            items.push((
                Item::Edit,
                if matches!(user.role, Role::Member(_)) {
                    "Назначить администратором"
                } else {
                    "Изменить права"
                },
            ));
        }
        if access.exceptions() && access.can_restrict(user) {
            items.push((Item::Restrict, "Ограничить пользователя"));
        }
        if access.can_kick(user) {
            items.push((
                Item::Kick,
                if access.group {
                    "Удалить из группы"
                } else {
                    "Удалить"
                },
            ));
        }
    }
    items
}

pub(super) fn menu(
    response: &egui::Response,
    user: &Participant,
    access: Option<Access>,
    streamer: bool,
) -> Option<Action> {
    if !response.rect.is_positive() {
        return None;
    }
    let id = response.id.with(("member", user.id));
    if !crate::ui::window::context::visible(response, id) {
        return None;
    }
    let items = entries(user, access);
    let painter = response.ctx.layer_painter(response.layer_id);
    let width = items
        .iter()
        .map(|(_, title)| {
            painter
                .layout_no_wrap(
                    (*title).into(),
                    FontId::proportional(13.),
                    color("windowFg"),
                )
                .size()
                .x
                .ceil()
                + 71.
        })
        .fold(188., f32::max);
    let actor = !streamer && user.promoted_by.as_ref().is_some_and(|a| a.date > 0);
    let width = if actor { width.max(227.) } else { width };
    crate::ui::window::context::menu(
        response,
        id,
        width,
        items.len() + if actor { 2 } else { 0 },
        |ui| {
            for &(item, text) in &items {
                let icon = match item {
                    Item::InviteBack => assets::load_adaptive_mask(
                        ui.ctx(),
                        "menu/invite",
                        resource!("menu/invite"),
                    ),
                    Item::Restore => assets::load_adaptive_mask(
                        ui.ctx(),
                        "menu/delete",
                        resource!("menu/delete"),
                    ),
                    Item::Profile if user.id < 0 => {
                        assets::load_adaptive_mask(ui.ctx(), "menu/info", resource!("menu/info"))
                    }
                    Item::Profile => assets::load_adaptive_mask(
                        ui.ctx(),
                        "menu/profile",
                        resource!("menu/profile"),
                    ),
                    Item::Tag => {
                        if user.role.rank().is_empty() {
                            assets::load_svg_mask(
                                ui.ctx(),
                                "menu/tag_add",
                                include_bytes!(
                                    "../../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/tag_add.svg"
                                ),
                                24,
                            )
                        } else {
                            assets::load_svg_mask(
                                ui.ctx(),
                                "menu/tag_edit",
                                include_bytes!(
                                    "../../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/tag_edit.svg"
                                ),
                                24,
                            )
                        }
                    }
                    Item::Edit if matches!(user.role, Role::Member(_)) => {
                        assets::load_adaptive_mask(
                            ui.ctx(),
                            "menu/admin_promote",
                            resource!("menu/admin_promote"),
                        )
                    }
                    Item::Edit => {
                        assets::load_adaptive_mask(ui.ctx(), "menu/admin", resource!("menu/admin"))
                    }
                    Item::Restrict => assets::load_adaptive_mask(
                        ui.ctx(),
                        "menu/permissions",
                        resource!("menu/permissions"),
                    ),
                    Item::Kick => assets::load_adaptive_mask(
                        ui.ctx(),
                        "menu/remove",
                        resource!("menu/remove"),
                    ),
                };
                let choice = menu_row(ui, Some(&icon), text, color("windowFg"));
                if choice.clicked() || choice.secondary_clicked() {
                    return Some(match item {
                        Item::Profile => Action::Profile(user.clone()),
                        Item::Tag => Action::Tag(user.clone()),
                        Item::Edit => Action::Edit(user.clone()),
                        Item::Restrict => Action::Restrict(user.clone()),
                        Item::Kick => Action::Kick(user.clone()),
                        Item::Restore => return removed::restore(user, access, false),
                        Item::InviteBack => return removed::restore(user, access, true),
                    });
                }
            }
            if actor {
                removed::attribution(ui, user)
            } else {
                None
            }
        },
    )
}

pub(in crate::ui::channel_tools) fn clean_rank(text: &str) -> String {
    let mut result = String::new();
    let mut remaining = text;
    let mut size = 0;
    while let Some(ch) = remaining.chars().next() {
        if let Some(found) = crate::ui::emoji_panel::emoji::find(remaining) {
            remaining = &remaining[found.byte_len as usize..];
            continue;
        }
        if !ch.is_control() {
            size += ch.len_utf16();
            if size > 16 {
                break;
            }
            result.push(ch);
        }
        remaining = &remaining[ch.len_utf8()..];
    }
    result
}

pub(super) fn cover(ui: &mut egui::Ui, app: &RAyugramApp, user: &Participant) {
    let rect = full_row(ui, 108.);
    if !app.ayu.streamer_mode {
        app.request_avatar(user.id);
        widgets::avatar(
            ui,
            Rect::from_min_size(rect.min + vec2(19., 18.), Vec2::splat(72.)),
            app.avatar_for(user.id),
            &user.title,
            user.id,
        );
    }
    let (status, online) = status_text(user, Local::now(), false);
    for (offset, text, font, fg) in [
        (
            44.,
            user.title.as_str(),
            semibold(16.),
            color("windowBoldFg"),
        ),
        (
            66.,
            status.as_str(),
            FontId::proportional(13.),
            color(if online {
                "contactsStatusFgOnline"
            } else {
                "contactsStatusFg"
            }),
        ),
    ] {
        let label = appearance::elided_text(
            ui,
            app.display_text(text),
            font.clone(),
            fg,
            rect.width() - 128.,
        )
        .0;
        ui.painter_at(rect).text(
            rect.min + vec2(109., offset),
            Align2::LEFT_CENTER,
            label,
            font,
            fg,
        );
    }
}

fn toggle(
    ui: &mut egui::Ui,
    label: &str,
    enabled: bool,
    checked: bool,
    fold: Option<(usize, usize, &mut bool)>,
) -> bool {
    let rect = full_row(ui, 36.);
    let painter = ui.painter_at(rect);
    let knob = Rect::from_center_size(rect.right_center() - vec2(36., 0.), vec2(32., 18.));
    let id = ui.scope_id().with(("admin-right", label));
    let (header, switch) = if fold.is_some() {
        rect.split_left_right_at_x(rect.right() - 70.)
    } else {
        (rect, rect)
    };
    let hit = ui
        .interact(switch, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let highlight = |r: Rect, response: &egui::Response| {
        if response.hovered() || response.has_focus() {
            painter.rect_filled(
                r,
                0.,
                color(if response.is_pointer_button_down_on() {
                    "windowBgRipple"
                } else {
                    "windowBgOver"
                }),
            );
        }
    };
    highlight(switch, &hit);
    let grouped = fold.is_some();
    let mut text = header;
    text.min.x += 22.;
    text.max.x -= if grouped { 60. } else { 62. };
    let ink = color("windowFg");
    let font = FontId::proportional(if grouped { 13. } else { 14. });
    let (title, width) =
        appearance::elided_text(ui, label, font.clone(), ink, text.width().max(1.));
    if let Some((on, total, open)) = fold {
        let group_hit = ui
            .interact(header, id.with("expand"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        highlight(header, &group_hit);
        if group_hit.clicked() {
            *open = !*open;
        }
        let n = painter.text(
            text.left_center() + vec2(width + 6., 0.),
            Align2::LEFT_CENTER,
            format!("{on}/{total}"),
            semibold(12.),
            ink,
        );
        let mid = n.right_center() + vec2(16., 0.);
        let dy = if *open { -2. } else { 2. };
        painter.add(egui::Shape::line(
            vec![
                mid + vec2(-4., -dy),
                mid + vec2(0., dy),
                mid + vec2(4., -dy),
            ],
            egui::Stroke::new(1.4, ink),
        ));
        painter.vline(
            switch.left() - 1.,
            rect.center().y - 9. ..=rect.center().y + 9.,
            egui::Stroke::new(1., color("windowBgOver")),
        );
    }
    painter.text(text.left_center(), Align2::LEFT_CENTER, title, font, ink);
    controls::paint_toggle(
        ui,
        hit.id,
        knob,
        checked ^ (enabled && hit.clicked()),
        color("windowBgActive"),
        color("attentionButtonFg"),
    );
    hit.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, checked, label));
    hit.clicked()
}

fn nested_check(ui: &mut egui::Ui, label: &str, checked: bool, enabled: bool) -> bool {
    let (row, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::click());
    let hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
    let painter = ui.painter_at(row);
    if hit.is_pointer_button_down_on() {
        painter.rect_filled(row, 0., color("windowBgRipple"));
    }
    controls::check_with_id(
        ui,
        hit.id,
        Rect::from_center_size(row.left_center() + vec2(33., 0.), Vec2::splat(22.)),
        checked ^ (enabled && hit.clicked()),
        hit.hovered(),
    );
    let font = FontId::proportional(14.);
    let ink = color("windowFg");
    let text = appearance::elided_text(ui, label, font.clone(), ink, (row.width() - 81.).max(1.)).0;
    painter.text(
        row.left_center() + vec2(59., 0.),
        Align2::LEFT_CENTER,
        text,
        font,
        ink,
    );
    hit.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, checked, label));
    hit.clicked()
}

fn permissions(ui: &mut egui::Ui, edit: &mut Editor, access: Option<Access>, editable: bool) {
    let group = access.is_some_and(|a| a.group);
    let owner = access.is_some_and(|a| a.own_admin(&edit.user));
    let bot = edit.user.bot_reads_messages.is_some();
    let refusal = |r: Right| {
        if !editable {
            Some(tr(
                "lng_rights_about_admin_cant_edit",
                "Вы не можете изменять права этого администратора.",
            ))
        } else if access.is_some_and(|a| a.always_enabled.has(r)) {
            Some(tr(
                "lng_rights_permission_for_all",
                "Эта возможность доступна всем участникам группы.",
            ))
        } else if access.is_none_or(|a| !a.allowed.has(r))
            || owner && !matches!(r, Right::Anonymous)
        {
            Some(tr(
                "lng_rights_permission_cant_edit",
                "Вы не можете изменить это разрешение.",
            ))
        } else {
            None
        }
    };
    let mut notice = None;
    let caption = full_row(ui, 41.);
    ui.painter_at(caption).text(
        caption.min + vec2(22., 23.),
        Align2::LEFT_CENTER,
        tr(
            "lng_rights_edit_admin_header",
            "Возможности администратора:",
        ),
        semibold(14.),
        color("windowActiveTextFg"),
    );
    let mut section_index = 0usize;
    for &(section, options) in if group { GROUP_RIGHTS } else { CHANNEL_RIGHTS } {
        if !section.is_empty() {
            let expanded = &mut edit.expanded[section_index];
            section_index += 1;
            let section = section_title(section);
            let count = options.iter().filter(|r| edit.rights.has(**r)).count();
            let allowed = options.iter().any(|r| refusal(*r).is_none());
            if toggle(
                ui,
                section,
                allowed,
                count != 0,
                Some((count, options.len(), expanded)),
            ) {
                if !allowed {
                    notice = refusal(options[0]);
                }
                for &r in options {
                    if refusal(r).is_none() {
                        edit.rights.set(r, count == 0);
                    }
                }
            }
            if !*expanded {
                continue;
            }
        }
        for &r in options {
            if matches!(r, Right::Topics) && !access.is_some_and(|a| a.forum) {
                continue;
            }
            let title = right_title(r, access, bot);
            let locked = refusal(r);
            let checked = edit.rights.has(r) || access.is_some_and(|a| a.always_enabled.has(r));
            let clicked = if section.is_empty() {
                toggle(ui, title, locked.is_none(), checked, None)
            } else {
                nested_check(ui, title, checked, locked.is_none())
            };
            if clicked {
                if let Some(text) = locked {
                    notice = Some(text);
                } else {
                    edit.rights.set(r, !checked);
                }
            }
        }
    }
    ui.add_space(6.);
    if let Some(reason) = notice {
        edit.locked_notice = Some((Instant::now(), reason));
    }
}

fn show_locked_notice(ui: &egui::Ui, edit: &mut Editor) {
    let Some((since, reason)) = edit.locked_notice else {
        return;
    };
    let timeout = Duration::from_secs(3);
    if since.elapsed() >= timeout {
        edit.locked_notice = None;
        return;
    }
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        ui.scope_id().with("admin-locked"),
    ));
    let text = painter.layout(
        reason.into(),
        FontId::proportional(13.),
        color("toastFg"),
        (ui.available_width() - 48.).max(100.),
    );
    let area = Rect::from_center_size(ui.ctx().content_rect().center(), text.size());
    painter.rect_filled(area.expand2(vec2(18., 12.)), 8., color("toastBg"));
    painter.galley(area.min, text, color("toastFg"));
    ui.ctx()
        .request_repaint_after(timeout.saturating_sub(since.elapsed()));
}

fn preview(ui: &mut egui::Ui, app: &RAyugramApp, user: &Participant, rank: &str, is_owner: bool) {
    let rect = full_row(ui, 111.);
    let painter = ui.painter_at(rect);
    appearance::paint_wallpaper(ui, &app.appearance, &app.assets.background, rect, 0.);
    let picture = Rect::from_min_size(rect.min + vec2(14., 66.), Vec2::splat(33.));
    app.request_avatar(user.id);
    widgets::avatar(ui, picture, app.avatar_for(user.id), &user.title, user.id);
    let bubble = Rect::from_min_max(rect.min + vec2(56., 10.), rect.max - vec2(16., 10.));
    let style = crate::ui::bubble::AyuBubbleSettings::new(
        app.ayu.message_bubble_radius as u8,
        app.ayu.wide_multiplier as f32,
        app.ayu.remove_message_tail,
    );
    crate::ui::chats::paint_preview_bubble(&painter, bubble, app, style);
    let ink = color(if is_owner {
        "rankOwnerFg"
    } else {
        "rankAdminFg"
    });
    let font = FontId::proportional(12.);
    let (badge, width) =
        appearance::elided_text(ui, rank, font.clone(), ink, bubble.width() * 0.44);
    let tag = Rect::from_min_size(
        bubble.right_top() + vec2(-20. - width, 8.),
        vec2(width + 10., 17.),
    );
    if !rank.is_empty() {
        painter.rect_filled(tag, 8., ink.gamma_multiply(0.16));
        painter.text(tag.center(), Align2::CENTER_CENTER, badge, font, ink);
    }
    let dark = crate::ui::name_color::is_dark();
    let name_fg = (user.is_self)
        .then(|| app.name_color.account_name_color(dark))
        .flatten()
        .or_else(|| {
            app.name_color
                .color(crate::ui::theme::avatar_color_index(user.id) as i32, dark)
        })
        .unwrap_or_else(|| color("windowActiveTextFg"));
    let (name, _) = appearance::elided_text(
        ui,
        &user.title,
        semibold(13.),
        name_fg,
        (tag.left() - bubble.left() - 17.).max(2.),
    );
    let name_rect = painter.text(
        bubble.min + vec2(11., 17.),
        Align2::LEFT_CENTER,
        name,
        semibold(13.),
        name_fg,
    );
    if let Some(peer) = &user.peer {
        crate::ui::peer_info::member_badges(ui, app, peer, name_rect, tag.left() - 4.);
    }
    let time = painter.text(
        bubble.right_bottom() - vec2(9., 4.),
        Align2::RIGHT_BOTTOM,
        Local::now().format("%-H:%M").to_string(),
        FontId::proportional(13.),
        color("msgInDateFg"),
    );
    for (i, width) in [1., 0.85, 0.65, 0.4].into_iter().enumerate() {
        let w = ((bubble.width() - 22.) * width).min(if i == 3 {
            time.left() - bubble.left() - 14.
        } else {
            bubble.width()
        });
        painter.rect_filled(
            Rect::from_min_size(
                bubble.min + vec2(11., 39. + i as f32 * 12.),
                vec2(w.max(0.), 8.),
            ),
            4.,
            color("windowFg").gamma_multiply(0.1),
        );
    }
}

pub(super) fn tag_widget(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    edit: &mut Editor,
    pending: bool,
    member_tag: bool,
) -> bool {
    let owner = edit.mode == Mode::Tag && matches!(edit.user.role, Role::Owner(_));
    let hint = if member_tag {
        "Тег участника"
    } else if owner {
        "владелец"
    } else if edit.mode == Mode::Tag && matches!(edit.user.role, Role::Member(_)) {
        "Тег"
    } else {
        "админ"
    };
    preview(
        ui,
        app,
        &edit.user,
        if !member_tag
            && edit.rank.trim().is_empty()
            && !(edit.mode == Mode::Tag && matches!(edit.user.role, Role::Member(_)))
        {
            hint
        } else {
            edit.rank.trim()
        },
        owner,
    );
    let input = full_row(ui, 54.).shrink2(vec2(24., 11.));
    let response = ui.place(
        input,
        egui::TextEdit::singleline(&mut edit.rank)
            .frame(egui::Frame::NONE)
            .font(FontId::proportional(14.))
            .hint_text(hint)
            .desired_width(input.width())
            .align(Align2::LEFT_CENTER)
            .min_size(input.size())
            .margin(egui::Margin::symmetric(2, 0))
            .interactive(!pending),
    );
    if response.changed() {
        edit.rank = clean_rank(&edit.rank);
    }
    if edit.mode == Mode::Tag && std::mem::take(&mut edit.focus) {
        response.request_focus();
    }
    let help = if member_tag {
        format!(
            "Вы можете указать тег, который будет отображаться рядом с именем {}.",
            app.display_text(
                edit.user
                    .title
                    .split_whitespace()
                    .next()
                    .unwrap_or_default()
            )
        )
    } else if edit.user.is_self {
        "Вы можете указать свою роль, должность или прозвище в группе. Тег видят все участники."
            .into()
    } else {
        format!(
            "Вы можете указать роль, должность или прозвище для {}. Тег видят все участники.",
            edit.user
                .title
                .split_whitespace()
                .next()
                .unwrap_or_default()
        )
    };
    appearance::divider_text(ui, &help);
    response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

pub(in crate::ui) mod bot;

fn admin_options(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    edit: &mut Editor,
    access: Option<Access>,
    editable: bool,
    pending: bool,
    tag: bool,
) -> bool {
    permissions(ui, edit, access, editable);
    let owner = access.is_some_and(|a| a.own_admin(&edit.user));
    if !owner {
        let about = if !editable {
            tr(
                "lng_rights_about_admin_cant_edit",
                "Вы не можете изменять права этого администратора.",
            )
        } else if edit.rights.has(Right::AddAdmins) {
            tr(
                "lng_rights_about_add_admins_yes",
                "Этот администратор сможет добавлять других администраторов с такими же или более ограниченными правами.",
            )
        } else {
            tr(
                "lng_rights_about_add_admins_no",
                "Этот администратор не сможет добавлять новых администраторов.",
            )
        };
        appearance::divider_text(ui, about);
    } else if tag {
        appearance::divider_bar(ui);
    }
    tag && tag_widget(ui, app, edit, pending, false)
}

fn rights_body(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    edit: &mut Editor,
    access: Option<Access>,
    editable: bool,
    pending: bool,
    tag: bool,
) -> (Option<Action>, bool) {
    let mut action = None;
    cover(ui, app, &edit.user);
    if !app.ayu.streamer_mode
        && let Some(actor) = edit
            .user
            .promoted_by
            .as_ref()
            .filter(|a| a.date > 0 && edit.user.exception.is_none())
    {
        let (text, date) = removed::actor_text(&edit.user, actor.date);
        let text = text.replace("{date}", &date);
        if let Some((before, after)) = text.split_once("{user}") {
            if appearance::wrapped_divider_link(ui, before, &actor.title, after) && !pending {
                action = Some(Action::Actor(actor.clone()));
            }
        } else {
            appearance::divider_text(ui, &text);
        }
    } else {
        appearance::divider_bar(ui);
    }
    let submit = admin_options(ui, app, edit, access, editable, pending, tag);
    if editable && matches!(edit.user.role, Role::Admin(_)) && !edit.user.is_self {
        ui.add_space(6.);
        if exceptions::link(ui, tr("lng_rights_dismiss_admin", "Разжаловать"), true) && !pending
        {
            action = Some(Action::Remove);
        }
    }
    (action, submit)
}

// The extra prompt in AddSpecialBoxController appears before the rights editor.
// Its affirmative button only opens the editor. The server request requires Save.
fn promotion_gate(user: &Participant, access: Access) -> Option<(&'static str, bool)> {
    if !matches!(user.role, Role::Member(_)) {
        return None;
    }
    if (user.outside || user.exception.is_some_and(|e| e.removed)) && !access.invite {
        return Some((
            tr(
                "lng_error_cant_add_admin_invite",
                "Вы не можете назначить пользователя администратором, так как у Вас нет прав на его приглашение.",
            ),
            false,
        ));
    }
    if user.exception.is_some() {
        if !access.can_restrict(user) {
            return Some((
                tr(
                    "lng_error_cant_add_admin_unban",
                    "Вы не можете назначить пользователя администратором, так как у Вас нет прав на снятие ограничений.",
                ),
                false,
            ));
        }
        return Some((
            tr(
                "lng_sure_add_admin_unremove",
                "Пользователь ограничен или удалён. Вы уверены, что хотите назначить его администратором?",
            ),
            true,
        ));
    }
    if user.outside {
        let text = if access.group {
            tr(
                "lng_sure_add_admin_invite",
                "Пользователь не состоит в этой группе. Пригласить его и назначить администратором?",
            )
        } else {
            tr(
                "lng_sure_add_admin_invite_channel",
                "Пользователь не подписан на этот канал. Пригласить его и назначить администратором?",
            )
        };
        return Some((text, true));
    }
    None
}

pub(super) fn apply_prompt(edit: &Editor, access: Option<Access>) -> Option<(&'static str, bool)> {
    if edit.mode == Mode::Rights && !edit.confirm_remove && !edit.acknowledged {
        promotion_gate(&edit.user, access?)
    } else {
        None
    }
}

pub(super) fn edit(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    edit: &mut Editor,
    access: Option<Access>,
    height: f32,
    pending: bool,
    error: Option<&str>,
) -> Option<Action> {
    if let Some((text, allowed)) = apply_prompt(edit, access) {
        return match removed::confirmation(ui, text, allowed, "ОК", pending, error) {
            Some(true) if allowed => {
                edit.acknowledged = true;
                None
            }
            Some(_) => Some(Action::Back),
            None => None,
        };
    }
    if matches!(edit.mode, Mode::Kick | Mode::Ban | Mode::Demote) || edit.confirm_remove {
        return removed::confirm(ui, app, edit, access, pending, error);
    }
    let owner = access.is_some_and(|a| a.own_admin(&edit.user));
    let editable = access.is_some_and(|a| match edit.mode {
        Mode::Tag => a.can_tag(&edit.user),
        Mode::Rights => a.can_edit(&edit.user) || owner,
        Mode::Kick | Mode::Ban | Mode::Demote => unreachable!(),
    });
    let tag = access.is_some_and(|a| a.group) && editable && !app.ayu.streamer_mode;
    let title = if edit.mode == Mode::Tag {
        "Изменение тега"
    } else if !access.is_some_and(|a| a.basic)
        && matches!(edit.user.role, Role::Admin(_) | Role::Owner(_))
    {
        tr("lng_rights_edit_admin", "Права администратора")
    } else {
        tr("lng_channel_add_admin", "Добавить администратора")
    };
    heading(ui, title);
    let (mut action, submit) = egui::ScrollArea::vertical()
        .id_salt(("admin-rights", edit.user.id, edit.mode))
        .max_height((height - HEADER - FOOTER - if error.is_some() { 54. } else { 0. }).max(60.))
        .min_scrolled_height(0.)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            if pending {
                ui.disable();
            }
            if edit.mode == Mode::Rights {
                rights_body(ui, app, edit, access, editable, pending, tag)
            } else {
                (None, tag && tag_widget(ui, app, edit, pending, false))
            }
        })
        .inner;
    if let Some(error) = error {
        message(ui, error, "attentionButtonFg");
    }
    let footer = full_row(ui, FOOTER);
    if editable && let Some(user) = edit.user.reference {
        let valid = edit.mode != Mode::Rights
            || owner
            || access.is_some_and(|a| a.can_save_rights(edit.rights));
        let (save, left) = button_at(
            ui,
            footer,
            footer.right() - 10.,
            "Сохранить",
            false,
            !pending && valid,
        );
        if button_at(ui, footer, left - 6., "Отмена", false, !pending).0 {
            action = Some(Action::Back);
        }
        if (save || submit) && !pending && valid {
            let previous = edit.user.role.clone();
            let rank = edit.rank.trim().to_owned();
            // A creator cannot grant themself rights. In a group only
            // anonymity and the displayed rank are editable.
            if owner
                && (!tag || previous.rank() == rank)
                && matches!(&previous, Role::Owner(admin) if admin.rights==edit.rights)
            {
                return Some(Action::Back);
            }
            action = Some(Action::Submit(match edit.mode {
                Mode::Kick | Mode::Ban | Mode::Demote => unreachable!(),
                Mode::Tag => Request::Rank {
                    user,
                    previous,
                    rank,
                },
                Mode::Rights => Request::Apply(Change {
                    user,
                    previous,
                    outside: edit.user.outside,
                    exception: edit.user.exception,
                    rights: Some(edit.rights),
                    rank: tag.then_some(rank),
                }),
            }));
        }
    } else if button(ui, footer, "ОК", false, !pending) {
        action = Some(Action::Back);
    }
    show_locked_notice(ui, edit);
    action
}

#[cfg(test)]
mod rights_tests;

#[cfg(test)]
mod tests {
    use super::clean_rank;
    #[test]
    fn rank_removes_whole_emoji_sequences_and_limits_utf16_units() {
        assert_eq!(clean_rank("😇тест👍🏽✅"), "тест");
        assert_eq!(clean_rank("а1234567890123456"), "а123456789012345");
        assert_eq!(clean_rank("123456789012345𐐀"), "123456789012345");
    }
}

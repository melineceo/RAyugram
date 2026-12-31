use super::*;
use crate::telegram::peer_info::title as peer_title;
use crate::ui::{peer_list_badges::Badges, settings_store};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Choice {
    Copy,
    Share,
    Qr,
    Edit,
    Revoke,
    Delete,
}

fn choices(link: &ChatInviteExported, admin_bot: bool, compact_row: bool) -> &'static [Choice] {
    use Choice::*;
    // The compact row (LinksController) and the invitation label
    // (AddPermanentLinkBlock / Controller::prepare) have different menus.
    if link.revoked {
        &[Delete]
    } else if admin_bot && !compact_row {
        &[Copy, Share, Qr]
    } else if link.permanent {
        &[Copy, Share, Qr, Revoke]
    } else {
        &[Copy, Share, Qr, Edit, Revoke]
    }
}

fn menu(ui: &mut egui::Ui, items: &[Choice]) -> Option<Choice> {
    use Choice::*;
    ui.set_width(if items == [Delete] { 156. } else { 179. });
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    for &item in items {
        let (label, masks) = match item {
            Copy => (
                tr("lng_group_invite_context_copy", "Копировать"),
                resource!("menu/copy"),
            ),
            Share => (
                tr("lng_group_invite_context_share", "Поделиться"),
                resource!("menu/share"),
            ),
            Qr => (
                tr("lng_group_invite_context_qr", "Получить QR-код"),
                resource!("menu/qr_code"),
            ),
            Edit => (
                tr("lng_group_invite_context_edit", "Изменить"),
                resource!("menu/edit"),
            ),
            Revoke => (
                tr("lng_group_invite_context_revoke", "Сбросить"),
                resource!("menu/remove"),
            ),
            Delete => (
                tr("lng_group_invite_context_delete", "Удалить"),
                resource!("menu/delete"),
            ),
        };
        let icon = assets::load_adaptive_mask(ui.ctx(), label, masks);
        let hit = menu_row_with_padding(ui, Some(&icon), label, color("windowFg"), 10.);
        if hit.clicked() || hit.secondary_clicked() {
            return Some(item);
        }
    }
    None
}
fn perform(
    ui: &egui::Ui,
    state: &mut State,
    link: &ChatInviteExported,
    choice: Choice,
    with_peer: bool,
) -> Option<Action> {
    use Choice::*;
    match choice {
        Copy => {
            ui.ctx().copy_text(link.link.clone());
            return Some(Action::Notice(
                tr(
                    "lng_group_invite_copied",
                    "Ссылка скопирована в буфер обмена.",
                )
                .into(),
            ));
        }
        Share => return Some(Action::ShareLink(link.link.clone())),
        Qr => {
            return Some(Action::InviteQr {
                link: link.link.clone(),
                with_peer,
            });
        }
        Edit => state.form = Some(Form::new(Some(link))),
        Delete => {
            state.confirm = Some((
                Request::Delete {
                    admin: state.admin.clone(),
                    link: link.link.clone(),
                },
                tr(
                    "lng_group_invite_delete_sure",
                    "Удалить эту сброшенную ссылку?",
                ),
            ))
        }
        Revoke => {
            state.confirm = Some((
                Request::Revoke {
                    admin: state.admin.clone(),
                    link: link.link.clone(),
                },
                if link.permanent {
                    tr(
                        "lng_group_invite_about_new",
                        "Прежняя ссылка перестанет действовать и будет заменена новой.",
                    )
                } else {
                    tr(
                        "lng_group_invite_revoke_about",
                        "Вы действительно хотите сбросить эту пригласительную ссылку?",
                    )
                },
            ))
        }
    }
    None
}
fn bot(state: &State) -> bool {
    matches!(&state.admin,Some(Peer::User(u))if u.is_bot())
}
pub(in crate::ui::channel_settings::group) fn link_block(
    ui: &mut egui::Ui,
    state: &mut State,
    link: &ChatInviteExported,
    hidden: bool,
) -> Option<Action> {
    let items = choices(link, bot(state), false);
    let text = if hidden {
        "••••••••••••••••••"
    } else {
        &link.link
    };
    let mut selected = None;
    let detail = state.detail.is_some();
    ui.add_space(7.);
    ui.add_enabled_ui(!hidden, |ui| {
        selected = direct::link_field(ui, text, Choice::Copy, |ui| menu(ui, items));
        ui.add_space(14.);
        if link.revoked || (!available(link) && !link.permanent) {
            let revoked = link.revoked;
            if revoked || !bot(state) {
                let r = space(ui, 36.).shrink2(vec2(22., 0.));
                let hit = ui
                    .interact(r, ui.scope_id().with("reactivate"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                let (label, ink, bg) = if revoked {
                    (
                        tr("lng_group_invite_delete", "Удалить ссылку"),
                        "attentionButtonFg",
                        "attentionButtonBgOver",
                    )
                } else {
                    (
                        tr("lng_group_invite_reactivate", "Возобновить действие"),
                        "activeButtonFg",
                        "activeButtonBg",
                    )
                };
                ui.painter().rect_filled(
                    r,
                    4.,
                    color(if hit.hovered() { "windowBgOver" } else { bg }),
                );
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    label,
                    semibold(13.),
                    color(ink),
                );
                if hit.clicked() {
                    selected = Some(if revoked {
                        Choice::Delete
                    } else {
                        Choice::Edit
                    });
                }
            }
        } else if let Some(action) = direct::buttons(ui) {
            selected = Some(match action {
                direct::Link::Copy => Choice::Copy,
                direct::Link::Share => Choice::Share,
                direct::Link::Qr => Choice::Qr,
            });
        }
    });
    ui.add_space(16.);
    if !detail && link.usage.unwrap_or_default() > 0 {
        let r = space(ui, 38.);
        let hit = ui
            .interact(r, ui.scope_id().with("invite-joined"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if hit.hovered() {
            ui.painter().rect_filled(r, 0., color("windowBgOver"));
        }
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            joined(link),
            FontId::proportional(14.),
            color("windowActiveTextFg"),
        );
        if hit.clicked() {
            return state.open_detail(link);
        }
    }
    selected.and_then(|choice| perform(ui, state, link, choice, true))
}

fn count(n: i32, key: &str, forms: [&str; 3]) -> String {
    let n = n.max(0);
    counted(key, n as usize, forms).replacen(&n.to_string(), &decimal_count(n), 1)
}
fn joined(l: &ChatInviteExported) -> String {
    let n = l.usage.unwrap_or_default();
    if n > 0 {
        count(
            n,
            "lng_group_invite_joined",
            [
                "Вступил {count} пользователь",
                "Вступили {count} пользователя",
                "Вступили {count} пользователей",
            ],
        )
    } else if let Some(limit) = l.usage_limit.filter(|n| *n > 0 && available(l)) {
        count(
            limit,
            "lng_group_invite_can_join",
            [
                "Может вступить {count} пользователь",
                "Могут вступить {count} пользователя",
                "Могут вступить {count} пользователей",
            ],
        )
    } else {
        tr("lng_group_invite_no_joined", "Никто не вступил").into()
    }
}
fn link_count(n: i32) -> String {
    count(
        n,
        "lng_group_invite_links_count",
        ["{count} ссылка", "{count} ссылки", "{count} ссылок"],
    )
}
pub(super) fn available(l: &ChatInviteExported) -> bool {
    !l.revoked
        && l.expire_date
            .is_none_or(|t| t == 0 || i64::from(t) > server_time())
        && l.usage_limit
            .is_none_or(|n| n <= 0 || l.usage.unwrap_or_default() < n)
}
fn status(l: &ChatInviteExported) -> String {
    let mut result = joined(l);
    if l.revoked {
        return result;
    }
    if !available(l) {
        return format!(
            "{result} • {}",
            tr("lng_group_invite_link_expired", "Срок действия истёк")
        );
    }
    let used = l.usage.unwrap_or_default();
    if let Some(limit) = l.usage_limit.filter(|n| used > 0 && *n > used) {
        result.push_str(", ");
        result.push_str(&count(
            limit - used,
            "lng_group_invite_remaining",
            ["Осталось {count}"; 3],
        ));
    } else if let Some(n) = l.requested.filter(|n| *n > 0) {
        if used > 0 {
            result.push_str(", ");
        } else {
            result.clear();
        }
        result.push_str(&count(
            n,
            if used == 0 {
                "lng_group_invite_requested_full"
            } else {
                "lng_group_invite_requested"
            },
            ["{count} заявка", "{count} заявки", "{count} заявок"],
        ));
    }
    if let Some(t) = l.expire_date.filter(|t| i64::from(*t) > server_time()) {
        let days = (i64::from(t) - server_time()) / 86400;
        result.push_str(" • ");
        if days > 0 {
            result.push_str(&count(
                days as i32,
                "lng_group_invite_days_left",
                [
                    "Остался {count} день",
                    "Осталось {count} дня",
                    "Осталось {count} дней",
                ],
            ));
        } else if let Some(time) = local_time(t.into()) {
            result.push_str(&time.format("%-H:%M:%S").to_string());
        }
    }
    if l.request_needed {
        result.push_str(" • ");
        result.push_str(tr("lng_group_invite_approval_required", "нужно одобрение"));
    }
    result
}

fn header(ui: &mut egui::Ui, text: &str) -> Rect {
    let r = space(ui, 40.);
    ui.painter().text(
        r.min + vec2(22., 26.),
        Align2::LEFT_CENTER,
        text,
        semibold(14.),
        color("windowActiveTextFg"),
    );
    r
}
fn row(ui: &mut egui::Ui, h: f32) -> (Rect, egui::Response) {
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    if hit.hovered() {
        ui.painter().rect_filled(r, 0., color("windowBgOver"));
    }
    (r, hit.on_hover_cursor(CursorIcon::PointingHand))
}
pub(super) fn add_row(ui: &mut egui::Ui, label: &str) -> bool {
    let (r, hit) = row(ui, 32.);
    let icon = assets::load_adaptive_mask(
        ui.ctx(),
        "info/edit/roundbtn_plus",
        resource!("info/edit/roundbtn_plus"),
    );
    paint_icon(
        ui.painter(),
        &icon,
        Rect::from_center_size(r.left_center() + vec2(31., 0.), vec2(18., 18.)),
        color("windowBgActive"),
    );
    ui.painter().text(
        r.left_center() + vec2(60., 0.),
        Align2::LEFT_CENTER,
        label,
        semibold(13.),
        color("windowActiveTextFg"),
    );
    hit.clicked()
}

fn user_row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    peer: &Peer,
    status: &str,
    small: bool,
    dots: bool,
) -> (egui::Response, Option<egui::Response>) {
    let (h, side, left, x) = if small {
        (52., 34., 16., 62.)
    } else {
        (56., 42., 16., 74.)
    };
    let (r, hit) = row(ui, h);
    let name = peer_title(peer);
    if let Some(id) = peer.id().bot_api_dialog_id()
        && ui.is_rect_visible(r)
    {
        let avatar = Rect::from_center_size(
            r.left_center() + vec2(left + side * 0.5, 0.),
            Vec2::splat(side),
        );
        super::super::super::invite::avatar(ui, app, avatar, &name, id);
        let bounds = Rect::from_min_max(
            r.min + vec2(x, if small { 6. } else { 8. }),
            r.right_center() - vec2(if dots { 48. } else { 16. }, 1.),
        );
        let flags = crate::telegram::peer_flags(peer);
        Badges::for_peer(app, id, None, Some(flags)).paint(
            ui,
            app,
            app.display_text(&name),
            bounds,
            color("windowFg"),
            hit.hovered(),
        );
        let label = ellipsize(ui, status, FontId::proportional(13.), bounds.width());
        ui.painter().text(
            r.left_center() + vec2(x, 10.),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.),
            color("windowSubTextFg"),
        );
    }
    let menu = dots.then(|| dots_hit(ui, r, &hit));
    (hit, menu)
}
fn dots_hit(ui: &egui::Ui, r: Rect, hit: &egui::Response) -> egui::Response {
    let dots = Rect::from_center_size(r.right_center() - vec2(24., 0.), Vec2::splat(32.));
    let more = ui
        .interact(dots, hit.id.with("invite-menu"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let icon = assets::load_adaptive_mask(
        ui.ctx(),
        "info/edit/dotsmini",
        resource!("info/edit/dotsmini"),
    );
    paint_icon(
        ui.painter(),
        &icon,
        Rect::from_center_size(dots.center(), Vec2::splat(20.)),
        color(if more.hovered() {
            "dialogsMenuIconFgOver"
        } else {
            "dialogsMenuIconFg"
        }),
    );
    more
}
fn icon(ui: &egui::Ui, point: egui::Pos2, l: &ChatInviteExported) {
    let start = i64::from(l.start_date.unwrap_or(l.date));
    let t = l
        .expire_date
        .map(i64::from)
        .filter(|&end| end > start)
        .map(|end| ((server_time() - start) as f32 / (end - start) as f32).clamp(0., 1.));
    let n = l
        .usage_limit
        .filter(|n| *n > 0)
        .map(|n| (l.usage.unwrap_or_default() as f32 / n as f32).clamp(0., 1.));
    let progress = t.unwrap_or(-1.).max(n.unwrap_or(-1.));
    let paid = l.subscription_pricing.is_some();
    let bg = color(if paid {
        "msgFile2Bg"
    } else if l.revoked {
        "windowSubTextFg"
    } else if progress >= 1. {
        "msgFile3Bg"
    } else if progress >= 0.75 {
        "msgFile4Bg"
    } else if progress >= 0. {
        "msgFile2Bg"
    } else {
        "msgFile1Bg"
    });
    ui.painter().circle_filled(point, 15., bg);
    if !l.revoked && (0.0..1.).contains(&progress) {
        let arc = (0..=48)
            .map(|i| {
                let a = std::f32::consts::TAU * ((1. - progress) * i as f32 / 48. - 0.25);
                point + vec2(a.cos(), a.sin()) * 18.
            })
            .collect::<Vec<_>>();
        ui.painter().add(egui::Shape::line(arc, (2., bg)));
    }
    let size = Rect::from_center_size(point, Vec2::splat(18.));
    if paid {
        settings_store::affiliate_star(ui, size);
    } else {
        let texture = if l.revoked {
            assets::load_adaptive_mask(
                ui.ctx(),
                "info/edit/links_revoked",
                resource!("info/edit/links_revoked"),
            )
        } else {
            assets::load_adaptive_mask(
                ui.ctx(),
                "info/edit/links_link",
                resource!("info/edit/links_link"),
            )
        };
        paint_icon(ui.painter(), &texture, size, color("mediaviewFileExtFg"));
    }
}
fn rows(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    state: &mut State,
    data: &Links,
    blocked: bool,
) -> Option<Action> {
    let mut visible = false;
    for l in &data.rows {
        if l.permanent && !l.revoked {
            continue;
        }
        let (r, hit) = row(ui, 52.);
        visible = ui.is_rect_visible(r);
        if !visible {
            continue;
        }
        let dots = dots_hit(ui, r, &hit);
        icon(ui, r.left_center() + vec2(31., 0.), l);
        let title = if app.ayu.streamer_mode {
            "••••••••"
        } else {
            l.title
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| l.link.trim_start_matches("https://"))
        };
        let width = (r.width() - 110.).max(10.);
        ui.painter().text(
            r.min + vec2(60., 15.),
            Align2::LEFT_CENTER,
            ellipsize(ui, title, semibold(13.), width),
            semibold(13.),
            color("windowFg"),
        );
        let text = status(l);
        ui.painter().text(
            r.min + vec2(60., 35.),
            Align2::LEFT_CENTER,
            ellipsize(ui, &text, FontId::proportional(13.), width),
            FontId::proportional(13.),
            color("windowSubTextFg"),
        );
        if !app.ayu.streamer_mode {
            let open = dots.clicked() || dots.secondary_clicked() || hit.secondary_clicked();
            let mut selected = None;
            egui::Popup::menu(&dots)
                .open_memory(open.then_some(egui::SetOpenCommand::Bool(true)))
                .at_pointer_fixed()
                .align(egui::RectAlign::RIGHT_START)
                .gap(5.)
                .frame(history_popup_frame())
                .show(|ui| {
                    selected = menu(ui, choices(l, bot(state), true));
                    if selected.is_some() {
                        ui.close();
                    }
                });
            if let Some(choice) = selected {
                return perform(ui, state, l, choice, false);
            }
            if !open && hit.clicked() {
                return state.open_detail(l);
            }
        }
        if l.expire_date.is_some() && available(l) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(1));
        }
    }
    if !blocked
        && visible
        && let Some(cursor) = &data.next
    {
        return Some(dispatch(Request::More {
            admin: state.admin.clone(),
            revoked: data.revoked,
            cursor: cursor.clone(),
        }));
    }
    None
}
pub(super) fn show(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    state: &mut State,
    data: &Manage,
    blocked: bool,
) -> Option<Action> {
    let active = state.active.clone()?;
    if let Some(user) = &state.admin {
        let (hit, _) = user_row(ui, app, user, &link_count(active.count), false, false);
        if hit.clicked() {
            return Some(Action::CommunityProfile(user.clone()));
        }
    }
    super::super::permissions::header(
        ui,
        tr("lng_create_permanent_link_title", "Постоянная ссылка"),
    );
    let primary = state
        .permanent()
        .or_else(|| {
            if state.self_list() {
                data.primary_invite.as_ref()
            } else {
                None
            }
        })
        .cloned();
    let mut action = None;
    if let Some(primary) = primary {
        action = link_block(ui, state, &primary, app.ayu.streamer_mode);
    }
    divider_bar(ui);
    let any = active.rows.iter().any(|i| !i.permanent);
    if state.self_list() {
        ui.add_space(10.);
        if add_row(ui, tr("lng_group_invite_add", "Создать новую ссылку")) {
            state.form = Some(Form::new(None));
        }
    } else if any {
        header(
            ui,
            tr("lng_group_invite_other_list", "Ссылки этого администратора"),
        );
    }
    if any {
        ui.add_space(4.);
        if let Some(a) = rows(
            ui,
            app,
            state,
            &active,
            blocked || state.editing() || action.is_some(),
        ) {
            action = Some(a);
        }
    } else if state.self_list() {
        ui.add_space(10.);
        divider_text(
            ui,
            tr(
                "lng_group_invite_add_about",
                "Вы можете ограничить срок действия ссылки или число вступлений.",
            ),
        );
    } else {
        ui.add_space(10.);
    }
    let admins = !state.admins.is_empty();
    if admins {
        if any {
            divider_bar(ui);
        }
        header(
            ui,
            tr(
                "lng_group_invite_other_title",
                "Ссылки других администраторов",
            ),
        );
        ui.add_space(4.);
        for admin in &state.admins {
            let (hit, _) = user_row(ui, app, &admin.peer, &link_count(admin.count), true, false);
            if hit.clicked() {
                return Some(state.open_admin(admin.peer.clone()));
            }
        }
        ui.add_space(6.);
    }
    if let Some(revoked) = state.revoked.clone().filter(|list| !list.rows.is_empty()) {
        if admins || any {
            divider_bar(ui);
        }
        let r = header(
            ui,
            tr("lng_group_invite_revoked_title", "Сброшенные ссылки"),
        );
        let remove = tr("lng_group_invite_context_delete_all", "Удалить все");
        let bounds = ui.painter().text(
            r.right_top() + vec2(-22., 26.),
            Align2::RIGHT_CENTER,
            remove,
            FontId::proportional(13.),
            color("windowActiveTextFg"),
        );
        if ui
            .interact(bounds, ui.scope_id().with("delete-revoked"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked()
        {
            state.confirm = Some((
                Request::DeleteAll(state.admin.clone()),
                tr(
                    "lng_group_invite_delete_all_sure",
                    "Удалить все сброшенные ссылки? Это действие нельзя отменить.",
                ),
            ));
        }
        ui.add_space(4.);
        if let Some(a) = rows(
            ui,
            app,
            state,
            &revoked,
            blocked || state.editing() || action.is_some(),
        ) {
            action = Some(a);
        }
        ui.add_space(6.);
    }
    action
}

fn stamp(t: i32) -> String {
    local_time(i64::from(t))
        .map(|d| d.format("%d.%m.%Y в %-H:%M").to_string())
        .unwrap_or_default()
}
fn creator(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    state: &State,
    link: &ChatInviteExported,
) -> Option<Action> {
    let peer = state
        .admin
        .as_ref()
        .or_else(|| state.active.as_ref()?.owner.as_ref())
        .or_else(|| state.revoked.as_ref()?.owner.as_ref())
        .filter(|p| p.id().bare_id_unchecked() == link.admin_id);
    if let Some(peer) = peer {
        let (hit, _) = user_row(ui, app, peer, &stamp(link.date), false, false);
        return hit
            .clicked()
            .then(|| Action::CommunityProfile(peer.clone()));
    }
    // EditPeerTypeBox can show the permanent link before any list is loaded.
    let id = link.admin_id;
    let chat = app
        .chats
        .iter()
        .chain(&app.archived_chats)
        .find(|c| c.id == id);
    let name = if id == app.account.id {
        &app.account.name
    } else {
        &chat?.title
    };
    let (r, hit) = row(ui, 56.);
    super::super::super::invite::avatar(
        ui,
        app,
        Rect::from_center_size(r.left_center() + vec2(37., 0.), Vec2::splat(42.)),
        name,
        id,
    );
    Badges::for_peer(app, id, chat, None).paint(
        ui,
        app,
        app.display_text(name),
        Rect::from_min_max(r.min + vec2(74., 8.), r.right_center() - vec2(16., 1.)),
        color("windowFg"),
        hit.hovered(),
    );
    ui.painter().text(
        r.left_center() + vec2(74., 10.),
        Align2::LEFT_CENTER,
        stamp(link.date),
        FontId::proportional(13.),
        color("windowSubTextFg"),
    );
    hit.clicked().then_some(Action::InviteAuthor(id))
}
fn review(hit: &egui::Response, dots: &egui::Response, broadcast: bool) -> Option<bool> {
    let mut result = None;
    let open = hit.secondary_clicked() || dots.clicked() || dots.secondary_clicked();
    egui::Popup::menu(dots)
        .open_memory(open.then_some(egui::SetOpenCommand::Bool(true)))
        .at_pointer_fixed()
        .align(egui::RectAlign::RIGHT_START)
        .gap(5.)
        .frame(history_popup_frame())
        .show(|ui| {
            ui.set_width(209.);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let add = if broadcast {
                tr("lng_group_requests_add_channel", "Добавить в канал")
            } else {
                tr("lng_group_requests_add", "Добавить в группу")
            };
            for (value, label, masks) in [
                (true, add, resource!("menu/invite")),
                (
                    false,
                    tr("lng_group_requests_dismiss", "Отклонить"),
                    resource!("menu/remove"),
                ),
            ] {
                let icon = assets::load_adaptive_mask(ui.ctx(), label, masks);
                let item = menu_row_with_padding(ui, Some(&icon), label, color("windowFg"), 10.);
                if item.clicked() || item.secondary_clicked() {
                    result = Some(value);
                    ui.close();
                }
            }
        });
    result
}
fn importer_status(person: &Use, paid: bool, requested: bool) -> String {
    if !requested && person.via_folder {
        return tr(
            "lng_group_invite_joined_via_filter",
            "вступил по ссылке на папку",
        )
        .into();
    }
    if paid {
        return tr("lng_group_invite_joined_status", "вступил {date}")
            .replace("{date}", &stamp(person.date));
    }
    if requested {
        return crate::ui::peer_info::join_requests::status(person.date);
    }
    use crate::telegram::profile;
    if let Peer::User(user) = &person.peer {
        if user.is_bot() {
            return "бот".into();
        }
        if let Some((text, _)) =
            profile::presence_text(&profile::presence_from_raw(user.status()), Local::now())
        {
            return text;
        }
    }
    "был(а) давно".into()
}
fn usage(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    state: &mut State,
    invite: &ChatInviteExported,
    requested: bool,
    broadcast: bool,
    blocked: bool,
) -> Option<Action> {
    let group = &state.usage[usize::from(requested)];
    let mut visible = ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, Vec2::splat(1.)));
    let paid = invite.subscription_pricing.is_some();
    for person in &group.rows {
        let status = importer_status(person, paid, requested);
        let (hit, dots) = user_row(ui, app, &person.peer, &status, false, requested && !paid);
        visible = ui.is_rect_visible(hit.rect);
        if let Some(dots) = dots
            && let Some(approve) = review(&hit, &dots, broadcast)
        {
            return Some(dispatch(Request::Review {
                user: person.peer.clone(),
                approve,
            }));
        }
        if hit.clicked() {
            if paid {
                state.subscriber = Some(person.clone());
            } else {
                return Some(Action::CommunityProfile(person.peer.clone()));
            }
        }
    }
    if !blocked && (!group.loaded || (visible && group.more)) {
        return Some(dispatch(Request::Usage {
            link: invite.link.clone(),
            requested,
            offset: group.rows.last().cloned(),
        }));
    }
    None
}
fn price(invite: &ChatInviteExported) -> Option<i64> {
    invite
        .subscription_pricing
        .as_ref()
        .map(|e::StarsSubscriptionPricing::Pricing(p)| p.amount)
}
fn usd(value: i64, charge: Charge) -> String {
    let cents = (i128::from(value) * i128::from(charge.withdraw_x1000) + 500) / 1000;
    format!("$ {}.{:02}", cents / 100, cents % 100)
}
fn revenue(ui: &mut egui::Ui, link: &ChatInviteExported, charge: Charge, amount: i64) {
    header(
        ui,
        tr(
            "lng_group_invite_subscription_info_subtitle",
            "Плата за подписку",
        ),
    );
    let r = space(ui, 56.);
    let center = r.left_center() + vec2(37., 0.);
    ui.painter().circle_filled(center, 21., color("msgFile2Bg"));
    let pic = assets::load_svg_mask(
        ui.ctx(),
        "links-subscription",
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/.upstream/AyuGramDesktop/Telegram/Resources/icons/info/edit/links_subscription.svg"
        )),
        32,
    );
    paint_icon(
        ui.painter(),
        &pic,
        Rect::from_center_size(center, Vec2::splat(32.)),
        color("historyPeerUserpicFg"),
    );
    let n = link.usage.unwrap_or_default();
    let text = if n > 0 {
        tr(
            "lng_group_invite_subscription_info_title",
            "{emoji} {price} в месяц {multiplier} {total}",
        )
    } else {
        tr(
            "lng_group_invite_subscription_info_title_none",
            "{emoji} {price} в месяц",
        )
    };
    let text = text
        .replace("{emoji}", "")
        .replace("{price}", &amount.to_string())
        .replace("{multiplier}", "×")
        .replace("{total}", &n.to_string());
    let status = if n == 0 {
        tr("lng_group_invite_no_joined", "Никто не вступил").into()
    } else if charge.withdraw_x1000 > 0 {
        tr(
            "lng_group_invite_subscription_info_about",
            "Вы получите около {total} в месяц",
        )
        .replace("{total}", &usd(amount.saturating_mul(i64::from(n)), charge))
    } else {
        String::new()
    };
    settings_store::affiliate_star(
        ui,
        Rect::from_center_size(r.left_center() + vec2(83., -10.), Vec2::splat(17.)),
    );
    ui.painter().text(
        r.left_center() + vec2(94., -10.),
        Align2::LEFT_CENTER,
        text.trim_start(),
        semibold(13.),
        color("windowFg"),
    );
    ui.painter().text(
        r.left_center() + vec2(74., 10.),
        Align2::LEFT_CENTER,
        status,
        FontId::proportional(13.),
        color("windowSubTextFg"),
    );
}

pub(super) fn subscriber(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    user: &Use,
    data: &Manage,
    link: &ChatInviteExported,
) -> (bool, Option<Action>) {
    let mut action = None;
    let amount = price(link).unwrap_or_default();
    ui.add_space(24.);
    let avatar = space(ui, 80.);
    if let Some(id) = data.peer.id.bot_api_dialog_id() {
        super::super::super::invite::avatar(
            ui,
            app,
            Rect::from_center_size(avatar.center(), Vec2::splat(80.)),
            &data.title,
            id,
        );
    }
    ui.add_space(16.);
    for (text, font, ink, h) in [
        (
            tr("lng_credits_box_subscription_title", "Подписка").into(),
            semibold(16.),
            "windowFg",
            32.,
        ),
        (
            tr(
                "lng_credits_subscription_subtitle",
                "{emoji} {cost} в месяц",
            )
            .replace("{emoji}", "⭐")
            .replace("{cost}", &amount.to_string()),
            FontId::proportional(14.),
            "windowFg",
            22.,
        ),
        (
            tr("lng_credits_subscriber_subtitle", "около {total} в месяц")
                .replace("{total}", &usd(amount, data.charge)),
            FontId::proportional(13.),
            "windowSubTextFg",
            20.,
        ),
    ] {
        let r = space(ui, h);
        ui.painter()
            .text(r.center(), Align2::CENTER_CENTER, text, font, color(ink));
    }
    ui.add_space(16.);
    let bounds = space(ui, 84.).shrink2(vec2(20., 0.));
    let date = stamp(user.date);
    let user_name = peer_title(&user.peer);
    let mut x = bounds.left() + 10.;
    for (index, label) in [
        tr("lng_group_invite_joined_row_subscriber", "Подписчик"),
        tr("lng_group_invite_joined_row_date", "Дата подписки"),
    ]
    .iter()
    .enumerate()
    {
        let left = bounds.min + vec2(10., 21. + index as f32 * 42.);
        let rect = ui.painter().text(
            left,
            Align2::LEFT_CENTER,
            *label,
            FontId::proportional(13.),
            color("windowSubTextFg"),
        );
        x = x.max(rect.right() + 20.);
    }
    for (index, text) in [app.display_text(&user_name), &date].iter().enumerate() {
        let left = egui::pos2(x, bounds.top() + 21. + index as f32 * 42.);
        let label = ellipsize(
            ui,
            text,
            FontId::proportional(13.),
            (bounds.right() - x - 10.).max(1.),
        );
        let rect = ui.painter().text(
            left,
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.),
            color(if index == 0 {
                "windowActiveTextFg"
            } else {
                "windowFg"
            }),
        );
        if index == 0
            && ui
                .interact(
                    rect,
                    ui.scope_id().with("subscriber-profile"),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
        {
            action = Some(Action::CommunityProfile(user.peer.clone()));
        }
    }
    let stroke = egui::Stroke::new(1., color("boxDividerBg"));
    ui.painter()
        .rect_stroke(bounds, 6., stroke, egui::StrokeKind::Inside);
    ui.painter()
        .hline(bounds.x_range(), bounds.center().y, stroke);
    ui.painter().vline(x - 10., bounds.y_range(), stroke);
    ui.add_space(16.);
    let text = tr(
        "lng_credits_box_out_about",
        "Ознакомьтесь с {link} для звёзд.",
    );
    let (before, after) = text.split_once("{link}").unwrap_or((text, ""));
    if crate::ui::appearance::divider_text_with_inline_link(
        ui,
        before,
        tr("lng_payments_terms_link", "условиями использования"),
        after,
    ) {
        ui.ctx()
            .open_url(egui::OpenUrl::new_tab("https://telegram.org/tos/stars"));
    }
    let bar = space(ui, 54.);
    (
        modal_footer_button(ui, bar, bar.right() - 10., tr("lng_box_ok", "ОК"), true).0,
        action,
    )
}

pub(super) fn detail(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    state: &mut State,
    invite: &ChatInviteExported,
    broadcast: bool,
    charge: Option<Charge>,
    blocked: bool,
) -> Option<Action> {
    let mut action = link_block(ui, state, invite, app.ayu.streamer_mode);
    let expires = invite.expire_date.filter(|t| *t > 0);
    let over = expires.is_some_and(|t| i64::from(t) <= server_time());
    let used = invite.usage.unwrap_or_default();
    let limit = invite.usage_limit.unwrap_or_default();
    if invite.revoked {
        divider_bar(ui);
    } else if over {
        divider_text(
            ui,
            tr(
                "lng_group_invite_expired_about",
                "Срок действия этой ссылки истёк.",
            ),
        );
    } else if limit > 0 && used >= limit {
        divider_text(
            ui,
            tr(
                "lng_group_invite_used_about",
                "Лимит вступлений по этой ссылке исчерпан.",
            ),
        );
    } else if let Some(t) = expires {
        divider_text(
            ui,
            &tr(
                "lng_group_invite_expires_at",
                "Эта ссылка действует до {when}.",
            )
            .replace("{when}", &stamp(t)),
        );
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(
                (i64::from(t) - server_time()).max(1) as u64,
            ));
    } else {
        divider_bar(ui);
    }
    if let (Some(amount), Some(charge)) = (price(invite), charge) {
        revenue(ui, invite, charge, amount);
    }
    header(ui, tr("lng_group_invite_created_by", "Ссылку создал"));
    if let Some(a) = creator(ui, app, state, invite) {
        action = Some(a);
    }
    ui.add_space(6.);
    let count_requests = invite.requested.unwrap_or_default();
    let blocked = blocked || state.editing();
    if count_requests > 0 {
        divider_bar(ui);
        header(
            ui,
            &count(
                count_requests,
                "lng_group_invite_requested_full",
                ["{count} заявка", "{count} заявки", "{count} заявок"],
            ),
        );
        if let Some(a) = usage(
            ui,
            app,
            state,
            invite,
            true,
            broadcast,
            blocked || action.is_some(),
        ) {
            action = Some(a);
        }
        ui.add_space(6.);
    }
    if !invite.revoked && (used > 0 || (!over && limit > 0)) {
        divider_bar(ui);
        let text = if used > 0 {
            joined(invite)
        } else {
            tr("lng_group_invite_no_joined", "Никто не вступил").to_owned()
        };
        let r = header(ui, &text);
        if used == 0 {
            divider_text(
                ui,
                &count(
                    limit,
                    "lng_group_invite_can_join_via_link",
                    [
                        "По этой ссылке может вступить {count} человек.",
                        "По этой ссылке могут вступить {count} человека.",
                        "По этой ссылке могут вступить {count} человек.",
                    ],
                ),
            );
        } else if limit > 0 {
            let left = (limit - used).max(0);
            ui.painter().text(
                r.right_top() + vec2(-22., 26.),
                Align2::RIGHT_CENTER,
                count(left, "lng_group_invite_remaining", ["Осталось {count}"; 3]),
                FontId::proportional(13.),
                color(if left == 0 {
                    "attentionButtonFg"
                } else {
                    "windowSubTextFg"
                }),
            );
        }
    }
    if used > 0 {
        if let Some(a) = usage(
            ui,
            app,
            state,
            invite,
            false,
            broadcast,
            blocked || action.is_some(),
        ) {
            action = Some(a);
        }
        ui.add_space(6.);
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invite_label_respects_admin_type_and_uses_different_compact_row_menu() {
        use Choice::*;
        let mut l = sample_link(true);
        assert_eq!(choices(&l, false, false), [Copy, Share, Qr, Revoke]);
        assert_eq!(choices(&l, true, false), [Copy, Share, Qr]);
        l.permanent = false;
        assert_eq!(choices(&l, true, false), [Copy, Share, Qr]);
        assert_eq!(choices(&l, true, true), [Copy, Share, Qr, Edit, Revoke]);
        assert_eq!(choices(&l, false, false), [Copy, Share, Qr, Edit, Revoke]);
        l.revoked = true;
        assert_eq!(choices(&l, false, true), [Delete]);
        assert_eq!(choices(&l, true, false), [Delete]);
    }
    #[test]
    fn invite_status_checks_used_count_limit_and_expiration() {
        let mut l = sample_link(false);
        assert!(available(&l));
        l.expire_date = Some(0);
        l.usage_limit = Some(5);
        l.usage = Some(4);
        assert!(available(&l));
        assert!(status(&l).contains('1'));
        l.usage = Some(5);
        assert!(!available(&l));
        l.usage = None;
        l.expire_date = Some(server_time() as i32 - 1);
        assert!(!available(&l));
        l.expire_date = None;
        l.revoked = true;
        assert!(!available(&l));
        assert_eq!(status(&l), joined(&l));
    }
}

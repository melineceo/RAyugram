//! EditPeerTypeBox. Choosing a type only updates the parent editor's draft.
//! A username check never serializes a write or locks the whole modal.
use super::super::{Manage, Page as SettingsPage, ToolPage, modal_footer_button};
use super::*;
use crate::telegram::settings_security::labels::{counted, tr};
use eframe::egui::{CursorIcon, pos2, vec2};
use grammers_session::types::PeerKind;
use std::time::{Duration, Instant};

const CHECK_DELAY: Duration = Duration::from_millis(200);
#[derive(Default, PartialEq, Debug)]
enum Availability {
    #[default]
    Unchanged,
    Checking,
    Good,
    Bad(&'static str),
    ForSale,
    Failed(String),
}
#[derive(Default)]
pub(in crate::ui::channel_settings) struct Username {
    when: Option<Instant>,
    pending: Option<u64>,
    checked: String,
    edits: crate::ui::appearance::input_menu::History,
    status: Availability,
    focus: bool,
    requested_link: bool,
    copied: Option<Instant>,
    pub(super) toggle: Option<(String, bool)>,
}

impl Username {
    fn changed(&mut self, value: &str, current: &str, now: Instant) {
        let name = value.trim();
        self.when = None;
        self.pending = None;
        self.checked = name.into();
        self.status = if name.is_empty() || name == current {
            Availability::Unchanged
        } else if !name.bytes().all(|b| b == b'_' || b.is_ascii_alphanumeric()) {
            Availability::Bad(tr(
                "lng_create_channel_link_bad_symbols",
                "Используйте латиницу, цифры и подчёркивание.",
            ))
        } else if name.len() < 5 {
            Availability::Bad(tr(
                "lng_create_channel_link_too_short",
                "Слишком короткая ссылка",
            ))
        } else {
            self.when = Some(now + CHECK_DELAY);
            Availability::Checking
        };
    }
    fn ready(&self, current: &Manage, draft: &Manage) -> bool {
        let name = draft.public_name.trim();
        if name.is_empty() {
            return draft.usernames.has_other();
        }
        name == current.public_name || (self.status == Availability::Good && name == self.checked)
    }
    fn request(&mut self, ctx: &egui::Context, now: Instant) -> Option<Action> {
        let at = self.when?;
        if at > now {
            ctx.request_repaint_after(at - now);
            return None;
        }
        self.when = None;
        Some(Action::Request(Request::CheckUsername(
            self.checked.clone(),
        )))
    }
    pub(in crate::ui::channel_settings) fn started(&mut self, token: u64, name: &str) {
        if self.checked == name && self.status == Availability::Checking {
            self.pending = Some(token);
        }
    }
    pub(in crate::ui::channel_settings) fn failed(&mut self, error: &str) {
        self.pending = None;
        self.status = Availability::Failed(error.into());
    }
    pub(in crate::ui::channel_settings) fn receive(
        &mut self,
        token: u64,
        result: &Result<ToolPage, String>,
    ) -> bool {
        if self.pending != Some(token) {
            return false;
        }
        self.pending = None;
        let occupied = tr(
            "lng_create_channel_link_occupied",
            "К сожалению, эта ссылка уже занята",
        );
        self.status = match result {
            Ok(ToolPage::Settings(SettingsPage::Username(true))) => Availability::Good,
            Ok(ToolPage::Settings(SettingsPage::Username(false))) => Availability::Bad(occupied),
            Err(reason) if reason.contains("USERNAME_OCCUPIED") => Availability::Bad(occupied),
            Err(reason) if reason.contains("USERNAME_INVALID") => {
                Availability::Bad(tr("lng_create_channel_link_invalid", "Недопустимая ссылка"))
            }
            Err(reason) if reason.contains("USERNAME_PURCHASE_AVAILABLE") => Availability::ForSale,
            Err(reason) if reason.contains("CHANNELS_ADMIN_PUBLIC_TOO_MUCH") => {
                Availability::Bad("Достигнут лимит публичных ссылок.")
            }
            Err(reason) if reason.contains("CHANNEL_PUBLIC_GROUP_NA") => {
                Availability::Bad("Создание публичных групп недоступно.")
            }
            Err(reason) => Availability::Failed(reason.clone()),
            _ => return false,
        };
        true
    }
}
fn space(ui: &mut egui::Ui, h: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover())
        .0
}

pub(super) fn choice(
    ui: &mut egui::Ui,
    title: &str,
    about: &str,
    selected: bool,
    enabled: bool,
) -> bool {
    let note = ui.painter().layout(
        about.into(),
        FontId::proportional(13.),
        color("windowSubTextFg"),
        (ui.available_width() - 113.).max(50.),
    );
    let row = space(ui, 22. + note.size().y + 16.);
    let area = Rect::from_min_max(row.min + vec2(15., -8.), row.right_top() + vec2(-22., 30.));
    let id = ui.scope_id().with(("privacy", title));
    let hit = ui.interact(
        area,
        id,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    controls::paint_radio(ui, id, row.min + vec2(34., 11.), selected);
    ui.painter().text(
        row.min + vec2(57., 11.),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(14.),
        color(if enabled {
            "windowFg"
        } else {
            "windowSubTextFg"
        }),
    );
    ui.painter()
        .galley(row.min + vec2(57., 22.), note, color("windowSubTextFg"));
    enabled && hit.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
fn heading(ui: &mut egui::Ui, text: &str) {
    let rect = space(ui, 43.);
    ui.painter().text(
        rect.min + vec2(22., 23.),
        Align2::LEFT_CENTER,
        text,
        semibold(14.),
        color("windowActiveTextFg"),
    );
}
pub(in crate::ui) fn toggle(ui: &mut egui::Ui, text: &str, on: &mut bool) {
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::click());
    let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
    if hit.hovered() {
        ui.painter().rect_filled(r, 0., color("windowBgOver"));
    }
    if hit.clicked() {
        *on = !*on;
    }
    ui.painter().text(
        r.left_center() + vec2(22., 0.),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(13.),
        color("windowFg"),
    );
    controls::paint_toggle(
        ui,
        hit.id,
        Rect::from_center_size(r.right_center() - vec2(36., 0.), vec2(32., 18.)),
        *on,
        color("windowBgActive"),
        color(if hit.hovered() {
            "menuIconFgOver"
        } else {
            "menuIconFg"
        }),
    );
}

fn edit(
    ui: &mut egui::Ui,
    original: &Manage,
    draft: &mut Manage,
    check: &mut Username,
) -> Option<Action> {
    heading(ui, tr("lng_create_group_link", "Ссылка"));
    let row = space(ui, 54.);
    let at = row.min + vec2(22., 14.);
    let font = FontId::proportional(14.);
    let prefix = ui.painter().text(
        at - vec2(0., 2.),
        Align2::LEFT_CENTER,
        "t.me/",
        font.clone(),
        color("windowSubTextFg"),
    );
    let field = Rect::from_min_max(
        pos2(prefix.right(), at.y - 11.),
        pos2(row.right() - 22., at.y + 11.),
    );
    let mut input = ui.new_child(egui::UiBuilder::new().max_rect(field).layout(
        egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
    ));
    let output = egui::TextEdit::singleline(&mut draft.public_name)
        .id(ui.scope_id().with("channel-username"))
        .char_limit(32)
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .font(font)
        .desired_width(field.width())
        .show(&mut input);
    let response = &output.response;
    if !check.focus {
        response.request_focus();
        check.focus = true;
    }
    let menu = check.edits.field(response, &mut draft.public_name, 32, false);
    if menu || response.changed() {
        check.changed(&draft.public_name, &original.public_name, Instant::now());
    }
    let bad = matches!(check.status, Availability::Bad(_) | Availability::Failed(_));
    let active = response.has_focus() || bad;
    ui.painter().hline(
        at.x..=field.right(),
        at.y + 15.,
        (
            if active { 2. } else { 1. },
            color(if bad {
                "attentionButtonFg"
            } else if active {
                "windowActiveTextFg"
            } else {
                "shadowFg"
            }),
        ),
    );
    let label = match &check.status {
        Availability::Checking => Some((
            tr("lng_create_channel_link_pending", "Проверка имени…"),
            "windowSubTextFg",
        )),
        Availability::Good => Some((
            tr("lng_create_channel_link_available", "Ссылка свободна"),
            "boxTextFgGood",
        )),
        Availability::Failed(text) => Some((text.as_str(), "attentionButtonFg")),
        Availability::Bad(text) => Some((*text, "attentionButtonFg")),
        Availability::ForSale => Some((
            "Ссылка доступна для покупки на Fragment",
            "windowActiveTextFg",
        )),
        Availability::Unchanged => None,
    };
    if let Some((text, key)) = label {
        let label = ui.painter().layout(
            text.into(),
            FontId::proportional(13.),
            color(key),
            field.right() - at.x,
        );
        let r = Rect::from_min_size(pos2(at.x, at.y + 19.), label.size());
        ui.painter().galley(r.min, label, color(key));
        if r.bottom() > row.bottom() {
            ui.add_space(r.bottom() - row.bottom() + 3.);
        }
        if check.status == Availability::ForSale
            && ui
                .interact(r, response.id.with("fragment"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
        {
            ui.ctx().open_url(egui::OpenUrl::new_tab(format!(
                "https://fragment.com/username/{}",
                check.checked.to_ascii_lowercase()
            )));
        }
    }
    hint(
        ui,
        tr(
            "lng_create_channel_link_about",
            "Можно использовать латиницу (a-z), цифры (0-9) и подчёркивание. Минимальная длина — 5 символов.",
        ),
    );
    use crate::ui::peer_info::public_links::{Click, rows};
    let names = &mut draft.usernames.names;
    if names.iter().any(|n| !n.editable) {
        match rows(ui, names, &mut check.copied, true) {
            Some(Click::Edit) => {
                response.request_focus();
                ui.scroll_to_rect(row, Some(egui::Align::Center));
            }
            Some(Click::Toggle(name, show)) => {
                check.toggle = Some((name, show));
                ui.ctx().request_repaint();
                return None;
            }
            None => {}
        }
    }
    check.request(ui.ctx(), Instant::now())
}

fn requests_section(kind: PeerKind, broadcast: bool, public: bool) -> bool {
    kind == PeerKind::Channel && (!broadcast || !public)
}

fn content(
    ui: &mut egui::Ui,
    original: &Manage,
    draft: &mut Manage,
    state: &mut Panel,
    hidden: bool,
) -> Option<Action> {
    let group = !draft.broadcast;
    let public = if group {
        (
            tr("lng_create_public_group_title", "Публичная группа"),
            tr(
                "lng_create_public_group_about",
                "Все могут найти группу через поиск и вступить в неё, история чата доступна всем.",
            ),
        )
    } else {
        (
            tr("lng_create_public_channel_title", "Публичный канал"),
            tr(
                "lng_create_public_channel_about",
                "Все могут найти канал через поиск и подписаться.",
            ),
        )
    };
    let private = if group {
        (
            tr("lng_create_private_group_title", "Частная группа"),
            tr(
                "lng_create_private_group_about",
                "Вступить в группу можно только по приглашению или пригласительной ссылке.",
            ),
        )
    } else {
        (
            tr("lng_create_private_channel_title", "Частный канал"),
            tr(
                "lng_create_private_channel_about",
                "Подписаться можно только по ссылке-приглашению.",
            ),
        )
    };
    ui.add_space(15.);
    let a = choice(ui, public.0, public.1, state.public, true);
    let b = choice(ui, private.0, private.1, !state.public, true);
    if a && !state.public || b && state.public {
        state.public = a;
        state.username.focus = false;
        state.username.changed(
            if a { &draft.public_name } else { "" },
            &original.public_name,
            Instant::now(),
        );
    }
    divider(ui);
    let mut action = None;
    if state.public {
        action = edit(ui, original, draft, &mut state.username);
    } else {
        heading(
            ui,
            tr("lng_create_permanent_link_title", "Пригласительная ссылка"),
        );
        if let Some(invite) = state
            .links
            .permanent()
            .or(draft.primary_invite.as_ref())
            .cloned()
        {
            action = invite_links::link_block(ui, &mut state.links, &invite, hidden);
        } else if !state.username.requested_link {
            state.username.requested_link = true;
            action = Some(group_request(Edit::InviteLinks(
                crate::telegram::group_admin::invite_links::Request::Load(None),
            )));
        } else {
            let area = space(ui, 38.);
            let r = ui
                .interact(area, ui.scope_id().with("reload-link"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            ui.painter().text(
                area.center(),
                Align2::CENTER_CENTER,
                "Загрузить ссылку",
                semibold(13.),
                color("windowActiveTextFg"),
            );
            if r.clicked() {
                state.username.requested_link = false;
            }
        }
        ui.add_space(8.);
        hint(
            ui,
            if group {
                tr(
                    "lng_group_invite_about_permanent_group",
                    "Любой пользователь Telegram сможет вступить в группу, перейдя по этой ссылке.",
                )
            } else {
                tr(
                    "lng_group_invite_about_permanent_channel",
                    "Любой пользователь Telegram сможет подписаться на канал, перейдя по этой ссылке.",
                )
            },
        );
    }
    if requests_section(draft.peer.id.kind(), draft.broadcast, state.public) {
        if let Some(only) = &mut draft.join_to_write {
            heading(
                ui,
                tr(
                    "lng_manage_peer_send_title",
                    "Кто может отправлять сообщения",
                ),
            );
            toggle(
                ui,
                tr("lng_manage_peer_send_only_members", "Только участники"),
                only,
            );
        } else {
            ui.add_space(8.);
        }
        if draft.join_to_write != Some(false) {
            toggle(
                ui,
                if group {
                    tr(
                        "lng_manage_peer_send_approve_members",
                        "Заявки на вступление",
                    )
                } else {
                    tr(
                        "lng_manage_peer_send_approve_subscribers",
                        "Заявки на вступление",
                    )
                },
                &mut draft.join_request,
            );
        }
        ui.add_space(8.);
        hint(
            ui,
            if draft.join_to_write == Some(false) {
                tr(
                    "lng_manage_peer_send_only_members_about",
                    "Пользователи смогут отправлять сообщения, не вступая в группу.",
                )
            } else if group {
                tr(
                    "lng_manage_peer_send_approve_members_about",
                    "Новые участники смогут вступить в группу только после одобрения заявки администратором.",
                )
            } else {
                tr(
                    "lng_manage_peer_send_approve_members_about_channel",
                    "Новые подписчики смогут подписаться на канал только после одобрения заявки администратором.",
                )
            },
        );
    }
    heading(
        ui,
        tr("lng_manage_peer_no_forwards_title", "Сохранение контента"),
    );
    toggle(
        ui,
        tr("lng_manage_peer_no_forwards", "Запретить копирование"),
        &mut draft.protected,
    );
    ui.add_space(8.);
    hint(
        ui,
        if group {
            tr(
                "lng_manage_peer_no_forwards_about",
                "Участники не смогут копировать, сохранять или пересылать материалы из группы.",
            )
        } else {
            tr(
                "lng_manage_peer_no_forwards_about_channel",
                "Подписчики не смогут копировать, сохранять или пересылать материалы из канала.",
            )
        },
    );
    action
}

fn active_links(settings: &Manage) -> usize {
    settings
        .all_invites
        .or_else(|| settings.group.as_ref()?.invite_count)
        .unwrap_or_default()
        .max(0) as usize
}
fn confirmation(ui: &mut egui::Ui, original: &Manage, new: &mut Manage) -> Option<Action> {
    let key = match (new.broadcast, new.join_request) {
        (true, true) => "lng_manage_peer_request_apply_enable_channel",
        (true, false) => "lng_manage_peer_request_apply_disable_channel",
        (false, true) => "lng_manage_peer_request_apply_enable_group",
        (false, false) => "lng_manage_peer_request_apply_disable_group",
    };
    let text = counted(
        key,
        active_links(original),
        [
            "Применить эту настройку к **{count}** действующей пригласительной ссылке?",
            "Применить эту настройку к **{count}** действующим пригласительным ссылкам?",
            "Применить эту настройку к **{count}** действующим пригласительным ссылкам?",
        ],
    );
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = (ui.available_width() - 48.).max(1.);
    for (i, part) in text.split("**").enumerate() {
        job.append(
            part,
            0.,
            egui::TextFormat {
                font_id: if i % 2 == 1 {
                    semibold(14.)
                } else {
                    FontId::proportional(14.)
                },
                color: color("boxTextFg"),
                line_height: Some(22.),
                ..Default::default()
            },
        );
    }
    let g = ui.painter().layout_job(job);
    let row = space(ui, 8. + g.size().y);
    ui.painter()
        .galley(row.min + vec2(24., 0.), g, color("boxTextFg"));
    let bar = space(ui, 54.);
    let (yes, next) = modal_footer_button(
        ui,
        bar,
        bar.right() - 10.,
        tr("lng_manage_peer_request_apply_confirm", "Применить"),
        true,
    );
    let (no, _) = modal_footer_button(
        ui,
        bar,
        next - 6.,
        tr("lng_manage_peer_request_apply_skip", "Не применять"),
        true,
    );
    if yes || no {
        new.apply_join_request_to_invites = yes;
        Some(Action::GroupBack)
    } else {
        None
    }
}

fn confirm_link(
    ui: &mut egui::Ui,
    check: &mut Username,
    original: &Manage,
    draft: &Manage,
) -> Option<Action> {
    let (_, show) = check.toggle.as_ref()?;
    let (text, label) = if *show {
        (
            tr(
                "lng_channel_usernames_activate_description",
                "Показывать эту ссылку в информации о канале?",
            ),
            tr("lng_usernames_activate_confirm", "Показать"),
        )
    } else {
        (
            tr(
                "lng_channel_usernames_deactivate_description",
                "Скрыть эту ссылку из информации о канале?",
            ),
            tr("lng_usernames_deactivate_confirm", "Скрыть"),
        )
    };
    let galley = ui.painter().layout(
        text.to_owned(),
        FontId::proportional(14.),
        color("boxTextFg"),
        (ui.available_width() - 48.).max(1.),
    );
    let rect = space(ui, 26. + galley.size().y);
    ui.painter()
        .galley(rect.min + vec2(24., 18.), galley, color("boxTextFg"));
    let bar = space(ui, 54.);
    let (yes, next) = modal_footer_button(ui, bar, bar.right() - 10., label, true);
    let (no, _) = modal_footer_button(ui, bar, next - 6., "Отмена", true);
    if yes || no {
        let (name, show) = check.toggle.take()?;
        ui.ctx().request_repaint();
        if yes {
            let request = original.usernames.toggle(&draft.usernames, name, show);
            return Some(Action::Request(Request::ToggleUsername(request)));
        }
    }
    None
}

pub(super) fn show(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    panel: &mut Settings,
    height: f32,
) -> Option<Action> {
    if panel.group.links.permanent_overlay() {
        return invite_links::show(ui, app, panel, height);
    }
    let (original, draft) = panel.changes.as_mut()?;
    let state = &mut panel.group;
    let pending = panel.pending.is_some();
    ui.spacing_mut().item_spacing.y = 0.;
    if state.username.toggle.is_some() {
        return confirm_link(ui, &mut state.username, original, draft);
    }
    let header = space(ui, 48.);
    let title = if state.confirm_invite_policy {
        tr(
            "lng_manage_peer_request_apply_title",
            "Применить к действующим ссылкам",
        )
    } else if draft.broadcast {
        tr("lng_manage_peer_channel_type", "Тип канала")
    } else {
        tr("lng_manage_peer_group_type", "Тип группы")
    };
    ui.painter().text(
        header.left_center() + vec2(24., 0.),
        Align2::LEFT_CENTER,
        title,
        semibold(16.),
        color("boxTitleFg"),
    );
    if state.confirm_invite_policy {
        return confirmation(ui, original, draft);
    }
    let mut action = None;
    egui::ScrollArea::vertical()
        .id_salt(("privacy", panel.chat))
        .auto_shrink([false, true])
        .max_height((height - 122.).max(80.))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            ui.add_enabled_ui(!pending, |ui| {
                action = content(ui, original, draft, state, app.ayu.streamer_mode);
            });
            if pending {
                ui.vertical_centered(|ui| ui.spinner());
            }
            if let Some(error) = &panel.error {
                hint(ui, error);
            }
        });
    let bar = space(ui, 54.);
    let (save, next) = modal_footer_button(ui, bar, bar.right() - 10., "Сохранить", !pending);
    let (cancel, _) = modal_footer_button(ui, bar, next - 6., "Отмена", !pending);
    if cancel {
        if let Some(snapshot) = panel.group_snapshot.take() {
            *draft = snapshot;
        }
        return Some(Action::GroupBack);
    }
    let enter =
        ui.input(|i| i.key_pressed(egui::Key::Enter)) && !egui::Popup::is_any_open(ui.ctx());
    if (save || enter) && !pending && state.username.toggle.is_none() {
        if state.public && !state.username.ready(original, draft) {
            state.username.focus = false;
            if matches!(state.username.status, Availability::Failed(_)) {
                state
                    .username
                    .changed(&draft.public_name, &original.public_name, Instant::now());
            }
            ui.ctx().request_repaint();
        } else {
            draft.usernames.private = !state.public;
            if !state.public {
                draft.public_name.clear();
            } else if draft.broadcast {
                draft.join_request = false;
            }
            if original.join_request != draft.join_request && active_links(original) > 0 {
                state.confirm_invite_policy = true;
                ui.ctx().request_repaint();
            } else {
                return Some(Action::GroupBack);
            }
        }
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn request_toggle_is_channel_privacy_and_group_dependent() {
        assert!(!requests_section(PeerKind::Channel, true, true));
        assert!(requests_section(PeerKind::Channel, true, false));
        assert!(requests_section(PeerKind::Channel, false, true));
        assert!(requests_section(PeerKind::Channel, false, false));
        assert!(!requests_section(PeerKind::Chat, false, false));
    }
    #[test]
    fn username_waits_for_idle_and_rejects_late_result() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let mut u = Username::default();
        u.changed("shortName", "old", now);
        assert!(u.request(&ctx, now + Duration::from_millis(199)).is_none());
        assert!(
            matches!(u.request(&ctx,now+CHECK_DELAY),Some(Action::Request(Request::CheckUsername(value))) if value=="shortName")
        );
        u.started(5, "shortName");
        u.changed("another_name", "old", now);
        assert!(!u.receive(5, &Ok(ToolPage::Settings(SettingsPage::Username(true)))));
        u.started(6, "another_name");
        assert!(u.receive(6, &Ok(ToolPage::Settings(SettingsPage::Username(false)))));
        assert!(matches!(u.status, Availability::Bad(_)));
        for bad in ["a", "bad://bad", "привет"] {
            u.changed(bad, "old", now);
            assert!(matches!(u.status, Availability::Bad(_)));
            assert!(u.request(&ctx, now + Duration::from_millis(300)).is_none());
        }
    }
}

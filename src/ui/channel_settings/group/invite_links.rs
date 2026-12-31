//! ManageInviteLinksBox, EditLinkBox and the permanent invitation in EditPeerTypeBox.
//! Nested panels keep the invoking list (and the channel editor draft) alive.
use super::{
    Action, Settings, direct, editor, group_request, privacy,
    visibility::{self, space, title},
};
use crate::{
    app::RAyugramApp,
    telegram::{
        channel_settings::{Charge, Manage},
        clock::{local_time, server_time},
        group_admin::{
            Request as Edit,
            invite_links::{Admin, Draft, Links, MAX_USES, Page, Request, Use},
        },
        settings_security::labels::{counted, tr},
    },
    ui::{
        appearance::{divider_bar, divider_text, input_menu},
        assets,
        calls::join,
        channel_tools::resource,
        chats::{decimal_count, ellipsize, giveaway::compact_date, menu_row_with_padding},
        history_menu::history_popup_frame,
        paint_icon, scroll,
        theme::{color, semibold},
    },
};
use chrono::{Local, TimeZone};
use eframe::egui::{self, Align2, CursorIcon, FontId, Rect, Sense, Vec2, vec2};
use grammers_client::peer::Peer;
use grammers_tl_types::{enums as e, types::ChatInviteExported};

mod form;
mod list;
use super::super::modal_footer_button;
use form::Form;
pub(super) use list::link_block;

// Two independent cursors. Telegram can return both member requests
// and people already admitted by the very same invitation.
#[derive(Default)]
struct Importers {
    rows: Vec<Use>,
    loaded: bool,
    more: bool,
}
impl Importers {
    fn update(&mut self, rows: &[Use], append: bool, more: bool) {
        if !append {
            self.rows.clear();
        }
        let before = self.rows.len();
        for row in rows {
            if !self.rows.iter().any(|old| old.peer.id() == row.peer.id()) {
                self.rows.push(row.clone());
            }
        }
        self.loaded = true;
        self.more = more && self.rows.len() > before;
    }
}
#[derive(Default)]
pub(super) struct State {
    admin: Option<Peer>,
    parent: Option<Box<State>>,
    active: Option<Links>,
    revoked: Option<Links>,
    admins: Vec<Admin>,
    form: Option<Form>,
    detail: Option<ChatInviteExported>,
    usage: [Importers; 2],
    subscriber: Option<Use>,
    confirm: Option<(Request, &'static str)>,
    reload_error: Option<String>,
}
fn dispatch(request: Request) -> Action {
    group_request(Edit::InviteLinks(request))
}
impl State {
    pub(super) fn receive(&mut self, page: &Page) {
        match page {
            Page::List {
                active,
                revoked,
                admins,
                after_write,
                opened,
            } => {
                self.reload_error = None;
                self.active = Some(active.clone());
                self.revoked = Some(revoked.clone());
                self.admins.clone_from(admins);
                if let (Some(admin), Some(parent)) = (&self.admin, &mut self.parent) {
                    if let Some(old) = parent
                        .admins
                        .iter_mut()
                        .find(|row| row.peer.id() == admin.id())
                    {
                        old.count = active.count;
                    }
                    if active.count == 0 && revoked.count == 0 {
                        parent.admins.retain(|row| row.peer.id() != admin.id());
                    }
                }
                if *after_write {
                    self.form = None;
                    self.confirm = None;
                    if let Some(created) = opened {
                        self.detail = Some((**created).clone());
                        self.usage = Default::default();
                    } else if let Some(old) = self.detail.take() {
                        self.detail = active.rows.iter().find(|i| i.link == old.link).cloned();
                    }
                }
            }
            Page::More(next) => {
                let current = if next.revoked {
                    &mut self.revoked
                } else {
                    &mut self.active
                };
                if let Some(current) = current {
                    let before = current.rows.len();
                    for row in &next.rows {
                        if !current.rows.iter().any(|old| old.link == row.link) {
                            current.rows.push(row.clone());
                        }
                    }
                    current.next = if current.rows.len() == before {
                        None
                    } else {
                        next.next.clone()
                    };
                    current.count = next.count;
                }
            }
            Page::Usage {
                link,
                rows,
                requested,
                append,
                more,
            } => {
                if self.detail.as_ref().is_some_and(|i| &i.link == link) {
                    self.usage[usize::from(*requested)].update(rows, *append, *more);
                }
            }
            Page::Pending { .. } => return, // handled by the peer info section
            Page::Reviewed(peer, approved) => {
                self.usage[1].rows.retain(|row| row.peer.id() != peer.id());
                if *approved {
                    self.usage[0] = Default::default();
                }
                self.confirm = None;
                if let Some(detail) = &mut self.detail {
                    detail.requested = Some((detail.requested.unwrap_or_default() - 1).max(0));
                    if *approved {
                        detail.usage = Some(detail.usage.unwrap_or_default().saturating_add(1));
                    }
                    if let Some(current) = self
                        .active
                        .as_mut()
                        .and_then(|list| list.rows.iter_mut().find(|row| row.link == detail.link))
                    {
                        *current = detail.clone();
                    }
                }
            }
            Page::ReloadFailed(error) => {
                self.form = None;
                self.detail = None;
                self.confirm = None;
                self.active = None;
                self.revoked = None;
                self.reload_error = Some(error.clone());
            }
        }
    }
    pub(super) fn close_layer(&mut self) -> bool {
        if self.confirm.take().is_some()
            || self.form.as_mut().is_some_and(Form::back)
            || self.form.take().is_some()
            || self.subscriber.take().is_some()
            || self.detail.take().is_some()
        {
            return true;
        }
        if let Some(parent) = self.parent.take() {
            *self = *parent;
            return true;
        }
        false
    }
    pub(super) fn permanent_overlay(&self) -> bool {
        self.confirm.is_some() || self.detail.is_some() || self.reload_error.is_some()
    }
    pub(super) fn permanent(&self) -> Option<&ChatInviteExported> {
        self.active
            .as_ref()?
            .rows
            .iter()
            .find(|i| i.permanent && !i.revoked)
    }
    pub(super) fn self_list(&self) -> bool {
        self.admin.is_none()
    }
    pub(super) fn editing(&self) -> bool {
        self.form.is_some() || self.confirm.is_some() || self.subscriber.is_some()
    }
    pub(super) fn date_overlay(&mut self, root: &egui::Ui) -> bool {
        self.form.as_mut().is_some_and(|f| f.date_overlay(root))
    }
    fn open_admin(&mut self, admin: Peer) -> Action {
        let parent = std::mem::take(self);
        self.parent = Some(Box::new(parent));
        self.admin = Some(admin.clone());
        dispatch(Request::Load(Some(admin)))
    }
    fn open_detail(&mut self, invite: &ChatInviteExported) -> Option<Action> {
        self.detail = Some(invite.clone());
        self.usage = Default::default();
        let requested = invite.requested.unwrap_or(0) > 0;
        (requested || invite.usage.unwrap_or(0) > 0).then(|| {
            dispatch(Request::Usage {
                link: invite.link.clone(),
                requested,
                offset: None,
            })
        })
    }
    fn title(&self) -> &str {
        if let Some(form) = &self.form {
            if form.original.is_some() {
                tr("lng_group_invite_edit_title", "Изменить ссылку")
            } else {
                tr("lng_group_invite_new_title", "Новая ссылка")
            }
        } else if let Some(link) = &self.detail {
            if let Some(name) = link.title.as_deref().filter(|n| !n.is_empty()) {
                name
            } else if !link.revoked && !list::available(link) {
                tr("lng_manage_peer_link_expired", "Срок действия ссылки истёк")
            } else if link.permanent && !link.revoked {
                tr("lng_manage_peer_link_permanent", "Постоянная ссылка")
            } else {
                tr("lng_manage_peer_link_invite", "Пригласительная ссылка")
            }
        } else {
            tr("lng_group_invite_title", "Пригласительные ссылки")
        }
    }
}
// EditPeerTypeBox without an editor is the same permanent link block,
// including the importer list and the menu. It has no Manage draft.
fn invitation(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    state: &mut State,
    picker: &super::super::invite::State,
    broadcast: bool,
    pending: bool,
    error: Option<&str>,
) -> Option<Action> {
    title(ui, tr("lng_create_invite_link_title", "Ссылка-приглашение"));
    let mut action = None;
    let link = if state.active.is_some() {
        state.permanent()
    } else {
        picker.link()
    };
    if let Some(invite) = link.cloned() {
        ui.add_enabled_ui(!pending, |ui| {
            action = link_block(ui, state, &invite, app.ayu.streamer_mode);
        });
        ui.add_space(6.);
    } else if !pending && list::add_row(ui, tr("lng_formatting_link_create", "Создать ссылку"))
    {
        action = Some(group_request(Edit::ExportInviteLink));
    } else if pending {
        let r = space(ui, 54.);
        egui::Spinner::new().paint_at(ui, Rect::from_center_size(r.center(), Vec2::splat(20.)));
    }
    if let Some(error) = error {
        divider_text(ui, error);
    }
    divider_text(
        ui,
        if broadcast {
            tr(
                "lng_group_invite_about_permanent_channel",
                "Любой пользователь Telegram сможет подписаться на Ваш канал, перейдя по этой ссылке.",
            )
        } else {
            tr(
                "lng_group_invite_about_permanent_group",
                "Любой пользователь Telegram сможет вступить в Вашу группу, перейдя по этой ссылке.",
            )
        },
    );
    let bar = space(ui, 54.);
    if modal_footer_button(
        ui,
        bar,
        bar.right() - 10.,
        tr("lng_close", "Закрыть"),
        !pending,
    )
    .0
    {
        return Some(Action::Close);
    }
    action
}

pub(super) fn show(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    panel: &mut Settings,
    height: f32,
) -> Option<Action> {
    let state = &mut panel.group.links;
    let pending = panel.pending.is_some();
    let original = panel.changes.as_ref().map(|p| &p.0);
    let reload_error = state.reload_error.clone();
    let error = panel.error.as_deref().or(reload_error.as_deref());
    ui.spacing_mut().item_spacing.y = 0.;
    if let Some((request, label)) = &state.confirm {
        ui.add_space(16.);
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(24, 0))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(*label)
                        .size(14.)
                        .color(color("windowFg")),
                );
            });
        if let Some(e) = error {
            divider_text(ui, e);
        }
        ui.add_space(12.);
        let (ok, cancel) = visibility::footer(
            ui,
            tr("lng_box_ok", "ОК"),
            tr("lng_cancel", "Отмена"),
            !pending,
        );
        if ok && !pending {
            return Some(dispatch(request.clone()));
        }
        if cancel && !pending {
            state.confirm = None;
            panel.error = None;
        }
        return None;
    }
    if panel.group.invite.link_open && !state.permanent_overlay() {
        return invitation(
            ui,
            app,
            state,
            &panel.group.invite,
            panel.broadcast,
            pending,
            error,
        );
    }
    if let Some(subscriber) = &state.subscriber
        && let Some(invite) = &state.detail
        && let Some(original) = original
    {
        let (close, profile) = list::subscriber(ui, app, subscriber, original, invite);
        if close {
            state.subscriber = None;
        }
        return profile;
    }
    if let Some(form) = &mut state.form
        && form.count.is_some()
    {
        form.count_box(ui);
        return None;
    }
    let heading = ellipsize(
        ui,
        state.title(),
        semibold(16.),
        (ui.available_width() - 48.).max(1.),
    );
    title(ui, &heading);
    let mut action = None;
    let salt = (
        "invites",
        panel.chat,
        state.admin.as_ref().map(|p| p.id().bare_id_unchecked()),
        state.detail.as_ref().map(|i| egui::Id::unique(&i.link)),
        state.form.is_some(),
    );
    let area = scroll::vertical(ui, salt, false)
        .auto_shrink([false, true])
        .max_height((height - 124.).max(44.))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            if pending {
                ui.disable();
            }
            if let Some(form) = &mut state.form {
                if let Some(original) = original {
                    action = form.show(ui, original);
                }
            } else if let Some(invite) = state.detail.clone() {
                action = list::detail(
                    ui,
                    app,
                    state,
                    &invite,
                    panel.broadcast,
                    original.map(|data| data.charge),
                    pending || error.is_some(),
                );
            } else if state.active.is_some()
                && let Some(original) = original
            {
                action = list::show(ui, app, state, original, pending || error.is_some());
            }
            if pending {
                let r = space(ui, 48.);
                egui::Spinner::new()
                    .paint_at(ui, Rect::from_center_size(r.center(), Vec2::splat(20.)));
            } else if let Some(error) = error {
                divider_text(ui, error);
                if state.active.is_none() && list::add_row(ui, "Повторить") {
                    action = Some(dispatch(Request::Load(state.admin.clone())));
                }
            }
        });
    scroll::overlay(ui, &area, scroll::Kind::Dialogs);
    let bar = space(ui, 54.);
    let mut right = bar.right() - 10.;
    if let Some(form) = &mut state.form {
        let label = if form.original.is_some() {
            tr("lng_settings_save", "Сохранить")
        } else {
            tr("lng_formatting_link_create", "Добавить")
        };
        let (save, next) = modal_footer_button(ui, bar, right, label, !pending);
        right = next - 6.;
        if save && !pending {
            if let Some(request) =
                form.request(state.admin.clone(), original?.charge.subscription_max)
            {
                action = Some(dispatch(request));
            } else {
                form.fee_error = true;
                form.focus_credits = true;
            }
        }
    }
    let label = if state.form.is_some() {
        tr("lng_cancel", "Отмена")
    } else {
        tr("lng_about_done", "Готово")
    };
    if modal_footer_button(ui, bar, right, label, !pending).0 && !pending {
        panel.error = None;
        return if state.close_layer() {
            None
        } else {
            Some(Action::GroupBack)
        };
    }
    action
}

#[cfg(test)]
pub(in crate::ui::channel_settings) fn sample_link(permanent: bool) -> ChatInviteExported {
    ChatInviteExported {
        permanent,
        revoked: false,
        request_needed: false,
        admin_id: 123,
        link: "https://t.me/+example".into(),
        date: 1,
        start_date: None,
        expire_date: None,
        usage_limit: None,
        usage: None,
        requested: None,
        title: None,
        subscription_expired: None,
        subscription_pricing: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invitations_ignore_late_importers_from_other_link_and_preserve_both_sections() {
        let mut a = State::default();
        let mut invite = sample_link(false);
        invite.usage = Some(2);
        invite.requested = Some(4);
        assert!(a.open_detail(&invite).is_some());
        let receive = |requested, link: String| Page::Usage {
            link,
            requested,
            append: false,
            more: true,
            rows: vec![],
        };
        a.receive(&receive(false, "https://t.me/+other".into()));
        assert!(!a.usage[0].loaded);
        a.receive(&receive(true, invite.link.clone()));
        a.receive(&receive(false, invite.link));
        assert!(a.usage.iter().all(|u| u.loaded && !u.more));
        assert!(a.close_layer());
        assert!(!a.close_layer());
    }
}

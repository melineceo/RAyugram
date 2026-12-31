//! Peer actions on the admin log are different from the regular history.
//! A right click on @username still belongs to the copy menu.
use super::*;
use crate::{
    telegram::channel_tools::admins::{Access, Right},
    text::entities::EntityKind,
    ui::{chats, history_menu},
};
use grammers_session::types::{PeerAuth, PeerId, PeerKind, PeerRef};

#[derive(Clone, Copy)]
pub(super) struct Target {
    user: PeerRef,
    message: Option<i32>,
    at: egui::Pos2,
    from_avatar: bool,
}

impl Target {
    pub(super) fn person(
        hit: &egui::Response,
        person: &log::Person,
        part: Option<&log::Part>,
        avatar: bool,
    ) -> Option<Self> {
        if person.is_self || !hit.secondary_clicked() {
            return None;
        }
        Self::new(hit, person.id, person.hash, part, avatar)
    }

    pub(super) fn entity(
        hit: &egui::Response,
        kind: &EntityKind,
        part: Option<&log::Part>,
    ) -> Option<Self> {
        let EntityKind::MentionName(user) = kind else {
            return None;
        };
        Self::new(hit, user.user_id, user.access_hash, part, false)
    }

    fn new(
        hit: &egui::Response,
        id: i64,
        hash: i64,
        part: Option<&log::Part>,
        from_avatar: bool,
    ) -> Option<Self> {
        let typed = PeerId::from_bot_api_dialog_id(id)?;
        if !hit.secondary_clicked()
            || !match typed.kind() {
                PeerKind::User => true,
                PeerKind::Channel => {
                    hash != 0 && part.is_some_and(|p| p.author.id == id && p.author.hash == hash)
                }
                _ => false,
            }
        {
            return None;
        }
        let message = part
            .filter(|p| p.author.id == id)
            .and_then(|p| p.message_id)
            .filter(|&id| id > 0);
        Some(Self {
            user: PeerRef {
                id: typed,
                auth: PeerAuth::from_hash(hash),
            },
            message,
            at: hit.interact_pointer_pos()?,
            from_avatar,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Restrict,
    Ban,
    Report,
}

impl Action {
    fn title(self) -> &'static str {
        match self {
            Self::Restrict => tr("lng_context_restrict_user", "Ограничить пользователя"),
            Self::Ban => tr("lng_context_ban_user", "Заблокировать"),
            Self::Report => tr("lng_report_and_ban", "Заблокировать и пожаловаться"),
        }
    }

    fn request(self, target: Target, was_admin: bool) -> Option<admins::Request> {
        let user = target.user;
        Some(match self {
            Self::Restrict if user.id.kind() == PeerKind::User => admins::Request::Inspect(user),
            // Non-user senders are confirmed before becoming an explicit Ban.
            Self::Restrict => return None,
            Self::Ban | Self::Report => admins::Request::LogBan {
                user,
                was_admin,
                report: match self {
                    Self::Report => Some(target.message.filter(|&id| id > 0)?),
                    _ => None,
                },
            },
        })
    }
}

#[derive(Default)]
pub(super) struct State {
    pub(super) access: Option<Access>,
    pub(super) reload: bool,
    menu: Option<Target>,
    confirm: Option<Target>,
    pending: Option<(u64, Action, PeerRef)>,
}
impl State {
    pub(super) fn expects(&self, token: u64) -> bool {
        self.pending.is_some_and(|p| p.0 == token)
    }
}

fn actions(target: Target) -> &'static [Action] {
    if target.message.is_some_and(|m| m > 0) {
        &[Action::Restrict, Action::Ban, Action::Report]
    } else {
        &[Action::Restrict, Action::Ban]
    }
}

fn menu(ui: &egui::Ui, popup: Id, target: Target) -> Option<Action> {
    let actions = actions(target);
    let width = actions
        .iter()
        .map(|a| {
            ui.painter()
                .layout_no_wrap(
                    a.title().into(),
                    FontId::proportional(13.),
                    color("windowFg"),
                )
                .size()
                .x
                .ceil()
                + 71.
        })
        .fold(if actions.len() == 2 { 237. } else { 271. }, f32::max);
    let height = 10. + actions.len() as f32 * 34.;
    let screen = ui.ctx().content_rect();
    let mut at = target.at + vec2(5., 0.);
    if at.x + width > screen.right() {
        at.x = (target.at.x - width - 5.).max(screen.left());
    }
    if target.from_avatar || at.y + height > screen.bottom() {
        at.y = (target.at.y - height).max(screen.top());
    }
    egui::Popup::new(popup, ui.ctx().clone(), at, ui.layer_id())
        .open_memory(None)
        .align_alternatives(&[])
        .width(width)
        .style(history_menu::menu_style)
        .frame(history_menu::history_popup_frame())
        .show(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for &action in actions {
                let (path, data) = match action {
                    Action::Restrict => ("menu/permissions", resource!("menu/permissions")),
                    Action::Ban => ("menu/block", resource!("menu/block")),
                    Action::Report => ("menu/report", resource!("menu/report")),
                };
                let icon = assets::load_adaptive_mask(ui.ctx(), path, data);
                let fg = color(if action == Action::Restrict {
                    "windowFg"
                } else {
                    "attentionButtonFg"
                });
                let row = chats::menu_row(ui, Some(&icon), action.title(), fg);
                if row.clicked() || row.secondary_clicked() {
                    ui.close();
                    return Some(action);
                }
            }
            None
        })
        .and_then(|r| r.inner)
}

impl Screen {
    pub(in crate::ui::channel_tools) fn refresh_moderators(&mut self) {
        self.roster.clear();
        self.headers.reset_roster();
        self.view.invalidate();
        self.roster_pending = None;
        self.moderation = State {
            reload: true,
            ..Default::default()
        };
        self.refresh_at = Instant::now();
    }

    fn eligibility(&self, account: i64, id: i64) -> Option<bool> {
        let access = self.moderation.access?;
        if self.broadcast
            || self.roster.is_empty()
            || self.roster_pending.is_some()
            || self.roster_error.is_some()
            || self.moderation.pending.is_some()
            || self.moderation.reload
            || !access.group
            || access.basic
            || !access.allowed.has(Right::Ban)
            || id == self.chat
            || !PeerId::from_bot_api_dialog_id(id)
                .is_some_and(|p| matches!(p.kind(), PeerKind::User | PeerKind::Channel))
            || account == id
        {
            return None;
        }
        let admin = self.roster.iter().find(|a| a.id == id);
        if admin.is_some_and(|a| !a.editable) {
            return None;
        }
        Some(admin.is_some())
    }

    pub(super) fn moderation_menu(
        &mut self,
        ui: &egui::Ui,
        app: &mut App,
        clicked: Option<Target>,
    ) {
        let popup = ui.scope_id().with(("recent-moderation", self.chat));
        if clicked.is_none() && !egui::Popup::is_id_open(ui.ctx(), popup) {
            self.moderation.menu = None;
            return;
        }
        let Some(mut target) = clicked.or(self.moderation.menu) else {
            return;
        };
        let Some(id) = target.user.id.bot_api_dialog_id() else {
            return;
        };
        let Some(admin) = self
            .eligibility(app.account.id, id)
            .filter(|_| !app.ayu.streamer_mode)
        else {
            egui::Popup::close_id(ui.ctx(), popup);
            self.moderation.menu = None;
            return;
        };
        if clicked.is_some() {
            if let Some(peer) = self
                .roster
                .iter()
                .find(|r| r.id == id)
                .and_then(|r| r.reference)
            {
                target.user = peer;
            }
            self.moderation.menu = Some(target);
            egui::Popup::open_id(ui.ctx(), popup);
        }
        let Some(action) = menu(ui, popup, target) else {
            return;
        };
        self.moderation.menu = None;
        if action == Action::Restrict && target.user.id.kind() == PeerKind::Channel {
            self.moderation.confirm = Some(target);
        } else {
            self.dispatch_moderation(app, action, target, admin);
        }
    }

    fn dispatch_moderation(&mut self, app: &mut App, action: Action, target: Target, admin: bool) {
        if let Some(request) = action.request(target, admin) {
            if let Some(token) = self.send(app, Request::Admins(request)) {
                self.moderation.pending = Some((token, action, target.user));
            } else {
                app.status_notice =
                    Some(("Подключение к Telegram недоступно".into(), Instant::now()));
            }
        }
    }

    pub(super) fn confirming_sender(&self) -> bool {
        self.moderation.confirm.is_some()
    }

    pub(super) fn confirm_sender(&mut self, root: &egui::Ui, app: &mut App) {
        let Some(target) = self.moderation.confirm else {
            return;
        };
        let Some(id) = target.user.id.bot_api_dialog_id() else {
            self.moderation.confirm = None;
            return;
        };
        let current = self
            .pages
            .rows
            .values()
            .filter_map(|event| event.part.as_ref())
            .find(|part| part.author.id == id && part.author.hash == target.user.auth.hash());
        let Some(part) = current.filter(|_| {
            !app.ayu.streamer_mode
                && target.user.id.kind() == PeerKind::Channel
                && self.eligibility(app.account.id, id) == Some(false)
        }) else {
            self.moderation.confirm = None;
            return;
        };
        let text = tr("lng_profile_sure_kick", "Удалить {user} из группы?")
            .replace("{user}", &part.author.name);
        if let Some(sure) = super::super::admins::confirm_log_channel(root, self.chat, &text) {
            self.moderation.confirm = None;
            if sure {
                self.dispatch_moderation(app, Action::Ban, target, false);
            }
        }
    }

    pub(super) fn moderated(&mut self, app: &mut App, token: u64, result: Result<Page, String>) {
        let Some((_, action, user)) = self.moderation.pending.take_if(|p| p.0 == token) else {
            return;
        };
        let message = match result {
            Ok(Page::Admins(admins::Page::Inspected(person, access)))
                if action == Action::Restrict
                    && person.reference.is_some_and(|p| p.id == user.id)
                    && access.group
                    && !access.basic
                    && access.can_restrict(&person)
                    && !app.ayu.streamer_mode
                    && !self.show_filter
                    && app.channel_tools.admins.is_none() =>
            {
                super::super::admins::log_restrictions(app, self.chat, *person, access);
                return;
            }
            Ok(Page::Admins(admins::Page::Saved)) if action != Action::Restrict => {
                self.refresh_moderators();
                super::super::invalidate_details(app, self.chat);
                app.send(Command::RefreshDialog(self.chat));
                crate::ui::peer_info::refresh_members(app, self.chat);
                if action == Action::Report {
                    tr("lng_report_spam_done", "Спасибо за жалобу").to_owned()
                } else {
                    return;
                }
            }
            Err(e) => {
                self.refresh_moderators();
                e
            }
            _ => "Права участника изменились".into(),
        };
        app.status_notice = Some((message, Instant::now()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(message: Option<i32>) -> Target {
        Target {
            user: PeerRef {
                id: PeerId::user(42).unwrap(),
                auth: Default::default(),
            },
            message,
            at: egui::pos2(360., 464.),
            from_avatar: true,
        }
    }
    #[test]
    fn log_ban_and_report_are_separate_explicit_actions() {
        let participant = target(None);
        assert_eq!(actions(participant), &[Action::Restrict, Action::Ban]);
        assert!(Action::Report.request(participant, false).is_none());
        assert!(Action::Report.request(target(Some(0)), false).is_none());
        let post = target(Some(32));
        assert_eq!(
            actions(post),
            &[Action::Restrict, Action::Ban, Action::Report]
        );
        assert!(matches!(
            Action::Restrict.request(post, false),
            Some(admins::Request::Inspect(_))
        ));
        assert!(matches!(
            Action::Ban.request(post, false),
            Some(admins::Request::LogBan { report: None, .. })
        ));
        assert!(matches!(
            Action::Report.request(post, true),
            Some(admins::Request::LogBan {
                report: Some(32),
                was_admin: true,
                ..
            })
        ));
    }

    #[test]
    fn journal_excludes_broadcasts_self_and_uneditable_admins() {
        let mut s = Screen::new(-1000000000021);
        s.moderation.access = Some(Access::for_owner_test(true));
        assert_eq!(s.eligibility(2, 42), None);
        s.roster.push(AdminRow {
            id: 32,
            title: "Admin".into(),
            reference: None,
            editable: false,
        });
        assert_eq!(s.eligibility(2, 42), Some(false));
        assert_eq!(s.eligibility(2, 2), None);
        assert_eq!(s.eligibility(2, -1000000000021), None);
        assert_eq!(s.eligibility(2, -1000000000032), Some(false));
        assert_eq!(s.eligibility(2, -32), None);
        let other = Target {
            user: PeerRef {
                id: PeerId::channel(32).unwrap(),
                auth: PeerAuth::from_hash(5),
            },
            ..target(Some(41))
        };
        assert!(Action::Restrict.request(other, false).is_none());
        assert!(matches!(
            Action::Ban.request(other, false),
            Some(admins::Request::LogBan { report: None, .. })
        ));
        assert_eq!(s.eligibility(2, 32), None);
        s.roster[0].editable = true;
        assert_eq!(s.eligibility(2, 32), Some(true));
        s.broadcast = true;
        assert_eq!(s.eligibility(2, 42), None);
        s.broadcast = false;
        s.moderation.access = Some(Access::for_test(admins::Rights::default()));
        assert_eq!(s.eligibility(2, 42), None);
        s.moderation.access = Some(Access::for_owner_test(true));
        s.roster_pending = Some(17);
        assert_eq!(s.eligibility(2, 42), None);
        s.roster_pending = None;
        s.moderation.pending = Some((5, Action::Restrict, target(None).user));
        assert_eq!(s.eligibility(2, 42), None);
        s.refresh_moderators();
        assert!(!s.moderation.expects(5));
        assert_eq!(s.eligibility(2, 42), None);
    }

    #[test]
    fn log_menu_over_an_avatar_opens_upwards_and_only_returns_the_clicked_action() {
        let ctx = egui::Context::default();
        let popup = Id::unique("journal-menu-press");
        let value = target(Some(32));
        let tick = |opening, events| {
            let mut selected = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(960., 1048.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    if opening {
                        egui::Popup::open_id(&ctx, popup);
                    }
                    if let Some(action) = menu(ui, popup, value) {
                        selected = Some(action);
                    }
                },
            );
            output.textures_delta.clear();
            let positions = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t)
                        if actions(value).iter().any(|a| a.title() == t.galley.text()) =>
                    {
                        Some((t.galley.text().to_owned(), t.pos + vec2(4., 7.)))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            (selected, positions)
        };
        for (index, button) in [
            egui::PointerButton::Primary,
            egui::PointerButton::Secondary,
            egui::PointerButton::Primary,
        ]
        .into_iter()
        .enumerate()
        {
            assert!(tick(true, vec![]).0.is_none());
            tick(false, vec![]);
            let (result, labels) = tick(false, vec![]);
            assert_eq!(result, None);
            assert_eq!(labels.len(), 3, "{labels:?}");
            assert!(labels[2].1.y < value.at.y);
            assert!((labels[1].1.y - labels[0].1.y - 34.).abs() < 1.);
            assert_eq!(labels[index].0, actions(value)[index].title());
            let pos = labels[index].1;
            let event = |pressed| egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Default::default(),
            };
            assert_eq!(
                tick(false, vec![egui::Event::PointerMoved(pos), event(true)]).0,
                None
            );
            assert_eq!(
                tick(false, vec![event(false)]).0,
                Some(actions(value)[index])
            );
        }
    }
}

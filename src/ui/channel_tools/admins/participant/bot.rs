//! EditAdminBox when launched with EditAdminBotFields. The member option
//! belongs to a new group invitation only. Never demote an existing admin here.
use super::*;

pub(in crate::ui) enum GrantAction {
    Back,
    Member,
    Review,
    Apply(Change),
}

pub(in crate::ui) struct BotGrant {
    edit: Editor,
    access: Access,
    admin: bool,
}

impl BotGrant {
    pub fn new(user: Participant, access: Access, requested: Rights) -> Option<Self> {
        if !access.can_edit(&user) || user.bot_reads_messages.is_none() {
            return None;
        }
        let mut edit = Editor::new(user, Some(access));
        let requested = bot_rights(requested, access);
        edit.rights = match &edit.user.role {
            Role::Admin(previous) => requested.union(previous.rights),
            Role::Member(_) => requested,
            Role::Owner(_) => return None,
        };
        Some(Self {
            edit,
            access,
            admin: true,
        })
    }
    pub fn top(&self, body: Rect) -> Option<f32> {
        self.edit.top(body)
    }
    pub fn position(&mut self, body: Rect, height: f32) -> f32 {
        self.edit.position_rights(body, height)
    }
    fn existing(&self) -> bool {
        matches!(self.edit.user.role, Role::Admin(_))
    }
    fn member_option(&self) -> bool {
        !self.existing() && self.access.group && self.access.invite
    }
    pub(super) fn submit(&self, reviewed: bool, streamer: bool) -> Option<GrantAction> {
        let user = &self.edit.user;
        if !self.access.can_edit(user) {
            return None;
        }
        if !self.admin {
            return self.member_option().then_some(GrantAction::Member);
        }
        if !self.access.can_save_rights(self.edit.rights) {
            return None;
        }
        if !self.existing() && !reviewed {
            return Some(GrantAction::Review);
        }
        Some(GrantAction::Apply(Change {
            user: user.reference?,
            previous: user.role.clone(),
            outside: user.outside,
            exception: user.exception,
            rights: Some(self.edit.rights),
            rank: (self.access.group && !streamer).then(|| self.edit.rank.trim().to_owned()),
        }))
    }
    pub fn approve(&self, streamer: bool) -> Option<GrantAction> {
        self.submit(true, streamer)
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        app: &RAyugramApp,
        height: f32,
        pending: bool,
        error: Option<&str>,
    ) -> Option<GrantAction> {
        let existing = self.existing();
        heading(
            ui,
            if existing {
                tr("lng_rights_edit_admin", "Права администратора")
            } else {
                tr("lng_bot_add_title", "Добавить бота")
            },
        );
        let mut submit = false;
        egui::ScrollArea::vertical()
            .id_salt(("invite-admin", self.edit.user.id))
            .max_height(
                (height - HEADER - FOOTER - if error.is_some() { 54. } else { 0. }).max(60.),
            )
            .min_scrolled_height(0.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if pending {
                    ui.disable();
                }
                cover(ui, app, &self.edit.user);
                if self.member_option() {
                    appearance::divider_bar(ui);
                    ui.add_space(10.);
                    if toggle(
                        ui,
                        tr("lng_bot_as_admin_check", "Права администратора"),
                        true,
                        self.admin,
                        None,
                    ) {
                        self.admin = !self.admin;
                    }
                    ui.add_space(10.);
                }
                if self.admin {
                    appearance::divider_bar(ui);
                    submit = admin_options(
                        ui,
                        app,
                        &mut self.edit,
                        Some(self.access),
                        true,
                        pending,
                        self.access.group && !app.ayu.streamer_mode,
                    );
                }
            });
        if let Some(text) = error {
            message(ui, text, "attentionButtonFg");
        }
        let caption = if existing {
            tr("lng_settings_save", "Сохранить")
        } else if self.admin {
            tr("lng_bot_add_as_admin", "Добавить администратором")
        } else {
            tr("lng_bot_add_as_member", "Добавить участником")
        };
        let valid = !pending
            && if self.admin {
                self.access.can_save_rights(self.edit.rights)
            } else {
                self.member_option()
            };
        let footer = full_row(ui, FOOTER);
        let (apply, left) = button_at(ui, footer, footer.right() - 10., caption, false, valid);
        let back = button_at(
            ui,
            footer,
            left - 6.,
            tr("lng_cancel", "Отмена"),
            false,
            !pending,
        )
        .0;
        show_locked_notice(ui, &mut self.edit);
        if back {
            Some(GrantAction::Back)
        } else if (submit || apply) && valid {
            self.submit(false, app.ayu.streamer_mode)
        } else {
            None
        }
    }
}

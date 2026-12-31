use super::*;
use crate::telegram::{channel_tools::admins::Restriction, group_admin::permissions::Bans};
use crate::ui::{
    calls::join, channel_settings::group::permissions, settings_privacy::editor::radio,
};
use chrono::{TimeZone, Timelike};

const DAY: i64 = 86400;
const TITLE: &str = "Срок действия ограничений";

#[derive(Copy, Clone, Eq, PartialEq, Debug, Hash)]
enum Until {
    Forever,
    Day,
    Week,
    Date(i32),
}

impl Until {
    fn value(self, now: i64) -> i32 {
        match self {
            Self::Forever => 0,
            Self::Date(value) => value,
            Self::Day | Self::Week => {
                i32::try_from(now + if self == Self::Day { DAY } else { 7 * DAY })
                    .unwrap_or(i32::MAX)
            }
        }
    }
    fn from_date(date: i32) -> Self {
        if date <= 0 || date == i32::MAX {
            Self::Forever
        } else {
            Self::Date(date)
        }
    }
    fn text(self) -> String {
        match self {
            Self::Forever => "Навсегда".into(),
            Self::Day => "1 день".into(),
            Self::Week => "1 неделю".into(),
            Self::Date(t) => format!(
                "{} в {}",
                crate::model::format_day(i64::from(t)),
                crate::model::format_message_time(i64::from(t))
            ),
        }
    }
}

fn variants(old: Until, current: Until, now: i64) -> Vec<Until> {
    let mut list = vec![Until::Day, Until::Week];
    for item in [old, current] {
        if let Until::Date(_) = item
            && !list.contains(&item)
        {
            list.push(item);
        }
    }
    list.sort_by_key(|t| t.value(now));
    list.insert(0, Until::Forever);
    list
}

pub(super) struct Edit {
    editor: Editor,
    access: Access,
    bans: Bans,
    show_media: bool,
    until: Until,
    original: Until,
    schedule: Option<(join::Schedule, chrono::DateTime<Local>)>,
    confirm: bool,
    from_log: bool,
}

impl Edit {
    pub(super) fn new(user: Participant, access: Access) -> Self {
        let until = Until::from_date(user.exception.map_or(0, |old| old.until));
        let bans = access
            .defaults
            .merge(user.exception.map_or_else(Bans::default, |e| e.bans));
        let confirm = matches!(user.role, Role::Admin(_));
        Self {
            editor: Editor::new(user, Some(access)),
            access,
            bans,
            until,
            original: until,
            confirm,
            from_log: false,
            show_media: false,
            schedule: None,
        }
    }
    /// The log opens EditRestrictedBox directly after GetParticipant.
    /// There is no preliminary demotion prompt or pre-filled member tag.
    pub(super) fn from_log(user: Participant, access: Access) -> Self {
        let mut edit = Self::new(user, access);
        edit.confirm = false;
        edit.editor.rank.clear();
        edit.from_log = true;
        edit
    }
    pub(super) fn compact(&self) -> bool {
        self.informing() || self.confirm
    }
    pub(super) fn informing(&self) -> bool {
        !self.access.exceptions() || !self.access.can_restrict(&self.editor.user)
    }
    pub(super) fn identity(&self) -> (i64, bool, bool) {
        (self.editor.user.id, self.schedule.is_some(), self.confirm)
    }
    pub(super) fn back(&mut self) -> bool {
        self.schedule.take().is_some()
    }
    pub(super) fn calendar(&mut self, root: &egui::Ui) -> bool {
        self.schedule.as_mut().is_some_and(|(schedule, now)| {
            schedule.calendar(
                root,
                "restriction-expiry-calendar",
                now.date_naive()..=(*now + chrono::Duration::days(366)).date_naive(),
            )
        })
    }
    fn custom(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        let (schedule, now) = self.schedule.as_mut()?;
        let rect = full_row(ui, 197.);
        ui.painter().text(
            rect.min + egui::vec2(24., 24.),
            Align2::LEFT_CENTER,
            TITLE,
            FontId::proportional(17.),
            color("boxTitleFg"),
        );
        let (time, enter) = schedule.restriction_fields(ui, rect.min, *now);
        let value = time
            .and_then(|value| Local.from_local_datetime(&value).earliest())
            .filter(|v| *v > *now && *v <= *now + chrono::Duration::days(366))
            .and_then(|v| i32::try_from(v.timestamp()).ok());
        let (save, cancel) = join::footer(ui, rect, "Сохранить", value.is_some());
        if cancel {
            return Some(Action::Back);
        }
        if (save || enter)
            && let Some(t) = value
        {
            self.until = Until::Date(t);
            self.schedule = None;
        }
        None
    }
    fn date_rows(&mut self, ui: &mut egui::Ui) {
        ui.add_space(5.);
        permissions::header(ui, TITLE);
        let now = Local::now();
        for item in variants(self.original, self.until, now.timestamp()) {
            if radio(ui, &item.text(), self.until == item, 38.) {
                self.until = item;
            }
        }
        if radio(ui, "Другое", false, 38.) {
            let time = if self.until == Until::Forever {
                Until::Day
            } else {
                self.until
            }
            .value(now.timestamp());
            if let Some(t) = Local.timestamp_opt(time.into(), 0).earliest() {
                self.schedule = Some((
                    join::Schedule::starting(
                        t.naive_local().with_second(0).unwrap_or(t.naive_local()),
                    ),
                    now,
                ));
            }
        }
    }
    fn request(&self, rank: bool) -> Option<Request> {
        let user = &self.editor.user;
        if self.informing() || self.confirm {
            return None;
        }
        Some(Request::Restrict(Restriction {
            user: user.reference?,
            previous: user.role.clone(),
            exception: user.exception,
            outside: user.outside,
            defaults: self.access.defaults,
            bans: self.bans,
            until: self.until.value(Local::now().timestamp()),
            tag: (rank
                && self.editor.rank.trim() != if self.from_log { "" } else { user.role.rank() })
            .then(|| self.editor.rank.trim().into()),
        }))
    }
    pub(super) fn view(
        &mut self,
        ui: &mut egui::Ui,
        app: &RAyugramApp,
        height: f32,
        pending: bool,
        error: Option<&str>,
    ) -> Option<Action> {
        if self.schedule.is_some() {
            return self.custom(ui);
        }
        if self.compact() {
            let denied = self.informing();
            let text = if denied {
                tr(
                    "lng_error_cant_ban_admin",
                    "Вы не можете заблокировать этого пользователя, поскольку он администрирует эту группу, а у Вас нет прав, чтобы его разжаловать.",
                )
            } else {
                tr(
                    "lng_sure_ban_admin",
                    "Этот пользователь является администратором. Если Вы ограничите его права, он перестанет быть администратором. Продолжить?",
                )
            };
            let result =
                removed::confirmation(ui, text, !denied, tr("lng_box_ok", "ОК"), pending, error);
            let enter = !denied
                && !pending
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            if result == Some(false) {
                return Some(Action::Back);
            }
            if result == Some(true) || enter {
                self.confirm = false;
            }
            return None;
        }
        let tag = self.access.can_tag(&self.editor.user) && !app.ayu.streamer_mode;
        let mut action = None;
        let mut submit = false;
        heading(ui, "Права пользователя");
        egui::ScrollArea::vertical()
            .id_salt(("restricted", self.editor.user.id))
            .max_height(
                (height - HEADER - FOOTER - if error.is_some() { 56. } else { 0. }).max(60.),
            )
            .min_scrolled_height(0.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                if pending {
                    ui.disable();
                }
                participant::cover(ui, app, &self.editor.user);
                appearance::divider_bar(ui);
                ui.add_space(6.);
                permissions::show(
                    ui,
                    &mut self.bans,
                    self.access.defaults,
                    self.access.forum,
                    true,
                    &mut self.show_media,
                );
                appearance::divider_bar(ui);
                if tag {
                    submit = participant::tag_widget(ui, app, &mut self.editor, pending, true);
                }
                self.date_rows(ui);
                ui.add_space(6.);
                if let Some(old) = self.editor.user.exception
                    && old.since > 0
                {
                    let actor = self
                        .editor
                        .user
                        .promoted_by
                        .as_ref()
                        .filter(|_| !app.ayu.streamer_mode);
                    let (text, date) = removed::actor_text(&self.editor.user, old.since);
                    let text = text.replace("{date}", &date);
                    if let Some(actor) = actor
                        && let Some((before, after)) = text.split_once("{user}")
                    {
                        if appearance::wrapped_divider_link(ui, before, &actor.title, after)
                            && !pending
                        {
                            action = Some(Action::Actor(actor.clone()));
                        }
                    } else {
                        appearance::divider_text(ui, &text.replace("{user}", "👻"));
                    }
                    ui.add_space(6.);
                }
                appearance::divider_bar(ui);
                ui.add_space(6.);
                if self.access.can_edit(&self.editor.user)
                    && link(ui, "Сделать администратором", false)
                {
                    action = Some(Action::Edit(self.editor.user.clone()));
                }
                if self.access.can_kick(&self.editor.user) && link(ui, "Удалить из группы", true)
                {
                    action = Some(Action::Kick(self.editor.user.clone()));
                }
            });
        if let Some(error) = error {
            message(ui, error, "attentionButtonFg");
        }
        let footer = full_row(ui, FOOTER);
        let (save, left) = button_at(
            ui,
            footer,
            footer.right() - 6.,
            "Сохранить",
            false,
            !pending,
        );
        if button_at(ui, footer, left - 6., "Отмена", false, !pending).0 {
            return Some(Action::Back);
        }
        if (save || submit) && !pending {
            return self.request(tag).map(Action::Submit);
        }
        action
    }
}

pub(super) fn link(ui: &mut egui::Ui, text: &str, danger: bool) -> bool {
    let (row, hit) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 38.), Sense::click());
    if hit.hovered() {
        ui.painter().rect_filled(row, 0., color("windowBgOver"));
    }
    ui.painter().text(
        row.left_center() + egui::vec2(22., 0.),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(14.),
        color(if danger {
            "attentionButtonFg"
        } else {
            "windowFg"
        }),
    );
    hit.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

#[test]
fn dates_are_relative_until_submission_and_do_not_duplicate() {
    let date = Until::Date(1000);
    assert_eq!(
        variants(date, date, 100),
        [Until::Forever, date, Until::Day, Until::Week]
    );
    assert_eq!(Until::Day.value(924), 924 + 86_400);
    assert_eq!(Until::Week.value(100), 100 + 604_800);
    assert_eq!(Until::from_date(i32::MAX), Until::Forever);
}

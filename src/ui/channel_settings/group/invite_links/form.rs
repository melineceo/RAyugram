//! Ui::EditInviteLinkBox. Timed presets are relative to submission; the
//! calendar always stores an absolute date (including seconds from Telegram).
use super::*;
use crate::ui::{controls, settings_store};
const HOUR: i32 = 3600;
const DAY: i32 = 24 * HOUR;
const WEEK: i32 = 7 * DAY;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Expiry {
    #[default]
    Unlimited,
    After(i32),
    At(i32),
}
impl Expiry {
    fn timestamp(self, now: i64) -> Option<i32> {
        match self {
            Self::Unlimited => None,
            Self::After(seconds) => i32::try_from(now + i64::from(seconds)).ok(),
            Self::At(stamp) => Some(stamp),
        }
    }
    fn label(self) -> String {
        match self {
            Self::Unlimited => tr("lng_group_invite_expire_never", "Без ограничений").into(),
            Self::After(HOUR) => counted(
                "lng_hours",
                1,
                ["{count} час", "{count} часа", "{count} часов"],
            ),
            Self::After(DAY) => counted(
                "lng_days",
                1,
                ["{count} день", "{count} дня", "{count} дней"],
            ),
            Self::After(_) => counted("lng_weeks", 1, ["{count} нед."; 3]),
            Self::At(t) => compact_date(t),
        }
    }
}

#[derive(Default)]
pub(super) struct Form {
    pub(super) original: Option<Box<ChatInviteExported>>,
    created: i64,
    name: String,
    expiry: Expiry,
    chosen_date: Option<i32>,
    limit: Option<i32>,
    chosen_limit: Option<i32>,
    date: Option<join::Schedule>,
    pub(super) count: Option<String>,
    invalid: bool,
    focus: bool,
    approval: bool,
    paid: bool,
    credits: String,
    pub(super) focus_credits: bool,
    pub(super) fee_error: bool,
}
impl Form {
    pub(super) fn new(original: Option<&ChatInviteExported>) -> Self {
        let chosen_date = original.and_then(|l| l.expire_date).filter(|t| *t > 0);
        let limit = original.and_then(|l| l.usage_limit).filter(|t| *t > 0);
        let price = original
            .and_then(|l| l.subscription_pricing.as_ref())
            .map(|e::StarsSubscriptionPricing::Pricing(p)| p.amount);
        Self {
            original: original.cloned().map(Box::new),
            created: server_time(),
            name: original.and_then(|l| l.title.clone()).unwrap_or_default(),
            expiry: chosen_date.map(Expiry::At).unwrap_or_default(),
            chosen_date,
            limit,
            chosen_limit: limit.filter(|n| ![1, 10, 100].contains(n)),
            approval: original.is_some_and(|l| l.request_needed) && price.is_none(),
            paid: price.is_some(),
            credits: price.map(|v| v.to_string()).unwrap_or_default(),
            ..Self::default()
        }
    }
    pub(super) fn back(&mut self) -> bool {
        self.count.take().is_some() || self.date.take().is_some()
    }
    fn locked(&self) -> bool {
        self.original
            .as_ref()
            .is_some_and(|l| l.subscription_pricing.is_some())
    }
    pub(super) fn request(&self, admin: Option<Peer>, maximum: i32) -> Option<Request> {
        let subscription = if self.paid {
            let n = self.credits.parse::<i64>().ok()?;
            if !self.locked() && !(1..=i64::from(maximum)).contains(&n) {
                return None;
            }
            Some(n)
        } else {
            None
        };
        let approval = self.approval && subscription.is_none();
        let usage_limit = if approval { None } else { self.limit };
        if usage_limit.is_some_and(|n| !(1..=MAX_USES).contains(&n)) {
            return None;
        }
        let expire_date = self.expiry.timestamp(server_time());
        if expire_date.is_none() && self.expiry != Expiry::Unlimited {
            return None;
        }
        Some(Request::Save(Box::new(Draft {
            admin,
            original: self.original.clone(),
            title: self.name.clone(),
            expire_date,
            usage_limit,
            approval,
            subscription,
        })))
    }
    fn date_choices(&self) -> Vec<Expiry> {
        let mut dates = vec![
            Expiry::Unlimited,
            Expiry::After(HOUR),
            Expiry::After(DAY),
            Expiry::After(WEEK),
        ];
        if let Some(date) = self.chosen_date {
            let pos = dates
                .iter()
                .position(|e| e.timestamp(self.created).is_some_and(|t| date <= t))
                .unwrap_or(dates.len());
            dates.insert(pos, Expiry::At(date));
        }
        dates
    }
    fn limit_choices(&self) -> Vec<i32> {
        let mut choices = vec![1, 10, 100];
        if let Some(n) = self.chosen_limit
            && let Err(pos) = choices.binary_search(&n)
        {
            choices.insert(pos, n);
        }
        choices
    }
    fn open_date(&mut self) {
        let now = server_time();
        let current = self
            .expiry
            .timestamp(now)
            .map(i64::from)
            .filter(|t| *t > now)
            .unwrap_or(now + i64::from(DAY));
        let start = local_time(current).unwrap_or_else(Local::now);
        self.date = Some(join::Schedule::starting(start.naive_local()));
    }
    pub(super) fn date_overlay(&mut self, root: &egui::Ui) -> bool {
        let Some(schedule) = self.date.as_mut() else {
            return false;
        };
        let now = Local::now();
        let last = now
            .checked_add_months(chrono::Months::new(12))
            .unwrap_or(now)
            - chrono::Duration::seconds(1);
        if schedule.calendar(
            root,
            "invitation-calendar",
            now.date_naive()..=last.date_naive(),
        ) {
            return true;
        }
        let dialog = join::dialog(root, "invitation-expiry").show(root.ctx(), |ui| {
            let r = ui.allocate_exact_size(vec2(364., 197.), Sense::hover()).0;
            join::heading(
                ui,
                r,
                tr("lng_group_invite_expire_after", "Сбросить ссылку после"),
            );
            let (value, enter) = schedule.restriction_fields(ui, r.min, now);
            let value = value
                .and_then(|v| Local.from_local_datetime(&v).earliest())
                .filter(|v| *v >= now + chrono::Duration::seconds(10) && *v <= last)
                .and_then(|v| {
                    i32::try_from(server_time() + (v.timestamp() - now.timestamp())).ok()
                });
            let (save, cancel) =
                join::footer(ui, r, tr("lng_settings_save", "Сохранить"), value.is_some());
            (cancel, if save || enter { value } else { None })
        });
        if dialog.inner.0 || dialog.should_close() {
            self.date = None;
        } else if let Some(t) = dialog.inner.1 {
            self.chosen_date = Some(t);
            self.expiry = Expiry::At(t);
            self.date = None;
        }
        true
    }
    fn save_count(&mut self) -> bool {
        let Some(n) = self
            .count
            .as_ref()
            .and_then(|s| s.parse::<i32>().ok())
            .filter(|v| (1..=MAX_USES).contains(v))
        else {
            self.invalid = true;
            self.focus = true;
            return false;
        };
        self.limit = Some(n);
        self.chosen_limit = Some(n);
        self.count = None;
        true
    }
    pub(super) fn count_box(&mut self, ui: &mut egui::Ui) {
        title(
            ui,
            tr("lng_group_invite_expire_after", "Сбросить ссылку после"),
        );
        let rect = space(ui, 71.).shrink2(vec2(24., 0.));
        let Some(value) = &mut self.count else {
            return;
        };
        let previous = value.clone();
        let enter = input(
            ui,
            rect,
            value,
            tr("lng_group_invite_custom_limit", "Введите нужное число"),
            &mut self.focus,
            &mut self.invalid,
            6,
        );
        value.retain(|c| c.is_ascii_digit());
        if value.parse::<i32>().is_ok_and(|n| n > MAX_USES) {
            *value = previous;
        }
        let (save, cancel) = visibility::footer(
            ui,
            tr("lng_settings_save", "Сохранить"),
            tr("lng_cancel", "Отмена"),
            true,
        );
        if cancel {
            self.count = None;
        } else if save || enter {
            self.save_count();
        }
    }
    fn rows(&mut self, ui: &mut egui::Ui) {
        subheading(ui, tr("lng_group_invite_expire_title", "Срок действия"));
        for choice in self.date_choices() {
            if radio(ui, &choice.label(), self.expiry == choice) {
                self.expiry = choice;
            }
        }
        if radio(ui, tr("lng_group_invite_expire_custom", "Другой"), false) {
            self.open_date();
        }
        ui.add_space(6.);
        divider_text(
            ui,
            tr(
                "lng_group_invite_expire_about",
                "Вы можете выбрать срок действия для этой ссылки.",
            ),
        );
        if self.approval {
            return;
        }
        subheading(
            ui,
            tr("lng_group_invite_usage_title", "Число пользователей"),
        );
        if radio(
            ui,
            tr("lng_group_invite_usage_any", "Без ограничений"),
            self.limit.is_none(),
        ) {
            self.limit = None;
        }
        for n in self.limit_choices() {
            if radio(ui, &decimal_count(n), self.limit == Some(n)) {
                self.limit = Some(n);
            }
        }
        if radio(ui, tr("lng_group_invite_usage_custom", "Другое"), false) {
            self.count = Some(self.limit.map(|n| n.to_string()).unwrap_or_default());
            self.focus = true;
            self.invalid = false;
        }
        ui.add_space(6.);
        divider_text(
            ui,
            tr(
                "lng_group_invite_usage_about",
                "Вы можете выбрать, сколько пользователей смогут присоединиться по этой ссылке.",
            ),
        );
    }
    fn subscription(&mut self, ui: &mut egui::Ui, charge: Charge) -> Option<Action> {
        let locked = self.locked();
        let mut notice = None;
        ui.add_space(6.);
        let mut value = self.paid;
        privacy::toggle(
            ui,
            tr("lng_group_invite_subscription", "Ежемесячная плата"),
            &mut value,
        );
        if value != self.paid {
            if locked {
                notice = Some(Action::Notice(
                    tr(
                        "lng_group_invite_subscription_toast",
                        "Чтобы изменить плату за подписку, создайте новую ссылку с другой ценой.",
                    )
                    .into(),
                ));
            } else {
                self.paid = value;
                self.approval = false;
                self.focus_credits = value;
                self.fee_error = false;
            }
        }
        ui.add_space(6.);
        if self.paid {
            let r = space(ui, 43.).shrink2(vec2(24., 0.));
            let center = r.min + vec2(9., 15.);
            settings_store::affiliate_star(ui, Rect::from_center_size(center, Vec2::splat(18.)));
            let mut area =
                Rect::from_min_size(r.min + vec2(23., 4.), vec2((r.width() - 23.).max(12.), 22.));
            let value = self.credits.parse::<i64>().unwrap_or_default();
            if value > 0 && charge.withdraw_x1000 > 0 {
                let cents = (value * i64::from(charge.withdraw_x1000) + 500) / 1000;
                let price = tr("lng_group_invite_subscription_price", "~{cost} в месяц").replace(
                    "{cost}",
                    &format!("\u{24}{}.{:02}", cents / 100, cents % 100),
                );
                let bounds = ui.painter().text(
                    area.right_center(),
                    Align2::RIGHT_CENTER,
                    price,
                    FontId::proportional(13.),
                    color("windowSubTextFg"),
                );
                area.max.x = (bounds.left() - 8.).max(area.min.x + 12.);
            }
            let response = {
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
                if locked {
                    child.disable();
                }
                let ui = &mut child;
                let response = ui.place(
                    area,
                    egui::TextEdit::singleline(&mut self.credits)
                        .id(ui.scope_id().with("fee"))
                        .char_limit(10)
                        .hint_text(tr(
                            "lng_group_invite_subscription_ph",
                            "Количество звёзд в месяц",
                        ))
                        .frame(egui::Frame::NONE)
                        .margin(egui::Margin::ZERO)
                        .font(FontId::proportional(14.))
                        .desired_width(area.width()),
                );
                if !locked
                    && (input_menu::show(&response, &mut self.credits, 10) || response.changed())
                {
                    self.credits.retain(|v| v.is_ascii_digit());
                    if self
                        .credits
                        .parse::<i64>()
                        .is_ok_and(|n| n > i64::from(charge.subscription_max))
                    {
                        self.credits = charge.subscription_max.to_string();
                    }
                    self.fee_error = false;
                }
                response
            };
            if std::mem::take(&mut self.focus_credits) {
                response.request_focus();
                if self.fee_error {
                    response.scroll_to_me(None);
                }
            }
            let ink = if self.fee_error {
                "attentionButtonFg"
            } else if response.has_focus() {
                "windowActiveTextFg"
            } else {
                "inputBorderFg"
            };
            ui.painter().hline(
                r.x_range(),
                r.top() + 30.,
                (if response.has_focus() { 2. } else { 1. }, color(ink)),
            );
        }
        let text = tr(
            "lng_group_invite_subscription_about",
            "Вы можете сделать подписку на канал платной для пользователей, присоединившихся по этой ссылке. {link}",
        );
        let link = tr(
            "lng_group_invite_subscription_about_link",
            "Подробнее{emoji}",
        )
        .replace("{emoji}", "›");
        let (before, after) = text.split_once("{link}").unwrap_or((text, ""));
        if crate::ui::appearance::divider_text_with_inline_link(ui, before, &link, after) {
            ui.ctx()
                .open_url(egui::OpenUrl::new_tab("https://telegram.org/tos/stars"));
        }
        notice
    }
    pub(super) fn show(&mut self, ui: &mut egui::Ui, data: &Manage) -> Option<Action> {
        let public = data.public_link().is_some();
        let locked = public && !data.join_request;
        let mut notice = None;
        if self.locked() || (!public && data.broadcast && self.original.is_none()) {
            notice = self.subscription(ui, data.charge);
        }
        if !self.locked() {
            self.rows(ui);
            ui.add_space(6.);
            let mut value = self.approval;
            let action = if data.broadcast {
                tr(
                    "lng_group_invite_request_approve_channel",
                    "Заявки на вступление",
                )
            } else {
                tr("lng_group_invite_request_approve", "Заявки на вступление")
            };
            privacy::toggle(ui, action, &mut value);
            if !locked && value != self.approval {
                self.approval = value;
                self.paid = false;
                self.fee_error = false;
            }
            ui.add_space(6.);
            let text = match (data.broadcast, locked, self.approval) {
                (true, true, _) => tr(
                    "lng_group_invite_about_approve_disabled_channel",
                    "Опция недоступна, поскольку публичная ссылка позволяет любому пользователю подписаться на канал.",
                ),
                (false, true, _) => tr(
                    "lng_group_invite_about_approve_disabled",
                    "Опция недоступна, поскольку публичная ссылка позволяет любому пользователю вступить в группу и отправлять сообщения.",
                ),
                (true, _, true) => tr(
                    "lng_group_invite_about_approve_channel",
                    "Новые подписчики смогут присоединиться к каналу только после одобрения заявки администратором.",
                ),
                (true, _, false) => tr(
                    "lng_group_invite_about_no_approve_channel",
                    "Новые подписчики смогут присоединиться к каналу без дополнительной проверки администраторами.",
                ),
                (false, _, true) => tr(
                    "lng_group_invite_about_approve",
                    "Новые участники смогут вступить в группу только после одобрения заявки администратором.",
                ),
                (false, _, false) => tr(
                    "lng_group_invite_about_no_approve",
                    "Новые участники смогут вступить в группу без дополнительной проверки администраторами.",
                ),
            };
            divider_text(ui, text);
        }
        let mut bounds = space(ui, 73.);
        bounds.min.x += 22.;
        bounds.max.x -= 10.;
        input(
            ui,
            bounds,
            &mut self.name,
            tr("lng_group_invite_label_header", "Название (необязательно)"),
            &mut false,
            &mut false,
            32,
        );
        editor::clamp_utf16(&mut self.name, 32);
        divider_text(
            ui,
            tr(
                "lng_group_invite_label_about",
                "Название ссылки будут видеть только администраторы.",
            ),
        );
        notice
    }
}

fn subheading(ui: &mut egui::Ui, text: &str) {
    let r = space(ui, 41.);
    ui.painter().text(
        r.min + vec2(22., 23.),
        Align2::LEFT_CENTER,
        text,
        semibold(14.),
        color("windowActiveTextFg"),
    );
}
fn radio(ui: &mut egui::Ui, text: &str, on: bool) -> bool {
    let r = space(ui, 38.);
    let galley =
        ui.painter()
            .layout_no_wrap(text.into(), FontId::proportional(13.), color("windowFg"));
    let start = r.left_center() + vec2(22., 0.);
    let hit = ui
        .interact(
            Rect::from_min_size(start - vec2(0., 11.), vec2(32. + galley.size().x, 22.)),
            ui.next_auto_id().with(text),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    controls::paint_radio(ui, hit.id, start + vec2(11., 0.), on);
    ui.painter().galley(
        start + vec2(32., -galley.size().y * 0.5),
        galley,
        color("windowFg"),
    );
    hit.clicked()
}
fn input(
    ui: &mut egui::Ui,
    r: Rect,
    text: &mut String,
    placeholder: &str,
    focus: &mut bool,
    invalid: &mut bool,
    limit: usize,
) -> bool {
    let point = r.min + vec2(0., if limit == 32 { 43. } else { 46. });
    let area = Rect::from_center_size(egui::pos2(r.center().x, point.y), vec2(r.width(), 24.));
    let id = ui.scope_id().with(("invite-field", limit));
    let hit = ui.place(
        area,
        egui::TextEdit::singleline(text)
            .id(id)
            .margin(egui::Margin::ZERO)
            .frame(egui::Frame::NONE)
            .font(FontId::proportional(14.))
            .char_limit(limit)
            .desired_width(area.width()),
    );
    if input_menu::show(&hit, text, limit) || hit.changed() {
        *invalid = false;
    }
    if std::mem::take(focus) {
        hit.request_focus();
    }
    let active = hit.has_focus();
    let shade = if *invalid {
        "attentionButtonFg"
    } else if active {
        "windowActiveTextFg"
    } else {
        "windowSubTextFg"
    };
    let raised = active || !text.is_empty();
    ui.painter().text(
        point - vec2(0., if raised { 20. } else { 0. }),
        Align2::LEFT_CENTER,
        placeholder,
        if raised {
            FontId::proportional(13.)
        } else {
            FontId::proportional(14.)
        },
        color(shade),
    );
    ui.painter().hline(
        r.x_range(),
        point.y + 17.,
        (
            if active { 2. } else { 1. },
            color(if active || *invalid {
                shade
            } else {
                "inputBorderFg"
            }),
        ),
    );
    hit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn submit(f: &Form) -> Box<Draft> {
        let Request::Save(d) = f.request(None, 2500).expect("valid invitation") else {
            panic!("expected a save")
        };
        d
    }
    #[test]
    fn invite_form_keeps_exact_expiry_and_honors_approval_and_usage_limits() {
        let at = server_time() as i32 + 2 * DAY + 17;
        let mut l = sample_link(false);
        l.expire_date = Some(at);
        l.usage_limit = Some(123);
        let mut f = Form::new(Some(&l));
        assert_eq!(
            f.date_choices(),
            vec![
                Expiry::Unlimited,
                Expiry::After(HOUR),
                Expiry::After(DAY),
                Expiry::At(at),
                Expiry::After(WEEK)
            ]
        );
        assert_eq!(f.limit_choices(), vec![1, 10, 100, 123]);
        let d = submit(&f);
        assert_eq!(
            (d.expire_date, d.usage_limit, d.approval),
            (Some(at), Some(123), false)
        );
        f.approval = true;
        assert!(submit(&f).approval);
        assert_eq!(submit(&f).usage_limit, None);
        f.approval = false;
        for s in ["", "0", "-2", "200001", "3.5"] {
            f.count = Some(s.into());
            assert!(!f.save_count());
            assert_eq!(f.limit, Some(123));
        }
        for (n, choices) in [
            (5, vec![1, 5, 10, 100]),
            (10, vec![1, 10, 100]),
            (200000, vec![1, 10, 100, 200000]),
        ] {
            f.count = Some(n.to_string());
            assert!(f.save_count());
            assert_eq!(f.limit_choices(), choices);
            assert_eq!(submit(&f).usage_limit, Some(n));
        }
    }
    #[test]
    fn invite_fee_never_charges_after_switching_back_to_free_link() {
        let mut f = Form::new(None);
        f.paid = true;
        assert!(f.request(None, 2500).is_none());
        f.credits = "2501".into();
        assert!(f.request(None, 2500).is_none());
        f.credits = "2500".into();
        assert_eq!(submit(&f).subscription, Some(2500));
        f.paid = false;
        assert!(submit(&f).subscription.is_none());
        f.approval = true;
        assert!(submit(&f).approval);
        assert!(submit(&f).subscription.is_none());
    }
}

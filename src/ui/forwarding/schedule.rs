//! menu_send.cpp, history_view_schedule_box.cpp, choose_date_time.cpp
use super::*;
use chrono::{DateTime, Duration, Local, Months, NaiveDateTime, TimeZone};
use grammers_client::peer::Peer;
use grammers_tl_types::enums as e;

const ONLINE: i32 = 0x7ffffffe;
const REPEAT: [(i32, &str); 8] = [
    (0, "Никогда"),
    (1, "Ежедневно"),
    (7, "Еженедельно"),
    (14, "Раз в 2 недели"),
    (30, "Ежемесячно"),
    (91, "Раз в 3 месяца"),
    (182, "Раз в 6 месяцев"),
    (365, "Ежегодно"),
];

macro_rules! mask {
    ($ui:expr,$name:literal) => {
        appearance::source_texture(
            $ui,
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                $name,
                ".png"
            )),
        )
    };
}

pub(in crate::ui) enum Entry {
    None,
    Send(Options),
    When,
}
pub(in crate::ui) enum Decision {
    Stay,
    Cancel,
    Send(Options),
}
pub(in crate::ui) struct When {
    time: join::Schedule,
    reminder: bool,
    silent: bool,
    repeat: usize,
    promo: bool,
    online: bool,
    can_repeat: bool,
}

// The directory may still be loading, or its UserStatus can be older
// than updateUserStatus. Prefer the session's dialog (as in the top bar).
fn conditions(app: &App, ids: &[i64]) -> (bool, bool) {
    use crate::model::{ChatKind, Presence};
    let mut paid = false;
    let mut can_wait = !ids.is_empty();
    for &id in ids {
        let peer = app
            .directory
            .peers
            .iter()
            .find(|p| p.id().bot_api_dialog_id() == Some(id));
        let user = match peer {
            Some(Peer::User(u)) => Some(u),
            _ => None,
        };
        let chat = app
            .chats
            .iter()
            .chain(&app.archived_chats)
            .find(|c| c.id == id);
        let price=chat.is_some_and(|c|c.marks.paid_messages)
            || user.is_some_and(|u|matches!(&u.raw,e::User::User(raw) if raw.send_paid_messages_stars.is_some_and(|n|n>0)));
        paid |= price;
        let visible = chat.and_then(|c| c.presence).map_or_else(
            || {
                user.is_some_and(|u| {
                    matches!(
                        u.status(),
                        e::UserStatus::Offline(_) | e::UserStatus::Online(_)
                    )
                })
            },
            |s| matches!(s, Presence::Online { .. } | Presence::Offline { .. }),
        );
        can_wait &= id > 0
            && id != app.account.id
            && !matches!(id, 333000 | 777000)
            && !price
            && visible
            && !chat.is_some_and(|c| c.kind != ChatKind::Private || c.bot || c.marks.inaccessible)
            && !user
                .is_some_and(|u| u.is_bot() || matches!(&u.raw,e::User::User(raw) if raw.deleted));
    }
    (paid, can_wait)
}

pub(in crate::ui) fn menu(ui: &mut egui::Ui, app: &App, ids: &[i64]) -> Entry {
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 11.), Sense::hover());
    ui.painter()
        .hline(bar.x_range(), bar.center().y, (1., color("shadowFg")));
    actions(ui, app, ids)
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(in crate::ui) enum Choice {
    Sound(bool),
    When,
    Online,
}
impl Choice {
    pub(in crate::ui) fn action(self) -> Entry {
        match self {
            Self::Sound(silent) => Entry::Send(Options {
                silent: Some(silent),
                ..Default::default()
            }),
            Self::When => Entry::When,
            Self::Online => Entry::Send(Options {
                schedule: Some(ONLINE),
                ..Default::default()
            }),
        }
    }
    pub(in crate::ui) fn icon(self) -> &'static str {
        match self {
            Self::Sound(true) => "mute",
            Self::Sound(false) => "unmute",
            Self::When => "calendar",
            Self::Online => "send_when_online",
        }
    }
}

pub(in crate::ui) fn choices(app: &App, ids: &[i64]) -> Vec<(Choice, &'static str)> {
    let (paid, online) = conditions(app, ids);
    let me = ids == [app.account.id];
    let mut result = Vec::with_capacity(3);
    if !me && !(ids.len() == 1 && app.scheduled.active(ids[0])) {
        let silent = app
            .ayu
            .ghost_profile(app.account.id as u64)
            .reduce()
            .send_without_sound;
        result.push((
            Choice::Sound(!silent),
            if silent {
                tr("ayu_SendWithSound", "Отправить со звуком")
            } else {
                tr("lng_send_silent_message", "Отправить без звука")
            },
        ));
    }
    if !paid {
        result.push((
            Choice::When,
            if me {
                tr("lng_reminder_message", "Задать напоминание")
            } else {
                tr("lng_schedule_message", "Отправить позже")
            },
        ));
        if online {
            result.push((
                Choice::Online,
                tr("lng_scheduled_send_until_online", "Когда будет в сети"),
            ));
        }
    }
    result
}

pub(in crate::ui) fn standalone_width(ui: &egui::Ui, app: &App, ids: &[i64]) -> f32 {
    let labels = choices(app, ids)
        .into_iter()
        .map(|(_, label)| label)
        .collect::<Vec<_>>();
    crate::ui::peer_info::menu_width(ui, 156., &labels).min(300.)
}

pub(in crate::ui) fn actions(ui: &mut egui::Ui, app: &App, ids: &[i64]) -> Entry {
    for (choice, label) in choices(app, ids) {
        let icon = match choice {
            Choice::Sound(true) => mask!(ui, "menu/mute"),
            Choice::Sound(false) => mask!(ui, "menu/unmute"),
            Choice::When => mask!(ui, "menu/calendar"),
            Choice::Online => mask!(ui, "menu/send_when_online"),
        };
        if chats::menu_row(ui, Some(&icon), label, color("windowFg")).clicked() {
            ui.close();
            return choice.action();
        }
    }
    Entry::None
}

fn stamp(now: DateTime<Local>, at: NaiveDateTime) -> Option<i32> {
    let time = Local.from_local_datetime(&at).earliest()?;
    if time < now + Duration::seconds(10) || time >= now.checked_add_months(Months::new(12))? {
        return None;
    }
    i32::try_from(time.timestamp()).ok()
}

impl When {
    pub(in crate::ui) fn new(app: &App, ids: &[i64]) -> Self {
        Self {
            time: join::Schedule::starting((Local::now() + Duration::minutes(10)).naive_local()),
            reminder: ids == [app.account.id],
            silent: false,
            repeat: 0,
            promo: false,
            can_repeat: true,
            online: conditions(app, ids).1,
        }
    }
    pub(in crate::ui) fn at(&mut self, ts: i64, repeat: Option<i32>, silent: bool) {
        if ts != i64::from(crate::telegram::scheduled::ONLINE)
            && let Some(time) = DateTime::from_timestamp(ts, 0)
        {
            self.time = join::Schedule::starting(time.with_timezone(&Local).naive_local());
        }
        self.repeat = REPEAT
            .iter()
            .position(|(days, _)| Some(days * 86400) == repeat)
            .unwrap_or(0);
        self.silent = silent;
    }
    pub(in crate::ui) fn set_can_repeat(&mut self, enabled: bool) {
        self.can_repeat = enabled;
        if !enabled {
            self.repeat = 0;
        }
    }
    fn repetition(&mut self, ui: &mut egui::Ui, r: Rect, premium: bool) {
        let fg = color("windowFg");
        let label = tr("lng_schedule_repeat_label", "Повторять")
            .split('{')
            .next()
            .unwrap_or_default()
            .trim_end();
        let prefix = format!("{}: ", label.trim_end_matches(':'));
        let left = ui
            .painter()
            .layout_no_wrap(prefix, FontId::proportional(13.), fg);
        let selected = ui
            .painter()
            .layout_no_wrap(REPEAT[self.repeat].1.into(), semibold(13.), fg);
        let button = Rect::from_center_size(
            r.center_top() + vec2(0., 153.),
            vec2(left.size().x + selected.size().x + 43., 28.),
        );
        let hit = ui
            .interact(button, ui.scope_id().with("repeat"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(
            button,
            14.,
            color(if hit.hovered() {
                "windowBgRipple"
            } else {
                "windowBgOver"
            }),
        );
        let p = button.left_center() + vec2(12., -left.size().y * 0.5);
        let q = p + vec2(left.size().x, 0.);
        ui.painter().galley(p, left, fg);
        ui.painter().galley(q, selected, fg);
        let icon = if premium {
            mask!(ui, "arrows_select")
        } else {
            mask!(ui, "emoji/premium_lock")
        };
        paint_icon(
            ui.painter(),
            &icon,
            Rect::from_center_size(button.right_center() - vec2(16., 0.), icon.size_vec2()),
            color("windowSubTextFg"),
        );
        if !premium {
            if hit.clicked() {
                self.promo = true;
            }
            return;
        }
        egui::Popup::menu(&hit)
            .align(egui::RectAlign::TOP)
            .gap(6.)
            .frame(history_menu::history_popup_frame())
            .style(history_menu::menu_style)
            .show(|ui| {
                ui.set_width(156.);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                for (index, (_, title)) in REPEAT.iter().enumerate() {
                    if chats::menu_row(ui, None, title, color("windowFg")).clicked() {
                        self.repeat = index;
                        ui.close();
                    }
                }
            });
    }

    pub(in crate::ui) fn show(&mut self, root: &egui::Ui, app: &mut App) -> Decision {
        let now = Local::now();
        let first = now.date_naive();
        let last = first.checked_add_months(Months::new(12)).unwrap_or(first);
        if self.time.calendar(root, "forward-calendar", first..=last) {
            return Decision::Stay;
        }
        let popup = egui::Popup::is_any_open(root.ctx());
        let mut result = Decision::Stay;
        let modal = join::dialog(root, "forward-when").show(root.ctx(), |ui| {
            let (r, _) = ui.allocate_exact_size(
                vec2(364., if self.can_repeat { 231. } else { 189. }),
                Sense::hover(),
            );
            join::heading(
                ui,
                r,
                if self.reminder {
                    tr("lng_remind_title", "Время напоминания")
                } else {
                    tr("lng_schedule_title", "Время отправки")
                },
            );
            let hit = ui
                .interact(
                    Rect::from_center_size(r.right_top() + vec2(-24., 26.), Vec2::splat(42.)),
                    ui.scope_id().with("silent"),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if hit.clicked() {
                self.silent = !self.silent;
            }
            let bell = if self.silent {
                mask!(ui, "menu/mute")
            } else {
                mask!(ui, "menu/unmute")
            };
            paint_icon(
                ui.painter(),
                &bell,
                Rect::from_center_size(hit.rect.center(), Vec2::splat(24.)),
                color(if hit.hovered() {
                    "menuIconFgOver"
                } else {
                    "menuIconFg"
                }),
            );
            hit.on_hover_text(if self.silent {
                "Отправить со звуком"
            } else {
                "Отправить без звука"
            });
            let (at, enter) = self.time.fields(ui, r.min, now);
            let date = at.and_then(|at| stamp(now, at));
            if self.can_repeat {
                self.repetition(ui, r, app.account.premium);
            }
            let bar = Rect::from_min_max(r.left_bottom() - vec2(0., 54.), r.max);
            let (send, left) = crate::ui::channel_settings::footer_response(
                ui,
                bar,
                r.right() - 10.,
                tr("lng_schedule_button", "Запланировать"),
                date.is_some(),
                false,
            );
            if crate::ui::channel_settings::modal_footer_button(ui, bar, left - 6., "Отмена", true)
                .0
            {
                result = Decision::Cancel;
            }
            if self.online {
                egui::Popup::context_menu(&send)
                    .frame(history_menu::history_popup_frame())
                    .show(|ui| {
                        ui.set_width(230.);
                        if chats::menu_row(
                            ui,
                            Some(&mask!(ui, "menu/send_when_online")),
                            tr("lng_scheduled_send_until_online", "Когда будет в сети"),
                            color("windowFg"),
                        )
                        .clicked()
                        {
                            result = Decision::Send(Options {
                                schedule: Some(ONLINE),
                                silent: Some(self.silent),
                                ..Default::default()
                            });
                            ui.close();
                        }
                    });
            }
            if (send.clicked() || enter)
                && !popup
                && let Some(timestamp) = date
            {
                let days = REPEAT[self.repeat].0;
                result = Decision::Send(Options {
                    schedule: Some(timestamp),
                    repeat: (app.account.premium && days > 0).then_some(days * 86400),
                    silent: Some(self.silent || ui.input(|i| i.modifiers.ctrl)),
                    direct: None,
                });
            }
        });
        if self.promo {
            app.open_settings(crate::ui::SettingsPage::Premium);
            self.promo = false;
            return Decision::Cancel;
        }
        if modal.should_close() && !popup {
            Decision::Cancel
        } else {
            result
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn until_online_follows_live_dialog_without_directory_and_honours_rights() {
        use crate::model::Presence;
        let ctx = egui::Context::default();
        let mut app = App::isolated(&ctx);
        app.account.id = 7;
        let live = Presence::Online {
            expires: 2_000_000_000,
        };
        let mut chat = crate::app::test_dialog(8);
        chat.presence = Some(live);
        app.chats.push(chat);
        let online = |app: &App, id| {
            choices(app, &[id])
                .iter()
                .any(|(k, _)| *k == Choice::Online)
        };
        assert!(online(&app, 8));
        app.chats[0].presence = Some(Presence::Offline {
            was_online: 1_800_000_000,
        });
        assert!(online(&app, 8));
        for hidden in [
            Presence::Recently,
            Presence::LastMonth,
            Presence::LastWeek,
            Presence::Unknown,
        ] {
            app.chats[0].presence = Some(hidden);
            assert!(!online(&app, 8));
        }
        app.chats[0].presence = Some(live);
        app.chats[0].bot = true;
        assert!(!online(&app, 8));
        app.chats[0].bot = false;
        app.chats[0].marks.paid_messages = true;
        assert_eq!(conditions(&app, &[8]), (true, false));
        assert!(
            !choices(&app, &[8])
                .iter()
                .any(|(key, _)| matches!(key, Choice::When | Choice::Online))
        );
        app.chats[0].marks.paid_messages = false;
        app.archived_chats.push(app.chats.pop().unwrap());
        assert!(online(&app, 8));
        for id in [7, 333000, 777000, -11] {
            app.archived_chats[0].id = id;
            assert!(!online(&app, id));
        }
    }
    #[test]
    fn schedules_have_ten_second_floor_and_exclusive_one_year_limit() {
        let now = Local
            .with_ymd_and_hms(2026, 1, 16, 10, 0, 0)
            .single()
            .unwrap();
        assert_eq!(stamp(now, (now + Duration::seconds(9)).naive_local()), None);
        assert!(stamp(now, (now + Duration::seconds(10)).naive_local()).is_some());
        assert_eq!(stamp(now, (now + Months::new(12)).naive_local()), None);
        assert_eq!(
            REPEAT.map(|(days, _)| days),
            [0, 1, 7, 14, 30, 91, 182, 365]
        );
    }
}

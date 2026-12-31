//! Calendar in the ID row. A profile load or a hover never contacts an inline bot.
use super::*;
use crate::telegram::peer_info::dates::{self as backend, Date, Meaning};
use chrono::{Datelike, NaiveDate};

#[derive(Default)]
pub(super) struct State {
    pub(super) pending: Option<u64>,
    value: Option<Date>,
    visible: bool,
}

impl State {
    pub(super) fn dismiss(&mut self) {
        self.visible = false;
    }

    pub(super) fn receive(&mut self, result: Result<Page, String>) {
        self.pending = None;
        self.value = match result {
            Ok(Page::ProfileDate(value)) => value,
            _ => None,
        };
        self.visible = self.value.is_some();
    }
}

fn available(chat: &Chat, info: Option<&Info>) -> bool {
    chat.id != 0
        && chat.kind != ChatKind::Archive
        && !chat.bot
        && !info.is_some_and(|i| i.bot.is_some())
        && (chat.id < 0 || chat.id % 1000 != 0)
}

pub(super) fn activate(app: &mut RAyugramApp, chat: &Chat) {
    let info = app.peer_info.result.as_ref().and_then(|r| r.as_ref().ok());
    if app.peer_info.chat != Some(chat.id)
        || app.ayu.streamer_mode
        || app.ayu.show_peer_id == PeerIdDisplay::Hidden
        || !available(chat, info)
        || app.peer_info.profile_date.pending.is_some()
    {
        return;
    }
    let state = &mut app.peer_info.profile_date;
    if state.value.is_some() {
        state.visible = true;
        return;
    }
    let created = info.and_then(|i| i.date);
    if PeerId::from_bot_api_dialog_id(chat.id)
        .is_some_and(|id| id.kind() == grammers_session::types::PeerKind::Chat)
    {
        state.receive(Ok(Page::ProfileDate(backend::creation(created))));
    } else {
        request(
            app,
            chat.id,
            Request::ProfileDate {
                account: app.account.id,
                created,
            },
        );
    }
}

fn day_text(day: NaiveDate, today: NaiveDate) -> String {
    let gap = (day.year() - today.year()) * 12 + day.month() as i32 - today.month() as i32;
    let year = if gap.abs() <= 3 {
        day.year()
    } else {
        today.year()
    };
    day.and_hms_opt(12, 0, 0)
        .and_then(|d| d.and_local_timezone(Local).earliest())
        .map(|date| crate::model::full_day(date, year))
        .unwrap_or_default()
}

fn label(name: &str, own: bool, date: Date, today: NaiveDate) -> egui::text::LayoutJob {
    let mut result = egui::text::LayoutJob::default();
    let mut add = |s: &str, bold| {
        let font = if bold {
            crate::ui::theme::semibold(12.)
        } else {
            FontId::proportional(12.)
        };
        result.append(s, 0., egui::TextFormat::simple(font, color("toastFg")));
    };
    match date.meaning {
        Meaning::Joined => {
            add("Вы присоединились к ", false);
            add(name, true);
            add(" ", false);
        }
        Meaning::Created => {
            add(name, true);
            add(" создан ", false);
        }
        meaning => {
            if own {
                add("Вы создали аккаунт ", false);
            } else {
                add(name, true);
                add(" создал(а) аккаунт ", false);
            }
            add(
                match meaning {
                    Meaning::Earlier => "раньше ",
                    Meaning::Later => "позже ",
                    _ => "примерно ",
                },
                false,
            );
        }
    }
    add(&day_text(date.day, today), true);
    add(".", false);
    result
}

pub(super) fn button(
    ui: &egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    info: Option<&Info>,
    row: Rect,
    actions: &mut Vec<Action>,
) {
    if !available(chat, info) {
        return;
    }
    let center = row.right_center() + vec2(-32., 7.);
    let rect = Rect::from_center_size(center, Vec2::splat(34.));
    let id = ui.scope_id().with(("profile-date", chat.id));
    let hit = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.is_pointer_button_down_on() {
        ui.painter()
            .circle_filled(center, 17., color("windowBgOver"));
    }
    paint(ui, "menu/calendar", center);
    if hit.clicked() {
        actions.push(Action::ProfileDate);
    }
    let state = &app.peer_info.profile_date;
    if chat.id > 0 && state.value.is_none() && state.pending.is_none() {
        let service = backend::service(app.account.id).1;
        hit.on_hover_text(format!("Дата регистрации · запрос по ID к @{service}"));
    }
    let Some(value) = state.value.filter(|_| ui.is_rect_visible(rect)) else {
        return;
    };
    let opacity = ui
        .ctx()
        .animate_bool_with_time(id.with("visible"), state.visible, 0.2);
    if opacity <= 0. {
        return;
    }
    let mut painter = ui
        .ctx()
        .layer_painter(egui::LayerId::new(egui::Order::Tooltip, id.with("tip")));
    painter.set_opacity(opacity);
    let screen = ui.ctx().content_rect();
    let mut job = label(
        app.chat_display_title(chat),
        chat.id == app.account.id,
        value,
        Local::now().date_naive(),
    );
    job.wrap.max_width = (screen.width() - 24.).clamp(20., 400.);
    let galley = painter.layout_job(job);
    let size = galley.size().ceil() + vec2(20., 8.);
    let x = (center.x - size.x * 0.5)
        .min(screen.max.x - 4. - size.x)
        .max(screen.min.x);
    let y = (rect.min.y - size.y - 8.).max(screen.min.y);
    let bubble = Rect::from_min_size(pos2(x.round(), y), size);
    let anchor = pos2(
        center.x.clamp(bubble.left() + 8., bubble.right() - 8.),
        bubble.bottom(),
    );
    let bg = color("toastBg");
    painter.rect_filled(bubble, 4., bg);
    painter.add(egui::Shape::convex_polygon(
        vec![
            anchor - vec2(4., 0.),
            anchor + vec2(0., 4.),
            anchor + vec2(4., 0.),
        ],
        bg,
        Stroke::NONE,
    ));
    painter.galley(bubble.min + vec2(10., 3.), galley, color("toastFg"));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calendar_respects_service_ids_and_does_not_filter_channel_numbers() {
        let mut peer = crate::app::test_dialog(777000);
        assert!(!available(&peer, None));
        peer.id = -1_000_000_001_000;
        assert!(available(&peer, None));
        peer.id = 41;
        peer.bot = true;
        assert!(!available(&peer, None));
    }
    #[test]
    fn join_date_has_two_emphasized_ranges_and_obeys_the_new_year_rule() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 27).unwrap();
        let date = Date {
            day: NaiveDate::from_ymd_opt(2025, 6, 6).unwrap(),
            meaning: Meaning::Joined,
        };
        let text = label("Канал", false, date, today);
        assert_eq!(text.text, "Вы присоединились к Канал 6 июня 2025.");
        assert_eq!(
            text.sections[1].format.font_id,
            crate::ui::theme::semibold(12.)
        );
        assert_eq!(
            text.sections[3].format.font_id,
            crate::ui::theme::semibold(12.)
        );
        assert_eq!(
            day_text(NaiveDate::from_ymd_opt(2027, 3, 8).unwrap(), today),
            "8 марта"
        );
        assert_eq!(
            day_text(NaiveDate::from_ymd_opt(2027, 4, 8).unwrap(), today),
            "8 апреля 2027"
        );
    }
    #[test]
    fn explicit_action_only_routes_its_token_and_reuses_the_date_within_one_card() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.account.id = 7;
        let peer = crate::app::test_dialog(43);
        open_link(&mut app, peer.clone());
        assert!(app.peer_info.profile_date.pending.is_none());
        app.ayu.streamer_mode = true;
        activate(&mut app, &peer);
        assert!(app.peer_info.profile_date.pending.is_none());
        app.ayu.streamer_mode = false;
        app.ayu.show_peer_id = PeerIdDisplay::TelegramApi;
        activate(&mut app, &peer);
        let token = app.peer_info.profile_date.pending.unwrap();
        assert!(app.peer_info.awaiting(token));
        activate(&mut app, &peer);
        let reply = || {
            Ok(Page::ProfileDate(Some(Date {
                day: NaiveDate::from_ymd_opt(2025, 6, 6).unwrap(),
                meaning: Meaning::Earlier,
            })))
        };
        app.peer_info.receive_page(token + 1, reply());
        assert!(!app.peer_info.profile_date.visible);
        app.peer_info.receive_page(token, reply());
        assert!(app.peer_info.profile_date.visible);
        app.peer_info.profile_date.dismiss();
        activate(&mut app, &peer);
        assert!(app.peer_info.profile_date.visible && app.peer_info.profile_date.pending.is_none());
        open_link(&mut app, crate::app::test_dialog(44));
        assert!(app.peer_info.profile_date.value.is_none());
    }
}

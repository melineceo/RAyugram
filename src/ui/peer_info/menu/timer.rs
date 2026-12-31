//! Window::Filler::addTTLSubmenu, TTLMenu::TTLValidator and Controls::TTLButton.
//! The composer opens only the picker. A profile keeps its place under the box.
use super::super::{State, decorations, load};
use super::{
    Action, Chat, ChatKind, DAY, Info, MenuClick, MenuIcon, MenuRights, RAyugramApp as App,
    TTL_DAYS, View, color, history_menu, menu_row, ttl_wheel,
};
use crate::{
    telegram::{
        filters::TimerAccess,
        history_menu::{Request, TimerChange},
        settings_security::labels::{counted, tr},
    },
    ui::{appearance, calls::join, channel_settings, channel_tools, theme},
};
use eframe::egui::{self, Align2, FontId, Rect, Sense, Vec2, vec2};
use std::time::Instant;

#[derive(Clone, Copy)]
pub(in crate::ui::peer_info) struct Draft {
    change: TimerChange,
    pub(in crate::ui::peer_info) direct: bool,
    touched: bool,
}

fn nearest(value: i32) -> i32 {
    TTL_DAYS
        .into_iter()
        .map(|n| n * DAY)
        .min_by_key(|&period| (period.abs_diff(value), std::cmp::Reverse(period)))
        .unwrap_or(DAY)
}

impl Draft {
    fn new(app: &App, chat: i64, ttl: i32, direct: bool) -> Self {
        Self {
            change: TimerChange {
                account: app.account.id,
                generation: app.auth_generation,
                chat,
                period: nearest(ttl),
            },
            direct,
            touched: false,
        }
    }
}

fn allowed(app: &App, chat: &Chat, info: Option<&Info>, rights: Option<MenuRights>) -> bool {
    if chat.direct_messages
        || chat.marks.inaccessible
        || chat.id == app.account.id
        || matches!(chat.id, 0 | 777000 | 333000 | 489000 | 1271266957)
    {
        return false;
    }
    let access = match chat.kind {
        ChatKind::Private => info
            .and_then(|i| i.user.as_deref())
            .map(TimerAccess::from_peer)
            .or_else(|| app.filter_dialogs.get(&chat.id).map(|m| m.timer_access))
            .unwrap_or_else(|| {
                if info.is_some_and(|i| i.bot.is_some()) {
                    TimerAccess::Personal
                } else {
                    TimerAccess::Hidden
                }
            }),
        ChatKind::Channel | ChatKind::Group => TimerAccess::Group,
        _ => return false,
    };
    let premium = app
        .profile
        .as_ref()
        .map_or(app.account.premium, |me| me.premium);
    let rights = info
        .and_then(|i| i.rights)
        .or(rights)
        .or_else(|| channel_tools::menu_rights(app, chat.id));
    access.can_select(premium, rights) == Some(true)
}

pub(super) fn current(
    app: &App,
    chat: &Chat,
    info: &Info,
    rights: Option<MenuRights>,
) -> Option<i32> {
    info.ttl_period
        .filter(|_| allowed(app, chat, Some(info), rights))
}

fn loaded(app: &App, chat: &Chat) -> Option<i32> {
    if app.peer_info.chat != Some(chat.id) {
        return None;
    }
    let info = app.peer_info.result.as_ref()?.as_ref().ok()?;
    current(app, chat, info, None)
}

pub(super) fn row(ui: &mut egui::Ui, app: &App, period: i32) -> bool {
    let title = tr("lng_manage_messages_ttl_menu", "Автоудаление");
    let response = menu_row(
        ui,
        app.assets.menu.get(&MenuIcon::TimedDelete),
        title,
        color("windowFg"),
    );
    if period > 0 {
        ui.painter().text(
            response.rect.right_center() - vec2(17., 0.),
            Align2::RIGHT_CENTER,
            tiny_period(period),
            FontId::proportional(13.),
            color("windowSubTextFg"),
        );
    }
    response.menu_click()
}

pub(in crate::ui::peer_info) fn begin(app: &mut App, chat: &Chat) -> bool {
    let Some(ttl) = loaded(app, chat) else {
        return false;
    };
    app.peer_info.timer = Some(Draft::new(app, chat.id, ttl, false));
    true
}

pub(in crate::ui) fn open_ttl(app: &mut App, chat: &Chat, ttl: i32) {
    if !allowed(app, chat, None, None) {
        app.status_notice = Some((ttl_notice(ttl, chat.broadcast), Instant::now()));
        return;
    }
    load(app, chat.id, Some(chat.clone()));
    app.peer_info.view = View::Ttl;
    app.peer_info.timer = Some(Draft::new(app, chat.id, ttl, true));
}

// GetFull* may arrive after the first wheel gesture. Refresh the selection
// only if the user has not moved it yet. No overview or member list is needed.
pub(in crate::ui::peer_info) fn receive(app: &mut App, id: i64, result: Result<Info, String>) {
    let Some(mut draft) = app.peer_info.timer else {
        return;
    };
    if app.peer_info.chat != Some(id)
        || !draft.change.valid(app.account.id, app.auth_generation, id)
    {
        return;
    }
    let Some(chat) = app.peer_info.linked.as_ref().filter(|chat| chat.id == id) else {
        return;
    };
    let info = match result {
        Ok(info) => info,
        Err(error) => {
            app.status_notice = Some((error, Instant::now()));
            cancel(app);
            return;
        }
    };
    let Some(ttl) = current(app, chat, &info, None) else {
        if let Some(ttl) = info.ttl_period {
            app.status_notice = Some((ttl_notice(ttl, chat.broadcast), Instant::now()));
        }
        cancel(app);
        return;
    };
    if !draft.touched {
        draft.change.period = nearest(ttl);
    }
    app.peer_info.timer = Some(draft);
    app.peer_info.result = Some(Ok(info));
    super::super::ttl_updated(app, id, ttl);
}

pub(in crate::ui::peer_info) fn cancel(app: &mut App) {
    if app.peer_info.timer.take().is_some_and(|d| d.direct) {
        app.peer_info = State::default();
    } else {
        app.peer_info.view = View::Details;
    }
}

pub(in crate::ui::peer_info) fn save(app: &mut App, chat: &Chat, period: i32) {
    if app.worker.is_none() || history_menu::busy(app) || app.peer_info.view != View::Ttl {
        return;
    }
    let Some(draft) = app.peer_info.timer else {
        return;
    };
    let Some(current) = loaded(app, chat) else {
        return;
    };
    if (period == 0 && current == 0) || (period != 0 && draft.change.period != period) {
        return;
    }
    let change = TimerChange {
        period,
        ..draft.change
    };
    if !change.valid(app.account.id, app.auth_generation, chat.id) {
        return;
    }
    history_menu::send(app, chat.id, Request::SetTtl(change));
    if app.peer_info.side {
        cancel(app);
    } else {
        app.peer_info = State::default();
    }
}

pub(in crate::ui) fn tiny_period(period: i32) -> String {
    let (limit, key, suffix) = match period {
        n if n <= 9 * 3600 => (3600, "lng_hours_tiny", "{count}ч"),
        n if n <= 6 * DAY => (DAY, "lng_days_tiny", "{count}д"),
        n if n <= 21 * DAY => (7 * DAY, "lng_weeks_tiny", "{count}н"),
        n if n <= 341 * DAY => (31 * DAY, "lng_months_tiny", "{count}м"),
        n if n <= 366 * DAY => return counted("lng_years_tiny", 1, ["{count}г"; 3]),
        _ => return String::new(),
    };
    counted(key, (period.max(0) / limit) as usize, [suffix; 3])
}

pub(in crate::ui) fn ttl_label(period: i32) -> String {
    let days = (period.max(0) / DAY) as usize;
    let day = |n| {
        counted(
            "lng_days",
            n,
            ["{count} день", "{count} дня", "{count} дней"],
        )
    };
    match days {
        0 => counted(
            "lng_hours",
            (period.max(0) / 3600) as usize,
            ["{count} час", "{count} часа", "{count} часов"],
        ),
        1..=6 => day(days),
        7..=30 => {
            let weeks = counted(
                "lng_weeks",
                days / 7,
                ["{count} нед.", "{count} недели", "{count} недель"],
            );
            if days % 7 == 0 {
                weeks
            } else {
                format!("{weeks} {}", day(days % 7))
            }
        }
        31..=341 => counted(
            "lng_months",
            days / 31,
            ["{count} месяц", "{count} месяца", "{count} месяцев"],
        ),
        _ => counted(
            "lng_years",
            (days + 182) / 365,
            ["{count} год", "{count} года", "{count} лет"],
        ),
    }
}

pub(in crate::ui) fn ttl_notice(period: i32, channel: bool) -> String {
    if period == 0 {
        return tr(
            "lng_ttl_about_tooltip_off",
            "Автоудаление сообщений отключено.",
        )
        .into();
    }
    let text = if channel {
        tr(
            "lng_ttl_about_tooltip_channel",
            "Новые сообщения в этом канале будут автоматически удаляться через {duration}.",
        )
    } else {
        tr(
            "lng_ttl_about_tooltip",
            "Новые сообщения в этом чате будут автоматически удаляться через {duration}.",
        )
    };
    text.replace("{duration}", &ttl_label(period))
}

fn paragraph(
    ui: &egui::Ui,
    app: &App,
    chat: &Chat,
    width: f32,
) -> (std::sync::Arc<egui::Galley>, String, &'static str) {
    let about = if chat.kind == ChatKind::Private {
        let info = app.peer_info.result.as_ref().and_then(|r| r.as_ref().ok());
        let name = decorations::user(info)
            .and_then(|raw| {
                raw.first_name
                    .as_deref()
                    .filter(|n| !n.is_empty())
                    .or(raw.last_name.as_deref())
            })
            .unwrap_or(&chat.title);
        tr("lng_ttl_edit_about","Новые сообщения у Вас и {user} будут автоматически удаляться через выбранное Вами время.")
            .replace("{user}",app.display_text(name))
    } else if chat.broadcast {
        tr(
            "lng_ttl_edit_about_channel",
            "Сообщения, отправленные в этот канал, будут удалены через выбранное Вами время.",
        )
        .to_owned()
    } else {
        tr(
            "lng_ttl_edit_about_group",
            "Сообщения, отправленные в этот чат, будут удалены через выбранное Вами время.",
        )
        .to_owned()
    };
    let template = tr(
        "lng_ttl_edit_about2",
        "Вы также можете включить общий {link} для всех своих чатов в Настройках.",
    );
    let (prefix, suffix) = template.split_once("{link}").unwrap_or((template, ""));
    let before = format!("{about}\n\n{prefix}");
    let link = tr("lng_ttl_edit_about2_link", "таймер автоудаления");
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width;
    for (s, key) in [
        (before.as_str(), "boxTextFg"),
        (link, "windowActiveTextFg"),
        (suffix, "boxTextFg"),
    ] {
        let mut format = egui::TextFormat::simple(FontId::proportional(14.), color(key));
        format.line_height = Some(22.);
        job.append(s, 0., format);
    }
    (crate::ui::theme::pixel_text(ui.painter().layout_job(job)), before, link)
}

pub(in crate::ui::peer_info) fn dialog(
    root: &egui::Ui,
    app: &mut App,
    chat: &Chat,
    actions: &mut Vec<Action>,
) {
    let Some(mut draft) = app.peer_info.timer else {
        actions.push(Action::Back);
        return;
    };
    if !draft
        .change
        .valid(app.account.id, app.auth_generation, chat.id)
    {
        actions.push(Action::Back);
        return;
    }
    let current = loaded(app, chat);
    let ready = current.is_some() && app.worker.is_some() && !history_menu::busy(app);
    let popup = egui::Popup::is_any_open(root.ctx());
    let body = crate::ui::window::body_rect(root);
    let modal = join::dialog(root, "peer-profile-timer").show(root.ctx(), |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let w = body.width().min(320.).max(100.);
        let (text, before, link) = paragraph(ui, app, chat, w - 48.);
        let text_h = text.size().y;
        let visible = text_h.min((body.height() - 302.).max(22.));
        let (r, _) = ui.allocate_exact_size(vec2(w, 302. + visible), Sense::hover());
        join::heading(
            ui,
            r,
            tr("lng_manage_messages_ttl_title", "Автоудаление сообщений"),
        );
        let inner = r.min + vec2(24., 48.);
        let mut paragraph_ui = ui.new_child(
            egui::UiBuilder::new().max_rect(Rect::from_min_size(inner, vec2(w - 48., visible))),
        );
        let clicked = egui::ScrollArea::vertical()
            .id_salt("timer-description")
            .show(&mut paragraph_ui, |ui| {
                let (area, _) = ui.allocate_exact_size(vec2(w - 48., text_h), Sense::hover());
                appearance::paint_link(
                    ui,
                    area.min,
                    text,
                    &before,
                    link,
                    Some("tg://settings/auto_delete"),
                    color("boxTextFg"),
                )
            })
            .inner;
        if clicked {
            actions.push(Action::GlobalTtl);
        }
        let mut wheel = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(
            inner + vec2(0., visible),
            vec2(w - 48., 200.),
        )));
        let old = draft.change.period;
        ttl_wheel(&mut wheel, &mut draft.change.period);
        draft.touched |= draft.change.period != old;
        app.peer_info.timer = Some(draft);

        if current.is_some_and(|n| n > 0) {
            let label = tr("lng_manage_messages_ttl_disable", "Выключить");
            let width = ui
                .painter()
                .layout_no_wrap(label.into(), theme::semibold(14.), color("lightButtonFg"))
                .size()
                .x
                + 30.;
            let bar = Rect::from_min_max(egui::pos2(r.left(), r.bottom() - 54.), r.max);
            if channel_settings::modal_footer_button(ui, bar, r.left() + 9. + width, label, ready).0
            {
                actions.push(Action::SaveTtl(0));
            }
        }
        let (save, cancel) = join::footer(ui, r, "Сохранить", ready);
        if cancel {
            actions.push(Action::Back);
        }
        if !popup
            && !egui::Popup::is_any_open(ui.ctx())
            && ready
            && (save || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)))
        {
            actions.push(Action::SaveTtl(draft.change.period));
        }
    });
    if !popup && modal.should_close() {
        actions.push(Action::Back);
    }
}

#[cfg(test)]
mod tests;

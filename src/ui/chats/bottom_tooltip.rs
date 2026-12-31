//! HistoryView::BottomInfo::textState and HistoryView::DateTooltipText.
//! Keep the views and time hit areas distinct even when there is a pin.
#[cfg(test)]
mod tests;
use super::{
    Chat, Message, RAyugramApp as App, VIEWS_WIDTH, decimal_count, jump_down, pins, saved_timestamp,
};
use crate::{
    model::tooltip_date,
    telegram::settings_security::labels::{counted, tr},
    ui::widgets,
};
use eframe::egui::{self, Rect, vec2};

fn count_label(key: &str, n: i32, fallback: [&str; 3]) -> String {
    counted(key, n as usize, fallback).replace(&n.to_string(), &decimal_count(n))
}

fn view_label(message: &Message) -> Option<String> {
    let views = message.views.filter(|v| *v >= 0)?;
    let mut text = count_label(
        "lng_views_tooltip",
        views,
        [
            "Просмотрели {count} раз",
            "Просмотрели {count} раза",
            "Просмотрели {count} раз",
        ],
    );
    if let Some(n) = message.forwards.filter(|n| *n > 0) {
        text.push('\n');
        text.push_str(&count_label(
            "lng_forwards_tooltip",
            n,
            [
                "Поделились {count} раз",
                "Поделились {count} раза",
                "Поделились {count} раз",
            ],
        ));
    }
    Some(text)
}

pub(super) fn displayed_edit(chat: &Chat, message: &Message) -> Option<i64> {
    message
        .edit_date
        .filter(|d| *d > 0 && !message.edit_hide && saved_timestamp(chat, message).is_none())
}

fn date_label(chat: &Chat, m: &Message, elided: bool) -> Option<String> {
    let mut text = tooltip_date(m.timestamp)?;
    if let Some(edited) = displayed_edit(chat, m).and_then(tooltip_date) {
        text.push('\n');
        text.push_str(&tr("lng_edited_date", "Изменено: {date}").replace("{date}", &edited));
    }
    if let Some(fwd) = &m.forwarded_from
        && let Some(sent) = fwd.original_date.filter(|d| *d > 0)
        && let Some(original) = tooltip_date(sent)
    {
        text.push('\n');
        text.push_str(&tr("lng_forwarded_date", "Исходное: {date}").replace("{date}", &original));
        if fwd.imported {
            let imported = tr(
                "lng_forwarded_imported",
                "Это сообщение импортировано из другого приложения. Оно может быть ненастоящим.",
            );
            text = format!("{imported}\n\n{text}");
        }
        if let Some(date) = fwd
            .saved_date
            .filter(|d| *d > 0 && *d != sent && *d != m.timestamp)
            .and_then(tooltip_date)
        {
            text.push('\n');
            text.push_str(
                &tr("lng_forwarded_forwarded_date", "Переслано: {date}").replace("{date}", &date),
            );
        }
    }
    if elided && let Some(name) = m.post_author.as_deref().filter(|s| !s.is_empty()) {
        text.push('\n');
        text.push_str(&tr("lng_signed_author", "Автор: {user}").replace("{user}", name));
    }
    if m.id > 0 {
        text.push_str(&format!("\nID: {}", m.id));
    }
    Some(text)
}

pub(super) fn show(
    ui: &egui::Ui,
    app: &App,
    chat: &Chat,
    m: &Message,
    date: Rect,
    views_left: Option<f32>,
    elided: bool,
) {
    if app.extras.rendering_shot || app.ayu.streamer_mode || m.timestamp <= 0 || !date.is_positive()
    {
        return;
    }
    let on_date = ui.rect_contains_pointer(date);
    let area = if on_date {
        date
    } else if let Some(x) = views_left {
        Rect::from_min_size(
            egui::pos2(x, date.top()),
            vec2(date.width() + VIEWS_WIDTH, date.height()),
        )
    } else {
        return;
    };
    if !ui.rect_contains_pointer(area)
        || jump_down::covers(ui.ctx(), chat.id, pins::active(app, chat.id))
    {
        return;
    }
    let key = ui.scope_id().with((
        "bottom-tooltip",
        app.auth_generation,
        app.account.id,
        chat.id,
        m.id,
        on_date,
    ));
    widgets::delayed_cursor_tooltip(ui, area, key, || {
        if on_date {
            date_label(chat, m, elided)
        } else {
            view_label(m)
        }
    });
}

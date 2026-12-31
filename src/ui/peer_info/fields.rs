//! Selectable user detail rows (Info::Profile::CreateTextWithLabel).
use super::*;
use crate::telegram::settings_security::labels::{counted, tr};
use crate::ui::{appearance, chats, fragment, settings_profile::phone};
use chrono::{Datelike, NaiveDate};
use egui::{CursorIcon, Id, Response};

const LINE: f32 = 19.;
const SKIP: f32 = 2.;
const INSET: f32 = 16.; // infoProfileSkip + infoProfileLabeledPadding.top
pub(super) const SECTION_PADDING: f32 = 2. * 7.;
const ROW: f32 = INSET + LINE * 2. + SKIP;

pub(super) fn popup<T: Copy>(hit: &Response, options: &[(&str, T)]) -> Option<T> {
    let popup = appearance::context_at_pointer(hit)?;
    let mut picked = None;
    popup
        .frame(chats::popup_frame().inner_margin(egui::Margin::symmetric(0, 8)))
        .show(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let width = options
                .iter()
                .map(|(label, _)| {
                    let g = ui.painter().layout_no_wrap(
                        (*label).to_owned(),
                        FontId::proportional(13.),
                        color("windowFg"),
                    );
                    34. + chats::pixel_text_width(&g, ui.ctx().pixels_per_point())
                })
                .fold(156., f32::max);
            ui.set_width(width.min(300.));
            for &(label, action) in options {
                let item = chats::text_menu_row(ui, label, false);
                if item.clicked() || item.secondary_clicked() {
                    picked = Some(action);
                    ui.close();
                }
            }
        });
    picked
}

fn caption(ui: &egui::Ui, at: Pos2, text: &str) {
    ui.painter().text(
        at,
        Align2::LEFT_TOP,
        text,
        FontId::proportional(13.),
        color("windowSubTextFg"),
    );
}

fn line(
    ui: &mut egui::Ui,
    id: Id,
    value: &str,
    title: &str,
    code: bool,
) -> (Rect, Response, Rect, Option<String>) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let at = row.min + vec2(23., INSET);
    let (font, ink) = if code {
        (FontId::monospace(13.), color("msgInMonoFg"))
    } else {
        (FontId::proportional(13.), color("windowFg"))
    };
    let mut galley = ui.painter().layout_no_wrap(value.to_owned(), font, ink);
    let glyphs = Rect::from_min_size(at, galley.size());
    let mut area = glyphs;
    area.max.y = at.y + LINE;
    if code {
        // The registration calendar fits the label up to the button.
        area.max.x = (row.right() - 49.).max(at.x);
    }
    let (hit, selection) = fragment::select_label(ui, id, area, value, &mut galley, true);
    ui.painter_at(row.shrink2(vec2(20., 0.)))
        .galley(at, galley, ink);
    caption(ui, at + vec2(0., LINE + SKIP), title);
    (row, hit, glyphs, selection)
}

pub(super) fn address(ui: &mut egui::Ui, address: &str, url: Option<&str>) -> bool {
    let title = tr("lng_info_location_label", "Геопозиция");
    let font = FontId::proportional(13.);
    let text = chats::ellipsize(
        ui,
        &address.replace(['\r', '\n'], " "),
        font.clone(),
        (ui.available_width() - 43.).max(1.),
    );
    let id = ui.scope_id().with(("peer-location", address, url));
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let at = row.min + vec2(23., INSET);
    let ink = color(if url.is_some() {
        "windowActiveTextFg"
    } else {
        "windowFg"
    });
    let mut galley = ui.painter().layout_no_wrap(text, font, ink);
    let glyphs = Rect::from_min_size(at, vec2(galley.size().x, LINE));
    caption(ui, at + vec2(0., LINE + SKIP), title);
    let clicked = if let Some(url) = url {
        let hit = ui
            .interact(glyphs, id, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if hit.hovered() {
            ui.painter()
                .hline(glyphs.x_range(), at.y + 16., Stroke::new(1., ink));
        }
        if let Some(target) = popup(
            &hit,
            &[(tr("lng_context_copy_link", "Копировать ссылку"), url)],
        ) {
            ui.ctx().copy_text(target.to_owned());
        }
        hit.clicked()
    } else {
        // Without coordinates this is just a FlatLabel with an empty
        // contextCopyText. Partial selections still have a copy action.
        let (hit, selection) = fragment::select_label(ui, id, glyphs, address, &mut galley, true);
        if let Some(part) = selection.filter(|s| s != address)
            && popup(&hit, &[("Копировать выделенное", ())]).is_some()
        {
            ui.ctx().copy_text(part);
        }
        false
    };
    ui.painter_at(row.shrink2(vec2(20., 0.)))
        .galley(at, galley, ink);
    clicked
}

pub(super) fn number(ui: &mut egui::Ui, app: &RAyugramApp, peer: i64, number: &str) -> bool {
    let title = tr("lng_info_mobile_label", "Телефон");
    let mine = peer == app.account.id;
    let id = ui
        .scope_id()
        .with(("peer-phone", app.auth_generation, peer));
    let hidden = mine && app.settings.phone_spoiler_accounts.contains(&peer);
    let reveal = id.with(("revealed", number));
    let frame = ui.ctx().cumulative_frame_nr();
    let visible = hidden
        && ui
            .data(|d| d.get_temp::<u64>(reveal))
            .is_some_and(|last| last.saturating_add(1) >= frame);
    if hidden && !visible {
        fragment::forget_label(ui, id, number);
        // Size the spoiler using a mask. Keep the number out of galley and
        // accessibility data until the owner actually reveals the label.
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        let at = row.min + vec2(23., INSET);
        let ink = color("windowFg");
        let proxy = phone::mask(number);
        let g = ui
            .painter()
            .layout_no_wrap(proxy, FontId::proportional(13.), ink);
        let rect = Rect::from_min_size(at, g.size());
        let hit = ui
            .interact(rect, id.with("concealed"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        crate::ui::spoiler::fill(ui.painter(), rect, crate::ui::spoiler::Kind::Text, ink);
        caption(ui, at + vec2(0., LINE + SKIP), title);
        let toggle = phone::menu(ui, &hit, number, true, None);
        if hit.clicked() && !toggle {
            ui.data_mut(|d| d.insert_temp(reveal, frame));
            ui.ctx().request_repaint();
        }
        return toggle;
    }
    let (_, hit, _, selection) = line(ui, id, number, title, false);
    if mine {
        let toggle = phone::menu(ui, &hit, number, hidden, selection.as_deref());
        if visible && !toggle {
            ui.data_mut(|d| d.insert_temp(reveal, frame));
        } else {
            ui.data_mut(|d| d.remove::<u64>(reveal));
        }
        toggle
    } else {
        block::phone_menu(app, &hit, number, selection.as_deref());
        false
    }
}

pub(super) fn identifier(
    ui: &mut egui::Ui,
    key: (u64, i64),
    value: &str,
    title: &str,
    actions: &mut Vec<Action>,
) -> Rect {
    let id = ui.scope_id().with(("peer-identifier", key));
    let (row, hit, glyphs, selection) = line(ui, id, value, title, true);
    let on_text = |at: Option<Pos2>| at.is_some_and(|p| glyphs.contains(p));
    if on_text(hit.hover_pos()) {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if let Some(part) = selection.filter(|s| s != value) {
        if popup(&hit, &[("Копировать выделенное", ())]).is_some() {
            ui.ctx().copy_text(part);
        }
    } else if (hit.clicked() && !hit.double_clicked() && on_text(hit.interact_pointer_pos()))
        || popup(&hit, &[("Скопировать ID", ())]).is_some()
    {
        actions.push(Action::CopyId(value.to_owned()));
    }
    row
}

pub(super) fn about(ui: &mut egui::Ui, chat: &Chat, info: &Info, actions: &mut Vec<Action>) {
    let text = about_text(chat, info);
    let mut galley = rich_text::profile_bio(ui, &text, (ui.available_width() - 43.).max(1.));
    let height = galley.size().y;
    let (row, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), INSET + height + SKIP + LINE),
        Sense::hover(),
    );
    let rect = Rect::from_min_size(row.min + vec2(23., INSET), galley.size());
    let id = ui.scope_id().with(("profile-about", chat.id));
    let (hit, selection) = fragment::select_bio(ui, id, rect, &text, &mut galley);
    ui.painter()
        .galley(rect.min, galley.clone(), color("windowFg"));
    let (hit, link) = rich_text::label_action(
        ui,
        id,
        &text,
        galley.clone(),
        &mut false,
        hit,
        color("windowSubTextFg"),
    );
    if let Some(link) = link {
        actions.push(Action::Link(link));
    }
    let menu_key = hit.id.with("entity-at-right-click");
    let entity = rich_text::context::hovered(&hit, &galley, &text, false);
    if let Some(e) = entity {
        rich_text::context::underline(ui, &hit, &galley, e.range, color("windowActiveTextFg"));
    }
    if hit.secondary_clicked() {
        // Freeze the index, never the contents of a private biography.
        let index = entity.and_then(|e| text.entities.iter().position(|v| std::ptr::eq(v, e)));
        ui.data_mut(|d| d.insert_temp(menu_key, index));
    }
    let item = ui.data(|d| d.get_temp::<Option<usize>>(menu_key)).flatten();
    let mut items = vec![match selection.as_deref().filter(|v| *v != text.text) {
        Some(part) => ("Копировать выделенное", part),
        None => ("Копировать текст", text.text.as_str()),
    }];
    let target = item
        .and_then(|i| text.entities.get(i))
        .and_then(|e| rich_text::context::CopyLink::for_entity(&text, e));
    if let Some(copy) = target.as_ref() {
        items.push((copy.label, &copy.value));
    }
    if let Some(payload) = popup(&hit, &items) {
        ui.ctx().copy_text(payload.to_owned());
    }
    caption(
        ui,
        rect.left_bottom() + vec2(0., SKIP),
        if chat.kind == ChatKind::Private {
            "О себе"
        } else {
            "Информация"
        },
    );
}

fn birthday_text(
    value: &profile::UserBirthday,
    today: NaiveDate,
) -> Option<(String, &'static str, bool)> {
    let now = value.day == today.day() as i32 && value.month == today.month() as i32;
    if !now {
        return Some((
            short::birthday(value, today)?,
            tr("lng_info_birthday_label", "День рождения"),
            false,
        ));
    }
    let mut text = value.text()?;
    if let Some(year) = value.year.filter(|v| *v > 0 && *v < today.year()) {
        text = counted(
            "lng_info_birthday_today_years",
            (today.year() - year) as usize,
            [
                "{date}\n({count} год)",
                "{date}\n({count} года)",
                "{date}\n({count} лет)",
            ],
        )
        .replace("{date}", &text);
    }
    let text = tr("lng_info_birthday_today", "{emoji} {date}")
        .replace("{emoji}", "🎂")
        .replace("{date}", &text);
    Some((
        text,
        tr("lng_info_birthday_today_label", "Сегодня день рождения"),
        true,
    ))
}

pub(super) fn birthday(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    value: &profile::UserBirthday,
    actions: &mut Vec<Action>,
) {
    let Some((text, title, today)) = birthday_text(value, Local::now().date_naive()) else {
        return;
    };
    let offer = (today || !similar::can_buy(app)) && !chat.bot && chat.kind == ChatKind::Private;
    let height = LINE * text.lines().count() as f32;
    let (row, hit) = ui.allocate_exact_size(
        vec2(ui.available_width(), INSET + height + SKIP + LINE),
        if offer {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if offer && hit.is_pointer_button_down_on() {
        ui.painter().rect_filled(
            row.shrink2(vec2(15., 5.)).translate(vec2(0., 7.)),
            8.,
            color("windowBgOver"),
        );
    }
    let at = row.min + vec2(23., INSET);
    for (i, line) in text.lines().enumerate() {
        ui.painter().text(
            at + vec2(0., LINE * i as f32),
            Align2::LEFT_TOP,
            line,
            FontId::proportional(13.),
            color("windowFg"),
        );
    }
    caption(ui, at + vec2(0., height + SKIP), title);
    if offer {
        let icon = assets::load_adaptive_mask(
            ui.ctx(),
            "menu/gift_premium",
            resource!("menu/gift_premium"),
        );
        crate::ui::paint_icon(
            ui.painter(),
            &icon,
            Rect::from_center_size(row.right_center() + vec2(-32., 7.), Vec2::splat(24.)),
            color("windowActiveTextFg"),
        );
        if hit.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            actions.push(Action::Gift);
        }
    }
}

#[cfg(test)]
mod tests;

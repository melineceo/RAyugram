use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Vec2};

use super::{Action, Panel, centered, chat_title, source_scroll};
use crate::{
    app::RAyugramApp,
    telegram::channel_settings::{BoostOptions, BoostSlot, Request},
    ui::{
        appearance,
        theme::{color, semibold},
        widgets,
    },
};

const HEADER_HEIGHT: f32 = 48.;
const FOOTER_HEIGHT: f32 = 54.;
const SLOT_HEIGHT: f32 = 56.;

pub(super) fn show(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    panel: &mut Panel,
    height: f32,
) -> Option<Action> {
    let options = panel.boost_options.as_ref()?;
    let name = chat_title(app, panel.chat);
    let gift = panel
        .boost
        .as_ref()
        .and_then(|boost| boost.features.as_ref())
        .map_or(0, |features| features.boosts_for_gift);
    let now = chrono::Local::now();
    let timestamp = now.timestamp();
    let ready = panel.pending.is_none();
    let action;
    match options {
        BoostOptions::Transfer { slots, .. }
            if slots.len() == 1
                && (slots[0].from.is_some() || i64::from(slots[0].cooldown) > timestamp) =>
        {
            let slot = &slots[0];
            if i64::from(slot.cooldown) > timestamp {
                heading(ui, "Голос пока недоступен");
                centered(
                    ui,
                    &format!(
                        "Голос можно передать через {}.",
                        cooldown(i64::from(slot.cooldown) - timestamp)
                    ),
                    13.,
                    false,
                    color("boxTextFg"),
                );
                action = footer(ui, None, "ОК", ready);
            } else {
                avatars(ui, app, panel.chat, name, &[slot]);
                centered(
                    ui,
                    &format!(
                        "Передать голос от «{}» чату «{name}»?",
                        app.display_text(&slot.title)
                    ),
                    13.,
                    false,
                    color("boxTextFg"),
                );
                action = footer(ui, Some(("Передать", apply([slot]))), "Отмена", ready);
            }
        }
        BoostOptions::Transfer { slots, .. } => {
            heading(ui, "Передать голос");
            let scroll = egui::ScrollArea::vertical()
                .id_salt("boost-transfer-slots")
                .max_height((height - HEADER_HEIGHT - FOOTER_HEIGHT).max(1.))
                .auto_shrink([false, true]);
            source_scroll(ui, scroll, |ui| {
                let sources: Vec<_> = picked(slots, &panel.boost_selected).collect();
                avatars(ui, app, panel.chat, name, &sources);
                let mut description =
                    format!("Вы можете передать {name} голос, отданный другому каналу");
                if gift > 0 {
                    let noun = crate::ui::chats::plural_ru(gift, "голос", "голоса", "голосов");
                    description.push_str(&format!(
                        ", или подарить Telegram Premium другу и получить ещё {gift} {noun}"
                    ));
                }
                description.push('.');
                centered(ui, &description, 13., false, color("boxTextFg"));
                ui.add_space(9.);
                for slot in slots {
                    let waiting = i64::from(slot.cooldown) > timestamp;
                    let selected = panel.boost_selected.contains(&slot.id);
                    if row(ui, app, slot, now, selected, ready) {
                        if waiting {
                            ui.ctx().data_mut(|data| {
                                data.insert_temp(ui.scope_id().with("waiting-hint"), timestamp + 4)
                            });
                        } else if selected {
                            panel.boost_selected.retain(|id| *id != slot.id);
                        } else {
                            panel.boost_selected.push(slot.id);
                        }
                    }
                }
                if ui
                    .ctx()
                    .data(|data| data.get_temp::<i64>(ui.scope_id().with("waiting-hint")))
                    .is_some_and(|until: i64| timestamp < until)
                {
                    centered(
                        ui,
                        "Этот голос пока нельзя передать.",
                        13.,
                        false,
                        color("windowSubTextFg"),
                    );
                }
                if slots
                    .iter()
                    .any(|slot| i64::from(slot.cooldown) > timestamp)
                {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_secs(1));
                }
                if let Some(error) = &panel.error {
                    centered(ui, error, 13., false, color("attentionButtonFg"));
                }
            });
            action = footer(
                ui,
                (!panel.boost_selected.is_empty()).then(|| {
                    (
                        "Передать голос",
                        apply(picked(slots, &panel.boost_selected)),
                    )
                }),
                "Отмена",
                ready,
            );
        }
        BoostOptions::Already => {
            heading(ui, "Вы уже проголосовали");
            centered(
                ui,
                &format!("Вы уже отдали голос за «{name}»."),
                13.,
                false,
                color("boxTextFg"),
            );
            action = footer(ui, None, "ОК", ready);
        }
        BoostOptions::Premium => {
            heading(ui, "Нужен Telegram Premium");
            let target = if panel.broadcast {
                "канал"
            } else {
                "группу"
            };
            centered(
                ui,
                &format!("Чтобы проголосовать за {target}, подключите Telegram Premium."),
                13.,
                false,
                color("boxTextFg"),
            );
            action = footer(
                ui,
                Some(("Подключить Premium", Action::Premium)),
                "Отмена",
                ready,
            );
        }
        BoostOptions::Gift { already } => {
            heading(ui, "Нужны дополнительные голоса");
            let noun = crate::ui::chats::plural_ru(gift, "голос", "голоса", "голосов");
            let prefix = if *already {
                "Вы уже проголосовали. "
            } else {
                ""
            };
            centered(
                ui,
                &format!(
                    "{prefix}Подарите Telegram Premium другу, чтобы получить ещё {gift} {noun} для «{name}»."
                ),
                13.,
                false,
                color("boxTextFg"),
            );
            action = footer(ui, None, "ОК", ready);
        }
        BoostOptions::GiftedNoBoosts => {
            heading(ui, "Нет доступных голосов");
            let target = if panel.broadcast {
                "канала"
            } else {
                "группы"
            };
            centered(
                ui,
                &format!("У вас нет доступных голосов для этой {target}."),
                13.,
                false,
                color("boxTextFg"),
            );
            action = footer(ui, None, "ОК", ready);
        }
    }
    if let Some(error) = &panel.error
        && !matches!(options, BoostOptions::Transfer { slots, .. } if slots.len() != 1)
    {
        centered(ui, error, 13., false, color("attentionButtonFg"));
    }
    action
}

fn heading(ui: &mut egui::Ui, title: &str) {
    let (row, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), HEADER_HEIGHT),
        Sense::hover(),
    );
    ui.painter().text(
        row.left_center() + Vec2::new(24., 0.),
        Align2::LEFT_CENTER,
        title,
        semibold(16.),
        color("boxTitleFg"),
    );
}

fn footer(
    ui: &mut egui::Ui,
    confirm: Option<(&str, Action)>,
    dismiss: &str,
    ready: bool,
) -> Option<Action> {
    let (row, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), FOOTER_HEIGHT),
        Sense::hover(),
    );
    let mut right = row.right() - 10.;
    for (label, action) in confirm.into_iter().chain([(dismiss, Action::BoostBack)]) {
        let galley =
            ui.painter()
                .layout_no_wrap(label.into(), semibold(14.), color("lightButtonFg"));
        let width = galley.size().x + 30.;
        let rect = Rect::from_min_size(
            egui::pos2(right - width, row.top() + 10.),
            Vec2::new(width, 34.),
        );
        let response = ui.interact(
            rect,
            ui.scope_id().with(("boost-transfer-button", label)),
            if ready {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        if ready && response.hovered() {
            ui.painter()
                .rect_filled(rect, 4., color("lightButtonBgOver"));
        }
        ui.painter().galley(
            rect.center() - galley.size() * 0.5,
            galley,
            if ready {
                color("lightButtonFg")
            } else {
                color("windowSubTextFg")
            },
        );
        if ready
            && response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
        {
            return Some(action);
        }
        right = rect.left() - 8.;
    }
    if !ready {
        ui.put(
            Rect::from_center_size(row.left_center() + Vec2::new(26., 0.), Vec2::splat(18.)),
            egui::Spinner::new().size(16.),
        );
    }
    None
}

fn apply<'a>(slots: impl IntoIterator<Item = &'a BoostSlot>) -> Action {
    Action::Request(Request::ApplyBoost {
        slots: slots.into_iter().map(|slot| (slot.id, slot.from)).collect(),
    })
}

fn picked<'a>(slots: &'a [BoostSlot], ids: &'a [i32]) -> impl Iterator<Item = &'a BoostSlot> {
    slots.iter().filter(|slot| ids.contains(&slot.id))
}

fn avatars(ui: &mut egui::Ui, app: &RAyugramApp, chat: i64, name: &str, slots: &[&BoostSlot]) {
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 98.), Sense::hover());
    if !ui.is_rect_visible(row) {
        return;
    }
    let mut sources = Vec::with_capacity(3);
    for slot in slots.iter().rev() {
        if let Some(id) = slot.from
            && !sources.iter().any(|(seen, _)| *seen == id)
        {
            sources.push((id, slot.title.as_str()));
            if sources.len() == 3 {
                break;
            }
        }
    }
    let mut x = row.center().x;
    let y = row.top() + 48.;
    if !sources.is_empty() {
        let stack = 60. + 24. * (sources.len() - 1) as f32;
        let left = row.center().x - (stack + 42. + 60.) / 2.;
        for (index, &(id, title)) in sources.iter().enumerate().rev() {
            let center = egui::pos2(left + 30. + index as f32 * 24., y);
            ui.painter().circle_filled(center, 32., color("boxBg"));
            peer_avatar(ui, app, center, 60., Some(id), title);
        }
        x = left + stack + 42. + 30.;
        let arrow = crate::ui::assets::load_adaptive_mask(
            ui.ctx(),
            "boost-replace-arrow",
            icon!("mediaview/next"),
        );
        crate::ui::assets::paint_icon(
            ui.painter(),
            &arrow,
            Rect::from_center_size(egui::pos2(left + stack + 21., y), Vec2::splat(24.)),
            color("windowSubTextFg"),
        );
    }
    peer_avatar(ui, app, egui::pos2(x, y), 60., Some(chat), name);
}

fn peer_avatar(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    center: egui::Pos2,
    size: f32,
    id: Option<i64>,
    title: &str,
) {
    if let Some(id) = id {
        app.request_avatar(id);
    }
    widgets::avatar(
        ui,
        Rect::from_center_size(center, Vec2::splat(size)),
        id.and_then(|id| app.avatar_for(id)),
        app.display_text(title),
        id.unwrap_or(0),
    );
}

fn row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    slot: &BoostSlot,
    now: chrono::DateTime<chrono::Local>,
    selected: bool,
    clickable: bool,
) -> bool {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), SLOT_HEIGHT), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return false;
    }
    let response = ui.interact(
        rect,
        ui.scope_id().with(("boost-slot", slot.id)),
        if clickable {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let wait = i64::from(slot.cooldown) - now.timestamp();
    let waiting = wait > 0;
    if response.hovered() && clickable {
        ui.painter().rect_filled(rect, 0., color("windowBgOver"));
    }
    let center = rect.left_center() + Vec2::new(37., 0.);
    peer_avatar(ui, app, center, 42., slot.from, &slot.title);
    if waiting {
        ui.painter()
            .circle_filled(center, 21., color("boxBg").gamma_multiply(0.5));
    } else if selected {
        let marker = center + Vec2::new(15., 15.);
        ui.painter().circle_filled(marker, 10., color("boxBg"));
        ui.painter()
            .circle_filled(marker, 8., color("windowBgActive"));
        let stroke = egui::Stroke::new(1.5, Color32::WHITE);
        ui.painter().line_segment(
            [marker + Vec2::new(-3.5, 0.), marker + Vec2::new(-1., 2.5)],
            stroke,
        );
        ui.painter().line_segment(
            [marker + Vec2::new(-1., 2.5), marker + Vec2::new(4., -2.5)],
            stroke,
        );
    }
    let font = semibold(13.);
    let foreground = if waiting {
        color("windowSubTextFg")
    } else {
        color("windowFg")
    };
    let (title, _) = appearance::elided_text(
        ui,
        app.display_text(&slot.title),
        font.clone(),
        foreground,
        (rect.width() - 91.).max(1.),
    );
    let painter = ui.painter_at(rect);
    painter.text(
        rect.left_top() + Vec2::new(74., 10.),
        Align2::LEFT_TOP,
        title,
        font,
        foreground,
    );
    let text = if waiting {
        format!("доступен через {}", cooldown(wait))
    } else {
        expiration(slot.expires, now)
    };
    painter.text(
        rect.left_top() + Vec2::new(74., 31.),
        Align2::LEFT_TOP,
        text,
        FontId::proportional(13.),
        color("windowSubTextFg"),
    );
    clickable
        && response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
}

fn cooldown(seconds: i64) -> String {
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

fn expiration(expires: i32, now: chrono::DateTime<chrono::Local>) -> String {
    use chrono::{Datelike, TimeZone};
    const MONTHS: [&str; 12] = [
        "янв", "фев", "мар", "апр", "мая", "июн", "июл", "авг", "сен", "окт", "нояб", "дек",
    ];
    let Some(date) = chrono::Local.timestamp_opt(i64::from(expires), 0).single() else {
        return String::new();
    };
    let month = MONTHS[date.month0() as usize];
    let months_apart = (date.year() - now.year()) * 12 + date.month0() as i32 - now.month0() as i32;
    if date.year() == now.year() || months_apart.abs() <= 3 {
        format!("действует до {} {month}", date.day())
    } else {
        format!("действует до {} {month} {}", date.day(), date.year())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::channel_settings::Boost;
    use chrono::TimeZone;
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Shape};

    fn frame(ctx: &egui::Context, app: &mut RAyugramApp, events: Vec<Event>) -> egui::FullOutput {
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(960., 1024.));
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ui| {
                let mut root = ui.new_child(egui::UiBuilder::new().max_rect(screen));
                super::super::super::show(&mut root, app);
            },
        );
        output.textures_delta.clear();
        output
    }

    fn text_bounds(output: &egui::FullOutput, label: impl Fn(&str) -> bool) -> Vec<Rect> {
        output
            .shapes
            .iter()
            .filter_map(|clipped| {
                let Shape::Text(text) = &clipped.shape else {
                    return None;
                };
                let rect = text.galley.rect.translate(text.pos.to_vec2());
                (label(&text.galley.job.text) && clipped.clip_rect.contains(rect.center()))
                    .then_some(rect)
            })
            .collect()
    }

    #[test]
    fn transfer_opens_its_own_list_and_repeated_channel_slots_are_independent() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let mut chat = crate::ui::chats::tests::private_chat(42);
        chat.broadcast = true;
        app.selected_chat = Some(chat.id);
        app.chats.push(chat.clone());
        super::super::super::open(&mut app, &chat, super::super::super::Mode::Boost);
        let panel = app.channel_settings.0.as_mut().unwrap();
        panel.error = None;
        panel.boost = Some(Boost {
            link: String::new(),
            level: 1,
            count: 62,
            next: Some(103),
            level_start: 52,
            mine: 0,
            features: None,
        });
        frame(&ctx, &mut app, vec![]);
        let output = frame(&ctx, &mut app, vec![]);
        let detail = text_bounds(&output, |text| text.contains("осталось собрать"));
        assert_eq!(detail.len(), 1);
        assert!((detail[0].center().x - 480.).abs() <= 1.);

        let panel = app.channel_settings.0.as_mut().unwrap();
        panel.boost_options = Some(BoostOptions::Transfer {
            slots: [11, 22]
                .into_iter()
                .map(|id| BoostSlot {
                    id,
                    from: Some(200),
                    title: "Исходный канал".into(),
                    cooldown: 0,
                    expires: 1_900_000_000,
                    group: false,
                })
                .collect(),
            peers: vec![],
        });
        frame(&ctx, &mut app, vec![]);
        let output = frame(&ctx, &mut app, vec![]);
        assert_eq!(
            text_bounds(&output, |text| text == "Передать голос").len(),
            1
        );
        assert!(text_bounds(&output, |text| text == "Проголосовать").is_empty());
        let copies = text_bounds(&output, |text| text == "Исходный канал");
        assert_eq!(copies.len(), 2);
        assert!((copies[1].center().y - copies[0].center().y - SLOT_HEIGHT).abs() <= 1.);

        for (index, slot) in [11, 22].into_iter().enumerate() {
            let pos = copies[index].center();
            frame(&ctx, &mut app, vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(
                    &ctx,
                    &mut app,
                    vec![Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    }],
                );
            }
            assert!(
                app.channel_settings
                    .0
                    .as_ref()
                    .unwrap()
                    .boost_selected
                    .contains(&slot)
            );
        }
        assert_eq!(
            app.channel_settings
                .0
                .as_ref()
                .unwrap()
                .boost_selected
                .len(),
            2
        );
    }

    #[test]
    fn expiry_year_matches_upstream_near_new_year() {
        let local = chrono::Local;
        let now = local.with_ymd_and_hms(2026, 11, 28, 12, 0, 0).unwrap();
        let date = |month, day| {
            local
                .with_ymd_and_hms(2027, month, day, 12, 0, 0)
                .unwrap()
                .timestamp() as i32
        };
        assert_eq!(expiration(date(1, 30), now), "действует до 30 янв");
        assert_eq!(expiration(date(8, 18), now), "действует до 18 авг 2027");
    }
}

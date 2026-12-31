use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Vec2};

use super::{Action, Panel};
use crate::{
    app::RAyugramApp,
    telegram::channel_settings::{Boost, BoostFeatures, Request},
    ui::{
        assets,
        theme::{color, semibold},
    },
};

macro_rules! icon {
    ($path:literal) => {
        [
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                $path,
                ".png"
            )) as &[u8],
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                $path,
                "@2x.png"
            )),
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                $path,
                "@3x.png"
            )),
        ]
    };
}

mod ask;
mod transfer;
pub(super) use ask::{Reason, show as show_request};

pub(super) fn show(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    panel: &mut Panel,
    height: f32,
) -> Option<Action> {
    ui.spacing_mut().item_spacing.y = 0.;
    let height = (height - 20.).max(100.);
    ui.set_max_height(height);
    if panel.boost_options.is_some() {
        return transfer::show(ui, app, panel, height);
    }

    let Some(data) = panel.boost.as_ref() else {
        if header(ui, None) {
            return Some(Action::Close);
        }
        ui.vertical_centered(|ui| {
            if panel.pending.is_some() {
                ui.spinner();
            } else if let Some(error) = panel.error.as_deref() {
                ui.label(error);
            }
            ui.add_space(18.);
        });
        return (panel.pending.is_none() && super::button(ui, "Повторить", true))
            .then_some(Action::Request(Request::Boost));
    };
    let title = chat_title(app, panel.chat);
    let scroll = egui::ScrollArea::vertical()
        .id_salt("boost-features-scroll")
        .max_height((height - 114.).clamp(1., 512.))
        .auto_shrink([false, true]);
    let scrolled = ui
        .ctx()
        .data(|data| data.get_temp::<bool>(ui.scope_id().with("boost-scrolled")))
        .unwrap_or(false);
    if header(ui, scrolled.then_some(("Проголосовать", data.mine))) {
        return Some(Action::Close);
    }
    let offset = source_scroll(ui, scroll, |ui| {
        progress(ui, data);
        intro(ui, data, title, panel.broadcast);
        if let Some(features) = &data.features {
            levels(
                ui,
                data.level + i32::from(data.next.is_some()),
                panel.broadcast,
                features,
            );
        }
        if let Some(error) = &panel.error {
            centered(ui, error, 13., false, color("attentionButtonFg"));
        }
    });
    ui.ctx()
        .data_mut(|data| data.insert_temp(ui.scope_id().with("boost-scrolled"), offset > 0.5));

    let closing = data.next.is_none()
        || (data.mine > 0
            && data
                .features
                .as_ref()
                .is_none_or(|features| features.boosts_for_gift == 0));
    let label = if closing {
        "ОК"
    } else if data.mine > 0 {
        "Голосовать снова"
    } else {
        "Проголосовать"
    };
    let (footer, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 66.), Sense::hover());
    let button = Rect::from_min_max(
        footer.min + Vec2::new(16., 12.),
        footer.max - Vec2::new(16., 12.),
    );
    if active_button(ui, button, label, panel.pending.is_none()) {
        return Some(if closing {
            Action::Close
        } else {
            Action::Request(Request::BeginBoost)
        });
    }
    if panel.pending.is_some() {
        ui.put(
            Rect::from_center_size(button.right_center() - Vec2::new(25., 0.), Vec2::splat(18.)),
            egui::Spinner::new().size(16.),
        );
    }
    None
}

fn header(ui: &mut egui::Ui, title: Option<(&str, usize)>) -> bool {
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.), Sense::hover());
    if let Some((title, count)) = title {
        let label = Rect::from_min_max(row.min + Vec2::new(24., 0.), row.max - Vec2::new(48., 0.));
        paint_title(ui, label, title, count, false);
    }
    let hitbox = Rect::from_min_max(row.right_top() - Vec2::new(48., 0.), row.right_bottom());
    let response = ui
        .interact(hitbox, ui.scope_id().with("boost-close"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.is_pointer_button_down_on() {
        ui.painter()
            .circle_filled(hitbox.center(), 20., color("windowBgOver"));
    }
    let close = assets::load_adaptive_mask(
        ui.ctx(),
        "boost-box-close",
        [
            include_bytes!(
                "../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/box_button_close.png"
            ),
            include_bytes!(
                "../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/box_button_close@2x.png"
            ),
            include_bytes!(
                "../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/box_button_close@3x.png"
            ),
        ],
    );
    assets::paint_icon(
        ui.painter(),
        &close,
        Rect::from_center_size(hitbox.center(), Vec2::splat(16.)),
        color(if response.hovered() {
            "boxTitleCloseFgOver"
        } else {
            "boxTitleCloseFg"
        }),
    );
    response.clicked()
}

fn active_button(ui: &mut egui::Ui, rect: Rect, title: &str, enabled: bool) -> bool {
    let response = ui.interact(
        rect,
        ui.scope_id().with("boost-action"),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let bg = color(if response.hovered() && enabled {
        "activeButtonBgOver"
    } else {
        "activeButtonBg"
    });
    ui.painter()
        .rect_filled(rect, 4., if enabled { bg } else { bg.gamma_multiply(0.55) });
    let fg = color("activeButtonFg");
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        title,
        semibold(13.),
        if enabled { fg } else { fg.gamma_multiply(0.60) },
    );
    enabled
        && response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
}

fn source_scroll(
    ui: &mut egui::Ui,
    scroll: egui::ScrollArea,
    contents: impl FnOnce(&mut egui::Ui),
) -> f32 {
    ui.scope(|ui| {
        let style = ui.style_mut();
        style.spacing.scroll.floating = true;
        style.spacing.scroll.bar_width = 4.;
        style.spacing.scroll.floating_width = 4.;
        style.spacing.scroll.dormant_handle_opacity = 1.;
        style.spacing.scroll.floating_allocated_width = 0.;
        style.spacing.scroll.bar_outer_margin = 5.;
        style.spacing.scroll.bar_inner_margin = 0.;
        scroll.show(ui, contents).state.clamped_offset().y
    })
    .inner
}

fn chat_title(app: &RAyugramApp, id: i64) -> &str {
    app.chats
        .iter()
        .chain(&app.archived_chats)
        .find(|chat| chat.id == id)
        .map_or("", |chat| app.display_text(app.chat_display_title(chat)))
}

pub(super) fn success_message(panel: &Panel, count: usize) -> String {
    let count = count.min(i32::MAX as usize) as i32;
    let votes = crate::ui::chats::plural_ru(count, "голос", "голоса", "голосов");
    let Some(crate::telegram::channel_settings::BoostOptions::Transfer { slots, .. }) =
        &panel.boost_options
    else {
        return "Ваш голос учтён".into();
    };
    let sources: std::collections::BTreeMap<_, _> = slots
        .iter()
        .filter(|slot| panel.boost_selected.contains(&slot.id) || slots.len() == 1)
        .filter_map(|slot| slot.from.map(|id| (id, slot.group)))
        .collect();
    let total = sources.len() as i32;
    if total == 0 {
        return format!("Передано {count} {votes}");
    }
    let from = if sources.values().all(|group| *group) {
        crate::ui::chats::plural_ru(total, "группы", "групп", "групп")
    } else if sources.values().all(|group| !*group) {
        crate::ui::chats::plural_ru(total, "канала", "каналов", "каналов")
    } else {
        "групп и каналов"
    };
    format!("Передано {count} {votes} из {total} {from}")
}

fn padded(ui: &mut egui::Ui, pad: i8, inner: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(pad, 0))
        .show(ui, inner);
}

fn centered(ui: &mut egui::Ui, text: &str, size: f32, bold: bool, fg: Color32) {
    padded(ui, 24, |ui| {
        ui.vertical_centered(|ui| {
            ui.label(
                egui::RichText::new(text)
                    .font(if bold {
                        semibold(size)
                    } else {
                        FontId::proportional(size)
                    })
                    .color(fg),
            );
        });
    });
}

fn intro(ui: &mut egui::Ui, boost: &Boost, name: &str, broadcast: bool) {
    ui.add_space(32.);
    let title = if boost.mine > 0 {
        format!("Голос отдан за {name}!")
    } else if boost.next.is_none() {
        "Достигнут максимальный уровень".into()
    } else if broadcast {
        "Голосование за канал".into()
    } else {
        "Голосование за группу".into()
    };
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.), Sense::hover());
    paint_title(
        ui,
        row.shrink2(Vec2::new(24., 0.)),
        &title,
        boost.mine,
        true,
    );
    ui.add_space(5.);
    if let Some(next) = boost.next {
        let left = next.saturating_sub(boost.count).max(0);
        let votes = crate::ui::chats::plural_ru(left, "голос", "голоса", "голосов");
        let fg = color("boxTextFg");
        let mut description = egui::text::LayoutJob::default();
        description.halign = egui::Align::Center;
        description.wrap.max_width = (ui.available_width() - 48.).max(1.);
        let text_style = |font| egui::TextFormat {
            font_id: font,
            color: fg,
            line_height: Some(18.),
            ..Default::default()
        };
        description.append(name, 0., text_style(semibold(13.)));
        description.append(
            &format!(
                " осталось собрать ещё {left} {votes}, чтобы открыть доступ к новым возможностям."
            ),
            0.,
            text_style(FontId::proportional(13.)),
        );
        let galley = ui.painter().layout_job(description);
        let (rect, _) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), galley.size().y),
            Sense::hover(),
        );
        ui.painter().galley(rect.center_top(), galley, fg);
    } else {
        let noun = crate::ui::chats::plural_ru(boost.level, "история", "истории", "историй");
        centered(
            ui,
            &format!("{name} может публиковать {} {noun} в день.", boost.level),
            13.,
            false,
            color("boxTextFg"),
        );
    }
    ui.add_space(6.);
}

fn paint_title(ui: &egui::Ui, row: Rect, title: &str, count: usize, centered: bool) {
    let painter = ui.painter_at(row);
    let badge = (count > 1).then(|| {
        painter.layout_no_wrap(format!("x{count}"), semibold(13.), color("premiumButtonFg"))
    });
    let extra = badge.as_ref().map_or(0., |text| text.size().x + 14.);
    let font = semibold(17.);
    let fg = color("windowBoldFg");
    let (title, _) = crate::ui::appearance::elided_text(
        ui,
        title,
        font.clone(),
        fg,
        (row.width() - extra).max(1.),
    );
    let text = painter.layout_no_wrap(title, font, fg);
    let x = if centered {
        row.center().x - (text.size().x + extra) / 2.
    } else {
        row.left()
    };
    let badge_x = x + text.size().x + 6.;
    painter.galley(egui::pos2(x, row.center().y - text.size().y / 2.), text, fg);
    if let Some(badge) = badge {
        let rect = Rect::from_center_size(
            egui::pos2(badge_x + (badge.size().x + 8.) / 2., row.center().y),
            badge.size() + Vec2::new(8., 4.),
        );
        painter.rect_filled(rect, rect.height() / 2., color("premiumButtonBg2"));
        painter.galley(
            rect.center() - badge.size() / 2.,
            badge,
            color("premiumButtonFg"),
        );
    }
}

fn progress(ui: &mut egui::Ui, data: &Boost) {
    let values=crate::telegram::channel_tools::boosts::meter(data.level,data.count,data.level_start,data.next.unwrap_or_default(),data.mine>0);
    paint_limit(ui,values,24.);
}

pub(in crate::ui) fn paint_limit(ui:&mut egui::Ui,(level,count,start,next):(i32,i32,i32,i32),pad:f32) {
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 88.), Sense::hover());
    let bar = Rect::from_min_max(row.min + Vec2::new(pad, 59.), row.max - Vec2::new(pad, 1.));
    let painter = ui.painter();
    let left = format!("Уровень {level}");
    let right = format!("Уровень {}", level.saturating_add(1));
    let text_width = |text: &str| {
        painter
            .layout_no_wrap(text.into(), FontId::proportional(13.), Color32::WHITE)
            .size()
            .x
            + 22.
    };
    let position = progress_ratio(count - start, next - start, bar.width(), text_width(&left), text_width(&right));
    let scale = ui.ctx().pixels_per_point();
    let split = ((bar.left() + bar.width() * position) * scale).round() / scale;
    painter.rect_filled(bar, 5., color("windowBgRipple"));
    if position > 0. {
        gradient(
            &painter.with_clip_rect(Rect::from_min_max(bar.min, Pos2::new(split, bar.bottom()))),
            bar,
            5.,
            button_gradient(pad / row.width()),
            button_gradient(1. - pad / row.width()),
        );
    }
    let text = painter.layout_no_wrap(
        count.to_string(),
        FontId::proportional(16.),
        Color32::WHITE,
    );
    let badge_width = text.size().x + 44.;
    let half = (badge_width * 0.5).min(bar.width().max(0.) * 0.5);
    let x = (bar.left() + bar.width() * position).clamp(bar.left() + half, bar.right() - half);
    let badge = Rect::from_center_size(Pos2::new(x, row.top() + 21.), Vec2::new(badge_width, 32.));
    let badge_from = button_gradient((badge.left() - row.left()) / row.width());
    let badge_to = button_gradient((badge.right() - row.left()) / row.width());
    let tip = split.clamp(badge.left()+1.,badge.right()-1.) - badge.center().x;
    let center = tip.clamp(-(half-7.).max(0.),(half-7.).max(0.));
    painter.add(egui::Shape::convex_polygon(
        vec![
            badge.center_bottom() + Vec2::new(center - 7., -3.),
            badge.center_bottom() + Vec2::new(center + 7., -3.),
            badge.center_bottom() + Vec2::new(tip, 6.),
        ],
        badge_from.lerp_to_gamma(badge_to, 0.5),
        egui::Stroke::NONE,
    ));
    gradient(painter, badge, 16., badge_from, badge_to);
    let boost = assets::load_adaptive_mask(ui.ctx(), "vote-boost-glyph", icon!("limits/boost"));
    assets::paint_icon(
        painter,
        &boost,
        Rect::from_center_size(badge.left_center() + Vec2::new(19., 0.), Vec2::splat(24.)),
        Color32::WHITE,
    );
    painter.text(
        badge.center() + Vec2::new(10., 0.),
        Align2::CENTER_CENTER,
        count,
        FontId::proportional(16.),
        Color32::WHITE,
    );
    painter.text(
        bar.left_center() + Vec2::new(11., 0.),
        Align2::LEFT_CENTER,
        left,
        FontId::proportional(13.),
        Color32::WHITE,
    );
    painter.text(
        bar.right_center() - Vec2::new(11., 0.),
        Align2::RIGHT_CENTER,
        right,
        FontId::proportional(13.),
        Color32::WHITE,
    );
}

fn button_gradient(position: f32) -> Color32 {
    let position = position.clamp(0., 1.);
    let mid = color("premiumButtonBg2");
    if position <= 0.6 {
        color("premiumButtonBg1").lerp_to_gamma(mid, position / 0.6)
    } else {
        mid.lerp_to_gamma(color("premiumButtonBg3"), (position - 0.6) / 0.4)
    }
}

fn progress_ratio(index: i32, count: i32, width: f32, left: f32, right: f32) -> f32 {
    if index <= 0 || width <= 0. {
        return 0.;
    }
    if index >= count {
        return 1.;
    }
    if count == 2 {
        return 0.5;
    }
    let average = width / count as f32;
    let first = average.max(left).min(width * 0.5);
    let last = average.max(right).min(width * 0.5);
    let middle = (width - first - last) / (count - 2) as f32;
    (first + (index - 1) as f32 * middle) / width
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn votes_progress_reserves_space_for_both_level_labels() {
        let ratio = progress_ratio(10, 51, 316., 82., 82.);
        assert!((ratio * 316. - 110.0).abs() < 0.1);
        assert_eq!(progress_ratio(0, 51, 316., 82., 82.), 0.);
        assert_eq!(progress_ratio(51, 51, 316., 82., 82.), 1.);
        assert_eq!(progress_ratio(1, 2, 316., 82., 82.), 0.5);
    }
}

pub(in crate::ui) fn gradient(painter: &egui::Painter, rect: Rect, radius: f32, from: Color32, to: Color32) {
    gradient_stops(painter,rect,radius,|v|from.lerp_to_gamma(to,v));
}

pub(in crate::ui) fn gradient_stops(painter:&egui::Painter, rect:Rect, radius:f32, shade: impl Fn(f32)->Color32) {
    let centers = [
        rect.right_bottom() + Vec2::new(-radius, -radius),
        rect.left_bottom() + Vec2::new(radius, -radius),
        rect.left_top() + Vec2::splat(radius),
        rect.right_top() + Vec2::new(-radius, radius),
    ];
    let mut mesh = egui::Mesh::default();
    let half_pixel = 0.5 / painter.ctx().pixels_per_point();
    mesh.colored_vertex(rect.center(), shade(0.5));
    for (index, center) in centers.into_iter().enumerate() {
        for step in 0..=10 {
            let angle = (index as f32 + step as f32 / 10.) * std::f32::consts::FRAC_PI_2;
            let direction = Vec2::angled(angle);
            let point = center + direction * (radius - half_pixel).max(0.);
            let tint = shade(
                ((point.x - rect.left()) / rect.width().max(1.)).clamp(0., 1.),
            );
            mesh.colored_vertex(point, tint);
            mesh.colored_vertex(
                center + direction * (radius + half_pixel),
                Color32::TRANSPARENT,
            );
        }
    }
    for edge in 0..44 {
        let inner = 1 + 2 * edge;
        let next = 1 + 2 * ((edge + 1) % 44);
        mesh.add_triangle(0, inner, next);
        mesh.add_triangle(inner, inner + 1, next);
        mesh.add_triangle(inner + 1, next + 1, next);
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn levels(ui: &mut egui::Ui, first_level: i32, channel: bool, features: &BoostFeatures) {
    let defaults = if channel {
        [
            ("channel_profile_bg_icon_level_min", 7),
            ("channel_emoji_status_level_min", 8),
            ("channel_wallpaper_level_min", 9),
            ("channel_custom_wallpaper_level_min", 10),
        ]
    } else {
        [
            ("group_profile_bg_icon_level_min", 5),
            ("group_emoji_status_level_min", 8),
            ("group_wallpaper_level_min", 9),
            ("group_custom_wallpaper_level_min", 10),
        ]
    };
    let limit = |key: &str, default: i32| {
        features
            .settings
            .get(key)
            .copied()
            .unwrap_or(default)
            .max(1)
    };
    let [cover, status, wallpapers, custom] = defaults.map(|(key, value)| limit(key, value));
    let translate = limit("channel_autotranslation_level_min", 3);
    let sponsored = if channel {
        limit("channel_restrict_sponsored_level_min", 20)
    } else {
        0
    };
    let emoji = limit("group_emoji_stickers_level_min", 4);
    let voice = limit("group_transcribe_level_min", 6);
    let background = limit("channel_bg_icon_level_min", 4);
    let profile_levels: Vec<_> = features
        .profile_levels
        .iter()
        .map(|&(channel_min, group_min)| if channel { channel_min } else { group_min })
        .collect();
    let first_color = profile_levels
        .iter()
        .copied()
        .filter(|level| *level > 0)
        .min()
        .unwrap_or(1);
    let start = first_level.max(1);
    let color_levels = if channel {
        &features.link_levels
    } else {
        &features.group_name_levels
    };
    let low_max = [
        start,
        cover,
        status,
        wallpapers,
        custom,
        if channel {
            translate.max(background)
        } else {
            voice.max(emoji)
        },
        features.name_levels.iter().copied().max().unwrap_or(0),
        color_levels.iter().copied().max().unwrap_or(0),
        profile_levels.iter().copied().max().unwrap_or(0),
    ]
    .into_iter()
    .max()
    .unwrap_or(start)
    .min(64);
    let highest = low_max.max(sponsored).min(64);
    for level in start..=highest {
        if (low_max < level) && (level < highest) {
            continue;
        }
        badge(
            ui,
            &if level == start {
                format!("На уровне {level} доступны:")
            } else {
                format!("Уровень {level}")
            },
        );
        if sponsored > 0 && level >= sponsored {
            feature_row(
                ui,
                "Отключение рекламы",
                "off_sponsored",
                icon!("settings/premium/features/feature_off_sponsored"),
            );
        }
        if level >= custom {
            feature_row(
                ui,
                if channel {
                    "Загрузка собственных обоев"
                } else {
                    "Свои обои для группы"
                },
                "custombg",
                icon!("settings/premium/features/feature_custombg"),
            );
        }
        if level >= wallpapers {
            feature_row(
                ui,
                &format!(
                    "{} обоев для {}",
                    features.wallpapers_count,
                    if channel {
                        "канала"
                    } else {
                        "группы"
                    }
                ),
                "wallpaper",
                icon!("settings/premium/features/feature_wallpaper"),
            );
        }
        if level >= status {
            feature_row(
                ui,
                "1000+ эмодзи-статусов",
                "status",
                icon!("settings/premium/features/feature_status"),
            );
        }
        if level >= cover {
            feature_row(
                ui,
                if channel {
                    "Фоновый эмодзи для обложки канала"
                } else {
                    "Фоновый эмодзи для обложки группы"
                },
                "profile_cover",
                icon!("settings/premium/features/feature_profile_cover"),
            );
        }
        let colors = profile_levels
            .iter()
            .filter(|value| (start..=level).contains(&(**value).max(first_color)))
            .count() as i32;
        if colors > 0 {
            let noun = crate::ui::chats::plural_ru(colors, "цвет", "цвета", "цветов");
            feature_row(
                ui,
                &format!(
                    "{colors} {noun} для обложки {}",
                    if channel {
                        "канала"
                    } else {
                        "группы"
                    }
                ),
                "color_profile",
                icon!("settings/premium/features/feature_color_profile"),
            );
        }
        if channel {
            if level >= background {
                feature_row(
                    ui,
                    "Фоновый эмодзи для ссылок и цитат",
                    "links2",
                    icon!("settings/premium/features/feature_links2"),
                );
            }
            let links = features
                .link_levels
                .iter()
                .filter(|value| (start..=level).contains(value))
                .count();
            if links > 0 {
                feature_row(
                    ui,
                    &format!("{links} {} оформления ссылок и цитат",crate::ui::chats::plural_ru(links as i32,"стиль","стиля","стилей")),
                    "links",
                    icon!("settings/premium/features/feature_links"),
                );
            }
            let names = features
                .name_levels
                .iter()
                .filter(|value| (start..=level).contains(value))
                .count();
            if names > 0 {
                feature_row(
                    ui,
                    &format!("{names} {} для названия канала",crate::ui::chats::plural_ru(names as i32,"цвет","цвета","цветов")),
                    "color_names",
                    icon!("settings/premium/features/feature_color_names"),
                );
            }
            let reactions = crate::ui::chats::plural_ru(
                level,
                "нестандартная реакция",
                "нестандартные реакции",
                "нестандартных реакций",
            );
            feature_row(
                ui,
                &format!("{level} {reactions}"),
                "reactions",
                icon!("settings/premium/features/feature_reactions"),
            );
        }
        let noun = crate::ui::chats::plural_ru(level, "история", "истории", "историй");
        feature_row(
            ui,
            &format!("{level} {noun} в день"),
            "stories",
            icon!("settings/premium/features/feature_stories"),
        );
        if channel && level >= translate {
            feature_row(
                ui,
                "Автоперевод сообщений",
                "translate",
                icon!("menu/translate"),
            );
        }
        if !channel && level >= voice {
            feature_row(
                ui,
                "Расшифровка голосовых сообщений",
                "voice",
                icon!("settings/premium/features/feature_voice"),
            );
        }
        if !channel && level >= emoji {
            feature_row(
                ui,
                "Набор эмодзи группы",
                "emoji_pack",
                icon!("settings/premium/features/feature_emoji_pack"),
            );
        }
    }
}

fn badge(ui: &mut egui::Ui, label: &str) {
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 42.), Sense::hover());
    if !ui.is_rect_visible(row) {
        return;
    }
    let font = semibold(13.);
    let galley = ui
        .painter()
        .layout_no_wrap(label.into(), font, Color32::WHITE);
    let center = egui::pos2(row.center().x, row.top() + 21.5);
    let rect = Rect::from_center_size(center, Vec2::new(galley.size().x + 24., 27.));
    ui.painter().hline(
        (row.left() + 24.)..=(rect.left() - 12.),
        rect.center().y,
        egui::Stroke::new(1., color("windowSubTextFg")),
    );
    ui.painter().hline(
        (rect.right() + 12.)..=(row.right() - 24.),
        rect.center().y,
        egui::Stroke::new(1., color("windowSubTextFg")),
    );
    gradient(
        ui.painter(),
        rect,
        13.5,
        color("premiumButtonBg1"),
        color("premiumButtonBg2"),
    );
    ui.painter()
        .galley(rect.center() - galley.size() * 0.5, galley, Color32::WHITE);
}

fn feature_row(ui: &mut egui::Ui, text: &str, key: &'static str, masks: [&[u8]; 3]) {
    let fg = color("boxTextFg");
    let format = |font_id| egui::TextFormat {
        font_id,
        color: fg,
        line_height: Some(18.),
        ..Default::default()
    };
    let mut layout = egui::text::LayoutJob::default();
    layout.wrap.max_width = (ui.available_width() - 88.).max(1.);
    let prefix = text.find(' ').unwrap_or(text.len());
    if text[..prefix]
        .chars()
        .all(|ch| ch.is_ascii_digit() || ch == '+')
    {
        layout.append(&text[..prefix], 0., format(semibold(13.)));
        layout.append(&text[prefix..], 0., format(FontId::proportional(13.)));
    } else {
        layout.append(text, 0., format(FontId::proportional(13.)));
    }
    let galley = ui.painter().layout_job(layout);
    let (row, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), (galley.size().y + 12.).max(30.)),
        Sense::hover(),
    );
    if !ui.is_rect_visible(row) {
        return;
    }
    let icon = assets::load_adaptive_mask(ui.ctx(), key, masks);
    assets::paint_icon(
        ui.painter(),
        &icon,
        Rect::from_center_size(row.left_center() + Vec2::new(40., 0.), Vec2::splat(24.)),
        color("windowBgActive"),
    );
    ui.painter_at(row).galley(
        row.left_center() + Vec2::new(64., -galley.size().y / 2.),
        galley,
        fg,
    );
}

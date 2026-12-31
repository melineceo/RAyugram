//! Owner-side explanation (Ui::AskBoostBox). This dialog shares the meter
//! with the voting UI, but its only actions are copying a link and statistics.
use super::*;
use crate::telegram::settings_security::labels::{counted, tr};
use crate::ui::{appearance::elided_text, scroll};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::ui::channel_settings) enum Reason {
    Autotranslation(i32),
    Reactions(usize),
    Color(i32),
    Status(i32),
    EmojiPack(i32),
    Sponsored(i32),
}

impl Reason {
    pub(in crate::ui::channel_settings) fn level(self) -> i32 {
        match self {
            Self::Autotranslation(n) | Self::Color(n) | Self::Status(n) | Self::EmojiPack(n) | Self::Sponsored(n) => n,
            Self::Reactions(n) => i32::try_from(n).unwrap_or(i32::MAX),
        }
    }

    fn labels(self, channel: bool) -> (&'static str, String) {
        let n = self.level().max(0) as usize;
        let (title, key, fallback) = match self {
            Self::Autotranslation(_) => (
                tr(
                    "lng_boost_channel_title_autotranslate",
                    "Автоперевод сообщений",
                ),
                "lng_boost_channel_needs_level_autotranslate",
                "Вы сможете включить автоматический перевод сообщений, когда канал достигнет **уровня {count}**.",
            ),
            Self::Reactions(_) => (
                tr("lng_boost_channel_title_reactions", "Нестандартные реакции"),
                "lng_boost_channel_needs_level_reactions",
                "Чтобы добавить нестандартные реакции (**{same_count}**), каналу нужно достичь **уровня {count}**.",
            ),
            Self::Color(_) => (
                tr("lng_boost_channel_title_color", "Оформление канала"),
                "lng_boost_channel_needs_level_color",
                "Вы сможете изменить цвет канала, когда он достигнет **уровня {count}**.",
            ),
            Self::Status(_) if channel => (
                tr("lng_boost_channel_title_status", "Эмодзи-статус"),
                "lng_boost_channel_needs_level_status",
                "Вы сможете установить эмодзи-статус, когда канал достигнет **уровня {count}**.",
            ),
            Self::Status(_) => (
                tr("lng_boost_channel_title_status", "Эмодзи-статус"),
                "lng_boost_group_needs_level_status",
                "Вы сможете установить эмодзи-статус, когда группа достигнет **уровня {count}**.",
            ),
            Self::Sponsored(_) => (
                tr("lng_boost_channel_title_cpm","Голоса за канал"),
                "lng_boost_channel_needs_level_cpm",
                "Чтобы отключить рекламу, канал должен достичь **уровня {count}**.",
            ),
            Self::EmojiPack(_) => (
                tr("lng_boost_group_title_emoji", "Набор эмодзи группы"),
                "lng_boost_group_needs_level_emoji",
                "Вы сможете выбрать набор эмодзи, когда группа достигнет **уровня {count}**.",
            ),
        };
        let explanation = counted(key, n, [fallback; 3]).replace("{same_count}", &n.to_string());
        let ask = if matches!(self, Self::EmojiPack(_))
            || (!channel && matches!(self, Self::Status(_)))
        {
            tr(
                "lng_boost_group_ask",
                "Предложите участникам с подпиской **Premium** проголосовать по ссылке:",
            )
        } else {
            tr(
                "lng_boost_channel_ask",
                "Предложите **Premium**-подписчикам проголосовать по ссылке:",
            )
        };
        (title, format!("{explanation}\n\n{ask}"))
    }
}

fn explanation(ui: &mut egui::Ui, reason: Reason, channel: bool) {
    let (title, hint) = reason.labels(channel);
    let (title_rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.), Sense::hover());
    ui.painter().text(
        title_rect.center(),
        Align2::CENTER_CENTER,
        title,
        semibold(16.),
        color("boxTextFg"),
    );
    ui.add_space(5.);
    let fg = color("boxTextFg");
    let mut text = egui::text::LayoutJob::default();
    text.halign = egui::Align::Center;
    text.wrap.max_width = (ui.available_width() - 48.).max(1.);
    for (index, part) in hint.split("**").enumerate() {
        if part.is_empty() {
            continue;
        }
        text.append(
            part,
            0.,
            egui::TextFormat {
                color: fg,
                font_id: if index % 2 == 0 {
                    FontId::proportional(13.)
                } else {
                    semibold(13.)
                },
                line_height: Some(18.),
                ..Default::default()
            },
        );
    }
    let layout = ui.painter().layout_job(text);
    let (row, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), layout.size().y),
        Sense::hover(),
    );
    ui.painter_at(row).galley(row.center_top(), layout, fg);
}

fn copy(ui: &egui::Ui, data: &Boost) -> Option<Action> {
    if data.link.is_empty() {
        return None;
    }
    ui.ctx().copy_text(data.link.clone());
    Some(Action::Notice(
        tr("lng_username_copied", "Ссылка скопирована").into(),
    ))
}

fn link(ui: &mut egui::Ui, data: &Boost) -> Option<Action> {
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 42.), Sense::hover());
    let field = row.shrink2(Vec2::new(24., 0.));
    let mut stats = field;
    stats.min.x = (field.right() - 40.).max(field.left());
    let text = Rect::from_min_max(field.min, stats.left_bottom());
    let link = ui.interact(
        text,
        ui.scope_id().with("ask-boost-copy"),
        if data.link.is_empty() {
            Sense::hover()
        } else {
            Sense::click()
        },
    );
    let stats_hit = ui
        .interact(stats, ui.scope_id().with("ask-boost-stats"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let bg = color(if link.is_pointer_button_down_on() {
        "windowBgOver"
    } else {
        "boxDividerBg"
    });
    ui.painter().rect_filled(field, 5., bg);
    let fg = color("windowFg");
    let font = FontId::proportional(13.);
    let shown = elided_text(
        ui,
        &data.link,
        font.clone(),
        fg,
        (field.width() - 85.).max(0.),
    )
    .0;
    ui.painter()
        .text(field.center(), Align2::CENTER_CENTER, shown, font, fg);
    let mask = assets::load_adaptive_mask(ui.ctx(), "ask-boost-statistics", icon!("menu/stats"));
    assets::paint_icon(
        ui.painter(),
        &mask,
        Rect::from_center_size(stats.center(), Vec2::splat(24.)),
        color("menuIconFgOver"),
    );
    if stats_hit.clicked() {
        Some(Action::BoostStatistics)
    } else if !data.link.is_empty()
        && link
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    {
        copy(ui, data)
    } else {
        None
    }
}

pub(in crate::ui::channel_settings) fn show(
    ui: &mut egui::Ui,
    data: &Boost,
    reason: Reason,
    channel: bool,
    available: f32,
) -> Option<Action> {
    let height = (available - 20.).max(100.);
    ui.spacing_mut().item_spacing.y = 0.;
    ui.set_max_height(height);
    let top = ui.next_widget_position();
    let mut action = None;
    let out = scroll::vertical(ui, "ask-boost-features", false)
        .min_scrolled_height(1.)
        .max_height(height - 66.)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.add_space(24.);
            progress(ui, data);
            ui.add_space(32.);
            explanation(ui, reason, channel);
            ui.add_space(6.);
            action = link(ui, data);
            if let Some(features) = &data.features {
                levels(
                    ui,
                    data.level.saturating_add(i32::from(data.next.is_some())),
                    channel,
                    features,
                );
            }
        });
    scroll::overlay(ui, &out, scroll::Kind::Dialogs);
    let (footer, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 66.), Sense::hover());
    let button = footer.shrink2(Vec2::new(16., 12.));
    if active_button(
        ui,
        button,
        tr("lng_boost_channel_ask_button", "Копировать ссылку"),
        !data.link.is_empty(),
    ) {
        action = copy(ui, data);
    }
    let bounds = Rect::from_min_size(top, Vec2::new(ui.available_width(), 48.));
    let mut overlay = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
    if header(&mut overlay, None) {
        return Some(Action::Close);
    }
    action
}

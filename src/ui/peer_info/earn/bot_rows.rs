//! Profile::ActionsFiller::addBalanceActions and EditPeerInfoBox use
//! separate destinations for a bot's currencies, unlike a channel.
use super::*;
use crate::telegram::peer_info::{Info, Overview, bot::Details};
use crate::ui::channel_tools::resource;
use std::sync::OnceLock;

fn menu_icon(ui: &egui::Ui, unit: Unit, center: Pos2, editing: bool) {
    let ink = color(if editing {
        "menuIconFgOver"
    } else {
        "windowBoldFg"
    });
    match unit {
        Unit::Stars => {
            // Earn::MenuIconCredits uses the outline of the premium star.
            static OUTLINE: OnceLock<String> = OnceLock::new();
            let bytes = OUTLINE.get_or_init(|| {
                settings_store::artwork::STAR_SVG
                    .replace("gradientPlaceholder", "")
                    .replace("#fff", "none")
                    .replace("stroke=\"none\"", "stroke=\"#fff\"")
                    .replace("stroke-width=\"1\"", "stroke-width=\"5\"")
                    .replace("viewBox=\"0 0 84 81\"", "viewBox=\"-5 -5 94 91\"")
            });
            let px = (21. * ui.ctx().pixels_per_point()).ceil() as u32;
            let texture = assets::load_svg_mask(ui.ctx(), "bot-balance-star", bytes.as_bytes(), px);
            assets::paint_icon(
                ui.painter(),
                &texture,
                Rect::from_center_size(center, Vec2::splat(21.)),
                ink,
            );
        }
        Unit::Ton => {
            // The source clears the inner six pixels of info_report before
            // painting the currency. Clip the original mask instead of filling
            // the hole with a guessed background (the row can be hovered).
            let size = if editing { 24. } else { 32. };
            let texture = assets::load_adaptive_mask(
                ui.ctx(),
                "info/info_report",
                resource!("info/info_report"),
            );
            let bounds = Rect::from_center_size(center, Vec2::splat(size));
            let hole = Rect::from_center_size(center, vec2(6., 12.));
            for clip in [
                Rect::from_min_max(bounds.min, pos2(hole.left(), bounds.bottom())),
                Rect::from_min_max(pos2(hole.right(), bounds.top()), bounds.max),
                Rect::from_min_max(pos2(hole.left(), bounds.top()), hole.right_top()),
                Rect::from_min_max(hole.left_bottom(), pos2(hole.right(), bounds.bottom())),
            ] {
                assets::paint_icon(&ui.painter_at(clip), &texture, bounds, ink);
            }
            currency_icon(ui, unit, center, 13., ink);
        }
    }
}

pub(in crate::ui::peer_info) fn balances(
    ui: &mut egui::Ui,
    bot: &Details,
    info: &Info,
    overview: Option<&Overview>,
    editing: bool,
) -> Option<View> {
    let data = overview.filter(|_| bot.editable)?;
    let ton = data.ton.filter(|n| info.can_view_revenue && *n > 0);
    let stars = data
        .balance
        .as_deref()
        .filter(|s| info.show_balance && super::super::positive_balance(s));
    if ton.is_none() && stars.is_none() {
        return None;
    }
    if !editing {
        appearance::subsection_title(ui, tr("lng_manage_peer_bot_balance", "Баланс"));
    }
    let mut opened = None;
    for (unit, label, view) in [
        (
            Unit::Ton,
            tr("lng_manage_peer_bot_balance_currency", "Toncoin"),
            View::Earn,
        ),
        (
            Unit::Stars,
            tr("lng_manage_peer_bot_balance_credits", "Звёзды"),
            View::Revenue,
        ),
    ] {
        let value = match unit {
            Unit::Ton => ton.map(|v| number(v, unit, false)),
            Unit::Stars => stars.map(str::to_owned),
        };
        let Some(value) = value else {
            continue;
        };
        let rect = item(ui, 38.);
        let hit = hover(ui, rect, ("bot-balance", editing, unit == Unit::Ton), true);
        let center = rect.left_center() + vec2(if editing { 34. } else { 36. }, 0.);
        menu_icon(ui, unit, center, editing);
        let fg = color("windowActiveTextFg");
        let font = FontId::proportional(13.);
        let title = ui.painter().text(
            rect.left_center() + vec2(if editing { 60. } else { 79. }, 0.),
            Align2::LEFT_CENTER,
            label,
            font.clone(),
            color("windowFg"),
        );
        let right = rect.right() - 22.;
        let width = (right - title.right() - if editing { 10. } else { 28. }).max(1.);
        let (value, _) = appearance::elided_text(ui, &value, font.clone(), fg, width);
        let bounds =
            ui.painter()
                .text(pos2(right, center.y), Align2::RIGHT_CENTER, value, font, fg);
        if !editing && bounds.left() > title.right() + 20. {
            currency_icon(ui, unit, bounds.left_center() - vec2(11., 0.), 14., fg);
        }
        if hit.clicked() {
            opened = Some(view);
        }
    }
    if !editing {
        ui.add_space(6.);
        divider(ui);
        ui.add_space(6.);
    }
    opened
}

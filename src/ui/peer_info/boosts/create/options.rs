use super::*;
use crate::ui::{appearance::elided_text, channel_settings::group, settings_store::artwork};

fn amount(currency: &str, value: i64) -> String {
    let text = crate::telegram::store_settings::bot_payments::price(currency, value);
    let (digits, part) = text.split_at(text.find([',', ' ']).unwrap_or(text.len()));
    let mut output = String::new();
    for (i, d) in digits.char_indices() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            output.push('\u{a0}');
        }
        output.push(d);
    }
    output + part
}
fn discount(p: &Premium, options: &[Premium]) -> Option<(i64, i32)> {
    // api_premium_option.cpp compares the cheapest total *of this currency*
    // at an equal duration. The payment amount is always the quoted integer.
    let base = options
        .iter()
        .filter(|q| q.price.currency == p.price.currency && q.months > 0)
        .min_by_key(|q| q.price.amount)?;
    let baseline = base.price.amount as f64 / base.months as f64 * p.months as f64;
    let percent = ((1. - p.price.amount as f64 / baseline) * 100.).round() as i32;
    (percent > 0).then_some((baseline.round() as i64, percent))
}
fn premium_row(
    ui: &mut egui::Ui,
    index: usize,
    p: &Premium,
    all: &[Premium],
    chosen: bool,
) -> bool {
    let row = item(ui, 60.);
    let r = Rect::from_min_max(row.min + vec2(19., 2.), row.max - vec2(17., 2.));
    if !ui.is_rect_visible(row) {
        return false;
    }
    let hit = ui
        .interact(r, ui.scope_id().with(("duration", index)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let blend = |step: f32| {
        color("premiumButtonBg1").lerp_to_gamma(
            color("premiumButtonBg2"),
            (index as f32 + step) / all.len() as f32,
        )
    };
    let t = ui.ctx().animate_bool_with_time(
        hit.id.with("r"),
        chosen,
        crate::ui::power::interface_duration(ui.ctx(), 0.12),
    );
    let at = r.left_center() + vec2(24., 0.);
    let ring = color("checkboxFg").lerp_to_gamma(blend(0.5), t);
    ui.painter().circle_stroke(at, 9., (2., ring));
    if t > 0. {
        ui.painter().circle_filled(at, 5. * t, ring);
    }
    if chosen {
        // The gradient is shared vertically between the option rows.
        for j in 0..14 {
            let y = r.top() + j as f32 * 4.;
            let clip = Rect::from_min_size(egui::pos2(r.left(), y), vec2(r.width(), 4.));
            ui.painter().with_clip_rect(clip).rect_stroke(
                r,
                9.,
                (2., blend((j as f32 + 0.5) / 14.)),
                egui::StrokeKind::Inside,
            );
        }
    }
    let title = if p.months % 12 == 0 {
        counted(
            "lng_years",
            (p.months / 12) as usize,
            ["{count} год", "{count} года", "{count} лет"],
        )
    } else {
        counted(
            "lng_months",
            p.months as usize,
            ["{count} месяц", "{count} месяца", "{count} месяцев"],
        )
    };
    let name = list::label(
        ui,
        r.min + vec2(53., 16.),
        title,
        semibold(13.),
        color("windowFg"),
    );
    let total = ui.painter().text(
        r.right_center() - vec2(15., 0.),
        Align2::RIGHT_CENTER,
        amount(&p.price.currency, p.price.amount),
        FontId::proportional(13.),
        color("windowFg"),
    );
    let mut pos = r.min + vec2(53., 38.);
    let stroke = color("windowSubTextFg");
    let font = FontId::proportional(12.);
    let mut width = (total.left() - 6. - pos.x).max(0.);
    let value = format!(
        "{} × {}",
        amount(
            &p.price.currency,
            (p.price.amount as f64 / p.users as f64).round() as i64
        ),
        p.users
    );
    if let Some((old, pct)) = discount(p, all) {
        let percent = ui.painter().layout_no_wrap(
            format!("−{pct}%"),
            semibold(11.),
            color("premiumButtonFg"),
        );
        let badge = Rect::from_min_size(
            name.right_center() + vec2(5., -9.),
            vec2(percent.size().x + 10., 18.),
        );
        ui.painter().rect_filled(badge, 4., blend(0.28));
        ui.painter().galley(
            badge.center() - percent.size() * 0.5,
            percent,
            color("premiumButtonFg"),
        );
        let old = amount(&p.price.currency, old);
        let old = ui.painter().layout_no_wrap(old, font.clone(), stroke);
        let full = ui
            .painter()
            .layout_no_wrap(value.clone(), font.clone(), stroke)
            .size()
            .x;
        if full + old.size().x + 3. <= width {
            let old_width = old.size().x;
            ui.painter()
                .galley(pos - vec2(0., old.size().y / 2.), old, stroke);
            ui.painter()
                .hline(pos.x..=pos.x + old_width, pos.y, (1., stroke));
            pos.x += old_width + 3.;
            width -= old_width + 3.;
        }
    }
    list::label(
        ui,
        pos,
        elided_text(ui, &value, font.clone(), stroke, width).0,
        font,
        stroke,
    );
    hit.clicked()
}
pub(super) fn terms(ui: &mut egui::Ui) -> bool {
    group::link_text(
        ui,
        tr(
            "lng_premium_gift_terms",
            "Подробнее ознакомиться с преимуществами подписки Telegram Premium можно {link}.",
        ),
        tr("lng_premium_gift_terms_link", "здесь"),
    )
}

impl Form {
    pub(super) fn options(&mut self, ui: &mut egui::Ui) -> bool {
        let title = counted(
            "lng_giveaway_duration_title",
            self.users().max(0) as usize,
            [
                "Срок действия Premium-подписки",
                "Срок действия Premium-подписок",
                "Срок действия Premium-подписок",
            ],
        );
        view::section(ui, &title);
        let options = self.durations();
        for (i, p) in options.iter().enumerate() {
            if premium_row(ui, i, p, &options, self.months == p.months) {
                self.months = p.months;
            }
        }
        ui.add_space(5.);
        terms(ui)
    }
    fn title_count(&self, ui: &mut egui::Ui, title: &str, show: bool) {
        let r = view::section(ui, title);
        if show {
            let n = self.boosts().max(0) as usize;
            ui.painter().text(
                r.right_center() + vec2(-24., 2.),
                Align2::RIGHT_CENTER,
                counted(
                    "lng_giveaway_quantity",
                    n,
                    ["{count} голос", "{count} голоса", "{count} голосов"],
                ),
                semibold(14.),
                color("windowActiveTextFg"),
            );
        }
    }
    pub(super) fn bundles(&mut self, ui: &mut egui::Ui) {
        self.title_count(
            ui,
            tr("lng_giveaway_credits_options_title", "Призовой фонд"),
            true,
        );
        let Some(catalog) = &self.catalog else {
            return;
        };
        let mut more = false;
        let mut changed = false;
        for (i, b) in catalog.stars.iter().enumerate() {
            if b.extended && !b.default && !self.expanded {
                more = true;
                continue;
            }
            let r = item(ui, 52.);
            if !ui.is_rect_visible(r) {
                continue;
            }
            let hit = list::row_hit(ui, r, ("bundle", i));
            if hit.clicked() {
                self.bundle = i;
                changed = true;
            }
            controls::paint_radio(
                ui,
                hit.id,
                r.left_center() + vec2(35., 0.),
                i == self.bundle,
            );
            let status = b
                .winners
                .iter()
                .find(|(n, _)| *n == self.count)
                .map(|&(_, each)| {
                    counted(
                        "lng_giveaway_credits_option_status",
                        each as usize,
                        ["{count} каждому победителю"; 3],
                    )
                });
            let p = r.left_center() + vec2(58., if status.is_some() { -9. } else { 0. });
            let width = artwork::credits_stack(ui, p, i + 1);
            let price = ui.painter().text(
                r.right_center() - vec2(24., 0.),
                Align2::RIGHT_CENTER,
                amount(&b.price.currency, b.price.amount),
                FontId::proportional(13.),
                color("windowFg"),
            );
            let x = p.x + width + 5.;
            let label = giveaway::stars("lng_credits_summary_options_credits", b.stars);
            let text = elided_text(
                ui,
                &label,
                semibold(13.),
                color("windowFg"),
                price.left() - x - 6.,
            )
            .0;
            list::label(
                ui,
                egui::pos2(x, p.y),
                text,
                semibold(13.),
                color("windowFg"),
            );
            if let Some(label) = status {
                let font = FontId::proportional(12.);
                let fg = color("windowSubTextFg");
                let text = elided_text(ui, &label, font.clone(), fg, price.left() - p.x - 5.).0;
                list::label(ui, p + vec2(0., 21.), text, font, fg);
            }
        }
        if changed {
            self.normalize();
        }
        if more {
            let r = item(ui, 38.);
            if list::row_hit(ui, r, "extended").clicked() {
                self.expanded = true;
            }
            let fg = color("windowActiveTextFg");
            let name = tr("lng_stories_show_more", "Показать больше");
            let label = ui.painter().text(
                r.center() - vec2(8., 0.),
                Align2::CENTER_CENTER,
                name,
                FontId::proportional(14.),
                fg,
            );
            let p = label.right_center() + vec2(10., 0.);
            ui.painter().add(egui::Shape::line(
                vec![p + vec2(-4., -2.), p + vec2(0., 2.), p + vec2(4., -2.)],
                (1.5, fg),
            ));
        }
        ui.add_space(6.);
        hint(
            ui,
            tr(
                "lng_giveaway_credits_options_about",
                "Выберите, сколько звёзд Вы хотите разыграть и сколько голосов получить на 1 год.",
            ),
        );
    }
    pub(super) fn slider(&mut self, ui: &mut egui::Ui) {
        let values = self.presets();
        if values.len() < 2 {
            return;
        }
        let max = (values.len() - 1).min(u16::MAX as usize) as u16;
        let mut index = values.iter().position(|n| *n == self.count).unwrap_or(0) as u16;
        let title = if self.stars {
            tr(
                "lng_giveaway_credits_quantity_title",
                "Количество победителей",
            )
        } else {
            tr("lng_giveaway_quantity_title", "Количество призов")
        };
        self.title_count(ui, title, !self.stars);
        let r = item(ui, 55.);
        let bar = Rect::from_min_max(r.min + vec2(22., 24.), r.max - vec2(22., 16.));
        let mut slider = ui.new_child(egui::UiBuilder::new().max_rect(bar));
        if controls::settings_slider(
            &mut slider,
            self.id.with("quantity"),
            &mut index,
            0..=max,
            true,
        )
        .changed()
        {
            self.count = values[index as usize];
            self.normalize();
        }
        let x = bar.left() + 7.5 + (bar.width() - 15.) * f32::from(index) / f32::from(max);
        ui.painter().text(
            egui::pos2(x, r.top() + 9.),
            Align2::CENTER_CENTER,
            self.count,
            FontId::proportional(13.),
            color("windowActiveTextFg"),
        );
        hint(
            ui,
            if self.stars {
                tr(
                    "lng_giveaway_credits_quantity_about",
                    "Выберите, скольким победителям достанутся звёзды.",
                )
            } else {
                tr(
                    "lng_giveaway_quantity_about",
                    "Выберите, сколько Premium-подписок Вы хотите разыграть — и сколько голосов получить.",
                )
            },
        );
    }
}

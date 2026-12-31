use super::*;
use crate::ui::{appearance::elided_text, multi_select};

pub(super) fn section(ui: &mut egui::Ui, title: &str) -> Rect {
    let r = item(ui, 40.);
    list::label(
        ui,
        r.min + vec2(22., 22.),
        title,
        semibold(14.),
        color("windowActiveTextFg"),
    );
    r
}
pub(super) fn type_row(
    ui: &mut egui::Ui,
    key: impl std::hash::Hash + std::fmt::Debug,
    selected: bool,
    art: Option<bool>,
    title: &str,
    status: &str,
    link: bool,
) -> bool {
    let r = item(ui, if art.is_some() { 52. } else { 50. });
    let hit = list::row_hit(ui, r, key);
    controls::paint_radio(ui, hit.id, r.left_center() + vec2(32., 0.), selected);
    let x = if let Some(stars) = art {
        list::gift_pic(ui, r.left_center() + vec2(79., 1.), 2, stars, false);
        110.
    } else {
        62.
    };
    let at = r.left_center() + vec2(x, -9.);
    list::label(ui, at, title, semibold(13.), color("windowFg"));
    let fg = color(if link {
        "windowActiveTextFg"
    } else {
        "windowSubTextFg"
    });
    let font = FontId::proportional(13.);
    let text = status.replace('>', "");
    let text = elided_text(ui, text.trim(), font.clone(), fg, r.width() - x - 32.).0;
    let label = list::label(ui, at + vec2(0., 20.), text, font, fg);
    if art == Some(false) {
        let p = label.right_center() + vec2(5., 1.);
        ui.painter().add(egui::Shape::line(
            vec![p + vec2(-1.5, -4.), p + vec2(1.5, 0.), p + vec2(-1.5, 4.)],
            Stroke::new(1.2, fg),
        ));
    }
    hit.clicked()
}

impl Form {
    fn title(&self) -> &'static str {
        if self.specific() {
            tr("lng_giveaway_award", "Подарить Premium")
        } else {
            tr("lng_giveaway_start", "Начать розыгрыш")
        }
    }

    fn hero(&self, ui: &mut egui::Ui) {
        let r = item(ui, 209.);
        if !ui.is_rect_visible(r) {
            return;
        }
        ui.painter().rect_filled(r, 0., color("boxDividerBg"));
        let logo = Rect::from_center_size(r.center_top() + vec2(0., 65.), Vec2::splat(92.));
        settings_store::artwork::giveaway_stars(
            ui,
            Rect::from_min_size(r.min, vec2(r.width(), 128.)),
            logo,
        );
        settings_store::premium_star(ui, logo, false);
        ui.painter().text(
            r.center_top() + vec2(0., 135.),
            Align2::CENTER_CENTER,
            tr("lng_giveaway_new_title", "Голоса в обмен на подарки"),
            semibold(17.),
            color("boxTitleFg"),
        );
        let about = match (self.stars, self.group) {
            (true, false) => tr(
                "lng_giveaway_credits_new_about",
                "Разыгрывайте призы, чтобы получить больше голосов и привлечь подписчиков.",
            ),
            (true, true) => tr(
                "lng_giveaway_credits_new_about_group",
                "Разыгрывайте призы, чтобы получить больше голосов и привлечь участников.",
            ),
            (false, false) => tr(
                "lng_giveaway_new_about",
                "Подарите подписчикам Telegram Premium, чтобы получить больше голосов.",
            ),
            (false, true) => tr(
                "lng_giveaway_new_about_group",
                "Подарите участникам группы Telegram Premium, чтобы получить больше голосов.",
            ),
        };
        let fg = color("windowFg");
        let mut job = egui::text::LayoutJob::simple(
            about.into(),
            FontId::proportional(13.),
            fg,
            (r.width() - 44.).max(60.),
        );
        job.halign = egui::Align::Center;
        job.sections[0].format.line_height = Some(18.);
        let galley = ui.painter().layout_job(job);
        ui.painter()
            .galley(r.center_top() + vec2(0., 156.), galley, fg);
    }
    fn types(&mut self, ui: &mut egui::Ui, app: &App) {
        let random = tr("lng_giveaway_create_subtitle", "случайный выбор");
        ui.add_space(5.);
        if let Some(p) = self.prepaid {
            let r = item(ui, 52.);
            list::gift_pic(ui, r.min + vec2(39., 25.), p.id, p.stars > 0, false);
            let title = list::label(
                ui,
                r.min + vec2(70., 16.),
                tr("lng_boosts_prepaid_giveaway_single", "Оплаченный розыгрыш"),
                semibold(13.),
                color("windowFg"),
            );
            list::badge(ui, title.right_center() + vec2(4., 0.), p.boosts);
            let status = if p.stars > 0 {
                counted(
                    "lng_boosts_prepaid_giveaway_credits_status",
                    p.count as usize,
                    [
                        "{amount} для {count} победителя",
                        "{amount} для {count} победителей",
                        "{amount} для {count} победителей",
                    ],
                )
                .replace(
                    "{amount}",
                    &giveaway::stars("lng_prize_credits_amount", p.stars),
                )
            } else {
                counted(
                    "lng_boosts_prepaid_giveaway_status",
                    p.count as usize,
                    [
                        "{count} подписка {duration}",
                        "{count} подписки {duration}",
                        "{count} подписок {duration}",
                    ],
                )
                .replace(
                    "{duration}",
                    &counted(
                        "lng_premium_gift_duration_months",
                        p.months as usize,
                        [
                            "на {count} месяц",
                            "на {count} месяца",
                            "на {count} месяцев",
                        ],
                    ),
                )
            };
            list::label(
                ui,
                r.min + vec2(70., 36.),
                status,
                FontId::proportional(13.),
                color("windowSubTextFg"),
            );
        } else {
            if self.catalog.as_ref().is_some_and(|c| !c.premium.is_empty()) {
                let status = match &self.recipients[..] {
                    [] => random.into(),
                    [c] => app.display_text(&c.title).into(),
                    many => counted(
                        "lng_giveaway_award_chosen",
                        many.len(),
                        [
                            "{count} получатель",
                            "{count} получателя",
                            "{count} получателей",
                        ],
                    ),
                };
                if type_row(
                    ui,
                    "gift-premium",
                    !self.stars,
                    Some(false),
                    tr("lng_premium_summary_title", "Telegram Premium"),
                    &status,
                    true,
                ) {
                    self.people = Some(people::Picker::new(true, &self.recipients));
                }
            }
            if self.catalog.as_ref().is_some_and(|c| !c.stars.is_empty())
                && type_row(
                    ui,
                    "gift-stars",
                    self.stars,
                    Some(true),
                    tr("lng_credits_summary_title", "Звёзды Telegram"),
                    random,
                    false,
                )
            {
                self.stars = true;
                self.normalize();
            }
        }
        ui.add_space(7.);
        list::divider(ui);
    }
    fn content(&mut self, ui: &mut egui::Ui, app: &mut App, chat: &Chat) -> bool {
        self.hero(ui);
        if self.catalog.is_none() {
            let r = item(ui, 50.);
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                tr("lng_contacts_loading", "Загрузка..."),
                FontId::proportional(14.),
                color("windowSubTextFg"),
            );
            return false;
        }
        self.types(ui, app);
        if !self.specific() {
            if self.prepaid.is_none() {
                if self.stars {
                    self.bundles(ui);
                }
                self.slider(ui);
            }
            self.channels(ui, app, chat);
            self.members(ui);
        }
        let mut terms = if !self.stars && self.prepaid.is_none() {
            self.options(ui)
        } else {
            false
        };
        if !self.specific() {
            terms |= self.conditions(ui);
        }
        terms
    }
    fn submit_bar(&self, ui: &mut egui::Ui) -> bool {
        let r = item(ui, 69.);
        let b = Rect::from_min_max(r.min + vec2(12., 13.), r.max - vec2(12., 14.));
        let enabled = self.catalog.is_some() && self.prize().is_some();
        let h = ui.interact(
            b,
            self.id.with("submit"),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let fill = color(if enabled && h.hovered() {
            "activeButtonBgOver"
        } else {
            "activeButtonBg"
        });
        ui.painter().rect_filled(b, 6., fill);
        if !enabled {
            egui::Spinner::new()
                .color(color("activeButtonFg"))
                .paint_at(ui, Rect::from_center_size(b.center(), Vec2::splat(20.)));
            return false;
        }
        let title = self.title();
        let value = self.boosts().to_string();
        let ink = color("activeButtonFg");
        let number = semibold(11.);
        let font = semibold(13.);
        let label = ui.painter().layout_no_wrap(title.into(), font, ink);
        let width = ui
            .painter()
            .layout_no_wrap(value.clone(), number.clone(), fill)
            .size()
            .x
            + 23.;
        let p = b.center() - vec2((label.size().x + width + 6.) / 2., 0.);
        let left = p + vec2(label.size().x + 6., 0.);
        ui.painter()
            .galley(p - vec2(0., label.size().y / 2.), label, ink);
        ui.painter().rect_filled(
            Rect::from_min_size(left - vec2(0., 8.), vec2(width, 16.)),
            8.,
            ink,
        );
        list::icon(
            ui,
            left + vec2(9., 0.),
            16.,
            "boost-count",
            resource!("boosts/boost_mini2"),
            fill,
        );
        list::label(ui, left + vec2(16., 0.), value, number, fill);
        h.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }

    pub(super) fn show(&mut self, root: &egui::Ui, app: &mut App, chat: &Chat) -> Event {
        let body = crate::ui::window::body_rect(root);
        let size = (body.size() - vec2(20., 22.)).max(vec2(180., 170.));
        let width = size.x.min(364.);
        let id = self.id;
        let popup = egui::Popup::is_any_open(root.ctx());
        let modal = egui::Modal::new(id)
            .area(
                egui::Modal::default_area(id)
                    .constrain_to(body)
                    .default_size(vec2(width, size.y)),
            )
            .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
            .backdrop_color(color("layerBg"))
            .show(root.ctx(), |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let top = ui.cursor().min;
                let out = scroll::vertical(ui, id.with("scroll"), false)
                    .min_scrolled_height(0.)
                    .max_height(size.y - 69.)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.set_width(width);
                        self.content(ui, app, chat)
                    });
                let mut event = Event::Stay;
                let off = out.state.clamped_offset().y;
                let opacity = ((off - 90.) / 45.).clamp(0., 1.);
                let bar = Rect::from_min_size(top, vec2(width, 48.));
                if opacity > 0. {
                    ui.interact(bar, id.with("sticky"), Sense::hover());
                    ui.painter().rect_filled(
                        bar,
                        egui::CornerRadius {
                            nw: 6,
                            ne: 6,
                            ..Default::default()
                        },
                        color("boxBg").gamma_multiply(opacity),
                    );
                    list::label(
                        ui,
                        bar.left_center() + vec2(24., 0.),
                        self.title(),
                        semibold(16.),
                        color("boxTitleFg").gamma_multiply(opacity),
                    );
                    ui.painter().hline(
                        bar.x_range(),
                        bar.bottom(),
                        (1., color("shadowFg").gamma_multiply(opacity)),
                    );
                }
                let p = bar.right_center() - vec2(29., 0.);
                let close = ui
                    .interact(
                        Rect::from_center_size(p, Vec2::splat(44.)),
                        id.with("close"),
                        Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                multi_select::cross(
                    ui,
                    p,
                    1.,
                    color(if close.hovered() {
                        "boxTitleCloseFgOver"
                    } else {
                        "boxTitleCloseFg"
                    }),
                );
                scroll::overlay_with_top_inset(ui, &out, scroll::Kind::Dialogs, 48.);
                if self.submit_bar(ui) {
                    event = Event::Submit;
                }
                if close.clicked() {
                    event = Event::Close;
                }
                if out.inner {
                    app.open_settings(crate::ui::SettingsPage::Premium);
                    event = Event::Close;
                }
                event
            });
        if !popup && modal.should_close() {
            Event::Close
        } else {
            modal.inner
        }
    }
}

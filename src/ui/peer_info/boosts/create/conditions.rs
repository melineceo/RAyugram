use super::*;
use crate::ui::{appearance::input_menu, channel_settings::group::setting_toggle};

impl Form {
    pub(super) fn channels(&mut self, ui: &mut egui::Ui, app: &App, chat: &Chat) {
        view::section(
            ui,
            tr(
                "lng_giveaway_channels_title",
                "Каналы, участвующие в розыгрыше",
            ),
        );
        ui.add_space(2.);
        let r = item(ui, 52.);
        let n = self.boosts().max(0) as usize;
        let status = if self.group {
            counted(
                "lng_giveaway_channels_this_group",
                n,
                [
                    "эта группа получит {count} голос",
                    "эта группа получит {count} голоса",
                    "эта группа получит {count} голосов",
                ],
            )
        } else {
            counted(
                "lng_giveaway_channels_this",
                n,
                [
                    "этот канал получит {count} голос",
                    "этот канал получит {count} голоса",
                    "этот канал получит {count} голосов",
                ],
            )
        };
        if ui.is_rect_visible(r) {
            people::peer_row(
                ui,
                app,
                Rect::from_min_max(r.min + vec2(18., 0.), r.max - vec2(18., 0.)),
                chat.id,
                &chat.title,
                &status,
                false,
                chat.into(),
                false,
            );
        }
        let mut remove = None;
        for (index, c) in self.peers.iter().enumerate() {
            let r = item(ui, 52.);
            if !ui.is_rect_visible(r) {
                continue;
            }
            let (status, _) = people::status(c);
            people::peer_row(
                ui,
                app,
                Rect::from_min_max(r.min + vec2(18., 0.), r.max - vec2(44., 0.)),
                c.id(),
                &c.title,
                &status,
                false,
                c.flags,
                false,
            );
            let p = r.right_center() - vec2(32., 0.);
            let h = ui
                .interact(
                    Rect::from_center_size(p, Vec2::splat(36.)),
                    self.id.with(("remove", c.id())),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            list::icon(
                ui,
                p,
                20.,
                "giveaway-delete",
                resource!("dialogs/dialogs_cancel_search"),
                color(if h.hovered() {
                    "dialogsMenuIconFgOver"
                } else {
                    "dialogsMenuIconFg"
                }),
            );
            if h.clicked() {
                remove = Some(index);
            }
        }
        if let Some(index) = remove {
            self.peers.remove(index);
        }
        let r = item(ui, 39.);
        let hit = list::row_hit(ui, r, "included-peers");
        let p = r.left_center() + vec2(38., 0.);
        ui.painter().circle_filled(p, 10., color("windowBgActive"));
        list::icon(
            ui,
            p,
            20.,
            "giveaway-add",
            resource!("settings/add"),
            color("windowFgActive"),
        );
        list::label(
            ui,
            r.left_center() + vec2(70., 0.),
            tr("lng_giveaway_channels_add", "Добавить группу или канал"),
            FontId::proportional(14.),
            color(if hit.hovered() {
                "lightButtonFgOver"
            } else {
                "lightButtonFg"
            }),
        );
        if hit.clicked() {
            self.people = Some(people::Picker::new(false, &self.peers));
        }
        ui.add_space(5.);
        hint(
            ui,
            tr(
                "lng_giveaway_channels_about",
                "Выберите группы и каналы, на которые пользователи должны подписаться для участия в розыгрыше.",
            ),
        );
    }

    pub(super) fn members(&mut self, ui: &mut egui::Ui) {
        view::section(ui, tr("lng_giveaway_users_title", "Участники розыгрыша"));
        let status = match &self.countries[..] {
            [] => tr("lng_giveaway_users_from_all_countries", "из всех стран").into(),
            [_] => tr("lng_giveaway_users_from_one_country", "из {country}")
                .replace("{country}", &self.names.label(&self.countries)),
            many => counted(
                "lng_giveaway_users_from_countries",
                many.len(),
                ["из {count} страны", "из {count} стран", "из {count} стран"],
            ),
        };
        for new in [false, true] {
            let title = match (self.group, new) {
                (false, false) => tr("lng_giveaway_users_all", "Все подписчики"),
                (false, true) => tr("lng_giveaway_users_new", "Только новые подписчики"),
                (true, false) => tr("lng_giveaway_users_all_group", "Все участники"),
                (true, true) => tr("lng_giveaway_users_new_group", "Только новые участники"),
            };
            if view::type_row(
                ui,
                ("members", new),
                self.only_new == new,
                None,
                title,
                &status,
                true,
            ) {
                if self.only_new == new {
                    self.country = Some(countries::Picker::new(&self.names, &self.countries));
                } else {
                    self.only_new = new;
                }
            }
        }
        ui.add_space(6.);
        hint(
            ui,
            if self.group {
                tr(
                    "lng_giveaway_users_about_group",
                    "Выберите, будет ли круг участников ограничен пользователями из определённых стран и/или теми, кто вступил в группу после начала розыгрыша.",
                )
            } else {
                tr(
                    "lng_giveaway_users_about",
                    "Выберите, будет ли круг участников ограничен пользователями из определённых стран и/или теми, кто подписался на канал после начала розыгрыша.",
                )
            },
        );
    }

    fn description_hint(&self) -> String {
        if !self.additional {
            return if self.stars{tr("lng_giveaway_additional_credits_about","Включите, если хотите вручить победителям свои призы в дополнение к звёздам.")}
                else{tr("lng_giveaway_additional_about","Включите, если хотите вручить победителям свои призы в дополнение к подписке Telegram Premium.")}.into();
        }
        let n = self.users().max(0) as usize;
        let extra = self.description.trim();
        let text = if self.stars {
            let a = self
                .prepaid
                .map(|p| p.stars)
                .or_else(|| self.bundle().map(|p| p.stars))
                .unwrap_or_default();
            if extra.is_empty() {
                counted(
                    "lng_giveaway_prizes_just_credits",
                    a as usize,
                    [
                        "Все призы: {count} звезда.",
                        "Все призы: {count} звезды.",
                        "Все призы: {count} звёзд.",
                    ],
                )
            } else {
                counted(
                    "lng_giveaway_prizes_additional_credits",
                    n,
                    ["Все призы: {count} {prize} и {amount}."; 3],
                )
                .replace(
                    "{amount}",
                    &giveaway::stars("lng_giveaway_prizes_additional_credits_amount", a),
                )
            }
        } else {
            let duration = if self.months >= 12 {
                counted(
                    "lng_premium_gift_duration_years",
                    (self.months / 12) as usize,
                    ["на {count} год", "на {count} года", "на {count} лет"],
                )
            } else {
                counted(
                    "lng_premium_gift_duration_months",
                    self.months as usize,
                    [
                        "на {count} месяц",
                        "на {count} месяца",
                        "на {count} месяцев",
                    ],
                )
            };
            let label = if extra.is_empty() {
                counted(
                    "lng_giveaway_prizes_just_premium",
                    n,
                    [
                        "Все призы: {count} подписка Telegram Premium {duration}.",
                        "Все призы: {count} подписки Telegram Premium {duration}.",
                        "Все призы: {count} подписок Telegram Premium {duration}.",
                    ],
                )
            } else {
                counted(
                    "lng_giveaway_prizes_additional",
                    n,
                    ["Все призы: {count} {prize} с подпиской Telegram Premium {duration}."; 3],
                )
            };
            label.replace("{duration}", &duration)
        };
        text.replace("**", "").replace("{prize}", extra)
    }
    pub(super) fn conditions(&mut self, ui: &mut egui::Ui) -> bool {
        ui.add_space(6.);
        let prev = self.additional;
        setting_toggle(
            ui,
            tr("lng_giveaway_additional_prizes", "Дополнительные призы"),
            &mut self.additional,
        );
        if self.additional {
            let r = item(ui, 42.);
            let p = r.left_center() + vec2(22., 0.);
            let title = list::label(ui, p, self.count, semibold(13.), color("windowFg"));
            let field = Rect::from_min_max(
                egui::pos2((r.left() + 50.).max(title.right() + 12.), r.top() + 4.),
                r.max - vec2(22., 0.),
            );
            let mut input = ui.new_child(egui::UiBuilder::new().max_rect(field));
            let response = input.put(
                field,
                egui::TextEdit::singleline(&mut self.description)
                    .id(self.id.with("prize"))
                    .font(FontId::proportional(13.))
                    .text_color(color("windowFg"))
                    .hint_text(tr(
                        "lng_giveaway_additional_prizes_ph",
                        "укажите название приза",
                    ))
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO)
                    .align(Align2::LEFT_CENTER)
                    .char_limit(128),
            );
            if !prev || self.focus {
                response.request_focus();
                self.focus = false;
            }
            if input_menu::show(&response, &mut self.description, 128) || response.changed() {
                if let Some(pos) = self
                    .description
                    .char_indices()
                    .scan(0, |n, (pos, c)| {
                        *n += c.len_utf16();
                        Some((*n, pos))
                    })
                    .find_map(|(n, pos)| (n > 128).then_some(pos))
                {
                    self.description.truncate(pos);
                }
            }
        }
        ui.add_space(6.);
        hint(ui, &self.description_hint());
        view::section(
            ui,
            tr("lng_giveaway_date_title", "Дата окончания розыгрыша"),
        );
        let r = item(ui, 35.);
        let h = list::row_hit(ui, r, "end-date");
        list::label(
            ui,
            r.left_center() + vec2(22., 0.),
            tr("lng_giveaway_date", "Дата и время"),
            FontId::proportional(14.),
            color("windowFg"),
        );
        let date = local(self.until.into());
        ui.painter().text(
            r.right_center() - vec2(22., 0.),
            Align2::RIGHT_CENTER,
            date.format("%d.%m.%Y в %H:%M"),
            FontId::proportional(14.),
            color("windowActiveTextFg"),
        );
        if h.clicked() {
            self.date = Some(join::Schedule::starting(date.naive_local()));
        }
        ui.add_space(5.);
        let n = self.users().max(0) as usize;
        let hint_text = if self.group {
            counted(
                "lng_giveaway_date_about_group",
                n,
                ["Выберите, когда Telegram случайным образом определит победителей среди участников Вашей группы.";
                    3],
            )
        } else {
            counted(
                "lng_giveaway_date_about",
                n,
                ["Выберите, когда Telegram случайным образом определит победителей среди подписчиков Вашего канала.";
                    3],
            )
        };
        hint(ui, &hint_text);
        let terms = self.prepaid.is_some() && options::terms(ui);
        ui.add_space(6.);
        setting_toggle(
            ui,
            tr("lng_giveaway_show_winners", "Показать победителей"),
            &mut self.visible,
        );
        ui.add_space(6.);
        hint(
            ui,
            tr(
                "lng_giveaway_show_winners_about",
                "Выберите, будет ли список победителей опубликован после окончания розыгрыша.",
            ),
        );
        terms
    }
}

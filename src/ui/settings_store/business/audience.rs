use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use super::{Query, RAyugramApp, Request, masks, request};
use crate::{
    telegram::store_settings::Audience,
    ui::{
        appearance::{divider_bar, settings_row_response, subsection_title},
        assets,
        channel_settings::modal_footer_button,
        paint_icon,
        settings_folders::{BusinessPeers, ChatItem as Item, ChatList},
        theme::color,
    },
};
use eframe::egui::{self, Align2, FontId, Rect, Sense, Vec2, vec2};
use grammers_session::types::PeerRef;

// EditBusinessChats uses the folder row renderer, but the TL order of
// existing/new and the order of their checkboxes are opposite.
const TL_KINDS: [usize; 4] = [9, 8, 0, 1];
const DISPLAY_KINDS: [usize; 4] = [8, 9, 0, 1];
const LIMIT: usize = 100;

#[derive(Default)]
pub(super) struct Draft {
    inactive: ([bool; 4], Vec<i64>),
    picker: Option<Picker>,
    names: HashMap<i64, String>,
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Mode {
    Included,
    Excluded,
    UsersOnly,
}

struct Picker {
    mode: Mode,
    list: ChatList,
    changed: Instant,
    references: HashMap<i64, PeerRef>,
    error: Option<Instant>,
}

fn items(categories: [bool; 4], users: &[i64]) -> Vec<Item> {
    DISPLAY_KINDS
        .into_iter()
        .filter(|i| {
            TL_KINDS
                .iter()
                .zip(categories)
                .any(|(kind, set)| kind == i && set)
        })
        .map(Item::Kind)
        .chain(users.iter().copied().map(Item::Chat))
        .collect()
}

impl Draft {
    fn open(&mut self, mode: Mode, value: &Audience) {
        let chips = match mode {
            Mode::UsersOnly => items([false; 4], &value.excluded),
            Mode::Included if value.all_except => items(self.inactive.0, &self.inactive.1),
            _ => items(value.categories, &value.users),
        };
        self.picker = Some(Picker {
            mode,
            list: ChatList::new(chips),
            changed: Instant::now(),
            references: HashMap::new(),
            error: None,
        });
    }

    fn switch(&mut self, value: &mut Audience, bot: bool) {
        value.all_except = !value.all_except;
        std::mem::swap(&mut value.categories, &mut self.inactive.0);
        std::mem::swap(&mut value.users, &mut self.inactive.1);
        if bot {
            if value.all_except {
                value.users.clone_from(&value.excluded);
            } else {
                value.excluded.clone_from(&self.inactive.1);
                value.excluded.retain(|id| !value.users.contains(id));
            }
        }
    }

    fn apply(&mut self, value: &mut Audience, picker: Picker, bot: bool) {
        let flags = TL_KINDS.map(|i| picker.list.chips.contains(&Item::Kind(i)));
        let users = picker
            .list
            .chips
            .iter()
            .filter_map(|item| match item {
                Item::Chat(id) => Some(*id),
                _ => None,
            })
            .collect::<Vec<_>>();
        value.references.extend(
            picker
                .references
                .into_iter()
                .filter(|(id, _)| users.contains(id)),
        );
        match picker.mode {
            Mode::Included => {
                let nonempty = flags.contains(&true) || !users.is_empty();
                if value.all_except {
                    if !nonempty {
                        return;
                    }
                    self.switch(value, bot);
                }
                value.categories = flags;
                value.users = users;
                if nonempty {
                    self.inactive.0 = [false; 4];
                    if bot {
                        value.excluded.retain(|id| !value.users.contains(id));
                    }
                }
            }
            Mode::Excluded => {
                value.categories = flags;
                value.users = users;
                if flags.contains(&true) || !value.users.is_empty() {
                    self.inactive = Default::default();
                }
            }
            Mode::UsersOnly => {
                value.excluded = users;
                value.users.retain(|id| !value.excluded.contains(id));
            }
        }
        if !value.valid() {
            self.switch(value, bot);
        }
    }

    pub(super) fn overlay(
        &mut self,
        root: &mut egui::Ui,
        app: &mut RAyugramApp,
        value: &mut Audience,
        bot: bool,
    ) {
        let Some(mut picker) = self.picker.take() else {
            return;
        };
        let body = crate::ui::window::body_rect(root);
        let size = vec2(
            (body.width() - 16.).clamp(220., 364.),
            (body.height() - 22.).max(200.),
        );
        let id = egui::Id::unique("business-recipient-picker");
        let mut cancel = false;
        let mut apply = false;
        let popup = egui::Popup::is_any_open(root.ctx());
        let modal = egui::Modal::new(id)
            .area(
                egui::Modal::default_area(id)
                    .constrain_to(body)
                    .default_size(size)
                    .anchor(Align2::CENTER_CENTER, Vec2::ZERO),
            )
            .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6))
            .backdrop_color(color("layerBg"))
            .show(root.ctx(), |ui| {
                ui.set_max_size(size);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let head = ui.allocate_exact_size(vec2(size.x, 48.), Sense::hover()).0;
                let label = if picker.mode == Mode::Included {
                    "Чаты в папке"
                } else {
                    "Чаты не в папке"
                };
                let title = ui.painter().text(
                    head.min + vec2(24., 24.),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(17.),
                    color("boxTitleFg"),
                );
                let area = ui
                    .allocate_exact_size(vec2(size.x, size.y - 102.), Sense::hover())
                    .0;
                let mut content = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(area)
                        .id_salt(id.with("body")),
                );
                content.set_clip_rect(area);
                picker.show(&mut content, app, &mut self.names);
                ui.painter_at(head).text(
                    title.right_center() + vec2(9., 1.),
                    Align2::LEFT_CENTER,
                    format!("{} / {LIMIT}", picker.list.count()),
                    FontId::proportional(13.),
                    color("boxTitleAdditionalFg"),
                );
                let footer = ui.allocate_exact_size(vec2(size.x, 54.), Sense::hover()).0;
                let (ok, left) =
                    modal_footer_button(ui, footer, footer.right() - 10., "Сохранить", true);
                apply = ok;
                cancel = modal_footer_button(ui, footer, left - 2., "Отмена", true).0;
            });
        // The reference disables closing on a click outside this box.
        if modal.is_top_modal && !modal.any_popup_open && !popup {
            cancel |= root.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        }
        if apply {
            self.apply(value, picker, bot);
        } else if !cancel {
            self.picker = Some(picker);
        }
    }
}

impl Picker {
    fn show(&mut self, ui: &mut egui::Ui, app: &mut RAyugramApp, names: &mut HashMap<i64, String>) {
        let flags: &[usize] = if self.mode == Mode::UsersOnly {
            &[]
        } else {
            &DISPLAY_KINDS
        };
        let previous = self.list.query.clone();
        let search = previous.trim().trim_start_matches('@');
        let query = Query::BusinessRecipients;
        let results = app.store_settings.business_recipients.take();
        let current = results.as_ref().filter(|(q, _)| q == search);
        let directory = current.map_or(&[][..], |(_, peers)| peers.as_slice());
        let item = self
            .list
            .show(ui, app, flags, Some(BusinessPeers { names, directory }));
        if let Some(item) = item {
            if !self.list.toggle(item, LIMIT) {
                self.error = Some(Instant::now());
            } else if let Item::Chat(id) = item
                && let Some(peer) = directory.iter().find(|p| p.id == id)
            {
                names.insert(id, peer.title.clone());
                self.references.insert(id, peer.reference);
            }
        }
        let ready = current.is_some();
        app.store_settings.business_recipients = results;
        if self.list.query != previous {
            self.changed = Instant::now();
            app.store_settings.error.remove(&query);
            app.store_settings.pending.remove(&query);
        } else if !ready
            && (search.is_empty() || search.chars().count() >= 3)
            && !app.store_settings.error.contains_key(&query)
            && app.worker.is_some()
        {
            let delay = Duration::from_millis(300).saturating_sub(self.changed.elapsed());
            if delay.is_zero() {
                request(app, query, Request::BusinessRecipients(search.to_owned()));
            } else {
                ui.ctx().request_repaint_after(delay);
            }
        }

        let error = if let Some(at) = self
            .error
            .filter(|at| at.elapsed() < Duration::from_secs(3))
        {
            ui.ctx()
                .request_repaint_after(Duration::from_secs(3).saturating_sub(at.elapsed()));
            Some("Можно выбрать не более 100 чатов.")
        } else {
            app.store_settings.error.get(&query).map(String::as_str)
        };
        if let Some(error) = error {
            let g = ui.painter().layout(
                error.into(),
                FontId::proportional(13.),
                egui::Color32::WHITE,
                ui.max_rect().width() - 60.,
            );
            let r = Rect::from_center_size(ui.max_rect().center(), g.size() + vec2(24., 18.));
            ui.painter()
                .rect_filled(r, 8., egui::Color32::from_black_alpha(220));
            ui.painter()
                .galley(r.min + vec2(12., 9.), g, egui::Color32::WHITE);
            if ui
                .interact(r, ui.scope_id().with("retry"), Sense::click())
                .clicked()
            {
                self.error = None;
                app.store_settings.error.remove(&query);
            }
        }
    }
}

pub(super) fn radio(ui: &mut egui::Ui, label: &str, selected: bool) -> bool {
    let rect = ui
        .allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover())
        .0;
    let center = rect.left_center() + vec2(33., -2.);
    let row = ui
        .interact(
            rect.shrink2(vec2(22., 0.)),
            ui.scope_id().with(label),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let tint = color(if selected {
        "windowBgActive"
    } else if row.hovered() || row.has_focus() {
        "windowSubTextFg"
    } else {
        "checkboxFg"
    });
    ui.painter()
        .circle_stroke(center, 9., egui::Stroke::new(2., tint));
    if selected {
        ui.painter().circle_filled(center, 5., tint);
    }
    ui.painter().text(
        center + vec2(29., 0.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.),
        color("windowFg"),
    );
    row.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, label));
    row.clicked()
}

pub(super) fn show(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    draft: &mut Draft,
    value: &mut Audience,
    bot: bool,
) {
    if !bot {
        divider_bar(ui);
    }
    ui.add_space(6.);
    subsection_title(
        ui,
        if bot {
            "Чаты, доступные боту"
        } else {
            "Получатели"
        },
    );
    let all = radio(ui, "Все личные чаты, кроме…", value.all_except);
    let selected = radio(ui, "Только выбранные чаты", !value.all_except);
    if all && !value.all_except {
        draft.switch(value, bot);
    } else if selected && value.all_except {
        if draft.inactive.0.contains(&true) || !draft.inactive.1.is_empty() {
            draft.switch(value, bot);
        } else {
            draft.open(Mode::Included, value);
        }
    }
    ui.add_space(4.);
    if !value.all_except {
        divider_bar(ui);
        ui.add_space(6.);
        subsection_title(ui, "Включённые чаты");
        if add_rule(ui, "Добавить чаты", false) {
            draft.open(Mode::Included, value);
        }
        rules(
            ui,
            app,
            &draft.names,
            &mut value.categories,
            &mut value.users,
        );
        ui.add_space(4.);
        if !value.valid() {
            draft.switch(value, bot);
        }
    }
    if value.all_except || bot {
        divider_bar(ui);
        ui.add_space(6.);
        subsection_title(ui, "Исключения");
        if add_rule(ui, "Добавить исключения", true) {
            draft.open(
                if value.all_except {
                    Mode::Excluded
                } else {
                    Mode::UsersOnly
                },
                value,
            );
        }
        if value.all_except {
            rules(
                ui,
                app,
                &draft.names,
                &mut value.categories,
                &mut value.users,
            );
        } else {
            rules(ui, app, &draft.names, &mut [false; 4], &mut value.excluded);
        }
        ui.add_space(4.);
    }
}

fn add_rule(ui: &mut egui::Ui, title: &str, exclude: bool) -> bool {
    let row = settings_row_response(ui, 60., title, None, true, true);
    let center = row.rect.left_center() + egui::vec2(32., 0.);
    ui.painter()
        .circle_filled(center, 10., color("windowBgActive"));
    let (name, masks) = if exclude {
        ("business-rule-remove", masks!("settings/remove"))
    } else {
        ("business-rule-add", masks!("settings/add"))
    };
    let icon = assets::load_adaptive_mask(ui.ctx(), name, masks);
    paint_icon(
        ui.painter(),
        &icon,
        egui::Rect::from_center_size(center, egui::Vec2::splat(20.)),
        color("windowFgActive"),
    );
    row.clicked()
}

fn rules(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    names: &HashMap<i64, String>,
    categories: &mut [bool; 4],
    users: &mut Vec<i64>,
) {
    for item in items(*categories, users) {
        let name = match item {
            Item::Chat(id) if names.contains_key(&id) => names[&id].clone(),
            _ => item.name(app),
        };
        if item.preview(ui, app, &name) {
            match item {
                Item::Chat(id) => users.retain(|&user| user != id),
                Item::Kind(i) => {
                    if let Some(index) = TL_KINDS.iter().position(|&k| k == i) {
                        categories[index] = false;
                    }
                }
            }
        }
    }
}

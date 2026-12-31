use super::*;
use crate::ui::{
    assets::{MenuIcon, load_adaptive_mask},
    chats::{self, MenuClick},
};

pub(super) struct Target {
    pub(super) ids: Vec<i32>,
    edit: bool,
    all_in_profile: bool,
    any_pinned: bool,
    know_pins: bool,
    delete: bool,
}
impl Target {
    pub(super) fn new(state: &State, one: Option<i32>) -> Self {
        let mut data = Self {
            ids: vec![],
            edit: state.rights.edit,
            all_in_profile: true,
            any_pinned: false,
            know_pins: state.top.is_some(),
            delete: true,
        };
        for row in &state.rows {
            if one.map_or_else(|| state.selected.contains(&row.id), |id| id == row.id) {
                data.ids.push(row.id);
                data.delete &= state.rights.can_delete(row);
                data.all_in_profile &= row.profile;
                data.any_pinned |= state.top.as_ref().is_some_and(|top| top.contains(&row.id));
            }
        }
        data
    }
    pub(super) fn actions(&self) -> Vec<Action> {
        let mut list = vec![];
        if self.ids.is_empty() {
            return list;
        }
        if self.edit {
            list.push(Action::Profile(!self.all_in_profile));
            if self.all_in_profile && self.know_pins {
                list.push(Action::Top(!self.any_pinned));
            }
        }
        if self.delete {
            list.push(Action::Delete);
        }
        list
    }
}

fn label(action: Action, selected: bool) -> &'static str {
    match action {
        Action::Delete if selected => tr("lng_context_delete_selected", "Удалить выбранное"),
        Action::Delete => tr("lng_box_delete", "Удалить"),
        Action::Profile(true) => tr("lng_mediaview_save_to_profile", "Опубликовать в профиле"),
        Action::Profile(false) if selected => tr("lng_archived_add", "Архивировать"),
        Action::Profile(false) => tr("lng_mediaview_archive_story", "Переместить в архив"),
        Action::Top(true) => tr("lng_context_pin_to_top", "Закрепить"),
        Action::Top(false) => tr("lng_context_unpin_from_top", "Открепить"),
    }
}

pub(super) fn header(ui: &mut egui::Ui, state: &State, busy: bool, event: &mut Event) {
    let side = state.profile == Some(true);
    let height = if side { 54. } else { 56. };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let selecting = !state.selected.is_empty();
    let title = if selecting {
        counted(
            "lng_contacts_stories_status",
            state.selected.len(),
            ["{count} история", "{count} истории", "{count} историй"],
        )
    } else if state.album.is_some() {
        tr("lng_stories_my_title", "Опубликованные истории").to_owned()
    } else {
        tr("lng_stories_archive_title", "Архив историй").to_owned()
    };
    if !selecting && state.profile.is_some() && crate::ui::peer_info::back_clicked(ui, r, false) {
        *event = Event::Back;
    }
    ui.painter().text(
        r.left_center()
            + vec2(
                if selecting {
                    48.
                } else if state.profile.is_some() {
                    60.
                } else {
                    24.
                },
                0.,
            ),
        Align2::LEFT_CENTER,
        title,
        semibold(if side { 14. } else { 16. }),
        color("boxTitleFg"),
    );
    let rect = Rect::from_min_size(
        pos2(
            if selecting {
                r.left() + 6.
            } else {
                r.right() - 48.
            },
            r.top(),
        ),
        vec2(48., height),
    );
    let hint = if selecting {
        tr("lng_context_clear_selection", "Отменить выбор")
    } else {
        "Закрыть"
    };
    if (selecting || !side)
        && ayu_settings::header_button(
            ui,
            rect,
            hint,
            "archive-close",
            4.,
            Vec2::splat(32.),
            resource!("info/info_close"),
            false,
        )
        .clicked()
    {
        *event = if selecting {
            Event::Clear
        } else {
            Event::Close
        };
    }
    if selecting {
        let mut right = r.right() - 5.;
        let target = Target::new(state, None);
        let actions = target.actions();
        for action in [
            Action::Delete,
            Action::Profile(!target.all_in_profile),
            Action::Top(!target.any_pinned),
        ] {
            if !actions.contains(&action) {
                continue;
            }
            let (key, icon) = match action {
                Action::Delete => ("archive-delete", resource!("info/info_media_delete")),
                Action::Profile(true) => (
                    "archive-to-profile",
                    resource!("info/info_stories_to_profile"),
                ),
                Action::Profile(false) => {
                    ("archive-hide", resource!("info/info_stories_to_archive"))
                }
                Action::Top(true) => ("archive-pin", resource!("menu/pin")),
                Action::Top(false) => ("archive-unpin", resource!("menu/unpin")),
            };
            let rect = Rect::from_min_size(pos2(right - 45., r.top()), vec2(45., height));
            if ayu_settings::header_button(
                ui,
                rect,
                label(action, true),
                key,
                10.,
                Vec2::splat(24.),
                icon,
                false,
            )
            .clicked()
                && !busy
            {
                *event = Event::Change(None, action);
            }
            right -= 45.;
        }
    }
    ui.painter()
        .hline(r.x_range(), r.bottom() - 1., (1., color("shadowFg")));
}

pub(super) fn entries(state: &State, id: i32) -> Vec<(&'static str, Event)> {
    let selected = state.selected.contains(&id);
    let one = (!selected).then_some(id);
    let mut entries = vec![];
    let forward = !selected
        && state.selected.is_empty()
        && state
            .rows
            .iter()
            .find(|s| s.id == id)
            .is_some_and(|s| s.share(chrono::Utc::now().timestamp()).is_some());
    let mut added = false;
    if selected || state.selected.is_empty() {
        for action in Target::new(state, one).actions() {
            if forward && action == Action::Delete {
                entries.push((
                    tr("lng_context_forward_msg", "Переслать"),
                    Event::Forward(id),
                ));
                added = true;
            }
            entries.push((label(action, selected), Event::Change(one, action)));
        }
    }
    if selected {
        entries.push((
            tr("lng_context_clear_selection", "Отменить выбор"),
            Event::Clear,
        ));
    } else {
        if forward && !added {
            entries.push((
                tr("lng_context_forward_msg", "Переслать"),
                Event::Forward(id),
            ));
        }
        if !state.own {
            entries.push((tr("lng_profile_report", "Пожаловаться"), Event::Report(id)));
        }
        if state.selected.len() < 100 {
            entries.push((tr("lng_context_select_msg", "Выделить"), Event::Select(id)));
        }
    }
    entries
}
pub(super) fn context(
    hit: &egui::Response,
    app: &App,
    state: &State,
    id: i32,
    busy: bool,
    event: &mut Event,
) {
    egui::Popup::context_menu(hit)
        .align(egui::RectAlign::RIGHT_START)
        .gap(5.)
        .style(history_menu::menu_style)
        .frame(history_menu::history_popup_frame())
        .show(|ui| {
            let entries = entries(state, id);
            let ink = color("windowFg");
            let width = entries
                .iter()
                .map(|(text, _)| {
                    let g = ui.painter().layout_no_wrap(
                        (*text).to_owned(),
                        FontId::proportional(13.),
                        ink,
                    );
                    chats::pixel_text_width(&g, ui.ctx().pixels_per_point()) + 71.
                })
                .fold(161., f32::max);
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for (text, choice) in entries {
                let icon = match choice {
                    Event::Change(_, Action::Profile(true)) => Some(load_adaptive_mask(
                        ui.ctx(),
                        "archive-save-menu",
                        resource!("menu/stories_save"),
                    )),
                    Event::Change(_, Action::Profile(false)) => Some(load_adaptive_mask(
                        ui.ctx(),
                        "archive-hide-menu",
                        resource!("menu/stories_archive"),
                    )),
                    _ => app
                        .assets
                        .menu
                        .get(&match choice {
                            Event::Change(_, Action::Top(true)) => MenuIcon::Pin,
                            Event::Change(_, Action::Top(false)) => MenuIcon::Unpin,
                            Event::Change(_, Action::Delete) => MenuIcon::Delete,
                            Event::Forward(_) => MenuIcon::Forward,
                            Event::Report(_) => MenuIcon::Report,
                            _ => MenuIcon::Checklist,
                        })
                        .cloned(),
                };
                let enabled = !busy || !matches!(choice, Event::Change(..));
                if ui
                    .add_enabled_ui(enabled, |ui| chats::menu_row(ui, icon.as_ref(), text, ink))
                    .inner
                    .menu_click()
                {
                    *event = choice;
                    ui.close();
                }
            }
        });
}

fn question(update: &Update) -> String {
    let n = update.ids.len();
    match update.action {
        Action::Delete if n == 1 => tr(
            "lng_stories_delete_one_sure",
            "Вы уверены, что хотите удалить эту историю?",
        )
        .into(),
        Action::Delete => counted(
            "lng_stories_delete_sure",
            n,
            [
                "Вы уверены, что хотите удалить {count} историю?",
                "Вы уверены, что хотите удалить {count} истории?",
                "Вы уверены, что хотите удалить {count} историй?",
            ],
        ),
        Action::Profile(true) if n == 1 => tr(
            "lng_stories_channel_save_sure",
            "Опубликовать эту историю в профиле канала?",
        )
        .into(),
        Action::Profile(true) => counted(
            "lng_stories_channel_save_sure_many",
            n,
            [
                "Опубликовать {count} историю в профиле канала?",
                "Опубликовать {count} истории в профиле канала?",
                "Опубликовать {count} историй в профиле канала?",
            ],
        ),
        Action::Profile(false) if n == 1 => tr(
            "lng_stories_channel_archive_sure",
            "Скрыть эту историю из профиля канала?",
        )
        .into(),
        Action::Profile(false) => counted(
            "lng_stories_channel_archive_sure_many",
            n,
            [
                "Скрыть {count} историю из профиля канала?",
                "Скрыть {count} истории из профиля канала?",
                "Скрыть {count} историй из профиля канала?",
            ],
        ),
        Action::Top(_) => unreachable!("pin is sent without a confirmation"),
    }
}

pub(super) fn confirm(root: &egui::Ui, body: Rect, id: egui::Id, update: &Update) -> Option<bool> {
    let delete = update.action == Action::Delete;
    let text = question(update);
    let label = if delete {
        tr("lng_selected_delete", "Удалить")
    } else {
        tr("lng_box_ok", "ОК")
    };
    let modal = egui::Modal::new(id)
        .area(
            egui::Modal::default_area(id)
                .constrain_to(body)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO),
        )
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(root.ctx(), |ui| {
            ui.set_width(320_f32.min(body.width() - 16.));
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            history_menu::confirmation_text(ui, &text);
            history_menu::footer(ui, label, delete, true, false, true)
        });
    if modal.inner.1 || modal.should_close() {
        Some(false)
    } else if modal.inner.0 {
        Some(true)
    } else {
        None
    }
}

pub(super) fn notice(update: &Update) -> Option<String> {
    let n = update.ids.len();
    let text = match update.action {
        Action::Delete => return None,
        Action::Profile(true) if n == 1 => tr(
            "lng_stories_channel_save_done",
            "История опубликована в профиле канала.",
        )
        .into(),
        Action::Profile(true) => counted(
            "lng_stories_channel_save_done_many",
            n,
            [
                "{count} история опубликована в профиле канала.",
                "{count} истории опубликованы в профиле канала.",
                "{count} историй опубликовано в профиле канала.",
            ],
        ),
        Action::Profile(false) if n == 1 => tr(
            "lng_stories_channel_archive_done",
            "История скрыта из профиля канала.",
        )
        .into(),
        Action::Profile(false) => counted(
            "lng_stories_channel_archive_done_many",
            n,
            [
                "{count} история скрыта из профиля канала.",
                "{count} истории скрыты из профиля канала.",
                "{count} историй скрыто из профиля канала.",
            ],
        ),
        Action::Top(true) if n == 1 => {
            tr("lng_mediaview_pin_story_done", "История закреплена").into()
        }
        Action::Top(true) => counted(
            "lng_mediaview_pin_stories_done",
            n,
            [
                "Закреплена {count} история",
                "Закреплены {count} истории",
                "Закреплено {count} историй",
            ],
        ),
        Action::Top(false) if n == 1 => {
            tr("lng_mediaview_unpin_story_done", "История откреплена.").into()
        }
        Action::Top(false) => counted(
            "lng_mediaview_unpin_stories_done",
            n,
            [
                "Откреплена {count} история",
                "Откреплены {count} истории",
                "Откреплено {count} историй",
            ],
        ),
    };
    Some(text)
}

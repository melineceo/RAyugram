//! EditPeerHistoryVisibilityBox / ToggleTopicsBox. Both boxes commit into
//! the enclosing EditPeerInfo draft. No Telegram calls on radio changes.
use super::super::{Manage, modal_footer_button};
use super::*;
use crate::telegram::settings_security::labels::tr;
use egui::{CursorIcon, vec2};
use grammers_session::types::PeerKind;

#[derive(Default)]
pub(super) struct Draft {
    hidden: bool,
    warning: bool,
    enabled: bool,
    tabs: bool,
}

impl Draft {
    pub(super) fn new(group: &crate::telegram::group_admin::Group) -> Self {
        Self {
            hidden: group.history_hidden.unwrap_or(true),
            warning: false,
            enabled: matches!(group.topics, Some(Topics::List | Topics::Tabs)),
            tabs: group.topics != Some(Topics::List),
        }
    }
    pub(super) fn dismiss_warning(&mut self) {
        self.warning = false;
    }
    pub(super) fn warning(&self) -> bool {
        self.warning
    }
}

pub(super) fn available(draft: &Manage, linked: bool) -> bool {
    draft.public_link().is_none()
        && !draft.has_location
        && !linked
        && draft.group.as_ref().is_some_and(|g| {
            g.history_hidden.is_some() && !g.topics.map_or(draft.forum, |t| t != Topics::Disabled)
        })
}

pub(in crate::ui) fn space(ui: &mut egui::Ui, h: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover())
        .0
}

pub(in crate::ui) fn title(ui: &mut egui::Ui, text: &str) {
    let r = space(ui, 48.);
    ui.painter().text(
        r.left_center() + vec2(24., 0.),
        Align2::LEFT_CENTER,
        text,
        semibold(16.),
        color("boxTitleFg"),
    );
}

pub(super) fn footer(ui: &mut egui::Ui, ok: &str, cancel: &str, enabled: bool) -> (bool, bool) {
    let bar = space(ui, 54.);
    let (save, next) = modal_footer_button(ui, bar, bar.right() - 10., ok, enabled);
    let (back, _) = modal_footer_button(ui, bar, next - 6., cancel, enabled);
    (save, back)
}

pub(in crate::ui) fn choice(ui: &mut egui::Ui, label: &str, about: &str, active: bool) -> bool {
    ui.add_space(8.);
    let mut job = egui::text::LayoutJob::simple(
        about.into(),
        FontId::proportional(13.),
        color("windowSubTextFg"),
        (ui.available_width() - 2. * (24. + 34.)).max(50.),
    );
    job.sections[0].format.line_height = Some(18.);
    let note = ui.fonts_mut(|f| f.layout_job(job));
    let r = space(ui, 22. + note.size().y).shrink2(vec2(24., 0.));
    let hit = ui
        .interact(r, ui.scope_id().with(label), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    controls::paint_radio(ui, hit.id, r.min + vec2(11., 11.), active);
    ui.painter().text(
        r.min + vec2(34., 11.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(14.),
        color("windowFg"),
    );
    ui.painter()
        .galley(r.min + vec2(34., 22.), note, Color32::PLACEHOLDER);
    hit.clicked()
}

fn confirm_close(ui: &mut egui::Ui, state: &mut Draft) -> Option<Action> {
    let mut job = egui::text::LayoutJob::simple(
        tr(
            "lng_bot_close_warning",
            "Внесённые изменения могут быть потеряны.",
        )
        .into(),
        FontId::proportional(14.),
        color("boxTextFg"),
        (ui.available_width() - 48.).max(50.),
    );
    job.sections[0].format.line_height = Some(22.);
    let note = ui.fonts_mut(|f| f.layout_job(job));
    let r = space(ui, 24. + note.size().y + 6.);
    ui.painter()
        .galley(r.min + vec2(24., 24.), note, Color32::PLACEHOLDER);
    let (discard, back) = footer(
        ui,
        tr("lng_bot_close_warning_sure", "Всё равно закрыть"),
        tr("lng_create_group_back", "Назад"),
        true,
    );
    if back {
        state.warning = false;
        ui.ctx().request_repaint();
    }
    discard.then_some(Action::GroupBack)
}

pub(super) fn history(ui: &mut egui::Ui, panel: &mut Settings, height: f32) -> Option<Action> {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let state = &mut panel.group.visibility;
    if state.warning {
        return confirm_close(ui, state);
    }
    let (_, draft) = panel.changes.as_mut()?;
    let legacy = draft.peer.id.kind() == PeerKind::Chat;
    let current = draft.group.as_mut()?.history_hidden.as_mut()?;
    title(
        ui,
        tr(
            "lng_manage_history_visibility_title",
            "История для новых участников",
        ),
    );
    egui::ScrollArea::vertical()
        .id_salt(("edit-history", panel.chat))
        .max_height((height - 122.).max(80.))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if choice(
                ui,
                tr("lng_manage_history_visibility_shown", "Видна"),
                tr(
                    "lng_manage_history_visibility_shown_about",
                    "Новые участники будут видеть полную историю сообщений.",
                ),
                !state.hidden,
            ) {
                state.hidden = false;
            }
            let about = if legacy {
                tr(
                    "lng_manage_history_visibility_hidden_legacy",
                    "Новые участники будут видеть не больше 100 последних сообщений.",
                )
            } else {
                tr(
                    "lng_manage_history_visibility_hidden_about",
                    "Новые участники не будут видеть сообщения, отправленные до их вступления.",
                )
            };
            if choice(
                ui,
                tr("lng_manage_history_visibility_hidden", "Скрыта"),
                about,
                state.hidden,
            ) {
                state.hidden = true;
            }
        });
    let (save, back) = footer(ui, "Сохранить", "Отмена", true);
    if save {
        *current = state.hidden;
        return Some(Action::GroupBack);
    }
    // The visibility box disables outside clicks. Escape and Cancel share
    // the same discard confirmation when the value changed.
    if back || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        if *current == state.hidden {
            return Some(Action::GroupBack);
        }
        state.warning = true;
        ui.ctx().request_repaint();
    }
    None
}

pub(super) fn cover(ui: &mut egui::Ui, art: &mut header::State, kind: Art, about: &str) {
    let job = egui::text::LayoutJob::simple(
        about.into(),
        FontId::proportional(13.),
        color("windowSubTextFg"),
        (ui.available_width() - 44.).max(50.),
    );
    paint_cover(ui, art, kind, job);
}

pub(super) fn paint_cover(
    ui: &mut egui::Ui,
    art: &mut header::State,
    kind: Art,
    mut job: egui::text::LayoutJob,
) {
    job.wrap.max_width = (ui.available_width() - 44.).max(50.);
    job.halign = egui::Align::Center;
    for section in &mut job.sections {
        section.format.line_height = Some(18.);
    }
    let note = ui.fonts_mut(|f| f.layout_job(job));
    // settingsFilterIconPadding, settingsFilterIconSize, settingsFilterDividerLabelPadding
    let top = 17. + 74. + 5. + 16.;
    let r = space(ui, top + note.size().y + 22.);
    if ui.is_rect_visible(r) {
        ui.painter().rect_filled(r, 0., color("boxDividerBg"));
        header::paint(
            ui,
            art,
            kind,
            Rect::from_center_size(r.center_top() + vec2(0., 54.), Vec2::splat(74.)),
        );
        ui.painter()
            .galley(r.center_top() + vec2(0., top), note, Color32::PLACEHOLDER);
    }
}

fn buttons(ui: &mut egui::Ui, state: &mut Panel) {
    let title = space(ui, 35.);
    ui.painter().text(
        title.min + vec2(22., 17.),
        Align2::LEFT_CENTER,
        tr("lng_edit_topics_layout", "Расположение тем"),
        semibold(14.),
        color("windowActiveTextFg"),
    );
    let row = space(ui, 178.);
    let width = 156_f32.min((row.width() / 2. - 5.).max(1.));
    let inset = 18_f32.min(row.width() / 2. - width);
    for (i, (tabs, art, label)) in [
        (true, Art::TopicTabs, tr("lng_edit_topics_tabs", "Вкладки")),
        (false, Art::TopicList, tr("lng_edit_topics_list", "Список")),
    ]
    .into_iter()
    .enumerate()
    {
        let left = if tabs {
            row.left() + inset
        } else {
            row.right() - inset - width
        };
        let r = Rect::from_min_size(egui::pos2(left, row.top()), vec2(width, row.height()));
        let hit = ui
            .interact(r, ui.scope_id().with(("layout", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let icon = &mut state.topic_art[1 + i];
        if hit.clicked() {
            state.visibility.tabs = tabs;
            icon.replay();
        }
        let on = state.visibility.tabs == tabs;
        if hit.is_pointer_button_down_on() {
            ui.painter().rect_filled(
                r,
                6.,
                color(if on {
                    "lightButtonBgOver"
                } else {
                    "windowBgOver"
                }),
            );
        }
        let t = if crate::ui::power::effective(ui.ctx()).interface {
            ui.ctx()
                .animate_bool_with_time(hit.id.with("ink"), on, 0.15)
        } else {
            f32::from(on)
        };
        let tint = color("windowSubTextFg").lerp_to_gamma(color("windowActiveTextFg"), t);
        header::paint_tinted(
            ui,
            icon,
            art,
            Rect::from_center_size(
                r.center_top() + vec2(0., 70.),
                Vec2::splat(140_f32.min(width)),
            ),
            tint,
        );
        let center = r.center_top() + vec2(0., 153.);
        let galley = ui.painter().layout_no_wrap(
            label.into(),
            semibold(13.),
            color(if on {
                "windowFgActive"
            } else {
                "windowSubTextFg"
            }),
        );
        if on {
            ui.painter().rect_filled(
                Rect::from_center_size(center, vec2(galley.size().x + 20., 26.)),
                13.,
                color("windowBgActive"),
            );
        }
        ui.painter()
            .galley(center - galley.size() / 2., galley, Color32::PLACEHOLDER);
    }
    ui.add_space(12.);
    hint(
        ui,
        tr(
            "lng_edit_topics_layout_about",
            "Выберите расположение тем на экране у всех участников.",
        ),
    );
}

pub(super) fn topics(ui: &mut egui::Ui, panel: &mut Settings, height: f32) -> Option<Action> {
    let state = &mut panel.group;
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    title(ui, tr("lng_forum_topics_switch", "Темы"));
    egui::ScrollArea::vertical().id_salt(("topics",panel.chat))
        .max_height((height-122.).max(80.)).auto_shrink([false,true]).show(ui,|ui|{
        cover(ui,&mut state.topic_art[0],Art::Topics,
            tr("lng_edit_topics_about","Чат группы будет разделён на темы, созданные администраторами и пользователями."));
        ui.add_space(6.);
        privacy::toggle(ui,tr("lng_edit_topics_enable","Включить темы"), &mut state.visibility.enabled);
        ui.add_space(6.);
        divider(ui);
        ui.add_space(6.);
        if state.visibility.enabled {buttons(ui,state);}
    });
    let (save, back) = footer(ui, "Сохранить", "Отмена", true);
    if save {
        let current = panel.changes.as_mut()?.1.group.as_mut()?.topics.as_mut()?;
        *current = match (state.visibility.enabled, state.visibility.tabs) {
            (false, _) => Topics::Disabled,
            (true, true) => Topics::Tabs,
            (true, false) => Topics::List,
        };
    }
    (save || back).then_some(Action::GroupBack)
}

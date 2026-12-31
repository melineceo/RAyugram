//! EditAllowedReactionsBox. A group can choose a subset of the active set.
//! Channels additionally have paid reactions, a per-post limit and custom
//! reactions gated by the channel's boost level.
use super::super::{fields, modal_footer_button};
use super::*;
use crate::reactions::model::ReactionId;
use crate::telegram::{
    forum::{IconQuery, IconSearch},
    group_admin::ReactionOptions,
    reactions::{reaction_from_tl, reaction_to_tl},
    settings_security::labels::{counted, tr},
};
use crate::ui::emoji_panel::ReactionPicker;
use egui::{CursorIcon, vec2};
use grammers_tl_types::types as t;

mod field;
use field::Field;

#[derive(Default, Copy, Clone, PartialEq, Eq, Debug)]
enum Mode {
    All,
    Some,
    #[default]
    Off,
}

#[derive(Default)]
pub(in crate::ui::channel_settings) struct Draft {
    mode: Mode,
    field: Field,
    broadcast: bool,
    limit: u16,
    options: Option<ReactionOptions>,
    picker: Option<ReactionPicker>,
}

type Selection = (e::ChatReactions, Option<i32>, Option<bool>);

impl Draft {
    pub(super) fn new(
        current: Option<&(e::ChatReactions, Option<i32>)>,
        paid: Option<bool>,
    ) -> Self {
        let mut ids = Vec::new();
        if paid == Some(true) {
            ids.push(ReactionId::Paid);
        }
        let mut all = false;
        if let Some((available, _)) = current {
            match available {
                e::ChatReactions::All(_) => all = true,
                e::ChatReactions::None => (),
                e::ChatReactions::Some(some) => {
                    for id in some.reactions.iter().filter_map(reaction_from_tl) {
                        if id != ReactionId::Paid && !ids.contains(&id) {
                            ids.push(id);
                        }
                    }
                }
            }
        }
        let mode = if all {
            Mode::All
        } else if ids.is_empty() {
            Mode::Off
        } else {
            Mode::Some
        };
        let mut draft = Self {
            mode,
            broadcast: paid.is_some(),
            limit: current
                .and_then(|(_, n)| *n)
                .unwrap_or(0)
                .clamp(0, u16::MAX as i32) as u16,
            ..Default::default()
        };
        draft.field.initialize(ids);
        draft
    }

    pub(super) fn loaded(&mut self, mut options: ReactionOptions) {
        if options.active.is_empty() {
            options.active = defaults();
        }
        if self.field.ids().is_empty() {
            self.field.initialize(if self.broadcast {
                options.active.clone()
            } else {
                defaults()
            });
        }
        self.limit = if self.limit == 0 {
            (options.max / 2).max(1)
        } else {
            self.limit.min(options.max)
        };
        self.field.focus = self.active();
        self.options = Some(options);
    }

    fn active(&self) -> bool {
        self.mode == Mode::Some || (self.broadcast && self.mode == Mode::All)
    }

    fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
        self.field.focus = self.active();
        if self.active()
            && self.field.ids().is_empty()
            && let Some(options) = &self.options
        {
            self.field.initialize(if self.broadcast {
                options.active.clone()
            } else {
                defaults()
            });
        }
        if !self.active() {
            self.picker = None;
        }
    }

    fn custom(&self) -> usize {
        self.field
            .ids()
            .iter()
            .filter(|r| matches!(r, ReactionId::CustomEmoji(_)))
            .count()
    }

    pub(super) fn refresh_level(&mut self, level: i32) {
        if let Some(options) = &mut self.options {
            options.level = level.max(0) as usize;
        }
    }

    fn missing_level(&self) -> bool {
        self.broadcast
            && self.active()
            && self
                .options
                .as_ref()
                .is_some_and(|v| self.custom() > v.level)
    }

    pub(super) fn selection(&self) -> Option<Selection> {
        let options = self.options.as_ref()?;
        if self.missing_level() {
            return None;
        }
        let ids = if self.active() { self.field.ids() } else { &[] };
        let default_channel = self.broadcast
            && !ids.is_empty()
            && ids.len() == options.active.len()
            && ids.iter().all(|id| options.active.contains(id));
        let result = if (!self.broadcast && self.mode == Mode::All) || default_channel {
            t::ChatReactionsAll {
                allow_custom: !self.broadcast,
            }
            .into()
        } else if ids.is_empty() {
            e::ChatReactions::None
        } else {
            t::ChatReactionsSome {
                reactions: ids.iter().map(reaction_to_tl).collect(),
            }
            .into()
        };
        Some((
            result,
            self.broadcast.then_some(i32::from(self.limit)),
            self.broadcast.then(|| ids.contains(&ReactionId::Paid)),
        ))
    }

    pub(super) fn search_response(&mut self, q: &IconQuery, result: &Result<IconSearch, String>) {
        if let Some(picker) = &mut self.picker {
            picker.search_response(q, result);
        }
    }

    fn save(&self) -> Option<Action> {
        if self.missing_level() {
            return Some(Action::AskBoost(Reason::Reactions(self.custom())));
        }
        let (available, limit, paid) = self.selection()?;
        Some(Action::Request(Request::Group(Edit::SaveReactions {
            available,
            limit,
            paid,
        })))
    }
}
fn defaults() -> Vec<ReactionId> {
    ["👍", "👎"]
        .into_iter()
        .map(|s| ReactionId::Emoji(s.to_owned()))
        .collect()
}
fn space(ui: &mut egui::Ui, height: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover())
        .0
}

fn group_options(ui: &mut egui::Ui, state: &mut Draft) {
    for (mode, label) in [
        (
            Mode::All,
            tr("lng_manage_peer_reactions_all", "Все реакции"),
        ),
        (
            Mode::Some,
            tr("lng_manage_peer_reactions_some", "Только выбранные"),
        ),
        (
            Mode::Off,
            tr("lng_manage_peer_reactions_none", "Без реакций"),
        ),
    ] {
        let r = space(ui, 32.);
        let hit = ui
            .interact(
                r.shrink2(vec2(20., 0.)),
                ui.scope_id().with(label),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        if hit.clicked() && state.mode != mode {
            state.set_mode(mode);
            ui.ctx().request_repaint();
        }
        controls::paint_radio(
            ui,
            hit.id,
            r.left_center() + vec2(33., 0.),
            state.mode == mode,
        );
        ui.painter().text(
            r.left_center() + vec2(59., 0.),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(14.),
            color("windowFg"),
        );
    }
    ui.add_space(6.);
    hint(
        ui,
        match state.mode {
            Mode::All => tr(
                "lng_manage_peer_reactions_all_about",
                "Участники группы могут использовать любые эмодзи в качестве реакций на сообщения.",
            ),
            Mode::Some => tr(
                "lng_manage_peer_reactions_some_about",
                "Участники группы могут использовать в качестве реакций на сообщения только выбранные эмодзи.",
            ),
            Mode::Off => tr(
                "lng_manage_peer_reactions_none_about",
                "Участники группы не смогут оставлять реакции на сообщения.",
            ),
        },
    );
}

fn limit(ui: &mut egui::Ui, state: &mut Draft) {
    let max = state.options.as_ref().unwrap().max;
    fields::heading(
        ui,
        tr(
            "lng_manage_peer_reactions_max_title",
            "Количество реакций на публикацию",
        ),
        44.,
        23.,
    );
    let area = space(ui, 60.).shrink2(vec2(24., 0.));
    let mut slider = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(
        area.min + vec2(0., 25.),
        vec2(area.width(), 15.),
    )));
    controls::settings_slider(
        &mut slider,
        ui.scope_id().with("reaction-limit"),
        &mut state.limit,
        1..=max,
        true,
    );
    let fg = |n| {
        color(if n == state.limit {
            "windowActiveTextFg"
        } else {
            "windowSubTextFg"
        })
    };
    let text = counted(
        "lng_manage_peer_reactions_max_slider",
        state.limit as usize,
        ["{count} реакция", "{count} реакции", "{count} реакций"],
    );
    for (p, a, text, ink) in [
        (area.left_top(), Align2::LEFT_TOP, "1".into(), fg(1)),
        (
            area.center_top(),
            Align2::CENTER_TOP,
            text,
            color("windowActiveTextFg"),
        ),
        (
            area.right_top(),
            Align2::RIGHT_TOP,
            max.to_string(),
            fg(max),
        ),
    ] {
        ui.painter()
            .text(p, a, text, FontId::proportional(13.), ink);
    }
    hint(
        ui,
        tr(
            "lng_manage_peer_reactions_max_about",
            "Задайте максимальное количество разных реакций на публикацию, в том числе для ранее опубликованных сообщений.",
        ),
    );
}

pub(in crate::ui) fn link_text(ui: &mut egui::Ui, text: &str, link: &str) -> bool {
    let mut clicked = false;
    egui::Frame::new()
        .fill(color("boxDividerBg"))
        .inner_margin(egui::Margin::symmetric(22, 12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let (a, b) = text.split_once("{link}").unwrap_or((text, ""));
            let mut job = egui::text::LayoutJob::default();
            for (chunk, ink) in [
                (a, "windowSubTextFg"),
                (link, "windowActiveTextFg"),
                (b, "windowSubTextFg"),
            ] {
                job.append(
                    chunk,
                    0.,
                    egui::TextFormat {
                        font_id: FontId::proportional(13.),
                        color: color(ink),
                        ..Default::default()
                    },
                );
            }
            job.wrap.max_width = ui.available_width();
            let galley = ui.painter().layout_job(job);
            let rect = space(ui, galley.size().y);
            let mut i = 0;
            let range = a.chars().count()..a.chars().count() + link.chars().count();
            for (n, row) in galley.rows.iter().enumerate() {
                let mut r = Rect::NOTHING;
                for glyph in &row.glyphs {
                    if range.contains(&i) {
                        let at = rect.min + row.pos.to_vec2() + vec2(glyph.pos.x, 0.);
                        r = r.union(Rect::from_min_size(
                            at,
                            vec2(glyph.advance_width, row.size.y),
                        ));
                    }
                    i += 1;
                }
                i += row.ends_with_newline as usize;
                if r.is_positive() {
                    let response = ui
                        .interact(r, ui.scope_id().with((link, n)), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    if response.hovered() {
                        ui.painter().hline(
                            r.x_range(),
                            r.bottom() - 1.,
                            (1., color("windowActiveTextFg")),
                        );
                    }
                    clicked |= response.clicked();
                }
            }
            ui.painter()
                .galley(rect.min, galley, color("windowSubTextFg"));
        });
    clicked
}

fn channel_info(ui: &mut egui::Ui, app: &mut RAyugramApp, state: &mut Draft) -> Option<Action> {
    ui.add_space(16.);
    if link_text(
        ui,
        tr(
            "lng_manage_peer_reactions_own",
            "Вы также можете {link} наборы и добавлять эмодзи из них в список реакций.",
        ),
        tr(
            "lng_manage_peer_reactions_own_link",
            "создавать собственные",
        ),
    ) {
        use crate::telegram::directory::{Destination, PeerTarget};
        app.open_peer_link(
            PeerTarget::Username("stickers".into()),
            Destination::Mention,
        );
        return Some(Action::Close);
    }
    if !state.active() {
        return None;
    }
    if state.missing_level() {
        let n = state.custom();
        let intro = counted(
            "lng_manage_peer_reactions_level",
            n,
            [
                "Для одной нестандартной реакции нужен уровень {count}.",
                "Для {same_count} нестандартных реакций нужен уровень {count}.",
                "Для {same_count} нестандартных реакций нужен уровень {count}.",
            ],
        )
        .replace("{same_count}", &n.to_string())
        .replace("**", "");
        if link_text(
            ui,
            &format!(
                "{} {}",
                intro,
                tr(
                    "lng_manage_peer_reactions_boost",
                    "Поддержите канал {link}."
                )
            ),
            tr("lng_manage_peer_reactions_boost_link", "здесь"),
        ) {
            return Some(Action::AskBoost(Reason::Reactions(n)));
        }
    }
    limit(ui, state);
    ui.add_space(6.);
    let mut paid = state.field.ids().contains(&ReactionId::Paid);
    privacy::toggle(
        ui,
        tr("lng_manage_peer_reactions_paid", "Включить платные реакции"),
        &mut paid,
    );
    state.field.set_paid(paid);
    ui.add_space(7.);
    if link_text(
        ui,
        tr(
            "lng_manage_peer_reactions_paid_about",
            "Включите, чтобы подписчики могли отправлять Звёзды Telegram в качестве реакций. Вы сможете обменять звёзды на вознаграждение в GRAM. {link}",
        ),
        tr("lng_manage_peer_reactions_paid_link", "Подробнее >"),
    ) {
        ui.ctx()
            .open_url(egui::OpenUrl::new_tab("https://telegram.org/tos/stars"));
    }
    None
}

pub(super) fn show(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    panel: &mut Settings,
    height: f32,
) -> Option<Action> {
    let state = &mut panel.group.reactions;
    if state.picker.is_some()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        return Some(Action::Close);
    }
    let pending = panel.pending.is_some();
    let mut action = None;
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let header = space(ui, 48.);
    ui.painter().text(
        header.left_center() + vec2(24., 0.),
        Align2::LEFT_CENTER,
        tr("lng_manage_peer_reactions", "Реакции"),
        semibold(16.),
        color("boxTitleFg"),
    );
    let mut inline = Vec::new();
    egui::ScrollArea::vertical()
        .id_salt(("admin-reactions", panel.chat))
        .auto_shrink([false, true])
        .max_height((height - 122.).max(80.))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            if state.options.is_some() {
                ui.add_enabled_ui(!pending, |ui| {
                    if state.broadcast {
                        let mut on = state.active();
                        privacy::toggle(
                            ui,
                            tr("lng_manage_peer_reactions_enable", "Включить реакции"),
                            &mut on,
                        );
                        if on != state.active() {
                            state.set_mode(if on { Mode::Some } else { Mode::Off });
                        }
                        ui.add_space(7.);
                        hint(
                            ui,
                            tr(
                                "lng_manage_peer_reactions_about_channel",
                                "Подписчики канала смогут отправлять реакции на публикации.",
                            ),
                        );
                    } else {
                        group_options(ui, state);
                    }
                    if state.broadcast || state.active() {
                        let label = if state.broadcast {
                            tr("lng_manage_peer_reactions_available", "Доступные реакции")
                        } else {
                            tr(
                                "lng_manage_peer_reactions_some_title",
                                "Включить только эти реакции",
                            )
                        };
                        fields::heading(ui, label, 34., 23.);
                        field::show(ui, app, panel.chat, state, &mut inline);
                        if state.broadcast {
                            action = channel_info(ui, app, state);
                        }
                    }
                });
            }
            if pending {
                ui.vertical_centered(|ui| ui.spinner());
            }
            if let Some(error) = &panel.error {
                hint(ui, error);
            }
        });
    app.emoji_panel.media.include_dialog_emoji(inline);
    for cmd in std::mem::take(&mut app.emoji_panel.media.commands) {
        app.send(cmd);
    }
    let bar = space(ui, 54.);
    let ready = state.options.is_some();
    let (save, next) = modal_footer_button(
        ui,
        bar,
        bar.right() - 10.,
        if ready {
            "Сохранить"
        } else {
            "Повторить"
        },
        !pending,
    );
    if modal_footer_button(ui, bar, next - 6., "Отмена", !pending).0 {
        return Some(Action::GroupBack);
    }
    if save {
        if !ready {
            return Some(group_request(Edit::Reactions {
                broadcast: panel.broadcast,
            }));
        }
        return state.save();
    }
    action
}

#[cfg(test)]
mod tests;

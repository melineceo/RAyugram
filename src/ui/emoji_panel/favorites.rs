//! Chat settings › favorite reaction. The first choice follows Telegram,
//! additional slots belong to this local account (ReactionsSettingsBox).
use super::*;
use crate::app::RAyugramApp;
use crate::ui::{
    appearance,
    channel_settings::modal_footer_button,
    theme::{color, semibold},
    window,
};
use egui::{Align2, FontId, vec2};
use std::time::Instant;

type Session = (i64, u64);
const MAX: usize = 9;
#[derive(Default)]
pub(crate) struct State {
    pub(super) picker: Option<ReactionPicker>,
    pub(crate) active: Vec<ReactionId>,
    pub(crate) animations: std::collections::HashMap<ReactionId,Item>,
    pending: Option<(Session, Selection)>,
    applied: Option<Session>,
    fly: Option<(ReactionId, Pos2, Instant)>,
}
impl State {
    pub(crate) fn open(&self) -> bool {
        self.picker.is_some()
    }
    pub(crate) fn changed(&self, id: i64, generation: u64) -> bool {
        self.applied == Some((id, generation))
    }
    fn finish(&mut self, scope: Session, value: &ReactionId, ok: bool) -> Option<Selection> {
        let (current, next) = self.pending.as_ref()?;
        if *current != scope || next.primary.as_ref() != Some(value) {
            return None;
        }
        let (_, next) = self.pending.take()?;
        if !ok {
            return None;
        }
        self.applied = Some(scope);
        Some(next)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Selection {
    primary: Option<ReactionId>,
    extras: Vec<ReactionId>,
}
fn allowed(id: &ReactionId, premium: bool) -> bool {
    match id {
        ReactionId::Paid => false,
        ReactionId::Emoji(s) => !s.is_empty(),
        ReactionId::CustomEmoji(id) => *id != 0 && premium,
    }
}
fn compose<'a>(ids: impl Iterator<Item = &'a ReactionId>, premium: bool) -> Vec<ReactionId> {
    let mut result = Vec::new();
    for id in ids {
        if allowed(id, premium) && !result.contains(id) {
            result.push(id.clone())
        }
    }
    result
}
impl Selection {
    fn current(app: &RAyugramApp) -> Self {
        Self {
            primary: app.favorite_reaction.clone(),
            extras: app
                .settings
                .extra_reactions
                .get(&app.account.id.to_string())
                .cloned()
                .unwrap_or_default(),
        }
    }
    fn chosen(&self, premium: bool) -> Vec<ReactionId> {
        compose(self.primary.iter().chain(self.extras.iter()), premium)
    }
    fn toggle(&mut self, id: ReactionId, premium: bool, slots: usize) -> bool {
        if !allowed(&id, premium) {
            return false;
        }
        if self.primary.as_ref() == Some(&id) {
            let Some(next) = self
                .extras
                .iter()
                .position(|i| *i != id && allowed(i, premium))
            else {
                return false;
            };
            self.primary = Some(self.extras.remove(next));
            self.extras.retain(|i| *i != id);
        } else if let Some(idx) = self.extras.iter().position(|i| *i == id) {
            self.extras.remove(idx);
        } else if self.primary.is_none() {
            self.primary = Some(id);
        } else if self.chosen(premium).len() < slots {
            self.extras.push(id);
        } else {
            return false;
        }
        true
    }
    fn apply(self, app: &mut RAyugramApp) {
        app.favorite_reaction = self.primary;
        let key = app.account.id.to_string();
        if self.extras.is_empty() {
            app.settings.extra_reactions.remove(&key);
        } else {
            app.settings.extra_reactions.insert(key, self.extras);
        }
        app.settings_save_after = Some(Instant::now());
    }
}
pub(crate) fn selected(app: &RAyugramApp) -> Vec<ReactionId> {
    Selection::current(app).chosen(app.account.premium)
}
pub(crate) fn set_primary(app: &mut RAyugramApp, value: ReactionId) {
    if app.worker.is_none()
        || app.emoji_panel.favorites.pending.is_some()
        || !allowed(&value, app.account.premium)
        || app.favorite_reaction.as_ref() == Some(&value)
    {
        return;
    }
    let mut next = Selection::current(app);
    next.primary = Some(value.clone());
    next.extras.retain(|r| r != &value);
    let (account, generation) = (app.account.id, app.auth_generation);
    app.emoji_panel.favorites.pending = Some(((account, generation), next));
    app.send(Command::SetFavoriteReaction {
        account,
        generation,
        value,
    });
}
pub(crate) fn receive(
    app: &mut RAyugramApp,
    account: i64,
    generation: u64,
    value: ReactionId,
    result: Result<(), String>,
) {
    let scope = (account, generation);
    if (app.account.id, app.auth_generation) != scope {
        return;
    }
    let state = &mut app.emoji_panel.favorites;
    if let Some(next) = state.finish(scope, &value, result.is_ok()) {
        next.apply(app);
    } else if let Err(e) = result {
        app.status_notice = Some((e, Instant::now()));
    }
}
pub(in crate::ui) fn icon(ui: &egui::Ui, app: &mut RAyugramApp, id: &ReactionId, rect: Rect) {
    if let Some(item) = app.emoji_panel.favorites.animations.get(id)
        && app.emoji_panel.media.paint_preview(ui,item,rect,
            crate::ui::power::effective(ui.ctx()).emoji_reactions,color("windowFg")) {
        return;
    }
    match id {
        ReactionId::Emoji(s) => {
            if let Some(entry) = emoji::find(s) {
                emoji::paint_emoji(ui.painter(), entry.index, rect, Color32::WHITE);
            }
        }
        ReactionId::CustomEmoji(id) => {
            app.emoji_panel.media.paint_inline_preview(
                ui,
                *id,
                rect,
                crate::ui::power::effective(ui.ctx()).emoji_reactions,
                color("windowFg"),
            );
        }
        ReactionId::Paid => {}
    }
}
pub(crate) fn button(ui: &mut egui::Ui, app: &mut RAyugramApp, action: Rect) {
    let Some(id) = app.favorite_reaction.clone() else {
        return;
    };
    let center = action.right_center() - vec2(43., 0.);
    let hit = ui
        .interact(
            Rect::from_center_size(center, vec2(42., 32.)),
            ui.scope_id().with("quick-reaction"),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.hovered() {
        ui.painter()
            .circle_filled(center, 16., color("windowBgOver"));
    }
    icon(
        ui,
        app,
        &id,
        Rect::from_center_size(center, Vec2::splat(20.)),
    );
    if hit.clicked() {
        let chosen = selected(app);
        let choices = compose(
            chosen.iter().chain(&app.emoji_panel.favorites.active),
            app.account.premium,
        );
        let mut picker =
            ReactionPicker::new(0, 0, Pos2::ZERO, 326., choices, chosen, app.account.premium);
        picker.focus_search = false;
        picker.settings = true;
        app.emoji_panel.favorites.picker = Some(picker);
        app.emoji_panel.media.reaction_picker_visible(true);
    }
}

fn slots(width: f32) -> usize {
    (((width - 14.) / REACTION_CELL).floor() as usize).clamp(1, MAX)
}
fn preview(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    island: Rect,
    selected: &[ReactionId],
    inline: &mut Vec<i64>,
) -> Option<ReactionId> {
    appearance::paint_wallpaper(ui, &app.appearance, &app.assets.background, island, 12.);
    let count = slots(island.width());
    let list = compose(
        selected.iter().chain(&app.reaction_catalog),
        app.account.premium,
    );
    let rect = Rect::from_center_size(
        island.center() - vec2(0., 5.),
        vec2(14. + REACTION_CELL * count as f32, 40.),
    );
    let bg = color("emojiPanBg");
    ui.painter().rect_filled(rect, 20., bg);
    ui.painter()
        .circle_filled(rect.right_bottom() - vec2(29., -3.), 4., bg);
    ui.painter()
        .circle_filled(rect.right_bottom() - vec2(23., -9.), 2., bg);
    let mut which = None;
    let mut in_flight = app.emoji_panel.favorites.fly.take();
    for (i, reaction) in list.iter().take(count).enumerate() {
        let center = rect.left_center() + vec2(23. + i as f32 * REACTION_CELL, 0.);
        let r = Rect::from_center_size(center, Vec2::splat(REACTION_CELL));
        let response = ui
            .interact(r, ui.scope_id().with(("favorite-strip", i)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.clicked() || response.secondary_clicked() {
            which = Some(reaction.clone());
        }
        if let ReactionId::CustomEmoji(id) = reaction {
            inline.push(*id);
        }
        let mut p = center;
        if let Some((id, from, time)) = in_flight.take() {
            let t = (time.elapsed().as_secs_f32() / 0.2).min(1.);
            if t < 1. && id == *reaction {
                p = from.lerp(center, t) - vec2(0., 48. * t * (1. - t));
                app.emoji_panel.favorites.fly = Some((id, from, time));
                ui.ctx().request_repaint();
            } else {
                in_flight = Some((id, from, time));
            }
        }
        let side = if response.hovered() { REACTION_CELL } else { EMOJI_SIZE_LARGE };
        ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
            if i >= selected.len() {
                ui.multiply_opacity(0.4);
            }
            icon(
                ui,
                app,
                reaction,
                Rect::from_center_size(p, Vec2::splat(side)),
            );
        });
    }
    which
}

pub(crate) fn overlay(root: &mut egui::Ui, app: &mut RAyugramApp, inline: &mut Vec<i64>) {
    if app.show_settings
        && app.settings_page == crate::ui::SettingsPage::Chat
        && let Some(ReactionId::CustomEmoji(id)) = app.favorite_reaction.as_ref()
    {
        inline.push(*id);
    }
    let Some(mut picker) = app.emoji_panel.favorites.picker.take() else {
        return;
    };
    if !app.show_settings || app.settings_page != crate::ui::SettingsPage::Chat {
        app.emoji_panel.media.reaction_picker_visible(false);
        return;
    }
    let id = egui::Id::unique("quick-reaction-settings");
    let ctx = root.ctx();
    let connected = app.worker.is_some();
    if picker.custom {
        app.emoji_panel.request_catalog(connected);
    }
    let s = Selection::current(app);
    picker.selected = s.chosen(app.account.premium);
    if picker.choices.is_empty()
        || !app
            .emoji_panel
            .favorites
            .active
            .iter()
            .all(|r| picker.choices.contains(r))
    {
        picker.choices = compose(
            picker
                .selected
                .iter()
                .chain(&app.emoji_panel.favorites.active),
            app.account.premium,
        );
    }
    let size =
        vec2(364., 541.).min((ctx.content_rect().size() - Vec2::splat(16.)).max(vec2(160., 298.)));
    let mut choice = None;
    let modal = egui::Modal::new(id)
        .area(
            egui::Modal::default_area(id)
                .anchor(Align2::CENTER_CENTER, window::dialog_offset(ctx))
                .fade_in(crate::ui::power::effective(ctx).interface),
        )
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let (r, _) = ui.allocate_exact_size(size, Sense::hover());
            ui.painter().text(
                r.min + vec2(24., 24.),
                Align2::LEFT_CENTER,
                "Быстрая реакция",
                semibold(16.),
                color("boxTitleFg"),
            );
            let body = Rect::from_min_max(r.min + vec2(0., 48.), r.max - vec2(0., 54.));
            ui.painter().rect_filled(body, 0., color("boxDividerBg"));
            let island = Rect::from_min_size(body.min + vec2(12., 10.), vec2(r.width() - 24., 90.));
            let grid = Rect::from_min_max(
                island.left_bottom() + vec2(0., 39.),
                body.max - vec2(12., 10.),
            );
            ui.painter().rect_filled(grid, 12., color("boxBg"));
            ui.painter().text(
                island.center_bottom() + vec2(0., 18.),
                Align2::CENTER_CENTER,
                "Выберите реакцию по умолчанию",
                FontId::proportional(13.),
                color("windowSubTextFg"),
            );
            let selector = Rect::from_min_max(grid.min + vec2(7., 7.), grid.max - vec2(7., 6.));
            if let Some(id) = grid::reactions::show(
                ui,
                &mut app.emoji_panel,
                &mut picker,
                selector,
                connected,
                inline,
            ) {
                choice = Some((id, ui.input(|i| i.pointer.interact_pos())));
            }
            if let Some(id) = preview(ui, app, island, &picker.selected, inline) {
                choice = Some((id, None));
            }
            let footer = Rect::from_min_max(body.left_bottom(), r.max);
            modal_footer_button(ui, footer, footer.right() - 10., "ОК", true).0
        });
    if let Some((id, from)) = choice
        && app.emoji_panel.favorites.pending.is_none()
        && connected
    {
        let mut next = s.clone();
        if next.toggle(id.clone(), app.account.premium, slots(size.x - 24.)) {
            if next.primary != s.primary
                && let Some(value) = next.primary.clone()
            {
                let (account, generation) = (app.account.id, app.auth_generation);
                app.emoji_panel.favorites.pending = Some(((account, generation), next));
                app.send(Command::SetFavoriteReaction {
                    account,
                    generation,
                    value,
                });
            } else {
                if let Some(from) = from
                    && next.extras.len() > s.extras.len()
                    && crate::ui::power::effective(ctx).emoji_reactions
                {
                    app.emoji_panel.favorites.fly = Some((id, from, Instant::now()));
                }
                next.apply(app);
            }
        }
    }
    if modal.should_close() || modal.inner {
        app.emoji_panel.media.reaction_picker_visible(false);
    } else {
        app.emoji_panel.favorites.picker = Some(picker);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn heart() -> ReactionId {
        ReactionId::Emoji("❤".into())
    }
    #[test]
    fn primary_and_extras_are_distinct_and_promotion_is_scoped() {
        let mut s = Selection::default();
        assert_eq!(slots(340.), 9);
        assert!(!s.toggle(ReactionId::Paid, true, 9));
        assert!(!s.toggle(ReactionId::CustomEmoji(42), false, 9));
        assert!(s.toggle(heart(), true, 9));
        assert!(!s.toggle(heart(), true, 9));
        let extra = ReactionId::CustomEmoji(42);
        assert!(s.toggle(extra.clone(), true, 9));
        assert_eq!(s.chosen(false), [heart()]);
        assert!(!s.toggle(heart(), false, 9));
        assert!(!s.toggle(ReactionId::Emoji("👍".into()), true, 2));
        assert!(s.toggle(heart(), true, 9));
        assert!(s.extras.is_empty());
        assert_eq!(s.primary, Some(extra.clone()));
        let mut state = State::default();
        state.pending = Some(((100, 3), s.clone()));
        assert!(state.finish((100, 2), &extra, true).is_none());
        assert!(state.finish((101, 3), &extra, true).is_none());
        assert!(state.finish((100, 3), &heart(), true).is_none());
        assert!(state.pending.is_some());
        assert!(state.finish((100, 3), &extra, false).is_none());
        assert!(state.pending.is_none());
        assert!(!state.changed(100, 3));
        state.pending = Some(((100, 3), s.clone()));
        assert_eq!(state.finish((100, 3), &extra, true), Some(s));
        assert!(state.changed(100, 3));
    }
    #[test]
    fn account_settings_store_locally_and_deduplicate() {
        let mut settings = crate::config::Settings::default();
        settings.extra_reactions.insert(
            "1".into(),
            vec![heart(), ReactionId::CustomEmoji(88), heart()],
        );
        let text = toml::to_string(&settings).unwrap();
        let other: crate::config::Settings = toml::from_str(&text).unwrap();
        assert_eq!(
            compose(other.extra_reactions["1"].iter(), true),
            [heart(), ReactionId::CustomEmoji(88)]
        );
        assert!(!other.extra_reactions.contains_key("2"));
    }
}

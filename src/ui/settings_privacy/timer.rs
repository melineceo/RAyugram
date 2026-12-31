//! Settings::GlobalTTL and TTLChatsBoxController. The dialog list and the
//! default period are independent. Opening either page never submits a change.
use super::{Overview, OverviewAction, OverviewValues, editor};
use crate::app::RAyugramApp;
use crate::model::Chat;
use crate::telegram::settings_security::labels::tr;
use crate::ui::{
    appearance::{self, source_texture},
    call_log::{avatar, contacts::search_matches},
    calls::join,
    chats::plural_ru,
    multi_select, paint_icon, peer_info, scroll,
    settings_store::business::header,
    theme::color,
};
use eframe::egui::{self, Align2, FontId, Rect, Sense, Vec2, vec2};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    time::{Duration, Instant},
};

const DAY: i32 = 86_400;
const TITLE: &str = "Автоудаление сообщений";
const PRESETS: [i32; 4] = [0, DAY, 7 * DAY, 31 * DAY];
const MAX_PENDING: usize = 3;

#[derive(Default)]
pub(super) struct State {
    art: header::State,
    popup: Option<Popup>,
    notice: Option<(String, Instant)>,
    batch: Option<Batch>,
}

enum Popup {
    Custom(i32),
    Chats(Picker),
}

impl State {
    pub(super) fn leave(&mut self) {
        self.art = Default::default();
        self.popup = None;
        self.notice = None;
    }
    pub(super) fn back(&mut self) -> bool {
        self.popup.take().is_some()
    }

    pub(super) fn saved(&mut self, requested: i32, actual: i32) {
        if requested != actual {
            self.notice = Some((
                "Telegram не подтвердил изменение таймера.".into(),
                Instant::now(),
            ));
        } else if actual > 0 {
            self.notice = Some((
                tr(
                    "lng_settings_ttl_after_toast",
                    "Сообщения во всех новых чатах будут удаляться через {after_duration}.",
                )
                .replace("{after_duration}", &label(actual)),
                Instant::now(),
            ));
        }
    }
}

fn options(current: i32) -> Vec<i32> {
    let mut periods = PRESETS.to_vec();
    if current > 0 && !periods.contains(&current) {
        periods.push(current);
        periods.sort_unstable();
    }
    periods
}

pub(super) fn label(period: i32) -> String {
    if period <= 0 {
        "Выкл.".into()
    } else if period < DAY {
        let n = (period / 3600).max(1);
        format!("{n} {}", plural_ru(n, "час", "часа", "часов"))
    } else {
        peer_info::ttl_label(period)
    }
}

fn request_change(current: Option<i32>, requested: i32, pending: bool) -> Option<OverviewAction> {
    let current = current?;
    if pending || requested == current || requested < 0 {
        return None;
    }
    Some(OverviewAction::HistoryTtl(Some(requested)))
}

pub(super) fn page(ui: &mut egui::Ui, app: &RAyugramApp, state: &mut Overview) {
    let (art, _) = ui.allocate_exact_size(vec2(ui.available_width(), 122.), Sense::hover());
    appearance::paint_divider(ui, art);
    if ui.is_rect_visible(art) {
        header::paint(
            ui,
            &mut state.timer.art,
            header::Art::HistoryTtl,
            // settingsCloudPasswordIconSize with settingsFilterIconPadding (17 top, 5 bottom).
            Rect::from_min_size(art.center_top() + vec2(-50., 17.), Vec2::splat(100.)),
        );
    }
    // At 100% the first row starts 162 px below the top bar in
    // GlobalTTL. The divider's bottom edge is part of the six-pixel gap.
    ui.add_space(6. - 1.);
    appearance::subsection_title(ui, "Удаление по таймеру");
    let current = state.history.unwrap_or_default();
    let ready = state.history.is_some() && !state.history_pending && state.timer.batch.is_none();
    let mut pick = None;
    for period in options(current) {
        let selected = state.history == Some(period);
        let hit = appearance::no_icon_settings_row(ui, &label(period), None, ready);
        let center = hit.rect.right_center() - vec2(33., 0.);
        crate::ui::controls::paint_radio(ui, hit.id.with(period), center, selected);
        if hit.clicked() && ready {
            pick = Some(period);
        }
    }
    if appearance::no_icon_settings_row(ui, "Выбрать другой срок", None, ready).clicked() && ready
    {
        state.timer.popup = Some(Popup::Custom(current.max(DAY)));
    }
    ui.add_space(6.);
    let footer = tr(
        "lng_settings_ttl_after_about",
        "Включите, чтобы все новые сообщения в Ваших чатах, созданных после изменения настройки, автоматически удалялись для всех участников спустя выбранное время. Эту настройку также можно {link}.",
    );
    let link = tr(
        "lng_settings_ttl_after_about_link",
        "применить к ранее созданным чатам",
    );
    let (before, after) = footer.split_once("{link}").unwrap_or((footer, ""));
    if appearance::wrapped_divider_link(ui, before, link, after) && ready {
        state.timer.popup = Some(Popup::Chats(Picker::new()));
    }
    // The rounded settings layer adds the bottom margin after the divider.
    if let Some(period) = pick
        && let Some(action) = request_change(state.history, period, state.history_pending)
    {
        state.request(app, action, None);
    }
    if let Some(error) = &state.history_error {
        appearance::divider_text(ui, error);
        if appearance::no_icon_settings_row(ui, "Повторить загрузку", None, !state.history_pending)
            .clicked()
        {
            state.request(app, OverviewAction::HistoryTtl(None), None);
        }
    }
}

fn custom(root: &egui::Ui, value: &mut i32) -> Option<bool> {
    let mut result = None;
    let modal = join::dialog(root, "default-ttl-period").show(root.ctx(), |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let (r, _) = ui.allocate_exact_size(vec2(320., 302.), Sense::hover());
        join::heading(ui, r, TITLE);
        let mut wheel = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(
            r.min + vec2(24., 49.),
            vec2(272., 200.),
        )));
        peer_info::ttl_wheel(&mut wheel, value);
        let (done, cancel) = join::footer(ui, r, "Сохранить", true);
        if done || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
            result = Some(true);
        }
        if cancel {
            result = Some(false);
        }
    });
    if modal.should_close() {
        Some(false)
    } else {
        result
    }
}

pub(super) fn overlay(root: &egui::Ui, app: &mut RAyugramApp) {
    let mut state = std::mem::take(&mut app.privacy_overview);
    if let Some(popup) = state.timer.popup.take() {
        match popup {
            Popup::Custom(mut value) => match custom(root, &mut value) {
                None => state.timer.popup = Some(Popup::Custom(value)),
                Some(false) => {}
                Some(true) => {
                    if let Some(action) =
                        request_change(state.history, value, state.history_pending)
                    {
                        state.request(app, action, None);
                    }
                }
            },
            Popup::Chats(mut picker) => match picker.show(root, app) {
                None => state.timer.popup = Some(Popup::Chats(picker)),
                Some(false) => {}
                Some(true) => {
                    if let Some(period) = state.history
                        && !state.history_pending
                        && state.timer.batch.is_none()
                    {
                        let ids = picker
                            .selected
                            .into_iter()
                            .filter(|id| access(app, *id) == Some(true));
                        if let Some(mut batch) = Batch::new(period, ids) {
                            for action in batch.take_ready() {
                                state.request(app, action, None);
                            }
                            state.timer.batch = Some(batch);
                        }
                    }
                }
            },
        }
    }
    if let Some((notice, since)) = &state.timer.notice {
        if since.elapsed() < Duration::from_millis(1500) {
            root.ctx().request_repaint_after(Duration::from_millis(100));
            egui::Area::new(egui::Id::unique("settings-timer-saved"))
                .order(egui::Order::Tooltip)
                .interactable(false)
                .anchor(
                    Align2::CENTER_CENTER,
                    crate::ui::window::dialog_offset(root.ctx()),
                )
                .show(root.ctx(), |ui| {
                    egui::Frame::new()
                        .fill(color("toastBg"))
                        .corner_radius(8.)
                        .inner_margin(egui::Margin::symmetric(18, 12))
                        .show(ui, |ui| {
                            ui.set_max_width(324.);
                            ui.label(
                                egui::RichText::new(notice)
                                    .color(color("toastFg"))
                                    .size(13.),
                            );
                        });
                });
        } else {
            state.timer.notice = None;
        }
    }
    app.privacy_overview = state;
}

fn access(app: &RAyugramApp, id: i64) -> Option<bool> {
    let meta = app.filter_dialogs.get(&id)?;
    if id == app.account.id || id == 0 {
        return None;
    }
    meta.timer_access
        .can_select(editor::premium(app), meta.channel_menu)
}

struct Batch {
    period: i32,
    pending: HashSet<i64>,
    waiting: VecDeque<i64>,
    total: usize,
    errors: usize,
    first_error: Option<String>,
}

impl Batch {
    fn new(period: i32, ids: impl IntoIterator<Item = i64>) -> Option<Self> {
        let mut seen = HashSet::new();
        let waiting: VecDeque<_> = ids
            .into_iter()
            .filter(|&id| id != 0 && seen.insert(id))
            .collect();
        if waiting.is_empty() || period < 0 {
            return None;
        }
        Some(Self {
            period,
            pending: HashSet::new(),
            total: waiting.len(),
            waiting,
            errors: 0,
            first_error: None,
        })
    }

    fn take_ready(&mut self) -> Vec<OverviewAction> {
        let mut actions = Vec::new();
        while self.pending.len() < MAX_PENDING {
            let Some(target) = self.waiting.pop_front() else {
                break;
            };
            self.pending.insert(target);
            actions.push(OverviewAction::DialogTtl {
                target,
                period: self.period,
            });
        }
        actions
    }

    fn finish(&mut self, target: i64, period: i32, error: Option<String>) -> bool {
        if self.period != period || !self.pending.remove(&target) {
            return false;
        }
        if let Some(e) = error {
            self.errors += 1;
            self.first_error.get_or_insert(e);
        }
        true
    }
    fn summary(&self) -> String {
        if let Some(error) = self.first_error.as_ref() {
            return format!("{} из {}. {}", self.total - self.errors, self.total, error);
        }
        let noun = plural_ru(self.total as i32, "чате", "чатах", "чатах");
        if self.period == 0 {
            format!("Автоудаление отключено в {} {noun}.", self.total)
        } else {
            format!(
                "Автоудаление через {} включено в {} {noun}.",
                label(self.period),
                self.total
            )
        }
    }
}

pub(super) fn receive(
    app: &mut RAyugramApp,
    target: i64,
    period: i32,
    result: Result<OverviewValues, String>,
) {
    let mut state = std::mem::take(&mut app.privacy_overview);
    let mut next = Vec::new();
    if let Some(batch) = state.timer.batch.as_mut() {
        let error = match result {
            Ok(OverviewValues::DialogTtlUpdated) => None,
            Err(e) => Some(e),
            _ => {
                app.privacy_overview = state;
                return;
            }
        };
        let success = error.is_none();
        if batch.finish(target, period, error) {
            if success {
                peer_info::ttl_updated(app, target, period);
            }
            next = batch.take_ready();
            if batch.pending.is_empty() {
                let text = batch.summary();
                if app.show_settings && app.settings_page == crate::ui::SettingsPage::HistoryTtl {
                    state.timer.notice = Some((text, Instant::now()));
                } else {
                    app.status_notice = Some((text, Instant::now()));
                }
                state.timer.batch = None;
            }
        }
    }
    for action in next {
        state.request(app, action, None);
    }
    app.privacy_overview = state;
}

#[derive(Default)]
struct Picker {
    selection: multi_select::Selection,
    order: indexmap::IndexSet<i64>,
    selected: Vec<i64>,
    term: String,
    focus: bool,
    active: Option<i64>,
    denied: Option<Instant>,
}

impl Picker {
    fn new() -> Self {
        Self {
            focus: true,
            ..Default::default()
        }
    }

    fn toggle(&mut self, id: i64, allowed: bool) {
        if let Some(i) = self.selected.iter().position(|&c| c == id) {
            self.selected.remove(i);
        } else if allowed {
            self.selected.push(id);
        } else {
            self.denied = Some(Instant::now());
            return;
        }
        self.term.clear();
        self.active = None;
        self.focus = true;
    }

    fn show(&mut self, root: &egui::Ui, app: &RAyugramApp) -> Option<bool> {
        let mut result = None;
        let modal = join::dialog(root, "default-ttl-chats").show(root.ctx(), |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let nested = egui::Popup::is_any_open(ui.ctx());
            // ChatsListBoxController::rebuildRows appends new dialogs. Keep each
            // visible row in place as the underlying chat list is re-sorted.
            // Resolve the actual dialog and permissions again on every frame.
            let mut live = HashMap::with_capacity(self.order.len());
            for chat in app.chats.iter().chain(&app.archived_chats) {
                if let Some(allowed) = access(app, chat.id) {
                    self.order.insert(chat.id);
                    live.entry(chat.id).or_insert((chat, allowed));
                }
            }
            let mut chats: Vec<_> = self
                .order
                .iter()
                .filter_map(|id| live.get(id).copied())
                .collect();
            let size = self
                .selection
                .list_size(root, || 20. + 56. * chats.len() as f32);
            let (r, _) = ui.allocate_exact_size(size, Sense::hover());
            join::heading(ui, r, TITLE);
            self.selected
                .retain(|id| live.get(id).is_some_and(|&(_, allowed)| allowed));
            let chips = self
                .selected
                .iter()
                .map(|&id| (id, app.chat_display_title(live[&id].0), false))
                .collect::<Vec<_>>();
            let top = Rect::from_min_size(r.min + vec2(0., 48.), vec2(r.width(), 44.));
            let (height, remove, mut changed) =
                self.selection
                    .show(ui, app, top, &chips, &mut self.term, &mut self.focus);
            if let Some(i) = remove {
                self.selected.remove(i);
            }
            if !nested
                && !self.term.is_empty()
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            {
                self.term.clear();
                self.focus = true;
                changed = true;
            }
            if changed {
                self.active = None;
            }
            let term = self.term.trim().to_lowercase();
            if !term.is_empty() {
                chats.retain(|(chat, _)| {
                    search_matches(
                        &app.chat_display_title(chat).to_lowercase(),
                        &chat.username.as_deref().unwrap_or_default().to_lowercase(),
                        &term,
                    )
                });
            }
            let clip = Rect::from_min_max(top.min + vec2(0., height + 1.), r.max - vec2(0., 54.));
            let mut panel = ui.new_child(egui::UiBuilder::new().max_rect(clip));
            panel.set_clip_rect(clip);
            let next = !nested
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown));
            let prev = !nested
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp));
            let mut scroll_to = None;
            if !chats.is_empty() && (next || prev) {
                let active = chats.iter().position(|(c, _)| Some(c.id) == self.active);
                let n = if next {
                    active.map_or(0, |x| x + 1).min(chats.len() - 1)
                } else {
                    active.unwrap_or(chats.len()).saturating_sub(1)
                };
                self.active = Some(chats[n].0.id);
                scroll_to = Some(n);
            } else if ui.input(|i| i.pointer.is_moving()) {
                self.active = None;
            }
            let mut pick = None;
            if !nested && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
                if let Some((chat, allowed)) = chats
                    .iter()
                    .find(|(c, _)| self.active == Some(c.id))
                    .or_else(|| (!term.is_empty()).then(|| chats.first()).flatten())
                {
                    pick = Some((chat.id, *allowed));
                } else if term.is_empty() && !self.selected.is_empty() {
                    result = Some(true);
                }
            }
            let mut area =
                scroll::vertical(&panel, "timer-chats", false).auto_shrink([false, false]);
            if changed {
                area = area.vertical_scroll_offset(0.);
            }
            let area = area.show(&mut panel, |ui| {
                if chats.is_empty() {
                    ui.add_space(22.);
                    ui.vertical_centered(|ui| {
                        ui.colored_label(color("windowSubTextFg"), "Ничего не найдено");
                    });
                    return;
                }
                ui.add_space(9.);
                let top = ui.cursor().min;
                if let Some(n) = scroll_to {
                    ui.scroll_to_rect(
                        Rect::from_min_size(top + vec2(0., n as f32 * 56.), vec2(1., 56.)),
                        None,
                    );
                }
                let start =
                    (((clip.top() - top.y) / 56.).floor().max(0.) as usize).min(chats.len());
                let end =
                    (((clip.bottom() - top.y) / 56.).ceil().max(0.) as usize).min(chats.len());
                ui.add_space(start as f32 * 56.);
                for &(chat, allowed) in &chats[start..end] {
                    let current = app.filter_dialogs[&chat.id].history_ttl;
                    if ui
                        .push_id(chat.id, |ui| {
                            chat_row(
                                ui,
                                app,
                                chat,
                                current,
                                self.selected.contains(&chat.id),
                                self.active == Some(chat.id),
                            )
                        })
                        .inner
                    {
                        pick = Some((chat.id, allowed));
                    }
                }
                ui.add_space((chats.len() - end) as f32 * 56. + 9.);
            });
            scroll::overlay(&panel, &area, scroll::Kind::Dialogs);
            if let Some((id, allowed)) = pick {
                self.toggle(id, allowed);
            }
            if self
                .denied
                .is_some_and(|t| t.elapsed() < Duration::from_millis(1500))
            {
                let toast = Rect::from_center_size(r.center(), vec2(r.width() - 28., 62.));
                ui.painter().rect_filled(toast, 8., color("toastBg"));
                ui.painter().text(
                    toast.center(),
                    Align2::CENTER_CENTER,
                    tr(
                        "lng_settings_ttl_select_chats_sorry",
                        "В этом чате нельзя установить\nтаймер автоудаления.",
                    ),
                    FontId::proportional(13.),
                    color("toastFg"),
                );
                ui.ctx().request_repaint_after(Duration::from_millis(1500));
            }
            let (save, cancel) = join::footer(ui, r, "Применить", true);
            if save && !self.selected.is_empty() {
                result = Some(true);
            }
            if cancel {
                result = Some(false);
            }
        });
        if modal.should_close() {
            Some(false)
        } else {
            result
        }
    }
}

fn chat_row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    period: i32,
    selected: bool,
    active: bool,
) -> bool {
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::click());
    if hit.hovered() || active {
        ui.painter().rect_filled(r, 0., color("windowBgOver"));
    }
    let center = r.left_center() + vec2(37., 0.);
    avatar(
        ui,
        app,
        center,
        chat.id,
        app.chat_display_title(chat),
        if selected { 36. } else { 42. },
    );
    if selected {
        let accent = color("activeButtonBg");
        ui.painter().circle_stroke(center, 21., (2., accent));
        let pos = center + vec2(13., 13.);
        ui.painter().circle_filled(pos, 11., color("windowBg"));
        ui.painter().circle_filled(pos, 9., accent);
        ui.painter().add(egui::Shape::line(
            vec![
                pos + vec2(-4., 0.),
                pos + vec2(-1., 3.),
                pos + vec2(5., -3.),
            ],
            (1.5, color("activeButtonFg")),
        ));
    }
    let fg = color(if selected {
        "windowActiveTextFg"
    } else {
        "windowFg"
    });
    let caption = Rect::from_min_size(r.min + vec2(74., 6.), vec2(r.width() - 90., 24.));
    crate::ui::peer_list_badges::Badges::for_peer(app, chat.id, Some(chat), None).paint(
        ui,
        app,
        app.chat_display_title(chat),
        caption,
        fg,
        hit.hovered() || active,
    );
    let (icon, ink, status): (&'static [u8], _, _) = if period > 0 {
        (
            include_bytes!(
                "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/settings/ttl/autodelete_on.png"
            ),
            color("windowActiveTextFg"),
            tr(
                "lng_settings_ttl_select_chats_status",
                "автоудаление через {after_duration}",
            )
            .replace("{after_duration}", &label(period)),
        )
    } else {
        (
            include_bytes!(
                "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/settings/ttl/autodelete_off.png"
            ),
            color("windowSubTextFg"),
            tr(
                "lng_settings_ttl_select_chats_status_disabled",
                "автоудаление отключено",
            )
            .to_owned(),
        )
    };
    paint_icon(
        ui.painter(),
        &source_texture(ui, icon),
        Rect::from_center_size(r.min + vec2(80., 39.), Vec2::splat(16.)),
        ink,
    );
    ui.painter().text(
        r.min + vec2(92., 39.),
        Align2::LEFT_CENTER,
        status,
        FontId::proportional(13.),
        ink,
    );
    hit.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::{channel_tools::MenuRights, filters::TimerAccess};
    #[test]
    fn timer_chat_picker_uses_only_allowed_drafts_and_cancel_is_local() {
        use crate::ui::{SettingsPage, settings_profile::scenario::Scenario};
        use egui::PointerButton::{Primary, Secondary};
        let mut s = Scenario::new(SettingsPage::HistoryTtl);
        s.app.privacy_overview.history = Some(0);
        for id in 101..=122 {
            s.app.chats.push(crate::app::test_dialog(id));
            let mut meta = crate::telegram::filters::test_filter_dialog(id);
            if id != 101 {
                meta.timer_access = TimerAccess::Personal;
            }
            s.app.filter_dialogs.insert(id, meta);
        }
        s.app.privacy_overview.timer.popup = Some(Popup::Chats(Picker::new()));
        let p = s.point("102");
        assert!((p.y - 155.).abs() < 2.);
        assert!(!s.rows().iter().any(|(text, _)| text == "101"));
        for (button, n) in [(Secondary, 0), (Primary, 1)] {
            s.click(p, button);
            let Some(Popup::Chats(draft)) = &s.app.privacy_overview.timer.popup else {
                panic!()
            };
            assert_eq!(draft.selected.len(), n);
        }
        s.click(egui::pos2(460., 105.), Secondary);
        s.point("Выбрать всё");
        s.key(egui::Key::Escape);
        let p = s.point("Отмена");
        assert!((p.y - 1010.).abs() < 2.);
        s.click(p, Primary);
        assert!(s.app.privacy_overview.timer.popup.is_none());
        assert!(s.app.privacy_overview.timer.batch.is_none());
        assert_eq!(s.app.privacy_overview.history, Some(0));
    }

    #[test]
    fn timer_chat_picker_keeps_the_click_target_and_revalidates_permissions() {
        use crate::ui::{SettingsPage, settings_profile::scenario::Scenario};
        let mut s = Scenario::new(SettingsPage::HistoryTtl);
        s.app.privacy_overview.history = Some(0);
        for id in 101..=108 {
            s.app.chats.push(crate::app::test_dialog(id));
            let mut meta = crate::telegram::filters::test_filter_dialog(id);
            meta.timer_access = TimerAccess::Personal;
            s.app.filter_dialogs.insert(id, meta);
        }
        s.app.privacy_overview.timer.popup = Some(Popup::Chats(Picker::new()));
        let row = s.point("103");
        s.app.chats.reverse();
        s.app.archived_chats.push(crate::app::test_dialog(103));
        assert_eq!(s.point("103"), row);
        assert_eq!(s.rows().iter().filter(|(text, _)| text == "103").count(), 1);
        s.click(row, egui::PointerButton::Primary);
        let Some(Popup::Chats(picker)) = &s.app.privacy_overview.timer.popup else {
            panic!()
        };
        assert_eq!(picker.selected, [103]);
        s.app.filter_dialogs.remove(&103);
        s.rows();
        let Some(Popup::Chats(picker)) = &s.app.privacy_overview.timer.popup else {
            panic!()
        };
        assert!(picker.selected.is_empty());
        assert!(s.app.privacy_overview.timer.batch.is_none());
    }

    #[test]
    fn history_timer_footer_ends_with_one_rounded_layer_margin() {
        use crate::ui::{SettingsPage, ayu_settings, settings_profile::scenario::Scenario};
        let mut s = Scenario::new(SettingsPage::HistoryTtl);
        s.app.privacy_overview.history = Some(0);
        s.rows();
        let panel = s
            .ctx
            .memory(|m| m.area_rect(ayu_settings::panel_id()))
            .unwrap();
        // 56 header, 122 art, 5 after edge, 35 title, 5 x 38 rows,
        // 6 skip, five lines of text plus divider padding, 6 corners.
        assert_eq!(panel.size(), vec2(392., 534.));
    }

    #[test]
    fn both_wrapped_segments_of_history_timer_link_open_the_same_picker() {
        use crate::ui::{SettingsPage, settings_profile::scenario::Scenario};
        use egui::PointerButton::{Primary, Secondary};
        let mut s = Scenario::new(SettingsPage::HistoryTtl);
        s.app.privacy_overview.history = Some(0);
        for p in [egui::pos2(568., 550.), egui::pos2(367., 569.)] {
            s.rows();
            s.click(p, Secondary);
            assert!(s.app.privacy_overview.timer.popup.is_none());
            s.click(p, Primary);
            assert!(
                matches!(s.app.privacy_overview.timer.popup, Some(Popup::Chats(_))),
                "missing link at {p:?}"
            );
            s.key(egui::Key::Escape);
            assert!(s.app.privacy_overview.timer.popup.is_none());
            assert_eq!(s.app.privacy_overview.history, Some(0));
        }
    }

    #[test]
    fn dialog_timer_permissions_and_draft_are_independent_of_the_server() {
        let group = MenuRights {
            joined: true,
            ..Default::default()
        };
        assert_eq!(
            TimerAccess::Group.can_select(false, Some(group)),
            Some(false)
        );
        assert_eq!(TimerAccess::Channel.can_select(false, Some(group)), None);
        assert_eq!(TimerAccess::Premium.can_select(false, None), None);
        assert_eq!(TimerAccess::Premium.can_select(true, None), Some(true));
        assert_eq!(TimerAccess::Hidden.can_select(true, Some(group)), None);
        assert_eq!(
            TimerAccess::Group.can_select(
                true,
                Some(MenuRights {
                    edit_info: true,
                    ..group
                })
            ),
            Some(true)
        );
        let mut picker = Picker::new();
        picker.toggle(15, false);
        assert!(picker.selected.is_empty());
        picker.toggle(15, true);
        picker.toggle(16, true);
        picker.toggle(15, true);
        assert_eq!(picker.selected, [16]);
    }
    #[test]
    fn default_timer_does_not_save_on_open_loading_or_no_change() {
        assert!(request_change(None, DAY, false).is_none());
        assert!(request_change(Some(0), DAY, true).is_none());
        assert!(request_change(Some(0), 0, false).is_none());
        assert!(matches!(
            request_change(Some(DAY), 0, false),
            Some(OverviewAction::HistoryTtl(Some(0)))
        ));
        assert_eq!(options(2 * DAY), [0, DAY, 2 * DAY, 7 * DAY, 31 * DAY]);
        assert_eq!(options(31 * DAY), PRESETS);
        assert_eq!(label(7 * DAY), "1 нед.");
        assert_eq!(label(5 * DAY), "5 дней");
        assert_eq!(label(31 * DAY), "1 месяц");
    }
    #[test]
    fn collect_only_requested_unique_dialogs_and_ignore_late_acknowledgements() {
        assert!(Batch::new(0, []).is_none());
        let mut b = Batch::new(DAY, [1, 0, 2, 1, 3, 4]).unwrap();
        assert_eq!(b.take_ready().len(), 3);
        assert!(!b.finish(4, DAY, None));
        assert!(!b.finish(2, 0, None));
        assert!(b.finish(2, DAY, None));
        assert!(!b.finish(2, DAY, None));
        assert!(matches!(
            b.take_ready().as_slice(),
            [OverviewAction::DialogTtl {
                target: 4,
                period: DAY
            }]
        ));
        assert!(b.finish(4, DAY, Some("denied".into())));
        assert!(b.finish(3, DAY, None));
        assert!(b.finish(1, DAY, None));
        assert!(b.summary().contains("3 из 4"));
    }
}

//! AddParticipantsBoxController, with the same PeerList field used for
//! picking exception lists. Searching never blocks Cancel or edits the roster.
use super::{
    Action, Panel,
    group::{discussion, visibility::space},
    modal_footer_button,
};
use crate::app::RAyugramApp;
use crate::text::names::peer::{Index, Query, display_name};
use crate::telegram::{
    channel_settings::{Page as SettingsPage, Request},
    channel_tools::Page as ToolPage,
    group_admin::{InviteCandidates, Page, Request as Edit},
    profile::{presence_from_raw, presence_text},
    settings_security::labels::{counted, tr},
};
use crate::ui::{
    assets,
    channel_tools::{admins, resource},
    chats::ellipsize,
    controls,
    multi_select::Selection,
    paint_icon,
    peer_list_badges::Badges,
    scroll,
    theme::{color, semibold},
    widgets,
};
use eframe::egui::{self, Align2, FontId, Rect, Sense, Stroke, Vec2, vec2};
use grammers_client::peer::Peer;
use grammers_tl_types::types::ChatInviteExported;
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

const ROW: f32 = 56.;
const SEARCH_DELAY: Duration = Duration::from_millis(900);

#[derive(Default)]
pub(super) struct State {
    candidates: Option<InviteCandidates>,
    search_index: Vec<Index>,
    query: String,
    selected: Vec<Peer>,
    remote: (String, Vec<Peer>),
    search_at: Option<Instant>,
    reading: Option<u64>,
    chips: Selection,
    focus: bool,
    active: Option<i64>,
    keyboard: bool,
    reset_scroll: bool,
    pub(super) link_open: bool,
    history: Option<bool>,
    maximum: bool,
}

impl State {
    pub(super) fn layer(&self) -> (bool, bool, bool) {
        (self.link_open, self.history.is_some(), self.maximum)
    }
    pub(super) fn compact(&self) -> bool {
        self.history.is_some() || self.maximum
    }
    pub(super) fn link(&self) -> Option<&ChatInviteExported> {
        self.candidates.as_ref()?.link.as_ref()
    }
    pub(super) fn back(&mut self) -> bool {
        if self.history.take().is_some() || std::mem::take(&mut self.maximum) {
            self.focus = true;
            return true;
        }
        if !self.link_open && !self.query.is_empty() {
            self.clear();
            return true;
        }
        false
    }
    fn clear(&mut self) {
        self.query.clear();
        self.remote = Default::default();
        self.search_at = None;
        // Clearing the query must not invalidate the initial contact list.
        if self.candidates.is_some() {
            self.reading = None;
        }
        self.focus = true;
        self.active = None;
        self.keyboard = false;
        self.reset_scroll = true;
    }

    pub(super) fn begin_read(&mut self, request: &Request, token: u64) -> bool {
        match request {
            Request::Group(Edit::Contacts | Edit::SearchInvitees(_)) => {
                self.reading = Some(token);
                true
            }
            _ => false,
        }
    }

    pub(super) fn finish_read(
        &mut self,
        token: u64,
        result: &Result<ToolPage, String>,
        error: &mut Option<String>,
    ) -> bool {
        if self.reading != Some(token) {
            return false;
        }
        self.reading = None;
        match result {
            Ok(ToolPage::Settings(SettingsPage::Group(page))) => self.receive(page),
            Err(reason) => {
                *error = Some(reason.clone());
                true
            }
            _ => false,
        }
    }

    pub(super) fn receive(&mut self, page: &Page) -> bool {
        match page {
            Page::Contacts(data) => {
                self.search_index = data.contacts.iter().map(|p| match p {
                    Peer::User(u) => Index::new(&display_name(u.first_name(), u.last_name()), u.username()),
                    _ => Index::new("", None),
                }).collect();
                self.candidates = Some(data.clone());
                self.focus = true;
            }
            Page::InviteSearch(query, rows) => {
                if self.query.trim().to_lowercase() == *query {
                    self.remote = (query.clone(), rows.clone());
                }
            }
            Page::Invited { added, missing } => {
                self.history = None;
                self.selected
                    .retain(|peer| peer_id(peer).is_some_and(|id| missing.contains(&id)));
                if let Some(data) = &mut self.candidates {
                    data.members.extend(added);
                    data.count += added.len() as i32;
                }
                self.focus = true;
            }
            Page::InviteLink(link) => {
                if let Some(data) = &mut self.candidates {
                    data.link = Some(link.clone());
                }
            }
            _ => return false,
        }
        true
    }

    fn toggle(&mut self, peer: Peer, broadcast: bool) {
        let Some(id) = peer_id(&peer) else { return };
        let Some(data) = &self.candidates else { return };
        if data.members.contains(&id) {
            return;
        }
        if let Some(i) = self.selected.iter().position(|p| p.id() == peer.id()) {
            self.selected.remove(i);
        } else if data.count.saturating_add(self.selected.len() as i32) >= data.limit {
            self.maximum = broadcast;
        } else {
            self.selected.push(peer);
            if !self.query.is_empty() {
                self.clear();
            }
        }
        self.focus = true;
    }

    fn submit(&mut self) -> Option<Action> {
        let data = self.candidates.as_ref()?;
        if self.selected.is_empty() {
            return None;
        }
        if data.basic_title.is_some() && self.history.is_none() {
            self.history = Some(true);
            return None;
        }
        Some(request(Edit::InviteUsers {
            users: self.selected.clone(),
            pass_history: data.basic_title.is_some() && self.history == Some(true),
        }))
    }
}

fn peer_id(peer: &Peer) -> Option<i64> {
    peer.id().bot_api_dialog_id()
}

fn chips(ui: &mut egui::Ui, app: &RAyugramApp, state: &mut State) -> bool {
    let labels = state
        .selected
        .iter()
        .filter_map(|p| {
            let Peer::User(u) = p else { return None };
            Some((
                peer_id(p)?,
                u.first_name().filter(|s| !s.trim().is_empty()).or_else(|| u.last_name()).unwrap_or_default().trim(),
                u.deleted(),
            ))
        })
        .collect::<Vec<_>>();
    let top = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 44.));
    let (height, remove, changed) =
        state
            .chips
            .show(ui, app, top, &labels, &mut state.query, &mut state.focus);
    ui.add_space(height);
    if let Some(i) = remove.filter(|&i| i < state.selected.len()) {
        state.selected.remove(i);
    }
    if changed {
        state.active = None;
        state.keyboard = false;
        state.reset_scroll = true;
        state.remote = Default::default();
        if state.candidates.is_some() {
            state.reading = None;
        }
        state.search_at = (!state.query.trim().is_empty()).then(|| Instant::now() + SEARCH_DELAY);
    }
    changed
}

fn confirm(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    state: &mut State,
    pending: bool,
    error: Option<&str>,
) -> Option<Action> {
    let data = state.candidates.as_ref()?;
    let group = app.display_text(data.basic_title.as_deref()?);
    let n = state.selected.len();
    let template = if n == 1 {
        tr(
            "lng_participant_invite_sure",
            "Добавить **{user}** в группу **{group}**?",
        )
        .to_owned()
    } else {
        counted(
            "lng_participant_invite_sure_many",
            n,
            [
                "Добавить {count} участника в группу **{group}**?",
                "Добавить {count} участников в группу **{group}**?",
                "Добавить {count} участников в группу **{group}**?",
            ],
        )
    };
    let name = state
        .selected
        .first()
        .map(crate::telegram::peer_info::title)
        .unwrap_or_default();
    let text = discussion::marked(
        &template.replace("{user}", "{channel}"),
        group,
        app.display_text(&name),
        false,
    );
    egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(24, 16))
        .show(ui, |ui| {
            ui.add(egui::Label::new(text).selectable(false).wrap());
            ui.add_space(6.);
            if let Some(on) = &mut state.history {
                // The box already supplies st::boxPadding. Subtracting the
                // settings row's horizontal margins again clips this label.
                let label = tr(
                    "lng_participant_invite_history",
                    "Показать последние 100 сообщений",
                );
                let ink = color("windowFg");
                let galley = ui.painter().layout(
                    label.to_owned(),
                    FontId::proportional(14.),
                    ink,
                    (ui.available_width() - 34.).max(1.),
                );
                let (row, hit) = ui.allocate_exact_size(
                    vec2(ui.available_width(), galley.size().y.max(22.) + 16.),
                    if pending {
                        Sense::hover()
                    } else {
                        Sense::click()
                    },
                );
                if !pending && hit.clicked() {
                    *on = !*on;
                }
                hit.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::CheckBox, !pending, *on, label)
                });
                controls::check_with_id(
                    ui,
                    hit.id,
                    Rect::from_center_size(row.left_center() + vec2(11., 0.), Vec2::splat(22.)),
                    *on,
                    hit.hovered() && !pending,
                );
                ui.painter().galley(
                    row.left_center() + vec2(34., -galley.size().y / 2.),
                    galley,
                    ink,
                );
                if !pending {
                    hit.on_hover_cursor(egui::CursorIcon::PointingHand);
                }
            }
        });
    if let Some(error) = error {
        crate::ui::appearance::divider_text(ui, error);
    }
    let (add, cancel) = footer(ui, !pending);
    if cancel {
        state.back();
    }
    if add { state.submit() } else { None }
}

fn maximum(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    state: &mut State,
    pending: bool,
    error: Option<&str>,
) -> Option<Action> {
    let data = state.candidates.as_ref()?;
    let body = counted(
        "lng_participant_invite_sorry",
        data.limit.max(0) as usize,
        [
            "Вы можете пригласить в канал только первого подписчика.\n\nОстальные могут подписаться по ссылке.",
            "Вы можете пригласить в канал только первых {count} подписчиков.\n\nОстальные могут подписаться по ссылке.",
            "Вы можете пригласить в канал только первых {count} подписчиков.\n\nОстальные могут подписаться по ссылке.",
        ],
    );
    let mut action = None;
    egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(24, 16))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(body).size(14.).color(color("windowFg")));
            ui.add_space(18.);
            if !app.ayu.streamer_mode && data.can_export && !pending {
                if let Some(link) = &data.link {
                    if ui.link(&link.link).clicked() {
                        ui.ctx().copy_text(link.link.clone());
                        action = Some(Action::Notice(
                            tr(
                                "lng_group_invite_copied",
                                "Ссылка скопирована в буфер обмена.",
                            )
                            .into(),
                        ));
                    }
                } else if ui
                    .link(tr("lng_formatting_link_create", "Создать ссылку"))
                    .clicked()
                {
                    action = Some(request(Edit::ExportInviteLink));
                }
            }
        });
    if let Some(error) = error {
        crate::ui::appearance::divider_text(ui, error);
    }
    let bar = space(ui, 54.);
    if modal_footer_button(ui, bar, bar.right() - 10., tr("lng_box_ok", "ОК"), !pending).0 {
        state.back();
    }
    action
}

fn footer(ui: &mut egui::Ui, ready: bool) -> (bool, bool) {
    let bar = space(ui, 54.);
    let (add, right) = modal_footer_button(
        ui,
        bar,
        bar.right() - 10.,
        tr("lng_participant_invite", "Добавить"),
        ready,
    );
    let (cancel, _) = modal_footer_button(ui, bar, right - 6., tr("lng_cancel", "Отмена"), ready);
    (add, cancel)
}

fn invite_via_link(ui: &mut egui::Ui) -> bool {
    let icon = assets::load_adaptive_mask(ui.ctx(), "invite-link", resource!("menu/links_profile"));
    let (row, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 37.), Sense::click());
    let hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.hovered() {
        ui.painter().rect_filled(row, 0., color("windowBgOver"));
    }
    let ink = color("windowActiveTextFg");
    paint_icon(
        ui.painter(),
        &icon,
        Rect::from_center_size(row.left_center() + vec2(35., 0.), Vec2::splat(24.)),
        ink,
    );
    ui.painter().text(
        row.left_center() + vec2(74., 0.),
        Align2::LEFT_CENTER,
        tr("lng_profile_add_via_link", "Пригласить по ссылке"),
        semibold(14.),
        ink,
    );
    hit.clicked()
}

pub(super) fn show(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    panel: &mut Panel,
    height: f32,
) -> Option<Action> {
    let state = &mut panel.group.invite;
    let pending = panel.pending.is_some();
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    if state.history.is_some() {
        return confirm(ui, app, state, pending, panel.error.as_deref());
    }
    if state.maximum {
        return maximum(ui, app, state, pending, panel.error.as_deref());
    }
    let top = ui.cursor().top();
    let full_height = if let Some(data) = &state.candidates {
        state.chips.list_height(|| {
            44. + 20. + ROW * data.contacts.len() as f32 + if data.can_export { 37. } else { 0. }
        })
    } else {
        594.
    }
    .min((height - 22.).max(1.));
    ui.set_height(full_height);
    let count = if panel.broadcast {
        None
    } else {
        state.candidates.as_ref().map(|data| {
            format!(
                "{} / {}",
                data.count.saturating_add(state.selected.len() as i32),
                data.limit
            )
        })
    };
    title(
        ui,
        tr("lng_profile_add_participant", "Добавить участников"),
        count,
    );
    let keys = if !pending && !egui::Popup::is_any_open(ui.ctx()) {
        admins::SearchKeys::read(ui)
    } else {
        Default::default()
    };
    let changed = chips(ui, app, state);
    if changed && state.candidates.is_some() {
        panel.error = None;
    }
    let query = state.query.trim().to_lowercase();
    let terms = Query::new(&query);
    let height = (full_height - (ui.cursor().top() - top) - 54.).max(1.);
    let moved = ui.input(|i| {
        i.pointer.delta() != Vec2::ZERO
            || i.pointer.any_pressed()
            || i.smooth_scroll_delta().y != 0.
    });
    if moved {
        state.keyboard = false;
        state.active = None;
    }
    let step = keys.movement(ui, full_height);
    let mut open_link = false;
    let mut retry = false;
    let mut clicked = None;
    let mut area = scroll::vertical(ui, ("invite-rows", panel.chat), false)
        .min_scrolled_height(height)
        .max_height(height)
        .auto_shrink([false, false]);
    if std::mem::take(&mut state.reset_scroll) {
        area = area.vertical_scroll_offset(0.);
    }
    let output = area.show(ui, |ui| {
        ui.set_min_height(height);
        ui.set_min_width(ui.available_width());
        if let Some(error) = panel.error.as_deref() {
            crate::ui::appearance::divider_text(ui, error);
            if state.candidates.is_none() {
                ui.vertical_centered(|ui| {
                    retry = ui.link("Повторить").clicked();
                });
            }
        }
        let Some(data) = &state.candidates else {
            if state.reading.is_some() {
                empty(ui, true);
            }
            return;
        };
        ui.add_space(10.);
        if data.can_export && terms.empty() {
            open_link = invite_via_link(ui) && !pending;
        }
        let mut ids = HashSet::new();
        let rows = data
            .contacts
            .iter()
            .zip(&state.search_index)
            .filter(|(_, index)| terms.matches(index))
            .map(|(p, _)| (p, false))
            .chain(
                state
                    .remote
                    .1
                    .iter()
                    .filter(|_| state.remote.0 == query)
                    .map(|p| (p, true)),
            )
            .filter_map(|(p, remote)| {
                let Peer::User(_) = p else { return None };
                let id = peer_id(p)?;
                ids.insert(id).then_some((id, p, remote))
            })
            .collect::<Vec<_>>();
        if rows.is_empty() {
            empty(ui, state.reading.is_some() || state.search_at.is_some());
            return;
        }
        let enabled = |index: usize| !data.members.contains(&rows[index].0);
        let mut index = rows.iter().position(|r| Some(r.0) == state.active);
        if step != 0 {
            state.keyboard = true;
            index = admins::enabled_selection(index, rows.len(), step, enabled);
            state.active = index.map(|i| rows[i].0);
        }
        let start = ui.cursor().top();
        let clip = ui.clip_rect();
        let first = (((clip.top() - start) / ROW).floor().max(0.) as usize).min(rows.len());
        let last = (((clip.bottom() - start) / ROW).ceil().max(0.) as usize).min(rows.len());
        if step != 0 {
            let y = if index.is_some() {
                start + index.unwrap_or_default() as f32 * ROW
            } else {
                ui.min_rect().top()
            };
            ui.scroll_to_rect(
                Rect::from_min_size(egui::pos2(ui.cursor().left(), y), vec2(1., ROW)),
                None,
            );
        }
        let selected = state
            .selected
            .iter()
            .filter_map(peer_id)
            .collect::<HashSet<_>>();
        ui.add_space(first as f32 * ROW);
        for &(id, p, remote) in rows.get(first..last).unwrap_or_default() {
            let already = data.members.contains(&id);
            let can_click = !already && !pending;
            let hit = contact_row(
                ui,
                app,
                p,
                id,
                already,
                selected.contains(&id),
                can_click,
                state.keyboard.then_some(state.active == Some(id)),
                remote.then_some(query.as_str()),
            );
            if moved && can_click && hit.hovered() {
                state.active = Some(id);
            }
            if can_click && hit.clicked() {
                clicked = Some(p.clone());
            }
        }
        ui.add_space(rows.len().saturating_sub(last) as f32 * ROW + 10.);
        if keys.submit && clicked.is_none() {
            let chosen = index.or_else(|| (!query.is_empty()).then_some(0));
            if let Some(i) = chosen.filter(|&i| enabled(i)) {
                clicked = Some(rows[i].1.clone());
            }
        }
    });
    scroll::overlay(ui, &output, scroll::Kind::Dialogs);
    if output.content_size.y > output.inner_rect.height() {
        ui.painter().hline(
            output.inner_rect.x_range(),
            output.inner_rect.bottom(),
            (1., color("shadowFg")),
        );
    }
    if let Some(p) = clicked {
        state.toggle(p, panel.broadcast);
    }
    if open_link {
        state.link_open = true;
        panel.error = None;
    }
    if keys.submit {
        state.focus = true;
    }
    let (add, cancel) = footer(ui, !pending);
    if cancel {
        return Some(Action::GroupBack);
    }
    if add {
        return state.submit();
    }
    if retry {
        return Some(request(Edit::Contacts));
    }
    if !pending
        && state.candidates.is_some()
        && let Some(at) = state.search_at
    {
        let now = Instant::now();
        if now >= at {
            state.search_at = None;
            if !query.is_empty() {
                return Some(request(Edit::SearchInvitees(query)));
            }
        } else {
            ui.ctx().request_repaint_after(at - now);
        }
    }
    None
}

fn empty(ui: &mut egui::Ui, loading: bool) {
    let area = space(ui, 166.);
    ui.painter().text(
        area.center(),
        Align2::CENTER_CENTER,
        if loading {
            tr("lng_contacts_loading", "Загрузка…")
        } else {
            tr("lng_contacts_not_found", "Контакты не найдены")
        },
        FontId::proportional(14.),
        color("contactsStatusFg"),
    );
}

fn contact_row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    peer: &Peer,
    id: i64,
    already: bool,
    selected: bool,
    enabled: bool,
    keyboard: Option<bool>,
    remote: Option<&str>,
) -> egui::Response {
    let (rect, hit) = ui.allocate_exact_size(
        vec2(ui.available_width(), ROW),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let Peer::User(user) = peer else { return hit };
    let over = enabled && keyboard.unwrap_or_else(|| hit.hovered());
    let bg = color(if over { "windowBgOver" } else { "windowBg" });
    if over {
        ui.painter().rect_filled(rect, 0., bg);
    }
    let photo = Rect::from_min_size(rect.min + vec2(16., 7.), Vec2::splat(42.));
    let name = display_name(user.first_name(), user.last_name());
    let name_color = crate::telegram::name_color::peer_name_color(peer);
    if already || selected {
        let accent = color(if already {
            "menuIconFg"
        } else {
            "activeButtonBg"
        });
        ui.painter()
            .circle_stroke(photo.center(), 21., Stroke::new(2., accent));
        peer_avatar(ui, app, photo.shrink(3.), &name, id, name_color);
        let check = photo.right_bottom() - Vec2::splat(8.);
        ui.painter().circle_filled(check, 11., bg);
        ui.painter().circle_filled(check, 9., accent);
        ui.painter().add(egui::Shape::line(
            vec![
                check + vec2(-4., 0.),
                check + vec2(-1., 3.),
                check + vec2(5., -3.),
            ],
            (1.5, color("activeButtonFg")),
        ));
    } else {
        peer_avatar(ui, app, photo, &name, id, name_color);
    }
    let width = (rect.width() - 94.).max(1.);
    let label = Rect::from_min_size(rect.min + vec2(74., 9.), vec2(width, 18.));
    Badges::for_peer(app, id, None, Some(crate::telegram::peer_flags(peer))).paint(
        ui,
        app,
        &name,
        label,
        color(if selected {
            "activeButtonBg"
        } else {
            "contactsNameFg"
        }),
        over,
    );
    let normal = color(if over {
        "contactsStatusFgOver"
    } else {
        "contactsStatusFg"
    });
    let active = color("contactsStatusFgOnline");
    let at = rect.min + vec2(74., 30.);
    let font = FontId::proportional(13.);
    if !app.ayu.streamer_mode
        && let Some(query) = remote
        && let Some((prefix, rest)) = user
            .username()
            .and_then(|s| admins::highlighted_mention(s, query))
    {
        let p = ui.painter_at(Rect::from_min_size(at, vec2(width, 20.)));
        let prefix = p.text(
            at,
            Align2::LEFT_TOP,
            format!("@{prefix}"),
            font.clone(),
            active,
        );
        p.text(prefix.right_top(), Align2::LEFT_TOP, rest, font, normal);
    } else {
        let presence = presence_from_raw(user.status());
        let (status, online) = presence_text(&presence, chrono::Local::now())
            .unwrap_or_else(|| ("был(а) давно".into(), false));
        let status = ellipsize(ui, app.display_text(&status), font.clone(), width);
        ui.painter().text(
            at,
            Align2::LEFT_TOP,
            status,
            font,
            if online { active } else { normal },
        );
    }
    hit
}
fn title(ui: &mut egui::Ui, label: &str, count: Option<String>) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.), Sense::hover());
    let text = ui.painter().text(
        rect.left_center() + Vec2::new(24., 0.),
        Align2::LEFT_CENTER,
        label,
        semibold(16.),
        color("boxTitleFg"),
    );
    if let Some(count) = count {
        ui.painter().text(
            text.right_center() + Vec2::new(8., 2.),
            Align2::LEFT_CENTER,
            count,
            FontId::proportional(12.),
            color("windowSubTextFg"),
        );
    }
}

pub(super) fn avatar(ui: &mut egui::Ui, app: &RAyugramApp, rect: Rect, name: &str, id: i64) {
    peer_avatar(ui, app, rect, name, id, None);
}

fn peer_avatar(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    rect: Rect,
    name: &str,
    id: i64,
    name_color: Option<crate::model::PeerNameColor>,
) {
    if !app.ayu.streamer_mode {
        app.request_avatar(id);
    }
    widgets::peer_avatar(
        ui,
        rect,
        (!app.ayu.streamer_mode)
            .then(|| app.avatar_for(id))
            .flatten(),
        app.display_text(name),
        id,
        name_color.filter(|_| !app.ayu.streamer_mode),
    );
}

pub(super) fn link_button(
    ui: &mut egui::Ui,
    width: f32,
    label: &str,
    masks: [&[u8]; 3],
    key: &'static str,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 36.), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let over = response.hovered() || response.is_pointer_button_down_on();
    let bg = color(if over { "activeButtonBgOver" } else { "activeButtonBg" });
    let fg = color(if over { "activeButtonFgOver" } else { "activeButtonFg" });
    ui.painter().rect_filled(rect, 6., bg);
    let text = ui.painter().layout_no_wrap(label.into(), semibold(13.), fg);
    // inviteLinkCopy / Share: 32px mask, iconPosition(-1, 2).
    let left = rect.left() + ((width - text.size().x - 33.) / 2.).floor();
    let texture = assets::load_adaptive_mask(ui.ctx(), key, masks);
    let icon = Rect::from_min_size(egui::pos2(left, rect.top() + 2.), Vec2::splat(32.));
    let painter = ui.painter_at(rect);
    paint_icon(&painter, &texture, icon, fg);
    let at = egui::pos2(left + 33., rect.center().y - text.size().y / 2.);
    painter.galley(at, text, fg);
    response.clicked()
}

fn request(edit: Edit) -> Action {
    Action::Request(Request::Group(edit))
}

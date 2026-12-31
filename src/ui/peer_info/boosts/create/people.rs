//! AwardMembersListController / MyChannelsListController. Draft selection
//! lives here until the picker is accepted, including during a remote search.
use super::*;
use crate::ui::{appearance::elided_text, multi_select::Selection};
use boosts::{Matches, Search};
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};
pub(super) struct Picker {
    pub(super) users: bool,
    chosen: Vec<Choice>,
    chips: Selection,
    focus: bool,
    query: String,
    rows: Vec<Choice>,
    seen: HashSet<i64>,
    local: Option<HashMap<i64, grammers_session::types::PeerRef>>,
    next: Option<i32>,
    debounce: Option<Instant>,
    confirm: Option<Choice>,
    error: Option<String>,
    active: Option<usize>,
}
impl Picker {
    pub(super) fn new(users: bool, chosen: &[Choice]) -> Self {
        Self {
            users,
            chosen: chosen.to_vec(),
            chips: Default::default(),
            focus: true,
            query: String::new(),
            rows: vec![],
            seen: HashSet::new(),
            local: None,
            next: Some(0),
            debounce: None,
            confirm: None,
            error: None,
            active: None,
        }
    }
    fn input(&self) -> String {
        self.query.trim().trim_start_matches('@').trim().to_string()
    }
    fn reset(&mut self) {
        self.rows.clear();
        self.seen.clear();
        self.local = None;
        self.active = None;
        self.next = Some(0);
        self.error = None;
        self.debounce =
            (!self.input().is_empty()).then(|| Instant::now() + Duration::from_millis(200));
    }
    fn append(&mut self, c: Choice) {
        if self.seen.insert(c.id()) {
            self.rows.push(c);
        }
    }
    pub(super) fn receive(&mut self, search: &Search, res: Result<Page, String>) {
        if self.users != search.users
            || self.input() != search.query
            || self.next != Some(search.offset)
        {
            return;
        }
        match res {
            Ok(Page::Boosts(Reply::Choices(Matches {
                choices,
                next,
                broadcasts,
            }))) => {
                for choice in choices {
                    self.append(choice);
                }
                if !self.users && search.query.is_empty() {
                    for choice in self.chosen.clone() {
                        self.append(choice);
                    }
                    self.local = Some(broadcasts);
                }
                self.next = next.filter(|&n| n > search.offset);
            }
            res => {
                self.error = Some(
                    res.err()
                        .unwrap_or_else(|| "Не удалось загрузить список".into()),
                )
            }
        }
    }
    fn local_channels(&mut self, app: &App, chat: i64) {
        let Some(map) = self.local.take() else {
            return;
        };
        for c in &app.chats {
            if c.id == chat || !c.broadcast {
                continue;
            }
            if let Some(&reference) = map.get(&c.id) {
                self.append(Choice {
                    reference,
                    title: c.title.clone(),
                    group: false,
                    flags: c.into(),
                    username: c.username.clone(),
                    members: c.members_count,
                    presence: None,
                });
            }
        }
    }
    fn toggle(&mut self, app: &mut App, row: Choice, max: usize) {
        if let Some(i) = self.chosen.iter().position(|c| c.id() == row.id()) {
            self.chosen.remove(i);
        } else if self.chosen.len() >= max {
            let warning = if self.users {
                counted(
                    "lng_giveaway_maximum_users_error",
                    max,
                    ["Можно выбрать до {count} подписчиков."; 3],
                )
            } else {
                counted(
                    "lng_giveaway_maximum_channels_error",
                    max,
                    ["Можно выбрать до {count} групп и каналов."; 3],
                )
            };
            app.peer_info.contact_notice = Some((Instant::now(), warning));
            return;
        } else if row.is_private() {
            self.confirm = Some(row);
            return;
        } else {
            self.chosen.push(row);
        }
        self.after_toggle();
    }
    fn after_toggle(&mut self) {
        if !self.query.is_empty() {
            self.query.clear();
            self.reset();
        }
        self.focus = true;
    }
    fn ask(&mut self, root: &egui::Ui) {
        let modal=join::dialog(root,"giveaway-private-peer").show(root.ctx(),|ui|{
            let r=item_of(ui,320.,176.);
            join::heading(ui,r,tr("lng_giveaway_channels_confirm_title","Частный канал"));
            join::wrap(ui,r.min+vec2(24.,49.),tr("lng_giveaway_channels_confirm_about","Вы точно хотите добавить частный канал? На него можно подписаться только по ссылке-приглашению."),14.,272.,22.);
            join::footer(ui,r,tr("lng_filters_recommended_add","Добавить"),true)
        });
        if modal.inner.1 || modal.should_close() {
            self.confirm = None;
            self.focus = true;
        } else if modal.inner.0
            && let Some(c) = self.confirm.take()
        {
            self.chosen.push(c);
            self.after_toggle();
        }
    }
    pub(super) fn show(
        &mut self,
        root: &egui::Ui,
        app: &mut App,
        chat: i64,
        max: usize,
        pending: bool,
    ) -> (Event, Option<Option<Vec<Choice>>>) {
        if self.confirm.is_some() {
            self.ask(root);
            return (Event::Stay, None);
        }
        self.local_channels(app, chat);
        let size = self.chips.list_size(root, || 492.);
        let mut select = None;
        let mut done = None;
        let mut more = false;
        let popup = egui::Popup::is_any_open(root.ctx());
        let modal = join::dialog(
            root,
            if self.users {
                "giveaway-recipients"
            } else {
                "giveaway-channels"
            },
        )
        .show(root.ctx(), |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let r = item_of(ui, size.x, size.y);
            join::heading(
                ui,
                r,
                if self.users {
                    tr("lng_giveaway_award_option", "Подарить Premium")
                } else {
                    tr("lng_giveaway_channels_add", "Добавить группу или канал")
                },
            );
            let chips: Vec<_> = self
                .chosen
                .iter()
                .map(|c| (c.id(), c.title.as_str(), false))
                .collect();
            let (h, remove, changed) = self.chips.show(
                ui,
                app,
                r.translate(vec2(0., 48.)),
                &chips,
                &mut self.query,
                &mut self.focus,
            );
            if let Some(i) = remove {
                self.chosen.remove(i);
            }
            let view = Rect::from_min_max(r.min + vec2(0., 48. + h), r.max - vec2(0., 54.));
            let mut body = ui.new_child(egui::UiBuilder::new().max_rect(view));
            body.shrink_clip_rect(view);
            if changed {
                self.reset();
                scroll::reset(&body, "people");
            }
            let mut movement = false;
            if !popup {
                for (key, dir) in [(egui::Key::ArrowDown, 1isize), (egui::Key::ArrowUp, -1)] {
                    if !self.rows.is_empty()
                        && ui.input_mut(|s| s.consume_key(egui::Modifiers::NONE, key))
                    {
                        self.active = Some(
                            self.active
                                .map_or(0, |i| i.saturating_add_signed(dir))
                                .min(self.rows.len() - 1),
                        );
                        movement = true;
                    }
                }
                if ui.input_mut(|s| s.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
                    select = self
                        .active
                        .or_else(|| (!self.query.is_empty() && !self.rows.is_empty()).then_some(0));
                    self.focus = true;
                }
            }
            if ui.input(|s| s.pointer.delta() != Vec2::ZERO) {
                self.active = None;
            }
            let out = scroll::vertical(&body, "people", false)
                .auto_shrink([false, false])
                .show(&mut body, |ui| {
                    ui.add_space(10.);
                    if self.users && self.query.trim().is_empty() {
                        let r = item(ui, 34.);
                        if list::row_hit(ui, r, "random").clicked() {
                            done = Some(Some(vec![]));
                        }
                        list::label(
                            ui,
                            r.left_center() + vec2(22., 0.),
                            tr("lng_giveaway_random_button", "Случайный выбор"),
                            FontId::proportional(14.),
                            color("windowActiveTextFg"),
                        );
                        ui.add_space(16.);
                    }
                    let start = ui.cursor().top();
                    let total = self.rows.len();
                    let clip = ui.clip_rect();
                    let first = (((clip.top() - start) / 56.).floor() as usize).min(total);
                    let last =
                        (((clip.bottom() - start) / 56.).ceil() as usize).clamp(first, total);
                    if movement && let Some(i) = self.active {
                        ui.scroll_to_rect(
                            Rect::from_min_size(
                                ui.cursor().min + vec2(0., 56. * i as f32),
                                vec2(view.width(), 56.),
                            ),
                            None,
                        );
                    }
                    ui.add_space(first as f32 * 56.);
                    for i in first..last {
                        let c = &self.rows[i];
                        let r = item(ui, 56.);
                        if self.active == Some(i) {
                            ui.painter().rect_filled(r, 0., color("windowBgOver"));
                        }
                        if list::row_hit(ui, r, ("giveaway-member", c.id())).clicked() {
                            select = Some(i);
                        }
                        let chosen = self.chosen.iter().any(|s| s.id() == c.id());
                        let (status, online) = status(c);
                        peer_row(
                            ui,
                            app,
                            r.shrink2(vec2(16., 0.)),
                            c.id(),
                            &c.title,
                            &status,
                            online,
                            c.flags,
                            chosen,
                        );
                    }
                    ui.add_space((total - last) as f32 * 56.);
                    if let Some(err) = self.error.clone() {
                        ui.vertical_centered(|ui| {
                            ui.add_space(16.);
                            ui.label(err);
                            ui.add_space(8.);
                            if ui.link("Повторить").clicked() {
                                self.error = None;
                            }
                        });
                    } else if self.next.is_some() {
                        more = last.saturating_add(8) >= total;
                        if more {
                            let r = item(ui, 48.);
                            egui::Spinner::new()
                                .paint_at(ui, Rect::from_center_size(r.center(), Vec2::splat(22.)));
                        }
                    } else if self.rows.is_empty() {
                        let r = item(ui, 90.);
                        ui.painter().text(
                            r.center(),
                            Align2::CENTER_CENTER,
                            tr("lng_search_no_results", "Нет результатов"),
                            FontId::proportional(14.),
                            color("windowSubTextFg"),
                        );
                    }
                    ui.add_space(10.);
                });
            scroll::overlay(&body, &out, scroll::Kind::Dialogs);
            let (save, cancel) = join::footer(ui, r, tr("lng_settings_save", "Сохранить"), true);
            if cancel {
                done = Some(None);
            }
            if save {
                done = Some(Some(self.chosen.clone()));
            }
        });
        if !popup && modal.should_close() {
            done = Some(None);
        }
        if done.is_some() {
            return (Event::Stay, done);
        }
        if let Some(row) = select.and_then(|i| self.rows.get(i)).cloned() {
            self.toggle(app, row, max);
        }
        let mut event = Event::Stay;
        if !pending
            && more
            && let Some(offset) = self.next
        {
            if let Some(wait) = self
                .debounce
                .and_then(|t| t.checked_duration_since(Instant::now()))
            {
                root.ctx().request_repaint_after(wait);
            } else {
                event = Event::Fetch(Query::Choices(Search {
                    users: self.users,
                    query: self.input(),
                    offset,
                }));
            }
        }
        (event, None)
    }
}

pub(super) fn status(c: &Choice) -> (String, bool) {
    if let Some(p) = &c.presence {
        return crate::telegram::profile::presence_text(p, Local::now()).unwrap_or_default();
    }
    let n = c.members.unwrap_or(1).max(1);
    let text = if c.group {
        crate::ui::chats::members_label(n)
    } else {
        counted(
            "lng_chat_status_subscribers",
            n as usize,
            [
                "{count} подписчик",
                "{count} подписчика",
                "{count} подписчиков",
            ],
        )
    };
    (text, false)
}

pub(super) fn peer_row(
    ui: &mut egui::Ui,
    app: &App,
    r: Rect,
    id: i64,
    title: &str,
    status: &str,
    online: bool,
    flags: crate::telegram::PeerFlags,
    checked: bool,
) {
    let accent = color("windowActiveTextFg");
    let center = r.left_center() + vec2(21., 0.);
    let t = ui.ctx().animate_bool_with_time(
        ui.scope_id().with(("giveaway-selected", id)),
        checked,
        crate::ui::power::interface_duration(ui.ctx(), 0.15),
    );
    let photo = Rect::from_center_size(center, Vec2::splat(42. - 6. * t));
    let image = if app.ayu.streamer_mode {
        None
    } else {
        app.request_avatar(id);
        app.avatar_for(id)
    };
    if let Some(tex) = image
        && flags.direct_messages
        && !app.ayu.single_corner_radius
    {
        crate::ui::avatar::paint_monoforum(ui.painter(), tex, photo);
    } else {
        widgets::avatar(ui, photo, image, app.display_text(title), id);
    }
    if t > 0. {
        ui.painter().circle_stroke(center, 20., (2. * t, accent));
        let p = center + vec2(13., 13.);
        ui.painter().circle_filled(p, 10. * t, color("windowBg"));
        ui.painter().circle_filled(p, 9. * t, accent);
        assets::paint_icon(
            ui.painter(),
            &controls::check_icon(ui),
            Rect::from_center_size(p, vec2(12., 9.) * t),
            color("activeButtonFg").gamma_multiply(t),
        );
    }
    let pos = r.left_center() + vec2(58., -10.);
    let width = (r.width() - 58.).max(0.);
    crate::ui::peer_list_badges::Badges::for_peer(app, id, None, Some(flags)).paint(
        ui,
        app,
        title,
        Rect::from_min_size(pos - vec2(0., 9.), vec2(width, 18.)),
        if checked { accent } else { color("windowFg") },
        ui.rect_contains_pointer(r),
    );
    let fg = if online {
        accent
    } else {
        color("windowSubTextFg")
    };
    let font = FontId::proportional(13.);
    let label = elided_text(ui, status, font.clone(), fg, width).0;
    list::label(ui, pos + vec2(0., 21.), label, font, fg);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn query_discards_stale_responses_and_repeated_rows() {
        let mut picker = Picker::new(true, &[]);
        picker.query = "  @artist ".into();
        picker.reset();
        let mut search = Search {
            users: true,
            query: "art".into(),
            offset: 0,
        };
        picker.receive(&search, Err("late error".into()));
        assert_eq!(picker.error, None);
        search.query = "artist".into();
        let item = Choice {
            reference: boosts::sample_peer(15),
            title: "artist".into(),
            username: Some("artist".into()),
            flags: Default::default(),
            group: false,
            presence: None,
            members: None,
        };
        let result = || {
            Ok(Page::Boosts(Reply::Choices(Matches {
                choices: vec![item.clone(), item.clone()],
                next: Some(1),
                broadcasts: Default::default(),
            })))
        };
        picker.receive(&search, result());
        assert_eq!(picker.rows.len(), 1);
        assert_eq!(picker.next, Some(1));
        picker.receive(&search, Err("late page".into()));
        assert!(picker.error.is_none());
        search.offset = 1;
        search.users = false;
        picker.receive(&search, result());
        assert_eq!(picker.next, Some(1));
        search.users = true;
        picker.receive(&search, result());
        assert_eq!(picker.rows.len(), 1);
        assert!(picker.next.is_none());
    }
}

use super::*;
use crate::ui::channel_settings::{group::permissions::arrow, modal_footer_button};

type Label = (u32, &'static str);
struct Group {
    name: &'static str,
    items: Vec<Label>,
}
fn groups(bc: bool) -> [Group; 3] {
    use log::*;
    let subscribers = Group {
        name: if bc {
            tr(
                "lng_admin_log_filter_actions_subscriber_section",
                "Подписчики и админы",
            )
        } else {
            tr(
                "lng_admin_log_filter_actions_member_section",
                "Участники и админы",
            )
        },
        items: vec![
            (
                ADMIN,
                tr("lng_admin_log_filter_admins_new", "Права администраторов"),
            ),
            (
                TAGS,
                tr("lng_admin_log_filter_edit_rank", "Изменение тегов"),
            ),
            (
                RESTRICTIONS,
                tr("lng_admin_log_filter_restrictions", "Новые ограничения"),
            ),
            (
                JOIN,
                if bc {
                    tr("lng_admin_log_filter_subscribers_new", "Новые подписчики")
                } else {
                    tr("lng_admin_log_filter_members_new", "Новые участники")
                },
            ),
            (
                LEAVE,
                if bc {
                    tr(
                        "lng_admin_log_filter_subscribers_removed",
                        "Покинувшие канал",
                    )
                } else {
                    tr("lng_admin_log_filter_members_removed", "Покинувшие группу")
                },
            ),
        ],
    };
    let mut settings = Group {
        name: if bc {
            tr(
                "lng_admin_log_filter_actions_channel_settings_section",
                "Настройки канала",
            )
        } else {
            tr(
                "lng_admin_log_filter_actions_settings_section",
                "Настройки группы",
            )
        },
        items: vec![
            (
                INFO,
                if bc {
                    tr("lng_admin_log_filter_info_channel", "Информация о канале")
                } else {
                    tr("lng_admin_log_filter_info_group", "Информация о группе")
                },
            ),
            (
                INVITES,
                tr(
                    "lng_admin_log_filter_invite_links",
                    "Пригласительные ссылки",
                ),
            ),
            (
                CALLS,
                if bc {
                    tr("lng_admin_log_filter_voice_chats_channel", "Трансляция")
                } else {
                    tr("lng_admin_log_filter_voice_chats", "Видеочаты")
                },
            ),
            (
                EXTEND,
                tr("lng_admin_log_filter_sub_extend", "Продление подписки"),
            ),
        ],
    };
    let mut messages = Group {
        name: tr("lng_admin_log_filter_actions_messages_section", "Сообщения"),
        items: vec![
            (
                DELETED,
                tr(
                    "lng_admin_log_filter_messages_deleted",
                    "Удалённые сообщения",
                ),
            ),
            (
                EDITED,
                tr(
                    "lng_admin_log_filter_messages_edited",
                    "Изменённые сообщения",
                ),
            ),
        ],
    };
    if !bc {
        settings
            .items
            .push((TOPICS, tr("lng_admin_log_filter_topics", "Темы")));
        messages.items.push((
            PINS,
            tr(
                "lng_admin_log_filter_messages_pinned",
                "Закреплённые сообщения",
            ),
        ));
    }
    [subscribers, settings, messages]
}

#[derive(Default)]
pub(super) struct Draft {
    bits: u32,
    expanded: [bool; 3],
    selected: HashSet<i64>,
}
impl Draft {
    fn new(broadcast: bool, current: &Filter, admins: &[AdminRow]) -> Self {
        Self {
            bits: current.selected.unwrap_or_else(|| log::flags(broadcast)),
            selected: admins
                .iter()
                .filter(|p| {
                    current
                        .admins
                        .as_ref()
                        .is_none_or(|list| p.reference.is_some_and(|user| list.contains(&user)))
                })
                .map(|p| p.id)
                .collect(),
            ..Default::default()
        }
    }
    fn result(&self, broadcast: bool, admins: &[AdminRow]) -> Filter {
        // Applying the dialog explicitly selects the visible actions. The
        // initial, unfiltered view can include actions with no checkbox.
        Filter {
            selected: Some(self.bits & log::flags(broadcast)),
            admins: (self.selected.len() != admins.len()).then(|| {
                admins
                    .iter()
                    .filter(|u| self.selected.contains(&u.id))
                    .filter_map(|u| u.reference)
                    .collect()
            }),
        }
    }
    fn height(&self, groups: &[Group; 3], count: usize) -> f32 {
        let extra: usize = groups
            .iter()
            .zip(self.expanded)
            .filter(|(_, open)| *open)
            .map(|(g, _)| g.items.len())
            .sum();
        232. + 38. * extra as f32 + 42. * count as f32
    }
    fn show(&mut self, ui: &mut egui::Ui, app: &App, admins: &[AdminRow], groups: &[Group; 3]) {
        let id = ui.scope_id();
        heading(
            ui,
            35.,
            tr(
                "lng_admin_log_filter_actions_type_subtitle",
                "Выбрать виды действий",
            ),
        );
        for (index, group) in groups.iter().enumerate() {
            let v = id.with(index);
            let area = row(ui, 36.);
            let split = area.right() - 71.;
            let title = hit(
                ui,
                Rect::from_min_max(area.min, pos2(split, area.bottom())),
                v,
            );
            if title.clicked() {
                self.expanded[index] = !self.expanded[index];
            }
            let mask = group.items.iter().fold(0, |m, item| m | item.0);
            let toggle = hit(
                ui,
                Rect::from_min_max(pos2(split, area.top()), area.max),
                v.with("switch"),
            );
            if toggle.clicked() {
                if self.bits & mask != 0 {
                    self.bits &= !mask;
                } else {
                    self.bits |= mask;
                }
            }
            let count = group
                .items
                .iter()
                .filter(|(flag, _)| self.bits & flag != 0)
                .count();
            let caption = ui.painter().text(
                area.left_center() + vec2(22., 0.),
                Align2::LEFT_CENTER,
                group.name,
                FontId::proportional(13.),
                color("windowFg"),
            );
            let counter = ui.painter().text(
                caption.right_center() + vec2(6., 0.),
                Align2::LEFT_CENTER,
                format!("{count}/{}", group.items.len()),
                semibold(13.),
                color("windowBoldFg"),
            );
            arrow(
                ui,
                v.with("arrow"),
                counter.right_center() + vec2(15., 0.),
                self.expanded[index],
            );
            ui.painter().vline(
                split,
                area.top() + 9. ..=area.bottom() - 9.,
                egui::Stroke::new(1., color("boxDividerBg")),
            );
            controls::paint_toggle(
                ui,
                toggle.id,
                Rect::from_center_size(area.right_center() - vec2(36., 0.), vec2(32., 18.)),
                count > 0,
                color("windowBgActive"),
                color(if toggle.hovered() {
                    "menuIconFgOver"
                } else {
                    "menuIconFg"
                }),
            );
            if self.expanded[index] {
                for &(flag, label) in &group.items {
                    let r = row(ui, 38.);
                    let h = hit(ui, r, v.with(flag));
                    if h.clicked() {
                        self.bits ^= flag;
                    }
                    checkbox(ui, &h, 22., self.bits & flag != 0, label);
                }
            }
        }
        ui.add_space(6.);
        let divider = row(ui, 8.);
        ui.painter().rect_filled(divider, 0., color("boxDividerBg"));
        heading(
            ui,
            40.,
            tr(
                "lng_admin_log_filter_actions_admins_subtitle",
                "Выбрать администраторов",
            ),
        );
        let master = row(ui, 35.);
        let all = hit(ui, master, id.with("all"));
        if all.clicked() {
            if self.selected.len() == admins.len() {
                self.selected.clear();
            } else {
                self.selected.extend(admins.iter().map(|p| p.id));
            }
        }
        checkbox(
            ui,
            &all,
            24.,
            self.selected.len() == admins.len(),
            tr(
                "lng_admin_log_filter_actions_admins_section",
                "Действия всех админов",
            ),
        );
        // skipSingle=true disables the single-peer shortcut, it does not
        // hide the last administrator (ui/widgets/expandable_peer_list.cpp).
        for user in admins {
            let r = row(ui, 42.);
            if !ui.is_rect_visible(r) {
                continue;
            }
            let h = hit(ui, r, id.with(("admin", user.id)));
            if h.clicked() && !self.selected.remove(&user.id) {
                self.selected.insert(user.id);
            }
            if !app.ayu.streamer_mode {
                app.request_avatar(user.id);
            }
            let title = app.display_text(&user.title);
            widgets::avatar(
                ui,
                Rect::from_center_size(r.left_center() + vec2(75., 0.), Vec2::splat(34.)),
                (!app.ayu.streamer_mode)
                    .then(|| app.avatar_for(user.id))
                    .flatten(),
                title,
                user.id,
            );
            checkbox(ui, &h, 104., self.selected.contains(&user.id), title);
        }
    }
}
fn row(ui: &mut egui::Ui, h: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover())
        .0
}
fn heading(ui: &mut egui::Ui, h: f32, label: &str) {
    let r = row(ui, h);
    ui.painter().text(
        r.left_center() + vec2(22., 0.),
        Align2::LEFT_CENTER,
        label,
        semibold(14.),
        color("windowActiveTextFg"),
    );
}
fn hit(ui: &egui::Ui, r: Rect, id: Id) -> egui::Response {
    let response = ui
        .interact(r, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if response.hovered() || response.is_pointer_button_down_on() {
        ui.painter().rect_filled(r, 0., color("windowBgOver"));
    }
    response
}
fn checkbox(ui: &egui::Ui, h: &egui::Response, x: f32, checked: bool, label: &str) {
    let rect = Rect::from_center_size(h.rect.left_center() + vec2(x + 11., 0.), Vec2::splat(22.));
    controls::check_with_id(ui, h.id, rect, checked, h.hovered());
    let mut job = egui::text::LayoutJob::simple_singleline(
        label.to_owned(),
        FontId::proportional(14.),
        color("windowFg"),
    );
    job.wrap.max_rows = 1;
    job.wrap.max_width = (h.rect.width() - x - 52.).max(20.);
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(
        h.rect.left_center() + vec2(x + 35., -galley.size().y / 2.),
        galley,
        color("windowFg"),
    );
}

impl Screen {
    pub(in crate::ui::channel_tools) fn dialog(&mut self, root: &egui::Ui, app: &mut App) {
        if self.confirming_sender() {
            self.confirm_sender(root, app);
            return;
        }
        if self.headers.info.is_some() {
            self.tag_info(root, app);
            return;
        }
        if !self.help && !self.show_filter {
            return;
        }
        let screen = crate::ui::window::body_rect(root);
        let w = (screen.width() - 20.).clamp(240., 320.);
        let labels = groups(self.broadcast);
        let ready = self.roster_pending.is_none() && self.roster_error.is_none();
        let info = if self.broadcast {
            tr(
                "lng_admin_log_about_text_channel",
                "Это список всех служебных действий, совершённых администраторами канала за последние 48 часов.",
            )
        } else {
            tr(
                "lng_admin_log_about_text",
                "Это список всех служебных действий, совершённых участниками и администраторами группы за последние 48 часов.",
            )
        };
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = w - 48.;
        job.append(
            self.roster_error
                .as_deref()
                .filter(|_| !self.help)
                .unwrap_or(info),
            0.,
            egui::TextFormat {
                font_id: FontId::proportional(14.),
                line_height: Some(22.),
                color: color("boxTextFg"),
                ..Default::default()
            },
        );
        let text = root.painter().layout_job(job);
        let body = if self.help || !ready {
            text.size().y + 30.
        } else {
            let draft = self
                .draft
                .get_or_insert_with(|| Draft::new(self.broadcast, &self.filter, &self.roster));
            48. + draft.height(&labels, self.roster.len())
        };
        let body = body.min((screen.height() - 76.).max(68.));
        let id = Id::unique(("recent-dialog", self.chat, self.help));
        let mut close = false;
        let mut save = false;
        let mut retry = false;
        let response = egui::Modal::new(id)
            .area(
                egui::Modal::default_area(id)
                    .constrain_to(screen)
                    .default_size(vec2(w, body + 54.))
                    .anchor(Align2::CENTER_CENTER, Vec2::ZERO),
            )
            .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
            .backdrop_color(color("layerBg"))
            .show(root.ctx(), |ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                if self.help || !ready {
                    let r = row(ui, body);
                    if self.help || self.roster_error.is_some() {
                        ui.painter()
                            .galley(r.min + vec2(24., 17.), text, color("boxTextFg"));
                    } else {
                        ui.put(
                            Rect::from_center_size(r.center(), Vec2::splat(24.)),
                            egui::Spinner::new(),
                        );
                    }
                } else if let Some(draft) = &mut self.draft {
                    let title = row(ui, 48.);
                    ui.painter().text(
                        title.left_center() + vec2(24., 0.),
                        Align2::LEFT_CENTER,
                        "Недавние действия",
                        semibold(16.),
                        color("boxTitleFg"),
                    );
                    egui::ScrollArea::vertical()
                        .id_salt(id)
                        .max_height(body - 48.)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(w);
                            draft.show(ui, app, &self.roster, &labels);
                        });
                }
                let foot = row(ui, 54.);
                let mut right = foot.right() - 10.;
                if self.help {
                    close = modal_footer_button(ui, foot, right, "ОК", true).0;
                } else {
                    if ready {
                        (save, right) = modal_footer_button(ui, foot, right, "Сохранить", true);
                    } else if self.roster_error.is_some() {
                        (retry, right) = modal_footer_button(ui, foot, right, "Повторить", true);
                    }
                    close = modal_footer_button(ui, foot, right, "Отмена", true).0;
                }
            });
        if save && let Some(draft) = self.draft.take() {
            let selected = draft.result(self.broadcast, &self.roster);
            if selected != self.filter {
                self.filter = selected;
                self.reset();
            }
            self.show_filter = false;
        } else if close || response.should_close() {
            self.back();
        } else if retry {
            self.roster.clear();
            self.load_admins(app, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_filter_rows_match_channel_and_megagroup_masks() {
        for (bc, counts) in [(false, [5, 5, 3]), (true, [5, 4, 2])] {
            let groups = groups(bc);
            assert_eq!(groups.each_ref().map(|g| g.items.len()), counts);
            let mut mask = 0;
            for (bit, _) in groups.iter().flat_map(|g| g.items.iter()) {
                assert_eq!(mask & bit, 0);
                mask |= bit;
            }
            assert_eq!(mask, log::flags(bc));
            let mut draft = Draft::new(bc, &Filter::default(), &[]);
            assert_eq!(draft.result(bc, &[]).selected, Some(mask));
            assert_eq!(draft.result(bc, &[]).admins, None);
            draft.bits &= !log::RESTRICTIONS;
            assert_eq!(
                draft.result(bc, &[]).selected,
                Some(mask & !log::RESTRICTIONS)
            );
        }
    }
}

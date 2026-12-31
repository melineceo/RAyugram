use super::*;
use crate::telegram::peer_info::bot::can_toggle;
use grammers_tl_types::types::Username;

#[derive(Default)]
pub(super) struct Links {
    pub names: Vec<Username>,
    original: Vec<String>,
    fragment: bool,
    pub closing: bool,
    pub toggle: Option<(String, bool)>,
    copied: Option<Instant>,
}

impl Links {
    pub fn update(&mut self, names: Vec<Username>, fragment: bool) {
        self.names = names;
        self.fragment = fragment;
        self.original = self.active();
        self.toggle = None;
    }
    fn active(&self) -> Vec<String> {
        self.names
            .iter()
            .filter(|n| n.active)
            .map(|n| n.username.clone())
            .collect()
    }

    pub fn save(&mut self, closing: bool) -> Option<Work> {
        let order = self.active();
        let toggle = if closing { None } else { self.toggle.take() };
        if toggle.is_none() && self.original == order {
            return None;
        }
        self.closing = closing;
        Some(Work::SaveLinks {
            previous: self.original.clone(),
            order,
            toggle,
        })
    }
}

pub(super) fn show(ui: &mut egui::Ui, s: &mut State) {
    let data = &mut s.links;
    let name = data
        .names
        .iter()
        .find(|n| n.editable)
        .map(|n| n.username.as_str())
        .unwrap_or_default();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 81.), Sense::hover());
    let p = ui.painter_at(r.shrink2(vec2(24., 0.)));
    p.text(
        r.min + vec2(24., 19.),
        Align2::LEFT_CENTER,
        "@username",
        FontId::proportional(13.),
        color("windowSubTextFg"),
    );
    p.text(
        r.min + vec2(26., 39.),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(14.),
        color("windowFg"),
    );
    p.hline(
        r.x_range(),
        r.top() + 56.,
        Stroke::new(1., color("boxDividerBg")),
    );
    if data.fragment {
        let url = "https://fragment.com/";
        if crate::ui::appearance::divider_link(
            ui,
            "Вы не можете изменить эту ссылку. Больше имён пользователя можно приобрести на платформе ",
            "Fragment",
            ".",
            Some(url),
        ) {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
    }
    if data.names.len() <= 1 && data.names.iter().all(|n| n.editable) {
        return;
    }
    if let Some(Click::Toggle(username, show)) = rows(ui, &mut data.names, &mut data.copied, false)
    {
        data.toggle = Some((username, show));
        s.dialog = Some(Dialog::ConfirmLink);
    }
}

pub(in crate::ui) fn error(reason: &str) -> String {
    if reason.contains("USERNAMES_ACTIVE_TOO_MUCH") {
        crate::telegram::settings_security::labels::counted(
            "lng_usernames_activate_error",
            10,
            ["Нельзя использовать больше {count} ссылок одновременно."; 3],
        )
        .replace("**", "")
    } else {
        reason.to_owned()
    }
}

pub(in crate::ui) enum Click {
    Edit,
    Toggle(String, bool),
}

fn reorder_names(names: &mut Vec<Username>, from: usize, to: usize) {
    let count = names.iter().take_while(|n| n.active).count();
    if from < count && to < count && from != to {
        let row = names.remove(from);
        names.insert(to, row);
    }
}

pub(in crate::ui) fn rows(
    ui: &mut egui::Ui,
    names: &mut Vec<Username>,
    copied: &mut Option<Instant>,
    channel: bool,
) -> Option<Click> {
    subtitle(ui, tr("lng_channel_usernames_subtitle", "Порядок ссылок"));
    let mut action = None;
    let active = names.iter().take_while(|n| n.active).count();
    let mut reorder = None;
    for (i, n) in names.iter().enumerate() {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.), Sense::hover());
        let drag = i < active && active > 1;
        let mut row = r;
        if drag {
            let handle = Rect::from_center_size(r.right_center() - vec2(30., 0.), vec2(36., 44.));
            row.max.x = handle.left();
            let h = ui
                .interact(
                    handle,
                    ui.scope_id().with(("handle", &n.username)),
                    Sense::drag(),
                )
                .on_hover_cursor(egui::CursorIcon::Grab);
            mask(
                ui,
                "bot-links-reorder",
                resource!("stickers_reorder"),
                handle.center(),
                24.,
                color("dialogsMenuIconFg"),
            );
            if h.dragged_by(egui::PointerButton::Primary)
                && let Some(pos) = h.interact_pointer_pos()
            {
                let to = (i as f32 + (pos.y - r.center().y) / 52.)
                    .round()
                    .clamp(0., (active - 1) as f32) as usize;
                reorder = Some((i, to));
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                ui.scroll_to_rect(r, None);
            }
        }
        let response = ui
            .interact(
                row,
                ui.scope_id().with(("username", &n.username)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let over = response.hovered()
            || response.is_pointer_button_down_on()
            || response.context_menu_opened();
        if over {
            ui.painter().rect_filled(row, 0., color("windowBgOver"));
        }
        let center = r.left_center() + vec2(31., 0.);
        let accent = color(if n.active {
            "contactsStatusFgOnline"
        } else if over {
            "contactsStatusFgOver"
        } else {
            "contactsStatusFg"
        });
        ui.painter().circle_filled(
            center,
            15.,
            if n.active {
                color("msgFile1Bg")
            } else {
                color("windowSubTextFg")
            },
        );
        if n.active {
            mask(
                ui,
                "bot-link",
                resource!("info/edit/links_link"),
                center,
                20.,
                Color32::WHITE,
            )
        } else {
            mask(
                ui,
                "bot-link-inactive",
                resource!("info/edit/links_revoked"),
                center,
                20.,
                Color32::WHITE,
            )
        }
        let p = ui.painter_at(row);
        p.text(
            r.min + vec2(60., 15.),
            Align2::LEFT_CENTER,
            format!("@{}", n.username),
            crate::ui::theme::semibold(13.),
            color("windowBoldFg"),
        );
        p.text(
            r.min + vec2(60., 35.),
            Align2::LEFT_CENTER,
            if channel && n.editable {
                tr("lng_usernames_edit", "нажмите, чтобы изменить")
            } else if n.active {
                tr("lng_usernames_active", "активно")
            } else {
                tr("lng_usernames_non_active", "неактивно")
            },
            FontId::proportional(13.),
            accent,
        );
        if response.clicked() {
            if channel && n.editable {
                action = Some(Click::Edit);
            } else if can_toggle(names, n) {
                action = Some(Click::Toggle(n.username.clone(), !n.active));
            }
        }
        response.context_menu(|ui| {
            if menu_entry(
                ui,
                tr("lng_group_invite_context_copy", "Копировать"),
                "bot-copy",
                resource!("menu/copy"),
            ) {
                ui.ctx().copy_text(format!("https://t.me/{}", n.username));
                *copied = Some(Instant::now());
                ui.close();
            }
        });
    }
    if let Some((from, to)) = reorder {
        reorder_names(names, from, to)
    }
    ui.add_space(6.);
    group::hint(
        ui,
        if channel {
            tr(
                "lng_channel_usernames_description",
                "Перетаскивайте ссылки, чтобы изменить порядок их отображения на странице информации о канале.",
            )
        } else {
            tr(
                "lng_bot_usernames_description",
                "Перетаскивайте ссылки, чтобы изменить порядок их отображения на странице информации о боте.",
            )
        },
    );
    if copied.is_some_and(|t| t.elapsed() < Duration::from_millis(1500)) {
        ui.ctx().request_repaint_after(Duration::from_millis(100));
        show_notice(
            ui,
            copied.unwrap(),
            tr("lng_create_channel_link_copied", "Ссылка скопирована"),
        );
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inactive_links_cannot_be_moved_and_close_does_not_toggle() {
        let mut data = Links::default();
        data.update(
            ["a", "b", "c"]
                .into_iter()
                .map(|s| Username {
                    username: s.into(),
                    editable: s == "a",
                    active: s != "c",
                    expired: false,
                    deletable: false,
                })
                .collect(),
            true,
        );
        reorder_names(&mut data.names, 0, 2);
        reorder_names(&mut data.names, 2, 1);
        assert!(data.save(true).is_none());
        reorder_names(&mut data.names, 1, 0);
        data.toggle = Some(("b".into(), false));
        assert!(
            matches!(data.save(true),Some(Work::SaveLinks{previous,order,toggle:None}) if order==["b","a"] && previous==["a","b"])
        );
    }
}

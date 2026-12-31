//! EditFilterChatsListController: flags and explicit exceptions are separate.
use super::*;
use crate::ui::{assets, channel_tools::resource};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Hash, Eq, PartialEq)]
pub(in crate::ui) enum Item {
    Kind(usize),
    Chat(i64),
}

const TYPES: [(&str, &str, &str, [&[u8]; 3]); 10] = [
    (
        "Контакты",
        "historyPeer4UserpicBg",
        "historyPeer4UserpicBg2",
        resource!("folders/folders_type_contacts"),
    ),
    (
        "Не контакты",
        "historyPeer7UserpicBg",
        "historyPeer7UserpicBg2",
        resource!("folders/folders_type_noncontacts"),
    ),
    (
        "Группы",
        "historyPeer2UserpicBg",
        "historyPeer2UserpicBg2",
        resource!("folders/folders_type_groups"),
    ),
    (
        "Каналы",
        "historyPeer1UserpicBg",
        "historyPeer1UserpicBg2",
        resource!("folders/folders_type_channels"),
    ),
    (
        "Боты",
        "historyPeer6UserpicBg",
        "historyPeer6UserpicBg2",
        resource!("folders/folders_type_bots"),
    ),
    (
        "Без звука",
        "historyPeer6UserpicBg",
        "historyPeer6UserpicBg2",
        resource!("folders/folders_type_muted"),
    ),
    (
        "Прочитанные",
        "historyPeer7UserpicBg",
        "historyPeer7UserpicBg2",
        resource!("folders/folders_type_read"),
    ),
    (
        "Архивированные",
        "historyPeer4UserpicBg",
        "historyPeer4UserpicBg2",
        resource!("folders/folders_type_archived"),
    ),
    (
        "Новые чаты",
        "historyPeer5UserpicBg",
        "historyPeer5UserpicBg2",
        resource!("folders/folder_new_chats"),
    ),
    (
        "Существующие чаты",
        "historyPeer8UserpicBg",
        "historyPeer8UserpicBg2",
        resource!("folders/folder_existing_chats"),
    ),
];

fn types(d: &FolderEdit, mode: Membership) -> std::ops::Range<usize> {
    if editor::shared(d) {
        0..0
    } else if mode == Membership::Include {
        0..5
    } else {
        5..8
    }
}

pub(super) fn chosen(d: &FolderEdit, mode: Membership) -> Vec<Item> {
    let r = &d.rules;
    let flags = [
        r.contacts,
        r.non_contacts,
        r.groups,
        r.broadcasts,
        r.bots,
        r.exclude_muted,
        r.exclude_read,
        r.exclude_archived,
    ];
    types(d, mode)
        .filter(|&i| flags[i])
        .map(Item::Kind)
        .chain(d.ids(mode).into_iter().map(Item::Chat))
        .collect()
}

impl Item {
    pub(super) fn set(self, d: &mut FolderEdit, mode: Membership) {
        match self {
            Self::Chat(id) => d.change(id, mode),
            Self::Kind(i) => {
                let r = &mut d.rules;
                let field = [
                    &mut r.contacts,
                    &mut r.non_contacts,
                    &mut r.groups,
                    &mut r.broadcasts,
                    &mut r.bots,
                    &mut r.exclude_muted,
                    &mut r.exclude_read,
                    &mut r.exclude_archived,
                ];
                if let Some(field) = field.into_iter().nth(i) {
                    *field = mode != Membership::Automatic;
                }
            }
        }
    }
    pub(in crate::ui) fn name(self, app: &RAyugramApp) -> String {
        match self {
            Self::Chat(id) => title(app, id),
            Self::Kind(i) => TYPES[i].0.into(),
        }
    }
    pub(in crate::ui) fn paint(
        self,
        ui: &mut egui::Ui,
        app: &RAyugramApp,
        name: &str,
        c: Pos2,
        size: f32,
    ) {
        match self {
            Self::Chat(id) => avatar(ui, app, id, name, c, size),
            Self::Kind(i) => {
                let (name, top, bottom, masks) = TYPES[i];
                let mut mesh = egui::Mesh::default();
                for j in 0..40 {
                    let unit = egui::Vec2::angled(std::f32::consts::TAU * j as f32 / 40.);
                    let tint = color(top).lerp_to_gamma(color(bottom), unit.y * 0.5 + 0.5);
                    mesh.colored_vertex(c + unit * (size * 0.5), tint);
                    if j > 1 {
                        mesh.add_triangle(0, j - 1, j);
                    }
                }
                ui.painter().add(mesh);
                let image = assets::load_adaptive_mask(ui.ctx(), name, masks);
                paint_icon(
                    ui.painter(),
                    &image,
                    Rect::from_center_size(c, Vec2::splat(if i >= 8 { 24. } else { 36. })),
                    color("historyPeerUserpicFg"),
                );
            }
        }
    }
}

impl Item {
    pub(in crate::ui) fn preview(self, ui: &mut egui::Ui, app: &RAyugramApp, name: &str) -> bool {
        let item = self;
        let r = row(ui, 44., Sense::hover()).0;
        if !ui.is_rect_visible(r) {
            return false;
        }
        item.paint(ui, app, name, r.left_center() + vec2(30., 0.), 34.);
        paint_left_elided(
            ui,
            r,
            name,
            semibold(13.),
            color("windowFg"),
            r.left() + 59.,
            r.right() - 44.,
        );
        let center = r.right_center() - vec2(25., 0.);
        let hit = ui
            .interact(
                Rect::from_center_size(center, Vec2::splat(32.)),
                ui.scope_id().with(("remove", item)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        paint_icon(
            ui.painter(),
            &app.assets.search_clear,
            Rect::from_center_size(center, Vec2::splat(14.)),
            color(if hit.hovered() {
                "windowFg"
            } else {
                "windowSubTextFg"
            }),
        );
        hit.clicked()
    }
}

pub(super) fn checked(ui: &egui::Ui, c: Pos2, size: f32) {
    let ink = color("windowBgActive");
    ui.painter()
        .circle_stroke(c, size * 0.5 - 1., Stroke::new(2., ink));
    let tick = c + Vec2::splat(size * 0.5 - 8.);
    ui.painter().circle_filled(tick, 11., color("boxBg"));
    ui.painter().circle_filled(tick, 9., ink);
    paint_icon(
        ui.painter(),
        &crate::ui::controls::check_icon(ui),
        Rect::from_center_size(tick, Vec2::splat(12.)),
        Color32::WHITE,
    );
}

pub(super) struct Selection {
    pub mode: Membership,
    pub draft: FolderEdit,
    before: FolderEdit,
    list: ChatList,
}

pub(in crate::ui) struct ChatList {
    pub(in crate::ui) chips: Vec<Item>,
    pub(in crate::ui) query: String,
    focus: bool,
    cursor: Option<usize>,
}

impl Selection {
    pub(super) fn new(d: &FolderEdit, mode: Membership) -> Self {
        Self {
            mode,
            draft: d.clone(),
            before: d.clone(),
            list: ChatList::new(chosen(d, mode)),
        }
    }

    // PeerListBox uses the full list before filtering. Searching or adding
    // a chip must not move the dialog or the pointer's target.
    pub(super) fn height(&self, app: &RAyugramApp) -> f32 {
        let rows = app
            .chats
            .iter()
            .chain(&app.archived_chats)
            .filter(|c| !c.community)
            .take(27)
            .count();
        let flags = types(&self.before, self.mode).len();
        let top = if flags == 0 {
            0.
        } else {
            74. + flags as f32 * 44.
        };
        (top + rows as f32 * 56.).clamp(492., 3. * 492.) + 48. + 48. + 54.
    }

    fn count(&self) -> usize {
        self.list.count()
    }

    fn toggle(&mut self, item: Item, limit: usize) -> bool {
        if !self.list.toggle(item, limit) {
            return false;
        }
        if self.list.chips.contains(&item) {
            item.set(&mut self.draft, self.mode);
        } else {
            // A temporary selection should not erase the opposite exception or a pin.
            let original = match item {
                Item::Chat(id) if self.before.membership(id) != self.mode => {
                    self.before.membership(id)
                }
                _ => Membership::Automatic,
            };
            item.set(&mut self.draft, original);
        }
        true
    }

    fn limit(app: &RAyugramApp) -> usize {
        let (key, default) = if app.account.premium {
            ("dialog_filters_chats_limit_premium", 200)
        } else {
            ("dialog_filters_chats_limit_default", 100)
        };
        app.store_settings
            .premium
            .as_ref()
            .and_then(|p| p.limits.get(key))
            .copied()
            .unwrap_or(default)
            .max(0) as usize
    }

    // This belongs to the box's title bar, outside the scrolling body.
    pub(super) fn paint_count(&self, ui: &egui::Ui, app: &RAyugramApp, header: Rect, title: Rect) {
        ui.painter_at(header).text(
            title.right_center() + vec2(9., 1.),
            Align2::LEFT_CENTER,
            format!("{} / {}", self.count(), Self::limit(app)),
            FontId::proportional(13.),
            color("boxTitleAdditionalFg"),
        );
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut RAyugramApp,
        error: &mut Option<String>,
    ) {
        let limit = Self::limit(app);
        let flags: Vec<_> = types(&self.draft, self.mode).collect();
        if let Some(item) = self.list.show(ui, app, &flags, None)
            && !self.toggle(item, limit)
        {
            *error = Some(format!("Можно выбрать не более {limit} чатов."));
        }
    }
}

pub(in crate::ui) struct BusinessPeers<'a> {
    pub names: &'a HashMap<i64, String>,
    pub directory: &'a [crate::telegram::store_settings::Recipient],
}

impl ChatList {
    pub(in crate::ui) fn new(mut chips: Vec<Item>) -> Self {
        chips.sort_by_key(|i| matches!(i, Item::Kind(_)));
        Self {
            chips,
            query: String::new(),
            focus: true,
            cursor: None,
        }
    }

    pub(in crate::ui) fn count(&self) -> usize {
        self.chips
            .iter()
            .filter(|i| matches!(i, Item::Chat(_)))
            .count()
    }

    pub(in crate::ui) fn toggle(&mut self, item: Item, limit: usize) -> bool {
        if let Some(pos) = self.chips.iter().position(|i| *i == item) {
            self.chips.remove(pos);
        } else {
            if matches!(item, Item::Chat(_)) && self.count() >= limit {
                return false;
            }
            self.chips.push(item);
        }
        self.query.clear();
        self.cursor = None;
        self.focus = true;
        true
    }

    fn input(
        &mut self,
        ui: &mut egui::Ui,
        app: &RAyugramApp,
        business: Option<&BusinessPeers<'_>>,
    ) -> Option<Item> {
        let mut action = None;
        let mut next = vec2(8., 6.);
        let w = ui.available_width();
        let mut lines = Vec::new();
        for &item in &self.chips {
            let name = match item {
                Item::Chat(id) => business
                    .and_then(|b| b.names.get(&id))
                    .cloned()
                    .unwrap_or_else(|| item.name(app)),
                _ => item.name(app),
            };
            let width = (ui
                .painter()
                .layout_no_wrap(name.clone(), FontId::proportional(13.), Color32::WHITE)
                .size()
                .x
                + if business.is_some() { 49. } else { 51. })
            .min(w - 16.);
            if next.x + width > w - 8. {
                next.x = 8.;
                next.y += 36.;
            }
            lines.push((item, name, next, width));
            next.x += width + 8.;
        }
        if next.x + 60. > w {
            next.x = 8.;
            next.y += 36.;
        }
        let h = (next.y + 39.).min(117.);
        let output = egui::ScrollArea::vertical()
            .id_salt("chips")
            .stick_to_bottom(true)
            .auto_shrink([false, true])
            .max_height(h)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                let frame = row(ui, next.y + 39., Sense::hover()).0;
                if self.chips.is_empty() {
                    paint_icon(
                        ui.painter(),
                        &app.assets.search,
                        Rect::from_center_size(
                            frame.left_center() + vec2(26., 0.),
                            Vec2::splat(24.),
                        ),
                        color("windowSubTextFg"),
                    );
                    next.x = if business.is_some() { 46. } else { 48. };
                }
                for (item, name, offset, width) in lines {
                    let rect = Rect::from_min_size(frame.min + offset, vec2(width, 32.));
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    let b = ui
                        .interact(rect, ui.scope_id().with(("chip", item)), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    ui.painter().rect_filled(
                        rect,
                        16.,
                        color(if b.hovered() {
                            "windowBgOver"
                        } else {
                            "boxDividerBg"
                        }),
                    );
                    let c = rect.left_center() + vec2(16., 0.);
                    if b.hovered() {
                        ui.painter().circle_filled(c, 16., color("windowBgActive"));
                        paint_icon(
                            ui.painter(),
                            &app.assets.search_clear,
                            Rect::from_center_size(c, Vec2::splat(20.)),
                            Color32::WHITE,
                        );
                    } else {
                        item.paint(ui, app, &name, c, 32.)
                    }
                    paint_left_elided(
                        ui,
                        rect,
                        &name,
                        FontId::proportional(13.),
                        color("windowFg"),
                        rect.left() + 38.,
                        rect.right() - 7.,
                    );
                    if b.clicked() {
                        action = Some(item);
                    }
                }
                let empty = self.query.is_empty();
                let edit = ui.place(
                    Rect::from_min_size(
                        frame.min + next - vec2(0., 3.),
                        vec2(w - next.x - 6., 32.),
                    ),
                    egui::TextEdit::singleline(&mut self.query)
                        .char_limit(256)
                        .hint_text(
                            egui::RichText::new(if self.chips.is_empty() {
                                "Поиск"
                            } else {
                                ""
                            })
                            .color(color("placeholderFg")),
                        )
                        .id(ui.scope_id().with("search"))
                        .frame(egui::Frame::NONE)
                        .margin(0.)
                        .align(Align2::LEFT_CENTER)
                        .font(FontId::proportional(13.))
                        .desired_width(f32::INFINITY),
                );
                if std::mem::take(&mut self.focus) {
                    edit.request_focus()
                }
                let edited = crate::ui::appearance::input_menu::show(&edit, &mut self.query, 256);
                if edit.changed() || edited {
                    self.cursor = None;
                }
                if empty && edit.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Backspace)) {
                    action = self.chips.last().copied();
                }
            });
        scroll::overlay(ui, &output, scroll::Kind::Dialogs);
        action
    }
    pub(in crate::ui) fn show(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut RAyugramApp,
        flags: &[usize],
        business: Option<BusinessPeers<'_>>,
    ) -> Option<Item> {
        let mut action = self.input(ui, app, business.as_ref());
        let query = self.query.trim().trim_start_matches('@').to_lowercase();
        let flags = if query.is_empty() { flags } else { &[] };
        let selected: HashSet<Item> = self.chips.iter().copied().collect();
        let mut seen = HashSet::new();
        let mut peers = app
            .chats
            .iter()
            .chain(&app.archived_chats)
            .filter(|c| {
                !c.community
                    && (business.is_none()
                        || (c.kind == crate::model::ChatKind::Private && c.id != app.account.id))
                    && (query.is_empty()
                        || app.chat_display_title(c).to_lowercase().contains(&query)
                        || c.username
                            .as_ref()
                            .is_some_and(|s| s.to_lowercase().starts_with(&query)))
                    && seen.insert(c.id)
            })
            .map(|c| (c.id, app.chat_display_title(c), Some(c), None))
            .collect::<Vec<_>>();
        if let Some(extra) = &business {
            peers.extend(
                extra
                    .directory
                    .iter()
                    .filter(|p| p.id != app.account.id && seen.insert(p.id))
                    .map(|p| (p.id, p.title.as_str(), None, Some(p.flags))),
            );
        }
        let count = flags.len() + peers.len();
        let pressed = |key| ui.input(|i| i.key_pressed(key));
        let move_down = pressed(egui::Key::ArrowDown);
        let moved = move_down || pressed(egui::Key::ArrowUp);
        if count > 0 && moved {
            self.cursor = Some(match (self.cursor, move_down) {
                (None, true) => 0,
                (None, false) => count - 1,
                (Some(i), true) => (i + 1).min(count - 1),
                (Some(i), false) => i.saturating_sub(1),
            });
        }
        if pressed(egui::Key::Enter)
            && let Some(i) = self
                .cursor
                .or_else(|| (!query.is_empty() && count > 0).then_some(0))
        {
            action = flags.get(i).copied().map(Item::Kind).or_else(|| {
                peers
                    .get(i.saturating_sub(flags.len()))
                    .map(|c| Item::Chat(c.0))
            });
        }
        let flags_len = flags.len();
        let mut list = egui::ScrollArea::vertical()
            .id_salt("chat-picker")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .auto_shrink([false, false]);
        if ui.data_mut(|d| d.get_temp::<String>(ui.scope_id().with("filter")))
            != Some(query.clone())
        {
            list = list.vertical_scroll_offset(0.);
            ui.data_mut(|d| d.insert_temp(ui.scope_id().with("filter"), query.clone()));
        }
        let out = list.show_viewport(ui, |ui, view| {
            if !flags.is_empty() {
                bar(ui, "Типы чатов");
                ui.add_space(9.);
                for (n, i) in flags.iter().copied().enumerate() {
                    let item = Item::Kind(i);
                    let (r, b) = row(ui, 44., Sense::click());
                    if self.cursor == Some(n) && moved {
                        ui.scroll_to_rect(r, None);
                    }
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    if self.cursor == Some(n) {
                        ui.painter().rect_filled(r, 0., color("windowBgOver"));
                    }
                    shade(ui, r, &b);
                    let on = selected.contains(&item);
                    let c = r.left_center() + vec2(30., 0.);
                    let name = item.name(app);
                    item.paint(ui, app, &name, c, if on { 26. } else { 34. });
                    if on {
                        checked(ui, c, 34.);
                    }
                    ui.painter().text(
                        r.left_center() + vec2(59., 0.),
                        Align2::LEFT_CENTER,
                        name,
                        semibold(13.),
                        color(if on { "windowActiveTextFg" } else { "windowFg" }),
                    );
                    if b.clicked() {
                        action = Some(item)
                    }
                }
                ui.add_space(10.);
            }
            if query.is_empty() {
                bar(ui, "Чаты");
                ui.add_space(10.);
            }
            if peers.is_empty() && !query.is_empty() {
                let r = row(ui, 80., Sense::hover()).0;
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    "Ничего не найдено",
                    FontId::proportional(13.),
                    color("windowSubTextFg"),
                );
            }
            let offset = ui.next_widget_position().y - ui.min_rect().top();
            let all = row(ui, peers.len() as f32 * 56., Sense::hover()).0;
            let rect = |i: usize| {
                Rect::from_min_size(all.min + vec2(0., i as f32 * 56.), vec2(all.width(), 56.))
            };
            if moved && let Some(i) = self.cursor.and_then(|i| i.checked_sub(flags_len)) {
                ui.scroll_to_rect(rect(i), None);
            }
            let first = ((view.top() - offset) / 56.).floor() as usize;
            let end = (((view.bottom() - offset) / 56.).ceil() as usize).min(peers.len());
            for (n, &(peer_id, name, chat, remote)) in
                peers.iter().enumerate().take(end).skip(first)
            {
                let item = Item::Chat(peer_id);
                let r = rect(n);
                let b = ui.interact(r, ui.scope_id().with(("peer", item)), Sense::click());
                if self.cursor == Some(n + flags_len) {
                    ui.painter().rect_filled(r, 0., color("windowBgOver"));
                }
                shade(ui, r, &b);
                let on = selected.contains(&item);
                let c = r.left_center() + vec2(37., 0.);
                item.paint(ui, app, name, c, if on { 34. } else { 42. });
                if on {
                    checked(ui, c, 42.);
                }
                let labels = app
                    .filter_dialogs
                    .get(&peer_id)
                    .map(|dialog| {
                        app.filters
                            .iter()
                            .filter(|f| f.id != 0 && f.contains(dialog))
                            .map(|f| {
                                let grammers_tl_types::enums::TextWithEntities::Entities(t) =
                                    &f.title;
                                t.text.as_str()
                            })
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .unwrap_or_default();
                let shift = if labels.is_empty() { 0. } else { -10. };
                let mut caption = r.translate(vec2(0., shift));
                caption.min.x += 74.;
                caption.max.x -= 18.;
                let badges =
                    crate::ui::peer_list_badges::Badges::for_peer(app, peer_id, chat, remote);
                badges.paint(
                    ui,
                    app,
                    name,
                    caption,
                    color(if on { "windowActiveTextFg" } else { "windowFg" }),
                    b.hovered() || self.cursor == Some(n + flags_len),
                );
                paint_left_elided(
                    ui,
                    r.translate(vec2(0., 10.)),
                    &labels,
                    FontId::proportional(13.),
                    color("windowSubTextFg"),
                    r.left() + 74.,
                    r.right() - 18.,
                );
                if b.clicked() {
                    action = Some(item)
                }
            }
        });
        scroll::overlay(ui, &out, scroll::Kind::Dialogs);
        let more =
            out.state.clamped_offset().y + out.inner_rect.height() > out.content_size.y - 56. * 5.;
        drop(peers);
        if more && query.is_empty() && app.has_more_chats && !app.loading_chats {
            app.load_more_chats();
        }
        action
    }
}

fn bar(ui: &mut egui::Ui, name: &str) {
    let r = row(ui, 28., Sense::hover()).0;
    ui.painter().rect_filled(r, 0., color("boxDividerBg"));
    ui.painter().text(
        r.left_center() + vec2(22., 0.),
        Align2::LEFT_CENTER,
        name,
        semibold(13.),
        color("windowSubTextFg"),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flags_are_free_and_canceling_an_exception_restores_the_existing_value() {
        let mut d = FolderEdit::new(None);
        d.change(-55, Membership::Exclude);
        let mut p = Selection::new(&d, Membership::Include);
        assert!(p.toggle(Item::Chat(-55), 1));
        assert!(!p.toggle(Item::Chat(-56), 1));
        assert!(p.toggle(Item::Kind(2), 1));
        assert!(p.draft.rules.groups);
        assert_eq!(p.count(), 1);
        assert!(p.toggle(Item::Chat(-55), 1));
        assert_eq!(p.draft.membership(-55), Membership::Exclude);
        assert_eq!(p.count(), 0);
        assert!(p.toggle(Item::Chat(-56), 1));
        assert_eq!(p.draft.membership(-56), Membership::Include);
    }
}

//! Profile gift shelf and Info::PeerGifts. Only a matching, unfiltered
//! Telegram response is allowed to refresh the three profile thumbnails.
use super::*;
use crate::telegram::{
    peer_info::gifts::{Collection, Edit, Filter, Gift, Id, Query, market},
    stickers::Item,
};
use crate::ui::{chats, history_menu, name_color::gallery, paint_icon, theme::semibold};
use grammers_tl_types::enums as e;
use std::collections::HashMap;
mod art;
mod dialogs;
mod manage;
pub(super) use manage::{CommandKind, start as start_management};
mod menus;
pub(super) use dialogs::overlay;
pub(super) use dialogs::visibility;
pub(super) use menus::{header, item_contents};

pub(super) fn total(app: &RAyugramApp) -> Option<i32> {
    app.peer_info.gifts.total
}
pub(super) fn picking(app: &RAyugramApp) -> bool {
    app.peer_info.gifts.pick.is_some()
}

#[derive(Default)]
pub(super) struct List {
    pub pending: Option<u64>,
    pub revision: u64,
    preview: Vec<Item>,
    rows: Vec<Gift>,
    art: std::cell::RefCell<art::Art>,
    peers: HashMap<i64, Chat>,
    short_names: HashMap<i64, String>,
    collections: Vec<Collection>,
    tabs: std::cell::Cell<crate::ui::subtabs::Scroll>,
    filter: Filter,
    next: Option<String>,
    edit: Option<Edit>,
    error: Option<String>,
    reload: bool,
    initial: bool,
    convert_period: i32,
    total: Option<i32>,
    dialog: Option<dialogs::Dialog>,
    managing: Option<manage::Session>,
    pick: Option<Selection>,
}
#[derive(Default)]
struct Selection {
    id: i32,
    // Changes only. Unvisited pages must never be removed from a collection.
    changes: HashMap<Id, bool>,
}
impl Selection {
    fn checked(&self, g: &Gift) -> bool {
        g.id.and_then(|id| self.changes.get(&id))
            .copied()
            .unwrap_or_else(|| g.in_collection(self.id))
    }
    fn toggle(&mut self, id: Id, included: bool) {
        if self.changes.remove(&id).is_none() {
            self.changes.insert(id, !included);
        }
    }
    fn save(&self) -> Option<Edit> {
        if self.changes.is_empty() {
            return None;
        }
        let (add, remove) = self
            .changes
            .keys()
            .copied()
            .partition(|id| self.changes[id]);
        Some(Edit::Update(self.id, add, remove))
    }
}

impl List {
    pub(super) fn managing(&self) -> bool {
        self.managing.is_some()
    }
    pub(super) fn take_error(&mut self) -> Option<String> {
        self.error.take()
    }
    /// A plain /nft link (including an emoji status) is deliberately not
    /// treated as a saved gift. Don't carry privileges between list requests.
    pub(super) fn opened(&self, index: Option<usize>, id: i64, slug: &str) -> Option<&Gift> {
        self.rows.get(index?).filter(|g| {
            g.unique()
                .is_some_and(|u| u.id == id && u.slug.eq_ignore_ascii_case(slug))
        })
    }
    pub(super) fn sender_name(&self, id: i64) -> Option<&str> {
        self.short_names
            .get(&id)
            .map(String::as_str)
            .or_else(|| self.sender(id).map(|chat| chat.title.as_str()))
    }
    pub(super) fn sender(&self, id: i64) -> Option<&Chat> {
        self.peers.get(&id)
    }
    pub fn needs_preview(&self) -> bool {
        self.pending.is_none() && self.preview.is_empty() && !self.initial
    }
    pub fn begin(&mut self, token: u64, q: &Query) -> bool {
        if self.edit.is_some() {
            return false;
        }
        match q {
            Query::Preview => {
                if !self.needs_preview() {
                    return false;
                }
            }
            Query::List(filter, offset) => {
                if *filter != self.filter || self.pending.is_some() {
                    return false;
                }
                if !offset.is_empty() && self.next.as_deref() != Some(offset) {
                    return false;
                }
            }
            Query::Options(_, _) => {
                if self.pending.is_some() || self.managing.is_none() {
                    return false;
                }
            }
            Query::Edit(edit) => {
                if self.pending.is_some() {
                    return false;
                }
                self.edit = Some(edit.clone());
            }
        }
        self.pending = Some(token);
        self.error = None;
        self.reload = false;
        true
    }
    pub fn more(&self) -> bool {
        self.pending.is_none() && self.error.is_none() && (self.reload || self.next.is_some())
    }
    fn reset(&mut self, filter: Filter) {
        self.managing = None;
        self.rows.clear();
        self.peers.clear();
        self.short_names.clear();
        self.initial = false;
        self.pending = None;
        self.filter = filter;
        self.next = None;
        self.reload = true;
        self.error = None;
        self.revision = self.revision.wrapping_add(1);
    }
    pub fn receive(&mut self, res: Result<Page, String>) {
        self.pending = None;
        let edit = self.edit.take();
        if let Some(session) = self.managing.as_mut()
            && edit.is_none()
            && session.waiting()
        {
            match res {
                Ok(Page::GiftOptions(data)) => {
                    session.receive(*data);
                    return;
                }
                Err(why) => {
                    self.managing = None;
                    self.error = Some(why);
                    return;
                }
                _ => {}
            }
        }
        match res {
            Ok(Page::GiftsUpdated) if edit.is_some() => {
                let mut filter = self.filter;
                if let Some(ids) = self.pick.take() {
                    filter = Filter {
                        collection: ids.id,
                        ..Default::default()
                    };
                }
                if matches!(edit,Some(Edit::Delete(id)) if id==filter.collection) {
                    filter = Filter::default();
                }
                self.dialog = None;
                self.reset(filter);
            }
            Ok(Page::Gifts(batch)) if edit.is_none() => {
                let batch = *batch;
                if batch.preview || (self.filter == Filter::default() && !self.initial) {
                    self.preview = batch
                        .gifts
                        .iter()
                        .take(3)
                        .map(|v| v.model.clone())
                        .collect();
                }
                if batch.preview {
                    return;
                }
                if let Some(collections) = batch.collections {
                    self.collections = collections;
                }
                if !self.initial && self.filter == Filter::default() {
                    self.total = Some(batch.total);
                }
                if let Some(period) = batch.convert_period {
                    self.convert_period = period;
                }
                self.next = batch.next;
                self.initial = true;
                for peer in batch.peers {
                    let chat = crate::telegram::discovery_chat(&peer, title(&peer));
                    let short = crate::telegram::search::short_name(&peer);
                    if !short.is_empty() && short != chat.title {
                        self.short_names.insert(chat.id, short);
                    } else {
                        self.short_names.remove(&chat.id);
                    }
                    self.peers.insert(chat.id, chat);
                }
                for g in batch.gifts {
                    if g.id.is_some() && self.rows.iter().any(|row| row.id == g.id) {
                        continue;
                    }
                    self.rows.push(g);
                }
            }
            Err(error) => self.error = Some(error),
            _ => self.error = Some("Не удалось получить подарки".to_owned()),
        }
    }
}
pub(super) enum Event {
    Filter(Filter),
    Edit(Edit),
    Show(usize),
    Copied,
    Share(String),
    Manage(Id, CommandKind),
    Collection(i32),
    Delete(i32),
    Select(i32),
    Pick(usize),
    Finish(bool),
}
pub(super) fn manager(app: &RAyugramApp) -> bool {
    app.peer_info
        .result
        .as_ref()
        .and_then(|r| r.as_ref().ok())
        .is_some_and(|i| i.manage_gifts)
}
pub(super) fn open(app: &mut RAyugramApp, chat: i64) {
    let list = &mut app.peer_info.gifts;
    if list.edit.is_some() {
        return;
    }
    list.pick = None;
    list.dialog = None;
    list.reset(Filter::default());
    load(app, chat);
}
pub(super) fn load(app: &mut RAyugramApp, chat: i64) {
    let list = &app.peer_info.gifts;
    if list.pending.is_some() {
        return;
    }
    let offset = list.next.clone().unwrap_or_default();
    if list.initial && list.next.is_none() {
        let filter = list.filter;
        app.peer_info.gifts.reset(filter);
    }
    request(
        app,
        chat,
        Request::Gifts(Query::List(app.peer_info.gifts.filter, offset)),
    );
}
pub(super) fn apply_event(app: &mut RAyugramApp, chat: &Chat, action: Event) {
    if app.peer_info.view != View::Gifts || app.peer_info.chat != Some(chat.id) {
        return;
    }
    let manage = manager(app);
    let list = &mut app.peer_info.gifts;
    if list.edit.is_some() {
        return;
    }
    match action {
        Event::Show(index) => {
            let Some(g) = list.rows.get(index) else {
                return;
            };
            if let Some(unique) = g.unique() {
                let slug = unique.slug.clone();
                apply(app, chat, Action::Collectible(slug));
                if let Some(card) = app.peer_info.gift.as_mut() {
                    card.index = Some(index);
                }
            } else {
                list.dialog = Some(dialogs::Dialog::Details(index));
            }
        }
        Event::Filter(filter) => {
            list.reset(filter);
            load(app, chat.id);
        }
        Event::Copied => {
            app.peer_info.contact_notice = Some((Instant::now(), "Ссылка скопирована".into()))
        }
        Event::Share(url) => crate::ui::forwarding::share_link(app, url),
        Event::Manage(id, kind) if manage && chat.id == app.account.id => {
            manage::start(app, chat, id, kind)
        }
        Event::Edit(edit) if manage => {
            request(app, chat.id, Request::Gifts(Query::Edit(edit)));
        }
        Event::Collection(id) if manage => {
            let text = list
                .collections
                .iter()
                .find(|c| c.id == id)
                .map_or_else(String::new, |c| c.title.clone());
            list.dialog = Some(dialogs::Dialog::Name {
                id,
                text,
                focus: true,
            });
        }
        Event::Delete(id) if manage && id > 0 => list.dialog = Some(dialogs::Dialog::Delete(id)),
        Event::Select(id) if manage && id > 0 => {
            list.pick = Some(Selection {
                id,
                ..Default::default()
            });
            list.reset(Filter::default());
            load(app, chat.id);
        }
        Event::Pick(index) if manage => {
            if let Some(p) = list.pick.as_mut()
                && let Some(g) = list.rows.get(index)
                && let Some(id) = g.id
            {
                p.toggle(id, g.in_collection(p.id));
            }
        }
        Event::Finish(save) if manage => {
            let Some(p) = list.pick.as_ref() else {
                return;
            };
            if save && let Some(change) = p.save() {
                request(app, chat.id, Request::Gifts(Query::Edit(change)));
            } else {
                let filter = Filter {
                    collection: p.id,
                    ..Default::default()
                };
                list.pick = None;
                list.reset(filter);
                load(app, chat.id);
            }
        }
        _ => {}
    }
}

pub(super) fn model(
    ui: &egui::Ui,
    app: &RAyugramApp,
    item: &Item,
    rect: Rect,
    hover: bool,
) -> Option<Color32> {
    app.peer_info
        .gifts
        .art
        .borrow_mut()
        .paint(ui, app, item, rect, hover)
}

fn sender_badge(ui: &egui::Ui, app: &RAyugramApp, peer: Option<&Chat>, at: Pos2) {
    let r = Rect::from_center_size(at, Vec2::splat(24.));
    if app.ayu.streamer_mode {
        return;
    }
    if let Some(chat) = peer {
        if chat.id == app.account.id {
            app.request_avatar(chat.id);
            let texture = app.avatars.get(&app.account.id);
            let fallback = texture
                .is_none()
                .then(|| {
                    crate::ui::cached_fallback_texture(ui.ctx(), chat.id, app.ayu.avatar_corners)
                })
                .flatten();
            if let Some(img) = texture.or(fallback.as_ref()) {
                paint_icon(ui.painter(), img, r, Color32::WHITE);
            }
            if texture.is_none() {
                crate::ui::avatar::paint_letter(ui.painter(), r, &app.account.name, Color32::WHITE);
            }
        } else {
            chats::paint_search_avatar(ui, app, chat, at, 24.);
        }
    } else {
        // EmptyUserpic::PaintHiddenAuthor, using the same avatar shape.
        if let Some(texture) = crate::ui::avatar::gradient_texture(
            ui.ctx(),
            0,
            app.ayu.avatar_corners,
            color("premiumButtonBg2"),
            color("premiumButtonBg3"),
        ) {
            paint_icon(ui.painter(), &texture, r, Color32::WHITE);
        }
        let author = assets::load_adaptive_mask(
            ui.ctx(),
            "gift-hidden-author",
            resource!("dialogs/avatar_hidden"),
        );
        paint_icon(
            ui.painter(),
            &author,
            Rect::from_center_size(at, Vec2::splat(17.)),
            color("premiumButtonFg"),
        );
    }
}

fn paint(
    ui: &egui::Ui,
    app: &RAyugramApp,
    item: &Item,
    rect: Rect,
    animate: bool,
    actions: &mut Vec<Action>,
) {
    let media = &app.emoji_panel.media;
    if media.can_request_preview(item) {
        actions.push(Action::Cover(item.clone()));
    }
    media.paint_loaded_preview(
        ui,
        item,
        rect,
        animate && crate::ui::power::effective(ui.ctx()).emoji_panel,
        true,
        Color32::WHITE,
    );
}
pub(super) fn profile_row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    count: i32,
    actions: &mut Vec<Action>,
) {
    let label = count_text(count, ["подарок", "подарка", "подарков"]);
    let hit = row(ui, "menu/gift_premium", &label, None);
    let x = hit.rect.left()
        + 81.
        + ui.painter()
            .layout_no_wrap(label, FontId::proportional(13.), color("windowFg"))
            .size()
            .x;
    for (i, item) in app.peer_info.gifts.preview.iter().enumerate() {
        let rect = Rect::from_min_size(
            pos2(x + 20. * i as f32, hit.rect.center().y - 10.),
            Vec2::splat(20.),
        );
        if rect.right() < hit.rect.right() {
            paint(ui, app, item, rect, hit.hovered(), actions);
        }
    }
    if hit.clicked() {
        actions.push(Action::View(View::Gifts));
    }
}

fn card(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    g: &Gift,
    index: usize,
    r: Rect,
    actions: &mut Vec<Action>,
) {
    if !ui.is_rect_visible(r) {
        return;
    }
    let list = &app.peer_info.gifts;
    let hit = ui
        .interact(r, ui.scope_id().with(("gift-card", index)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter_at(r);
    if let Some(colors) = &g.colors {
        let mask = g.pattern.as_ref().and_then(|item| {
            if app.emoji_panel.media.can_request_preview(item) {
                actions.push(Action::Cover(item.clone()));
            }
            app.emoji_panel.media.background_frame(item.doc.id())
        });
        gallery::gift_backdrop(ui, r, colors, mask);
    } else {
        if !app.ayu.streamer_mode {
            ui.painter().rect_filled(
                r.translate(vec2(0., 1.)).expand(2.),
                14.,
                color("windowShadowFg").gamma_multiply(0.10),
            );
        }
        p.rect_filled(r, 12., color("windowBg"));
    }
    let center = r.center();
    let art_rect = Rect::from_center_size(center, Vec2::splat(80f32.min(r.width() - 8.)));
    let tint = model(ui, app, &g.model, art_rect, hit.hovered());
    if let Some(gift) = g.unique() {
        let ink = g
            .colors
            .map(|c| rgb(c[2]))
            .unwrap_or_else(|| color("windowActiveTextFg"));
        gallery::ribbon(
            &p,
            r,
            &format!("#{}", decorations::number(i64::from(gift.num))),
            ink,
        );
    }
    let corners = crate::ayu::userpic::DEFAULT_AVATAR_CORNERS;
    let extra = (corners - app.ayu.avatar_corners.clamp(0, corners)) * 6 / corners;
    let badge = r.min
        + Vec2::splat(
            14. + if list.pick.is_none() && !g.raw.pinned_to_top {
                extra as f32
            } else {
                0.
            },
        );
    if let Some(pick) = list.pick.as_ref() {
        let checked = pick.checked(g);
        p.circle_filled(
            badge,
            10.,
            if checked {
                color("activeButtonBg")
            } else {
                Color32::from_black_alpha(80)
            },
        );
        p.circle_stroke(badge, 9., (1.5, Color32::WHITE));
        if checked {
            menus::check(&p, badge, Color32::WHITE);
        }
    } else if g.raw.pinned_to_top && list.filter.collection == 0 {
        p.circle_filled(
            badge,
            12.,
            g.colors
                .map(|c| rgb(c[2]))
                .unwrap_or_else(|| color("msgServiceBg")),
        );
        let pin = assets::load_adaptive_mask(
            ui.ctx(),
            "gift-pinned",
            resource!("dialogs/dialogs_pinned"),
        );
        paint_icon(
            &p,
            &pin,
            Rect::from_center_size(badge, Vec2::splat(20.)),
            color("premiumButtonFg"),
        );
    } else {
        let sender = g.tile_sender().and_then(|id| list.peers.get(&id));
        if g.unique().is_none() || sender.is_some() {
            sender_badge(ui, app, sender, badge);
        }
    }
    if g.raw.unsaved {
        let gray = color("windowSubTextFg");
        p.circle_filled(center, 14., tint.unwrap_or(gray).lerp_to_gamma(gray, 0.30));
        let hide = assets::load_adaptive_mask(
            ui.ctx(),
            "gift-hidden-mark",
            resource!("chat/mini_gift_hidden"),
        );
        paint_icon(
            &p,
            &hide,
            Rect::from_center_size(center, Vec2::splat(20.)),
            color("premiumButtonFg"),
        );
    }
    if hit.hovered() {
        p.rect_filled(
            r,
            12.,
            Color32::from_white_alpha(if hit.is_pointer_button_down_on() {
                18
            } else {
                9
            }),
        );
    }
    if hit.clicked() {
        actions.push(Action::Present(if list.pick.is_some() {
            Event::Pick(index)
        } else {
            Event::Show(index)
        }));
    }
    if list.pick.is_none() {
        menus::item(&hit, app, g, actions);
    }
}
pub(super) fn page(ui: &mut egui::Ui, app: &RAyugramApp, actions: &mut Vec<Action>) {
    let list = &app.peer_info.gifts;
    if list.reload {
        actions.push(Action::LoadMore);
        return;
    }
    if !list.collections.is_empty() && list.pick.is_none() {
        menus::tabs(ui, app, actions);
    } else {
        ui.add_space(24.);
    }
    let width = ui.available_width();
    let available = (width - 22.).max(40.);
    let cols = (((available + 10.) / 118.).floor() as usize)
        .max(1)
        .min(list.rows.len().max(1));
    let w = (((available + 10.) / cols as f32).floor() - 10.).min(216.);
    let left = ((width - (w + 10.) * cols as f32 + 10.) / 2.).floor();
    let n = list.rows.len().div_ceil(cols);
    if n > 0 {
        let (outer, _) = ui.allocate_exact_size(vec2(width, 116. * n as f32 - 8.), Sense::hover());
        let clip = ui.clip_rect();
        let start = ((clip.top() - outer.top()) / 116.).floor().max(0.) as usize * cols;
        let end = ((clip.bottom() - outer.top()) / 116.).ceil().max(0.) as usize * cols;
        for i in start..end.min(list.rows.len()) {
            let point = outer.min
                + vec2(
                    left + (w + 10.) * (i % cols) as f32,
                    116. * (i / cols) as f32,
                );
            card(
                ui,
                app,
                &list.rows[i],
                i,
                Rect::from_min_size(point, vec2(w, 108.)),
                actions,
            );
        }
    }
    if let Some(error) = &list.error {
        error_row(ui, error, Action::LoadMore, actions);
    } else if list.pending.is_some() {
        spinner(ui);
    } else if list.rows.is_empty() {
        ui.vertical_centered(|ui| {
            ui.label("Подарки не найдены");
        });
        if list.filter.collection != 0
            && manager(app)
            && text_action(ui, "Добавить подарки", 42.).clicked()
        {
            actions.push(Action::Present(Event::Select(list.filter.collection)));
        } else if list.filter != Filter::default() && text_action(ui, "Все подарки", 42.).clicked()
        {
            actions.push(Action::Present(Event::Filter(Filter::default())));
        }
    }
    ui.add_space(24.);
    if list.initial
        && manager(app)
        && list.pick.is_none()
        && list.next.is_none()
        && !list.rows.is_empty()
        && list.error.is_none()
    {
        let text =
            "Нажмите на подарок, чтобы обменять его на звёзды или изменить настройки показа.";
        let mut job = egui::text::LayoutJob::simple(
            text.to_owned(),
            FontId::proportional(14.),
            color("windowSubTextFg"),
            (width - 28.).max(30.),
        );
        job.halign = egui::Align::Center;
        job.sections[0].format.line_height = Some(22.);
        let text = ui.painter().layout_job(job);
        let (rect, _) = ui.allocate_exact_size(vec2(width, text.size().y + 48.), Sense::hover());
        ui.painter().rect_filled(rect, 0., color("windowBg"));
        ui.painter().galley(
            rect.center_top() + vec2(0., 24.),
            text,
            color("windowSubTextFg"),
        );
    }
}

#[cfg(test)]
mod tests;

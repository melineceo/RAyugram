//! settings_credits_graphics.cpp: unique collectible and value details.
use super::*;
use crate::telegram::peer_info::gifts::{Gift as Saved, Id as SavedId, market};
use crate::telegram::{stickers::Item, store_settings::bot_payments::price};

#[derive(Default)]
pub(in crate::ui::peer_info) struct Gift {
    pub(in crate::ui::peer_info) pending: Option<u64>,
    slug: String,
    pub(in crate::ui::peer_info) index: Option<usize>,
    item: Option<Box<t::StarGiftUnique>>,
    status_saved: Option<Box<Saved>>,
    owner: Option<Box<Peer>>,
    model: Option<Item>,
    pattern: Option<Item>,
    value: Option<Box<t::payments::UniqueStarGiftValueInfo>>,
    value_open: bool,
    failure: Option<String>,
    copied: Option<(Instant, &'static str)>,
}

impl Gift {
    pub(in crate::ui::peer_info) fn new(slug: String) -> Self {
        Self {
            slug,
            ..Default::default()
        }
    }
    /// Only an owned, current saved message from Telegram can open the price editor.
    pub(in crate::ui::peer_info) fn saved_status(&self, account: i64) -> Option<&Saved> {
        if self.index.is_some() || self.failure.is_some() || self.pending.is_some() {
            return None;
        }
        let item = self.item.as_ref()?;
        let saved = self.status_saved.as_deref()?;
        let owned = market::Owned::get(saved, account)?;
        (owned.unique == item.id
            && owned.slug == item.slug
            && !item.burned
            && matches!(item.owner_id, Some(e::Peer::User(ref u)) if u.user_id == account)
            && saved.unique()?.gift_id == item.gift_id)
            .then_some(saved)
    }

    pub(in crate::ui::peer_info) fn receive(&mut self, reply: Result<Page, String>) {
        self.pending = None;
        self.failure = None;
        match reply {
            Ok(Page::Gift(data)) => {
                let item = data.item;
                if item.slug.eq_ignore_ascii_case(&self.slug) {
                    self.owner = data.owner.map(Box::new);
                    self.status_saved = data.status_saved;
                    self.model = None;
                    self.pattern = None;
                    for attribute in &item.attributes {
                        match attribute {
                            e::StarGiftAttribute::Model(model) => {
                                self.model = Item::from_raw(model.document.clone())
                            }
                            e::StarGiftAttribute::Pattern(pattern) => {
                                self.pattern = Item::from_raw(pattern.document.clone())
                            }
                            _ => {}
                        }
                    }
                    self.item = Some(Box::new(item));
                } else {
                    self.failure = Some("Подарок не найден".into());
                }
            }
            Ok(Page::GiftValue(value)) => self.value = Some(value),
            Err(why) => self.failure = Some(why),
            _ => self.failure = Some("Подарок не найден".into()),
        }
    }
}

fn rarity(value: &e::StarGiftAttributeRarity) -> String {
    use e::StarGiftAttributeRarity::*;
    match value {
        Rarity(value) => format!("{}%", value.permille as f32 / 10.),
        Uncommon => "Необычный".to_owned(),
        Rare => "Редкий".to_owned(),
        Epic => "Эпический".to_owned(),
        Legendary => "Легендарный".to_owned(),
    }
}

fn date(unix: i32) -> String {
    crate::telegram::clock::local_time(unix as i64)
        .map(|d| crate::model::full_day(d, 0))
        .unwrap_or_default()
}

#[derive(Default)]
struct Row {
    label: &'static str,
    value: String,
    note: String,
    owner: Option<i64>,
    address: bool,
    details: bool,
}

fn owner_chat(app: &RAyugramApp, chat: &Chat, gift: &Gift) -> Option<Chat> {
    let raw = gift.item.as_ref()?.owner_id.as_ref()?;
    let id = PeerId::from(raw.clone()).bot_api_dialog_id()?;
    if let Some(peer) = gift.owner.as_deref()
        && peer.id().bot_api_dialog_id() == Some(id)
    {
        return Some(crate::telegram::discovery_chat(peer, title(peer)));
    }
    if id == app.account.id {
        let mut me = Chat::saved(&app.account);
        me.title.clone_from(&app.account.name);
        me.kind = ChatKind::Private;
        return Some(me);
    }
    std::iter::once(chat)
        .chain(&app.chats)
        .chain(&app.archived_chats)
        .find(|row| row.id == id)
        .or_else(|| app.peer_info.gifts.sender(id))
        .cloned()
}

fn rows(gift: &t::StarGiftUnique, owner: Option<&Chat>) -> Vec<Row> {
    let mut rows = Vec::new();
    if let Some(chat) = owner {
        rows.push(Row {
            label: "Владелец",
            value: chat.title.clone(),
            owner: Some(chat.id),
            ..Default::default()
        });
    } else if let Some(name) = gift.owner_name.as_ref().filter(|name| !name.is_empty()) {
        rows.push(Row {
            label: "Владелец",
            value: name.clone(),
            ..Default::default()
        });
    } else if let Some(id) = gift.owner_address.as_ref().filter(|addr| !addr.is_empty()) {
        rows.push(Row {
            label: "Владелец",
            value: id.clone(),
            address: true,
            ..Default::default()
        });
    }
    for attr in &gift.attributes {
        let (label, name, score) = match attr {
            e::StarGiftAttribute::Model(m) => ("Модель", &m.name, &m.rarity),
            e::StarGiftAttribute::Pattern(p) => ("Узор", &p.name, &p.rarity),
            e::StarGiftAttribute::Backdrop(b) => ("Фон", &b.name, &b.rarity),
            _ => continue,
        };
        rows.push(Row {
            label,
            value: name.clone(),
            note: rarity(score),
            ..Default::default()
        });
    }
    rows.push(Row {
        label: "Количество",
        value: format!(
            "{}, выпущено {}",
            number(gift.availability_issued as i64),
            number(gift.availability_total as i64)
        ),
        ..Default::default()
    });
    if let (Some(value), Some(currency)) = (gift.value_amount, gift.value_currency.as_deref()) {
        rows.push(Row {
            label: "Ценность",
            value: format!("~{}", price(currency, value)),
            note: "подробнее".into(),
            details: true,
            ..Default::default()
        });
    }
    rows
}

fn value_rows(value: &t::payments::UniqueStarGiftValueInfo) -> Vec<Row> {
    let money = |amount| price(&value.currency, amount);
    let mut rows = vec![
        Row {
            label: "Первая продажа",
            value: date(value.initial_sale_date),
            ..Default::default()
        },
        Row {
            label: "Начальная цена",
            value: format!(
                "⭐ {} (~{})",
                number(value.initial_sale_stars),
                money(value.initial_sale_price)
            ),
            ..Default::default()
        },
    ];
    if let Some(stamp) = value.last_sale_date {
        rows.push(Row {
            label: "Последняя продажа",
            value: date(stamp),
            ..Default::default()
        });
    }
    if let Some(amount) = value.last_sale_price {
        let note = if value.initial_sale_price > 0 {
            format!(
                "{:+.0}%",
                (amount as f64 / value.initial_sale_price as f64 - 1.) * 100.
            )
        } else {
            String::new()
        };
        rows.push(Row {
            label: "Последняя цена",
            value: money(amount),
            note,
            ..Default::default()
        });
    }
    if let Some(amount) = value.floor_price {
        rows.push(Row {
            label: "Минимальная цена",
            value: money(amount),
            ..Default::default()
        });
    }
    if let Some(amount) = value.average_price {
        rows.push(Row {
            label: "Средняя цена",
            value: money(amount),
            ..Default::default()
        });
    }
    rows
}

enum Event {
    FromList(Box<Action>),
    Close,
    Owner,
    Sender(i64),
    CopyAddress(String),
    Explorer(String),
    Copy,
    Share,
    TakeOff,
    Status(SavedId, gifts::CommandKind),
    Value,
    Retry,
}

fn table(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    rows: &[Row],
    first: f32,
    owner_peer: Option<&Peer>,
    action: &mut Option<Event>,
) {
    let (r, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), rows.len() as f32 * 38.),
        Sense::hover(),
    );
    let r = r.shrink2(vec2(24., 0.));
    let split = r.left() + first.min(r.width() * 0.48);
    let border = Stroke::new(1., color("menuSeparatorFg"));
    ui.painter().rect_filled(
        r.with_max_x(split),
        egui::CornerRadius {
            nw: 6,
            sw: 6,
            ne: 0,
            se: 0,
        },
        color("windowBgOver"),
    );
    ui.painter()
        .rect_stroke(r, 6., border, egui::StrokeKind::Inside);
    ui.painter().vline(split, r.y_range(), border);
    let font = FontId::proportional(12.);
    for (i, row) in rows.iter().enumerate() {
        let y = r.top() + i as f32 * 38.;
        if i != 0 {
            ui.painter().hline(r.x_range(), y, border);
        }
        let label = ellipsize(ui, row.label, font.clone(), split - r.left() - 18.);
        ui.painter().text(
            pos2(r.left() + 14., y + 19.),
            Align2::LEFT_CENTER,
            label,
            font.clone(),
            color("windowFg"),
        );
        let mut x = split + 14.;
        if let Some(id) = row.owner {
            widgets::avatar(
                ui,
                Rect::from_center_size(pos2(x + 10., y + 19.), Vec2::splat(24.)),
                app.avatars.get(&id),
                &row.value,
                id,
            );
            x += 29.;
        }
        let note = ui.painter().layout_no_wrap(
            row.note.clone(),
            font.clone(),
            color("windowActiveTextFg"),
        );
        let end = r.right() - 7.;
        if row.address {
            let rect = Rect::from_min_max(pos2(x, y + 1.), pos2(end, y + 37.));
            let galley = ui.painter().layout(
                row.value.replace('-', "―"),
                FontId::monospace(if row.value.chars().count() <= 24 {
                    12.
                } else {
                    11.
                }),
                color("msgInMonoFg"),
                rect.width(),
            );
            let bounds = Rect::from_min_size(
                pos2(x, rect.center().y - galley.size().y / 2.),
                galley.size(),
            );
            ui.painter()
                .with_clip_rect(rect)
                .galley(bounds.min, galley, color("msgInMonoFg"));
            let hit = ui
                .interact(
                    bounds.intersect(rect),
                    ui.scope_id().with("owner-address"),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if hit.clicked() {
                *action = Some(Event::CopyAddress(row.value.replace('―', "-")));
            }
            continue;
        }
        let text = ellipsize(
            ui,
            &row.value,
            font.clone(),
            (end - x - note.size().x - if row.owner.is_some() { 23. } else { 8. }).max(0.),
        );
        let title = ui.painter().text(
            pos2(x, y + 19.),
            Align2::LEFT_CENTER,
            text,
            font.clone(),
            color(if row.owner.is_some() {
                "windowActiveTextFg"
            } else {
                "windowFg"
            }),
        );
        if let Some(id) = row.owner {
            if let Some(peer) = owner_peer.or_else(|| {
                app.peer_info
                    .result
                    .as_ref()?
                    .as_ref()
                    .ok()?
                    .user
                    .as_deref()
            }) && peer.id().bot_api_dialog_id() == Some(id)
                && app.account.premium
            {
                member_badges(ui, app, peer, title, title.right() + 22.);
            }
            let hit = Rect::from_min_max(pos2(split + 12., y + 7.), pos2(title.right(), y + 31.));
            if ui
                .interact(hit, ui.scope_id().with("owner"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                *action = Some(Event::Owner);
            }
        }
        if !row.note.is_empty() {
            let pill = Rect::from_min_size(
                pos2(title.right() + 6., y + 10.),
                vec2(note.size().x + 8., 18.),
            );
            ui.painter().rect_filled(pill, 9., color("windowBgOver"));
            ui.painter().galley(
                pill.center() - note.size() / 2.,
                note,
                color("windowActiveTextFg"),
            );
            if row.details
                && ui
                    .interact(pill, ui.scope_id().with("gift-value"), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
            {
                *action = Some(Event::Value);
            }
        }
    }
}

fn preview(ui: &mut egui::Ui, app: &RAyugramApp, gift: &Gift, rect: Rect) {
    if let Some(item) = gift.model.as_ref() {
        super::super::gifts::model(ui, app, item, rect, true);
    }
}

fn info(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    details: &[Row],
    explorer: Option<&str>,
    gift: &Gift,
    action: &mut Option<Event>,
) {
    let Some(item) = gift.item.as_deref() else {
        return;
    };
    if gift.value_open {
        let Some(amount) = gift.value.as_deref() else {
            return;
        };
        let (header, _) = ui.allocate_exact_size(vec2(ui.available_width(), 246.), Sense::hover());
        let at = header.center_top();
        preview(
            ui,
            app,
            gift,
            Rect::from_center_size(at + vec2(0., 73.), Vec2::splat(120.)),
        );
        let value = price(&amount.currency, amount.value);
        let text = ui
            .painter()
            .layout_no_wrap(value, FontId::proportional(18.), Color32::WHITE);
        let badge = Rect::from_center_size(at + vec2(0., 168.), text.size() + vec2(24., 14.));
        ui.painter()
            .rect_filled(badge, 20., color("windowBgActive"));
        ui.painter()
            .galley(badge.center() - text.size() / 2., text, Color32::WHITE);
        let desc = if amount.value_is_average {
            format!(
                "Средняя цена {} в Telegram\nи на Fragment за последний месяц.",
                item.title
            )
        } else {
            format!("Цена последней продажи {}.", item.title)
        };
        ui.painter().text(
            at + vec2(0., 194.),
            Align2::CENTER_TOP,
            desc,
            FontId::proportional(13.),
            color("windowFg"),
        );
        table(ui, app, &value_rows(amount), 148., None, action);
        if let Some(n) = amount.listed_count {
            ui.add_space(12.);
            ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new(format!("{}  в продаже в Telegram", number(n as i64)))
                        .color(color("windowSubTextFg"))
                        .size(14.),
                );
            });
        }
        if let Some(n) = amount.fragment_listed_count {
            ui.add_space(6.);
            ui.vertical_centered(|ui| {
                let label = format!("{}  в продаже на Fragment", number(n as i64));
                if let Some(url) = amount
                    .fragment_listed_url
                    .as_deref()
                    .filter(|s| s.starts_with("https://fragment.com/"))
                {
                    ui.hyperlink_to(label, url);
                } else {
                    ui.label(label);
                }
            });
        }
        return;
    }
    let (cover, _) = ui.allocate_exact_size(vec2(ui.available_width(), 208.), Sense::hover());
    let center = cover.center_top() + vec2(0., 78.);
    let mut model = "";
    for attr in &item.attributes {
        match attr {
            e::StarGiftAttribute::Backdrop(bg) => {
                gradient(ui, cover, rgb(bg.center_color), rgb(bg.edge_color));
                if let Some(pattern) = gift.pattern.as_ref() {
                    for (offset, size) in cover_pattern_points() {
                        app.emoji_panel.media.paint_loaded_preview(
                            ui,
                            pattern,
                            Rect::from_center_size(center + offset, Vec2::splat(size)),
                            false,
                            false,
                            rgb(bg.pattern_color).gamma_multiply(0.4),
                        );
                    }
                }
            }
            e::StarGiftAttribute::Model(m) => model = &m.name,
            _ => {}
        }
    }
    preview(
        ui,
        app,
        gift,
        Rect::from_center_size(center, Vec2::splat(116.)),
    );
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &item.title,
        0.,
        egui::TextFormat::simple(FontId::proportional(17.), Color32::WHITE),
    );
    job.append(
        &format!(" #{}", number(item.num as i64)),
        0.,
        egui::TextFormat::simple(FontId::proportional(13.), Color32::from_white_alpha(215)),
    );
    let title = ui.painter().layout_job(job);
    ui.painter().galley(
        center + vec2(0., 73.) - title.size() / 2.,
        title,
        Color32::WHITE,
    );
    ui.painter().text(
        center + vec2(0., 101.),
        Align2::CENTER_CENTER,
        model,
        FontId::proportional(13.),
        Color32::from_white_alpha(200),
    );
    ui.add_space(28.);
    table(ui, app, details, 98., gift.owner.as_deref(), action);
    if let Some(url) = explorer {
        blockchain_row(ui, url, action);
    }
}

// As in TonAddressUrl, prefer the collectible contract, then the owner's
// public address. Treat the TL string as a single path segment.
fn explorer_url(item: &t::StarGiftUnique, prefix: Option<&str>) -> Option<String> {
    let address = item
        .gift_address
        .as_deref()
        .filter(|s| !s.is_empty())
        .or(item.owner_address.as_deref())?;
    address_url(address, prefix)
}

fn address_url(address: &str, prefix: Option<&str>) -> Option<String> {
    if address.is_empty()
        || address.len() > 255
        || matches!(address, "." | "..")
        || !address
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b))
    {
        return None;
    }
    let prefix = prefix
        .and_then(|s| reqwest::Url::parse(s).ok())
        .filter(|url| {
            url.scheme() == "https"
                && url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
        });
    let mut url = prefix.unwrap_or_else(|| reqwest::Url::parse("https://tonviewer.com/").unwrap());
    url.path_segments_mut().ok()?.pop_if_empty().push(address);
    Some(url.into())
}

fn blockchain_row(ui: &mut egui::Ui, url: &str, action: &mut Option<Event>) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.), Sense::hover());
    let p = ui.painter();
    let fg = color("windowSubTextFg");
    let blue = color("windowActiveTextFg");
    let font = FontId::proportional(12.);
    let label = p.layout_no_wrap("Посмотреть ›".into(), font.clone(), blue);
    let caption = ellipsize(
        ui,
        "Подарок хранится в блокчейне TON.",
        font.clone(),
        (r.width() - label.size().x - 48.).max(0.),
    );
    let intro = p.layout_no_wrap(caption, font, fg);
    let center = r.center() + vec2(0., 10.);
    let left = center.x - (label.size().x + intro.size().x + 3.) / 2.;
    let link = Rect::from_min_size(
        pos2(left + intro.size().x + 3., center.y - label.size().y / 2.),
        label.size(),
    );
    p.galley(pos2(left, center.y - intro.size().y / 2.), intro, fg);
    p.galley(link.min, label, blue);
    let button = ui
        .interact(link, ui.scope_id().with("gift-chain"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if button.hovered() {
        p.hline(link.x_range(), link.bottom(), Stroke::new(1., blue));
    }
    if button.clicked() {
        *action = Some(Event::Explorer(url.to_owned()));
    }
}

// Boxes::AttachGiftSenderBadge belongs to the outer box, so it stays above
// the scrolling cover. A slug or someone else's gift list has no source row.
fn sender_badge(
    ui: &egui::Ui,
    app: &RAyugramApp,
    saved: &Saved,
    top: Pos2,
    outer: Rect,
) -> Option<Event> {
    let me = app.account.id;
    if !app.peer_info.mine
        || app.peer_info.chat != Some(me)
        || app.ayu.streamer_mode
        || !matches!(saved.id, Some(SavedId::User(_)))
        || saved.raw.refunded
        || saved.raw.date <= 0
    {
        return None;
    }
    let gift = saved.unique()?;
    if !matches!(&gift.owner_id, Some(e::Peer::User(u)) if u.user_id==me) || gift.burned {
        return None;
    }
    let from = saved.sender?;
    let day = crate::telegram::clock::local_time(i64::from(saved.raw.date))?;
    let day = usernames::collectible::calendar_day(day, Local::now());
    let phrase = if from != me {
        " отправил(а) этот подарок"
    } else if gift.crafted {
        "Вы создали этот подарок"
    } else {
        "Вы купили этот подарок"
    };
    let font = crate::ui::theme::semibold(13.);
    let ink = color("radialFg");
    let p = ui.painter();
    let limit = (outer.width() - 68.).max(96.);
    let suffix = format!("{phrase} {day}");
    let name = if from == me {
        String::new()
    } else {
        let available = limit - p.layout_no_wrap(suffix.clone(), font.clone(), ink).size().x;
        let name = app.peer_info.gifts.sender_name(from)?.trim();
        if name.is_empty() {
            return None;
        }
        ellipsize(ui, name, font.clone(), available.max(limit.min(54.)))
    };
    let label = p.layout(format!("{name}{suffix}"), font.clone(), ink, limit);
    let size = label.size() + vec2(24., 7.);
    let at = pos2(
        (outer.center().x - size.x / 2.).floor(),
        (top.y - size.y - 10.).max(outer.top() + 20.),
    );
    let rect = Rect::from_min_size(at, size);
    let hit = ui.interact(
        rect,
        ui.scope_id().with("collectible-source"),
        Sense::click(),
    );
    p.rect_filled(rect, rect.height() / 2., color("radialBg"));
    let at = at + vec2(12., 3.);
    p.galley(at, label, ink);
    if !name.is_empty() && hit.hovered() {
        let link = Rect::from_min_size(at, p.layout_no_wrap(name, font, ink).size());
        if ui.input(|i| i.pointer.hover_pos().is_some_and(|pos| link.contains(pos))) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            p.hline(link.x_range(), link.bottom() - 1., Stroke::new(1., ink));
            if hit.clicked() {
                return Some(Event::Sender(from));
            }
        }
    }
    None
}

fn menu(
    ui: &egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    gift: &Gift,
    r: Rect,
    action: &mut Option<Event>,
) {
    let button = |name: &str, x: f32| {
        let rect = Rect::from_center_size(r.right_top() + vec2(-x, 24.), Vec2::splat(40.));
        let hit = ui
            .interact(rect, ui.scope_id().with(name), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if hit.hovered() {
            ui.painter()
                .circle_filled(rect.center(), 17., Color32::from_white_alpha(30));
        }
        (hit, rect.center())
    };
    let (close, at) = button("close", 24.);
    for s in [-1., 1.] {
        let d = vec2(5.5, 5.5 * s);
        ui.painter().line_segment(
            [at - d, at + d],
            Stroke::new(1.5, Color32::from_white_alpha(205)),
        );
    }
    if close.clicked() {
        *action = Some(Event::Close);
    }
    let Some(item) = gift.item.as_deref() else {
        return;
    };
    let (more, at) = button("options", 68.);
    for dy in [-6., 0., 6.] {
        ui.painter()
            .circle_filled(at + vec2(0., dy), 2., Color32::from_white_alpha(205));
    }
    let Some(popup) = crate::ui::appearance::menu_at_pointer(&more) else {
        return;
    };
    popup.frame(history_popup_frame()).show(|ui| {
        if let Some(g) = app.peer_info.gifts.opened(gift.index, item.id, &gift.slug) {
            let mut items = Vec::new();
            gifts::item_contents(ui, app, g, true, &mut items);
            if let Some(a) = items.pop() {
                *action = Some(Event::FromList(Box::new(a)));
            }
            return;
        }
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        ui.set_width(193.);
        let mut add = |event, icon: &egui::TextureHandle, label: &str| {
            let hit = crate::ui::chats::menu_row_with_padding(
                ui,
                Some(icon),
                label,
                color("windowFg"),
                13.,
            );
            if hit.clicked() || hit.secondary_clicked() {
                *action = Some(event);
                ui.close();
            }
        };
        let link = assets::load_adaptive_mask(&more.ctx, "gift-link", resource!("menu/link"));
        let take_off =
            assets::load_adaptive_mask(&more.ctx, "gift-take-off", resource!("menu/nft_takeoff"));
        add(Event::Copy, &link, "Копировать ссылку");
        if let Some(icon) = app.assets.menu.get(&assets::MenuIcon::Forward) {
            add(Event::Share, icon, "Поделиться");
        }
        if !app.peer_info.mine
            || app.peer_info.view != View::Details
            || chat.id != app.account.id
            || !gifts::manager(app)
            || app.peer_info.standalone_gift
        {
            return;
        }
        let worn = user(app.peer_info.result.as_ref().and_then(|i| i.as_ref().ok()))
            .and_then(|u| u.emoji_status.as_ref())
            .and_then(crate::telegram::emoji_status::current)
            .is_some_and(|(choice, _)| choice.collectible == Some(item.id));
        if worn && matches!(item.owner_id,Some(e::Peer::User(ref u)) if u.user_id==chat.id) {
            add(Event::TakeOff, &take_off, "Убрать");
        }
        if let Some(saved) = gift.saved_status(app.account.id)
            && let Some(id) = saved.id
        {
            if !worn {
                let wear = assets::load_adaptive_mask(
                    &more.ctx,
                    "gift-status-on",
                    resource!("menu/nft_wear"),
                );
                add(Event::Status(id, gifts::CommandKind::Wear), &wear, "Надеть");
            }
            let listed = saved.unique().and_then(market::Price::from_gift).is_some();
            let sell = assets::load_adaptive_mask(
                &more.ctx,
                "gift-status-sell",
                resource!("menu/tag_sell"),
            );
            add(
                Event::Status(id, gifts::CommandKind::Sell),
                &sell,
                if listed {
                    "Изменить цену"
                } else {
                    "Продать"
                },
            );
            if listed {
                let undo = assets::load_adaptive_mask(
                    &more.ctx,
                    "gift-status-unsell",
                    resource!("menu/tag_remove"),
                );
                add(
                    Event::Status(id, gifts::CommandKind::Unlist),
                    &undo,
                    "Снять с продажи",
                );
            }
        }
    });
}

pub(super) fn show(root: &egui::Ui, app: &mut RAyugramApp, chat: &Chat) {
    let Some(mut gift) = app.peer_info.gift.take() else {
        return;
    };
    if let Some(item) = gift.pattern.as_ref()
        && app.emoji_panel.media.can_request_preview(item)
    {
        apply(app, chat, Action::Cover(item.clone()));
    }
    let mut action = None;
    let person = owner_chat(app, chat, &gift);
    let details = gift.item.as_deref().map(|item| rows(item, person.as_ref()));
    let explorer = gift.item.as_deref().and_then(|item| {
        explorer_url(
            item,
            app.profile.as_ref().and_then(|p| p.ton_explorer.as_deref()),
        )
    });
    let saved = gift
        .item
        .as_ref()
        .and_then(|item| app.peer_info.gifts.opened(gift.index, item.id, &gift.slug))
        .filter(|_| !gift.value_open && gift.failure.is_none() && gifts::manager(app));
    let owner = saved.and_then(|g| g.id.map(|id| (id, g.raw.unsaved)));
    let extra = owner.map_or(0., |(_, hidden)| if hidden { 17. } else { 35. });
    let height = if gift.value_open {
        620.
    } else {
        // Cover, table gap, footer spacing and the fixed confirmation bar.
        208. + 28.
            + extra
            + 16.
            + 76.
            + details.as_ref().map_or(4, Vec::len) as f32 * 38.
            + if explorer.is_some() { 18. } else { 0. }
    };
    let modal = dialog_frame(
        root,
        if gift.value_open {
            "profile-value"
        } else {
            "profile-gift"
        },
        height,
        |ui, width, h| {
            let at = ui.next_widget_position();
            if let Some(row) = saved {
                action = sender_badge(ui, app, row, at, crate::ui::window::body_rect(root));
            }
            let area = Rect::from_min_size(at, vec2(width, h - 76.));
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .max_height(area.height())
                .show(ui, |ui| {
                    ui.set_width(width);
                    if gift.pending.is_some() {
                        spinner(ui);
                    } else if let Some(why) = gift.failure.as_ref() {
                        ui.add_space(56.);
                        ui.vertical_centered(|ui| {
                            ui.label(why);
                            if ui.button("Повторить").clicked() {
                                action = Some(Event::Retry);
                            }
                        });
                    } else {
                        info(
                            ui,
                            app,
                            details.as_deref().unwrap_or_default(),
                            explorer.as_deref(),
                            &gift,
                            &mut action,
                        );
                        if let Some((id, hidden)) = owner {
                            ui.add_space(11.);
                            if gifts::visibility(ui, hidden) {
                                action = Some(Event::FromList(Box::new(Action::Present(
                                    gifts::Event::Edit(
                                        crate::telegram::peer_info::gifts::Edit::Show(id, false),
                                    ),
                                ))));
                            }
                        }
                    }
                    ui.add_space(if owner.is_some() { 4. } else { 16. });
                });
            if !gift.value_open {
                menu(ui, app, chat, &gift, area, &mut action);
            }
            ui.add_space(12.);
            let hidden = owner.filter(|v| v.1);
            if done_button(
                ui,
                width,
                22.,
                if hidden.is_some() {
                    "Добавить в профиль"
                } else {
                    "OK"
                },
            ) {
                action = if let Some((id, _)) = hidden {
                    Some(Event::FromList(Box::new(Action::Present(
                        gifts::Event::Edit(crate::telegram::peer_info::gifts::Edit::Show(id, true)),
                    ))))
                } else {
                    Some(Event::Close)
                };
            }
        },
    );
    if modal.should_close() {
        action = Some(Event::Close);
    }
    let url = format!("https://t.me/nft/{}", gift.slug);
    let mut command = None;
    match action {
        Some(Event::FromList(a)) => {
            if matches!(&*a, Action::Present(gifts::Event::Copied)) {
                gift.copied = Some((Instant::now(), "Ссылка скопирована в буфер обмена."));
            } else if matches!(&*a, Action::Present(gifts::Event::Manage(_, kind)) if *kind!=gifts::CommandKind::TakeOff)
            {
                app.peer_info.gift = Some(gift);
                apply(app, chat, *a);
                return;
            } else {
                apply(app, chat, *a);
                return;
            }
        }
        Some(Event::Close) if gift.value_open => {
            gift.value_open = false;
            gift.failure = None;
            gift.pending = None;
        }
        Some(Event::Close) => return,
        Some(Event::Value) => {
            gift.value_open = true;
            if gift.value.is_none() {
                command = Some(Request::GiftValue(gift.slug.clone()));
            }
        }
        Some(Event::Copy) => {
            root.ctx().copy_text(url);
            gift.copied = Some((Instant::now(), "Ссылка скопирована в буфер обмена."));
        }
        Some(Event::CopyAddress(address)) => {
            root.ctx().copy_text(address);
            gift.copied = Some((Instant::now(), "Адрес скопирован в буфер обмена."));
        }
        Some(Event::Explorer(link)) => {
            rich_text::TextLink::External(link).open(app);
        }
        Some(Event::Sender(id)) => {
            if let Some(sender) = app.peer_info.gifts.sender(id).cloned() {
                apply(app, &sender, Action::Chat);
                return;
            }
        }
        Some(Event::Owner) => {
            if let Some(peer) = person {
                app.peer_info.gift = Some(gift);
                let compact = peer.id > 0;
                open_card(app, peer, compact);
                return;
            }
        }
        Some(Event::Share) => {
            crate::ui::forwarding::share_link(app, url);
            return;
        }
        Some(Event::Status(id, kind)) => {
            app.peer_info.gift = Some(gift);
            gifts::start_management(app, chat, id, kind);
            return;
        }
        Some(Event::TakeOff) => {
            crate::ui::emoji_panel::status::from_menu(app, None);
            return;
        }
        Some(Event::Retry) => {
            gift.failure = None;
            command = Some(if gift.value_open {
                Request::GiftValue(gift.slug.clone())
            } else {
                let status_owner = (app.peer_info.mine
                    && app.peer_info.view == View::Details
                    && gift.index.is_none()
                    && chat.id == app.account.id)
                    .then_some(chat.id);
                Request::Gift {
                    slug: gift.slug.clone(),
                    status_owner,
                }
            });
        }
        None => {}
    }
    if let Some((start, message)) = gift.copied
        && show_notice(root, start, message)
    {
        gift.copied = None;
    }
    app.peer_info.gift = Some(gift);
    if let Some(requested) = command {
        request(app, chat.id, requested);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn address_is_one_segment_of_the_account_explorer() {
        assert_eq!(
            address_url("EQ_a-b", Some("https://example.com/view/")).as_deref(),
            Some("https://example.com/view/EQ_a-b")
        );
        for prefix in [
            "javascript:bad",
            "http://example.net/",
            "https://name@example.net",
            "https://example.net/?base=",
        ] {
            assert_eq!(
                address_url("0:AA", Some(prefix)).as_deref(),
                Some("https://tonviewer.com/0:AA")
            );
        }
        for address in [
            "",
            ".",
            "..",
            "abc?x",
            "path/other",
            "@anonymous",
            "gift#id",
            "gift%2fabc",
            &"0".repeat(256),
        ] {
            assert_eq!(address_url(address, None), None);
        }
    }
    #[test]
    fn permille_is_not_a_percentage_or_a_fixed_string() {
        let format = |permille| {
            rarity(&e::StarGiftAttributeRarity::Rarity(
                t::StarGiftAttributeRarity { permille },
            ))
        };
        assert_eq!(format(30), "3%");
        assert_eq!(format(3), "0.3%");
    }
}

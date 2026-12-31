use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Vec2};
use grammers_session::types::{PeerId, PeerRef};
use std::time::{Duration, Instant};

use super::super::{
    appearance::{
        divider_text, no_icon_settings_row, section_divider, subsection_title, toggle_row,
    },
    theme::{color, semibold},
};
use super::artwork::pill;
use super::{
    Gift, PremiumGiftOffer, Query, RAyugramApp, Request, SettingsPage, balance, field, is_premium,
    load_or_retry, request, show_error,
};
use crate::model::ChatKind;

#[derive(Clone)]
pub struct Target {
    id: i64,
    title: String,
    reference: Option<PeerRef>,
}

pub(in crate::ui) fn gift_to(app: &mut RAyugramApp, chat: &crate::model::Chat) {
    if app.store_settings.pending.contains_key(&Query::Send) || app.store_settings.uncertain_gift {
        return;
    }
    app.open_settings(SettingsPage::Gift);
    let state = &mut app.store_settings;
    state.pending.remove(&Query::GiftForm);
    state.gift_form = None;
    state.verify_gift = None;
    state.gift = None;
    state.sent = false;
    state.gift_for = Some(Target { id: chat.id, title: chat.title.clone(), reference: None });
}

#[derive(Clone)]
pub enum Selection {
    Star(Gift),
    Premium(PremiumGiftOffer),
}

impl Selection {
    fn title(&self) -> String {
        match self {
            Self::Star(gift) => gift.title.clone(),
            Self::Premium(offer) => format!("Telegram Premium · {} мес.", offer.months),
        }
    }

    fn cost(&self, upgrade: bool) -> i64 {
        match self {
            Self::Star(gift) => {
                gift.stars
                    + if upgrade {
                        gift.upgrade.unwrap_or_default()
                    } else {
                        0
                    }
            }
            Self::Premium(offer) => offer.stars,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Category {
    #[default]
    All,
    Limited,
    Upgradable,
    Birthday,
}

impl Category {
    fn matches(self, gift: &Gift) -> bool {
        match self {
            Self::All => true,
            Self::Limited => gift.remaining.is_some(),
            Self::Upgradable => gift.upgrade.is_some(),
            Self::Birthday => gift.birthday,
        }
    }
}

pub fn title(app: &RAyugramApp) -> Option<&'static str> {
    if app.store_settings.gift_form.is_some() {
        Some("Подтверждение")
    } else if app.store_settings.gift.is_some() {
        Some("Отправить подарок")
    } else if app.store_settings.gift_for.is_some() {
        Some("Подарки")
    } else {
        Some("Подарить Premium или звёзды")
    }
}

pub fn go_back(app: &mut RAyugramApp) -> bool {
    let state = &mut app.store_settings;
    if state.pending.contains_key(&Query::Send) || state.uncertain_gift {
        return true;
    }
    if state.verify_gift.take().is_some() || state.gift_form.take().is_some() {
        return true;
    }
    if state.gift.take().is_some() {
        state.pending.remove(&Query::GiftForm);
        return true;
    }
    state.sent = false;
    state.gift_for.take().is_some()
}

pub fn gift(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    balance(app);
    if app.store_settings.sent {
        divider_text(ui, "Подарок отправлен");
        if no_icon_settings_row(ui, "Отправить ещё", None, true).clicked() {
            app.store_settings.sent = false;
            app.store_settings.gift_for = None;
        }
        return;
    }
    let Some(recipient) = app.store_settings.gift_for.clone() else {
        pick_recipient(ui, app);
        return;
    };
    if let Some(form) = app.store_settings.gift_form.clone() {
        show_confirmation(ui, app, &recipient, form);
        return;
    }
    if let Some(url) = &app.store_settings.verify_gift {
        divider_text(
            ui,
            "Telegram запросил дополнительное подтверждение платежа.",
        );
        if no_icon_settings_row(ui, "Подтвердить платёж", None, true).clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
        if no_icon_settings_row(ui, "Вернуться к подаркам", None, true).clicked()
        {
            app.store_settings.verify_gift = None;
        }
        return;
    }
    if app.store_settings.pending.contains_key(&Query::Send) {
        ui.vertical_centered(|ui| {
            ui.spinner();
        });
        return;
    }
    if let Some(gift) = app.store_settings.gift.clone() {
        compose(ui, app, recipient, gift);
    } else {
        catalog(ui, app, &recipient);
    }
}

fn pick_recipient(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    ui.add_space(6.);
    field(
        ui,
        &mut app.store_settings.recipient_search,
        "Поиск людей для отправки подарка…",
        80,
        false,
    );
    ui.add_space(5.);
    let search = app
        .store_settings
        .recipient_search
        .trim()
        .trim_start_matches('@')
        .to_owned();
    let filter = search.to_lowercase();
    let previous = app.store_settings.recipient_requested.as_ref();
    if previous.is_none_or(|(old, _)| *old != search) {
        app.store_settings.recipient_requested = Some((search.clone(), Instant::now()));
        app.store_settings.pending.remove(&Query::GiftRecipients);
        app.store_settings.error.remove(&Query::GiftRecipients);
    }
    let loaded = app
        .store_settings
        .recipients
        .as_ref()
        .is_some_and(|(query, _)| *query == search);
    let debounce = !search.is_empty()
        && app
            .store_settings
            .recipient_requested
            .as_ref()
            .is_some_and(|(_, when)| when.elapsed() < Duration::from_millis(255));
    if !loaded {
        if debounce {
            ui.ctx().request_repaint_after(Duration::from_millis(260));
        } else if !app
            .store_settings
            .error
            .contains_key(&Query::GiftRecipients)
        {
            request(
                app,
                Query::GiftRecipients,
                Request::GiftRecipients(search.clone()),
            );
        }
    }
    let mut selected = None;
    if filter.is_empty()
        && app.account.id != 0
        && super::stars::person_row(
            ui,
            app,
            app.account.id,
            &app.account.name,
            "Купить подарок себе",
            None,
            color("windowSubTextFg"),
        )
        .clicked()
    {
        selected = Some(Target {
            id: app.account.id,
            title: app.account.name.clone(),
            reference: Some(PeerId::self_user().to_ambient_ref()),
        });
    }
    let mut shown = std::collections::HashSet::new();
    let mut frequent = false;
    for chat in app.chats.iter().chain(&app.archived_chats).filter(|chat| {
        chat.id != app.account.id
            && chat.id != 777000
            && chat.kind == ChatKind::Private
            && !chat.bot
            && (filter.is_empty()
                || chat.title.to_lowercase().contains(&filter)
                || chat
                    .username
                    .as_ref()
                    .is_some_and(|name| name.to_lowercase().contains(&filter)))
    }) {
        if !shown.insert(chat.id) {
            continue;
        }
        if !frequent && filter.is_empty() {
            section_divider(ui);
            subsection_title(ui, "Частые контакты");
            frequent = true;
        }
        let status = if chat.is_online() { "в сети" } else { "" };
        if super::stars::person_row(
            ui,
            app,
            chat.id,
            &chat.title,
            status,
            None,
            color("windowSubTextFg"),
        )
        .clicked()
        {
            selected = Some(Target {
                id: chat.id,
                title: chat.title.clone(),
                reference: None,
            });
            break;
        }
    }
    if let Some((query, peers)) = &app.store_settings.recipients
        && *query == search
    {
        let mut separated = false;
        for peer in peers.iter().filter(|peer| shown.insert(peer.id)) {
            if !separated {
                section_divider(ui);
                subsection_title(
                    ui,
                    if filter.is_empty() {
                        "Контакты"
                    } else {
                        "Глобальный поиск"
                    },
                );
                separated = true;
            }
            let subtitle = if peer.online {
                "в сети".into()
            } else {
                peer.username
                    .as_ref()
                    .map(|name| format!("@{name}"))
                    .unwrap_or_default()
            };
            if super::stars::person_row(
                ui,
                app,
                peer.id,
                &peer.title,
                &subtitle,
                None,
                color("windowSubTextFg"),
            )
            .clicked()
            {
                selected = Some(Target {
                    id: peer.id,
                    title: peer.title.clone(),
                    reference: Some(peer.reference),
                });
                break;
            }
        }
    }
    if let Some(selected) = selected {
        app.store_settings.gift_for = Some(selected);
        app.store_settings.gift_category = Category::All;
        app.store_settings.message.clear();
        app.store_settings.private = false;
        app.store_settings.include_upgrade = false;
        app.store_settings.error.remove(&Query::GiftForm);
        app.store_settings.error.remove(&Query::Send);
    } else if app
        .store_settings
        .pending
        .contains_key(&Query::GiftRecipients)
    {
        ui.vertical_centered(|ui| {
            ui.spinner();
        });
    } else if shown.is_empty() && !filter.is_empty() && loaded {
        divider_text(ui, "Пользователи не найдены");
    }
    if app
        .store_settings
        .error
        .contains_key(&Query::GiftRecipients)
    {
        show_error(ui, app, Query::GiftRecipients);
        if no_icon_settings_row(ui, "Повторить", None, true).clicked() {
            request(app, Query::GiftRecipients, Request::GiftRecipients(search));
        }
    }
}

fn catalog(ui: &mut egui::Ui, app: &mut RAyugramApp, recipient: &Target) {
    show_error(ui, app, Query::Send);
    let changed = super::stars::person_row(
        ui,
        app,
        recipient.id,
        &recipient.title,
        "Получатель",
        None,
        color("windowSubTextFg"),
    )
    .clicked();
    if changed {
        app.store_settings.gift_for = None;
        return;
    }
    if recipient.id != app.account.id && recipient.id > 0 {
        if let Some(offers) = &app.store_settings.premium_gifts {
            if !offers.is_empty() {
                subsection_title(ui, "Telegram Premium");
            }
            let mut select = None;
            for offer in offers {
                if no_icon_settings_row(
                    ui,
                    &format!("{} мес.", offer.months),
                    Some(&format!("{} ⭐", offer.stars)),
                    true,
                )
                .clicked()
                {
                    select = Some(Selection::Premium(offer.clone()));
                }
            }
            if let Some(select) = select {
                app.store_settings.gift = Some(select);
            }
        } else {
            load_or_retry(ui, app, Query::PremiumGifts, Request::PremiumGifts);
        }
    }
    section_divider(ui);
    subsection_title(ui, "Подарки за звёзды");
    let Some(gifts) = &app.store_settings.gifts else {
        load_or_retry(ui, app, Query::Gifts, Request::Gifts);
        return;
    };
    let mut category = app.store_settings.gift_category;
    ui.horizontal(|ui| {
        ui.add_space(12.);
        for (label, value) in [
            ("Все", Category::All),
            ("Лимитированные", Category::Limited),
            ("Улучшаемые", Category::Upgradable),
            ("Дни рождения", Category::Birthday),
        ] {
            if gifts.iter().any(|gift| value.matches(gift))
                && ui.selectable_label(category == value, label).clicked()
            {
                category = value;
            }
        }
    });
    app.store_settings.gift_category = category;
    let available = (ui.available_width() - 24.).max(120.);
    let card_width = (available - 16.) / 3.;
    let shown: Vec<_> = gifts.iter().filter(|gift| category.matches(gift)).collect();
    let premium = is_premium(app);
    let mut picked = None;
    let mut downloads = Vec::new();
    let limit = 3usize.saturating_sub(
        app.store_settings
            .pending
            .keys()
            .filter(|query| matches!(query, Query::GiftArtwork(_)))
            .count(),
    );
    for row in shown.chunks(3) {
        ui.horizontal(|ui| {
            ui.add_space(12.);
            for gift in row {
                let enabled = !gift.premium || premium;
                let response = ui.allocate_response(
                    egui::vec2(card_width, 117.),
                    if enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                if !ui.is_rect_visible(response.rect) {
                    continue;
                }
                let rect = response.rect.shrink(2.);
                let bg = if response.hovered() && enabled {
                    "windowBgRipple"
                } else {
                    "windowBgOver"
                };
                ui.painter().rect_filled(rect, 10, color(bg));
                let art = Rect::from_center_size(
                    rect.center_top() + egui::vec2(0., 38.),
                    Vec2::splat(62.),
                );
                if let Some(image) = app.store_settings.gift_images.get(&gift.id) {
                    let key = egui::Id::unique(("settings-gift-art", app.account.id, gift.id));
                    let texture = ui
                        .data(|data| data.get_temp::<egui::TextureHandle>(key))
                        .unwrap_or_else(|| {
                            let texture = super::super::assets::load_image(
                                ui.ctx(),
                                "settings-gift-art",
                                (**image).clone(),
                            );
                            ui.data_mut(|data| data.insert_temp(key, texture.clone()));
                            texture
                        });
                    super::super::paint_icon(ui.painter(), &texture, art, Color32::WHITE);
                } else {
                    let query = Query::GiftArtwork(gift.id);
                    if downloads.len() < limit
                        && !app.store_settings.pending.contains_key(&query)
                        && !app.store_settings.error.contains_key(&query)
                    {
                        downloads.push((gift.id, gift.sticker.clone()));
                    }
                    if !gift.emoji.is_empty() {
                        ui.painter().text(
                            art.center(),
                            Align2::CENTER_CENTER,
                            &gift.emoji,
                            FontId::proportional(30.),
                            color("windowBoldFg"),
                        );
                    }
                }
                let price = format!("{} ⭐", gift.stars);
                ui.painter().text(
                    rect.center_bottom() - egui::vec2(0., 26.),
                    Align2::CENTER_CENTER,
                    price,
                    semibold(13.),
                    color(if enabled {
                        "windowBoldFg"
                    } else {
                        "windowSubTextFg"
                    }),
                );
                let badge = if !enabled {
                    "Premium".into()
                } else {
                    gift.remaining
                        .map(|amount| format!("Осталось {amount}"))
                        .unwrap_or_default()
                };
                if !badge.is_empty() {
                    ui.painter().text(
                        rect.center_bottom() - egui::vec2(0., 9.),
                        Align2::CENTER_CENTER,
                        badge,
                        FontId::proportional(10.),
                        color("windowSubTextFg"),
                    );
                }
                if response
                    .on_hover_text(&gift.title)
                    .on_hover_cursor(if enabled {
                        egui::CursorIcon::PointingHand
                    } else {
                        egui::CursorIcon::Default
                    })
                    .clicked()
                {
                    picked = Some(Selection::Star((*gift).clone()));
                }
            }
        });
    }
    for (id, document) in downloads {
        request(
            app,
            Query::GiftArtwork(id),
            Request::GiftArtwork { id, document },
        );
    }
    if let Some(picked) = picked {
        app.store_settings.gift = Some(picked);
        app.store_settings.include_upgrade = false;
    }
    if app.store_settings.gifts.as_ref().is_some_and(Vec::is_empty) {
        divider_text(ui, "Сейчас нет доступных подарков");
    }
}

fn compose(ui: &mut egui::Ui, app: &mut RAyugramApp, recipient: Target, gift: Selection) {
    let title = gift.title();
    subsection_title(ui, &title);
    divider_text(
        ui,
        &format!("Получатель · {}", app.display_text(&recipient.title)),
    );
    field(
        ui,
        &mut app.store_settings.message,
        "Добавить сообщение",
        255,
        true,
    );
    if let Selection::Star(gift) = &gift {
        toggle_row(ui, "Скрыть моё имя", &mut app.store_settings.private, true);
        if let Some(upgrade) = gift.upgrade {
            toggle_row(
                ui,
                &format!("Оплатить улучшение · {upgrade} ⭐"),
                &mut app.store_settings.include_upgrade,
                true,
            );
        }
    }
    show_error(ui, app, Query::GiftForm);
    show_error(ui, app, Query::Send);
    let cost = gift.cost(app.store_settings.include_upgrade);
    let label = format!("Продолжить · {cost} ⭐");
    let enabled = !app.store_settings.pending.contains_key(&Query::GiftForm)
        && app.store_settings.message.encode_utf16().count() <= 255;
    let proceed = ui
        .vertical_centered(|ui| {
            ui.add_space(12.);
            pill(
                ui,
                &label,
                (ui.available_width() - 44.).max(100.),
                40.,
                false,
                enabled,
            )
            .clicked()
        })
        .inner;
    if proceed {
        let message = app.store_settings.message.clone();
        let action = match gift {
            Selection::Star(gift) => Request::GiftForm {
                recipient: recipient.id,
                reference: recipient.reference,
                gift,
                message,
                private: app.store_settings.private,
                include_upgrade: app.store_settings.include_upgrade,
            },
            Selection::Premium(offer) => Request::PremiumGiftForm {
                recipient: recipient.id,
                reference: recipient.reference,
                offer,
                message,
            },
        };
        request(app, Query::GiftForm, action);
    }
    if no_icon_settings_row(ui, "Выбрать другой подарок", None, true).clicked()
    {
        app.store_settings.gift = None;
        app.store_settings.pending.remove(&Query::GiftForm);
    }
}

fn show_confirmation(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    recipient: &Target,
    form: super::GiftForm,
) {
    let hint = format!("{} ⭐", form.total);
    subsection_title(ui, &form.title);
    divider_text(
        ui,
        &format!("Получатель · {}", app.display_text(&recipient.title)),
    );
    let current = app
        .store_settings
        .balance
        .as_deref()
        .and_then(|text| text.split(',').next()?.parse::<i64>().ok());
    if let Some(balance) = current {
        divider_text(ui, &format!("Ваш баланс · {balance} ⭐"));
    }
    let pending = app.store_settings.pending.contains_key(&Query::Send);
    let uncertain = app.store_settings.uncertain_gift;
    let shortage = !uncertain && current.is_some_and(|balance| balance < form.total);
    if uncertain {
        divider_text(
            ui,
            "Telegram пока не подтвердил отправку. Повторите запрос с теми же данными платежа.",
        );
    }
    let label = if pending {
        "Проверяем платёж…".into()
    } else if uncertain {
        "Проверить отправку".into()
    } else if shortage {
        "Пополнить баланс".into()
    } else {
        format!("Отправить за {hint}")
    };
    let confirmed = ui
        .vertical_centered(|ui| {
            ui.add_space(10.);
            pill(
                ui,
                &label,
                (ui.available_width() - 44.).max(100.),
                40.,
                false,
                form.recipient == recipient.id && !pending,
            )
            .clicked()
        })
        .inner;
    if confirmed {
        if shortage {
            app.store_settings.gift_form = None;
            app.store_settings.required_stars = Some(form.total);
            app.open_settings(SettingsPage::Topup);
        } else {
            // Telegram treats another request with this form ID as the same payment.
            request(app, Query::Send, Request::SendGift(form));
        }
    }
    if !uncertain && no_icon_settings_row(ui, "Отмена", None, !pending).clicked() {
        app.store_settings.gift_form = None;
    }
}

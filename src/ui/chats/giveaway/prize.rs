//! PremiumGift in HistoryView::ServiceBox. A service award has no time
//! badge or extra service label. Only its sticker and button follow the link.
use super::super::{
    MSG_SERVICE_MARGIN, inline_reactions::InlineReactions, message_context_menu, service_width,
};
use super::*;
use crate::ui::settings_store;
use data::{Notice, Prize, Reward};

#[cfg(test)]
mod tests;

pub(super) fn current(app: &App, key: Key, expected: Prize) -> Option<&Message> {
    if app.ayu.streamer_mode
        || app.extras.rendering_shot
        || key.1 <= 0
        || app.selected_chat != Some(key.0)
        || app.extras.hidden(key.0, key.1)
    {
        return None;
    }
    app.message(key.0, key.1)
        .filter(|m| m.is_service && !m.local_deleted && m.notice == Some(Notice::Prize(expected)))
}

pub(super) fn receive(app: &mut App, key: Key, prize: Prize, result: Result<Page, String>) {
    if current(app, key, prize).is_none() {
        return;
    }
    let (gift, receipt) = match (prize.reward, result) {
        (Reward::Premium { .. }, Ok(Page::Giveaway(Reply::Gift(gift))))
            if !gift.slug.is_empty() =>
        {
            (Some(gift), None)
        }
        (Reward::Stars { .. }, Ok(Page::Giveaway(Reply::StarsReceipt(id)))) if !id.is_empty() => {
            (None, Some(id))
        }
        (kind, _) => {
            let message = if matches!(kind, Reward::Premium { .. }) {
                tr("lng_gift_link_expired", "Срок действия ссылки истёк.")
            } else {
                tr("lng_message_not_found", "Сообщение не найдено")
            };
            app.status_notice = Some((message.into(), Instant::now()));
            return;
        }
    };
    app.channel_tools.giveaways.dialog = Some(details::Dialog {
        key,
        origin: details::Origin::Prize(prize, receipt),
        gift,
        error: None,
    });
}

fn subtitle(prize: Prize, name: &str) -> String {
    let about = prize.about(&format!("**{}**", literal(name)));
    let reward = match prize.reward {
        Reward::Stars { count, .. } => tr("lng_prize_credits", "Ваш приз — {amount}.")
            .replace("{amount}", &stars("lng_prize_credits_amount", count)),
        Reward::Premium { days, via_giveaway } => {
            let text = if prize.unclaimed {
                tr(
                    "lng_prize_unclaimed_duration",
                    "Этот приз — подписка **Telegram Premium** {duration}.",
                )
            } else if via_giveaway {
                tr(
                    "lng_prize_duration",
                    "Ваш приз — подписка **Telegram Premium** {duration}.",
                )
            } else {
                tr(
                    "lng_prize_gift_duration",
                    "Ваш подарок — подписка **Telegram Premium** {duration}.",
                )
            };
            text.replace("{duration}", &format!("**{}**", data::duration(days)))
        }
    };
    format!("{about}\n\n{reward}")
}

pub(in crate::ui::chats) fn show(
    ui: &mut egui::Ui,
    app: &App,
    chat: &Chat,
    m: &Message,
    wide: bool,
    prize: Prize,
    actions: &mut Vec<MainAction>,
) {
    let key = (chat.id, m.id);
    let state = &app.channel_tools.giveaways;
    let name = peer_name(app, prize.channel).filter(|s| !s.is_empty());
    let width = service_width(ui.available_width(), wide);
    let inner = (width - MSG_SERVICE_MARGIN[0] - MSG_SERVICE_MARGIN[2]).max(1.);
    let w = 224_f32.min(inner);
    let fg = color("msgServiceFg");
    let paragraph = |text: &str, em, height| {
        let mut job = format_job(text, em, height, fg);
        job.halign = Align::Center;
        job.wrap.max_width = (w - 22.).max(1.);
        ui.painter().layout_job(job)
    };
    let title = paragraph(&format!("**{}**", prize.title()), 14., 19.);
    let body = paragraph(
        &subtitle(
            prize,
            name.unwrap_or(if state.peer_retry.contains_key(&key) {
                tr("lng_profile_channel", "Канал")
            } else {
                tr("lng_contacts_loading", "Загрузка…")
            }),
        ),
        12.,
        16.,
    );
    let label = match prize.reward {
        Reward::Premium { .. } => tr("lng_prize_open", "Открыть подарочную ссылку"),
        Reward::Stars { .. } => tr("lng_view_button_giftcode", "Открыть"),
    };
    let (text, advance) =
        widgets::pixel_line(ui.painter(), label, semibold(13.), (w - 32.).max(1.), 1);
    let title_y = -19. + 140. + 24.;
    let body_y = title_y + title.size().y + 7.;
    let height = body_y + body.size().y + 10. + 30. + 20.;
    let reactions = InlineReactions::new(ui, app, chat, m);
    let extra = if reactions.is_empty() {
        0.
    } else {
        5. + reactions.height(inner, 0., 0.)
    };
    let (area, _) = ui.allocate_exact_size(
        vec2(
            width,
            MSG_SERVICE_MARGIN[1] + 4. + height + extra + MSG_SERVICE_MARGIN[3],
        ),
        Sense::hover(),
    );
    if !ui.is_rect_visible(area) {
        return;
    }
    let center = area.center().x;
    let top = area.top() + MSG_SERVICE_MARGIN[1] + 4.;
    let card = Rect::from_min_size(pos2((center - w / 2.).floor(), top), vec2(w, height));
    let sticker =
        Rect::from_center_size(card.center_top() + vec2(0., -19. + 70.), Vec2::splat(140.));
    let button = Rect::from_center_size(
        card.center_bottom() - vec2(0., 35.),
        vec2((32. + advance).min(w), 30.),
    );
    let active = !m.local_deleted && m.id > 0 && !app.extras.rendering_shot;
    let now = Instant::now();
    if active && name.is_none() && !state.peer_retry.get(&key).is_some_and(|&t| t > now) {
        actions.push(MainAction::Giveaway(
            key,
            Request::Participants(key.1, vec![prize.channel]),
        ));
    }
    let bg = color("msgServiceBg");
    ui.painter().rect_filled(card, 20., bg);
    ui.painter()
        .galley(card.center_top() + vec2(0., title_y), title, fg);
    ui.painter()
        .galley(card.center_top() + vec2(0., body_y), body, fg);
    ui.painter().rect_filled(button, 15., bg);
    if !app.extras.rendering_shot {
        settings_store::artwork::prize_button_stars(ui, button, fg);
    }
    ui.painter()
        .galley(button.center() - vec2(advance / 2., 9.), text, fg);
    let art = prize.artwork();
    if let Some(picture) = state.pictures.get(&art) {
        picture.paint(ui, app, key, sticker, false);
    } else if active && !state.picture_retry.get(&art).is_some_and(|&t| t > now) {
        actions.push(MainAction::Giveaway(key, Request::Picture(art)));
    }
    if !active {
        return;
    }
    let rect =
        super::super::service::Layout::hit_rect(area.left(), top - 4., width, height + extra + 4.);
    let response = ui.interact(
        rect,
        ui.scope_id().with(("service-notice", chat.id, m.id)),
        Sense::click(),
    );
    if response.hovered()
        && let Some(pos) = response.hover_pos()
        && (sticker.contains(pos) || button.contains(pos))
    {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        if response.is_pointer_button_down_on() && button.contains(pos) {
            ui.painter()
                .rect_filled(button, 15., fg.gamma_multiply(0.12));
        }
        if response.clicked() && !state.busy_gift() {
            actions.push(MainAction::Giveaway(key, Request::OpenPrize(key.1, prize)));
        }
    }
    if extra > 0. {
        reactions.paint_outside(
            ui,
            app,
            chat,
            m,
            rect.with_min_y(card.bottom() + 5.),
            actions,
        );
    }
    message_context_menu(&response, app, chat, m, actions);
}

// Settings::CreditsPrizeBox is the ordinary Stars transaction receipt,
// with the giveaway sender and original post added to the table.
pub(super) fn receipt(
    root: &egui::Ui,
    app: &mut App,
    key: Key,
    prize: Prize,
    date: i64,
    transaction: &str,
) -> bool {
    let Reward::Stars { count, post } = prize.reward else {
        return false;
    };
    let Ok(date) = i32::try_from(date) else {
        return false;
    };
    let screen = crate::ui::window::body_rect(root);
    let id = egui::Id::unique(("prize-receipt", key));
    let mut examples = false;
    let mut close = false;
    let channel = peer_name(app, prize.channel)
        .unwrap_or(tr("lng_profile_channel", "Канал"))
        .to_owned();
    let modal = egui::Modal::new(id)
        .area(
            egui::Modal::default_area(id)
                .constrain_to(screen)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO),
        )
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(root.ctx(), |ui| {
            ui.set_width((screen.width() - 20.).clamp(1., 364.));
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            crate::ui::scroll::vertical(ui, id.with("body"), false)
                .auto_shrink([false, true])
                .max_height((screen.height() - 118.).max(80.))
                .show(ui, |ui| {
                    let (cover, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 105.), Sense::hover());
                    if let Some(picture) =
                        app.channel_tools.giveaways.pictures.get(&prize.artwork())
                    {
                        let rect = Rect::from_center_size(
                            cover.center_top() + vec2(0., 55.),
                            Vec2::splat(150.),
                        );
                        picture.paint(ui, app, key, rect, false);
                    }
                    ui.add_space(16.);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            egui::RichText::new(tr(
                                "lng_credits_box_history_entry_giveaway_name",
                                "Полученный приз",
                            ))
                            .font(semibold(16.))
                            .color(color("boxTitleFg")),
                        );
                    });
                    ui.add_space(4.);
                    settings_store::prize_value(
                        ui,
                        &format!("+{}", super::super::decimal_count(count)),
                    );
                    ui.add_space(8.);
                    let intro = tr(
                        "lng_credits_box_history_entry_gift_in_about",
                        "Звёздами можно оплачивать контент и услуги в Telegram. {link}",
                    );
                    let link = tr(
                        "lng_credits_box_history_entry_gift_about_link",
                        "Примеры {emoji}",
                    )
                    .replace("{emoji}", "›");
                    ui.vertical_centered(|ui| {
                        let mut job = format_job(
                            intro.replace("{link}", "").trim(),
                            13.,
                            18.,
                            color("boxTextFg"),
                        );
                        job.halign = Align::Center;
                        job.wrap.max_width = (ui.available_width() - 48.).max(1.);
                        let text = ui.painter().layout_job(job);
                        let (rect, _) = ui.allocate_exact_size(
                            vec2(ui.available_width(), text.size().y),
                            Sense::hover(),
                        );
                        ui.painter()
                            .galley(rect.center_top(), text, color("boxTextFg"));
                        examples = ui
                            .link(
                                egui::RichText::new(link)
                                    .size(13.)
                                    .color(color("windowActiveTextFg")),
                            )
                            .clicked();
                    });
                    settings_store::prize_table(
                        ui,
                        app,
                        prize.channel,
                        &channel,
                        post,
                        count,
                        date,
                        transaction,
                    );
                    ui.add_space(12.);
                    settings_store::credits_terms(ui);
                });
            ui.add_space(15.);
            ui.vertical_centered(|ui| close = settings_store::receipt_ok(ui));
            ui.add_space(22.);
        });
    if examples && !app.channel_tools.giveaways.examples_open {
        app.channel_tools.giveaways.examples_open = true;
        if app.channel_tools.giveaways.examples.is_none() {
            request(app, key, Request::Examples);
        }
    }
    if app.channel_tools.giveaways.examples_open {
        return examples_box(root, app, id.with("examples"), screen);
    }
    let keep = !close && !modal.should_close();
    if !keep {
        settings_store::clear_receipt_toast(app);
    }
    keep
}

fn examples_box(root: &egui::Ui, app: &mut App, id: egui::Id, screen: Rect) -> bool {
    use crate::telegram::directory::{Destination, PeerTarget};
    use crate::ui::history_menu;
    let mut chosen = None;
    let mut close = false;
    let bots = app.channel_tools.giveaways.examples.as_deref();
    let modal = egui::Modal::new(id)
        .area(
            egui::Modal::default_area(id)
                .constrain_to(screen)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO),
        )
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(root.ctx(), |ui| {
            ui.set_width((screen.width() - 20.).clamp(1., 364.));
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            history_menu::dialog_heading(
                ui,
                tr("lng_credits_box_history_entry_gift_examples", "Примеры"),
            );
            let n = bots.map_or(0, |r| r.len());
            if n == 0 {
                let caption = if bots.is_none() {
                    tr("lng_contacts_loading", "Загрузка…")
                } else {
                    tr("lng_search_no_results", "Ничего не найдено")
                };
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 80.), Sense::hover());
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    caption,
                    FontId::proportional(13.),
                    color("windowSubTextFg"),
                );
            } else {
                let key = id.with("cursor");
                let mut cursor = ui
                    .data(|data| data.get_temp::<usize>(key))
                    .filter(|&i| i < n);
                let (up, down, enter) = ui.input(|i| {
                    (
                        i.key_pressed(egui::Key::ArrowUp),
                        i.key_pressed(egui::Key::ArrowDown),
                        i.key_pressed(egui::Key::Enter),
                    )
                });
                if up || down {
                    let index = if up {
                        cursor.map_or(n - 1, |i| (i + n - 1) % n)
                    } else {
                        cursor.map_or(0, |i| (i + 1) % n)
                    };
                    cursor = Some(index);
                    ui.data_mut(|d| d.insert_temp(key, index));
                }
                crate::ui::scroll::vertical(ui, id.with("list"), false)
                    .auto_shrink([false, true])
                    .max_height((screen.height() - 150.).clamp(56., 560.))
                    .show(ui, |ui| {
                        for (i, bot) in bots.unwrap_or_default().iter().enumerate() {
                            let selected = cursor == Some(i);
                            if super::super::dialog_list::search::example_row(
                                ui,
                                app,
                                bot,
                                selected,
                                up || down,
                            ) || (enter && selected)
                            {
                                chosen = Some((bot.id, bot.title.clone(), bot.bot_has_main_app));
                            }
                        }
                    });
            }
            close =
                history_menu::footer(ui, tr("lng_close", "Закрыть"), false, false, false, true).0;
        });
    if let Some((bot, title, main)) = chosen {
        if main {
            super::super::bot_keyboard::open_main(app, bot, title);
        } else {
            app.open_peer_link(PeerTarget::Id(bot), Destination::Profile);
        }
        settings_store::clear_receipt_toast(app);
        return false;
    }
    if close || modal.should_close() {
        app.channel_tools.giveaways.examples_open = false;
        root.ctx()
            .data_mut(|d| d.remove::<usize>(id.with("cursor")));
    }
    true
}

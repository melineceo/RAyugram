//! AyuGram payments_non_panel_process, SendCreditsBox and ReceiptCreditsBox.
use super::*;
use crate::telegram::store_settings::{
    StarsCheckout, StarsPaymentResult,
    bot_payments::{Receipt, Source, label},
};
use star_actions::{checkout, discard, reset_payment};

#[derive(Default)]
pub(in crate::ui::settings_store) struct BotInvoice {
    pub(super) source: Option<Source>,
    owner: Option<egui::ViewportId>,
    pub(in crate::ui::settings_store) receipt: Option<Box<Receipt>>,
    topping_up: bool,
}

pub(in crate::ui) fn open_invoice(app: &mut RAyugramApp, source: Source) -> bool {
    let store = &app.store_settings;
    if store.bot_invoice.source.is_some()
        || store.stars_actions.has_modal()
        || store.pending.contains_key(&Query::SubmitStarsPayment)
        || store.pending.contains_key(&Query::StarsPayment)
    {
        return false;
    }
    app.store_settings.bot_invoice.source = Some(source.clone());
    load(app, source);
    true
}
#[cfg(windows)]
pub(in crate::ui) fn open_mini_invoice(
    app: &mut RAyugramApp,
    slug: &str,
    owner: egui::ViewportId,
) -> bool {
    if !crate::telegram::store_settings::bot_payments::valid_slug(slug)
        || !open_invoice(app, Source::Slug(slug.into()))
    {
        return false;
    }
    app.store_settings.bot_invoice.owner = Some(owner);
    true
}

// Keep the web app alive. Only a provider checkout (including a top-up)
// gets a separate panel. Stars confirmation belongs to the calling viewport.
pub(in crate::ui) fn invoice_viewport(app: &RAyugramApp) -> egui::ViewportId {
    let store = &app.store_settings;
    if store.stars_actions.checkout.needs_window() {
        egui::ViewportId::ROOT
    } else {
        store.bot_invoice.owner.unwrap_or(egui::ViewportId::ROOT)
    }
}

fn load(app: &mut RAyugramApp, source: Source) {
    let dark = app.context.global_style().visuals.dark_mode;
    request(app, Query::BotInvoice, Request::BotInvoice { source, dark });
}
fn finish(app: &mut RAyugramApp, status: &'static str) -> Option<&'static str> {
    let invoice = std::mem::take(&mut app.store_settings.bot_invoice);
    discard(app, Query::BotInvoice);
    discard(app, Query::SubmitStarsPayment);
    reset_payment(app);
    if let Some(Source::Giveaway(order)) = invoice.source {
        // The channel's own form consumes this result. It has no web app owner.
        crate::ui::peer_info::boosts::checkout_finished(app, &order, status);
        return None;
    }
    Some(status)
}

// The checkout is scoped to this account and this immutable invoice. A late load
// after Esc no longer has a matching request token in settings_store::receive.
pub(in crate::ui) fn show_invoice(root: &egui::Ui, app: &mut RAyugramApp) -> Option<&'static str> {
    let source = app.store_settings.bot_invoice.source.clone()?;
    if root.ctx().viewport_id() != invoice_viewport(app) {
        return None;
    }
    if app.store_settings.bot_invoice.topping_up {
        star_actions::show_modal(root, app);
        if !app.store_settings.stars_actions.has_modal() {
            app.store_settings.bot_invoice.topping_up = false;
            app.store_settings.required_stars = None;
            load(app, source);
        }
        return None;
    }
    if let Some(receipt) = app.store_settings.bot_invoice.receipt.clone() {
        if show_receipt(root, app, &receipt) {
            return finish(app, "paid");
        }
        return None;
    }
    let pending = app
        .store_settings
        .pending
        .contains_key(&Query::SubmitStarsPayment);
    let result = app.store_settings.stars_actions.checkout.result.clone();
    if !pending
        && result.is_none()
        && let Source::Message { chat, id, invoice } = &source
        && app
            .message(*chat, *id)
            .is_none_or(|m| m.local_deleted || m.invoice.as_ref() != Some(invoice))
    {
        return finish(app, "cancelled");
    }
    if !pending && matches!(result, Some(StarsPaymentResult::Paid)) {
        return finish(app, "paid");
    }
    if app.store_settings.stars_actions.checkout.form.is_some() {
        let failed = app
            .store_settings
            .error
            .contains_key(&Query::SubmitStarsPayment);
        checkout::show(root, app);
        let store = &app.store_settings;
        if store.stars_actions.checkout.form.is_none() && !store.bot_invoice.topping_up {
            return finish(
                app,
                match result {
                    Some(StarsPaymentResult::Paid) => "paid",
                    Some(StarsPaymentResult::Verify(_) | StarsPaymentResult::Unknown) => "pending",
                    None if failed => "failed",
                    None => "cancelled",
                },
            );
        }
        return None;
    }
    let error = app.store_settings.error.get(&Query::BotInvoice);
    let modal = details_modal(root, "bot-invoice-load", |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(20.);
            if let Some(error) = error {
                divider_text(ui, error);
            } else {
                ui.spinner();
            }
            ui.add_space(16.);
            if blue_button(
                ui,
                if error.is_some() {
                    "Закрыть"
                } else {
                    "Отмена"
                },
                ui.available_width() - 44.,
                false,
                true,
            )
            .clicked()
            {
                ui.close();
            }
            ui.add_space(20.);
        });
    });
    if modal.should_close() {
        return finish(
            app,
            if error.is_some() {
                "failed"
            } else {
                "cancelled"
            },
        );
    }
    None
}

fn show_receipt(root: &egui::Ui, app: &mut RAyugramApp, receipt: &Receipt) -> bool {
    match receipt {
        Receipt::Stars(tx) => transaction_details(root, app, tx),
        Receipt::Card {
            title,
            description,
            seller,
            bot,
            date,
            total,
            method,
            test,
        } => details_modal(root, "bot-card-receipt", |ui| {
            details_avatar(ui, app, seller, Some(*bot));
            ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new(if *test {
                        "Тестовый чек"
                    } else {
                        "Чек"
                    })
                    .font(semibold(16.)),
                );
                ui.label(title);
                if !description.is_empty() {
                    ui.label(description);
                }
            });
            details_table(
                ui,
                "invoice-card-rows",
                &[
                    ("Получатель", seller),
                    ("Дата", &date_text(*date, false)),
                    ("Способ оплаты", method),
                    ("Итого", total),
                ],
                None,
            );
            ui.vertical_centered(|ui| {
                ui.add_space(16.);
                if blue_button(ui, "ОК", ui.available_width() - 44., false, true).clicked() {
                    ui.close();
                }
                ui.add_space(20.);
            });
        })
        .should_close(),
    }
}

#[derive(PartialEq, Eq, Default)]
enum Action {
    #[default]
    None,
    Close,
    Topup,
    Pay,
}
pub(super) fn confirm(
    root: &egui::Ui,
    app: &mut RAyugramApp,
    form: &StarsCheckout,
    pending: bool,
) -> bool {
    let Some((available, balance)) = &form.balance else {
        return false;
    };
    let result = app.store_settings.stars_actions.checkout.result.clone();
    let error = app
        .store_settings
        .error
        .get(&Query::SubmitStarsPayment)
        .cloned();
    let enough = *available >= form.total;
    let subscription = form.subscription_period.is_some();
    let modal = details_modal(root, "bot-stars-confirmation", |ui| {
        let (cover, _) = ui.allocate_exact_size(vec2(ui.available_width(), 120.), Sense::hover());
        let header = Rect::from_min_size(cover.min, vec2(cover.width(), 50.));
        let avatar = Rect::from_center_size(cover.center() + vec2(0., 20.), Vec2::splat(80.));
        super::super::artwork::invoice_stars(ui, cover, avatar);
        let text = ui
            .painter()
            .layout_no_wrap(balance.clone(), semibold(14.), color("windowFg"));
        amount_at(ui, header.left_center() + vec2(20., 0.), text, true);
        let mut action = if checkout::icon_close(ui, header, !pending) {
            Action::Close
        } else {
            Action::None
        };
        if let Some(texture) = app.store_settings.stars_actions.checkout.artwork(ui) {
            egui::Image::new(egui::load::SizedTexture::new(texture.id(), avatar.size()))
                .corner_radius(12)
                .paint_at(ui, avatar);
        } else {
            app.request_avatar(form.bot);
            crate::ui::widgets::avatar(
                ui,
                avatar,
                app.avatar_for(form.bot),
                &form.seller,
                form.bot,
            );
        }
        if subscription {
            let text = ui.painter().layout_no_wrap(
                form.total.to_string(),
                semibold(13.),
                color("premiumButtonFg"),
            );
            let badge =
                Rect::from_center_size(avatar.center_bottom(), vec2(text.size().x + 32., 22.));
            ui.painter().rect_filled(badge, 11., color("creditsBg3"));
            draw_source_star(
                ui,
                Rect::from_center_size(badge.left_center() + vec2(13., 0.), Vec2::splat(13.)),
                "credits-subscribe",
                StarFill::White,
            );
            ui.painter().galley(
                badge.left_center() + vec2(21., -text.size().y * 0.5),
                text,
                color("premiumButtonFg"),
            );
            ui.add_space(16.);
        }
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(22, 0))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(10.);
                    let confirm_title =
                        label("lng_credits_box_out_title", 0, "Подтвердите покупку", &[]);
                    let title = match result {
                        Some(StarsPaymentResult::Paid) => "Платёж выполнен",
                        Some(_) => "Статус платежа уточняется",
                        None if form.test => "Тестовый платёж",
                        None if subscription => &form.title,
                        None => confirm_title.as_str(),
                    };
                    ui.label(egui::RichText::new(title).font(semibold(16.)));
                    ui.add_space(10.);
                    let description = if result.is_none() && subscription {
                        label(
                            "lng_credits_box_out_subscription_bot",
                            form.total,
                            "Подписаться на «{title}» у {recipient} за {count} ⭐ в месяц?",
                            &[("title", &form.title), ("recipient", &form.seller)],
                        )
                    } else if result.is_none() {
                        label(
                            "lng_credits_box_out_sure",
                            form.total,
                            "Купить «{text}» у {bot} за {count} ⭐?",
                            &[("text", &form.title), ("bot", &form.seller)],
                        )
                    } else {
                        format!("«{}» · {}\n{} ⭐", form.title, form.seller, form.total)
                    };
                    crate::ui::scroll::vertical(ui, "bot-stars-description", false)
                        .max_height((ui.ctx().content_rect().height() - 380.).clamp(60., 160.))
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new(description.trim()).size(14.));
                        });
                    if result.is_none() && !enough {
                        ui.label(format!(
                            "Необходимо ещё {} ⭐",
                            form.total.saturating_sub(*available)
                        ));
                    }
                    if let Some(error) = &error {
                        ui.label(egui::RichText::new(error).color(color("attentionButtonFg")));
                    }
                    ui.add_space(20.);
                    let label = if result.is_some() || error.is_some() {
                        "ОК".into()
                    } else if pending {
                        String::new()
                    } else if !enough {
                        "Пополнить баланс".into()
                    } else if subscription {
                        label(
                            "lng_credits_box_out_subscription_confirm",
                            form.total,
                            "Подписаться за {emoji} {count} в месяц",
                            &[],
                        )
                    } else {
                        label(
                            "lng_credits_box_out_confirm",
                            form.total,
                            "Заплатить {emoji} {count}",
                            &[],
                        )
                    };
                    let pay =
                        blue_button_sized(ui, &label, ui.available_width(), 42., false, !pending);
                    if pending {
                        ui.put(
                            Rect::from_center_size(pay.rect.center(), Vec2::splat(21.)),
                            egui::Spinner::new().size(21.),
                        );
                    }
                    if pay.clicked() {
                        action = if result.is_some() || error.is_some() {
                            Action::Close
                        } else if enough {
                            Action::Pay
                        } else {
                            Action::Topup
                        };
                    }
                    if subscription || form.terms.is_some() {
                        ui.add_space(10.);
                        ui.hyperlink_to(
                            "Пользовательское соглашение",
                            form.terms
                                .as_deref()
                                .unwrap_or("https://telegram.org/tos/stars"),
                        );
                    }
                    ui.add_space(22.);
                });
            });
        action
    });
    if pending {
        return true;
    }
    let action = if modal.should_close() {
        Action::Close
    } else {
        modal.inner
    };
    match action {
        Action::Close => reset_payment(app),
        Action::Topup => {
            app.store_settings.bot_invoice.topping_up = true;
            star_actions::open_topup(app);
            app.store_settings.required_stars = Some(form.total);
            app.store_settings.balance = Some(balance.clone());
        }
        Action::Pay if result.is_none() && error.is_none() => {
            if let Some(payload) = form.authorize(None) {
                request(
                    app,
                    Query::SubmitStarsPayment,
                    Request::SubmitStarsPayment(payload),
                );
            }
        }
        _ => (),
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::store_settings::{Reply, bot_payments::sample_stars};
    use egui::{Event, Key, Modifiers};

    fn frame(ctx: &egui::Context, app: &mut RAyugramApp, escape: bool) -> Option<&'static str> {
        let events = if escape {
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]
        } else {
            vec![]
        };
        let mut result = None;
        let mut out = ctx.run_ui(
            egui::RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(802., 656.))),
                ..Default::default()
            },
            |ui| result = show_invoice(ui, app),
        );
        out.textures_delta.clear();
        result
    }
    #[test]
    fn cancellation_drops_late_form_and_refuses_second_invoice() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        assert!(open_invoice(&mut app, Source::Slug("first".into())));
        assert!(!open_invoice(&mut app, Source::Slug("other".into())));
        app.store_settings.error.clear();
        app.store_settings.pending.insert(Query::BotInvoice, 30);
        for _ in 0..3 {
            frame(&ctx, &mut app, false);
        }
        assert_eq!(frame(&ctx, &mut app, true), Some("cancelled"));
        app.store_settings.receive(
            Query::BotInvoice,
            30,
            Ok(Reply::StarsPayment(Box::new(sample_stars()))),
        );
        assert!(!app.store_settings.stars_actions.has_modal());
        assert!(app.store_settings.pending.is_empty());
    }
    #[test]
    #[cfg(windows)]
    fn mini_invoice_stays_with_owner_except_provider_windows() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let owner = egui::ViewportId::from_hash_of("caller");
        assert!(!open_mini_invoice(&mut app, "bad/slug", owner));
        assert!(open_mini_invoice(&mut app, "test_invoice", owner));
        assert_eq!(invoice_viewport(&app), owner);
        app.store_settings
            .stars_actions
            .checkout
            .open(sample_stars());
        assert_eq!(invoice_viewport(&app), owner);
        star_actions::go_back(&mut app);
        star_actions::close(&mut app);
        assert!(app.store_settings.stars_actions.has_modal());
        assert_eq!(invoice_viewport(&app), owner);
        assert_eq!(frame(&ctx, &mut app, true), None);
        assert!(app.store_settings.bot_invoice.source.is_some());
        let mut card = sample_stars();
        card.balance = None;
        card.currency = "RUB".into();
        app.store_settings.stars_actions.checkout.open(card);
        assert_eq!(invoice_viewport(&app), egui::ViewportId::ROOT);
        app.store_settings
            .stars_actions
            .checkout
            .set_result(StarsPaymentResult::Paid);
        assert_eq!(frame(&ctx, &mut app, false), Some("paid"));
        assert_eq!(frame(&ctx, &mut app, false), None);
        assert!(app.store_settings.bot_invoice.owner.is_none());
    }

    #[test]
    fn preview_does_not_charge_and_pending_submission_cannot_be_dismissed() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        open_invoice(&mut app, Source::Slug("test_invoice".into()));
        app.store_settings.error.clear();
        app.store_settings
            .stars_actions
            .checkout
            .open(sample_stars());
        for _ in 0..4 {
            assert_eq!(frame(&ctx, &mut app, false), None);
        }
        assert!(app.store_settings.pending.is_empty());
        assert!(app.store_settings.error.is_empty());
        app.store_settings
            .pending
            .insert(Query::SubmitStarsPayment, 3);
        assert_eq!(frame(&ctx, &mut app, true), None);
        assert!(app.store_settings.stars_actions.has_modal());
        app.store_settings.receive(
            Query::SubmitStarsPayment,
            3,
            Ok(Reply::StarsPaymentResult(StarsPaymentResult::Unknown)),
        );
        frame(&ctx, &mut app, false);
        assert_eq!(frame(&ctx, &mut app, true), Some("pending"));
        assert!(app.store_settings.pending.is_empty());
    }
}

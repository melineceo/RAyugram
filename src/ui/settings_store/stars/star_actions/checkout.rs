use std::sync::Arc;

use eframe::egui::{self, Align2, FontId, Rect, Sense, Vec2, vec2};

use super::{
    Query, RAyugramApp, Request, color, discard, ledger_line, request, row_response, semibold,
    show_error,
};
use crate::telegram::store_settings::{StarsCheckout, StarsPaymentResult};

mod native;
#[cfg(windows)]
mod provider;

#[derive(Default)]
pub(in crate::ui::settings_store) struct State {
    pub(in crate::ui::settings_store::stars) form: Option<Arc<StarsCheckout>>,
    artwork: Option<Arc<image::RgbaImage>>,
    artwork_texture: Option<egui::TextureHandle>,
    page: Page,
    token: Option<CardToken>,
    card: native::Form,
    save_token: bool,
    pub(in crate::ui::settings_store::stars) result: Option<StarsPaymentResult>,
    #[cfg(windows)]
    web: Option<provider::Web>,
    #[cfg(windows)]
    window: Option<isize>,
    #[cfg(windows)]
    initial: Option<Rect>,
    #[cfg(windows)]
    caption: crate::ui::extras::PanelCaption,
    web_error: Option<String>,
}

#[derive(Clone, Copy, Default)]
enum Page {
    #[default]
    Bill,
    Methods,
    Provider(usize),
    Terms,
    Trust,
    Verification,
}

struct CardToken {
    title: String,
    data: String,
}

impl State {
    pub(in crate::ui::settings_store) fn open(&mut self, form: StarsCheckout) {
        *self = Self {
            form: Some(Arc::new(form)),
            ..Self::default()
        };
    }

    pub(in crate::ui::settings_store) fn set_artwork(
        &mut self,
        id: i64,
        image: Arc<image::RgbaImage>,
    ) {
        if self.form.as_ref().is_some_and(|form| form.id == id) {
            self.artwork = Some(image);
            self.artwork_texture = None;
        }
    }

    pub(in crate::ui::settings_store) fn set_result(&mut self, result: StarsPaymentResult) {
        if self.form.is_some() {
            self.navigate(if matches!(result, StarsPaymentResult::Verify(_)) {
                Page::Verification
            } else {
                Page::Bill
            });
            self.result = Some(result);
        }
    }

    pub(in crate::ui::settings_store::stars) fn needs_window(&self) -> bool {
        self.form
            .as_ref()
            .is_some_and(|form| form.balance.is_none() || matches!(self.page, Page::Verification))
    }

    pub(super) fn active(&self) -> bool {
        self.form.is_some()
    }

    pub(super) fn close(&mut self) {
        *self = Self::default();
    }

    pub(in crate::ui::settings_store::stars) fn artwork(
        &mut self,
        ui: &egui::Ui,
    ) -> Option<&egui::TextureHandle> {
        if self.artwork_texture.is_none()
            && let Some(pixels) = &self.artwork
        {
            self.artwork_texture = Some(crate::ui::assets::load_image(
                ui.ctx(),
                "stars-invoice-art",
                (**pixels).clone(),
            ));
        }
        self.artwork_texture.as_ref()
    }

    fn navigate(&mut self, page: Page) {
        self.page = page;
        self.card = Default::default();
        self.web_error = None;
        #[cfg(windows)]
        {
            self.web = None;
        }
    }
}

pub(in crate::ui::settings_store::stars) fn show(ui: &egui::Ui, app: &mut RAyugramApp) -> bool {
    let Some(form) = app.store_settings.stars_actions.checkout.form.clone() else {
        return false;
    };
    let pending = app
        .store_settings
        .pending
        .contains_key(&Query::SubmitStarsPayment);
    let page = app.store_settings.stars_actions.checkout.page;
    if matches!(page, Page::Bill)
        && let Some(photo) = form.photo.clone()
        && app.store_settings.stars_actions.checkout.artwork.is_none()
        && !app
            .store_settings
            .error
            .contains_key(&Query::StarsPaymentArtwork)
    {
        request(
            app,
            Query::StarsPaymentArtwork,
            Request::StarsPaymentArtwork { id: form.id, photo },
        );
    }
    if form.balance.is_some() && matches!(page, Page::Bill) {
        return super::super::bot::confirm(ui, app, &form, pending);
    }
    #[cfg(windows)]
    if let Some(parent) = app.store_settings.window.filter(|h| *h != 0) {
        payment_window(ui, app, parent, form, pending);
        return true;
    }
    draw(ui, app, form, pending, false)
}

// paymentsPanelSize excludes SeparatePanel's transparent shadow.
#[cfg(windows)]
fn payment_window(
    root: &egui::Ui,
    app: &mut RAyugramApp,
    parent: isize,
    form: Arc<StarsCheckout>,
    pending: bool,
) {
    use crate::ui::{media_view, window};
    let ctx = root.ctx();
    let state = &mut app.store_settings.stars_actions.checkout;
    let bounds = *state.initial.get_or_insert_with(|| {
        let area = media_view::work_area(parent, ctx.pixels_per_point())
            .unwrap_or_else(|| ctx.content_rect());
        let center = root
            .input(|i| i.viewport().outer_rect)
            .map_or(area.center(), |r| r.center());
        let size = vec2(410., 618.).min(area.size());
        Rect::from_min_size(
            (center - size / 2.)
                .clamp(area.min, area.max - size)
                .round(),
            size,
        )
    });
    let id = egui::ViewportId::from_hash_of(("telegram-payment", app.account.id, form.id));
    const TITLE: &str = "Оплатить";
    let builder = egui::ViewportBuilder::default()
        .with_title(TITLE)
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false)
        .with_taskbar(true)
        .with_active(true)
        .with_position(bounds.min)
        .with_inner_size(bounds.size());
    ctx.show_viewport_immediate(id, builder, |ui, class| {
        let native = class != egui::ViewportClass::EmbeddedWindow;
        if native {
            let state = &mut app.store_settings.stars_actions.checkout;
            let hwnd =
                window::thread_window_except(parent, state.window.unwrap_or_default(), TITLE, &[]);
            if hwnd == 0 {
                ui.ctx().request_repaint();
                return;
            }
            if state.window != Some(hwnd) {
                state.web = None;
                state.window = Some(hwnd);
            }
            let rect = ui.ctx().content_rect().shrink(9.).translate(vec2(0., -2.));
            for i in 1..=8 {
                ui.painter().rect_filled(
                    rect.translate(vec2(0., 1.)).expand(i as f32),
                    6. + i as f32,
                    egui::Color32::from_black_alpha((9 - i) * 2),
                );
            }
            state.caption.update(
                ui,
                hwnd,
                Some(Rect::from_min_max(
                    // The native caption must leave the back button in the client area.
                    rect.min
                        + vec2(
                            if matches!(state.page, Page::Provider(0)) && form.native.is_some() {
                                60.
                            } else {
                                0.
                            },
                            0.,
                        ),
                    egui::pos2(rect.right() - 60., rect.top() + 62.),
                )),
            );
            if ui.input(|i| i.viewport().close_requested()) {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::CancelClose);
                if !pending {
                    if matches!(state.result, Some(StarsPaymentResult::Paid)) {
                        super::close_modal(app);
                    } else {
                        super::reset_payment(app);
                    }
                    discard(app, Query::SubmitStarsPayment);
                    ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                    return;
                }
            }
        }
        draw(ui, app, form.clone(), pending, native);
        if !app.store_settings.stars_actions.checkout.active() {
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
        }
    });
}

fn draw(
    ui: &egui::Ui,
    app: &mut RAyugramApp,
    form: Arc<StarsCheckout>,
    pending: bool,
    native: bool,
) -> bool {
    let page = app.store_settings.stars_actions.checkout.page;
    let card = form
        .native
        .as_ref()
        .filter(|_| matches!(page, Page::Provider(0)));
    if card.is_some() {
        let state = &mut app.store_settings.stars_actions.checkout;
        if let Some(token) = state.card.poll() {
            state.save_token = state.card.save;
            state.token = Some(token);
            state.navigate(Page::Bill);
            app.store_settings.error.remove(&Query::SubmitStarsPayment);
            ui.ctx().request_repaint();
            return true;
        }
    }
    let overlay = match page {
        Page::Methods | Page::Trust => Some(page),
        _ => None,
    };
    let page = if overlay.is_some() { Page::Bill } else { page };
    let title = match page {
        Page::Bill if form.test => "Оплатить (тестовый счёт)",
        Page::Bill => "Оплатить",
        Page::Terms => "Условия оплаты",
        Page::Methods | Page::Trust => unreachable!(),
        Page::Provider(index) => form
            .methods
            .get(index)
            .map_or("Способ оплаты", |(name, _)| name),
        Page::Verification => "Подтверждение платежа",
    };
    let screen = ui.ctx().content_rect();
    let margin = if native { 18. } else { 20. };
    let width = (screen.width() - margin).clamp(1., 392.);
    let height = (screen.height() - margin).clamp(170., 600.);
    let id = egui::Id::unique("stars-checkout");
    let modal = egui::Modal::new(id)
        .area(if native {
            egui::Modal::default_area(id).anchor(Align2::CENTER_CENTER, vec2(0., -2.))
        } else {
            super::super::centered_modal_area(id)
        })
        .backdrop_color(if native {
            egui::Color32::TRANSPARENT
        } else {
            color("layerBg")
        })
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6))
        .show(ui.ctx(), |ui| {
            ui.set_width(width);
            ui.set_min_height(height);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let (header, _) = ui.allocate_exact_size(vec2(width, 62.), Sense::hover());
            if card.is_some() {
                let r =
                    Rect::from_center_size(header.left_center() + vec2(30., 0.), Vec2::splat(40.));
                let back = ui.interact(r, ui.scope_id().with("new-card-back"), Sense::click());
                crate::ui::paint_icon(
                    ui.painter(),
                    &crate::ui::assets::load_adaptive_mask(
                        ui.ctx(),
                        "stars-payment-back",
                        super::super::masks!("info/info_back"),
                    ),
                    Rect::from_center_size(r.center(), Vec2::splat(32.)),
                    color(if back.hovered() {
                        "windowFg"
                    } else {
                        "windowSubTextFg"
                    }),
                );
                if back.clicked() {
                    return Exit::Back;
                }
            }
            ui.painter().text(
                header.left_center() + vec2(if card.is_some() { 60. } else { 22. }, -1.),
                Align2::LEFT_CENTER,
                title,
                semibold(17.),
                color("boxTitleFg"),
            );
            if icon_close(ui, header, !pending && overlay.is_none()) {
                return Exit::Back;
            }
            let mut submit = false;
            ui.allocate_ui_with_layout(
                vec2(width, (height - 120.).max(32.)),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_min_height((height - 120.).max(32.));
                    match page {
                        Page::Bill => {
                            let scroll =
                                crate::ui::scroll::vertical(ui, "stars-invoice-bill", false)
                                    .max_height((height - 120.).max(32.))
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| bill(ui, app, &form, pending));
                            crate::ui::scroll::overlay(
                                ui,
                                &scroll,
                                crate::ui::scroll::Kind::Dialogs,
                            );
                        }
                        Page::Methods | Page::Trust => unreachable!(),
                        Page::Terms => {
                            if let Some(url) = &form.terms
                                && crate::ui::appearance::divider_text_with_inline_link(
                                    ui,
                                    "Чтобы подтвердить оплату, ознакомьтесь с ",
                                    "условиями",
                                    ".",
                                )
                            {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                            }
                        }
                        Page::Provider(index) => {
                            if let Some(p) = card {
                                app.store_settings.stars_actions.checkout.card.show(
                                    ui,
                                    p,
                                    &app.login.phone_input.countries,
                                    (height - 120.).max(32.),
                                );
                            } else if let Some((_, url)) = form.methods.get(index) {
                                let (rect, _) = ui.allocate_exact_size(
                                    vec2(width, (height - 120.).max(32.)),
                                    Sense::hover(),
                                );
                                web(ui, app, rect, url, false);
                            }
                        }
                        Page::Verification => {
                            let result = app.store_settings.stars_actions.checkout.result.clone();
                            if let Some(StarsPaymentResult::Verify(url)) = result {
                                let (rect, _) = ui.allocate_exact_size(
                                    vec2(width, (height - 120.).max(32.)),
                                    Sense::hover(),
                                );
                                web(ui, app, rect, &url, true);
                            }
                        }
                    }
                },
            );
            let state = &app.store_settings.stars_actions.checkout;
            let summary = matches!(page, Page::Bill);
            let terms = matches!(page, Page::Terms);
            let paid = matches!(state.result, Some(StarsPaymentResult::Paid));
            let completed = state.result.is_some();
            let price = super::super::super::price(&form.currency, form.total);
            let pay = format!("Заплатить {price}");
            let footer = ui.allocate_ui_with_layout(
                vec2(width, 58.),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.add_space(15.);
                    let mut back = false;
                    if let Some(p) = card {
                        let form = &mut app.store_settings.stars_actions.checkout.card;
                        if form.busy() {
                            ui.spinner();
                        } else if action(ui, "ГОТОВО", false, true) {
                            form.submit(ui.ctx(), p);
                        }
                    } else if terms {
                        submit = action(ui, "Принять и заплатить", true, !pending);
                    } else if summary {
                        if pending {
                            ui.spinner();
                        } else if completed {
                            let label = if paid {
                                "Готово"
                            } else {
                                "Закрыть"
                            };
                            back |= action(ui, label, true, true);
                        } else {
                            submit = action(ui, &pay, true, true);
                        }
                    }
                    if !completed || !summary {
                        if terms || summary {
                            ui.add_space(8.);
                        }
                        back |= action(
                            ui,
                            if card.is_some() {
                                "ОТМЕНА"
                            } else if summary {
                                "Отмена"
                            } else {
                                "Назад"
                            },
                            false,
                            !pending,
                        );
                    }
                    back
                },
            );
            if footer.inner {
                Exit::Back
            } else if submit {
                Exit::Submit
            } else {
                Exit::None
            }
        });

    if matches!(overlay, Some(Page::Methods)) {
        if native {
            let mut body = modal.response.rect;
            body.min.y += 62.;
            ui.ctx()
                .layer_painter(modal.response.layer_id)
                .rect_filled(body, 0., color("layerBg"));
        }
        methods(ui, app, &form, native);
        return true;
    }
    let exit = if matches!(overlay, Some(Page::Trust)) {
        if !trust(ui, app, &form) {
            return true;
        }
        Exit::Submit
    } else if modal.should_close() {
        Exit::Back
    } else {
        modal.inner
    };
    match exit {
        Exit::Back if !pending => {
            let state = &mut app.store_settings.stars_actions.checkout;
            match page {
                Page::Methods | Page::Trust | Page::Provider(_) | Page::Terms => {
                    state.navigate(Page::Bill)
                }
                Page::Verification => {
                    state.navigate(Page::Bill);
                    state.result = Some(StarsPaymentResult::Unknown);
                    app.store_settings.balance_checked = None;
                    app.store_settings.history = None;
                }
                Page::Bill => {
                    let paid = matches!(state.result, Some(StarsPaymentResult::Paid));
                    super::reset_payment(app);
                    discard(app, Query::SubmitStarsPayment);
                    if paid {
                        super::close_modal(app);
                    }
                }
            }
        }
        Exit::Submit => {
            let state = &mut app.store_settings.stars_actions.checkout;
            if state.token.is_some()
                && form.terms.is_some()
                && !matches!(page, Page::Terms)
                && overlay.is_none()
            {
                state.navigate(Page::Terms);
            } else if state.token.is_some()
                && !app.store_settings.trusted_payments.contains(&form.bot)
            {
                state.navigate(Page::Trust);
            } else if let Some(token) = state.token.take() {
                state.navigate(Page::Bill);
                if let Some(submission) =
                    form.authorize_card(Some(token.data), std::mem::take(&mut state.save_token))
                {
                    request(
                        app,
                        Query::SubmitStarsPayment,
                        Request::SubmitStarsPayment(submission),
                    );
                }
            } else {
                choose_method(state, &form);
            }
        }
        _ => {}
    }
    true
}

enum Exit {
    None,
    Back,
    Submit,
}

pub(in crate::ui::settings_store::stars) fn icon_close(
    ui: &mut egui::Ui,
    header: Rect,
    enabled: bool,
) -> bool {
    let target = Rect::from_center_size(header.right_center() - vec2(30., 0.), Vec2::splat(40.));
    let response = ui.interact(target, ui.scope_id().with("close"), Sense::click());
    let icon = crate::ui::assets::load_adaptive_mask(
        ui.ctx(),
        "stars-payment-close",
        super::super::masks!("info/info_close"),
    );
    crate::ui::paint_icon(
        ui.painter(),
        &icon,
        Rect::from_center_size(target.center(), Vec2::splat(28.)),
        color(if enabled && response.hovered() {
            "menuIconFgOver"
        } else {
            "menuIconFg"
        }),
    );
    enabled
        && response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
}

fn action(ui: &mut egui::Ui, title: &str, filled: bool, enabled: bool) -> bool {
    let ink = color(if filled {
        "activeButtonFg"
    } else {
        "windowActiveTextFg"
    });
    let label = ui
        .painter()
        .layout_no_wrap(title.to_owned(), semibold(14.), ink);
    let size = vec2(label.size().x + 36., 36.);
    let response = ui.allocate_response(
        size,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if filled || response.hovered() && enabled {
        let background = if filled {
            color(if response.is_pointer_button_down_on() {
                "activeButtonBgRipple"
            } else if response.hovered() {
                "activeButtonBgOver"
            } else {
                "activeButtonBg"
            })
        } else {
            color("windowBgOver")
        };
        ui.painter().rect_filled(response.rect, 4, background);
    }
    ui.painter()
        .galley(response.rect.center() - label.size() / 2., label, ink);
    enabled
        && response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
}

fn bill(ui: &mut egui::Ui, app: &mut RAyugramApp, form: &StarsCheckout, pending: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 78.), Sense::hover());
    let artwork = Rect::from_min_size(rect.left_top() + vec2(26., 0.), vec2(80., 65.));
    let state = &mut app.store_settings.stars_actions.checkout;
    if let Some(texture) = state.artwork(ui) {
        let size = texture.size_vec2();
        let fit = f32::min(artwork.width() / size.x, artwork.height() / size.y);
        let fitted = Rect::from_center_size(artwork.center(), size * fit);
        egui::Image::new(egui::load::SizedTexture::new(texture.id(), fitted.size()))
            .corner_radius(6)
            .paint_at(ui, fitted);
    } else if form.photo.is_some() {
        ui.painter().rect_filled(artwork, 6, color("windowBgOver"));
        super::super::draw_source_star(
            ui,
            Rect::from_center_size(artwork.center(), Vec2::splat(34.)),
            "stars-invoice-fallback",
            super::super::StarFill::Premium,
        );
    }
    let x = if form.photo.is_none() {
        rect.left() + 26.
    } else {
        artwork.right() + 18.
    };
    let width = (rect.right() - x - 24.).max(1.);
    for (text, y, font, ink) in [
        (&form.title, 0., semibold(13.), color("windowBoldFg")),
        (
            &form.description,
            21.,
            FontId::proportional(13.),
            color("windowFg"),
        ),
        (
            &form.seller,
            43.,
            FontId::proportional(13.),
            color("windowSubTextFg"),
        ),
    ] {
        ledger_line(ui, x, rect.top() + y, width, text, font, ink);
    }
    super::super::divider_bar(ui);
    ui.add_space(12.);
    for (item, charge) in &form.prices {
        bill_price(ui, item, *charge, &form.currency, false);
    }
    bill_price(ui, "Итого", form.total, &form.currency, true);
    ui.add_space(13.);
    super::super::divider_bar(ui);
    ui.add_space(10.);
    match &state.result {
        Some(StarsPaymentResult::Paid) => super::divider_text(ui, "Платёж выполнен."),
        Some(StarsPaymentResult::Unknown | StarsPaymentResult::Verify(_)) => {
            super::divider_text(ui, "Статус платежа уточняется. Проверьте историю операций.");
        }
        None => {
            let row = ui
                .add_enabled_ui(!pending, |ui| row_response(ui, 40.))
                .inner;
            let icon = crate::ui::assets::load_adaptive_mask(
                ui.ctx(),
                "stars-payment-card",
                super::super::masks!("payments/payment_card"),
            );
            crate::ui::paint_icon(
                ui.painter(),
                &icon,
                Rect::from_center_size(row.rect.left_center() + vec2(38., 0.), Vec2::splat(32.)),
                color("windowBoldFg"),
            );
            ui.painter().text(
                row.rect.left_center() + vec2(68., 0.),
                Align2::LEFT_CENTER,
                "Способ оплаты",
                FontId::proportional(13.),
                color("windowFg"),
            );
            if let Some(card) = &state.token {
                ui.painter().text(
                    row.rect.right_center() - vec2(22., 0.),
                    Align2::RIGHT_CENTER,
                    &card.title,
                    FontId::proportional(13.),
                    color("windowSubTextFg"),
                );
            }
            if row.clicked() {
                choose_method(state, form);
            }
        }
    }
    show_error(ui, app, Query::SubmitStarsPayment);
}

fn bill_price(ui: &mut egui::Ui, label: &str, amount: i64, currency: &str, total: bool) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 29.), Sense::hover());
    let price = super::super::super::price(currency, amount);
    let font = if total {
        semibold(13.)
    } else {
        FontId::proportional(13.)
    };
    let ink = color("windowFg");
    let value = ui.painter().layout_no_wrap(price, font.clone(), ink);
    let width = (r.width() - 68. - value.size().x).max(1.);
    ledger_line(ui, r.left() + 28., r.top() + 6., width, label, font, ink);
    ui.painter().galley(
        r.right_center() - vec2(28. + value.size().x, value.size().y / 2.),
        value,
        ink,
    );
}

fn choose_method(state: &mut State, form: &StarsCheckout) {
    state.navigate(if form.methods.len() == 1 {
        Page::Provider(0)
    } else {
        Page::Methods
    });
}

fn trust(root: &egui::Ui, app: &mut RAyugramApp, form: &StarsCheckout) -> bool {
    use crate::telegram::store_settings::bot_payments::label;
    let modal = super::super::details_modal(root, "payment-provider-warning", |ui| {
        egui::Frame::new().inner_margin(egui::Margin::symmetric(23,16)).show(ui,|ui|{
            ui.label(egui::RichText::new(label("lng_payments_warning_title",0,"Обратите внимание",&[])).font(semibold(16.)));
            ui.add_space(12.);
            let body=label("lng_payments_warning_body",0,
                "Платёж для {bot1} обработает платёжная система {provider}. По вопросам покупки обращайтесь к {bot2}.",
                &[("bot1",&form.seller),("bot2",&form.seller),("bot3",&form.seller),("provider",&form.provider)]);
            ui.label(egui::RichText::new(body).size(13.));
        });
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 56.),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.add_space(6.);
                let submit = action(ui, "Продолжить", false, true);
                if action(ui, "Отмена", false, true) {
                    ui.close();
                }
                submit
            },
        )
        .inner
    });
    if modal.should_close() {
        app.store_settings
            .stars_actions
            .checkout
            .navigate(Page::Bill);
        return false;
    }
    if modal.inner {
        app.store_settings.trusted_payments.insert(form.bot);
    }
    modal.inner
}

fn methods(root: &egui::Ui, app: &mut RAyugramApp, form: &StarsCheckout, native: bool) {
    let id = egui::Id::unique("payment-methods");
    let popup = egui::Modal::new(id)
        .area(egui::Modal::default_area(id).anchor(
            Align2::CENTER_CENTER,
            vec2(
                0.,
                if native {
                    30.
                } else if cfg!(windows) {
                    43.
                } else {
                    31.
                },
            ),
        ))
        .backdrop_color(if native {
            egui::Color32::TRANSPARENT
        } else {
            color("layerBg")
        })
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6))
        .show(root.ctx(), |ui| {
            ui.set_width((ui.ctx().content_rect().width() - 40.).clamp(1., 320.));
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let (header, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::hover());
            ui.painter().text(
                header.left_center() + vec2(23., 0.),
                Align2::LEFT_CENTER,
                "Способ оплаты",
                semibold(16.),
                color("boxTitleFg"),
            );
            let mut selected = None;
            crate::ui::scroll::vertical(ui, "payment-method-options", false)
                .max_height((ui.ctx().content_rect().height() - 140.).max(42.))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (index, (name, _)) in form.methods.iter().enumerate() {
                        let row = row_response(ui, 42.);
                        let center = row.rect.left_center() + vec2(35., 0.);
                        let label = if name == "Новая карта" {
                            "Новая карта…".into()
                        } else {
                            name.clone()
                        };
                        ui.painter().circle_stroke(
                            center,
                            9.,
                            egui::Stroke::new(2., color("windowSubTextFg")),
                        );
                        ledger_line(
                            ui,
                            center.x + 23.,
                            center.y - 9.,
                            (row.rect.width() - 72.).max(1.),
                            &label,
                            FontId::proportional(14.),
                            color("windowFg"),
                        );
                        if row.clicked() {
                            selected = Some(index);
                        }
                    }
                });
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 64.),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.add_space(6.);
                    if action(ui, "ОК", false, true) {
                        ui.close();
                    }
                },
            );
            selected
        });
    if let Some(index) = popup.inner {
        app.store_settings
            .stars_actions
            .checkout
            .navigate(Page::Provider(index));
    } else if popup.should_close() {
        app.store_settings
            .stars_actions
            .checkout
            .navigate(Page::Bill);
    }
}

#[cfg(windows)]
fn web(ui: &egui::Ui, app: &mut RAyugramApp, rect: Rect, url: &str, verify: bool) {
    let state = &mut app.store_settings.stars_actions.checkout;
    let ctx = ui.ctx();
    // The first modal sizing pass is invisible. Wait for its actual position
    // so the native child never covers other controls during layout.
    if !ui.is_visible() {
        ctx.request_repaint();
        return;
    }
    if state.web.is_none() && state.web_error.is_none() {
        state.web = state.window.and_then(|parent| {
            match provider::Web::open(ctx, parent, rect, url, verify) {
                Ok(view) => Some(view),
                Err(_) => {
                    state.web_error = Some("Не удалось открыть платёжную форму WebView2.".into());
                    None
                }
            }
        });
    }
    if let Some(view) = &mut state.web {
        view.place(ctx, rect);
        match view.event() {
            Some(provider::Event::Token(token)) => {
                state.token = Some(token);
                state.save_token = false;
                state.navigate(Page::Bill);
                app.store_settings.error.remove(&Query::SubmitStarsPayment);
            }
            Some(provider::Event::VerificationReturned) => {
                state.navigate(Page::Bill);
                state.result = Some(StarsPaymentResult::Unknown);
                app.store_settings.balance_checked = None;
                app.store_settings.history = None;
            }
            None => {}
        }
    } else if let Some(error) = &state.web_error {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            error,
            FontId::proportional(13.),
            color("windowSubTextFg"),
        );
    }
}

#[cfg(not(windows))]
fn web(ui: &egui::Ui, _app: &mut RAyugramApp, rect: Rect, _url: &str, _verify: bool) {
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        "Встроенная платёжная форма доступна в версии для Windows.",
        FontId::proportional(13.),
        color("windowSubTextFg"),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::store_settings::bot_payments::sample_stars;
    use egui::{Event, Key, Modifiers};

    fn frame(ctx: &egui::Context, app: &mut RAyugramApp, events: Vec<Event>) {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(802., 656.))),
                events,
                ..Default::default()
            },
            |ui| {
                show(ui, app);
            },
        );
        out.textures_delta.clear();
    }

    #[test]
    fn card_token_does_not_skip_trust_confirmation_or_pay_on_escape() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let mut form = sample_stars();
        form.balance = None;
        form.currency = "RUB".into();
        form.provider = "Provider".into();
        form.methods
            .push(("Новая карта".into(), "https://example.org/pay".into()));
        let state = &mut app.store_settings.stars_actions.checkout;
        state.open(form);
        state.token = Some(CardToken {
            title: "Example".into(),
            data: "test".into(),
        });
        for _ in 0..4 {
            frame(&ctx, &mut app, vec![]);
        }
        let pos = egui::pos2(510., 610.);
        for pressed in [true, false] {
            frame(
                &ctx,
                &mut app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        for _ in 0..3 {
            frame(&ctx, &mut app, vec![]);
        }
        assert!(matches!(
            app.store_settings.stars_actions.checkout.page,
            Page::Trust
        ));
        frame(
            &ctx,
            &mut app,
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(matches!(
            app.store_settings.stars_actions.checkout.page,
            Page::Bill
        ));
        assert!(app.store_settings.stars_actions.checkout.token.is_some());
        assert!(app.store_settings.trusted_payments.is_empty());
        assert!(app.store_settings.error.is_empty());
        assert!(app.store_settings.pending.is_empty());
    }
}

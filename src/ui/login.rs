use crate::ui::theme::color as palette_color;
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, Pos2, Rect, Response, RichText, Sense, Stroke,
    TextureOptions, Vec2,
};


use crate::{
    app::{LoginStep, RAyugramApp},
    ui::{
        paint_icon,
        theme::{self, QR_BLUE},
    },
};

const FORM_WIDTH: f32 = 300.0;

#[cfg(test)]
mod tests;

enum LoginAction {
    SaveCredentials,
    Retry,
    RequestCode,
    ResendCode,
    SignIn,
    CheckPassword,
    RequestEmailCode,
    VerifyEmail,
    SignUp,
    RequestRecovery,
    RecoverPassword,
}

pub fn show_login(app: &mut RAyugramApp, root: &mut egui::Ui) {
    let mut action = None;
    let window = root.available_rect_before_wrap();
    let covered = app.login.intro_settings || app.connection_ui.is_some()
        || app.peer_qr.is_some() || app.language.visible() || app.login.country_search.is_some();
    egui::Panel::top("login-navigation")
        .exact_size(56.0)
        .frame(egui::Frame::new().fill(palette_color("windowBg")))
        .show(root, |ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), 56.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    let can_return = app.accounts.can_return && matches!(app.login.step, LoginStep::Qr | LoginStep::Phone | LoginStep::Api);
                    let show_back = can_return || matches!(
                        app.login.step,
                        LoginStep::Qr
                            | LoginStep::Code
                            | LoginStep::Password
                            | LoginStep::Email
                            | LoginStep::EmailCode
                            | LoginStep::SignUp
                            | LoginStep::Recovery
                    );
                    let back_clicked = show_back && back_button(ui).clicked();
                    if show_back && !covered && (back_clicked
                        || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)))
                    {
                        if can_return {
                            app.accounts.cancel();
                            return;
                        }
                        app.stop_qr();
                        app.login.step = LoginStep::Phone;
                        app.login.code.clear();
                        app.login.password.clear();
                        app.login.password_hint = None;
                        app.login.error = None;
                        app.login.pending = false;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(10.0);
                        if intro_settings_button(ui).clicked() {
                            app.settings_scroll_path.clear();
                            app.login.intro_settings = true;
                        }
                    });
                },
            );
        });
    egui::Panel::bottom("login-version")
        .exact_size(30.0)
        .frame(
            egui::Frame::new()
                .fill(palette_color("windowBg"))
                .inner_margin(egui::Margin {
                    left: 0,
                    right: 0,
                    top: 0,
                    bottom: 6,
                }),
        )
        .show(root, |ui| {
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(format!(
                        "RAyugram Desktop v{} {}",
                        env!("CARGO_PKG_VERSION"),
                        match std::env::consts::ARCH {
                            "x86_64" => "x64",
                            "aarch64" => "arm64",
                            other => other,
                        }
                    ))
                    .size(11.0)
                    .color(palette_color("introDescriptionFg")),
                );
            });
        });
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(palette_color("windowBg")))
        .show(root, |ui| {
            let content_top = window.top() + ((window.height() - 406.0) * 0.5).max(76.0);
            let step_offset = if app.login.step == LoginStep::Qr {
                -18.0
            } else {
                0.0
            };
            let top_space = (content_top + step_offset - ui.next_widget_position().y).max(0.0);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let width = FORM_WIDTH.min((ui.available_width() - 36.0).max(0.0));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(((ui.available_width() - width) * 0.5).max(0.0));
                        ui.vertical(|ui| {
                            ui.set_width(width);
                            ui.add_space(top_space);
                            match app.login.step {
                                LoginStep::Api => api_step(ui, app, &mut action),
                                LoginStep::Phone => phone_step(ui, app, &mut action),
                                LoginStep::Code => code_step(ui, app, &mut action),
                                LoginStep::Password => password_step(ui, app, &mut action),
                                LoginStep::Qr => qr_step(ui, app),
                                LoginStep::Email => email_step(ui, app, &mut action),
                                LoginStep::EmailCode => code_step(ui, app, &mut action),
                                LoginStep::SignUp => signup_step(ui, app, &mut action),
                                LoginStep::Recovery => recovery_step(ui, app, &mut action),
                            }
                            if let Some(error) = &app.login.error
                                && app.login.step != LoginStep::Phone
                            {
                                ui.add_space(10.0);
                                let text = RichText::new(error)
                                    .size(13.0)
                                    .color(palette_color("introDescriptionFg"));
                                ui.label(text);
                            }
                        });
                    });
                });
        });

    // An Enter pressed in settings or the country picker must never submit
    // the phone, password or verification code underneath it.
    if covered || app.login.intro_settings {
        action = None;
    }
    if app.login.intro_settings {
        super::ayu_settings::intro::show(root, app, window);
    }
    if app.login.country_search.is_some() && app.login.step == LoginStep::Phone {
        country_picker(root.ctx(), &mut app.login);
    }
    if let Some(action) = action {
        match action {
            LoginAction::SaveCredentials => app.save_credentials(),
            LoginAction::Retry => app.retry_connection(),
            LoginAction::RequestCode => app.request_code(),
            LoginAction::SignIn => app.sign_in(),
            LoginAction::CheckPassword => app.check_password(),
            LoginAction::ResendCode => app.resend_code(),
            LoginAction::RequestEmailCode => app.request_email_code(),
            LoginAction::VerifyEmail => app.verify_email(),
            LoginAction::SignUp => app.sign_up(),
            LoginAction::RequestRecovery => app.request_password_recovery(),
            LoginAction::RecoverPassword => app.recover_password(),
        }
    }
}

fn api_step(ui: &mut egui::Ui, app: &mut RAyugramApp, action: &mut Option<LoginAction>) {
    heading(
        ui,
        "Настройки Telegram API",
        "Ключи нужны только для сборки без локального .env",
    );
    ui.add_space(22.0);
    underlined_input(ui, &mut app.login.api_id, "API ID", false, true);
    ui.add_space(14.0);
    underlined_input(ui, &mut app.login.api_hash, "API hash", true, true);
    ui.add_space(24.0);
    if login_button(ui, "Сохранить и продолжить", true).clicked() || submit(ui, !app.login.pending)
    {
        *action = Some(LoginAction::SaveCredentials);
    }
    ui.add_space(18.0);
    ui.vertical_centered(|ui| {
        ui.hyperlink_to(
            RichText::new("Получить ключи на my.telegram.org")
                .color(palette_color("windowActiveTextFg"))
                .size(13.0),
            "https://my.telegram.org/auth",
        );
    });
}

fn phone_step(ui: &mut egui::Ui, app: &mut RAyugramApp, action: &mut Option<LoginAction>) {
    // intro.style positions measured from Step::contentTop().
    let top = ui.next_widget_position().y;
    let width = ui.available_width();
    ui.spacing_mut().item_spacing.y = 0.0;
    let left = ui.next_widget_position().x;
    let text = ui.painter();
    text.text(
        egui::pos2(left + 6.0, top + 1.0),
        Align2::LEFT_TOP,
        "Ваш номер телефона",
        theme::semibold(17.0),
        palette_color("introTitleFg"),
    );
    for (index, line) in ["Проверьте код страны и введите", "свой номер телефона."]
        .iter()
        .enumerate()
    {
        text.text(
            egui::pos2(left + 6.0, top + 34.0 + index as f32 * 20.0),
            Align2::LEFT_TOP,
            line,
            FontId::proportional(13.0),
            palette_color("introDescriptionFg"),
        );
    }
    ui.add_space(96.0);
    let form = &mut app.login.phone_input;
    let title = form
        .selected()
        .map_or("Выберите страну", |c| c.name.as_str());
    if ui
        .add_enabled_ui(!app.login.pending, |ui| {
            intro_country_field(ui, title, &app.assets.country_dropdown)
        })
        .inner
        .clicked()
    {
        app.login.country_search = Some(String::new());
        ui.memory_mut(|m| m.request_focus(egui::Id::unique("country-query")));
    }
    ui.add_space((top + 163.0 - ui.next_widget_position().y).max(0.0));
    let (row, _) = ui.allocate_exact_size(Vec2::new(width, 61.0), Sense::hover());
    let code_rect = Rect::from_min_size(row.min, Vec2::new(64.0, row.height()));
    let number_rect = Rect::from_min_max(row.min + Vec2::new(75.0, 0.0), row.max);
    let pattern = form
        .selected()
        .map_or(String::new(), |c| c.pattern.replace('X', "−"));
    let mut fields = ui.new_child(egui::UiBuilder::new().max_rect(row));
    if app.login.pending {
        fields.disable();
    }
    let code = phone_field(
        &mut fields,
        code_rect,
        &mut form.code,
        "+",
        3.0,
        "dial-code",
    );
    let number = phone_field(
        &mut fields,
        number_rect,
        &mut form.number,
        &pattern,
        12.0,
        "national-number",
    );
    if code.changed() || number.changed() {
        form.update(code.changed());
        app.login.error = None;
    }
    if let Some(error) = &app.login.error {
        ui.painter().text(
            egui::pos2(row.center().x, top + 235.0),
            Align2::CENTER_TOP,
            error,
            FontId::proportional(13.0),
            palette_color("introDescriptionFg"),
        );
    }
    ui.add_space((top + 266.0 - ui.next_widget_position().y).max(0.0));
    let enabled = !app.login.pending
        && !app.connecting
        && !app.connection_failed
        && app.login.country_search.is_none();
    if login_button(ui, "Продолжить", enabled).clicked() || submit(ui, enabled) {
        *action = Some(LoginAction::RequestCode);
    }
    if app.login.pending {
        progress(ui, "Отправляем запрос…");
    } else if app.connecting {
        progress(ui, "Проверяем сохранённую сессию…");
    } else if app.connection_failed && link_button(ui, "Повторить подключение").clicked()
    {
        *action = Some(LoginAction::Retry);
    }
    ui.add_space((top + 368.0 - ui.next_widget_position().y).max(0.0));
    ui.vertical_centered(|ui| {
        if ui
            .add_enabled_ui(enabled, |ui| link_button(ui, "Быстрый вход по QR-коду"))
            .inner
            .clicked()
        {
            app.start_qr();
        }
    });
    if app.login.show_api && !app.credentials_embedded() {
        ui.add_space(24.0);
        underlined_input(ui, &mut app.login.api_id, "API ID", false, true);
        ui.add_space(12.0);
        underlined_input(ui, &mut app.login.api_hash, "API hash", true, true);
        if link_button(ui, "Сохранить и переподключиться").clicked() {
            *action = Some(LoginAction::SaveCredentials);
        }
    }
}

fn phone_field(
    ui: &mut egui::Ui,
    rect: Rect,
    value: &mut String,
    hint: &str,
    inset: f32,
    id: &str,
) -> Response {
    let input = Rect::from_min_max(
        rect.min + Vec2::new(inset, 27.0),
        rect.max - Vec2::new(inset, 6.0),
    );
    let response = ui.place(
        input,
        egui::TextEdit::singleline(value)
            .id(egui::Id::unique(id))
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(FontId::proportional(16.0))
            .text_color(palette_color("windowFg"))
            .hint_text(
                RichText::new(hint)
                    .color(palette_color("placeholderFg"))
                    .size(16.0),
            ),
    );
    let stroke = if response.has_focus() {
        Stroke::new(2.0, palette_color("windowBgActive"))
    } else {
        Stroke::new(1.0, palette_color("inputBorderFg"))
    };
    ui.painter()
        .hline(rect.x_range(), rect.bottom() - stroke.width * 0.5, stroke);
    response
}

fn country_picker(ctx: &egui::Context, login: &mut crate::app::LoginState) {
    let Some(query) = &mut login.country_search else {
        return;
    };
    let mut choice = None;
    let mut close = false;
    let frame = egui::Frame::new()
        .fill(palette_color("windowBg"))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(14, 12));
    let modal = egui::Modal::new(egui::Id::unique("intro-countries"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width((ui.ctx().content_rect().width() - 48.0).clamp(150.0, 292.0));
            ui.heading("Выберите страну");
            let response = ui.add(
                egui::TextEdit::singleline(query)
                    .id(egui::Id::unique("country-query"))
                    .hint_text("Поиск")
                    .desired_width(f32::INFINITY),
            );
            let needle = query.trim().trim_start_matches('+').to_lowercase();
            let countries = &login.phone_input.countries;
            let matches: Vec<_> = countries
                .iter()
                .enumerate()
                .filter(|(_, c)| {
                    needle.is_empty()
                        || c.name.to_lowercase().contains(&needle)
                        || c.iso.eq_ignore_ascii_case(&needle)
                        || c.code.starts_with(&needle)
                })
                .map(|(index, _)| index)
                .collect();
            let key = egui::Id::unique("intro-country-selection");
            let mut selected = if response.changed() {
                0
            } else {
                ui.data(|d| d.get_temp::<usize>(key).unwrap_or(0))
            };
            let moved = ui.input_mut(|i| {
                if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                    selected = selected.saturating_add(1);
                    true
                } else if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                    selected = selected.saturating_sub(1);
                    true
                } else {
                    false
                }
            });
            selected = selected.min(matches.len().saturating_sub(1));
            ui.data_mut(|d| d.insert_temp(key, selected));
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                choice = matches.get(selected).copied();
            }
            let height = (ui.ctx().content_rect().height() - 170.0).clamp(72.0, 380.0);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .max_height(height)
                .min_scrolled_height(height)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if matches.is_empty() {
                        ui.label("Ничего не найдено");
                    }
                    for (row, &index) in matches.iter().enumerate() {
                        let c = &countries[index];
                        let (rect, response) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 36.0),
                            Sense::click(),
                        );
                        if row == selected && moved {
                            response.scroll_to_me(None);
                        }
                        if !ui.is_rect_visible(rect) {
                            continue;
                        }
                        if response.hovered() || row == selected {
                            ui.painter()
                                .rect_filled(rect, 0, palette_color("windowBgOver"));
                        }
                        let code = format!("+{}", c.code);
                        let code_rect = ui.painter().text(
                            rect.right_center() - Vec2::new(8.0, 0.0),
                            Align2::RIGHT_CENTER,
                            code,
                            FontId::proportional(13.0),
                            palette_color("windowSubTextFg"),
                        );
                        let name_clip = Rect::from_min_max(
                            rect.min,
                            egui::pos2(code_rect.left() - 6.0, rect.bottom()),
                        );
                        ui.painter()
                            .with_clip_rect(ui.clip_rect().intersect(name_clip))
                            .text(
                                rect.left_center() + Vec2::new(8.0, 0.0),
                                Align2::LEFT_CENTER,
                                &c.name,
                                theme::semibold(13.0),
                                palette_color("windowFg"),
                            );
                        if response
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            choice = Some(index);
                        }
                    }
                });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = link_button(ui, "Закрыть").clicked();
            });
        });
    if let Some(index) = choice {
        login.phone_input.select(index);
        login.phone_input.edited = true;
        login.error = None;
        close = true;
    }
    if close || modal.should_close() {
        login.country_search = None;
        ctx.data_mut(|d| d.remove::<usize>(egui::Id::unique("intro-country-selection")));
        ctx.memory_mut(|m| m.request_focus(egui::Id::unique("national-number")));
    }
}

fn code_step(ui: &mut egui::Ui, app: &mut RAyugramApp, action: &mut Option<LoginAction>) {
    heading(ui, &format_phone(&app.login.phone), &code_description(app));
    ui.add_space(40.0);
    let count = app.login.code_length.clamp(1, 6);
    let width = count as f32 * 40.0 + (count - 1) as f32 * 10.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 50.0), Sense::click());
    let input_id = egui::Id::unique("login-code-input");
    let mut input_rect = rect;
    input_rect.set_width(width);
    let response_input = ui.put(
        input_rect,
        egui::TextEdit::singleline(&mut app.login.code)
            .id(input_id)
            .frame(egui::Frame::NONE)
            .text_color(Color32::TRANSPARENT)
            .char_limit(count)
            .desired_width(width)
            .margin(egui::Margin::ZERO),
    );
    if response_input.changed() {
        app.login
            .code
            .retain(|character| character.is_ascii_digit());
        app.login.code.truncate(count);
        app.login.error = None;
    }
    let focused = response_input.has_focus();
    let active = app.login.code.len().min(count - 1);
    for index in 0..count {
        let cell = Rect::from_min_size(
            Pos2::new(rect.left() + index as f32 * 50.0, rect.top()),
            Vec2::new(40.0, 50.0),
        );
        let border = if app.login.error.is_some() {
            palette_color("activeLineFgError")
        } else if focused && index == active {
            palette_color("windowActiveTextFg")
        } else {
            palette_color("windowBgRipple")
        };
        ui.painter().rect(
            cell,
            6.0,
            palette_color("windowBgOver"),
            Stroke::new(4.0, border),
            egui::StrokeKind::Inside,
        );
        if let Some(digit) = app.login.code.as_bytes().get(index) {
            ui.painter().text(
                cell.center(),
                Align2::CENTER_CENTER,
                char::from(*digit),
                FontId::proportional(20.0),
                palette_color("windowFg"),
            );
        }
    }
    let enabled = !app.login.pending && app.login.code.len() == count;
    if (response_input.changed() && enabled) || submit(ui, enabled) {
        *action = Some(if app.login.step == LoginStep::EmailCode {
            LoginAction::VerifyEmail
        } else {
            LoginAction::SignIn
        });
    }
    if response.clicked() {
        ui.memory_mut(|memory| memory.request_focus(input_id));
    }
    if app.login.pending {
        progress(ui, "Проверяем код…");
    }
    ui.add_space(24.0);
    ui.vertical_centered(|ui| {
        if link_button(ui, "Не получили код в Telegram?").clicked() && !app.login.pending
        {
            *action = Some(LoginAction::ResendCode);
        }
    });
}

fn recovery_step(ui: &mut egui::Ui, app: &mut RAyugramApp, action: &mut Option<LoginAction>) {
    let description = app
        .login
        .recovery_email_pattern
        .as_deref()
        .unwrap_or("указанный при регистрации адрес");
    heading(
        ui,
        "Восстановление пароля",
        &format!(
            "Код восстановления отправлен на {description}.\nПосле подтверждения облачный пароль будет сброшен."
        ),
    );
    ui.add_space(22.0);
    underlined_input(
        ui,
        &mut app.login.recovery_code,
        "Код из письма",
        false,
        !app.login.pending,
    );
    if app.login.password_has_secure_values {
        ui.add_space(10.0);
        ui.label(
            RichText::new("На аккаунте есть защищённые данные. Проверьте их после входа.")
                .color(palette_color("windowSubTextFg"))
                .size(12.0),
        );
    }
    ui.add_space(24.0);
    let enabled = !app.login.pending;
    if login_button(ui, "Сбросить пароль и войти", enabled).clicked() || submit(ui, enabled)
    {
        *action = Some(LoginAction::RecoverPassword);
    }
    if app.login.pending {
        progress(ui, "Проверяем код восстановления…");
    }
}

fn code_description(app: &RAyugramApp) -> String {
    if let Some(pattern) = &app.login.email_pattern {
        return format!("Код отправлен на {pattern}");
    }
    match app.login.code_type.as_ref() {
        Some(grammers_tl_types::enums::auth::SentCodeType::App(_)) => {
            "Мы отправили код в приложение Telegram\nна другом вашем устройстве.".into()
        }
        Some(grammers_tl_types::enums::auth::SentCodeType::Sms(_))
        | Some(grammers_tl_types::enums::auth::SentCodeType::FirebaseSms(_))
        | Some(grammers_tl_types::enums::auth::SentCodeType::FragmentSms(_)) => {
            "Мы отправили код по SMS.".into()
        }
        Some(grammers_tl_types::enums::auth::SentCodeType::Call(_))
        | Some(grammers_tl_types::enums::auth::SentCodeType::FlashCall(_))
        | Some(grammers_tl_types::enums::auth::SentCodeType::MissedCall(_)) => {
            "Код поступит по телефонному звонку.".into()
        }
        Some(grammers_tl_types::enums::auth::SentCodeType::EmailCode(_)) => {
            "Мы отправили код на ваш email.".into()
        }
        _ => "Введите код подтверждения.".into(),
    }
}

fn email_step(ui: &mut egui::Ui, app: &mut RAyugramApp, action: &mut Option<LoginAction>) {
    heading(
        ui,
        "Ваш email",
        "Для завершения входа Telegram попросит\nподтвердить адрес электронной почты.",
    );
    ui.add_space(22.0);
    underlined_input(
        ui,
        &mut app.login.email_input,
        "Email",
        false,
        !app.login.pending,
    );
    ui.add_space(24.0);
    let enabled = !app.login.pending && !app.connecting;
    if login_button(ui, "Продолжить", enabled).clicked() || submit(ui, enabled) {
        *action = Some(LoginAction::RequestEmailCode);
    }
    if app.login.pending {
        progress(ui, "Отправляем письмо…");
    }
}

fn signup_step(ui: &mut egui::Ui, app: &mut RAyugramApp, action: &mut Option<LoginAction>) {
    heading(ui, "Ваше имя", "Введите имя и фамилию для нового аккаунта.");
    ui.add_space(22.0);
    underlined_input(ui, &mut app.login.signup_first_name, "Имя", false, true);
    ui.add_space(14.0);
    underlined_input(
        ui,
        &mut app.login.signup_last_name,
        "Фамилия (необязательно)",
        false,
        true,
    );
    if let Some(terms) = &app.login.signup_terms {
        let grammers_tl_types::enums::help::TermsOfService::Service(terms) = terms;
        ui.add_space(16.0);
        ui.label(
            RichText::new(&terms.text)
                .color(palette_color("windowSubTextFg"))
                .size(12.0),
        );
        if terms.popup {
            ui.checkbox(&mut app.login.terms_accepted, "Я принимаю условия Telegram");
        }
    }
    ui.add_space(24.0);
    let enabled = !app.login.pending;
    if login_button(ui, "Завершить регистрацию", enabled).clicked() || submit(ui, enabled)
    {
        *action = Some(LoginAction::SignUp);
    }
    if app.login.pending {
        progress(ui, "Создаём аккаунт…");
    }
}

fn format_phone(phone: &str) -> String {
    let digits: String = phone.chars().filter(char::is_ascii_digit).collect();
    if digits.len() == 11 && digits.starts_with('7') {
        format!(
            "+7 {} {}-{}-{}",
            &digits[1..4],
            &digits[4..7],
            &digits[7..9],
            &digits[9..11]
        )
    } else {
        phone.to_owned()
    }
}

fn password_step(ui: &mut egui::Ui, app: &mut RAyugramApp, action: &mut Option<LoginAction>) {
    heading(ui, "Облачный пароль", "Включена двухэтапная аутентификация");
    ui.add_space(22.0);
    underlined_input(
        ui,
        &mut app.login.password,
        "Облачный пароль",
        true,
        !app.login.pending,
    );
    if let Some(hint) = &app.login.password_hint {
        ui.add_space(8.0);
        ui.label(
            RichText::new(format!("Подсказка: {hint}"))
                .color(palette_color("windowFg"))
                .size(13.0),
        );
    }
    ui.add_space(24.0);
    let enabled = !app.login.pending;
    if login_button(ui, "Продолжить", enabled).clicked() || submit(ui, enabled) {
        *action = Some(LoginAction::CheckPassword);
    }
    if app.login.pending {
        progress(ui, "Проверяем пароль…");
    }
    if app.login.password_has_recovery {
        ui.add_space(16.0);
        ui.vertical_centered(|ui| {
            if link_button(ui, "Забыли облачный пароль?").clicked() {
                *action = Some(LoginAction::RequestRecovery);
            }
        });
    }
}

fn qr_step(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    let top = ui.next_widget_position().y + 18.0;
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.vertical_centered(|ui| {
        if app.login.qr_texture.is_none()
            && let Some(payload) = app.login.qr_payload.as_deref()
            && let Some(image) = super::peer_qr::login_image(payload)
        {
            app.login.qr_texture = Some(ui.ctx().load_texture(
                "telegram-login-qr", image, TextureOptions::NEAREST,
            ));
        }
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(204.), Sense::hover());
        if let Some(texture) = &app.login.qr_texture {
            ui.painter().image(
                texture.id(),
                Rect::from_center_size(rect.center(), texture.size_vec2()),
                Rect::from_min_max(Pos2::ZERO, egui::pos2(1.,1.)),
                Color32::WHITE,
            );
        } else {
            ui.painter().rect_filled(Rect::from_center_size(rect.center(), Vec2::splat(188.)),8.,Color32::WHITE);
            ui.painter().circle_filled(rect.center(), 22., QR_BLUE);
            paint_icon(ui.painter(), &app.assets.qr_plane, Rect::from_center_size(rect.center(),Vec2::splat(35.)),Color32::WHITE);
            ui.place(Rect::from_center_size(rect.center(), Vec2::splat(50.)),egui::Spinner::new().size(50.).color(QR_BLUE));
        }
        ui.add_space((top + 196.0 - ui.next_widget_position().y).max(0.0));
        ui.label(
            RichText::new(super::language::key_text("lng_intro_qr_title","Сканируйте с телефона").as_ref())
                .font(theme::semibold(20.0))
                .color(palette_color("introTitleFg")),
        );
    });
    ui.add_space((top + 232.0 - ui.next_widget_position().y).max(0.0));
    for (index, step) in [
        "Запустите Telegram на телефоне",
        "Откройте Настройки > Устройства > Подключить устройство",
        "Сканируйте этот код для авторизации",
    ]
    .iter()
    .enumerate()
    {
        ui.add_space(8.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_sized(
                [20.0, 16.0],
                egui::Label::new(
                    RichText::new(format!("{}.", index + 1))
                        .color(palette_color("windowFg")),
                ),
            );
            ui.add(
                egui::Label::new(RichText::new(super::language::key_text(["lng_intro_qr_step1","lng_intro_qr_step2","lng_intro_qr_step3"][index], step).as_ref()).color(palette_color("windowFg")))
                    .wrap_mode(egui::TextWrapMode::Wrap),
            );
        });
    }
    ui.add_space((top + 360.0 - ui.next_widget_position().y).max(0.0));
    ui.vertical_centered(|ui| {
        ui.add_enabled_ui(!app.login.pending, |ui| {
            ui.vertical_centered(|ui| {
                let phone = link_button(ui, "Вход по номеру телефона");
                if phone.clicked() {
                    app.stop_qr();
                    app.login.step = LoginStep::Phone;
                }
                if app.login.passkeys_enabled && let Some(parent) = app.store_settings.window.filter(|h| *h!=0) {
                    ui.add_space((phone.rect.top()+27.-ui.next_widget_position().y).max(0.));
                    if link_button(ui, "Вход с ключом доступа").clicked() {
                        app.start_passkey(parent);
                    }
                }
            });
        });
        if app.connection_failed && link_button(ui, "Повторить подключение").clicked()
        {
            app.retry_connection();
        }
    });
}

fn heading(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.label(
        RichText::new(super::language::text(title).as_ref())
            .font(theme::semibold(17.0))
            .color(palette_color("introTitleFg")),
    );
    ui.add_space(10.0);
    ui.label(
        RichText::new(super::language::text(subtitle).as_ref())
            .size(13.0)
            .color(palette_color("introDescriptionFg")),
    );
}

fn underlined_input(
    ui: &mut egui::Ui,
    value: &mut String,
    hint: &str,
    password: bool,
    enabled: bool,
) -> Response {
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width().max(1.0), 61.0),
        Sense::hover(),
    );
    let inner = Rect::from_min_size(
        Pos2::new(rect.left(), rect.top() + 27.0),
        Vec2::new(rect.width(), 24.0),
    );
    let response = ui
        .add_enabled_ui(enabled, |ui| {
            ui.put(
                inner,
                egui::TextEdit::singleline(value)
                    .frame(egui::Frame::NONE)
                    .hint_text(
                        RichText::new(hint)
                            .color(palette_color("placeholderFg"))
                            .size(16.0),
                    )
                    .password(password)
                    .font(FontId::proportional(16.0))
                    .text_color(palette_color("windowFg"))
                    .margin(egui::Margin::ZERO)
                    .desired_width(f32::INFINITY),
            )
        })
        .inner;
    ui.painter().line_segment(
        [
            Pos2::new(rect.left(), rect.bottom()),
            Pos2::new(rect.right(), rect.bottom()),
        ],
        if response.has_focus() {
            Stroke::new(2.0, palette_color("activeLineFg"))
        } else {
            Stroke::new(1.0, palette_color("inputBorderFg"))
        },
    );
    response
}

fn intro_country_field(ui: &mut egui::Ui, country: &str, arrow: &egui::TextureHandle) -> Response {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width().max(1.0), 61.0),
        Sense::click(),
    );
    ui.painter().text(
        Pos2::new(rect.left() + 3.0, rect.top() + 27.0),
        Align2::LEFT_TOP,
        country,
        FontId::proportional(16.0),
        palette_color("windowFg"),
    );
    let arrow_rect = Rect::from_center_size(
        Pos2::new(rect.right() - 14.0, rect.top() + 41.0),
        Vec2::new(12.0, 8.0),
    );
    paint_icon(ui.painter(), arrow, arrow_rect, palette_color("menuIconFg"));
    ui.painter().line_segment(
        [
            Pos2::new(rect.left(), rect.bottom()),
            Pos2::new(rect.right(), rect.bottom()),
        ],
        Stroke::new(1.0, palette_color("inputBorderFg")),
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn login_button(ui: &mut egui::Ui, text: &str, enabled: bool) -> Response {
    let label=super::language::text(text);
    let text=label.as_ref();
    ui.add_enabled_ui(enabled, |ui| {
        let width = FORM_WIDTH.min(ui.available_width().max(1.0));
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 42.0), Sense::click());
        let fill = if !enabled {
            palette_color("activeButtonBg").gamma_multiply(0.55)
        } else if response.hovered() {
            palette_color("activeButtonBgOver")
        } else {
            palette_color("activeButtonBg")
        };
        ui.painter().rect_filled(rect, 6.0, fill);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            theme::semibold(14.0),
            if enabled {
                Color32::WHITE
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 140)
            },
        );
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    })
    .inner
}

fn link_button(ui: &mut egui::Ui, text: &str) -> Response {
    let response = ui.add(
        egui::Label::new(
            RichText::new(super::language::text(text).as_ref())
                .size(13.0)
                .color(palette_color("windowActiveTextFg")),
        )
        .sense(Sense::click()),
    );
    if response.hovered() {
        let rect = response.rect;
        ui.painter().line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(1.0, palette_color("windowActiveTextFg")),
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn intro_settings_button(ui: &mut egui::Ui) -> Response {
    let text = super::language::text("Настройки").to_uppercase();
    let font = theme::semibold(14.);
    let ink = palette_color("lightButtonFg");
    let galley = ui.painter().layout_no_wrap(text.clone(),font,ink);
    let (rect,button) = ui.allocate_exact_size(Vec2::new(galley.size().x.ceil()+30.,34.),Sense::click());
    let rect = rect.translate(egui::vec2(0.,-1.));
    if button.hovered() || button.is_pointer_button_down_on() {
        ui.painter().rect_filled(rect,4.,palette_color(if button.is_pointer_button_down_on() {
            "lightButtonBgRipple"
        } else { "lightButtonBgOver" }));
    }
    ui.painter().galley(rect.center() - galley.size()*0.5,galley,ink);
    button.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,ui.is_enabled(),text.as_str()));
    button.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn back_button(ui: &mut egui::Ui) -> Response {
    let texture = super::assets::load_adaptive_mask(ui.ctx(), "intro-back", [
        include_bytes!("../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/box_button_back.png"),
        include_bytes!("../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/box_button_back@2x.png"),
        include_bytes!("../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/box_button_back@3x.png"),
    ]);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::click());
    response.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,ui.is_enabled(),"Назад"));
    if response.is_pointer_button_down_on() {
        ui.painter().circle_filled(rect.center(),20.,palette_color("windowBgRipple"));
    }
    paint_icon(
        ui.painter(),
        &texture,
        Rect::from_center_size(rect.center(), Vec2::splat(16.0)),
        if response.hovered() {
            palette_color("menuIconFgOver")
        } else {
            palette_color("menuIconFg")
        },
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn progress(ui: &mut egui::Ui, text: &str) {
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.add(
            egui::Spinner::new()
                .size(15.0)
                .color(palette_color("windowBgActive")),
        );
        ui.label(
            RichText::new(text)
                .color(palette_color("windowSubTextFg"))
                .size(12.0),
        );
    });
}

fn submit(ui: &egui::Ui, enabled: bool) -> bool {
    enabled && ui.input(|input| input.key_pressed(egui::Key::Enter))
}

use super::*;
use crate::ui::{controls, scroll};

pub(super) enum Popup {
    Details(Row, Instant),
    Rename(String, bool),
    Ttl(i32),
    Confirm {
        key: Key,
        domain: String,
        bot: String,
        block: bool,
    },
}

impl Popup {
    pub(super) fn confirm(row: Row) -> Self {
        Self::Confirm {
            key: row.key,
            domain: row.subtitle,
            bot: row.name,
            block: false,
        }
    }
    pub(super) fn all(key: Key) -> Self {
        Self::Confirm {
            key,
            domain: String::new(),
            bot: String::new(),
            block: false,
        }
    }
}

enum Decision {
    Keep,
    Close,
    Next(Popup),
    Device(Action),
    Web(WebAction),
    Rename(String),
}

pub(in crate::ui) fn overlay(root: &egui::Ui, app: &mut RAyugramApp) {
    let Some(mut popup) = app.devices.popup.take() else {
        return;
    };
    let decision = match &mut popup {
        Popup::Details(row, opened) => {
            let mut close = false;
            let mut disconnect = false;
            let modal = join::dialog(root, "authorization-info").show(root.ctx(), |ui| {
                let width = 364f32.min((root.max_rect().width() - 20.).max(1.));
                ui.set_width(width);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let view = scroll::vertical(ui, "authorization-info", false)
                    .max_height((root.max_rect().height() - 74.).max(1.))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.set_width(width);
                        details(ui, app, row, *opened);
                    });
                scroll::overlay(ui, &view, scroll::Kind::Dialogs);
                let (r, _) = ui.allocate_exact_size(vec2(width, 54.), Sense::hover());
                close = modal_footer_button(ui, r, r.right() - 10., "Готово", true).0;
                if !row.current {
                    let label = if matches!(row.key, Key::Device(_)) {
                        "Завершить сеанс"
                    } else {
                        "Отключить"
                    };
                    let width = ui
                        .painter()
                        .layout_no_wrap(label.into(), semibold(14.), color("attentionButtonFg"))
                        .size()
                        .x;
                    disconnect =
                        footer_button_style(ui, r, r.left() + 39. + width, label, true, true).0;
                }
            });
            if close || modal.should_close() {
                Decision::Close
            } else if disconnect {
                Decision::Next(Popup::Confirm {
                    key: row.key,
                    domain: row.subtitle.clone(),
                    bot: row.name.clone(),
                    block: false,
                })
            } else {
                Decision::Keep
            }
        }
        Popup::Confirm {
            key,
            domain,
            bot,
            block,
        } => confirm(root, app, *key, domain, bot, block),
        Popup::Rename(name, focus) => rename(root, name, focus),
        Popup::Ttl(days) => lifetime(root, app, days),
    };
    match decision {
        Decision::Keep => app.devices.popup = Some(popup),
        Decision::Close => {}
        Decision::Next(popup) => app.devices.popup = Some(popup),
        Decision::Device(a) => request(app, a),
        Decision::Web(a) => request_web(app, a),
        Decision::Rename(model) => {
            if app.settings.custom_device_model != model {
                app.settings.custom_device_model = model;
                app.settings_save_after = Some(Instant::now() + Duration::from_millis(500));
            }
        }
    }
}

fn details(ui: &mut egui::Ui, app: &RAyugramApp, row: &Row, opened: Instant) {
    let (cover, _) = ui.allocate_exact_size(vec2(ui.available_width(), 167.), Sense::hover());
    let x = cover.center().x;
    let y = cover.top();
    row.avatar(ui, app, pos2(x, y + 61.), Some(opened));
    for (text, top, font, fg) in [
        (&row.name, 117., semibold(20.), color("boxTitleFg")),
        (
            &row.subtitle,
            139.,
            FontId::proportional(13.),
            color("windowSubTextFg"),
        ),
    ] {
        let text = elided_text(
            ui,
            app.display_text(text),
            font.clone(),
            fg,
            cover.width() - 32.,
        )
        .0;
        ui.painter()
            .text(pos2(x, y + top), Align2::CENTER_CENTER, text, font, fg);
    }
    appearance::divider_bar(ui);
    ui.add_space(13.);
    subsection_title(ui, "Информация");
    let mut field = |icon: &'static [u8], label: &str, value: &str| {
        if value.is_empty() {
            return;
        }
        let fg = color("windowFg");
        let mut job = egui::text::LayoutJob::simple(
            app.display_text(value).into(),
            FontId::proportional(14.),
            fg,
            (ui.available_width() - 85.).max(1.),
        );
        job.sections[0].format.line_height = Some(22.);
        let galley = ui.painter().layout_job(job);
        let (r, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), 31. + galley.size().y),
            Sense::hover(),
        );
        paint_icon(
            ui.painter(),
            &source_texture(ui, icon),
            Rect::from_center_size(r.min + vec2(32., 27.), Vec2::splat(24.)),
            color("windowBoldFg"),
        );
        ui.painter().galley(r.min + vec2(61., 5.), galley, fg);
        ui.painter().text(
            r.left_bottom() + vec2(61., -16.),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.),
            color("windowSubTextFg"),
        );
    };
    field(
        menu!("devices"),
        if row.system.is_some() {
            "Приложение"
        } else {
            "Браузер"
        },
        &row.info,
    );
    if let Some(system) = &row.system {
        field(menu!("info"), "Версия системы", system);
    }
    if let Some(official) = row.official {
        field(
            menu!("info"),
            "Официальное приложение",
            if official { "Да" } else { "Нет" },
        );
    }
    field(menu!("ip_address"), "IP-адрес", &row.ip);
    field(menu!("payment_address"), "Геопозиция", &row.place);
    ui.add_space(8.);
    if !row.place.is_empty() {
        divider_text(
            ui,
            "Данные о геопозиции основаны на IP-адресе и могут быть неточными.",
        );
    }
}

fn confirm(
    root: &egui::Ui,
    app: &RAyugramApp,
    key: Key,
    domain: &str,
    bot: &str,
    block: &mut bool,
) -> Decision {
    let web = matches!(key, Key::Site { .. } | Key::AllSites);
    let single = matches!(key, Key::Site { .. });
    let (heading, body) = match key {
        Key::Device(_) => ("", "Завершить этот сеанс?".to_owned()),
        Key::OtherDevices => (
            "",
            "Вы точно хотите завершить все сеансы, кроме текущего?".to_owned(),
        ),
        Key::Site { .. } => (
            "Отключить сайт",
            format!("Вы точно хотите отключить {}?", app.display_text(domain)),
        ),
        Key::AllSites => (
            "Отключить сайты",
            "Вы точно хотите отключить все сайты, где авторизованы через Telegram?".to_owned(),
        ),
    };
    let mut save = false;
    let mut cancel = false;
    let modal = join::dialog(root, "authorization-confirm").show(root.ctx(), |ui| {
        let top = if web { 48. } else { 22. };
        let mut job =
            egui::text::LayoutJob::simple(body, FontId::proportional(14.), color("windowFg"), 272.);
        job.sections[0].format.line_height = Some(22.);
        let galley = ui.painter().layout_job(job);
        let extra = if single { 44. } else { 0. };
        let (r, _) = ui.allocate_exact_size(
            vec2(320., top + galley.size().y + 62. + extra),
            Sense::hover(),
        );
        if web {
            join::heading(ui, r, heading);
        }
        ui.painter()
            .galley(r.min + vec2(24., top), galley, color("windowFg"));
        if single {
            let rect = Rect::from_min_size(r.left_bottom() + vec2(24., -76.), vec2(272., 22.));
            let response = ui
                .interact(rect, ui.scope_id().with("block-bot"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() {
                *block = !*block;
            }
            controls::check_with_id(
                ui,
                response.id,
                Rect::from_min_size(rect.min, Vec2::splat(22.)),
                *block,
                response.hovered(),
            );
            let title = format!("Заблокировать {}", app.display_text(bot));
            paint_left_elided(
                ui,
                rect,
                &title,
                FontId::proportional(14.),
                color("windowFg"),
                rect.left() + 34.,
                rect.right(),
            );
        }
        let footer = Rect::from_min_max(r.left_bottom() - vec2(0., 54.), r.max);
        let (yes, left) = footer_button_style(
            ui,
            footer,
            r.right() - 10.,
            if web {
                "Отключить"
            } else {
                "Завершить"
            },
            true,
            true,
        );
        save = yes;
        cancel = modal_footer_button(ui, footer, left - 6., "Отмена", true).0;
    });
    if cancel || modal.should_close() {
        return Decision::Close;
    }
    if !save {
        return Decision::Keep;
    }
    dispatch(&app.devices, key, *block)
}

fn dispatch(state: &State, key: Key, block: bool) -> Decision {
    match key {
        Key::Device(hash) if state.snapshot.as_ref().is_some_and(|d| d.terminable(hash)) => {
            Decision::Device(Action::Terminate(hash))
        }
        Key::OtherDevices
            if state
                .snapshot
                .as_ref()
                .is_some_and(|d| d.sessions.iter().any(|s| !s.current)) =>
        {
            Decision::Device(Action::TerminateOthers)
        }
        Key::Site { hash, bot }
            if state.sites.as_ref().is_some_and(|s| {
                s.logins
                    .iter()
                    .any(|l| l.entry.hash == hash && l.entry.bot_id == bot)
            }) =>
        {
            Decision::Web(WebAction::Disconnect { hash, bot, block })
        }
        Key::AllSites if state.sites.as_ref().is_some_and(|s| !s.logins.is_empty()) => {
            Decision::Web(WebAction::DisconnectAll)
        }
        _ => Decision::Close,
    }
}

fn rename(root: &egui::Ui, name: &mut String, focus: &mut bool) -> Decision {
    let mut buttons = (false, false);
    let mut submit = false;
    let modal = join::dialog(root, "device-rename").show(root.ctx(), |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(320., 157.), Sense::hover());
        join::heading(ui, r, "Переименовать устройство");
        ui.painter().text(
            r.min + vec2(24., 64.),
            Align2::LEFT_CENTER,
            "Название устройства",
            semibold(14.),
            color("windowActiveTextFg"),
        );
        let field = Rect::from_min_size(r.min + vec2(24., 74.), vec2(272., 28.));
        let response = ui.put(
            field.translate(vec2(0., -6.)),
            egui::TextEdit::singleline(name)
                .font(FontId::proportional(13.))
                .margin(egui::Margin::ZERO)
                .align(Align2::LEFT_CENTER)
                .desired_width(272.)
                .frame(egui::Frame::NONE)
                .hint_text(api::DEFAULT_MODEL)
                .char_limit(api::MAX_MODEL),
        );
        if std::mem::take(focus) {
            response.request_focus();
        }
        if response.changed() && name.encode_utf16().count() > api::MAX_MODEL {
            let mut units = 0;
            name.truncate(
                name.char_indices()
                    .find(|(_, c)| {
                        units += c.len_utf16();
                        units > api::MAX_MODEL
                    })
                    .map_or(name.len(), |(i, _)| i),
            );
        }
        submit = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.painter().hline(
            field.x_range(),
            field.bottom(),
            if response.has_focus() {
                (2., color("windowBgActive"))
            } else {
                (1., color("windowSubTextFg"))
            },
        );
        buttons = join::footer(ui, r, "Сохранить", true);
    });
    if buttons.1 || modal.should_close() {
        Decision::Close
    } else if submit || buttons.0 {
        Decision::Rename(api::clean_model(name))
    } else {
        Decision::Keep
    }
}
fn lifetime(root: &egui::Ui, app: &RAyugramApp, days: &mut i32) -> Decision {
    let mut buttons = (false, false);
    let modal=join::dialog(root,"device-lifetime").show(root.ctx(),|ui|{
        ui.set_width(320.);
        ui.spacing_mut().item_spacing=Vec2::ZERO;
        let (head,_)=ui.allocate_exact_size(vec2(320.,124.),Sense::hover());
        join::heading(ui,head,"Завершение сеансов");
        join::wrap(ui,head.min+vec2(24.,48.),"Сеансы, с которых не будет никакой активности в течение этого периода, будут завершаться автоматически.",14.,272.,22.);
        for n in api::TTL_DAYS{
            if crate::ui::settings_privacy::editor::radio(ui,&ttl(n),n==*days,42.){*days=n;}
        }
        let (footer,_)=ui.allocate_exact_size(vec2(320.,54.),Sense::hover());
        buttons=join::footer(ui,footer,"Сохранить",true);
    });
    if buttons.1 || modal.should_close() {
        Decision::Close
    } else if buttons.0
        && app
            .devices
            .snapshot
            .as_ref()
            .is_some_and(|d| d.ttl != *days)
    {
        Decision::Device(Action::SetTtl(*days))
    } else if buttons.0 {
        Decision::Close
    } else {
        Decision::Keep
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn session(hash: i64, current: bool, pending: bool) -> Authorization {
        Authorization {
            current,
            hash,
            password_pending: pending,
            official_app: true,
            encrypted_requests_disabled: false,
            call_requests_disabled: false,
            unconfirmed: false,
            device_model: "PC".into(),
            platform: "Windows".into(),
            system_version: "10".into(),
            api_id: 2040,
            app_name: "Desktop".into(),
            app_version: "7002009".into(),
            date_created: 1,
            date_active: 0,
            ip: "".into(),
            country: "".into(),
            region: "".into(),
        }
    }

    #[test]
    fn devices_guard_logout_and_separate_incomplete_sessions() {
        let mut state = State::default();
        let data = Devices {
            ttl: 90,
            sessions: vec![
                session(3, true, false),
                session(9, false, false),
                session(42, false, true),
            ],
        };
        assert_eq!(data.count(), 2);
        let row = Row::device(&data.sessions[0], " PC 🖥 ");
        assert_eq!(row.name, "PC 🖥");
        assert_eq!(row.info, "Telegram Desktop 7.2.9");
        assert!(row.current);
        assert_eq!(row.active, 1);
        assert_eq!(row.key, Key::Device(0));
        state.snapshot = Some(data);
        for hash in [0, 3, 29] {
            assert!(matches!(
                dispatch(&state, Key::Device(hash), false),
                Decision::Close
            ));
        }
        assert!(matches!(
            dispatch(&state, Key::Device(9), false),
            Decision::Device(Action::Terminate(9))
        ));
        assert!(matches!(
            dispatch(&state, Key::OtherDevices, false),
            Decision::Device(Action::TerminateOthers)
        ));
        assert!(matches!(
            dispatch(&state, Key::AllSites, false),
            Decision::Close
        ));
        state.snapshot.as_mut().unwrap().sessions.truncate(1);
        assert!(matches!(
            dispatch(&state, Key::Device(9), false),
            Decision::Close
        ));
        assert!(matches!(
            dispatch(&state, Key::OtherDevices, false),
            Decision::Close
        ));
    }

    #[test]
    fn website_confirmation_binds_hash_and_bot_and_never_terminates_device() {
        let site = Login {
            entry: grammers_tl_types::types::WebAuthorization {
                hash: 123,
                bot_id: 5,
                domain: "example.org".into(),
                browser: "Edge".into(),
                platform: "PC".into(),
                date_created: 1,
                date_active: 2,
                ip: "".into(),
                region: "".into(),
            },
            name: "Test".into(),
            peer: None,
        };
        let row = Row::site(&site);
        assert_eq!(row.info, "Edge, PC");
        let key = row.key;
        assert!(matches!(
            Popup::confirm(row),
            Popup::Confirm { block: false, .. }
        ));
        let state = State {
            sites: Some(List {
                logins: vec![site],
                block_error: None,
            }),
            ..Default::default()
        };
        for selected in [false, true] {
            assert!(
                matches!(dispatch(&state,key,selected),Decision::Web(WebAction::Disconnect{hash:123,bot:5,block}) if block==selected)
            );
            assert!(matches!(
                dispatch(&state, Key::Site { hash: 123, bot: 6 }, selected),
                Decision::Close
            ));
            assert!(matches!(
                dispatch(&state, Key::Device(123), selected),
                Decision::Close
            ));
        }
        assert!(matches!(
            dispatch(&state, Key::AllSites, false),
            Decision::Web(WebAction::DisconnectAll)
        ));
    }

    #[test]
    fn rename_keeps_full_utf16_characters_and_falls_back_to_the_current_client() {
        assert_eq!(api::device_model("  \n  "), api::DEFAULT_MODEL);
        assert_eq!(api::device_model(" home   🐈  "), "home 🐈");
        assert_eq!(
            api::clean_model(&format!("{}🦊", "a".repeat(31))),
            "a".repeat(31)
        );
        assert_eq!(api::clean_model(&"🐈".repeat(18)), "🐈".repeat(16));
        assert_eq!(ttl(7), "1 нед.");
        assert_eq!(ttl(365), "12 месяцев");
    }
}

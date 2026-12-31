use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Vec2, vec2};

use super::{
    Query, RAyugramApp, Request, amount_at, blue_button, color, date_text, details_avatar,
    details_modal, divider_text, ledger_line, load_or_retry, more, no_icon_settings_row,
    paint_credit, person_row, request, row_response, semibold, show_error, subsection_title,
};
use crate::telegram::store_settings::{
    JoinedProgram, JoinedPrograms, Program, ProgramSort, Programs, Quote, Recipient, Revenue,
};

use crate::telegram::settings_security::labels::{tr,counted};
pub(super) mod checkout;

#[derive(Clone, Copy)]
pub(super) enum Action {
    Revenue,
    Gift,
    Programs,
}

#[derive(Clone, Copy)]
enum Page {
    Revenue,
    Programs,
}

#[derive(Clone)]
enum Modal {
    Topup,
    Recipients,
    Gift(Recipient),
    Program(Program),
    Joined(JoinedProgram),
}

#[derive(Default)]
pub struct Actions {
    program_peer: Option<grammers_session::types::PeerRef>,
    page: Option<Page>,
    modal: Option<Modal>,
    pub(in crate::ui::settings_store) recipients: Option<(String, Vec<Recipient>)>,
    recipient_search: String,
    focus_recipient_search: bool,
    search_after: Option<Instant>,
    pub(in crate::ui::settings_store) gift_options: Option<Vec<Quote>>,
    pub(in crate::ui::settings_store) checkout: checkout::State,
    pub(in crate::ui::settings_store) revenue: Option<Revenue>,
    sort: ProgramSort,
    programs: Option<Programs>,
    joined: Option<JoinedPrograms>,
    chart_range: Option<(usize, usize)>,
}

impl Actions {
    pub(super) fn has_modal(&self) -> bool {
        self.modal.is_some() || self.checkout.active()
    }

    pub(in crate::ui::settings_store) fn add_programs(&mut self, page: Programs) {
        if let Some(list) = &mut self.programs {
            let seen: std::collections::HashSet<_> =
                list.rows.iter().map(|item| item.peer.id).collect();
            list.rows.extend(
                page.rows
                    .into_iter()
                    .filter(|item| !seen.contains(&item.peer.id)),
            );
            list.next = page.next;
        } else {
            self.programs = Some(page);
        }
    }

    pub(in crate::ui::settings_store) fn add_joined(&mut self, page: JoinedPrograms) {
        if let Some(list) = &mut self.joined {
            let seen: std::collections::HashSet<_> =
                list.rows.iter().map(|item| item.program.peer.id).collect();
            list.rows.extend(
                page.rows
                    .into_iter()
                    .filter(|item| !seen.contains(&item.program.peer.id)),
            );
            list.next = page.next;
        } else {
            self.joined = Some(page);
        }
    }

    pub(in crate::ui::settings_store) fn program_joined(&mut self, row: JoinedProgram) {
        if let Some(list) = &mut self.joined {
            list.rows
                .retain(|item| item.program.peer.id != row.program.peer.id);
            list.rows.insert(0, row.clone());
        }
        if let Some(list) = &mut self.programs {
            list.rows.retain(|item| item.peer.id != row.program.peer.id);
        }
        if matches!(&self.modal, Some(Modal::Program(program)) if program.peer.id == row.program.peer.id)
        {
            self.modal = Some(Modal::Joined(row));
        }
    }
}

pub(super) fn discard(app: &mut RAyugramApp, query: Query) {
    app.store_settings.pending.remove(&query);
    app.store_settings.error.remove(&query);
}

pub(super) fn reset_payment(app: &mut RAyugramApp) {
    discard(app, Query::StarsPayment);
    discard(app, Query::StarsPaymentArtwork);
    app.store_settings.stars_actions.checkout.close();
}

fn close_modal(app: &mut RAyugramApp) {
    app.store_settings.stars_actions.modal = None;
    app.store_settings.stars_actions.recipients = None;
    app.store_settings.stars_actions.gift_options = None;
    discard(app, Query::StarsGiftRecipients);
    discard(app, Query::StarsGiftOptions);
    reset_payment(app);
}

// A Mini App can own the checkout while the main window shows Stars settings.
fn close_settings_modal(app: &mut RAyugramApp) {
    if app.store_settings.bot_invoice.source.is_none() {
        close_modal(app);
    }
}

pub fn close(app: &mut RAyugramApp) {
    close_settings_modal(app);
    app.store_settings.stars_actions.page = None;
    app.store_settings.open_subscription = None;
    app.store_settings.transaction = None;
}

pub fn go_back(app: &mut RAyugramApp) -> bool {
    let previous = app.store_settings.stars_actions.page.take();
    close_settings_modal(app);
    previous.is_some()
}

pub fn title(app: &RAyugramApp) -> Option<&'static str> {
    match app.store_settings.stars_actions.page? {
        Page::Revenue => Some("Баланс звёзд"),
        Page::Programs => Some("Партнёрские программы"),
    }
}

pub fn uses_cover(app: &RAyugramApp) -> bool {
    matches!(app.store_settings.stars_actions.page, Some(Page::Programs))
}

pub(super) fn activate(app: &mut RAyugramApp, action: Action) {
    match action {
        Action::Revenue => {
            app.store_settings.stars_actions.page = Some(Page::Revenue);
            app.store_settings.stars_actions.revenue = None;
            discard(app, Query::StarsRevenue);
        }
        Action::Programs => {
            open_programs(app, None);
        }
        Action::Gift => {
            close_modal(app);
            app.store_settings.stars_actions.recipient_search.clear();
            app.store_settings.stars_actions.focus_recipient_search = true;
            app.store_settings.stars_actions.search_after = None;
            app.store_settings.stars_actions.modal = Some(Modal::Recipients);
        }
    }
}

pub(in crate::ui) fn open_channel_programs(app: &mut RAyugramApp, peer: grammers_session::types::PeerRef) {
    app.open_settings(crate::ui::SettingsPage::Stars);
    open_programs(app, Some(peer));
}

fn open_programs(app: &mut RAyugramApp, peer: Option<grammers_session::types::PeerRef>) {
    switch_programs(app, peer);
    app.store_settings.stars_actions.page = Some(Page::Programs);
}

fn switch_programs(app: &mut RAyugramApp, peer: Option<grammers_session::types::PeerRef>) {
    if app.store_settings.stars_actions.program_peer != peer {
        close_settings_modal(app);
        for query in [Query::StarsPrograms, Query::StarsJoined, Query::JoinStarsProgram] {
            discard(app, query);
        }
        let state = &mut app.store_settings.stars_actions;
        state.program_peer = peer;
        state.joined = None;
        state.programs = None;
    }
}
pub(in crate::ui) fn program_list(ui:&mut egui::Ui,app:&mut RAyugramApp, peer:grammers_session::types::PeerRef) {
    switch_programs(app, Some(peer));
    programs(ui,app);
}

pub(in crate::ui) fn program_dialog(root:&egui::Ui, app:&mut RAyugramApp, peer:grammers_session::types::PeerRef)->bool {
    let state=&app.store_settings.stars_actions;
    if state.program_peer != Some(peer) || !state.has_modal() {return false;}
    show_modal(root,app);
    true
}

pub(super) fn open_topup(app: &mut RAyugramApp) {
    close_modal(app);
    app.store_settings.required_stars = None;
    app.store_settings.expanded_topup = false;
    app.store_settings.stars_actions.modal = Some(Modal::Topup);
}

pub(super) fn subpage(ui: &mut egui::Ui, app: &mut RAyugramApp) -> bool {
    match app.store_settings.stars_actions.page {
        None => return false,
        Some(Page::Revenue) => revenue(ui, app),
        Some(Page::Programs) => {
            programs(ui, app);
            if app.store_settings.bot_invoice.source.is_none() {
                show_modal(ui, app);
            }
        }
    }
    true
}

fn pane_title(ui: &mut egui::Ui, title: &str, show_close: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 57.), Sense::hover());
    ui.painter().text(
        rect.left_center() + vec2(23., if show_close { -1. } else { -4. }),
        Align2::LEFT_CENTER,
        title,
        semibold(17.),
        color("windowBoldFg"),
    );
    if !show_close {
        return;
    }
    let target = Rect::from_center_size(rect.right_center() - vec2(23., 0.), Vec2::splat(40.));
    let response = ui.interact(
        target,
        ui.scope_id().with("close-credits-box"),
        Sense::click(),
    );
    let close = crate::ui::assets::load_adaptive_mask(
        ui.ctx(),
        "credits-box-close",
        super::masks!("info/info_close"),
    );
    crate::ui::paint_icon(
        ui.painter(),
        &close,
        Rect::from_center_size(target.center(), Vec2::splat(24.)),
        color(if response.hovered() {
            "menuIconFgOver"
        } else {
            "menuIconFg"
        }),
    );
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        ui.close();
    }
}

fn pane_scroll(
    ui: &mut egui::Ui,
    salt: &'static str,
    reserve: f32,
    body: impl FnOnce(&mut egui::Ui),
) {
    let height = (ui.ctx().content_rect().height() - reserve - 44.).max(44.);
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), height),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            let scroll = crate::ui::scroll::vertical(ui, salt, false)
                .max_height(height)
                .auto_shrink([false, true])
                .show(ui, body);
            crate::ui::scroll::overlay(ui, &scroll, crate::ui::scroll::Kind::Dialogs);
        },
    );
}

fn pane_button(ui: &mut egui::Ui, title: &str, enabled: bool) -> egui::Response {
    ui.vertical_centered(|ui| {
        ui.add_space(12.);
        let button = blue_button(ui, title, ui.available_width() - 44., false, enabled);
        ui.add_space(15.);
        button
    })
    .inner
}

fn footer_button(ui: &mut egui::Ui, label: &str) -> bool {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 54.),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.add_space(16.);
            ui.add_sized(
                [72., 36.],
                egui::Button::new(egui::RichText::new(label).color(color("windowActiveTextFg")))
                    .frame(false),
            )
            .clicked()
        },
    )
    .inner
}

pub(super) fn show_modal(ui: &egui::Ui, app: &mut RAyugramApp) {
    if checkout::show(ui, app) {
        return;
    }
    let Some(open) = app.store_settings.stars_actions.modal.clone() else {
        return;
    };
    let modal = details_modal(ui, "stars-action-modal", |ui| match open {
        Modal::Topup => {
            pane_title(ui, "Выберите количество", false);
            pane_scroll(ui, "credits-topup-options", 138., |ui| {
                quotes(ui, app, None)
            });
            ui.vertical_centered(|ui| {
                ui.add_space(11.);
                if super::blue_button_sized(ui, "Закрыть", ui.available_width() - 44., 42., false, true)
                    .clicked()
                {
                    ui.close();
                }
                ui.add_space(22.);
            });
        }
        Modal::Recipients => {
            let (header, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
            ui.painter().text(
                header.left_center() + vec2(24., 0.),
                Align2::LEFT_CENTER,
                "Подарить Звёзды Telegram",
                semibold(16.),
                color("windowBoldFg"),
            );
            recipient_search(ui, app);
            pane_scroll(ui, "credits-recipient-list", 146., |ui| recipients(ui, app));
            if footer_button(ui, "Отмена") {
                ui.close();
            }
        }
        Modal::Gift(person) => {
            pane_scroll(ui, "credits-gift-options", 75., |ui| {
                details_avatar(ui, app, &person.title, Some(person.id));
                ui.vertical_centered(|ui| {
                    ui.add_space(8.);
                    let name = app.display_text(&person.title);
                    let first = name.split_whitespace().next().unwrap_or(name);
                    ui.add_sized(
                        [ui.available_width() - 44., 44.],
                        egui::Label::new(egui::RichText::new(format!(
                            "Звёзды позволят {first} открывать контент и получать услуги в Telegram."
                        )).size(13.)).wrap(),
                    );
                    ui.add_space(14.);
                });
                subsection_title(ui, "Выберите количество");
                quotes(ui, app, Some(&person));
            });
            if footer_button(ui, "Назад") {
                reset_payment(app);
                app.store_settings.stars_actions.focus_recipient_search = true;
                app.store_settings.stars_actions.modal = Some(Modal::Recipients);
            }
        }
        Modal::Program(program) => program_details(ui, app, &program, None),
        Modal::Joined(row) => program_details(ui, app, &row.program, Some(&row)),
    });
    if modal.should_close() {
        close_modal(app);
    }
}

fn recipient_search(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    let state = &mut app.store_settings.stars_actions;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
    let icon = crate::ui::assets::load_adaptive_mask(
        ui.ctx(),
        "stars-recipient-search",
        super::masks!("menu/search"),
    );
    let target = Rect::from_center_size(row.left_center() + vec2(26., 0.), Vec2::splat(20.));
    crate::ui::paint_icon(ui.painter(), &icon, target, color("menuIconFg"));
    let input = Rect::from_min_max(
        row.left_top() + vec2(45., 10.),
        row.right_bottom() - vec2(20., 5.),
    );
    let response = ui.put(
        input,
        egui::TextEdit::singleline(&mut state.recipient_search)
            .id_salt("stars-recipient-search")
            .frame(egui::Frame::NONE)
            .char_limit(64)
            .hint_text("Поиск"),
    );
    if state.focus_recipient_search && ui.is_visible() {
        response.request_focus();
        state.focus_recipient_search = false;
    }
    ui.painter().hline(
        row.x_range(),
        row.bottom(),
        egui::Stroke::new(1., color("shadowFg")),
    );
    if response.changed() {
        state.search_after = Some(Instant::now() + Duration::from_millis(250));
        state.recipients = None;
        discard(app, Query::StarsGiftRecipients);
    }
}

fn recipient_section(ui: &mut egui::Ui, text: &str) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 29.), Sense::hover());
    ui.painter().rect_filled(row, 0, color("windowBgOver"));
    ui.painter().text(
        row.left_center() + vec2(22., 0.),
        Align2::LEFT_CENTER,
        text,
        semibold(13.),
        color("windowSubTextFg"),
    );
}

fn recipients(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    ui.add_space(5.);
    let search = app
        .store_settings
        .stars_actions
        .recipient_search
        .trim()
        .to_owned();
    if let Some(time) = app.store_settings.stars_actions.search_after
        && time > Instant::now()
    {
        ui.ctx()
            .request_repaint_after(time.saturating_duration_since(Instant::now()));
        return;
    }
    let mut picked = None;
    let mut frequent = std::collections::HashSet::new();
    if search.is_empty() {
        for entry in &app.top_peers {
            let grammers_client::peer::Peer::User(user) = &entry.avatar_peer else {
                continue;
            };
            let grammers_tl_types::enums::User::User(raw) = &user.raw else {
                continue;
            };
            if raw.bot
                || raw.deleted
                || raw.is_self
                || raw.id == 777000
                || raw.access_hash.is_none()
            {
                continue;
            }
            if frequent.is_empty() {
                recipient_section(ui, "Частые контакты");
            }
            frequent.insert(entry.chat_id);
            let title = user.full_name();
            let presence = raw.status.as_ref().and_then(|status| {
                use crate::telegram::profile::{presence_from_raw, presence_text};
                presence_text(&presence_from_raw(status), chrono::Local::now())
            });
            let (subtitle, online) = presence
                .as_ref()
                .map_or(("был(а) давно", false), |(text, online)| {
                    (text.as_str(), *online)
                });
            if person_row(
                ui,
                app,
                entry.chat_id,
                &title,
                subtitle,
                None,
                color(if online {
                    "windowActiveTextFg"
                } else {
                    "windowSubTextFg"
                }),
            )
            .clicked()
            {
                picked = Some(Recipient {
                    flags: raw.into(),
                    id: entry.chat_id,
                    reference: raw.into(),
                    title,
                    username: raw.username.clone(),
                    online,
                });
            }
        }
    }
    if let Some(person) = picked.take() {
        pick_recipient(app, person);
        return;
    }
    let Some((_, list)) = app
        .store_settings
        .stars_actions
        .recipients
        .as_ref()
        .filter(|(term, _)| term == &search)
    else {
        load_or_retry(
            ui,
            app,
            Query::StarsGiftRecipients,
            Request::GiftRecipients(search),
        );
        return;
    };
    if list.is_empty() && frequent.is_empty() {
        divider_text(ui, "Пользователи не найдены");
        return;
    }
    if list.iter().any(|person| !frequent.contains(&person.id)) {
        recipient_section(
            ui,
            if search.is_empty() {
                "Контакты"
            } else {
                "Результаты поиска"
            },
        );
    }
    for person in list.iter().filter(|person| !frequent.contains(&person.id)) {
        let username = person
            .username
            .as_ref()
            .map_or_else(String::new, |name| format!("@{name}"));
        if person_row(
            ui,
            app,
            person.id,
            &person.title,
            &username,
            None,
            color("windowSubTextFg"),
        )
        .clicked()
        {
            picked = Some(person.clone());
        }
    }
    if let Some(person) = picked {
        pick_recipient(app, person);
    }
}

fn pick_recipient(app: &mut RAyugramApp, person: Recipient) {
    discard(app, Query::StarsGiftOptions);
    reset_payment(app);
    app.store_settings.expanded_topup = false;
    app.store_settings.stars_actions.gift_options = None;
    app.store_settings.stars_actions.modal = Some(Modal::Gift(person));
}

pub fn topup(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    if let Some(amount) = app.store_settings.required_stars {
        divider_text(ui, &format!("Необходимо звёзд для покупки: {amount}"));
    }
    let available = app.store_settings.bot_invoice.source.is_none();
    ui.add_enabled_ui(available, |ui| quotes(ui, app, None));
    if available {
        checkout::show(ui, app);
    }
}

fn number(amount: i64) -> String {
    let raw = amount.to_string();
    let mut result = String::with_capacity(raw.len() + raw.len() / 3);
    for (i, ch) in raw.chars().enumerate() {
        if i != 0 && (raw.len() - i) % 3 == 0 {
            result.push('\u{202f}');
        }
        result.push(ch);
    }
    result
}

fn quotes(ui: &mut egui::Ui, app: &mut RAyugramApp, to: Option<&Recipient>) {
    let query = if to.is_some() {
        Query::StarsGiftOptions
    } else {
        Query::Topup
    };
    let list = if to.is_some() {
        &app.store_settings.stars_actions.gift_options
    } else {
        &app.store_settings.topup
    };
    let Some(list) = list else {
        let action = to.map_or(Request::Topup, |user| {
            Request::StarsGiftOptions(user.reference)
        });
        load_or_retry(ui, app, query, action);
        return;
    };
    let pending = app
        .store_settings
        .pending
        .contains_key(&Query::StarsPayment)
        || app
            .store_settings
            .pending
            .contains_key(&Query::SubmitStarsPayment);
    let required = app.store_settings.required_stars.unwrap_or_default();
    let balance = app.store_settings.stars_available().unwrap_or_default();
    let minimum = required.saturating_sub(balance);
    let minimum = if list.iter().any(|row| row.stars >= minimum) {
        minimum
    } else {
        0
    };
    let mut picked = None;
    let mut extended = false;
    for (index, quote) in list
        .iter()
        .enumerate()
        .filter(|(_, quote)| quote.stars >= minimum)
    {
        if quote.extended && !app.store_settings.expanded_topup {
            extended = true;
            continue;
        }
        let row = ui
            .add_enabled_ui(!pending, |ui| row_response(ui, 40.))
            .inner;
        if ui.is_rect_visible(row.rect) {
            let start = row.rect.left_center() + vec2(20., 0.);
            let stack = super::super::artwork::credits_stack(ui, start, index + 1);
            let noun = match (quote.stars % 10, quote.stars % 100) {
                (1, except) if except != 11 => "звезда",
                (2..=4, except) if !(12..=14).contains(&except) => "звезды",
                _ => "звёзд",
            };
            ui.painter().text(
                start + vec2(stack + 10., 0.),
                Align2::LEFT_CENTER,
                format!("{} {noun}", number(quote.stars)),
                semibold(13.),
                color("windowFg"),
            );
            let price = super::super::price(&quote.currency, quote.amount);
            let price = price
                .split_once([',', ' '])
                .and_then(|(whole, rest)| {
                    let whole = whole.parse::<i64>().ok()?;
                    let separator = if price.contains(',') { ',' } else { ' ' };
                    Some(format!("{}{separator}{rest}", number(whole)))
                })
                .unwrap_or(price);
            ui.painter().text(
                row.rect.right_center() - vec2(22., 0.),
                Align2::RIGHT_CENTER,
                price,
                FontId::proportional(13.),
                color("windowSubTextFg"),
            );
        }
        if row.clicked() {
            picked = Some(quote.clone());
        }
    }
    if list.is_empty() {
        divider_text(ui, "Telegram не предложил доступных вариантов покупки.");
    }
    if extended {
        let row = ui
            .add_enabled_ui(!pending, |ui| row_response(ui, 40.))
            .inner;
        let ink = color("windowActiveTextFg");
        let anchor = row.rect.left_center() + vec2(36., -1.);
        ui.painter().add(egui::Shape::line(
            vec![
                anchor - vec2(6., 3.),
                anchor + vec2(0., 3.),
                anchor + vec2(6., -3.),
            ],
            egui::Stroke::new(1.4, ink),
        ));
        ui.painter().text(
            row.rect.left_center() + vec2(70., 0.),
            Align2::LEFT_CENTER,
            "Дополнительно",
            FontId::proportional(14.),
            ink,
        );
        if row.clicked() {
            app.store_settings.expanded_topup = true;
        }
    }
    if let Some(quote) = picked {
        request(
            app,
            Query::StarsPayment,
            Request::StarsPayment {
                quote,
                recipient: to.map(|recipient| recipient.reference),
                dark: ui.visuals().dark_mode,
            },
        );
    }
    if pending {
        ui.vertical_centered(|ui| {
            ui.spinner();
        });
    }
    show_error(ui, app, Query::StarsPayment);
    ui.add_space(5.);
    if crate::ui::appearance::divider_text_with_inline_link(
        ui,
        "Приобретая звёзды, Вы принимаете ",
        "условия",
        " Telegram.",
    ) {
        ui.ctx()
            .open_url(egui::OpenUrl::new_tab("https://telegram.org/tos/stars"));
    }
}

fn revenue(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    let Some(data) = &app.store_settings.stars_actions.revenue else {
        load_or_retry(
            ui,
            app,
            Query::StarsRevenue,
            Request::StarsRevenue {
                dark: ui.visuals().dark_mode,
            },
        );
        return;
    };
    ui.add_space(6.);
    chart(ui, data, &mut app.store_settings.stars_actions.chart_range);
    super::divider_bar(ui);
    subsection_title(ui, "Поступления");
    for (title, value) in [
        ("Доступный баланс", &data.available),
        ("Общий баланс", &data.current),
        ("Всего поступлений", &data.total),
    ] {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::hover());
        let amount =
            ui.painter()
                .layout_no_wrap(value.clone(), semibold(16.), color("windowBoldFg"));
        let end = rect.left() + 42. + amount.size().x;
        amount_at(ui, rect.left_top() + vec2(24., 17.), amount, true);
        if let Some(sum) = value
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|sum| *sum > 0.)
        {
            ui.painter().text(
                egui::pos2(end + 6., rect.top() + 17.),
                Align2::LEFT_CENTER,
                format!("≈${:.3}", sum * data.usd_rate).replace('.', ","),
                FontId::proportional(12.),
                color("windowSubTextFg"),
            );
        }
        ui.painter().text(
            rect.left_top() + vec2(24., 35.),
            Align2::LEFT_TOP,
            title,
            FontId::proportional(13.),
            color("windowSubTextFg"),
        );
    }
    divider_text(
        ui,
        "Покупка рекламы и получение вознаграждений за звёзды возможны не ранее чем через 21 день после поступления звёзд на баланс.",
    );
    ui.add_space(4.);
    subsection_title(ui, "Доступно");
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.), Sense::hover());
    let amount =
        ui.painter()
            .layout_no_wrap(data.available.clone(), semibold(20.), color("windowBoldFg"));
    let origin = rect.center() - vec2((amount.size().x + 18.) / 2., 4.);
    amount_at(ui, origin, amount, true);
    if let Some(date) = data
        .next_withdrawal_at
        .filter(|date| i64::from(*date) > chrono::Utc::now().timestamp())
    {
        divider_text(
            ui,
            &format!("Следующий вывод доступен {}.", date_text(date, false)),
        );
    }
    if data.withdrawal_enabled && no_icon_settings_row(ui, "Открыть Fragment", None, true).clicked()
    {
        ui.ctx()
            .open_url(egui::OpenUrl::new_tab("https://fragment.com/stars"));
    }
    if crate::ui::appearance::divider_text_with_link(
        ui,
        "Вы можете вывести от 10 звёзд через платформу Fragment. Подробнее ›",
        "Подробнее ›",
    ) {
        ui.ctx()
            .open_url(egui::OpenUrl::new_tab("https://fragment.com/about"));
    }
}

fn chart(ui: &mut egui::Ui, data: &Revenue, selection: &mut Option<(usize, usize)>) {
    let Some(graph) = &data.graph else {
        subsection_title(ui, "Поступления");
        divider_text(ui, "За этот период поступлений нет.");
        return;
    };
    let n = graph.dates.len();
    let (mut start, mut end) = selection.unwrap_or((0, n));
    end = end.clamp(1, n);
    start = start.min(end - 1);
    let (card, _) = ui.allocate_exact_size(vec2(ui.available_width(), 322.), Sense::hover());
    if !ui.is_rect_visible(card) {
        return;
    }
    let ink = color("windowSubTextFg");
    let font = FontId::proportional(11.);
    let plot = Rect::from_min_max(
        card.left_top() + vec2(22., 68.),
        card.right_top() + vec2(-22., 229.),
    );
    let overview = Rect::from_min_max(
        card.left_top() + vec2(22., 261.),
        card.right_top() + vec2(-22., 303.),
    );
    let offset = |i| overview.left() + overview.width() * i as f32 / n as f32;
    let (left, right) = (offset(start), offset(end));
    for (left_handle, x) in [(true, left), (false, right)] {
        let handle = Rect::from_center_size(egui::pos2(x, overview.center().y), vec2(15., 46.));
        let response = ui
            .interact(handle, ui.scope_id().with(left_handle), Sense::drag())
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        if response.dragged()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let index = ((pointer.x - overview.left()) / overview.width() * n as f32)
                .round()
                .max(0.) as usize;
            let minimum = n.min(7);
            if left_handle {
                start = index.min(end.saturating_sub(minimum));
            } else {
                end = index.clamp((start + minimum).min(n), n);
            }
        }
    }
    *selection = Some((start, end));
    let date = |i: usize| {
        let text = date_text((graph.dates[i] / 1_000) as i32, false);
        text.split_once(" в ")
            .map_or(text.as_str(), |(date, _)| date)
            .to_owned()
    };
    let full_date = |i: usize| {
        chrono::DateTime::from_timestamp_millis(graph.dates[i]).map_or_else(
            || date(i),
            |value| {
                format!(
                    "{} {}",
                    date(i),
                    value.with_timezone(&chrono::Local).format("%Y")
                )
            },
        )
    };
    ui.painter().text(
        card.left_top() + vec2(22., 7.),
        Align2::LEFT_TOP,
        "Поступления",
        semibold(14.),
        color("windowActiveTextFg"),
    );
    ui.painter().text(
        card.left_top() + vec2(22., 30.),
        Align2::LEFT_TOP,
        format!("{} — {}", full_date(start), full_date(end - 1)),
        font.clone(),
        ink,
    );
    let measure = |i| {
        graph
            .series
            .iter()
            .map(|series| f64::max(series.values[i], 0.))
            .sum::<f64>()
    };
    let max = (start..end).map(measure).fold(1., f64::max);
    let overview_max = (0..n).map(measure).fold(1., f64::max);
    let plot_width = plot.width() / (end - start) as f32;
    let hovering = ui.interact(
        plot,
        ui.scope_id().with("stars-statistics-chart"),
        Sense::hover(),
    );
    let hovered = hovering
        .hover_pos()
        .map(|pos| (start + ((pos.x - plot.left()) / plot_width) as usize).min(end - 1));
    for grid in 0..=5 {
        let ratio = grid as f32 / 5.;
        let y = plot.bottom() - plot.height() * ratio;
        let amount = max * f64::from(ratio);
        ui.painter().hline(
            plot.x_range(),
            y,
            egui::Stroke::new(1., color("windowBgOver")),
        );
        paint_credit(ui, egui::pos2(plot.left() + 7., y - 7.));
        ui.painter().text(
            egui::pos2(plot.left() + 15., y - 7.),
            Align2::LEFT_CENTER,
            format!("{}", amount.floor()),
            font.clone(),
            ink,
        );
        ui.painter().text(
            egui::pos2(plot.right(), y - 7.),
            Align2::RIGHT_CENTER,
            format!("≈${:.2}", amount * data.usd_rate).replace('.', ","),
            font.clone(),
            ink,
        );
    }
    for (rect, maximum, range) in [(plot, max, start..end), (overview, overview_max, 0..n)] {
        let step = rect.width() / range.len() as f32;
        let painter = ui.painter().with_clip_rect(rect);
        for (local, i) in range.enumerate() {
            let left = rect.left() + local as f32 * step;
            let mut bottom = rect.bottom();
            for series in &graph.series {
                let height = (series.values[i].max(0.) / maximum) as f32 * rect.height();
                if height < 0.5 {
                    continue;
                }
                let tint = if rect == plot && hovered == Some(i) {
                    color("creditsBg1")
                } else {
                    series
                        .color
                        .as_deref()
                        .and_then(|hex| Color32::from_hex(hex).ok())
                        .unwrap_or_else(|| color("creditsBg2"))
                };
                painter.rect_filled(
                    Rect::from_min_size(
                        egui::pos2(left, bottom - height),
                        vec2((step * 0.85).max(1.), height),
                    ),
                    0,
                    tint,
                );
                bottom -= height;
            }
        }
    }
    for i in 1..=5 {
        let ratio = i as f32 / 6.;
        let index = start + ((end - start - 1) as f32 * ratio).round() as usize;
        ui.painter().text(
            egui::pos2(plot.left() + plot.width() * ratio, plot.bottom() + 8.),
            Align2::CENTER_TOP,
            date(index),
            font.clone(),
            ink,
        );
    }
    let selected = Rect::from_min_max(
        egui::pos2(offset(start), overview.top()),
        egui::pos2(offset(end), overview.bottom()),
    );
    let stroke = egui::Stroke::new(1., ink.gamma_multiply(0.65));
    ui.painter()
        .rect_stroke(selected, 5, stroke, egui::StrokeKind::Inside);
    for (start, end) in [
        (overview.left(), selected.left()),
        (selected.right(), overview.right()),
    ] {
        ui.painter().rect_filled(
            Rect::from_min_max(
                egui::pos2(start, overview.top()),
                egui::pos2(end, overview.bottom()),
            ),
            0,
            color("windowBgOver").gamma_multiply(0.70),
        );
    }
    for x in [selected.left(), selected.right()] {
        let center = egui::pos2(x, overview.center().y);
        ui.painter().rect_filled(
            Rect::from_center_size(center, vec2(7., overview.height())),
            3,
            ink.gamma_multiply(0.68),
        );
        ui.painter().vline(
            x,
            (center.y - 5.)..=(center.y + 5.),
            egui::Stroke::new(1., color("windowFg")),
        );
    }
    if let Some(day) = hovered {
        let mut tooltip = date(day);
        for series in &graph.series {
            tooltip.push_str(&format!("\n{}: {}", series.label, series.values[day]));
        }
        hovering.on_hover_text(tooltip);
    }
}

pub(in crate::ui) fn program_cover(ui: &mut egui::Ui, setup: bool, obscured: bool) {
    let art = include_bytes!(
        "../../../../.upstream/AyuGramDesktop/Telegram/Resources/art/affiliate_logo.png"
    );
    let id = egui::Id::unique("stars-affiliate-logo");
    let texture = ui
        .data(|data| data.get_temp::<egui::TextureHandle>(id))
        .unwrap_or_else(|| {
            let img = image::load_from_memory(art)
                .expect("bundled affiliate logo")
                .into_rgba8();
            let texture = crate::ui::assets::load_image(ui.ctx(), "stars-affiliate-logo", img);
            ui.data_mut(|data| data.insert_temp(id, texture.clone()));
            texture
        });
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 197.), Sense::hover());
    let size = texture.size_vec2();
    let scale = 84. / size.y.max(size.x);
    let logo = Rect::from_center_size(area.center_top() + vec2(0., 64.), size * scale);
    super::super::artwork::affiliate_cover(
        ui,
        area,
        logo,
        obscured,
    );
    crate::ui::paint_icon(ui.painter(), &texture, logo, Color32::WHITE);
    ui.painter().text(
        area.center_top() + vec2(0., 128.),
        Align2::CENTER_CENTER,
        if setup { tr("lng_star_ref_title","Партнёрская программа") } else { "Партнёрские программы" },
        semibold(18.),
        color("windowBoldFg"),
    );
    let mut about = egui::text::LayoutJob::simple(
        if setup { tr("lng_star_ref_about","Привлечение пользователей в обмен на вознаграждение.") } else { "Возможность получать часть дохода мини-приложений в звёздах в обмен на привлечение Ваших подписчиков." }.into(),
        FontId::proportional(12.), color("windowSubTextFg"), (area.width() - if setup {48.}else{44.}).max(1.),
    );
    if setup {about.sections[0].format.line_height=Some(18.);}
    about.halign = egui::Align::Center;
    let about = ui.painter().layout_job(about);
    ui.painter().galley(
        area.center_top() + vec2(0., 143.),
        about,
        color("windowSubTextFg"),
    );
    ui.painter().hline(
        area.x_range(),
        area.bottom(),
        egui::Stroke::new(1., color("shadowFg")),
    );
    ui.add_space(14.);
    let features = if setup {
        [
            (tr("lng_star_ref_share_title","Разделение доходов с партнёрами"), tr("lng_star_ref_share_about","Размер комиссии задаётся в процентах от трат привлечённых пользователей."), super::masks!("menu/stars_share")),
            (tr("lng_star_ref_launch_title","Запуск своей партнёрской программы"), tr("lng_star_ref_launch_about","Программа будет доступна миллионам потенциальных партнёров в Telegram."), super::masks!("menu/channel")),
            (tr("lng_star_ref_let_title","Помощь партнёров в продвижении"), tr("lng_star_ref_let_about","Партнёры получат реферальную ссылку и смогут делиться ей с аудиторией."), super::masks!("settings/premium/features/feature_links2")),
        ]
    } else { [
        (
            "Надёжно",
            "Вы получите гарантированный процент от трат привлечённых пользователей.",
            super::masks!("menu/antispam"),
        ),
        (
            "Прозрачно",
            "Вы можете отслеживать комиссию за привлечённых пользователей в реальном времени.",
            super::masks!("menu/affiliate_transparent"),
        ),
        (
            "Просто",
            "Достаточно выбрать мини-приложение, получить реферальную ссылку — и зарабатывать звёзды.",
            super::masks!("menu/affiliate_simple"),
        ),

    ] };
    for (title, description, icon) in features {
        let about = ui.painter().layout(
            description.into(),
            FontId::proportional(13.),
            color("windowSubTextFg"),
            (ui.available_width() - 101.).max(1.),
        );
        let (rect, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), about.size().y + 29.),
            Sense::hover(),
        );
        ui.painter().text(
            rect.left_top() + vec2(59., 4.),
            Align2::LEFT_TOP,
            title,
            semibold(13.),
            color("windowBoldFg"),
        );
        ui.painter().galley(
            rect.left_top() + vec2(59., 23.),
            about,
            color("windowSubTextFg"),
        );
        let icon = crate::ui::assets::load_adaptive_mask(ui.ctx(), title, icon);
        crate::ui::paint_icon(
            ui.painter(),
            &icon,
            Rect::from_center_size(rect.left_top() + vec2(28., 18.), Vec2::splat(24.)),
            color("windowBoldFg"),
        );
    }
    ui.add_space(8.);
    super::divider_bar(ui);
}

fn programs(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    let peer = app.store_settings.stars_actions.program_peer;
    program_cover(ui, false, app.store_settings.stars_actions.has_modal());
    if let Some(joined) = &app.store_settings.stars_actions.joined {
        if !joined.rows.is_empty() {
            subsection_title(ui, "Мои программы");
        }
        let mut selected = None;
        for row in &joined.rows {
            if program_row(ui, app, &row.program).clicked() {
                selected = Some(row.clone());
            }
        }
        if let Some(row) = selected {
            app.store_settings.stars_actions.modal = Some(Modal::Joined(row));
        }
        if let Some(offset) = joined.next.clone()
            && more(ui, app, Query::StarsJoined)
        {
            request(app, Query::StarsJoined, Request::StarsJoined { peer, offset: Some(offset) });
        }
        show_error(ui, app, Query::StarsJoined);
    } else {
        load_or_retry(ui, app, Query::StarsJoined, Request::StarsJoined { peer, offset: None });
    }
    let sort = app.store_settings.stars_actions.sort;
    let selected = program_sort(ui, sort);
    if selected != sort {
        discard(app, Query::StarsPrograms);
        app.store_settings.stars_actions.sort = selected;
        app.store_settings.stars_actions.programs = None;
    }
    let Some(programs) = &app.store_settings.stars_actions.programs else {
        load_or_retry(
            ui,
            app,
            Query::StarsPrograms,
            Request::StarsPrograms {
                peer,
                sort: selected,
                offset: String::new(),
            },
        );
        return;
    };
    let mut picked = None;
    for program in &programs.rows {
        if program_row(ui, app, program).clicked() {
            picked = Some(program.clone());
        }
    }
    let next = programs.next.clone();
    let empty = programs.rows.is_empty();
    if let Some(picked) = picked {
        if !app
            .store_settings
            .pending
            .contains_key(&Query::JoinStarsProgram)
        {
            discard(app, Query::JoinStarsProgram);
        }
        app.store_settings.stars_actions.modal = Some(Modal::Program(picked));
    }
    if empty {
        divider_text(ui, "Доступных программ пока нет.");
    }
    if let Some(offset) = next
        && more(ui, app, Query::StarsPrograms)
    {
        request(
            app,
            Query::StarsPrograms,
            Request::StarsPrograms {
                peer,
                sort: selected,
                offset,
            },
        );
    }
    show_error(ui, app, Query::StarsPrograms);
}

fn program_sort(ui: &mut egui::Ui, selected: ProgramSort) -> ProgramSort {
    let options = [
        (ProgramSort::Profit, "прибыльности"),
        (ProgramSort::Revenue, "доходу"),
        (ProgramSort::Date, "дате"),
    ];
    let label = options
        .iter()
        .find(|(sort, _)| *sort == selected)
        .map_or("", |(_, label)| *label);
    let id = ui.make_persistent_id("stars-program-sort");
    let mut result = selected;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
    ui.painter().text(
        row.left_center() + vec2(22., 0.),
        Align2::LEFT_CENTER,
        "Программы",
        semibold(14.),
        color("windowActiveTextFg"),
    );
    let font = FontId::proportional(13.);
    let prefix =
        ui.painter()
            .layout_no_wrap("Сортировать по ".into(), font.clone(), color("windowFg"));
    let link = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, color("windowActiveTextFg"));
    let right = row.right() - 22.;
    let left = right - prefix.size().x - link.size().x;
    let trigger = ui
        .interact(
            Rect::from_min_max(egui::pos2(left, row.top()), egui::pos2(right, row.bottom())),
            id.with("label"),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let position = egui::pos2(left, row.center().y - prefix.size().y / 2.);
    let link_start = position + vec2(prefix.size().x, 0.);
    ui.painter().galley(position, prefix, color("windowFg"));
    if trigger.hovered() {
        ui.painter().hline(
            link_start.x..=right,
            link_start.y + link.size().y - 1.,
            egui::Stroke::new(1., color("windowActiveTextFg")),
        );
    }
    ui.painter()
        .galley(link_start, link, color("windowActiveTextFg"));

    if egui::Popup::is_id_open(ui.ctx(), id)
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        egui::Popup::close_id(ui.ctx(), id);
        return selected;
    }
    let anchor = egui::pos2(left + 4., row.center().y - 5.);
    egui::Popup::menu(&trigger)
        .id(id)
        .anchor(anchor)
        .frame(
            egui::Frame::new()
                .fill(color("menuBg"))
                .corner_radius(6)
                .shadow(ui.visuals().popup_shadow),
        )
        .show(|ui| {
            ui.set_width(164.);
            ui.spacing_mut().item_spacing.y = 0.;
            for (option, text) in options {
                let response = row_response(ui, 34.);
                ui.painter().text(
                    response.rect.left_center() + vec2(53., 0.),
                    Align2::LEFT_CENTER,
                    text,
                    FontId::proportional(13.),
                    color("windowFg"),
                );
                if option == selected {
                    let icon = crate::ui::assets::load_adaptive_mask(
                        ui.ctx(),
                        "affiliate-sort-check",
                        super::masks!("player/player_check"),
                    );
                    let tick = Rect::from_center_size(
                        response.rect.left_center() + vec2(27., 0.),
                        Vec2::splat(22.),
                    );
                    crate::ui::paint_icon(ui.painter(), &icon, tick, color("windowBgActive"));
                }
                if response.clicked() {
                    result = option;
                    ui.close();
                }
            }
        });
    result
}

fn commission(program: &Program) -> String {
    let whole = program.commission / 10;
    let fraction = program.commission % 10;
    if fraction == 0 {
        format!("{whole}%")
    } else {
        format!("{whole},{fraction}%")
    }
}

pub(in crate::ui) fn program_duration(months: Option<i32>) -> String {
    match months {
        Some(n) if n>=12 => counted("lng_years",(n/12) as usize,["{count} год","{count} года","{count} лет"]),
        Some(n) if n>0 => counted("lng_months",n as usize,["{count} месяц","{count} месяца","{count} месяцев"]),
        _=>tr("lng_star_ref_duration_forever","Бессрочно").into(),
    }
}

pub(in crate::ui) fn program_row(ui: &mut egui::Ui, app: &RAyugramApp, item: &Program) -> egui::Response {
    let row = row_response(ui, 56.);
    let rect = row.rect;
    if ui.is_rect_visible(rect) {
        let id = item.peer.id;
        app.request_avatar(id);
        crate::ui::widgets::avatar(
            ui,
            Rect::from_center_size(rect.left_center() + vec2(37., 0.), Vec2::splat(42.)),
            app.avatar_for(id),
            &item.peer.title,
            id,
        );
        let x = rect.left() + 74.;
        ledger_line(
            ui,
            x,
            rect.top() + 9.,
            (rect.width() - 96.).max(1.),
            app.display_text(&item.peer.title),
            semibold(13.),
            color("windowBoldFg"),
        );
        let ink = color("activeButtonFg");
        let percent = ui
            .painter()
            .layout_no_wrap(commission(item), semibold(11.), ink);
        let badge = Rect::from_min_size(
            egui::pos2(x, rect.top() + 32.),
            vec2(percent.size().x + 6., 14.),
        );
        ui.painter()
            .rect_filled(badge, 2, color("historyPeer2UserpicBg2"));
        ui.painter()
            .galley(badge.center() - percent.size() / 2., percent, ink);
        ledger_line(
            ui,
            badge.right() + 4.,
            rect.top() + 29.,
            (rect.right() - badge.right() - 20.).max(1.),
            &program_duration(item.duration),
            FontId::proportional(13.),
            color("windowSubTextFg"),
        );
    }
    row
}

fn program_details(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    program: &Program,
    joined: Option<&JoinedProgram>,
) {
    pane_title(
        ui,
        if joined.is_some() {
            "Ваша партнёрская программа"
        } else {
            "Партнёрская программа"
        },
        true,
    );
    details_avatar(ui, app, &program.peer.title, Some(program.peer.id));
    ui.vertical_centered(|ui| {
        ui.label(egui::RichText::new(app.display_text(&program.peer.title)).font(semibold(17.)));
    });
    divider_text(
        ui,
        &format!(
            "Комиссия {} · {}",
            commission(program),
            program_duration(program.duration)
        ),
    );
    if let Some(joined) = joined {
        divider_text(
            ui,
            &format!(
                "Приглашено: {}\nДоход: {} звёзд",
                joined.participants, joined.revenue
            ),
        );
        let line = row_response(ui, 42.);
        ledger_line(
            ui,
            line.rect.left() + 22.,
            line.rect.top() + 11.,
            line.rect.width() - 44.,
            &joined.link,
            FontId::proportional(13.),
            color("windowActiveTextFg"),
        );
        if line.clicked() || pane_button(ui, "Скопировать ссылку", true).clicked()
        {
            ui.ctx().copy_text(joined.link.clone());
            ui.close();
        }
    } else {
        if let Some(amount) = &program.daily_revenue {
            divider_text(
                ui,
                &format!("Средний доход приложения от пользователя в день: {amount} звёзд"),
            );
        }
        divider_text(
            ui,
            "После подключения Вы получите ссылку для приглашения пользователей.",
        );
        show_error(ui, app, Query::JoinStarsProgram);
        let enabled = !app
            .store_settings
            .pending
            .contains_key(&Query::JoinStarsProgram);
        if pane_button(ui, "Участвовать", enabled).clicked() {
            request(
                app,
                Query::JoinStarsProgram,
                Request::JoinStarsProgram {
                    peer: app.store_settings.stars_actions.program_peer,
                    bot: program.peer.reference,
                },
            );
        }
    }
}

//! The two peer monetization sections share history and the balance widget.
//! Follow Info::ChannelEarn/Info::BotEarn and keep all data scoped to the pane.
use super::{Action, Chat, Page, RAyugramApp, View, assets, color, divider, error_row};
use crate::telegram::{
    peer_info::earn::{
        AdSetting, Book, Limits, Payout, Query, Record, Reply, Report, SCALE, Tab, Unit, Withdrawal,
    },
    settings_security::labels::{counted, tr},
    store_settings::Flow,
};
use crate::ui::{
    appearance, channel_settings,
    channel_tools::statistics::RewardChart,
    scroll,
    settings_store::{self, business::header},
    theme::semibold,
};
use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Pos2, Rect, Response, Sense, Stroke, Vec2, pos2,
    vec2,
};
use std::time::Instant;

mod about;
mod bot_rows;
pub(super) use bot_rows::balances;
mod ledger;
mod withdraw;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    Load,
    Next(Tab),
    Refresh(Tab),
    Ads,
    Money(Payout),
}

#[derive(Default)]
pub(super) struct Screen {
    loading: header::State,
    pending: Option<(u64, Pending)>,
    report: Option<Box<Report>>,
    charts: Vec<RewardChart>,
    tab: usize,
    pub(super) programs: bool,
    field: String,
    dialog: Option<Dialog>,
    error: Option<String>,
    notice: Option<String>,
    redirect: Option<String>,
    revision: u64,
    // Keep the last update received while the initial report is in flight.
    incoming: [Option<crate::telegram::peer_info::earn::Status>; 2],
    refresh: Vec<Tab>,
    refresh_at: Option<Instant>,
}

enum Dialog {
    Receipt(Tab, Box<Record>),
    About,
    Money(withdraw::Form),
    Blocked(crate::telegram::peer_info::earn::Unavailable),
}

pub(super) fn overview(view: View) -> Query {
    Query::Overview {
        dark: crate::ui::name_color::is_dark(),
        bot_stars: view == View::Revenue,
    }
}

impl Screen {
    pub(super) fn token(&self) -> Option<u64> {
        self.pending.map(|p| p.0)
    }
    pub(super) fn set_level(&mut self, level: i32) {
        if let Some(ad) = self.report.as_mut().and_then(|r| r.ad_setting.as_mut()) {
            ad.level = level;
        }
    }
    pub(super) fn status_changed(&mut self, status: crate::telegram::peer_info::earn::Status) {
        let Some(report) = self
            .report
            .as_mut()
            .filter(|_| !matches!(self.pending, Some((_, Pending::Load))))
        else {
            self.incoming[usize::from(status.unit == Unit::Ton)] = Some(status);
            return;
        };
        let book = match status.unit {
            Unit::Stars => report.stars.as_mut(),
            Unit::Ton => report.ton.as_mut(),
        };
        let Some(book) = book else {
            return;
        };
        let before = withdraw::maximum(book, report.limits);
        book.status = status;
        if status.unit != Unit::Stars || !report.owner {
            return;
        }
        let max = withdraw::maximum(book, report.limits);
        if let Ok(value) = self.field.parse::<i64>()
            && (value == before || value > max)
        {
            self.field = max.to_string();
        }
        // A burst of reactions needs one first page per tab, never a rebuild
        // of the chart, a lost scroll position or a second password prompt.
        for flow in [Flow::All, Flow::In, Flow::Out] {
            let tab = Tab::Stars(flow);
            if (flow == Flow::All || report.bot) && !self.refresh.contains(&tab) {
                self.refresh.push(tab);
            }
        }
        self.refresh_at
            .get_or_insert_with(|| Instant::now() + std::time::Duration::from_millis(350));
    }

    fn refresh_query(&self, ctx: &egui::Context) -> Option<Query> {
        if self.pending.is_some() || self.dialog.is_some() || self.programs {
            return None;
        }
        let report = self.report.as_ref()?;
        let tab = *self.refresh.first()?;
        if let Some(at) = self.refresh_at
            && at > Instant::now()
        {
            ctx.request_repaint_after(at.saturating_duration_since(Instant::now()));
            return None;
        }
        let ads = tab == Tab::Stars(Flow::All)
            && report.ads_url.is_none()
            && report
                .stars
                .as_ref()
                .is_some_and(|b| b.status.available > 0);
        Some(Query::Refresh { tab, ads })
    }

    pub(super) fn begin(&mut self, token: u64, query: &Query) -> bool {
        if self.pending.is_some() {
            return false;
        }
        let kind = match query {
            Query::Overview { .. } => {
                self.error = None;
                self.dialog = None;
                self.refresh.clear();
                self.refresh_at = None;
                self.incoming = Default::default();
                Pending::Load
            }
            Query::More { tab, offset } => {
                if offset.is_empty()
                    || !self.report.as_ref().is_some_and(|r| {
                        r.ledgers
                            .iter()
                            .any(|l| l.tab == *tab && l.next.as_ref() == Some(offset))
                    })
                {
                    return false;
                }
                Pending::Next(*tab)
            }
            Query::Refresh { tab, .. } => {
                if self.refresh.first() != Some(tab)
                    || !self.report.as_ref().is_some_and(|r| r.owner)
                {
                    return false;
                }
                self.refresh.remove(0);
                self.refresh_at = None;
                Pending::Refresh(*tab)
            }
            Query::RestrictAds(value) => {
                if !self.report.as_ref().is_some_and(|r| {
                    r.owner
                        && r.ad_setting
                            .is_some_and(|s| s.level >= s.required && s.restricted != *value)
                }) {
                    return false;
                }
                Pending::Ads
            }
            Query::Withdraw(req) => {
                if !self.report.as_ref().is_some_and(|r| r.owner) {
                    return false;
                }
                let payout = match req {
                    Withdrawal::Check(p) if self.dialog.is_none() => *p,
                    Withdrawal::Confirm(p, secret)
                        if !secret.is_empty()
                            && matches!(&self.dialog,Some(Dialog::Money(f)) if f.payout==*p) =>
                    {
                        *p
                    }
                    _ => return false,
                };
                Pending::Money(payout)
            }
        };
        self.pending = Some((token, kind));
        true
    }
    fn load(&mut self, report: Box<Report>, revision: u64) {
        self.charts.clear();
        if let Some(ton) = report.ton.as_ref()
            && let Some(chart) = ton.hours.as_ref()
        {
            self.charts.push(RewardChart::rewards(chart.clone(), None));
        }
        for book in [&report.ton, &report.stars].into_iter().flatten() {
            if let Some(chart) = book.graph.as_ref() {
                self.charts.push(RewardChart::rewards(
                    chart.clone(),
                    Some((book.status.unit, book.rate)),
                ));
            }
        }
        self.field = report
            .stars
            .as_ref()
            .map(|b| withdraw::maximum(b, report.limits).to_string())
            .unwrap_or_default();
        self.tab = 0;
        self.report = Some(report);
        self.revision = revision;
        for status in std::mem::take(&mut self.incoming).into_iter().flatten() {
            self.status_changed(status);
        }
    }
    pub(super) fn receive(&mut self, token: u64, page: Result<Page, String>) {
        let Some((key, kind)) = self.pending else {
            return;
        };
        if key != token {
            return;
        }
        self.pending = None;
        let reply = match page {
            Ok(Page::Earn(reply)) => reply,
            Err(msg) => {
                if kind == Pending::Load {
                    self.error = Some(msg);
                } else if let Some(Dialog::Money(form)) = &mut self.dialog {
                    form.error = Some(msg);
                } else {
                    self.notice = Some(msg);
                }
                return;
            }
            _ => {
                self.notice = Some("Не удалось загрузить данные".into());
                return;
            }
        };
        match (kind, reply) {
            (Pending::Load, Reply::Overview(report)) => self.load(report, token),
            (Pending::Next(tab), Reply::More(ledger)) if tab == ledger.tab => {
                if let Some(row) = self
                    .report
                    .as_mut()
                    .and_then(|r| r.ledgers.iter_mut().find(|l| l.tab == tab))
                {
                    row.append(ledger);
                }
            }
            (Pending::Refresh(tab), Reply::Refreshed(ledger, url)) if tab == ledger.tab => {
                if let Some(r) = self.report.as_mut() {
                    if let Some(url) = url {
                        r.ads_url = Some(url);
                    }
                    if let Some(old) = r.ledgers.iter_mut().find(|l| l.tab == tab) {
                        *old = ledger;
                    } else if !ledger.rows.is_empty() || ledger.next.is_some() {
                        r.ledgers.push(ledger);
                    }
                }
            }
            (Pending::Ads, Reply::Restricted(ad)) => {
                if let Some(report) = self.report.as_mut() {
                    report.ad_setting = Some(ad)
                }
            }
            (Pending::Money(p), Reply::Password(hint)) => {
                self.dialog = Some(Dialog::Money(withdraw::Form::new(p, hint)))
            }
            (Pending::Money(_), Reply::Unavailable(reason)) => {
                self.dialog = Some(Dialog::Blocked(reason))
            }
            (Pending::Money(p), Reply::Redirect(url)) if matches!(&self.dialog,Some(Dialog::Money(f)) if f.payout==p) =>
            {
                self.dialog = None;
                self.redirect = Some(url);
            }
            _ => {}
        }
    }
}

pub(in crate::ui) fn number(value: i128, unit: Unit, signed: bool) -> String {
    let abs = value.unsigned_abs();
    let scale = SCALE as u128;
    let sign = if value < 0 {
        "−"
    } else if signed && value > 0 {
        "+"
    } else {
        ""
    };
    let whole = abs / scale;
    let fract = abs % scale;
    let mut result = format!("{sign}{whole}");
    if unit == Unit::Ton || fract != 0 {
        let tail = format!("{fract:09}");
        let digits = tail.trim_end_matches('0').len().max(2);
        result.push(',');
        result.push_str(&tail[..digits]);
    }
    result
}

pub(in crate::ui) fn usd(amount: f64, rate: f64) -> String {
    if rate > 0. && (amount * rate).is_finite() {
        format!("≈${:.2}", amount * rate).replace('.', ",")
    } else {
        String::new()
    }
}

pub(in crate::ui) fn currency_icon(ui: &egui::Ui, unit: Unit, at: Pos2, size: f32, fg: Color32) {
    let rect = Rect::from_center_size(at, Vec2::splat(size));
    match unit {
        Unit::Stars => settings_store::affiliate_star(ui, rect),
        Unit::Ton => {
            let tex = assets::load_topic_art(
                ui.ctx(),
                "earn-currency",
                include_bytes!("../../../assets/icons/earn_currency.svg"),
                size.ceil() as u32,
            );
            assets::paint_icon(ui.painter(), &tex, rect, fg);
        }
    }
}
pub(super) fn ton_suffix(ui: &egui::Ui, value: i128, at: Pos2) {
    let fg = color("windowActiveTextFg");
    let r = ui.painter().text(
        at,
        Align2::RIGHT_CENTER,
        number(value, Unit::Ton, false),
        FontId::proportional(13.),
        fg,
    );
    currency_icon(ui, Unit::Ton, r.left_center() - vec2(11., 0.), 14., fg);
}
fn item(ui: &mut egui::Ui, h: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover())
        .0
}
fn section(ui: &egui::Ui, rect: Rect, text: &str) {
    appearance::paint_left_elided(
        ui,
        rect,
        text,
        semibold(14.),
        color("windowActiveTextFg"),
        rect.left() + 24.,
        rect.right() - 16.,
    );
}
fn hover(
    ui: &egui::Ui,
    rect: Rect,
    id: impl std::hash::Hash + std::fmt::Debug,
    enabled: bool,
) -> Response {
    let response = ui.interact(
        rect,
        ui.make_persistent_id(id),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if enabled && response.hovered() {
        ui.painter().rect_filled(rect, 0., color("windowBgOver"));
    }
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}
fn loading(ui: &mut egui::Ui, state: &mut header::State) {
    let r = item(ui, 242.);
    header::paint(
        ui,
        state,
        header::Art::StatsEarn,
        Rect::from_center_size(r.center_top() + vec2(0., 78.), Vec2::splat(102.)),
    );
    let title = tr(
        "lng_stats_earn_loading",
        "Загрузка данных о вознаграждениях…",
    );
    let fg = color("windowFg");
    let (title, _) = appearance::elided_text(ui, title, semibold(16.), fg, r.width() - 48.);
    ui.painter().text(
        r.center_top() + vec2(0., 166.),
        Align2::CENTER_CENTER,
        title,
        semibold(16.),
        fg,
    );
    let caption = tr(
        "lng_stats_earn_loading_subtext",
        "Создание графиков может занять некоторое время.",
    );
    let fg = color("windowSubTextFg");
    let mut job = egui::text::LayoutJob::simple(
        caption.into(),
        FontId::proportional(13.),
        fg,
        r.width() - 48.,
    );
    job.halign = egui::Align::Center;
    let text = ui.painter().layout_job(job);
    ui.painter()
        .galley(r.center_top() + vec2(0., 187.), text, fg);
}

fn overview_rows(ui: &mut egui::Ui, r: &Report) {
    let bot = r.bot && r.stars.is_some();
    let head = item(ui, 42.);
    section(
        ui,
        head,
        if bot {
            tr("lng_bot_earn_overview_title", "Обзор поступлений")
        } else {
            tr("lng_channel_earn_overview_title", "Поступления")
        },
    );
    let stars = r
        .stars
        .as_ref()
        .filter(|b| bot || b.status.available > 0 || b.status.current > 0 || b.status.overall > 0);
    let captions = if bot {
        [
            tr("lng_bot_earn_available", "Доступно"),
            tr("lng_bot_earn_reward", "Общий баланс"),
            tr("lng_bot_earn_total", "Всего поступлений"),
        ]
    } else {
        [
            tr("lng_channel_earn_available", "Доступно к получению"),
            tr(
                "lng_channel_earn_reward",
                "Начислено с последнего получения",
            ),
            tr("lng_channel_earn_total", "Всего вознаграждений"),
        ]
    };
    for (i, label) in captions.into_iter().enumerate() {
        let rect = item(ui, 56.);
        let both = stars.is_some() && r.ton.is_some();
        for book in [r.ton.as_ref(), stars].into_iter().flatten() {
            let s = book.status;
            let value = [s.available, s.current, s.overall][i];
            let left = if both && s.unit == Unit::Stars {
                rect.center().x + 12.
            } else {
                rect.left() + 24.
            };
            let right = if both && s.unit == Unit::Ton {
                rect.center().x
            } else {
                rect.right() - 16.
            };
            let at = pos2(left, rect.top() + 11.);
            currency_icon(
                ui,
                s.unit,
                at + vec2(9., 0.),
                18.,
                color("windowActiveTextFg"),
            );
            let v = number(value, s.unit, false);
            let font = semibold(16.);
            let width = appearance::paint_left_elided(
                ui,
                Rect::from_center_size(at, Vec2::splat(1.)),
                &v,
                font,
                color("windowBoldFg"),
                at.x + 23.,
                right,
            );
            if value > 0 {
                appearance::paint_left_elided(
                    ui,
                    Rect::from_center_size(at + vec2(0., 1.), Vec2::splat(1.)),
                    &usd(value as f64 / SCALE as f64, book.rate),
                    FontId::proportional(13.),
                    color("windowSubTextFg"),
                    left + 30. + width,
                    right,
                );
            }
        }
        let row = rect.translate(vec2(0., 8.));
        appearance::paint_left_elided(
            ui,
            row,
            label,
            FontId::proportional(13.),
            color("windowSubTextFg"),
            rect.left() + 24.,
            rect.right() - 12.,
        );
    }
    divider(ui);
}

fn ads_setting(
    ui: &mut egui::Ui,
    chat: &Chat,
    ad: AdSetting,
    app: &mut RAyugramApp,
    busy: bool,
    actions: &mut Vec<Action>,
) {
    let locked = ad.level < ad.required;
    let r = item(ui, 50.);
    let response = hover(ui, r, "disable-ads", !busy);
    let title = tr("lng_channel_earn_off", "Отключение рекламы");
    let sw = Rect::from_center_size(r.right_center() - vec2(36., 0.), vec2(32., 18.));
    let left = r.left() + 22.;
    let used = appearance::paint_left_elided(
        ui,
        r,
        title,
        FontId::proportional(14.),
        color("windowBoldFg"),
        left,
        sw.left() - 12.,
    );
    if locked {
        channel_settings::group::level_badge(
            ui,
            pos2(left + used + 7., r.center().y),
            sw.left(),
            ad.required,
        );
    }
    let mut value = ad.restricted;
    if appearance::settings_toggle(ui, response, sw, title, &mut value, !busy) {
        if locked {
            channel_settings::ad_requirements(app, chat, ad.required)
        } else {
            actions.push(Action::Earnings(Query::RestrictAds(value)));
        }
    }
    appearance::divider_text(
        ui,
        tr(
            "lng_channel_earn_off_about",
            "При отключении рекламы Вы не сможете получать вознаграждения.",
        ),
    );
    ui.add_space(12.);
}

pub(super) fn page(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    chat: &Chat,
    height: f32,
    actions: &mut Vec<Action>,
) {
    let Some(mut state) = app.peer_info.earn.take() else {
        return;
    };
    let view = app.peer_info.view;
    let salt = (
        "peer-earn",
        app.account.id,
        chat.id,
        state.programs,
        state.revision,
    );
    let out = scroll::vertical(ui, salt, false)
        .min_scrolled_height(44.)
        .max_height(height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let Some(r) = state.report.as_ref() else {
                if let Some(error) = &state.error {
                    error_row(ui, error, Action::Earnings(overview(view)), actions);
                } else {
                    loading(ui, &mut state.loading);
                }
                return;
            };
            if state.programs {
                settings_store::program_list(ui, app, r.peer);
                return;
            }
            if let Some(query) = state.refresh_query(ui.ctx()) {
                actions.push(Action::Earnings(query));
            }
            let busy = state.pending.is_some();
            if r.ton.is_some() && about::intro(ui, r.bot) {
                state.dialog = Some(Dialog::About);
            }
            let count = state.charts.len();
            for (i, chart) in state.charts.iter_mut().enumerate() {
                ui.push_id(("earn-chart", i), |ui| {
                    let _ = chart.show(ui, false);
                });
                // ChartWidget already includes its bottom filter padding.
                // One skip between graphs, two before the overview.
                ui.add_space(if i + 1 == count { 10. } else { 4. });
                divider(ui);
            }
            if let Some(error) = r.issues.first() {
                error_row(ui, error, Action::Earnings(overview(view)), actions);
            }
            overview_rows(ui, r);
            if !r.owner {
                return;
            }
            if let Some(book) = r.ton.as_ref().filter(|b| b.status.available > 0) {
                if withdraw::ton(ui, book, r.limits, busy, actions) {
                    state.dialog = Some(Dialog::About);
                }
            }
            if let Some(book) = r.stars.as_ref().filter(|b| b.status.available > 0 || r.bot) {
                withdraw::stars(
                    ui,
                    book,
                    r,
                    &mut state.field,
                    busy,
                    actions,
                    &mut state.notice,
                );
            }
            if r.programs {
                ui.add_space(6.);
                if settings_store::rewards_programs_button(ui) {
                    state.programs = true;
                }
                ui.add_space(6.);
                divider(ui);
            }
            if !r.ledgers.is_empty() {
                if let Some((tab, index)) = ledger::rows(
                    ui,
                    app,
                    r,
                    &mut state.tab,
                    state.pending.map(|p| p.1),
                    actions,
                ) {
                    if let Some(row) = r
                        .ledgers
                        .iter()
                        .find(|l| l.tab == tab)
                        .and_then(|l| l.rows.get(index))
                    {
                        state.dialog = Some(Dialog::Receipt(tab, Box::new(row.clone())));
                    }
                }
                if r.ad_setting.is_some() {
                    divider(ui);
                }
            }
            if let Some(ad) = r.ad_setting {
                ads_setting(ui, chat, ad, app, busy, actions);
            }
        });
    scroll::overlay(ui, &out, scroll::Kind::Dialogs);
    if app.peer_info.chat == Some(chat.id) {
        app.peer_info.earn = Some(state)
    }
}

pub(super) fn overlay(root: &mut egui::Ui, app: &mut RAyugramApp, chat: &Chat) -> bool {
    let Some(mut state) = app.peer_info.earn.take() else {
        return false;
    };
    if let Some(notice) = state.notice.take() {
        app.status_notice = Some((notice, Instant::now()));
    }
    if let Some(url) = state.redirect.take() {
        root.ctx().open_url(egui::OpenUrl::new_tab(url));
    }
    let mut query = None;
    let mut current = state.dialog.take();
    let mut blocking = current.is_some();
    let keep = match current.as_mut() {
        Some(Dialog::Receipt(tab, record)) => match tab {
            Tab::Ton => ledger::ton_receipt(root, app, chat, record),
            Tab::Stars(_) => !settings_store::receipt_details(root, app, &record.tx, Some(chat.id)),
        },
        Some(Dialog::About) => about::show(root, state.report.as_ref().is_some_and(|r| r.bot)),
        Some(Dialog::Money(form)) => {
            withdraw::password(root, form, state.pending.is_some(), &mut query)
        }
        Some(Dialog::Blocked(reason)) => withdraw::blocked(root, app, *reason),
        None => {
            if state.programs
                && let Some(r) = &state.report
            {
                blocking = settings_store::program_dialog(root, app, r.peer);
            }
            false
        }
    };
    if keep {
        state.dialog = current
    } else if matches!(state.pending, Some((_, Pending::Money(_)))) && current.is_some() {
        state.pending = None;
    }
    if app.peer_info.chat == Some(chat.id)
        && matches!(app.peer_info.view, View::Earn | View::Revenue)
    {
        app.peer_info.earn = Some(state);
        if let Some(query) = query {
            super::request(app, chat.id, super::Request::Earn(query));
        }
    }
    blocking
}

#[cfg(test)]
mod tests;

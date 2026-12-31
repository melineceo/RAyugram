//! Admin giveaway creation. Keep editable choices separate from the immutable
//! invoice. A late reply must never submit a new or previously dismissed form.
use super::*;
use crate::{
    telegram::{clock::server_time, store_settings::bot_payments::Source},
    ui::{calls::join, channel_settings::poll::countries, controls, settings_store},
};
use boosts::{Audience, Bundle, Catalog, Choice, Draw, Limits, Order, Premium, Prize};
use chrono::{TimeZone, Timelike};
use std::sync::Arc;

mod conditions;
mod options;
mod people;
#[cfg(test)]
mod tests;
mod view;

pub(super) struct Form {
    account: i64,
    chat: i64,
    group: bool,
    id: egui::Id,
    limits: Limits,
    catalog: Option<Catalog>,
    prepaid: Option<Prepaid>,
    stars: bool,
    bundle: usize,
    expanded: bool,
    count: i32,
    months: i32,
    recipients: Vec<Choice>,
    peers: Vec<Choice>,
    only_new: bool,
    countries: Vec<String>,
    names: countries::Catalog,
    additional: bool,
    description: String,
    focus: bool,
    visible: bool,
    until: i32,
    people: Option<people::Picker>,
    country: Option<countries::Picker>,
    date: Option<join::Schedule>,
    previous: Option<Arc<Order>>,
    checkout: Option<Arc<Order>>,
    confirm: bool,
    result: Option<&'static str>,
    error: Option<String>,
}

fn local(ts: i64) -> chrono::DateTime<Local> {
    Local
        .timestamp_opt(ts, 0)
        .earliest()
        .unwrap_or_else(Local::now)
}
fn initial_date(now: i64, max: i32) -> i32 {
    let today = local(now);
    let date = today
        .checked_add_days(chrono::Days::new(3))
        .unwrap_or_else(|| today + chrono::Duration::days(3));
    let rounded = date + chrono::Duration::minutes(((5 - date.minute() % 5) % 5).into());
    rounded
        .timestamp()
        .min(now + i64::from(max))
        .min(i64::from(i32::MAX)) as i32
}

impl Form {
    fn new(
        account: i64,
        chat: &Chat,
        limits: Limits,
        prepaid: Option<Prepaid>,
        token: u64,
    ) -> Self {
        Self {
            account,
            chat: chat.id,
            group: chat.kind == ChatKind::Group,
            id: egui::Id::unique(("create-giveaway", account, chat.id, token)),
            limits,
            catalog: prepaid.map(|_| Catalog::default()),
            prepaid,
            stars: prepaid.is_some_and(|p| p.stars > 0),
            bundle: 0,
            expanded: false,
            count: prepaid.map_or(1, |p| p.count),
            months: prepaid.map_or(0, |p| p.months),
            recipients: vec![],
            peers: vec![],
            only_new: false,
            countries: vec![],
            names: Default::default(),
            additional: false,
            description: String::new(),
            focus: false,
            visible: false,
            until: initial_date(server_time(), limits.seconds),
            people: None,
            country: None,
            date: None,
            previous: None,
            checkout: None,
            confirm: false,
            result: None,
            error: None,
        }
    }

    pub(super) fn receive(&mut self, query: &Query, result: Result<Page, String>) {
        match (query, result) {
            (Query::Catalog, Ok(Page::Boosts(Reply::Catalog(c)))) => {
                self.stars = c.premium.is_empty();
                self.bundle = c.stars.iter().position(|x| x.default).unwrap_or(0);
                self.expanded = c.stars.get(self.bundle).is_some_and(|b| b.extended);
                self.catalog = Some(c);
                self.normalize();
            }
            (Query::Choices(s), res) => {
                if let Some(picker) = &mut self.people {
                    picker.receive(s, res);
                }
            }
            (Query::Launch(order), res) if self.checkout.as_ref() == Some(order) => {
                if matches!(res, Ok(Page::Boosts(Reply::Launched))) {
                    self.result = Some("paid");
                } else {
                    self.checkout = None;
                    self.confirm = false;
                    self.error = Some(
                        res.err()
                            .unwrap_or_else(|| "Не удалось запустить розыгрыш".into()),
                    );
                }
            }
            (Query::Catalog, res) => {
                self.error = Some(
                    res.err()
                        .unwrap_or_else(|| "Не удалось загрузить варианты розыгрыша".into()),
                )
            }
            _ => {}
        }
    }
    fn specific(&self) -> bool {
        !self.stars && !self.recipients.is_empty()
    }
    fn users(&self) -> i32 {
        if self.specific() {
            self.recipients.len() as i32
        } else {
            self.count
        }
    }
    fn bundle(&self) -> Option<&Bundle> {
        self.catalog.as_ref()?.stars.get(self.bundle)
    }
    fn presets(&self) -> Vec<i32> {
        if self.stars {
            self.bundle()
                .map(|b| b.winners.iter().map(|&(u, _)| u).collect())
                .unwrap_or_default()
        } else {
            self.catalog
                .as_ref()
                .map(Catalog::presets)
                .unwrap_or_default()
        }
    }
    fn durations(&self) -> Vec<Premium> {
        self.catalog
            .as_ref()
            .map(|c| c.durations(self.users(), self.specific()))
            .unwrap_or_default()
    }
    fn normalize(&mut self) {
        if self.prepaid.is_some() {
            return;
        }
        let choices = self.presets();
        if !choices.contains(&self.count) {
            self.count = choices.first().copied().unwrap_or_default();
        }
        if !self.stars {
            let options = self.durations();
            if !options.iter().any(|p| p.months == self.months) {
                self.months = options.first().map_or(0, |p| p.months);
            }
        }
    }
    fn boosts(&self) -> i32 {
        if let Some(p) = self.prepaid {
            p.boosts
        } else if self.stars {
            self.bundle().map_or(0, |b| b.boosts)
        } else {
            self.users().saturating_mul(self.limits.premium)
        }
    }
    fn prize(&self) -> Option<Prize> {
        if let Some(p) = self.prepaid {
            Some(Prize::Paid(p))
        } else if self.stars {
            Some(Prize::Stars {
                bundle: self.bundle()?.clone(),
                users: self.count,
            })
        } else {
            self.durations()
                .into_iter()
                .find(|p| p.months == self.months)
                .map(Prize::Premium)
        }
    }
    fn offer(&mut self, now: i64) -> Result<Arc<Order>, String> {
        let prize = self.prize().ok_or("Выберите приз")?;
        let audience = if self.specific() {
            Audience::Recipients(self.recipients.iter().map(|p| p.reference).collect())
        } else {
            Audience::Random(Draw {
                peers: self.peers.iter().map(|p| p.reference).collect(),
                countries: self.countries.clone(),
                only_new: self.only_new,
                visible: self.visible,
                until: self.until,
                prize: if self.additional {
                    self.description.trim().into()
                } else {
                    String::new()
                },
            })
        };
        let prev = self
            .previous
            .as_ref()
            .filter(|q| q.audience == audience && q.prize == prize);
        let nonce = match self.prepaid {
            Some(p) if p.stars > 0 => p.id,
            _ => prev
                .map(|q| q.nonce)
                .unwrap_or_else(|| (uuid::Uuid::new_v4().as_u128() as i64 & i64::MAX).max(1)),
        };
        let order = Arc::new(Order {
            account: self.account,
            chat: self.chat,
            nonce,
            prize,
            audience,
        });
        order
            .validate(
                self.limits,
                self.catalog
                    .as_ref()
                    .ok_or("Варианты розыгрыша ещё не загружены")?,
                now,
            )
            .map_err(|e| e.to_string())?;
        self.previous = Some(order.clone());
        Ok(order)
    }
    fn success(&self) -> String {
        let (title, body) = match (self.specific(), self.group) {
            (true, g) => (
                tr("lng_giveaway_awarded_title", "Подписки Premium подарены"),
                if g {
                    "lng_giveaway_awarded_body_group"
                } else {
                    "lng_giveaway_awarded_body"
                },
            ),
            (false, g) => (
                tr("lng_giveaway_created_title", "Розыгрыш создан"),
                if g {
                    "lng_giveaway_created_body_group"
                } else {
                    "lng_giveaway_created_body"
                },
            ),
        };
        let text = tr(
            body,
            "Откройте раздел «{link}», чтобы увидеть, сколько голосов Вы получили.",
        )
        .replace("{link}", tr("lng_giveaway_created_link", "Статистика"));
        format!("{title}\n{text}")
    }
}

enum Event {
    Stay,
    Close,
    Submit,
    Launch,
    Fetch(Query),
}
impl Screen {
    pub(super) fn start_form(&mut self, app: &mut App, chat: &Chat, prepaid: Option<Prepaid>) {
        let Some(data) = self.data.as_ref() else {
            return;
        };
        if self.chat != chat.id
            || self.create.is_some()
            || self.pending.is_some()
            || !prepaid.map_or(data.limits.purchase, |p| data.prepaid.contains(&p))
        {
            return;
        }
        self.create = Some(Box::new(Form::new(
            app.account.id,
            chat,
            data.limits,
            prepaid,
            app.next_request_id(),
        )));
        if prepaid.is_none() {
            self.send(app, Tool::Boosts(Query::Catalog));
        }
    }

    pub(super) fn form_dialog(&mut self, root: &egui::Ui, app: &mut App, chat: &Chat) {
        let Some(mut form) = self.create.take() else {
            return;
        };
        if form.account != app.account.id || form.chat != chat.id {
            return;
        }
        if let Some(status) = form.result.take() {
            if status == "paid" {
                app.peer_info.contact_notice = Some((Instant::now(), form.success()));
                self.refresh(app);
                return;
            }
            if status == "pending" {
                return;
            }
            form.checkout = None;
        }
        if let Some(error) = form.error.take() {
            app.peer_info.contact_notice = Some((Instant::now(), error));
            if form.catalog.is_none() {
                return;
            }
        }
        let event = if let Some(picker) = &mut form.people {
            let (event, done) = picker.show(
                root,
                app,
                chat.id,
                form.limits.peers,
                self.pending.is_some(),
            );
            if let Some(selected) = done {
                if let Some(selected) = selected {
                    if picker.users {
                        form.recipients = selected;
                        form.stars = false;
                    } else {
                        form.peers = selected;
                    }
                    form.normalize();
                }
                form.people = None;
                self.pending = None;
            }
            event
        } else if let Some(country) = &mut form.country {
            if country.show(
                root,
                app,
                &form.names,
                &mut form.countries,
                form.limits.countries,
            ) {
                form.country = None;
            }
            Event::Stay
        } else if form.date.is_some() {
            form.show_date(root);
            Event::Stay
        } else if form.confirm {
            form.ask_prepaid(root)
        } else if form.checkout.is_some() {
            Event::Stay
        } else {
            form.show(root, app, chat)
        };
        match event {
            Event::Close => {
                self.pending = None;
                return;
            }
            Event::Stay => {}
            Event::Fetch(q) => {
                self.create = Some(form);
                self.send(app, Tool::Boosts(q));
                return;
            }
            Event::Submit if form.prepaid.is_some() => form.confirm = true,
            Event::Submit | Event::Launch => {
                if matches!(event, Event::Launch) != form.prepaid.is_some()
                    || self.pending.is_some()
                {
                    self.create = Some(form);
                    return;
                }
                match form.offer(server_time()) {
                    Err(message) => {
                        form.confirm = false;
                        form.error = Some(message);
                    }
                    Ok(order) if form.prepaid.is_some() => {
                        form.checkout = Some(order.clone());
                        self.create = Some(form);
                        self.send(app, Tool::Boosts(Query::Launch(order)));
                        return;
                    }
                    Ok(order) => {
                        if app.worker.is_none() {
                            form.error = Some("Нет соединения с Telegram".into());
                        } else if settings_store::open_invoice(app, Source::Giveaway(order.clone()))
                        {
                            form.checkout = Some(order);
                        } else {
                            form.error = Some("Дождитесь окончания предыдущей оплаты".into());
                        }
                    }
                }
            }
        }
        self.create = Some(form);
    }
}

pub(in crate::ui) fn checkout_finished(app: &mut App, order: &Order, status: &'static str) {
    if app.account.id != order.account {
        return;
    }
    let mut state = &mut app.peer_info;
    loop {
        if let Some(form) = state.boosts.as_mut().and_then(|s| s.create.as_mut())
            && form.checkout.as_deref() == Some(order)
            && form.prepaid.is_none()
            && form.result.is_none()
        {
            form.result = Some(status);
            app.context.request_repaint();
            return;
        }
        let Some(parent) = state.parent_profile.as_deref_mut() else {
            return;
        };
        state = parent;
    }
}

impl Form {
    fn ask_prepaid(&mut self, root: &egui::Ui) -> Event {
        let busy = self.checkout.is_some();
        let modal=join::dialog(root,"confirm-prepaid-giveaway").show(root.ctx(),|ui|{
            let r=item_of(ui,320.,156.);
            join::wrap(ui,r.min+vec2(24.,17.),tr("lng_giveaway_start_sure","Вы действительно хотите начать этот оплаченный розыгрыш? Это действие нельзя отменить."),14.,272.,21.);
            if busy{
                egui::Spinner::new().paint_at(ui,Rect::from_center_size(r.center_bottom()-vec2(0.,27.),Vec2::splat(22.)));
                return (false,false);
            }
            join::footer(ui,r,tr("lng_box_ok","ОК"),true)
        });
        if !busy {
            if modal.inner.1 || modal.should_close() {
                self.confirm = false;
            } else if modal.inner.0 {
                return Event::Launch;
            }
        }
        Event::Stay
    }
    fn show_date(&mut self, root: &egui::Ui) {
        let Some(schedule) = self.date.as_mut() else {
            return;
        };
        let now = local(server_time());
        let max = now + chrono::Duration::seconds(self.limits.seconds.into());
        if schedule.calendar(
            root,
            "giveaway-end-calendar",
            now.date_naive()..=max.date_naive(),
        ) {
            return;
        }
        let modal = join::dialog(root, "giveaway-end-date").show(root.ctx(), |ui| {
            let r = item_of(ui, 364., 197.);
            join::heading(
                ui,
                r,
                tr("lng_giveaway_date_select", "Выберите дату и время"),
            );
            let (time, enter) = schedule.restriction_fields(ui, r.min, now);
            let time = time
                .and_then(|v| Local.from_local_datetime(&v).earliest())
                .filter(|v| *v > now && *v <= max)
                .and_then(|v| i32::try_from(v.timestamp()).ok());
            let (ok, cancel) =
                join::footer(ui, r, tr("lng_settings_save", "Сохранить"), time.is_some());
            (cancel, if ok || enter { time } else { None })
        });
        if modal.inner.0 || modal.should_close() {
            self.date = None;
        } else if let Some(until) = modal.inner.1 {
            self.until = until;
            self.date = None;
        }
    }
}
fn item_of(ui: &mut egui::Ui, w: f32, h: f32) -> Rect {
    ui.allocate_exact_size(vec2(w, h), Sense::hover()).0
}

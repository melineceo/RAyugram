//! Administrative boosts in the channel information stack. No personal boost
//! slot is used by opening this view or browsing its two independent lists.
use super::{Action, State, resource};
use crate::{
    app::RAyugramApp as App,
    model::{Chat, ChatKind},
    telegram::{
        Command,
        channel_tools::{
            Page, Request as Tool,
            boosts::{self, Overview, Prepaid, Query, Reply, Row},
        },
        giveaway,
        settings_security::labels::{counted, tr},
    },
    ui::{
        assets, ayu_settings,
        channel_settings::{
            boost,
            group::{direct, hint},
        },
        forwarding, scroll,
        settings_store::business::header,
        theme::{color, semibold},
        widgets,
    },
};
use chrono::{Datelike, Local};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2, vec2};
use grammers_client::peer::Peer;
use std::time::Instant;

mod create;
pub(in crate::ui) use create::checkout_finished;
mod gift;
mod list;

pub(in crate::ui) struct Screen {
    chat: i64,
    pending: Option<(u64, Tool)>,
    failure: Option<(Tool, String)>,
    art: header::State,
    data: Option<Box<Overview>>,
    tab: usize,
    gift: Option<gift::Dialog>,
    create: Option<Box<create::Form>>,
}

enum Click {
    Row(usize),
    Load,
    Retry,
    Copy,
    Share,
    Create(Option<Prepaid>),
}

pub(super) fn open(app: &mut App, chat: &Chat) {
    let mut state = Screen::new(chat.id);
    state.refresh(app);
    app.peer_info.boosts = Some(Box::new(state));
}

pub(in crate::ui) fn pending(mut state: &mut State, chat: i64, token: u64) -> Option<&mut Screen> {
    loop {
        if let Some(s) = state.boosts.as_deref_mut()
            && s.expects(chat, token)
        {
            return Some(s);
        }
        state = state.parent_profile.as_deref_mut()?;
    }
}

impl Screen {
    pub(super) fn expects(&self, chat: i64, token: u64) -> bool {
        self.chat == chat && self.pending.as_ref().is_some_and(|(t, _)| *t == token)
    }

    fn new(chat: i64) -> Self {
        Self {
            chat,
            pending: None,
            failure: None,
            art: Default::default(),
            data: None,
            tab: 0,
            gift: None,
            create: None,
        }
    }
    fn refresh(&mut self, app: &mut App) {
        self.data = None;
        self.tab = 0;
        self.send(app, Tool::Boosts(Query::Overview));
    }
    fn send(&mut self, app: &mut App, request: Tool) {
        if self.pending.is_some() {
            return;
        }
        self.failure = None;
        let token = app.next_request_id();
        self.pending = Some((token, request.clone()));
        if app.worker.is_none() {
            self.receive(Err("Нет соединения с Telegram".into()));
        } else {
            app.send(Command::ChannelTools {
                chat: self.chat,
                token,
                request,
            });
        }
    }
    pub(in crate::ui) fn receive(&mut self, result: Result<Page, String>) {
        let Some((_, job)) = self.pending.take() else {
            return;
        };
        match (&job, result) {
            (Tool::Boosts(Query::Overview), Ok(Page::Boosts(Reply::Overview(data)))) => {
                self.tab = usize::from(data.lists[0].total == 0 && data.lists[1].total > 0);
                self.data = Some(data);
            }
            (
                Tool::Boosts(Query::More { gifts, offset }),
                Ok(Page::Boosts(Reply::More(kind, rows))),
            ) if *gifts == kind => {
                if let Some(d) = self.data.as_mut() {
                    let list = &mut d.lists[usize::from(kind)];
                    if list.next.as_ref() == Some(offset) {
                        list.append(rows);
                    }
                }
            }
            (Tool::Giveaway(request), result) => self.receive_gift(request, result),
            (Tool::Boosts(query), result) if self.create.is_some() => {
                self.create.as_mut().unwrap().receive(query, result);
            }
            (_, result) => {
                self.failure = Some((
                    job,
                    result
                        .err()
                        .unwrap_or_else(|| "Не удалось загрузить голоса".into()),
                ))
            }
        }
    }

    fn handle(&mut self, app: &mut App, chat: &Chat, click: Click) {
        if matches!(click, Click::Retry) {
            if let Some((job, _)) = self.failure.take() {
                self.send(app, job);
            }
            return;
        }
        let Some(d) = self.data.as_ref() else {
            return;
        };
        let list = &d.lists[self.tab];
        match click {
            Click::Retry => (),
            Click::Copy => {
                app.context.copy_text(d.link.clone());
                app.peer_info.contact_notice = Some((
                    Instant::now(),
                    tr("lng_channel_public_link_copied", "Ссылка скопирована.").into(),
                ));
            }
            Click::Share => forwarding::share_link(app, d.link.clone()),
            Click::Load => {
                if let Some(offset) = list.next.clone() {
                    self.send(
                        app,
                        Tool::Boosts(Query::More {
                            gifts: self.tab == 1,
                            offset,
                        }),
                    );
                }
            }
            Click::Row(i) => {
                if let Some(row) = list.rows.get(i).cloned() {
                    self.open_row(app, chat, &row);
                }
            }
            Click::Create(prepaid)
                if self.pending.is_none() && (d.limits.purchase || prepaid.is_some()) =>
            {
                self.start_form(app, chat, prepaid);
            }
            _ => (),
        }
    }
}

pub(super) fn show(root: &mut egui::Ui, app: &mut App, chat: &Chat, background: bool, side: bool) {
    let Some(mut s) = app.peer_info.boosts.take() else {
        return;
    };
    if s.chat != chat.id {
        return;
    }
    let body = crate::ui::window::body_rect(root);
    let (width, margin) = ayu_settings::layer_size(body, 392.);
    let top = if margin > 0. { margin + 1. } else { 0. };
    let height = (body.height() - top).max(120.);
    let id = egui::Id::unique(("profile-boosts", app.account.id, chat.id, side));
    let mut nav = vec![];
    let mut click = None;
    let blocked =
        background || app.forwarding.selecting() || s.gift.is_some() || s.create.is_some();
    let mut draw = |ui: &mut egui::Ui, w: f32, h: f32| {
        ui.set_width(w);
        ui.set_max_height(h);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        super::navigation_bar(
            ui,
            tr("lng_boosts_title", "Голоса"),
            &app.peer_info,
            &mut nav,
        );
        ui.add_space(1.);
        let out = scroll::vertical(ui, id.with("overview"), false)
            .min_scrolled_height(52.)
            .max_height(h - 57.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_width(w);
                if let Some(d) = s.data.as_ref() {
                    click = list::body(
                        ui,
                        app,
                        d,
                        &mut s.tab,
                        chat.kind == ChatKind::Group,
                        s.pending.is_some(),
                    );
                } else if s.failure.is_none() {
                    loading(ui, &mut s.art);
                }
                if let Some((_, err)) = &s.failure {
                    ui.vertical_centered(|ui| {
                        ui.add_space(16.);
                        ui.label(err);
                        ui.add_space(12.);
                        if ui.link("Повторить").clicked() {
                            click = Some(Click::Retry);
                        }
                        ui.add_space(16.);
                    });
                }
            });
        scroll::overlay(ui, &out, scroll::Kind::Dialogs);
    };
    if side {
        let size = root.available_size();
        draw(root, size.x, size.y);
    } else {
        let modal = egui::Modal::new(id)
            .area(
                egui::Modal::default_area(id)
                    .constrain_to(body)
                    .default_size(vec2(width, height))
                    .anchor(Align2::CENTER_TOP, vec2(0., top)),
            )
            .frame(egui::Frame::new().fill(color("windowBg")).corner_radius(6.))
            .backdrop_color(color("layerBg"))
            .show(root.ctx(), |ui| draw(ui, width, height));
        if !blocked && modal.should_close() {
            nav.push(if modal.backdrop_response.clicked() {
                Action::Close
            } else {
                Action::Back
            });
        }
    }
    if !background && !app.forwarding.selecting() {
        if s.gift.is_some() {
            s.gift_dialog(root, app, chat);
        } else if s.create.is_some() {
            s.form_dialog(root, app, chat);
        } else if let Some(action) = nav.pop() {
            if matches!(action, Action::Close) || app.peer_info.standalone {
                super::apply(app, chat, Action::Close);
            }
            return;
        } else if let Some(click) = click {
            s.handle(app, chat, click);
        }
        super::show_id_toast(root, &mut app.peer_info);
    }
    // An ordinary row opens a nested member profile, preserving the tab,
    // loaded pages and scroll position in its parent.
    if app.peer_info.chat == Some(chat.id) {
        app.peer_info.boosts = Some(s);
    } else if let Some(parent) = app
        .peer_info
        .parent_profile
        .as_deref_mut()
        .filter(|p| p.chat == Some(chat.id))
    {
        parent.boosts = Some(s);
    }
}

fn item(ui: &mut egui::Ui, h: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover())
        .0
}
fn loading(ui: &mut egui::Ui, art: &mut header::State) {
    let r = item(ui, 242.);
    header::paint(
        ui,
        art,
        header::Art::StatsBoosts,
        Rect::from_center_size(r.center_top() + vec2(0., 82.), Vec2::splat(102.)),
    );
    ui.painter().text(
        r.center_top() + vec2(0., 166.),
        Align2::CENTER_CENTER,
        tr("lng_stats_boosts_loading", "Загрузка списка голосов..."),
        semibold(16.),
        color("windowFg"),
    );
    ui.painter().text(
        r.center_top() + vec2(0., 196.),
        Align2::CENTER_CENTER,
        tr(
            "lng_stats_boosts_loading_subtext",
            "Создание графиков может занять некоторое время.",
        ),
        FontId::proportional(13.),
        color("windowSubTextFg"),
    );
}

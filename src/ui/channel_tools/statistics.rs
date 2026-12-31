//! Peer, post and story statistics share chart state and export.
use super::{Page, Request as Tool, resource};
use crate::{
    app::RAyugramApp as App,
    model::{Chat, Message},
    telegram::{
        Command,
        channel_tools::statistics::{
            Chart, Kind, Post, Query, Reply, Request, Share, Shares,
            overview::{Overview, Recent, Thumbnail, safe_title},
        },
        directory::{Destination, PeerTarget},
        settings_security::labels::{counted, tr},
    },
    ui::{
        assets, ayu_settings,
        chats::{self, MenuClick},
        history_menu, scroll,
        settings_store::business::header,
        theme::{color, semibold},
        widgets,
    },
};
use chrono::{Local, TimeZone};
use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Response, Sense, Stroke, Vec2, pos2, vec2,
};
use std::{
    collections::HashSet,
    sync::Arc,
    time::{Duration, Instant},
};

pub(super) mod export;
mod graph;
pub(in crate::ui) use graph::Panel as RewardChart;
mod overview;

fn can_view(full: bool, post: bool, views: i32) -> bool {
    full || (post && views >= 10)
}
pub(in crate::ui) fn allowed(app: &App, chat: &Chat, m: &Message) -> bool {
    if !chat.broadcast
        || m.id <= 0
        || m.is_service
        || m.local_deleted
        || app.discussion(chat.id).is_some()
    {
        return false;
    }
    let tools = &app.channel_tools;
    can_view(
        tools.detail_chat == Some(chat.id)
            && tools.details.as_ref().is_some_and(|d| d.can_view_stats),
        super::menu_rights(app, chat.id).is_some_and(|r| r.post_messages),
        m.views.unwrap_or(0),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Subject {
    Channel(bool),
    Message,
    Story,
}

impl Subject {
    fn query(self, id: i32) -> Request {
        match self {
            Self::Channel(broadcast) => Request::Overview { broadcast },
            Self::Message => Request::Post(id),
            Self::Story => Request::Story(id),
        }
    }
    fn header(self) -> &'static str {
        match self {
            Self::Channel(_) => tr("lng_stats_title", "Статистика"),
            Self::Story => tr("lng_stats_story_title", "Статистика истории"),
            Self::Message => tr("lng_stats_message_title", "Статистика сообщения"),
        }
    }
}
pub(in crate::ui) fn open_profile(app: &mut App, chat: &Chat) {
    let Some(info) = app
        .peer_info
        .result
        .as_ref()
        .and_then(|r| r.as_ref().ok())
        .filter(|i| {
            i.can_view_stats
                && !chat.direct_messages
                && chat.id < -1_000_000_000_000
                && app.peer_info.chat == Some(chat.id)
        })
    else {
        return;
    };
    let preview = Preview {
        id: 0,
        chat: chat.id,
        name: chat.title.clone(),
        title: String::new(),
        date: String::new(),
        trophy: false,
    };
    let mut screen = Screen::new(preview, info.stats_dc);
    screen.subject = Subject::Channel(chat.broadcast);
    screen.send(app, screen.subject.query(0), Job::Post);
    app.peer_info.statistics = Some(Box::new(screen));
}

pub(in crate::ui) fn can_view_story(app:&App,id:i64)->bool{
    id < -1_000_000_000_000 && (app.peer_info.chat==Some(id)
        &&app.peer_info.result.as_ref().and_then(|r|r.as_ref().ok()).is_some_and(|r|r.can_view_stats)
        ||app.channel_tools.detail_chat==Some(id)&&app.channel_tools.details.as_ref().is_some_and(|d|d.can_view_stats))
}
pub(in crate::ui) fn open_story(app:&mut App,chat:i64,id:i32,date:i32,title:String){
    if id<=0 || !can_view_story(app,chat){return;}
    let preview=Preview{id,chat,title,trophy:false,
        name:app.chats.iter().chain(&app.archived_chats).find(|c|c.id==chat).map(|c|c.title.clone()).unwrap_or_default(),
        date:Local.timestamp_opt(i64::from(date),0).single().map(|t|t.format("%d.%m.%Y в %-H:%M").to_string()).unwrap_or_default(),
    };
    let profile=app.peer_info.chat==Some(chat);
    let dc=if profile {app.peer_info.result.as_ref().and_then(|r|r.as_ref().ok()).and_then(|r|r.stats_dc)}
        else{app.channel_tools.details.as_ref().and_then(|d|d.stats_dc)};
    let mut state=Screen::new(preview,dc);
    state.subject=Subject::Story;
    state.send(app,state.subject.query(id),Job::Post);
    if profile {app.peer_info.statistics=Some(Box::new(state));}else{app.channel_tools.stats=Some(state);}
}
struct Preview {
    id: i32,
    chat: i64,
    name: String,
    title: String,
    trophy: bool,
    date: String,
}

pub(in crate::ui) fn open(app: &mut App, chat: i64, id: i32) {
    let Some(peer) = app
        .chats
        .iter()
        .chain(&app.archived_chats)
        .find(|c| c.id == chat)
        .or_else(|| app.folder_peers.get(&chat))
    else {
        return;
    };
    let Some(m) = app.message(chat, id).filter(|m| allowed(app, peer, m)) else {
        return;
    };
    let preview = Preview {
        chat,
        id,
        name: peer.title.clone(),
        trophy: m.giveaway.is_some(),
        title: safe_title(m),
        date: Local
            .timestamp_opt(m.timestamp, 0)
            .single()
            .map(|t| t.format("%d.%m.%Y в %-H:%M").to_string())
            .unwrap_or_default(),
    };
    let dc = app
        .channel_tools
        .details
        .as_ref()
        .filter(|_| app.channel_tools.detail_chat == Some(chat))
        .and_then(|d| d.stats_dc);
    let mut state = Screen::new(preview, dc);
    state.send(app, Request::Post(id), Job::Post);
    app.channel_tools.stats = Some(state);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Job {
    Post,
    Next,
    Zoom(usize, i64),
}
pub(in crate::ui) struct Screen {
    subject: Subject,
    parent: Option<Box<Self>>,
    summary: Option<Box<Overview>>,
    limits: [usize; 3],
    images: super::preview::View,
    preview: Preview,
    dc: Option<i32>,
    pending: Vec<(u64, Job)>,
    art: header::State,
    post: Option<Box<Post>>,
    charts: Vec<graph::Panel>,
    failure: Option<(Job, String)>,
    offsets: HashSet<String>,
}

#[derive(Default)]
enum Action {
    #[default]
    Stay,
    Close,
    Back,
    Jump(i32),
    Recent(usize),
    Expand(usize),
    Export,
    Retry,
    Next,
    Zoom(usize, String, i64),
    Share(i64, i32, bool),
    Profile(i64),
}

impl Screen {
    fn new(preview: Preview, dc: Option<i32>) -> Self {
        Self {
            subject: Subject::Message,
            parent: None,
            summary: None,
            limits: [40; 3],
            images: Default::default(),
            preview,
            dc,
            pending: vec![],
            art: Default::default(),
            post: None,
            charts: vec![],
            failure: None,
            offsets: HashSet::new(),
        }
    }

    fn waiting(&self, token: u64) -> bool {
        self.images.expects(token) || self.pending.iter().any(|(key, _)| *key == token)
    }

    pub(in crate::ui) fn expects(&self, chat: i64, token: u64) -> bool {
        self.preview.chat == chat
            && (self.waiting(token) || self.parent.as_deref().is_some_and(|p| p.expects(chat, token)))
    }

    pub(in crate::ui) fn pending_job(&mut self, chat: i64, token: u64) -> Option<&mut Self> {
        if self.preview.chat != chat {
            return None;
        }
        if self.waiting(token) {
            return Some(self);
        }
        self.parent.as_deref_mut()?.pending_job(chat, token)
    }

    pub(super) fn complete(
        &mut self,
        ctx: &egui::Context,
        hidden: bool,
        token: u64,
        result: Result<Page, String>,
    ) {
        if self.images.expects(token) {
            self.images.finish(ctx, hidden, token, result);
        } else {
            self.receive(token, result);
        }
    }
    fn send(&mut self, app: &mut App, request: Request, job: Job) {
        if self.pending.iter().any(|(_, j)| *j == job) {
            return;
        }
        self.failure = None;
        if app.worker.is_none() {
            self.failure = Some((job, "Нет соединения с Telegram".into()));
            return;
        }
        let token = app.next_request_id();
        self.pending.push((token, job));
        app.send(Command::ChannelTools {
            chat: self.preview.chat,
            token,
            request: Tool::Statistics(Query {
                dc: self.dc,
                request,
            }),
        });
    }

    pub(super) fn receive(&mut self, token: u64, result: Result<Page, String>) {
        let Some(i) = self.pending.iter().position(|(t, _)| *t == token) else {
            return;
        };
        let (_, job) = self.pending.swap_remove(i);
        match (job, result) {
            (Job::Post, Ok(Page::Statistics(Reply::Overview(summary))))
                if self.subject == Subject::Channel(summary.broadcast) =>
            {
                self.charts = summary
                    .charts
                    .iter()
                    .map(|(kind, g)| graph::Panel::new(*kind, g.clone()))
                    .collect();
                self.limits[0] = if summary.broadcast { 10 } else { 40 };
                self.summary = Some(summary);
            }
            (Job::Post, Ok(Page::Statistics(Reply::Post(mut post))))
                if !matches!(self.subject, Subject::Channel(_)) =>
            {
                let mut seen = HashSet::new();
                post.public.rows.retain(|s| seen.insert(s.peer));
                self.charts = post
                    .charts
                    .iter()
                    .map(|(kind, g)| graph::Panel::new(*kind, g.clone()))
                    .collect();
                self.post = Some(post);
            }
            (Job::Next, Ok(Page::Statistics(Reply::Next(batch)))) => {
                if let Some(post) = self.post.as_mut() {
                    merge(&mut post.public, batch, &mut self.offsets);
                }
            }
            (Job::Zoom(i, x), Ok(Page::Statistics(Reply::Zoom(chart)))) => {
                if let Some(panel) = self.charts.get_mut(i) {
                    panel.zoom(chart, x);
                }
            }
            (_, Err(error)) => self.failure = Some((job, error)),
            _ => self.failure = Some((job, "Не удалось загрузить статистику".into())),
        }
    }

    pub(in crate::ui) fn show(
        &mut self,
        root: &mut egui::Ui,
        app: &mut App,
        profile: bool,
        side: bool,
        background: bool,
    ) -> bool {
        let p = &self.preview;
        let id = egui::Id::unique((
            "statistics",
            app.account.id,
            p.chat,
            self.subject,
            p.id,
            side,
        ));
        let body = crate::ui::window::body_rect(root);
        let (width, margin) = ayu_settings::layer_size(body, 392.);
        let top = if margin > 0. { margin + 1. } else { 0. };
        let max = (body.height() - if profile { top } else { 2. * top }).max(145.);
        let mut action = Action::Stay;
        if matches!(self.failure, Some((Job::Zoom(..), _)))
            && let Some((_, e)) = self.failure.take()
        {
            app.status_notice = Some((e, Instant::now()));
        }
        let mut draw = |ui: &mut egui::Ui, width: f32, max: f32| {
            ui.set_width(width);
            ui.set_max_height(max);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            bar(
                ui,
                self.post.is_some() || self.summary.is_some(),
                &mut action,
                self.subject,
                profile,
                side,
            );
            let output = scroll::vertical(ui, id.with("content"), false)
                .min_scrolled_height(52.)
                .max_height(max - 57.)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_width(width);
                    if self.post.is_some() || self.summary.is_some() {
                        if let Some(post) = &self.post {
                            preview(
                                ui,
                                app,
                                p,
                                &mut action,
                                self.subject == Subject::Story,
                                &mut self.images,
                                post.thumbnail.as_deref(),
                            );
                            divider(ui);
                            overview(ui, post);
                        } else if let Some(data) = &self.summary {
                            overview::summary(ui, data);
                        }
                        for (i, panel) in self.charts.iter_mut().enumerate() {
                            divider(ui);
                            let busy = self
                                .pending
                                .iter()
                                .any(|(_, j)| matches!(*j, Job::Zoom(index, _) if index == i));
                            ui.push_id(("chart", i), |ui| {
                                if let Some((token, x)) = panel.show(ui, busy) {
                                    action = Action::Zoom(i, token, x);
                                }
                            });
                        }
                        if let Some(data) = &self.summary {
                            overview::lists(
                                ui,
                                app,
                                p,
                                data,
                                self.limits,
                                &mut action,
                                &mut self.images,
                            );
                        } else if let Some(post) = &self.post {
                            if !post.public.rows.is_empty() || post.public.next.is_some() {
                                divider(ui);
                                forwards(ui, app, &post.public, &mut action);
                            }
                            if self.failure.is_none()
                                && post.public.next.is_some()
                                && matches!(action, Action::Stay)
                                && ui.cursor().top() <= ui.clip_rect().bottom() + 112.
                            {
                                action = Action::Next;
                            }
                            divider(ui);
                            ui.add_space(19.);
                        }
                    } else if self.failure.is_none() {
                        loading(ui, &mut self.art);
                    }
                    if let Some((_, message)) = &self.failure {
                        ui.vertical_centered(|ui| {
                            ui.add_space(18.);
                            ui.label(message);
                            ui.add_space(12.);
                            if ui.link("Повторить").clicked() {
                                action = Action::Retry;
                            }
                            ui.add_space(16.);
                        });
                    }
                });
            scroll::overlay(ui, &output, scroll::Kind::Dialogs);
        };
        if side {
            let size = root.available_size();
            draw(root, size.x, size.y);
        } else {
            let modal = egui::Modal::new(id)
                .area(
                    egui::Modal::default_area(id)
                        .constrain_to(body)
                        .default_size(vec2(width, max))
                        .anchor(Align2::CENTER_TOP, vec2(0., top)),
                )
                .frame(egui::Frame::new().fill(color("windowBg")).corner_radius(6.))
                .backdrop_color(color("layerBg"))
                .show(root.ctx(), |ui| draw(ui, width, max));
            if modal.should_close() {
                action = if profile && !modal.backdrop_response.clicked() {
                    Action::Back
                } else {
                    Action::Close
                };
            }
        }
        if background {
            return true;
        }
        let (chat, id) = (p.chat, p.id);
        match action {
            Action::Stay => {}
            Action::Close => {
                if profile {
                    app.peer_info = Default::default();
                }
                return false;
            }
            Action::Back => {
                let Some(parent) = self.parent.take() else {
                    return false;
                };
                *self = *parent;
            }
            Action::Jump(msg) => {
                if profile {
                    app.peer_info = Default::default();
                }
                app.open_search_message(chat, msg);
                return false;
            }
            Action::Expand(i) => {
                self.limits[i] =
                    self.limits[i].saturating_add(if self.subject == Subject::Channel(true) {
                        30
                    } else {
                        40
                    });
            }
            Action::Recent(i) => {
                if let Some(r) = self.summary.as_ref().and_then(|d| d.recent.get(i)) {
                    let mut next = Self::new(overview::preview_for(p, r), self.dc);
                    next.subject = if r.story {
                        Subject::Story
                    } else {
                        Subject::Message
                    };
                    next.send(app, next.subject.query(r.id), Job::Post);
                    let parent = std::mem::replace(self, next);
                    self.parent = Some(Box::new(parent));
                }
            }
            Action::Share(peer, id, true) => {
                crate::ui::stories::open_archive(app, peer, id, vec![id]);
            }
            Action::Share(peer, msg, false) => {
                if profile {
                    app.peer_info = Default::default();
                }
                app.open_peer_link(PeerTarget::Id(peer), Destination::Message(msg));
                return false;
            }
            Action::Profile(peer) => {
                if profile {
                    app.peer_info = Default::default();
                }
                app.open_peer_link(PeerTarget::Id(peer), Destination::Profile);
                return false;
            }
            Action::Export => {
                let export = &mut app.channel_tools.stats_export;
                if let Some(data) = &self.post {
                    export.save(
                        root.ctx(),
                        &p.name,
                        self.subject,
                        id,
                        export::Report::Post(data.clone()),
                    );
                } else if let Some(data) = &self.summary {
                    export.save(
                        root.ctx(),
                        &p.name,
                        self.subject,
                        id,
                        export::Report::Peer(data.clone()),
                    );
                }
            }
            Action::Retry if self.post.is_none() && self.summary.is_none() => {
                self.send(app, self.subject.query(id), Job::Post)
            }
            Action::Next | Action::Retry => {
                if let Some(offset) = self.post.as_ref().and_then(|p| p.public.next.clone()) {
                    self.send(
                        app,
                        Request::Next {
                            id,
                            story: self.subject == Subject::Story,
                            offset,
                        },
                        Job::Next,
                    );
                }
            }
            Action::Zoom(i, token, x) => {
                self.send(app, Request::Zoom { token, x }, Job::Zoom(i, x))
            }
        }
        true
    }
}

fn merge(out: &mut Shares, mut page: Shares, offsets: &mut HashSet<String>) {
    if let Some(offset) = out.next.take() {
        offsets.insert(offset);
    }
    let mut unique = out.rows.iter().map(|s| s.peer).collect::<HashSet<_>>();
    page.rows.retain(|s| unique.insert(s.peer));
    out.rows.extend(page.rows);
    out.total = page.total;
    out.next = page.next.filter(|cursor| !offsets.contains(cursor));
}

fn item(ui: &mut egui::Ui, height: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover())
        .0
}
fn divider(ui: &mut egui::Ui) {
    let r = item(ui, 8.);
    ui.painter().rect_filled(r, 0., color("boxDividerBg"));
    ui.painter().hline(
        r.x_range(),
        r.top() + 0.5,
        Stroke::new(1., color("shadowFg")),
    );
}
fn label(ui: &egui::Ui, at: Pos2, text: impl ToString, font: FontId, ink: Color32) {
    ui.painter().text(at, Align2::LEFT_CENTER, text, font, ink);
}
fn single(ui: &egui::Ui, at: Pos2, width: f32, text: &str, font: FontId, ink: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, ink);
    job.wrap.max_width = width.max(1.);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = ui.painter().layout_job(job);
    ui.painter()
        .galley(at - vec2(0., galley.size().y / 2.), galley, ink);
}

fn bar(
    ui: &mut egui::Ui,
    loaded: bool,
    action: &mut Action,
    subject: Subject,
    profile: bool,
    side: bool,
) {
    let r = item(ui, 57.);
    if profile && crate::ui::peer_info::back_clicked(ui, r, false) {
        *action = Action::Back;
    }
    single(
        ui,
        r.left_center() + vec2(if profile { 60. } else { 24. }, 0.),
        r.width() - if profile { 160. } else { 120. },
        subject.header(),
        semibold(if side { 14. } else { 16. }),
        color("boxTitleFg"),
    );
    let close = Rect::from_min_size(
        r.right_top() - vec2(if side { 0. } else { 48. }, 0.),
        vec2(48., 56.),
    );
    if !side
        && ayu_settings::header_button(
            ui,
            close,
            "Закрыть",
            "stats-close",
            4.,
            Vec2::splat(32.),
            resource!("info/info_close"),
            false,
        )
        .clicked()
    {
        *action = Action::Close;
    }
    if loaded {
        let dots = ayu_settings::header_button(
            ui,
            Rect::from_min_size(close.left_top() - vec2(40., 0.), vec2(40., 56.)),
            "Действия",
            "stats-more",
            16.,
            vec2(8., 20.),
            [
                include_bytes!(
                    "../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/title_menu_dots.png"
                ),
                include_bytes!(
                    "../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/title_menu_dots@2x.png"
                ),
                include_bytes!(
                    "../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/title_menu_dots@3x.png"
                ),
            ],
            false,
        );
        let id = egui::Popup::default_response_id(&dots);
        let open = dots.clicked().then(|| {
            egui::containers::SetOpenCommand::Bool(!egui::Popup::is_id_open(&dots.ctx, id))
        });
        let text = tr("lng_stats_export", "Экспортировать в файл");
        let w = ui
            .painter()
            .layout_no_wrap(text.into(), FontId::proportional(13.), Color32::WHITE)
            .size()
            .x
            .ceil()
            + 72.;
        egui::Popup::menu(&dots)
            .open_memory(open)
            .at_pointer_fixed()
            .width(w)
            .frame(history_menu::history_popup_frame())
            .style(history_menu::menu_style)
            .show(|ui| {
                ui.set_width(w);
                let icon = assets::load_adaptive_mask(
                    ui.ctx(),
                    "statistics-export",
                    resource!("menu/export"),
                );
                if chats::menu_row(ui, Some(&icon), text, color("windowFg")).menu_click() {
                    *action = Action::Export;
                    ui.close();
                }
            });
    }
    ui.painter().hline(
        r.x_range(),
        r.bottom() - 0.5,
        Stroke::new(1., color("shadowFg")),
    );
}

fn loading(ui: &mut egui::Ui, state: &mut header::State) {
    let r = item(ui, 242.);
    header::paint(
        ui,
        state,
        header::Art::Stats,
        Rect::from_center_size(r.center_top() + vec2(0., 82.), Vec2::splat(102.)),
    );
    for (dy, text, font, fg) in [
        (
            166.,
            tr("lng_stats_loading", "Загрузка статистики..."),
            semibold(14.),
            color("windowFg"),
        ),
        (
            196.,
            tr(
                "lng_stats_loading_subtext",
                "Создание графиков может занять некоторое время.",
            ),
            FontId::proportional(13.),
            color("windowSubTextFg"),
        ),
    ] {
        ui.painter().text(
            r.center_top() + vec2(0., dy),
            Align2::CENTER_CENTER,
            text,
            font,
            fg,
        );
    }
}

fn menu(r: &Response, title: &str, key: &'static str, icon: [&'static [u8]; 3]) -> bool {
    let id = egui::Popup::default_response_id(r);
    let Some(at) = history_menu::context_anchor(r, id) else {
        return false;
    };
    let width = if key == "stats-jump" { 213. } else { 205. };
    // The original right inset is 17. Text shaping can add a few pixels on
    // fractional scales, so let it use the inset before eliding the action.
    let advance = r.ctx.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(title.into(), FontId::proportional(13.), color("windowFg"))
            .size()
            .x
            .ceil()
    });
    let right = (width - 54. - advance).clamp(6., 17.);
    let width = width.max(54. + advance + right);
    let mut clicked = false;
    egui::Popup::context_menu(r)
        .id(id)
        .at_position(at + vec2(5., 0.))
        .width(width)
        .frame(history_menu::history_popup_frame())
        .style(history_menu::menu_style)
        .show(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let icon = assets::load_adaptive_mask(ui.ctx(), key, icon);
            if chats::menu_row_with_padding(ui, Some(&icon), title, color("windowFg"), right)
                .menu_click()
            {
                clicked = true;
                ui.close();
            }
        });
    clicked
}
fn thumbnail(
    ui: &mut egui::Ui,
    app: &mut App,
    cache: &mut super::preview::View,
    p: &Preview,
    story: bool,
    photo: Rect,
    source: Option<&Thumbnail>,
) {
    if app.ayu.streamer_mode || !ui.is_rect_visible(photo) {
        return;
    }
    let (rect, radius) = if story {
        chats::paint_story_outline(
            ui.painter(),
            photo.shrink(2.),
            photo.width() * 0.5,
            crate::media::stories::StoryCounts {
                total: 1,
                unread: 1,
                live: false,
            },
            false,
            false,
        );
        (photo.shrink(6.), egui::CornerRadius::same(15))
    } else {
        (photo, egui::CornerRadius::same(6))
    };
    match source {
        Some(Thumbnail::Spoiler(blurred)) => {
            let id = ui.make_persistent_id(("stats-spoiler", app.account.id, p.chat, story, p.id));
            crate::ui::spoiler::image(ui.painter(), rect, radius, id, blurred.as_deref(), 1.);
            return;
        }
        Some(Thumbnail::Normal { id, media }) => {
            let key = (
                *id,
                matches!(media.as_ref(), grammers_client::media::Media::Photo(_)),
            );
            if let Some(tex) = cache.get(app, p.chat, key, media) {
                chats::paint_rounded_texture(ui.painter(), tex, rect, radius);
                return;
            }
        }
        None => {}
    }
    app.request_avatar(p.chat);
    widgets::avatar(ui, rect, app.avatar_for(p.chat), &p.name, p.chat);
}
fn preview(
    ui: &mut egui::Ui,
    app: &mut App,
    p: &Preview,
    action: &mut Action,
    story: bool,
    cache: &mut super::preview::View,
    source: Option<&Thumbnail>,
) {
    let r = item(ui, 66.);
    let response = ui.interact(
        r.shrink2(vec2(0., 6.)),
        ui.make_persistent_id("source"),
        Sense::click(),
    );
    let photo = Rect::from_min_size(r.min + vec2(16., 12.), Vec2::splat(42.));
    thumbnail(ui, app, cache, p, story, photo, source);
    let fg = color("windowFg");
    let mut start = r.min + vec2(74., 23.);
    if p.trophy && !app.ayu.streamer_mode {
        start.x += chats::giveaway::mini(ui, start - vec2(0., 8.), fg);
    }
    single(
        ui,
        start,
        r.right() - start.x - 16.,
        app.display_text(&p.title).as_ref(),
        FontId::proportional(13.),
        fg,
    );
    label(
        ui,
        r.min + vec2(74., 45.),
        &p.date,
        FontId::proportional(13.),
        color("windowSubTextFg"),
    );
    if !story
        && menu(
            &response,
            tr("lng_context_to_msg", "Перейти к сообщению"),
            "stats-jump",
            resource!("menu/show_in_chat"),
        )
    {
        *action = Action::Jump(p.id);
    }
}

fn fields(p: &Post) -> [(&'static str, i32); 4] {
    [
        (tr("lng_stats_overview_message_views", "Просмотры"), p.views),
        (tr("lng_manage_peer_reactions", "Реакции"), p.reactions),
        (
            tr(
                "lng_stats_overview_message_public_shares",
                "Поделились публично",
            ),
            p.public.total,
        ),
        (
            tr(
                "lng_stats_overview_message_private_shares",
                "Поделились непублично",
            ),
            p.private(),
        ),
    ]
}
fn heading(ui: &egui::Ui, at: Pos2, s: &str) {
    label(ui, at, s, semibold(14.), color("windowActiveTextFg"));
}
fn overview(ui: &mut egui::Ui, p: &Post) {
    let r = item(ui, 150.);
    heading(
        ui,
        r.min + vec2(22., 27.),
        tr("lng_stats_overview_title", "Общая"),
    );
    let column = (r.width() - 12.) / 2.;
    for (i, (text, value)) in fields(p).into_iter().enumerate() {
        let at = r.min + vec2(22. + (i / 2) as f32 * column, 63. + (i % 2) as f32 * 50.);
        if value < 0 {
            continue;
        }
        label(
            ui,
            at,
            crate::model::compact_count(value as u32),
            FontId::proportional(14.),
            color("windowFg"),
        );
        single(
            ui,
            at + vec2(0., 19.),
            column - 16.,
            text,
            FontId::proportional(11.),
            color("windowSubTextFg"),
        );
    }
}
fn share_line(s: &Share) -> String {
    let mut result = Vec::new();
    if s.members > 0 {
        result.push(if s.group {
            counted(
                "lng_chat_status_members",
                s.members as usize,
                [
                    "{count} участник",
                    "{count} участника",
                    "{count} участников",
                ],
            )
        } else {
            counted(
                "lng_chat_status_subscribers",
                s.members as usize,
                [
                    "{count} подписчик",
                    "{count} подписчика",
                    "{count} подписчиков",
                ],
            )
        });
    }
    if s.views > 0 {
        result.push(counted(
            "lng_stats_recent_messages_views",
            s.views as usize,
            [
                "{count} просмотр",
                "{count} просмотра",
                "{count} просмотров",
            ],
        ));
    }
    if result.is_empty() {
        tr("lng_stories_no_views", "Нет просмотров").to_owned()
    } else {
        result.join(", ")
    }
}
fn forwards(ui: &mut egui::Ui, app: &App, shares: &Shares, action: &mut Action) {
    let r = item(ui, 48.);
    heading(
        ui,
        r.min + vec2(22., 27.),
        &counted(
            "lng_stats_overview_message_public_share",
            shares.total.max(0) as usize,
            [
                "{count} публичная пересылка",
                "{count} публичные пересылки",
                "{count} публичных пересылок",
            ],
        ),
    );
    for share in &shares.rows {
        let r = item(ui, 56.);
        if !ui.is_rect_visible(r) {
            continue;
        }
        let response = ui
            .interact(
                r,
                ui.make_persistent_id(("share", share.peer)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.hovered() {
            ui.painter().rect_filled(r, 0., color("contactsBgOver"));
        }
        if !app.ayu.streamer_mode {
            app.request_avatar(share.peer);
            widgets::avatar(
                ui,
                Rect::from_min_size(r.min + vec2(16., 7.), Vec2::splat(42.)),
                app.avatar_for(share.peer),
                &share.title,
                share.peer,
            );
        }
        single(
            ui,
            r.min + vec2(74., 18.),
            r.width() - 88.,
            app.display_text(&share.title).as_ref(),
            semibold(13.),
            color("contactsNameFg"),
        );
        single(
            ui,
            r.min + vec2(74., 39.),
            r.width() - 88.,
            &share_line(share),
            FontId::proportional(13.),
            color("contactsStatusFg"),
        );
        if response.clicked() {
            *action = Action::Share(share.peer, share.id, share.story);
        }
        let (title, icon, key) = if share.peer > 0 {
            (
                tr("lng_context_view_profile", "Показать профиль"),
                resource!("menu/profile"),
                "stats-profile",
            )
        } else {
            (
                if share.group {
                    tr("lng_context_view_group", "Информация о группе")
                } else {
                    tr("lng_context_view_channel", "Описание канала")
                },
                resource!("menu/info"),
                "stats-channel",
            )
        };
        if menu(&response, title, key, icon) {
            *action = Action::Profile(share.peer);
        }
    }
    ui.add_space(8.);
}

fn title(kind: Kind) -> &'static str {
    match kind {
        Kind::Growth => tr("lng_chart_title_member_count", "Рост"),
        Kind::Followers => tr("lng_chart_title_join", "Подписчики"),
        Kind::Mutes => tr("lng_chart_title_mute", "Уведомления"),
        Kind::Hours => tr(
            "lng_chart_title_view_count_by_hour",
            "Просмотры по часам (UTC)",
        ),
        Kind::Sources => tr(
            "lng_chart_title_view_count_by_source",
            "Источники просмотров",
        ),
        Kind::JoinSources => tr("lng_chart_title_join_by_source", "Источники подписчиков"),
        Kind::Languages => tr("lng_chart_title_language", "Языки"),
        Kind::InstantView => tr(
            "lng_chart_title_instant_view_interaction",
            "Активность в Instant View",
        ),
        Kind::StoryActivity => tr(
            "lng_chart_title_story_interactions",
            "Активность в историях",
        ),
        Kind::StoryReactions => tr(
            "lng_chart_title_story_reactions_by_emotion",
            "Реакции на истории",
        ),
        Kind::GroupMembers => tr("lng_chart_title_group_join", "Участники группы"),
        Kind::GroupSources => tr(
            "lng_chart_title_group_join_by_source",
            "Источники участников",
        ),
        Kind::GroupLanguages => tr("lng_chart_title_group_language", "Языки участников"),
        Kind::GroupContent => tr("lng_chart_title_group_message_content", "Сообщения"),
        Kind::GroupActions => tr("lng_chart_title_group_action", "Действия"),
        Kind::GroupHours => tr("lng_chart_title_group_day", "Просмотры по часам"),
        Kind::GroupWeek => tr("lng_chart_title_group_week", "По дням недели"),
        Kind::Activity => tr("lng_chart_title_message_interaction", "Активность"),
        Kind::Reactions => tr("lng_chart_title_reactions_by_emotion", "Реакции"),
        Kind::Votes => tr("lng_notification_reactions_poll_votes", "Голоса в опросах"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn statistics_does_not_display_failed_or_inconsistent_forwards_as_zero() {
        let mut post = Post::default();
        assert_eq!(post.private(), 0);
        post.public.total = -1;
        assert_eq!(post.private(), -1);
        post.public.total = 2;
        assert_eq!(post.private(), -1);
        post.forwards = -1;
        assert_eq!(post.private(), -1);
        post.forwards = 4;
        assert_eq!(post.private(), 2);
    }
    #[test]
    fn statistics_requires_channel_access_or_publication_rights_and_ten_views() {
        assert!(!can_view(false, false, 1000));
        assert!(!can_view(false, true, 9));
        assert!(can_view(false, true, 10));
        assert!(can_view(true, false, 0));
    }
    #[test]
    fn statistics_public_forwards_deduplicate_peers_and_break_cursor_loops() {
        let s = |peer| Share {
            peer,
            id: 1,
            story: false,
            title: peer.to_string(),
            views: 2,
            members: 3,
            group: false,
        };
        let mut post = Post {
            public: Shares {
                total: 2,
                rows: vec![s(1)],
                next: Some("a".into()),
            },
            forwards: 7,
            ..Default::default()
        };
        let mut offsets = HashSet::new();
        for cursor in ["b", "a"] {
            merge(
                &mut post.public,
                Shares {
                    total: 4,
                    rows: vec![s(1), s(2)],
                    next: Some(cursor.into()),
                },
                &mut offsets,
            );
        }
        assert_eq!(post.public.rows.len(), 2);
        assert!(post.public.next.is_none());
        assert_eq!(post.private(), 3);
    }
}

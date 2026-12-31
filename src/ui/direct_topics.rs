use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, FontId, Rect, Sense, Vec2};
use grammers_tl_types::enums::InputPeer;
use serde::{Deserialize, Serialize};

use super::{
    assets,
    theme::{color, semibold},
};
use crate::{
    app::RAyugramApp,
    model::Chat,
    telegram::{
        Command,
        saved::{Cursor, DirectSources, Source},
    },
};

mod menu;
mod previews;
pub(crate) use menu::{apply_effect, confirmation, profile, receive};
#[cfg(test)]
pub(crate) use menu::submit;
pub(crate) use previews::{Previews, prefetch, preview};

const BAR_HEIGHT: f32 = 36.;
const RAIL_WIDTH: f32 = 64.;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Position {
    #[default]
    Top,
    Bottom,
    Left,
}

impl Position {
    fn next(self) -> Self {
        match self {
            Self::Top => Self::Bottom,
            Self::Bottom => Self::Left,
            Self::Left => Self::Top,
        }
    }

    fn icon(self, ctx: &egui::Context) -> egui::TextureHandle {
        let (name, svg): (_, &[u8]) = match self {
            Self::Top => (
                "direct-tabs-top",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/chat/menu_sidebar2.svg"
                ),
            ),
            Self::Bottom => (
                "direct-tabs-bottom",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/chat/menu_sidebar1.svg"
                ),
            ),
            Self::Left => (
                "direct-tabs-left",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/chat/menu_sidebar3.svg"
                ),
            ),
        };
        let size = 24 * ctx.pixels_per_point().ceil().clamp(1., 3.) as u32;
        let id = egui::Id::unique((name, size));
        if let Some(texture) = ctx.data(|data| data.get_temp::<egui::TextureHandle>(id)) {
            return texture;
        }
        let texture = assets::load_svg_mask(ctx, name, svg, size);
        ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
        texture
    }
}

fn settings_key(account: i64, chat: i64) -> String {
    format!("{account}:{chat}")
}

pub(crate) fn position(app: &RAyugramApp, chat: &Chat) -> Option<Position> {
    let state = &app.direct_topics;
    (chat.direct_messages
        && state.chat == Some(chat.id)
        && !state.denied
        && (state.count.is_some() || state.error))
        .then(|| {
            app.settings
                .direct_tab_positions
                .get(&settings_key(app.account.id, chat.id))
                .copied()
                .unwrap_or_default()
        })
}

#[derive(Clone, Default)]
pub struct State {
    pub chat: Option<i64>,
    pub selected: Option<i64>,
    pub rows: Vec<Source>,
    pub count: Option<usize>,
    pub(crate) messages: Option<i32>,
    actions: menu::Actions,
    next: Option<Cursor>,
    pending: Option<u64>,
    checked: bool,
    pub denied: bool,
    error: bool,
}

impl State {
    pub(crate) fn separate(&self, sender:Option<i64>) -> Self {
        Self {
            selected:sender,
            pending:None,
            actions:Default::default(),
            messages:None,
            ..self.clone()
        }
    }

    pub(crate) fn loading_page(&self, chat:i64, token:u64)->bool {
        self.chat==Some(chat) && self.pending==Some(token)
    }

    pub fn peer(&self, chat: i64, id: Option<i64>) -> Option<InputPeer> {
        if self.chat != Some(chat) {
            return None;
        }
        let id = id.or(self.selected)?;
        self.rows
            .iter()
            .find(|row| row.id == id)
            .map(|row| row.peer.clone())
    }

    pub fn apply(&mut self, chat: i64, token: u64, result: DirectSources) {
        if self.chat != Some(chat) || self.pending != Some(token) {
            return;
        }
        self.pending = None;
        self.checked = true;
        match result {
            Ok((rows, next, count)) => {
                let mut seen: std::collections::HashSet<_> =
                    self.rows.iter().map(|row| row.id).collect();
                self.rows
                    .extend(rows.into_iter().filter(|row| seen.insert(row.id)));
                self.next = next;
                self.count = Some(count);
                self.error = false;
                self.denied = false;
            }
            Err(error) => {
                self.denied =
                    error.contains("CHAT_ADMIN_REQUIRED") || error.contains("CHANNEL_PRIVATE");
                self.error = !self.denied;
            }
        }
    }
}

pub fn ensure(app: &mut RAyugramApp, chat: &Chat) {
    if !chat.direct_messages || app.worker.is_none() {
        return;
    }
    if app.direct_topics.chat != Some(chat.id) {
        app.direct_topics = State { chat: Some(chat.id), ..Default::default() };
    }
    if app.direct_channel_admin(chat.id) == Some(false) {
        app.direct_previews.invalidate(chat.id);
        app.direct_topics = State { chat: Some(chat.id), denied: true, ..Default::default() };
        return;
    }
    if !app.direct_topics.checked && app.direct_topics.pending.is_none() {
        if app.direct_channel_admin(chat.id) == Some(true) {
            if let Some(page) = app.direct_previews.ready(chat.id, chat.top_message, chat.unread) {
                app.direct_topics = page;
                return;
            }
            if app.direct_previews.loading(chat.id) {
                return;
            }
        }
        request(app, chat.id, None);
    }
}

/// Restore only a real row returned for this channel. An expired grant,
/// a user selection, or a missing peer ends the lookup without navigation.
#[cfg(windows)]
pub(crate) fn restore(app:&mut RAyugramApp,chat:&Chat,id:i64)->bool{
    ensure(app,chat);
    let s=&app.direct_topics;
    if s.chat!=Some(chat.id)||s.denied||s.error||s.selected.is_some(){return true}
    if s.peer(chat.id,Some(id)).is_some(){
        app.select_direct_topic(chat.id,Some(id));
        return true;
    }
    if s.pending.is_some(){return false}
    if let Some(cursor)=s.next.clone() && app.worker.is_some(){
        request(app,chat.id,Some(cursor));
        return false;
    }
    true
}

fn request(app: &mut RAyugramApp, chat: i64, cursor: Option<Cursor>) {
    if app.direct_topics.pending.is_some() {
        return;
    }
    let token = app.next_request_id();
    app.direct_topics.pending = Some(token);
    app.send(Command::DirectTopics {
        chat,
        token,
        cursor,
    });
}

pub fn show(ui: &mut egui::Ui, app: &mut RAyugramApp, chat: &Chat, position: Position) {
    let state = &app.direct_topics;
    let vertical = position == Position::Left;
    let mut selection = None;
    let mut context = None;
    let mut load_more = false;
    let mut move_panel = false;
    let panel = match position {
        Position::Top => egui::Panel::top(("direct-tabs-top", chat.id)),
        Position::Bottom => egui::Panel::bottom(("direct-tabs-bottom", chat.id)),
        Position::Left => egui::Panel::left(("direct-tabs-left", chat.id)),
    };
    panel
        .exact_size(if vertical { RAIL_WIDTH } else { BAR_HEIGHT })
        .resizable(false)
        .frame(egui::Frame::new().fill(color("windowBg")))
        .show(ui, |ui| {
            let bar = ui.available_rect_before_wrap();
            let toggle_rect = Rect::from_min_size(bar.min, Vec2::new(RAIL_WIDTH, BAR_HEIGHT));
            let toggle = ui
                .interact(
                    toggle_rect,
                    egui::Id::unique(("direct-tabs-placement", chat.id)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            move_panel = toggle.clicked();
            assets::paint_icon(
                ui.painter(),
                &position.icon(ui.ctx()),
                Rect::from_center_size(toggle_rect.center(), Vec2::splat(24.)),
                color(if toggle.hovered() {
                    "menuIconFgOver"
                } else {
                    "menuIconFg"
                }),
            );
            let mut list = bar;
            if vertical {
                list.min.y += BAR_HEIGHT;
            } else {
                list.min.x += RAIL_WIDTH;
            }
            let mut tabs = ui.new_child(egui::UiBuilder::new().max_rect(list));
            tabs.set_clip_rect(list.intersect(ui.clip_rect()));
            let scroll = if vertical {
                egui::ScrollArea::vertical()
            } else {
                egui::ScrollArea::horizontal()
            };
            scroll
                .id_salt(("direct-topic-scroll", chat.id))
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(&mut tabs, |ui| {
                    let layout = if vertical {
                        egui::Layout::top_down(egui::Align::Min)
                    } else {
                        egui::Layout::left_to_right(egui::Align::Min)
                    };
                    ui.with_layout(layout, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        let all = tab(ui, position, "Все", state.selected.is_none(), None);
                        if all.clicked() {
                            selection = Some(None);
                        }
                        if menu::wants(app,&all,chat.id,None) {
                            context = Some((all,None));
                        }
                        for row in &state.rows {
                            let name = app.display_text(&row.title);
                            let avatar = (!app.ayu.streamer_mode).then_some((&*app, row));
                            let tab =
                                tab(ui, position, name, state.selected == Some(row.id), avatar);
                            if tab.clicked() {
                                selection = Some(Some(row.id));
                            }
                            if menu::wants(app,&tab,chat.id,Some(row.id)) {
                                context = Some((tab.clone(),Some(row.id)));
                            }
                            if ui.is_rect_visible(tab.rect)
                                && !app.ayu.streamer_mode
                                && !row.deleted
                            {
                                app.request_avatar(row.id);
                            }
                        }
                        if (state.next.is_some() || state.error)
                            && state.pending.is_none()
                            && tab(
                                ui,
                                position,
                                if state.error {
                                    "Повторить"
                                } else {
                                    "Ещё"
                                },
                                false,
                                None,
                            )
                            .clicked()
                        {
                            load_more = true;
                        }
                    });
                });
            let shadow = egui::Stroke::new(1., color("shadowFg"));
            match position {
                Position::Top => ui
                    .painter()
                    .hline(bar.x_range(), bar.bottom() - 0.5, shadow),
                Position::Bottom => ui.painter().hline(bar.x_range(), bar.top() + 0.5, shadow),
                Position::Left => ui.painter().vline(bar.right() - 0.5, bar.y_range(), shadow),
            };
        });
    if let Some((response,sender))=context {
        menu::show(app,chat,&response,sender);
    }
    if move_panel {
        let key = settings_key(app.account.id, chat.id);
        let next = position.next();
        if next == Position::Top {
            app.settings.direct_tab_positions.remove(&key);
        } else {
            app.settings.direct_tab_positions.insert(key, next);
        }
        app.settings_save_after = Some(Instant::now() + Duration::from_millis(500));
        ui.ctx().request_repaint();
    }
    if let Some(selection) = selection {
        app.select_direct_topic(chat.id, selection);
    }
    if load_more {
        request(app, chat.id, app.direct_topics.next.clone());
    }
}

fn tab(
    ui: &mut egui::Ui,
    position: Position,
    title: &str,
    selected: bool,
    avatar: Option<(&RAyugramApp, &Source)>,
) -> egui::Response {
    let fg = color(if selected {
        "lightButtonFg"
    } else {
        "windowSubTextFg"
    });
    if position == Position::Left {
        let font = FontId::proportional(10.);
        let label = ui.painter().layout(title.to_owned(), font, fg, 54.);
        let label_height = label.size().y;
        let height = if avatar.is_some() {
            50. + (label_height - 13.).max(0.)
        } else {
            50.
        };
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(RAIL_WIDTH, height), Sense::click());
        if ui.is_rect_visible(rect) {
            let painter = ui.painter_at(rect);
            if response.is_pointer_button_down_on() {
                painter.rect_filled(rect, 0., color("windowBgOver"));
            }
            if let Some((app, source)) = avatar {
                let photo = Rect::from_center_size(
                    egui::pos2(rect.center().x, rect.top() + 22.),
                    Vec2::splat(28.),
                );
                paint_avatar(ui, app, source, photo);
            }
            let label_top = if avatar.is_some() {
                rect.top() + 40.
            } else {
                rect.center().y - label_height * 0.5
            };
            painter.galley(
                egui::pos2(rect.center().x - label.size().x * 0.5, label_top),
                label,
                fg,
            );
            if selected {
                let mark =
                    Rect::from_center_size(rect.left_center(), Vec2::new(8., rect.height() - 8.));
                painter.rect_filled(mark, 4., color("sliderBgActive"));
            }
        }
        return response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    let font = semibold(13.);
    let (label, width) = super::appearance::elided_text(ui, title, font.clone(), fg, 154.);
    let skip = if avatar.is_some() { 22. } else { 0. };
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width + 18. + skip, BAR_HEIGHT), Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    if response.is_pointer_button_down_on() {
        ui.painter().rect_filled(rect, 0., color("windowBgOver"));
    }
    if let Some((app, source)) = avatar {
        let photo =
            Rect::from_center_size(rect.left_center() + Vec2::new(18., 0.), Vec2::splat(18.));
        paint_avatar(ui, app, source, photo);
    }
    ui.painter().text(
        rect.left_center() + Vec2::new(9. + skip, 0.),
        Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );
    if selected {
        let bounds = Rect::from_min_max(
            rect.left_bottom() + Vec2::new(9., -3.),
            rect.right_bottom() - Vec2::new(9., 0.),
        );
        ui.painter().rect_filled(
            bounds,
            egui::CornerRadius {
                nw: 2,
                ne: 2,
                ..Default::default()
            },
            color("sliderBgActive"),
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(super) fn paint_avatar(ui: &mut egui::Ui, app: &RAyugramApp, source: &Source, rect: Rect) {
    super::widgets::avatar(
        ui,
        rect,
        app.avatar_for(source.id).filter(|_| !source.deleted),
        if source.deleted { "" } else { &source.title },
        source.id,
    );
    if source.deleted {
        macro_rules! mask {
            ($variant:literal) => {
                include_bytes!(concat!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/inaccessible_userpic", $variant, ".png"))
            };
        }
        let texture = assets::load_adaptive_mask(
            ui.ctx(),
            "direct-topic-deleted",
            [mask!(""), mask!("@2x"), mask!("@3x")],
        );
        assets::paint_icon(ui.painter(), &texture, rect, color("historyPeerUserpicFg"));
    }
}

pub fn waiting_for_recipient(ui: &mut egui::Ui, chat: i64) {
    egui::Panel::bottom(("direct-reply-prompt", chat))
        .exact_size(46.0)
        .frame(egui::Frame::new().fill(color("windowBg")))
        .show(ui, |ui| {
            ui.painter().text(
                ui.available_rect_before_wrap().center(),
                Align2::CENTER_CENTER,
                "Выберите сообщение для ответа.",
                FontId::proportional(13.),
                color("windowSubTextFg"),
            );
        });
}

#[test]
fn switching_direct_topics_keeps_each_draft_and_discards_the_previous_history() {
    let context = egui::Context::default();
    let mut app = RAyugramApp::isolated(&context);
    app.direct_topics.chat = Some(42);
    for id in [7, 8] {
        app.direct_topics.rows.push(Source {
            id,
            title: format!("Имя {id}"),
            peer: grammers_tl_types::types::InputPeerUser {user_id:id,access_hash:17}.into(),
            avatar_peer:None, deleted:false, pinned:false, top_message:10, unread:false,
            short_title:None, preview:String::new(), date:10,
        });
    }
    app.drafts.insert(42, "all".into());
    app.histories.entry(42).or_default();
    app.select_direct_topic(42, Some(9));
    assert!(app.histories.contains_key(&42));
    assert_eq!(app.direct_topics.selected, None);
    assert_eq!(app.drafts[&42], "all");

    app.select_direct_topic(42, Some(7));
    assert!(app.histories.get(&42).is_none());
    app.drafts.insert(42, "first".into());
    app.select_direct_topic(42, Some(8));
    app.drafts.insert(42, "second".into());
    app.select_direct_topic(42, Some(7));
    assert_eq!(app.drafts[&42], "first");
    app.select_direct_topic(42, None);
    assert_eq!(app.drafts[&42], "all");
    app.select_direct_topic(42, Some(8));
    assert_eq!(app.drafts[&42], "second");
}

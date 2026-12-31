use crate::ui::theme::color as palette_color;
use crate::ui::settings_storage::downloads::sidebar as downloads;
use std::collections::HashSet;

use chrono::Local;
use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Response, RichText, Sense, Stroke,
    Vec2,
};
use grammers_client::peer::Peer;

use crate::{
    app::RAyugramApp,
    media::stories::StoriesEntry,
    model::{Chat, ChatKind, initials},
    telegram::search::{ChatType, Request, Scope as SearchTab},
    ui::{paint_icon, theme::semibold},
};

use super::super::MainAction;
use super::ellipsize;

const SEARCH_ROW_HEIGHT: f32 = 56.0;
const MESSAGE_ROW_HEIGHT: f32 = 62.0;
const LOCAL_PEER_LIMIT: usize = 200;
const STORY_CELL_WIDTH: f32 = 62.0;
const STORY_STRIP_HEIGHT: f32 = 77.0;
const STORY_SMALL_PHOTO: f32 = 21.0;
const STORY_SMALL_STEP: f32 = 16.0;
const STORY_EXPAND_OFFSET: &str = "story-strip-expand-offset";
const STORY_FORWARD_SCROLL: &str = "story-strip-forward-scroll";

impl SearchTab {
    const ALL: [Self; 10] = [
        Self::Chats,
        Self::Channels,
        Self::Apps,
        Self::Posts,
        Self::Photos,
        Self::Videos,
        Self::Links,
        Self::Files,
        Self::Music,
        Self::Voice,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Chats => "Чаты",
            Self::Channels => "Каналы",
            Self::Apps => "Приложения",
            Self::Posts => "Посты",
            Self::Archive => "Архив",
            Self::Discussion { .. } => "Обсуждение",
            Self::Pinned => "Закреплённые сообщения",
            Self::Photos => "Фото",
            Self::Videos => "Видео",
            Self::Links => "Ссылки",
            Self::Files => "Файлы",
            Self::Music => "Музыка",
            Self::Voice => "Голосовые",
        }
    }
}

#[derive(Clone)]
struct SearchState {
    engaged: bool,
    tab: SearchTab,
    tabs: tabs::Strip,
    // A filename typed here must never become a Telegram search on a tab
    // change, account switch or after deleting the last file.
    downloads: Option<String>,
    owner: (i64,u64),
    expanded: bool,
    apps: apps::State,
    has_toggled: bool,
    confirm_clear: bool,
    hide_frequent: bool,
}

impl Default for SearchState {
    fn default() -> Self {
        Self {
            engaged: false,
            tab: SearchTab::Chats,
            tabs: tabs::Strip::default(),
            downloads: None,
            owner: (0,0),
            expanded: false,
            apps: apps::State::default(),
            has_toggled: false,
            confirm_clear: false,
            hide_frequent: false,
        }
    }
}

fn state_id() -> egui::Id {
    egui::Id::unique("dialogs-search-state")
}

fn input_id() -> egui::Id {
    egui::Id::unique("chat-search")
}

impl SearchState {
    fn field_id(&self)->egui::Id {
        if self.downloads.is_some() {
            input_id().with(("local-files",self.owner))
        }else{input_id()}
    }
}

fn reveal_id(app: &RAyugramApp) -> egui::Id {
    state_id().with(("reveal", app.account.id, app.auth_generation, app.active_filter_id))
}

pub(super) fn take_reveal(ui:&egui::Ui,app:&RAyugramApp)->Option<i64>{
    ui.data_mut(|d| d.remove_temp::<i64>(reveal_id(app)))
}

fn load_state(ctx: &egui::Context, app: &RAyugramApp) -> SearchState {
    let owner = (app.account.id, app.auth_generation);
    ctx.data(|data| data.get_temp::<SearchState>(state_id()))
        .filter(|state| state.owner == owner)
        .unwrap_or_else(|| SearchState {owner, ..Default::default()})
}

fn save_state(ctx: &egui::Context, state: &SearchState) {
    ctx.data_mut(|data| data.insert_temp(state_id(), state.clone()));
}

/// The left column and ComposeSearch share one request slot in this window.
/// An idle dialogs input must not cancel a search owned by the right column.
pub(super) fn embedded_active(app: &RAyugramApp) -> bool {
    app.chat_search_active
        && (app.channel_tools.discussion.is_some()
            || app.selected_chat.is_some_and(|chat| app.channel_tools.pins.active(chat)))
}

pub(super) fn search_field(ui: &mut egui::Ui, app: &mut RAyugramApp, show_menu: bool) -> bool {
    ui.spacing_mut().item_spacing.y = 0.0;
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 54.0), Sense::hover());
    if show_menu {
        let button = Rect::from_min_size(row.min + Vec2::splat(7.0), Vec2::splat(40.0));
        let response = ui.interact(
            button,
            ui.scope_id().with("dialogs-main-menu"),
            Sense::click(),
        );
        if response.is_pointer_button_down_on() {
            ui.painter()
                .circle_filled(button.center(), 20.0, palette_color("dialogsBgOver"));
        }
        paint_icon(
            ui.painter(),
            &app.assets.dialogs_menu,
            Rect::from_center_size(button.center(), Vec2::splat(32.0)),
            if response.hovered() {
                palette_color("menuIconFgOver")
            } else {
                palette_color("menuIconFg")
            },
        );
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            app.show_menu = !app.show_menu;
        }
    }
    let input = Rect::from_min_max(
        Pos2::new(
            row.left() + if show_menu { 54.0 } else { 11.0 },
            row.top() + 9.5,
        ),
        Pos2::new(row.right() - 11.0, row.top() + 44.5),
    );
    let engaged = search_input(ui, app, input);
    let embedded = embedded_active(app);
    if engaged {
        app.story_view.expanded = false;
        if embedded {
            app.chat_search_active = false;
            app.chat_search.clear();
            app.channel_tools.search = Default::default();
            app.set_global_search(None);
        }
    } else if !embedded {
        app.set_global_search(None);
    }
    if !engaged && !embedded && !ui.memory(|memory| memory.has_focus(input_id())) {
        collapsed_stories(ui, app, input);
    }
    engaged
}

#[path="search/results.rs"]
pub(in crate::ui::chats) mod results;

fn search_input(ui: &mut egui::Ui, app: &mut RAyugramApp, rect: Rect) -> bool {
    let previous = app.search.clone();
    let mut state = load_state(ui.ctx(), app);
    if state.downloads.is_some() && !downloads::allowed(app) {
        close_search(ui, app, &mut state);
    }
    let id=state.field_id();
    let focused=ui.memory(|memory|memory.has_focus(id));
    let has_search = !state.downloads.as_ref().unwrap_or(&app.search).is_empty();
    let active = focused || state.engaged || has_search;
    ui.painter().rect(
        rect,
        18.0,
        palette_color(if focused {"filterInputActiveBg"}else{"filterInputInactiveBg"}),
        if focused {
            Stroke::new(2.0, palette_color("windowBgRipple"))
        } else {
            Stroke::NONE
        },
        egui::StrokeKind::Inside,
    );
    let mut field_rect = rect;
    if !focused && !state.engaged && !has_search {
        field_rect.max.x -= collapsed_width(app);
        if app.passcode.enabled() && !app.story_view.expanded && !app.chat_search_active {
            let button=Rect::from_center_size(field_rect.right_center()-Vec2::new(18.,0.),Vec2::new(36.,38.));
            let response=ui.interact(button,id.with("dialogs-lock"),Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let icon=crate::ui::appearance::source_texture(ui,include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_lock_off@2x.png"));
            paint_icon(ui.painter(),&icon,Rect::from_center_size(button.center(),icon.size_vec2()*0.5),
                palette_color(if response.hovered(){"dialogsMenuIconFgOver"}else{"dialogsMenuIconFg"}));
            field_rect.max.x=button.left();
            if response.clicked() && app.passcode.lock_now(){ui.ctx().request_repaint();}
        }
    }
    let text_rect = Rect::from_min_max(
        rect.min + Vec2::new(if active { 12.0 } else { 17.0 }, -2.0),
        Pos2::new(
            field_rect.right() - if active { 35.0 } else { 12.0 },
            rect.bottom() - 2.,
        ),
    );
    let field = ui.interact(
        field_rect,
        ui.scope_id().with("search-field-background"),
        Sense::click(),
    );
    if field.clicked() {
        ui.memory_mut(|m| m.request_focus(id));
        state.engaged = true;
    }
    if state.downloads.is_none() && focused && state.tab==SearchTab::Apps && !has_search && !state.apps.about {
        apps::capture(ui,&mut state.apps);
    }
    if state.downloads.is_none() && focused && state.tab==SearchTab::Chats && has_search {
        results::capture(ui,id);
    }
    let response = ui.place(
        text_rect,
        egui::TextEdit::singleline(state.downloads.as_mut().unwrap_or(&mut app.search))
            .id(id)
            .frame(egui::Frame::NONE)
            .align(Align2::LEFT_CENTER)
            .hint_text(
                RichText::new("Поиск")
                    .color(if focused {
                        palette_color("placeholderFgActive")
                    } else {
                        palette_color("placeholderFg")
                    })
                    .size(13.0),
            )
            .desired_width(text_rect.width())
            .min_size(Vec2::new(0.0, text_rect.height()))
            .margin(egui::Margin::ZERO),
    );
    if response.has_focus() || response.clicked() {
        state.engaged = true;
    }
    // Moving focus to the clear confirmation, its Cancel button or a
    // context menu must not close the underlying suggestions.
    if state.engaged && !state.confirm_clear && !state.apps.about && state.downloads.as_ref().unwrap_or(&app.search).is_empty()
        && !egui::Popup::is_any_open(ui.ctx())
        && ui.memory(|m| m.top_modal_layer().is_none())
        && ui.input(|i| i.pointer.any_pressed()
            && i.pointer.interact_pos().is_some_and(|p| !ui.max_rect().contains(p)))
    {
        close_search(ui, app, &mut state);
    }
    if state.engaged
        && !state.confirm_clear && !state.apps.about
        && !app.extras.keyboard.popup
        && !egui::Popup::is_any_open(ui.ctx())
        && ui.memory(|memory| memory.top_modal_layer().is_none())
        && ui.input(|input| input.key_pressed(egui::Key::Escape))
    {
        close_search(ui, app, &mut state);
        ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    }
    if active {
        let rect = Rect::from_min_max(Pos2::new(rect.right() - 35.0, rect.top()), rect.max);
        let response = ui.interact(
            rect,
            ui.scope_id().with("dialogs-search-clear"),
            Sense::click(),
        );
        let stroke = Stroke::new(1.5, palette_color(if response.hovered() {
            "dialogsMenuIconFgOver"
        } else {
            "dialogsMenuIconFg"
        }));
        for dx in [-5.,5.] {
            let offset = Vec2::new(dx,5.);
            ui.painter().line_segment([rect.center()-offset, rect.center()+offset],stroke);
        }
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            if (state.downloads.is_some() || state.tab != SearchTab::Chats) && has_search {
                state.downloads.as_mut().unwrap_or(&mut app.search).clear();
                ui.memory_mut(|memory| memory.request_focus(id));
            }else{
                close_search(ui, app, &mut state);
            }
        }
    }
    if app.search != previous {
        app.filter_dirty = true;
    }
    state.engaged |= !app.search.is_empty();
    save_state(ui.ctx(), &state);
    state.engaged
}

fn story_sources(app: &RAyugramApp) -> impl Iterator<Item = &StoriesEntry> + Clone {
    app.stories.iter().filter(|entry| {
        entry.in_strip && entry.hidden == app.show_archive && entry.counts().total > 0
    })
}

fn collapsed_sources(app: &RAyugramApp) -> impl Iterator<Item = &StoriesEntry> {
    let sources = story_sources(app);
    let self_first = sources.clone().next().is_some_and(|entry| entry.is_self);
    let skip = usize::from(self_first && sources.clone().nth(1).is_some());
    sources.skip(skip).take(3)
}

pub(super) fn sync_story_source(ui: &egui::Ui, app: &mut RAyugramApp) {
    let id = egui::Id::unique(("story-strip-source",ui.ctx().viewport_id()));
    let switched = ui.data_mut(|data| {
        let previous = data.get_temp::<bool>(id);
        data.insert_temp(id, app.show_archive);
        previous.is_some_and(|previous| previous != app.show_archive)
    });
    if switched {
        app.story_view.expanded = false;
    }
}

pub(super) fn collapsed_width(app: &RAyugramApp) -> f32 {
    if app.ayu.disable_stories || app.ayu.streamer_mode || app.story_view.expanded {
        return 0.0;
    }
    let count = collapsed_sources(app).count();
    if count == 0 {
        0.0
    } else {
        16.0 + STORY_SMALL_PHOTO + STORY_SMALL_STEP * (count - 1) as f32
    }
}

pub(super) fn collapsed_stories(ui: &mut egui::Ui, app: &mut RAyugramApp, input: Rect) {
    let width = collapsed_width(app);
    if width == 0.0 {
        return;
    }
    let shown = collapsed_sources(app).collect::<Vec<_>>();
    let label = app.show_archive.then(|| {
        let count = story_sources(app).count();
        let noun = match (count % 10, count % 100) {
            (_, 11..=14) => "историй",
            (1, _) => "история",
            (2..=4, _) => "истории",
            _ => "историй",
        };
        ui.painter().layout_no_wrap(
            format!("{count} {noun}"),
            semibold(14.0),
            palette_color("dialogsNameFg"),
        )
    });
    let start = if label.is_some() {
        input.left()
    } else {
        input.right() - width
    };
    let target = Rect::from_min_max(
        Pos2::new(start, input.top()),
        Pos2::new(
            (start + width + label.as_ref().map_or(0.0, |text| text.size().x + 4.0))
                .min(input.right()),
            input.bottom(),
        ),
    );
    let left = start + 8.0;
    for (index, entry) in shown.into_iter().enumerate().rev() {
        let center = Pos2::new(
            left + STORY_SMALL_PHOTO / 2.0 + index as f32 * STORY_SMALL_STEP,
            input.center().y,
        );
        let status = entry.counts();
        let mut avatar_ui = ui.new_child(egui::UiBuilder::new().max_rect(input));
        avatar_ui.shrink_clip_rect(input);
        let rounding = avatar_rounding(app.ayu.avatar_corners, STORY_SMALL_PHOTO);
        let photo = Rect::from_center_size(center, Vec2::splat(STORY_SMALL_PHOTO));
        avatar_ui.painter().rect_filled(
            photo.expand(1.5),
            rounding + 1.5,
            palette_color("filterInputInactiveBg"),
        );
        if status.unread > 0 || status.live {
            paint_story_outline(
                avatar_ui.painter(),
                photo.expand(2.25),
                rounding + 2.25,
                crate::media::stories::StoryCounts {
                    total: 1,
                    unread: 1,
                    live: status.live,
                },
                false,
                true,
            );
        } else {
            avatar_ui.multiply_opacity(0.6);
        }
        paint_story_avatar(&avatar_ui, app, entry, photo);
    }
    if let Some(label) = label {
        let top = input.center().y - label.size().y / 2.0;
        ui.painter().with_clip_rect(input).galley(
            Pos2::new(start + width, top),
            label,
            palette_color("dialogsNameFg"),
        );
    }
    if ui
        .interact(target, egui::Id::unique("stories-toggle"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        app.story_view.expanded = true;
        ui.data_mut(|data| data.remove::<f32>(egui::Id::unique(STORY_EXPAND_OFFSET)));
    }
}

pub(super) fn expanded_stories(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    if !app.story_view.expanded || app.ayu.disable_stories || app.ayu.streamer_mode {
        return;
    }
    let count = story_sources(app).count();
    if count == 0 {
        app.story_view.expanded = false;
        return;
    }
    let width = ui.available_width();
    let extra = (width - 4.0 - STORY_CELL_WIDTH * count as f32).max(0.0);
    let edge = (extra / (count + 1) as f32).floor();
    let between = if count > 1 {
        ((extra - 2.0 * edge) / (count - 1) as f32).floor()
    } else {
        0.0
    };
    let overflow = extra == 0.0 && 4.0 + STORY_CELL_WIDTH * count as f32 > width;
    let mut clicked = None;
    let mut action = None;
    let previous_axis = ui.style().always_scroll_the_only_direction;
    ui.style_mut().always_scroll_the_only_direction = true;
    let scroll = egui::ScrollArea::horizontal()
        .id_salt(("expanded-story-strip", app.show_archive))
        .auto_shrink([false, false])
        .max_height(STORY_STRIP_HEIGHT)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .scroll_source(if overflow {
            egui::scroll_area::ScrollSource::ALL
        } else {
            egui::scroll_area::ScrollSource::NONE
        })
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.horizontal(|ui| {
                ui.add_space(4.0 + edge);
                for (index, entry) in story_sources(app).enumerate() {
                    if index > 0 {
                        ui.add_space(between);
                    }
                    let (rect, _) = ui.allocate_exact_size(
                        Vec2::new(STORY_CELL_WIDTH, STORY_STRIP_HEIGHT),
                        Sense::hover(),
                    );
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    let response = ui.interact(
                        rect,
                        egui::Id::unique(("expanded-story", entry.chat_id)),
                        Sense::click(),
                    );
                    let center = rect.min + Vec2::new(31.0, 30.0);
                    let photo = Rect::from_center_size(center, Vec2::splat(42.));
                    let rounding = avatar_rounding(app.ayu.avatar_corners, 42.);
                    let status = entry.counts();
                    paint_story_outline(
                        ui.painter(),
                        photo.expand(2.),
                        rounding + 2.,
                        status,
                        false,
                        false,
                    );
                    paint_story_avatar(ui, app, entry, photo);
                    let font = FontId::proportional(11.0);
                    let color = palette_color(if status.unread > 0 || entry.is_self {
                        "dialogsNameFg"
                    } else {
                        "windowSubTextFg"
                    });
                    let space = ui
                        .painter()
                        .layout_no_wrap(" ".into(), font.clone(), color)
                        .size()
                        .x;
                    let width = STORY_CELL_WIDTH - 2.0 * space;
                    let name = ellipsize(ui, story_name(ui, entry, width), font.clone(), width);
                    ui.painter().text(
                        Pos2::new(center.x, rect.top() + 56.),
                        Align2::CENTER_TOP,
                        name,
                        font,
                        color,
                    );
                    if let Some(choice) = crate::ui::stories::source_menu::show(&response, app, entry) {
                        action = Some((entry.chat_id, choice));
                    }
                    if response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        clicked = Some(entry.chat_id);
                    }
                }
                ui.add_space(edge);
            });
        });
    ui.style_mut().always_scroll_the_only_direction = previous_axis;
    if !overflow && ui.rect_contains_pointer(scroll.inner_rect) {
        let delta = ui.input(|input| input.smooth_scroll_delta());
        if delta.y != 0.0 && delta.y.abs() > delta.x.abs() {
            ui.data_mut(|data| data.insert_temp(egui::Id::unique(STORY_FORWARD_SCROLL), delta.y));
        }
    }
    if let Some((peer, choice)) = action {
        crate::ui::stories::source_menu::perform(app, peer, choice);
    } else if let Some(id) = clicked {
        crate::ui::stories::open_from_strip(app, id);
    }
}

fn story_name<'a>(ui: &egui::Ui, entry: &'a StoriesEntry, width: f32) -> &'a str {
    const MY_STORY: &str = "Моя история";
    if entry.is_self
        && ui
            .painter()
            .layout_no_wrap(MY_STORY.into(), FontId::proportional(11.0), Color32::WHITE)
            .size()
            .x
            <= width
    {
        return MY_STORY;
    }
    if let Peer::User(user) = &entry.peer
        && let Some(name) = user.first_name().filter(|name| !name.is_empty())
    {
        return name;
    }
    &entry.title
}

fn paint_story_avatar(ui: &egui::Ui, app: &RAyugramApp, entry: &StoriesEntry, photo: Rect) {
    app.request_avatar(entry.chat_id);
    if let Some(texture) = app.avatars.get(&entry.chat_id) {
        paint_icon(ui.painter(), texture, photo, Color32::WHITE);
    } else if let Some(texture) =
        crate::ui::cached_fallback_texture(ui.ctx(), entry.chat_id, app.ayu.avatar_corners)
    {
        paint_icon(ui.painter(), &texture, photo, Color32::WHITE);
        crate::ui::avatar::paint_letter(ui.painter(), photo, &entry.title, Color32::WHITE);
    }
}

pub(super) fn sync_story_scroll(
    ui: &egui::Ui,
    app: &mut RAyugramApp,
    list: &egui::scroll_area::ScrollAreaOutput<()>,
) {
    let forward =
        ui.data_mut(|data| data.remove_temp::<f32>(egui::Id::unique(STORY_FORWARD_SCROLL)));
    if !app.story_view.expanded {
        return;
    }
    let offset = list.state.clamped_offset().y;
    if let Some(delta) = forward {
        let next = (offset - delta).clamp(
            0.0,
            (list.content_size.y - list.inner_rect.height()).max(0.0),
        );
        if (next - offset).abs() > 0.01 {
            ui.data_mut(|data| data.insert_temp(list.id.with("bar-offset"), next));
            ui.ctx().request_repaint();
        }
    }
    let id = egui::Id::unique(STORY_EXPAND_OFFSET);
    let expanded_at = ui.data_mut(|data| *data.get_temp_mut_or_insert_with(id, || offset));
    if offset > expanded_at + crate::ui::style::metrics::DIALOG_ROW_HEIGHT {
        app.story_view.expanded = false;
    }
}

#[cfg(test)]
#[tokio::test]
async fn story_strip_variants_are_exclusive_and_search_reclaims_the_input() {
    use crate::media::stories::test_source;
    let context = egui::Context::default();
    let mut app = RAyugramApp::isolated(&context);
    let pool = grammers_mtsender::SenderPool::new(
        std::sync::Arc::new(grammers_session::storages::MemorySession::default()),
        1,
    );
    let client = grammers_client::Client::new(pool.handle);
    let mut own = test_source(&client, 987, false, 0, &[3]);
    own.is_self = true;
    app.stories.push(own);
    app.stories.push(test_source(&client, 123, false, 1, &[1]));
    app.stories.push(test_source(&client, 456, true, 0, &[4]));
    assert_eq!(
        collapsed_sources(&app)
            .map(|entry| entry.chat_id)
            .collect::<Vec<_>>(),
        [123]
    );
    assert_eq!(collapsed_width(&app), 37.0);
    app.story_view.expanded = true;
    assert_eq!(collapsed_width(&app), 0.0);
    let mut output = context.run_ui(egui::RawInput::default(), |ui| {
        assert!(!search_field(ui, &mut app, false));
        expanded_stories(ui, &mut app);
        assert!(
            context
                .read_response(egui::Id::unique(("expanded-story", 987_i64)))
                .is_some()
        );
    });
    output.textures_delta.clear();
    assert!(
        context
            .read_response(egui::Id::unique("stories-toggle"))
            .is_none()
    );
    context.memory_mut(|memory| memory.request_focus(input_id()));
    let mut output = context.run_ui(egui::RawInput::default(), |ui| {
        assert!(search_field(ui, &mut app, false));
    });
    output.textures_delta.clear();
    assert!(!app.story_view.expanded);
    app.show_archive = true;
    assert_eq!(
        collapsed_sources(&app)
            .map(|entry| entry.chat_id)
            .collect::<Vec<_>>(),
        [456]
    );
}

pub(super) fn avatar_rounding(corners: i32, size: f32) -> f32 {
    use crate::ayu::userpic::{AvatarCorners, DEFAULT_AVATAR_CORNERS};
    AvatarCorners::new(corners, DEFAULT_AVATAR_CORNERS)
        .map_or(size / 2.0, |shape| shape.radius(f64::from(size)) as f32)
}

/// Port of Ui::PaintOutlineSegments. Circle sections start at twelve o'clock
/// counterclockwise. Ayu uses one continuous contour for noncircular userpics.
pub(crate) fn paint_story_outline(
    painter: &egui::Painter,
    rect: Rect,
    rounding: f32,
    status: crate::media::stories::StoryCounts,
    selected: bool,
    small: bool,
) {
    use std::f32::consts::{FRAC_PI_2, TAU};
    let mut count = status.total.min(50);
    if count == 0 {
        return;
    }
    let radius = rect.width() / 2.0;
    let rounded = rounding < radius - 0.01;
    if status.live || rounded {
        count = 1;
    }
    let unread = status.unread.min(count);
    let gap = if count == 1 {
        0.0
    } else {
        10_f32.to_radians().min(TAU / (count as f32 * 1.1))
    };
    for index in 0..count {
        let active = status.live || index < unread;
        let width = if small {
            1.5
        } else if active {
            2.0
        } else {
            1.0
        };
        let solid = if status.live {
            Some(palette_color("attentionButtonFg"))
        } else if selected {
            Some(palette_color("dialogsUnreadBgMutedActive"))
        } else if !active {
            Some(palette_color("dialogsUnreadBgMuted"))
        } else {
            None
        };
        let color = move |pos: Pos2| {
            solid.unwrap_or_else(|| {
                let t = (0.5
                    + (pos.y - rect.center().y - pos.x + rect.center().x) / (2.0 * rect.width()))
                .clamp(0.0, 1.0);
                palette_color("groupCallLive1").lerp_to_gamma(palette_color("groupCallMuted1"), t)
            })
        };
        let points: Vec<_> = if rounded {
            let mut path = Vec::new();
            egui::epaint::tessellator::path::rounded_rectangle(
                &mut path,
                egui::epaint::RoundedRect::new(
                    rect,
                    egui::epaint::CornerRadiusF32::same(rounding.max(0.0)),
                ),
            );
            path
        } else {
            let arc = TAU / count as f32;
            let steps = (64_usize.div_ceil(count)).max(2);
            // A closed path already joins the last vertex to the first. A second
            // point at 2π makes an almost-zero edge and sends the miter off the ring.
            (0..steps + usize::from(count > 1))
                .map(|step| {
                    let angle = -FRAC_PI_2
                        - arc * index as f32
                        - gap / 2.0
                        - (arc - gap) * step as f32 / steps as f32;
                    rect.center() + Vec2::angled(angle) * radius
                })
                .collect()
        };
        let stroke = egui::epaint::PathStroke::new_uv(width, move |_, pos| color(pos));
        if count == 1 {
            painter.add(egui::Shape::closed_line(points, stroke));
        } else {
            for endpoint in [points[0], *points.last().unwrap()] {
                painter.circle_filled(endpoint, width / 2.0, color(endpoint));
            }
            painter.add(egui::Shape::line(points, stroke));
        }
    }
}

#[test]
fn story_ring_tessellation_stays_inside_the_avatar_margin() {
    use crate::media::stories::StoryCounts;
    let ctx = egui::Context::default();
    let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| {
        for (center, diameter) in [
            (egui::pos2(106.0, 667.0), 46.),
            (egui::pos2(36.25, 36.75), 46.),
        ] {
            let rect = Rect::from_center_size(center, Vec2::splat(diameter));
            for rounding in [0., 13.8, diameter / 2.] {
                paint_story_outline(
                    ui.painter(),
                    rect,
                    rounding,
                    StoryCounts {
                        total: 1,
                        unread: 1,
                        live: false,
                    },
                    false,
                    false,
                );
            }
        }
    });
    frame.textures_delta.clear();
    let primitives = ctx.tessellate(frame.shapes, frame.pixels_per_point);
    let mut checked = 0;
    for primitive in primitives {
        if let egui::epaint::Primitive::Mesh(mesh) = primitive.primitive {
            for vertex in mesh.vertices {
                let fits = [egui::pos2(106.0, 667.0), egui::pos2(36.25, 36.75)]
                    .iter()
                    .any(|&center| {
                        Rect::from_center_size(center, Vec2::splat(51.)).contains(vertex.pos)
                    });
                assert!(
                    fits,
                    "story ring vertex escaped its avatar: {:?}",
                    vertex.pos
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 100);
}
pub(super) fn search_results(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    action: &mut Vec<MainAction>,
) {
    let mut state = load_state(ui.ctx(), app);
    let mut selected = None;
    let mut selected_message = None;
    let mut load_more = None;
    let was_local=state.downloads.is_some();
    if was_local || state.tab!=SearchTab::Chats || app.search.trim().is_empty() {
        search_tabs(ui, &mut state, downloads::available(app) || (was_local && downloads::allowed(app)));
    }
    if let Some(query)=state.downloads.as_mut(){
        if !was_local {
            *query=std::mem::take(&mut app.search);
            app.filter_dirty |= !query.is_empty();
        }
        app.set_global_search(None);
        if !downloads::allowed(app) || downloads::list(ui,app,query) {
            close_search(ui,app,&mut state);
        }
        save_state(ui.ctx(),&state);
        return;
    }
    if was_local {downloads::reset_selection(app);}
    let query = app.search.trim().to_owned();
    let unified = state.tab == SearchTab::Chats && !query.is_empty();
    let suggestions = state.tab == SearchTab::Chats && query.is_empty();
    if suggestions {
        app.load_recents();
    }
    let post_intro = state.tab == SearchTab::Posts && query.is_empty();
    let filter=if unified {results::Filter::current(app)}else{results::Filter::default()};
    app.set_global_search((!suggestions && !post_intro).then(|| Request {
        scope: state.tab,
        query: query.clone(),
        chat: None,
        chat_type: filter.chats,
        include_archived: filter.archive,
        saved_tag: None,
    }));
    if unified {
        if let Some(id) = results::show(ui,app,action,input_id(),|_,_|true) {
            reveal(ui,app,&mut state,id);
        }
        save_state(ui.ctx(), &state);
        return;
    }
    let available_height = ui.available_height().max(100.0);
    let output =
        crate::ui::scroll::vertical(ui, ("dialogs-search-results", state.tab, &query), false)
            .max_height(available_height)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if suggestions {
                    recent_chats(ui, app, &mut state, &mut selected, available_height);
                } else if post_intro {
                    empty_result(ui, "Введите запрос для поиска публичных постов");
                } else {
                    let remote = &app.global_search;
                    let page = &remote.page;
                    let now = Local::now();
                    let mut shown = HashSet::new();
                    let catalog=state.tab==SearchTab::Apps && query.is_empty();
                    if catalog {
                        apps::show(ui, app, &mut state.apps, &mut selected, &mut shown);
                    } else if state.tab == SearchTab::Channels {
                        let local = matching_chats(app, &query, state.tab == SearchTab::Channels);
                        if !local.is_empty() || !page.my_chats.is_empty() {
                            section_header(ui, "Мои каналы", None);
                            for chat in local {
                                shown.insert(chat.id);
                                if let Some(choice)=search_chat_row(ui, app, chat, now) {
                                    selected = Some(choice);
                                }
                            }
                            show_peer_results(
                                ui,
                                app,
                                &page.my_chats,
                                now,
                                &mut shown,
                                &mut selected,
                            );
                        }
                    } else if !page.my_chats.is_empty() {
                        section_header(ui, "Мои приложения", None);
                        show_peer_results(ui, app, &page.my_chats, now, &mut shown, &mut selected);
                    }
                    if !catalog && !(app.ayu.hide_similar_channels && state.tab==SearchTab::Channels && query.is_empty())
                        && page.found_chats.iter().any(|id| !shown.contains(id)) {
                        section_header(
                            ui,
                            match state.tab {
                                SearchTab::Channels if query.is_empty() => "Рекомендованные каналы",
                                _ => "Результаты общего поиска",
                            },
                            None,
                        );
                        show_peer_results(
                            ui,
                            app,
                            &page.found_chats,
                            now,
                            &mut shown,
                            &mut selected,
                        );
                    }
                    if !page.messages.is_empty() {
                        section_header(
                            ui,
                            if state.tab == SearchTab::Posts {
                                "Публичные посты"
                            } else {
                                "Сообщения"
                            },
                            None,
                        );
                        for hit in &page.messages {
                            let resolved = page
                                .peers
                                .get(&hit.chat_id)
                                .map(|peer| peer_chat(app, peer, search_peer_title(peer)));
                            if let Some(chat) = find_chat(app, hit.chat_id).or(resolved.as_ref())
                                && super::message_row(ui, app, chat, hit).clicked()
                            {
                                selected_message = Some((chat.id, hit.id));
                            }
                        }
                    }
                    if remote.pending.is_some() {
                        ui.vertical_centered(|ui| {
                            ui.add_space(12.0);
                            ui.spinner();
                        });
                    } else if let Some(notice) = &page.notice {
                        empty_result(ui, notice);
                    } else if let Some(error) = &remote.error {
                        empty_result(ui, error);
                        ui.vertical_centered(|ui| {
                            if ui.button("Повторить").clicked() {
                                load_more = Some(page.next.is_some());
                            }
                        });
                    } else if page.next.is_some() {
                        let (end, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 1.0),
                            Sense::hover(),
                        );
                        if end.top() <= ui.clip_rect().bottom() + MESSAGE_ROW_HEIGHT * 2.0 {
                            load_more = Some(true);
                        }
                    } else if shown.is_empty() && page.messages.is_empty() {
                        suggestions::empty_art(ui, true, available_height, "Ничего не найдено");
                    }
                }
            });
    crate::ui::scroll::overlay(ui, &output, crate::ui::scroll::Kind::Dialogs);
    if let Some(more) = load_more {
        app.load_global_search(more);
    }
    if state.apps.about {
        apps::about(ui, app, &mut state.apps);
    }
    if state.confirm_clear {
        clear_confirmation(ui, app, &mut state);
    }
    if let Some((chat_id, message_id)) = selected_message {
        if !query.is_empty() {
            app.remember_recent(chat_id);
        }
        action.push(MainAction::OpenMessage(chat_id, message_id));
    } else if let Some(choice) = selected {
        match choice {
            Suggestion::Result(chat_id) => {
                if query.is_empty(){
                    reveal(ui,app,&mut state,chat_id);
                }else{
                    app.remember_recent(chat_id);
                }
                action.push(MainAction::Select(chat_id));
            }
            Suggestion::Recent(chat_id) => {
                app.remember_recent(chat_id);
                reveal(ui, app, &mut state, chat_id);
                action.push(MainAction::Select(chat_id));
            }
            Suggestion::Window(chat_id) => {
                app.ensure_discovery_chat(chat_id);
                close_search(ui, app, &mut state);
                app.open_peer_window(chat_id);
            }
            Suggestion::Info(chat_id) => {
                app.ensure_discovery_chat(chat_id);
                crate::ui::peer_info::open(app,chat_id);
            }
            Suggestion::Folder(id,choice) => crate::ui::settings_folders::menu::apply(app,id,choice),
            Suggestion::RemoveRecent(id) => app.forget_recent(Some(id)),
            Suggestion::RemoveApp(id) => apps::remove(app,id),
            Suggestion::RemoveFrequent(id) => suggestions::remove_frequent(app,Some(id)),
            Suggestion::Clear { frequent } => {
                state.confirm_clear = true;
                state.hide_frequent = frequent;
            }
            Suggestion::Top(chat_id) => {
                app.ensure_discovery_chat(chat_id);
                reveal(ui, app, &mut state, chat_id);
                action.push(MainAction::Select(chat_id));
            }
            Suggestion::App(chat_id, title) => {
                app.ensure_discovery_chat(chat_id);
                action.push(MainAction::OpenMiniApp(chat_id,title));
            }
        }
    }
    save_state(ui.ctx(), &state);
}

fn reveal(ui:&egui::Ui, app:&mut RAyugramApp, state:&mut SearchState, chat_id:i64) {
    ui.data_mut(|d| d.insert_temp(reveal_id(app), chat_id));
    close_search(ui, app, state);
}

pub(super) fn dismiss(ui:&egui::Ui,app:&mut RAyugramApp) {
    let mut state=load_state(ui.ctx(),app);
    close_search(ui,app,&mut state);
    save_state(ui.ctx(),&state);
}

fn close_search(ui: &egui::Ui, app: &mut RAyugramApp, state: &mut SearchState) {
    if state.downloads.is_some(){ downloads::reset_selection(app); }
    app.filter_dirty |= !app.search.is_empty();
    app.search.clear();
    app.set_global_search(None);
    ui.memory_mut(|memory| memory.surrender_focus(state.field_id()));
    *state = SearchState { owner: state.owner, ..Default::default() };
}

fn search_peer_title(peer: &Peer) -> String {
    match peer {
        Peer::User(user) if user.is_self() => "Избранное".to_owned(),
        Peer::User(user) => user.full_name(),
        _ => peer.name().unwrap_or_default().to_owned(),
    }
}

fn show_peer_results(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    ids: &[i64],
    now: chrono::DateTime<Local>,
    shown: &mut HashSet<i64>,
    selected: &mut Option<Suggestion>,
) {
    for &id in ids {
        if shown.insert(id)
            && let Some(peer) = app.global_search.page.peers.get(&id)
        {
            let chat = peer_chat(app, peer, search_peer_title(peer));
            let chat = find_chat(app, id).unwrap_or(&chat);
            if let Some(choice)=search_chat_row(ui, app, chat, now) {
                *selected = Some(choice);
            }
        }
    }
}

#[path = "search/tabs.rs"]
mod tabs;
use tabs::search_tabs;

fn peer_chat(_app: &RAyugramApp, peer: &Peer, title: String) -> Chat {
    crate::telegram::discovery_chat(peer, title)
}

#[path = "search/apps.rs"]
mod apps;
pub(in crate::ui::chats) use apps::example_row;
#[path = "search/suggestions.rs"]
mod suggestions;
#[cfg(test)]
#[path="search/tests.rs"]
mod tests;
use suggestions::{Suggestion, clear_confirmation, recent_chats};

fn section_header(ui: &mut egui::Ui, title: &str, link: Option<&str>) -> (Rect, Response) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, 0.0, palette_color("searchedBarBg"));
    ui.painter().text(
        rect.min + Vec2::new(14.0, 5.0),
        Align2::LEFT_TOP,
        title,
        FontId::proportional(13.0),
        palette_color("searchedBarFg"),
    );
    let response = if let Some(link) = link {
        let galley = ui.painter().layout_no_wrap(
            link.to_owned(),
            FontId::proportional(13.0),
            palette_color("searchedBarFg"),
        );
        let link_rect = Rect::from_min_size(
            Pos2::new(rect.right() - 14.0 - galley.size().x, rect.top() + 5.0),
            galley.size(),
        );
        let response = ui.interact(
            link_rect,
            ui.scope_id().with(("search-header-link", title)),
            Sense::click(),
        );
        if response.hovered() || response.is_pointer_button_down_on() {
            ui.painter().hline(
                link_rect.x_range(),
                link_rect.bottom() - 2.0,
                Stroke::new(1.0, palette_color("searchedBarFg")),
            );
        }
        ui.painter()
            .galley(link_rect.min, galley, palette_color("searchedBarFg"));
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        ui.interact(
            rect,
            ui.scope_id().with(("search-header", title)),
            Sense::hover(),
        )
    };
    (rect, response)
}

fn chat_type_label(chat_type: ChatType) -> &'static str {
    match chat_type {
        ChatType::All => "Все чаты",
        ChatType::Private => "Личные чаты",
        ChatType::Groups => "Группы",
        ChatType::Channels => "Каналы",
    }
}

pub(in crate::ui) fn author_candidates(app:&RAyugramApp,query:&str)->Vec<(i64,String)>{
    let terms=query_terms(query.trim_start_matches('@'));
    if terms.is_empty(){return Vec::new();}
    let mut seen=HashSet::new();
    app.chats.iter().chain(&app.archived_chats)
        .filter(|chat|chat.id>0 && seen.insert(chat.id) && chat_matches(chat,&terms))
        .map(|chat|(chat.id,chat.title.clone())).collect()
}

fn matching_chats<'a>(app: &'a RAyugramApp, query: &str, channels_only: bool) -> Vec<&'a Chat> {
    let terms = query_terms(query);
    let mut seen = HashSet::new();
    app.chats
        .iter()
        .chain(&app.archived_chats)
        .filter(|chat| seen.insert(chat.id))
        .filter(|chat| !channels_only || chat.broadcast)
        .filter(|chat| chat_matches(chat, &terms))
        .take(LOCAL_PEER_LIMIT)
        .collect()
}

fn query_terms(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

fn chat_matches(chat: &Chat, terms: &[String]) -> bool {
    if terms.is_empty() {
        return true;
    }
    let title = chat.title.to_lowercase();
    let words = title.split_whitespace().collect::<Vec<_>>();
    let username = chat.username.as_deref().unwrap_or_default().to_lowercase();
    terms
        .iter()
        .all(|term| words.iter().any(|word| word.starts_with(term)) || username.starts_with(term))
}

fn find_chat(app: &RAyugramApp, id: i64) -> Option<&Chat> {
    app.chats
        .iter()
        .chain(&app.archived_chats)
        .find(|chat| chat.id == id)
}

fn search_chat_row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    now: chrono::DateTime<Local>,
) -> Option<Suggestion> {
    if app.search.trim().is_empty() {
        return suggestions::recent_row(ui,app,chat,false).map(|choice| match choice {
            Suggestion::Recent(id)=>Suggestion::Result(id),
            other => other,
        });
    }
    let icons=super::row_icons(ui.ctx());
    let (response,_,_) = super::paint_dialog_inner(ui, app, chat, now, &icons, false, |_| None,
        Some(app.search.trim().trim_start_matches('@')), None);
    if ui.is_rect_visible(response.rect) {
        app.request_avatar(chat.id);
    }
    response.clicked().then_some(Suggestion::Result(chat.id))
}

fn handle_parts<'a>(username: &'a str, query: &str) -> (&'a str, &'a str) {
    if let Some(first)=username.get(..query.len()) && first.eq_ignore_ascii_case(query) {
        (first,&username[query.len()..])
    }else{
        (username,"")
    }
}

pub(super) fn paint_handle(ui: &egui::Ui, rect: Rect, chat: &Chat, query: &str, selected:bool,hidden:bool) {
    let (first, second) = if hidden {
        ("…".to_string(),"")
    }else if let Some(name) = chat.username.as_deref().filter(|name| !name.is_empty()) {
        let (first,second) = handle_parts(name,query);
        (format!("@{first}"),second)
    }else{
        (format!("ID: {}",chat.id.unsigned_abs()),"")
    };
    let mut left = rect.left()+super::DIALOG_NAME_LEFT;
    let font = FontId::proportional(13.);
    for (part,role) in [(first.as_str(),"dialogsTextFgService"),(second,"dialogsTextFg")] {
        let max = rect.right()-super::DIALOG_PADDING_RIGHT-left;
        if max<=0. {break;}
        if part.is_empty(){continue;}
        let shown=ellipsize(ui,part,font.clone(),max);
        let shortened=part!=shown;
        let color=palette_color(if selected {"dialogsTextFgActive"}else{role});
        let r=ui.painter().text(Pos2::new(left,rect.top()+super::DIALOG_TEXT_TOP),Align2::LEFT_TOP,
            shown,font.clone(),color);
        if shortened {break;}
        left=r.right();
    }
}

#[test]
fn global_username_marks_only_the_matching_prefix(){
    assert_eq!(handle_parts("TestABot","testa"),("TestA","Bot"));
    assert_eq!(handle_parts("learngerm","Testa"),("learngerm",""));
    assert_eq!(handle_parts("ч","а"),("ч",""));
    assert_eq!(handle_parts("ч","t"),("ч",""));
}

pub(in crate::ui) fn paint_search_avatar(ui: &egui::Ui, app: &RAyugramApp, chat: &Chat, center: Pos2, size: f32) {
    let rect = Rect::from_center_size(center, Vec2::splat(size));
    if app.ayu.streamer_mode {
        return;
    }
    app.request_avatar(chat.id);
    let avatar = if chat.kind == ChatKind::Saved {
        Some(app.assets.saved.clone())
    } else {
        app.avatars.get(&chat.id).cloned().or_else(|| {
            crate::ui::cached_fallback_texture(ui.ctx(), chat.id, app.ayu.avatar_corners)
        })
    };
    let Some(avatar) = avatar else {
        return;
    };
    paint_icon(ui.painter(), &avatar, rect, Color32::WHITE);
    if chat.kind != ChatKind::Saved && !app.avatars.contains_key(&chat.id) {
        ui.painter().text(
            center,
            Align2::CENTER_CENTER,
            initials(&chat.title),
            semibold(size * 13.0 / 33.0),
            Color32::WHITE,
        );
    }
}

fn empty_result(ui: &mut egui::Ui, text: &str) {
    ui.add_space(64.0);
    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new(text)
                .color(palette_color("windowSubTextFg"))
                .size(13.0),
        );
    });
}


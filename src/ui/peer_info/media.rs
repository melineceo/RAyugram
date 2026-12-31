use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use chrono::{Datelike, Local, Months, NaiveDate, TimeZone};
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, Vec2, pos2, vec2};

use super::{Action, CalendarDay, Category, MediaItem, RAyugramApp, Request, color, request};
use crate::{
    model::Chat,
    text::{
        entities::{Entity, EntityKind},
        offsets::{Utf16Map, Utf16Range},
    },
    ui::{assets, chats, history_menu, rich_text, theme::semibold},
};

const SKIP: f32 = 2.;
const LEFT: f32 = 3.;
const GIF_HEIGHT: f32 = 96.;
const GIF_MIN_WIDTH: f32 = 48.;
const GIF_ROW_WIDTH: f32 = 334.;
const GIF_MAX_COLUMNS: usize = 5;

pub(super) mod audio;
mod calendar;
pub(super) mod commands;

#[derive(Default)]
pub(super) struct Gallery {
    pub(super) selected: std::collections::BTreeSet<i32>,
    pub(super) files: Option<Box<crate::ui::settings_storage::downloads::Panel>>,
    pub(super) input: String,
    pub(super) query: String,
    pub(super) scroll_revision: u64,
    pub(super) jump: Option<(i32, egui::Align)>,
    pub(super) anchor: Option<i32>,
    pub(super) calendar: Option<NaiveDate>,
    pub(super) calendar_picker: Option<NaiveDate>,
    pub(super) calendar_scroll_to: Option<NaiveDate>,
    pub(super) calendar_offset: f32,
    pub(super) calendar_loaded: HashSet<NaiveDate>,
    pub(super) days: Vec<CalendarDay>,
    pub(super) calendar_pending: Option<(NaiveDate, u64)>,
    pub(super) calendar_errors: HashMap<NaiveDate, String>,
    start_before: i32,
}

pub(super) fn load(app: &mut RAyugramApp, chat: i64, kind: Category, before: i32) {
    let state = &mut app.peer_info;
    state.media.clear();
    state.gallery.selected.clear();
    state.media_loaded = false;
    state.media_next = None;
    state.gallery.scroll_revision = state.gallery.scroll_revision.wrapping_add(1);
    state.gallery.jump = None;
    state.gallery.anchor = None;
    state.gallery.start_before = before;
    request(
        app,
        chat,
        Request::Media {
            kind,
            before,
            query: app.peer_info.gallery.query.clone(),
        },
    );
}

pub(super) fn request_more(app: &mut RAyugramApp, chat: i64, kind: Category) {
    request(
        app,
        chat,
        Request::Media {
            kind,
            before: app
                .peer_info
                .media_next
                .unwrap_or(app.peer_info.gallery.start_before),
            query: app.peer_info.gallery.query.clone(),
        },
    );
}

impl Gallery {
    pub(super) fn set_calendar(&mut self, date: Option<NaiveDate>) {
        let month = date.and_then(|date| date.with_day(1));
        self.calendar = month;
        self.calendar_picker = None;
        self.calendar_scroll_to = month;
        if month.is_none() {
            self.calendar_offset = 0.;
            self.calendar_loaded.clear();
            self.days.clear();
            self.calendar_pending = None;
            self.calendar_errors.clear();
        }
    }
}

pub(super) fn load_calendar_month(
    app: &mut RAyugramApp,
    chat: i64,
    kind: Category,
    month: NaiveDate,
) {
    let gallery = &app.peer_info.gallery;
    if gallery.calendar.is_none()
        || gallery.calendar_pending.is_some()
        || gallery.calendar_loaded.contains(&month)
    {
        return;
    }
    let Some(next) = month.checked_add_months(Months::new(1)) else {
        return;
    };
    let midnight = |date: NaiveDate| {
        date.and_hms_opt(0, 0, 0)
            .and_then(|local| Local.from_local_datetime(&local).earliest())
            .and_then(|time| i32::try_from(time.timestamp()).ok())
    };
    if let Some((start, exclusive_end)) = midnight(month).zip(midnight(next)) {
        request(
            app,
            chat,
            Request::Calendar {
                kind,
                month,
                start,
                end: exclusive_end - 1,
            },
        );
    }
}

pub(super) fn search_field(
    ui: &mut egui::Ui,
    input: &mut String,
    focus: bool,
    salt: &'static str,
) -> bool {
    let (rect, allocated) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::hover());
    let label = Rect::from_min_max(rect.min + vec2(44., 8.), rect.max - vec2(39., 8.));
    let response = ui.put(
        label,
        egui::TextEdit::singleline(input)
            .id(allocated.id.with(salt))
            .hint_text("Поиск")
            .frame(egui::Frame::NONE)
            .desired_width(label.width()),
    );
    if focus {
        response.request_focus();
    }
    let search = assets::load_adaptive_mask(
        ui.ctx(),
        "profile-media-search",
        super::resource!("info/info_search"),
    );
    assets::paint_icon(
        ui.painter(),
        &search,
        Rect::from_center_size(rect.left_center() + vec2(24., 0.), Vec2::splat(24.)),
        color("windowSubTextFg"),
    );
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 1.,
        Stroke::new(1., color("shadowFg")),
    );
    let clear = !input.is_empty()
        && ui
            .put(
                Rect::from_center_size(rect.right_center() - vec2(21., 0.), Vec2::splat(30.)),
                egui::Button::new("×").frame(false),
            )
            .clicked();
    let pending = response.id.with("profile-search-debounce");
    if clear {
        input.clear();
        response.request_focus();
        ui.ctx().data_mut(|data| data.remove::<Instant>(pending));
        return true;
    }
    if response.changed() {
        ui.ctx()
            .data_mut(|data| data.insert_temp(pending, Instant::now()));
    }
    let elapsed = ui
        .ctx()
        .data(|data| data.get_temp::<Instant>(pending))
        .map(|time| time.elapsed());
    let delay = Duration::from_millis(300);
    if let Some(elapsed) = elapsed {
        let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
        if elapsed >= delay || enter {
            ui.ctx().data_mut(|data| data.remove::<Instant>(pending));
            return true;
        }
        ui.ctx().request_repaint_after(delay - elapsed);
    }
    false
}

fn columns(width: f32, step: i32, kind: Category) -> usize {
    let minimum = if kind == Category::Videos { 53. } else { 0. };
    let tile = (82. + 16. * step.clamp(-2, 3) as f32).max(minimum);
    (((width - LEFT * 2. + SKIP) / (tile + SKIP)) as usize).max(1)
}

fn zoom_step(width: f32, current: i32, kind: Category, direction: i32) -> Option<i32> {
    let current = current.clamp(-2, 3);
    (1..=5)
        .map(|delta| current + delta * direction)
        .take_while(|step| (-2..=3).contains(step))
        .find(|step| columns(width, *step, kind) != columns(width, current, kind))
}

pub(super) fn toolbar(
    ui: &egui::Ui,
    app: &RAyugramApp,
    kind: Category,
    header: Rect,
    actions: &mut Vec<Action>,
) {
    if !matches!(kind, Category::Photos | Category::Videos) {
        return;
    }
    let center = header.right_center() - vec2(if app.peer_info.side { 28. } else { 68. }, 0.);
    let response = ui
        .interact(
            Rect::from_center_size(center, Vec2::splat(40.)),
            ui.scope_id().with("gallery-menu"),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Ещё");
    if response.hovered()
        || egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response))
    {
        ui.painter()
            .circle_filled(center, 20., color("windowBgOver"));
    }
    for dy in [-5., 0., 5.] {
        ui.painter()
            .circle_filled(center + vec2(0., dy), 1.7, color("windowSubTextFg"));
    }
    let zoom = app.settings.profile_media_zoom;
    let shortcuts = ui.input(|input| {
        if !input.modifiers.ctrl {
            return None;
        }
        if input.key_pressed(egui::Key::Plus) || input.key_pressed(egui::Key::Equals) {
            Some(1)
        } else if input.key_pressed(egui::Key::Minus) {
            Some(-1)
        } else {
            None
        }
    });
    if let Some(direction) = shortcuts
        && let Some(step) = zoom_step(header.width(), zoom, kind, direction)
        && !app.peer_info.media.is_empty()
        && app.peer_info.gallery.calendar.is_none()
        && app.media_viewer.is_none()
    {
        actions.push(Action::Zoom(step));
    }
    egui::Popup::menu(&response).align(egui::RectAlign::BOTTOM_END)
        .frame(history_menu::history_popup_frame()).show(|ui| {
            ui.set_width(156.);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            if !app.peer_info.media.is_empty() {
                for (direction, label, key, svg) in [
                    (1, "Увеличить", "media-zoom-in", include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/zoom_in.svg").as_slice()),
                    (-1, "Уменьшить", "media-zoom-out", include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/zoom_out.svg").as_slice()),
                ] {
                    if let Some(step) = zoom_step(header.width(), zoom, kind, direction) {
                        let icon = assets::load_svg_mask(ui.ctx(), key, svg, 24);
                        if chats::menu_row(ui, Some(&icon), label, color("windowFg")).clicked() {
                            actions.push(Action::Zoom(step));
                            ui.close();
                        }
                    }
                }
            }
            let calendar = assets::load_adaptive_mask(ui.ctx(), "media-calendar", super::resource!("menu/calendar"));
            if chats::menu_row(ui, Some(&calendar), "Календарь", color("windowFg")).clicked() {
                actions.push(Action::Calendar(Some(Local::now().date_naive())));
                ui.close();
            }
        });
}

pub(super) fn page(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    chat: &Chat,
    kind: Category,
    actions: &mut Vec<Action>,
) {
    let jump = app.peer_info.gallery.jump.take();
    let mut anchor = None;
    let rows = &app.peer_info.media;
    let grid = matches!(kind, Category::Photos | Category::Videos | Category::Gifs);
    // The shared sound list has a 6 px inset including the toolbar border.
    let sound = matches!(kind, Category::Music | Category::Voice);
    ui.add_space(if sound { 5. } else { 6. });
    let mut start = 0;
    while let Some(first) = rows.get(start) {
        let date = super::month_key(first.message.timestamp);
        let day = local_day(first.message.timestamp);
        let end = start
            + rows[start..]
                .iter()
                .take_while(|item| {
                    if kind == Category::Links {
                        local_day(item.message.timestamp) == day
                    } else {
                        super::month_key(item.message.timestamp) == date
                    }
                })
                .count();
        if kind == Category::Links {
            if let Some(date) = crate::telegram::clock::local_time(first.message.timestamp) {
                heading(ui, &crate::model::full_day(date, Local::now().year()));
            }
        } else if kind != Category::Music {
            super::month_header(ui, date);
        }
        let section = &rows[start..end];
        if grid {
            grid_section(ui, app, chat, section, kind, jump, &mut anchor, actions);
        } else {
            for (index, item) in section.iter().enumerate() {
                match kind {
                    Category::Links => {
                        link_row(ui, app, chat, item, index + 1 < section.len(), actions)
                    }
                    Category::Files => {
                        file_row(ui, app, chat, item, index + 1 < section.len(), actions)
                    }
                    Category::Music | Category::Voice => {
                        audio::row(ui, app, chat, item, kind, actions);
                    }
                    _ => {
                        let text = item
                            .message
                            .media
                            .as_ref()
                            .and_then(|media| media.file_name.as_deref())
                            .unwrap_or(&item.message.text);
                        let response = super::row(
                            ui,
                            super::category_row(kind).0,
                            app.display_text(text.lines().next().unwrap_or(text)),
                            None,
                        );
                        if response.clicked() && !commands::selecting(app, item.message.id, actions)
                        {
                            actions.push(Action::OpenMessage(item.message.id));
                        }
                        commands::mark(ui, app, item.message.id, response.rect, false);
                        commands::menu(&response, app, chat, &item.message, None, actions);
                    }
                }
            }
        }
        start = end;
    }
    if let Some(error) = &app.peer_info.media_error {
        super::error_row(ui, error, Action::LoadMore, actions);
    } else if app.peer_info.media_pending.is_some() {
        super::spinner(ui);
    } else if app.peer_info.media_loaded && rows.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(22.);
            ui.label(if app.peer_info.gallery.query.is_empty() {
                "Здесь пока ничего нет"
            } else {
                "Ничего не найдено"
            });
            ui.add_space(22.);
        });
    }
    ui.add_space(if sound { 8. } else { 7. });
    app.peer_info.gallery.anchor = anchor.map(|(_, id)| id);
}

fn heading(ui: &mut egui::Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::hover());
    ui.painter().text(
        rect.left_center() + vec2(14., 0.),
        Align2::LEFT_CENTER,
        text,
        semibold(13.),
        color("windowFg"),
    );
}

fn local_day(timestamp: i64) -> Option<NaiveDate> {
    crate::telegram::clock::local_time(timestamp).map(|date| date.date_naive())
}

fn gif_width(item: &MediaItem) -> f32 {
    item.message.media.as_ref().map_or(GIF_MIN_WIDTH, |media| {
        (GIF_HEIGHT * media.width.max(1) as f32 / media.height.max(1) as f32)
            .floor()
            .max(GIF_MIN_WIDTH)
    })
}

fn gif_row(widths: &[f32], width: f32) -> (usize, Vec<f32>) {
    let mut count = 0;
    let mut sum = 0.;
    while count < widths.len() && count < GIF_MAX_COLUMNS && sum < GIF_ROW_WIDTH {
        sum += widths[count] + if count == 0 { 0. } else { SKIP };
        count += 1;
    }
    let mut result = widths[..count].to_vec();
    if count == GIF_MAX_COLUMNS || sum >= GIF_ROW_WIDTH || sum > width {
        let mut positions: Vec<_> = (0..count).collect();
        positions.sort_by(|left, right| widths[*left].total_cmp(&widths[*right]));
        let mut remaining = (width - SKIP * (count - 1) as f32).max(1.);
        let mut natural = widths[..count].iter().sum::<f32>();
        for index in positions {
            let size = (remaining * widths[index] / natural)
                .floor()
                .max(GIF_MIN_WIDTH);
            result[index] = size;
            remaining -= size;
            natural -= widths[index];
        }
    }
    (count, result)
}

fn grid_section(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    section: &[MediaItem],
    kind: Category,
    jump: Option<(i32, egui::Align)>,
    anchor: &mut Option<(f32, i32)>,
    actions: &mut Vec<Action>,
) {
    let width = ui.available_width();
    let gif = kind == Category::Gifs;
    let count = columns(width, app.settings.profile_media_zoom, kind);
    let side = ((width - LEFT * 2. - SKIP * (count - 1) as f32) / count as f32)
        .floor()
        .max(1.);
    let widths: Vec<_> = if gif {
        section.iter().map(gif_width).collect()
    } else {
        Vec::new()
    };
    let mut start = 0;
    while start < section.len() {
        let (take, row_widths) = if gif {
            gif_row(&widths[start..], width - 3. * SKIP)
        } else {
            let take = count.min(section.len() - start);
            (take, vec![side; take])
        };
        let height = if gif { GIF_HEIGHT } else { side };
        let (row, slot) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let mut left = row.left() + if gif { SKIP } else { LEFT };
        for (item, item_width) in section[start..start + take].iter().zip(row_widths) {
            let rect = Rect::from_min_size(pos2(left, row.top()), vec2(item_width, height));
            left += item_width + SKIP;
            if let Some((id, align)) = jump
                && id == item.message.id
            {
                ui.scroll_to_rect(rect, Some(align));
            }
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let distance = rect.center().distance_sq(ui.clip_rect().center());
            if anchor.is_none_or(|(closest, _)| distance < closest) {
                *anchor = Some((distance, item.message.id));
            }
            let click = ui
                .interact(rect, slot.id.with(item.message.id), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let animate = gif && crate::ui::power::effective(ui.ctx()).chat_stickers;
            thumb(ui, app, chat, item, rect, animate, actions);
            if kind == Category::Videos {
                video_badge(ui, item, rect);
            }
            commands::mark(ui, app, item.message.id, rect, true);
            if click.clicked()
                && !commands::selecting(app, item.message.id, actions)
                && can_show_preview(app, item)
            {
                actions.push(Action::Preview(item.message.id));
            }
            commands::menu(&click, app, chat, &item.message, None, actions);
        }
        ui.add_space(SKIP);
        start += take;
    }
    if gif {
        ui.add_space(11.);
    }
}

pub(super) fn overlay(
    root: &egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    kind: Category,
    actions: &mut Vec<Action>,
) {
    if let Some(month) = app.peer_info.gallery.calendar {
        calendar::show(root, app, chat, kind, month, actions);
    }
}

fn video_badge(ui: &egui::Ui, item: &MediaItem, tile: Rect) {
    let Some(seconds) = item.message.media.as_ref().and_then(|media| media.duration) else {
        return;
    };
    let seconds = seconds.round().max(0.) as u64;
    let label = format!("{:02}:{:02}", seconds / 60, seconds % 60);
    let font = FontId::proportional(11.);
    let text = ui.painter().layout_no_wrap(label, font, Color32::WHITE);
    let rect = Rect::from_min_size(
        tile.left_bottom() + vec2(3., -21.),
        vec2(text.size().x + 22., 18.),
    );
    ui.painter().rect_filled(rect, 4., color("msgDateImgBg"));
    let icon = assets::load_adaptive_mask(
        ui.ctx(),
        "overview-video-play",
        super::resource!("overview_video_play"),
    );
    assets::paint_icon(
        ui.painter(),
        &icon,
        Rect::from_center_size(rect.left_center() + vec2(9., 0.), Vec2::splat(12.)),
        Color32::WHITE,
    );
    ui.painter().galley(
        rect.left_center() + vec2(17., -text.size().y * 0.5),
        text,
        Color32::WHITE,
    );
}

fn can_show_preview(app: &RAyugramApp, item: &MediaItem) -> bool {
    !app.ayu.streamer_mode
        && !item
            .message
            .media
            .as_ref()
            .is_some_and(|media| media.spoiler || media.ttl_seconds.is_some())
}

fn thumb(
    ui: &egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    item: &MediaItem,
    rect: Rect,
    animate: bool,
    actions: &mut Vec<Action>,
) -> bool {
    ui.painter().rect_filled(rect, 0., color("windowBgOver"));
    let Some(id) = item.thumbnail.filter(|_| can_show_preview(app, item)) else {
        return false;
    };
    let key = (chat.id, item.message.id);
    if let Some(content) = app.media_content.get(&key) {
        let (texture, delay) = content.frame(animate);
        let ratio = (content.width.max(1) as f32 / content.height.max(1) as f32)
            / (rect.width() / rect.height());
        let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2((1. / ratio).min(1.), ratio.min(1.)));
        ui.painter().image(texture.id(), rect, uv, Color32::WHITE);
        if let Some(delay) = delay {
            ui.ctx().request_repaint_after(delay);
        }
        actions.push(Action::SeenThumbnail(item.message.id));
        true
    } else {
        if !app.failed_media.contains(&key) {
            actions.push(Action::Thumbnail(item.message.id, id));
        }
        false
    }
}

// langDateTime uses the short month, including when the year is shown.
fn file_date(time: chrono::DateTime<Local>, today: NaiveDate) -> String {
    let month = [
        "янв", "фев", "мар", "апр", "мая", "июн", "июл", "авг", "сен", "окт", "нояб", "дек",
    ][time.month0() as usize];
    let gap = (time.year() - today.year()) * 12 + time.month() as i32 - today.month() as i32;
    let year = if time.year() != today.year() && gap.abs() > 3 {
        format!(" {}", time.year())
    } else {
        String::new()
    };
    format!("{} {month}{year} в {}", time.day(), time.format("%-H:%M"))
}

fn file_row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    item: &MediaItem,
    divider: bool,
    actions: &mut Vec<Action>,
) {
    let Some(media) = &item.message.media else {
        return;
    };
    let name = media
        .file_name
        .as_deref()
        .filter(|name| !name.is_empty())
        .unwrap_or("Файл");
    let shown = app.display_text(name);
    let mime = media.mime_type.as_deref().unwrap_or_default();
    let (extension, tone) = crate::ui::media_view::document_preview(name, mime);
    let (row, slot) = ui.allocate_exact_size(vec2(ui.available_width(), 77.), Sense::hover());
    if !ui.is_rect_visible(row) {
        return;
    }
    let tile = Rect::from_min_size(row.left_top() + vec2(14., 3.), Vec2::splat(70.));
    let message = &item.message;
    let local = commands::download(app, chat.id, message);
    let transferring = local.is_some_and(|r| r.active());
    let loaded = local.is_some_and(|r| !r.active());
    let hit = ui.interact(row, slot.id.with(message.id), Sense::click());
    let pointer = hit.interact_pointer_pos().or_else(|| hit.hover_pos());
    let over_tile = pointer.is_some_and(|p| tile.contains(p));
    let artwork = thumb(ui, app, chat, item, tile, false, actions);
    if !artwork {
        let fill = ["msgFile1Bg", "msgFile2Bg", "msgFile3Bg", "msgFile4Bg"][tone];
        ui.painter().rect_filled(tile, 2., color(fill));
        if loaded && !app.ayu.streamer_mode {
            let text = line(ui, &extension, semibold(18.), color("windowFgActive"), 60.);
            ui.painter().galley(
                tile.center() - text.size() * 0.5,
                text,
                color("windowFgActive"),
            );
        }
    }
    if !loaded && !app.ayu.streamer_mode {
        commands::download_icon(
            ui,
            app,
            local,
            tile,
            tone,
            artwork,
            hit.hovered() && over_tile,
        );
    }
    commands::mark(ui, app, message.id, tile, false);
    let left = tile.right() + 16.;
    let right = row.right() - 14.;
    let width = (right - left).max(1.);
    let title = line(ui, shown, semibold(13.), color("windowFg"), width);
    let title_rect = Rect::from_min_size(pos2(left, row.top() + 7.), title.size());
    let over_title = !transferring && pointer.is_some_and(|p| title_rect.contains(p));
    let mut over_date = false;
    ui.painter()
        .galley(title_rect.min, title, color("windowFg"));
    if let Some(size) = media.file_size {
        let mut status = crate::media::presentation::format_file_size(size);
        if let Some(file) = local.filter(|r| r.active()) {
            status = format!(
                "{} / {status}",
                crate::media::presentation::format_file_size(file.received())
            );
        }
        ui.painter().text(
            pos2(left, row.top() + 24.),
            Align2::LEFT_TOP,
            status,
            FontId::proportional(13.),
            color("windowSubTextFg"),
        );
    }
    if let Some(time) = crate::telegram::clock::local_time(item.message.timestamp) {
        let label = file_date(time, Local::now().date_naive());
        let date = line(
            ui,
            &label,
            FontId::proportional(13.),
            color("windowSubTextFg"),
            width,
        );
        let date_rect = Rect::from_min_size(pos2(left, row.top() + 49.), date.size());
        over_date = pointer.is_some_and(|p| date_rect.contains(p));
        ui.painter()
            .galley(date_rect.min, date, color("windowSubTextFg"));
        if hit.hovered() && over_date {
            ui.painter().hline(
                date_rect.x_range(),
                date_rect.bottom() - 2.,
                (1., color("windowSubTextFg")),
            );
        }
    }
    if hit.hovered()
        && (over_tile || over_title || over_date || !app.peer_info.gallery.selected.is_empty())
    {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if hit.clicked() && !commands::selecting(app, message.id, actions) {
        if over_date {
            actions.push(Action::OpenMessage(message.id));
        } else if (over_title || over_tile) && can_show_preview(app, item) {
            actions.push(Action::Item(message.id, commands::Choice::Open));
        }
    }
    commands::menu(&hit, app, chat, message, None, actions);
    if divider {
        ui.painter().hline(
            left..=right,
            row.bottom() - 1.,
            Stroke::new(1., color("shadowFg")),
        );
    }
}

fn line(
    ui: &egui::Ui,
    text: &str,
    font: FontId,
    ink: Color32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, ink, width);
    job.wrap.max_rows = 1;
    ui.painter().layout_job(job)
}

fn target(url: &str) -> Option<rich_text::TextLink> {
    let entity = Entity::new(
        EntityKind::Url,
        Utf16Range::new(0, url.encode_utf16().count()),
    );
    rich_text::link(&Utf16Map::new(url), &entity)
}

fn link_row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    item: &MediaItem,
    divider: bool,
    actions: &mut Vec<Action>,
) {
    let message = &item.message;
    let text = &message.formatted.text;
    let map = Utf16Map::new(text);
    let is_url = |entity: &&Entity| {
        matches!(
            entity.kind,
            EntityKind::Url | EntityKind::TextUrl { .. } | EntityKind::Email
        )
    };
    let mut links: Vec<_> = message
        .formatted
        .entities
        .iter()
        .filter(is_url)
        .filter_map(|entity| {
            let display = map.slice(entity.range).ok()?;
            let address = match &entity.kind {
                EntityKind::TextUrl { url } => url.as_str(),
                _ => display,
            };
            Some((display, rich_text::link(&map, entity)?, address))
        })
        .collect();
    let web = item.web.as_ref();
    if links.is_empty()
        && let Some(web) = web
        && let Some(link) = target(&web.url)
    {
        links.push((
            if web.display_url.is_empty() {
                &web.url
            } else {
                &web.display_url
            },
            link,
            &web.url,
        ));
    }
    let main_url = web
        .map(|web| web.url.as_str())
        .or_else(|| {
            message
                .formatted
                .entities
                .iter()
                .filter(is_url)
                .find_map(|entity| match &entity.kind {
                    EntityKind::TextUrl { url } => Some(url.as_str()),
                    _ => map.slice(entity.range).ok(),
                })
        })
        .unwrap_or_default();
    let host = main_url
        .split("://")
        .last()
        .unwrap_or(main_url)
        .split('/')
        .next()
        .unwrap_or_default();
    let domain = host
        .split('@')
        .next_back()
        .unwrap_or(host)
        .split('.')
        .rev()
        .nth(1)
        .unwrap_or(host);
    let initial = domain
        .chars()
        .next()
        .unwrap_or(' ')
        .to_uppercase()
        .to_string();
    let fallback = format!("{initial}{}", domain.chars().skip(1).collect::<String>());
    let title = web
        .and_then(|web| web.title.as_deref())
        .filter(|title| !title.is_empty())
        .unwrap_or(&fallback);
    let mut end = text.len();
    for entity in message.formatted.entities.iter().rev() {
        if !is_url(&entity) {
            break;
        }
        let Ok(range) = map.range_to_utf8(entity.range) else {
            continue;
        };
        if range.end <= end
            && text[range.end..end]
                .chars()
                .all(|c| c.is_whitespace() || c.is_ascii_punctuation())
        {
            end = range.start;
        } else {
            break;
        }
    }
    let summary = text[..end].trim();
    let summary = if summary.is_empty() {
        web.and_then(|web| web.description.as_deref())
            .unwrap_or_default()
    } else {
        summary
    };
    let width = (ui.available_width() - 86.).max(1.);
    let ink = color("windowFg");
    let accent = color("windowActiveTextFg");
    let concealed = app.ayu.streamer_mode;
    let font = FontId::proportional(13.);
    let title = line(ui, app.display_text(title), semibold(13.), ink, width);
    let description = if concealed || summary.is_empty() {
        None
    } else {
        let mut job = egui::text::LayoutJob::simple(summary.to_owned(), font.clone(), ink, width);
        job.wrap.max_rows = 3;
        Some(ui.painter().layout_job(job))
    };
    let links: Vec<_> = links
        .into_iter()
        .filter(|_| !concealed)
        .map(|(text, target, address)| {
            (line(ui, text, font.clone(), accent, width), target, address)
        })
        .collect();
    let height = (title.size().y
        + description.as_ref().map_or(0., |text| text.size().y)
        + links.iter().map(|(text, ..)| text.size().y).sum::<f32>())
    .max(46.)
        + 13.;
    let (row, slot) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    if !ui.is_rect_visible(row) {
        return;
    }
    let tile = Rect::from_min_size(row.min + vec2(14., 7.), Vec2::splat(46.));
    if !thumb(ui, app, chat, item, tile, false, actions) {
        ui.painter().rect_filled(tile, 3., color("msgFile1Bg"));
        if !concealed {
            ui.painter().text(
                tile.center(),
                Align2::CENTER_CENTER,
                initial,
                FontId::proportional(24.),
                color("windowFgActive"),
            );
        }
    }
    commands::mark(ui, app, message.id, tile, false);
    let left = tile.right() + 12.;
    let mut pos = pos2(left, tile.top());
    if description.is_none() && links.len() == 1 {
        pos.y += ((tile.height() - title.size().y - links[0].0.size().y) * 0.5).max(0.);
    }
    // The description is not a jump action. Right-clicking it (or the
    // margins) has no link payload, unlike the thumbnail, title and URLs.
    let base = ui.interact(row, slot.id.with("link-row"), Sense::click());
    if base.clicked() {
        commands::selecting(app, message.id, actions);
    }
    commands::menu(&base, app, chat, message, None, actions);
    let title_rect = Rect::from_min_size(pos, title.size());
    for (index, rect) in [tile, title_rect].into_iter().enumerate() {
        let response = ui
            .interact(rect, slot.id.with(("link-website", index)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.clicked()
            && !commands::selecting(app, message.id, actions)
            && !concealed
            && let Some(link) = target(main_url)
        {
            actions.push(Action::Link(link));
        }
        commands::menu(&response, app, chat, message, Some(main_url), actions);
    }
    pos.y += title.size().y;
    ui.painter().galley(title_rect.min, title, ink);
    if let Some(text) = description {
        let height = text.size().y;
        ui.painter().galley(pos, text, ink);
        pos.y += height;
    }
    for (index, (text, link, address)) in links.into_iter().enumerate() {
        let rect = Rect::from_min_size(pos, text.size());
        let response = ui
            .interact(rect, slot.id.with(("link", index)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().galley(pos, text, accent);
        if response.hovered() {
            ui.painter()
                .hline(rect.x_range(), rect.bottom() - 2., Stroke::new(1., accent));
        }
        if response.clicked() && !commands::selecting(app, message.id, actions) {
            actions.push(Action::Link(link));
        }
        commands::menu(&response, app, chat, message, Some(address), actions);
        pos.y = rect.bottom();
    }
    if divider {
        ui.painter().hline(
            left..=row.right() - 14.,
            row.bottom() - 1.,
            Stroke::new(1., color("shadowFg")),
        );
    }
}

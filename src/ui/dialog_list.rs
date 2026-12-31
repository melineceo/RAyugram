//! Left column of the main window: folder rail, dialog list and search.

use crate::ui::theme::color as palette_color;
use std::{collections::HashMap, sync::Arc};

use chrono::Local;
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Pos2, Rect, Response, RichText, Sense, TextureHandle,
    Vec2,
};

#[path = "dialog_list/folders.rs"]
mod folders;
#[path = "search.rs"]
pub(super) mod search;
#[path = "dialog_list/matches.rs"]
mod matches;
#[path = "dialog_list/direct.rs"]
mod direct;
pub(in crate::ui) use search::{paint_search_avatar,author_candidates};
pub(crate) use search::paint_story_outline;

use crate::{
    app::RAyugramApp,
    ayu::userpic::{AvatarCorners, DEFAULT_AVATAR_CORNERS},
    model::{ARCHIVE_ROW_ID, CHAT_PREVIEW_SIDE, Chat, ChatKind, format_list_time},
    ui::{
        avatar::{paint_letter, paint_monoforum, paint_online_badge},
        paint_icon,
        theme::semibold,
    },
};

use super::MainAction;
use crate::ui::window::{
    COLUMN_MIN_WIDTH_LEFT, COLUMN_MIN_WIDTH_MAIN, WINDOW_FILTERS_WIDTH, WINDOW_MIN_WIDTH,
};

const CHAT_ROW_HEIGHT: f32 = 62.0;
const FORUM_ROW_HEIGHT: f32 = 80.0;
const FORUM_TOPIC_TOP: f32 = 32.0;
const FORUM_TOPIC_HEIGHT: f32 = 21.0;
const SPLITTER_WIDTH: f32 = 6.0;
const DIALOG_PADDING_RIGHT: f32 = 10.0;
const DIALOG_NAME_LEFT: f32 = 68.0;
const DIALOG_NAME_TOP: f32 = 10.0;
const DIALOG_TEXT_TOP: f32 = 34.0;
const DIALOG_DATE_SKIP: f32 = 5.0;
const DIALOG_UNREAD_HEIGHT: f32 = 19.0;
const DIALOG_UNREAD_PADDING: f32 = 5.0;

fn row_icons_id() -> egui::Id {
    egui::Id::unique("dialog-row-icons")
}

#[derive(Clone)]
struct RowIcons {
    sent: TextureHandle,
    received: TextureHandle,
    chat: TextureHandle,
    channel: TextureHandle,
    bot: TextureHandle,
    forum: TextureHandle,
    forwarded: TextureHandle,
    reply_story: TextureHandle,
    mini_play: TextureHandle,
    file: TextureHandle,
    audio: TextureHandle,
    contact: TextureHandle,
    location: TextureHandle,
    poll: TextureHandle,
    giveaway: TextureHandle,
    call_incoming:TextureHandle,
    call_outgoing:TextureHandle,
    video_call_incoming:TextureHandle,
    video_call_outgoing:TextureHandle,
}

fn row_icons(ctx: &egui::Context) -> RowIcons {
    if let Some(icons) = ctx.data(|data| data.get_temp::<RowIcons>(row_icons_id())) {
        return icons;
    }
    let load = |name: &str, bytes: &'static [u8]| crate::ui::assets::load_mask(ctx, name, bytes);
    let icons = RowIcons {
        forwarded: load(
            "dialog-mini-forward",
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/mini_forward@2x.png"
            ),
        ),
        reply_story: load(
            "dialog-mini-reply-story",
            include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/mini_reply_story@2x.png"),
        ),
        mini_play: crate::ui::assets::load_adaptive_mask(
            ctx, "dialog-mini-play", crate::ui::channel_tools::resource!("dialogs/dialogs_mini_play"),
        ),
        file: crate::ui::assets::load_svg_mask(
            ctx,
            "dialog-mini-file",
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/local_storage/documents.svg"
            ),
            36,
        ),
        audio: crate::ui::assets::load_svg_mask(
            ctx,
            "dialog-mini-audio",
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/rich/audio.svg"
            ),
            36,
        ),
        location: crate::ui::assets::load_svg_mask(
            ctx,
            "dialog-mini-location",
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/rich/location.svg"
            ),
            36,
        ),
        call_incoming:crate::ui::assets::load_svg_mask(ctx,"dialog-mini-call_incoming",include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_chatlist_call_incoming.svg"),36),
        call_outgoing:crate::ui::assets::load_svg_mask(ctx,"dialog-mini-call_outgoing",include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_chatlist_call_outgoing.svg"),36),
        video_call_incoming:crate::ui::assets::load_svg_mask(ctx,"dialog-mini-video_call_incoming",include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_chatlist_video_call_incoming.svg"),36),
        video_call_outgoing:crate::ui::assets::load_svg_mask(ctx,"dialog-mini-video_call_outgoing",include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_chatlist_video_call_outgoing.svg"),36),
        giveaway: crate::ui::assets::load_adaptive_mask(
            ctx, "dialogs-giveaway", crate::ui::channel_tools::resource!("boosts/mini_giveaway"),
        ),
        poll: crate::ui::assets::load_svg_mask(
            ctx,
            "dialog-mini-poll",
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_chatlist_poll.svg"
            ),
            36,
        ),
        contact: load(
            "dialog-mini-contact",
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/profile.png"
            ),
        ),
        sent: load(
            "dialog-sent",
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_sent.png"
            ),
        ),
        received: load(
            "dialog-received",
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_received.png"
            ),
        ),
        chat: load(
            "dialog-chat-type",
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_chat.png"
            ),
        ),
        channel: load(
            "dialog-channel-type",
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_channel.png"
            ),
        ),
        bot: load(
            "dialog-bot-type",
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_bot.png"
            ),
        ),
        forum: load(
            "dialog-forum-type",
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_forum.png"
            ),
        ),
    };
    ctx.data_mut(|data| data.insert_temp(row_icons_id(), icons.clone()));
    icons
}

pub(super) fn show(
    root: &mut egui::Ui,
    app: &mut RAyugramApp,
    action: &mut Vec<MainAction>,
    body_width: f32,
    one_column: bool,
    show_rail: bool,
) -> egui::InnerResponse<()> {
    let third = super::super::window::COLUMN_MIN_WIDTH_THIRD;
    let reserve_third = body_width >= COLUMN_MIN_WIDTH_LEFT + COLUMN_MIN_WIDTH_MAIN + third
        && (app.emoji_panel.docked || app.profile_side.visible
            || (app.saved.open && app.saved.side && app.selected_chat == Some(app.account.id)));
    let max_width = (body_width - COLUMN_MIN_WIDTH_MAIN - if reserve_third { third } else { 0. })
        .max(COLUMN_MIN_WIDTH_LEFT);
    let body_left = root.available_rect_before_wrap().left();
    let width = if one_column {
        body_width
    } else {
        (app.emoji_panel.split_basis(body_width) * app.dialogs_width_ratio())
            .round()
            .clamp(COLUMN_MIN_WIDTH_LEFT, max_width)
    };
    use crate::ui::archive_preferences::Scope;
    let panel = egui::Panel::left("chat-list")
        .exact_size(width)
        .resizable(false)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(palette_color("windowBg"))
                .inner_margin(egui::Margin::symmetric(0, 0)),
        )
        .show(root, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            search::sync_story_source(ui, app);
            let mut bounds=ui.available_rect_before_wrap();
            let (height,clicked)=crate::ui::settings_storage::downloads::sidebar::bar(ui,app,bounds);
            if clicked {search::dismiss(ui,app);}
            if height>0.{
                bounds.max.y-=height;
                ui.set_max_height(bounds.height());
                ui.set_clip_rect(ui.clip_rect().intersect(bounds));
            }
            if app.chat_search_active
                && !search::embedded_active(app)
                && !one_column
                && let Some(chat) = app
                    .chats
                    .iter()
                    .chain(&app.archived_chats)
                    .find(|c| Some(c.id) == app.selected_chat)
                    .cloned()
            {
                super::peer_search::show(ui, app, &chat, action, true);
            } else if app.show_archive {
                if app.archive_panel.search.is_some() {
                    let (mut chat,_) = archive_summary(app);
                    chat.title = "Архив".to_owned();
                    super::peer_search::show(ui,app,&chat,action,true);
                    if app.archive_panel.search == Some(Scope::All) && !app.archive_panel.empty_scope && app.chat_search.trim().is_empty() {
                        chat_list(ui,app,action);
                    }
                } else {
                    archive_header(ui, app, action);
                    search::expanded_stories(ui, app);
                    chat_list(ui, app, action);
                }
            } else {
                let search_active = search::search_field(ui, app, !show_rail);
                if !search_active {
                    search::expanded_stories(ui, app);
                }
                if !show_rail && !search_active && has_folders(app) {
                    folder_tabs(ui, app, action);
                }
                if search_active {
                    search::search_results(ui, app, action);
                } else {
                    chat_list(ui, app, action);
                }
            }
        });
    if !one_column {
        let rect = panel.response.rect;
        let boundary = rect.right();
        root.painter().vline(
            boundary - 0.5,
            rect.y_range(),
            egui::Stroke::new(1.0, palette_color("shadowFg")),
        );
        let handle = Rect::from_min_size(
            Pos2::new(boundary, rect.top()),
            Vec2::new(SPLITTER_WIDTH, rect.height()),
        );
        let id = root.scope_id().with("dialog-list-splitter");
        let response = root.interact(handle, id, Sense::drag());
        if response.drag_started() {
            let grab = root
                .input(|input| input.pointer.press_origin())
                .map_or(0.0, |origin| origin.x - boundary);
            root.data_mut(|data| data.insert_temp(id, grab));
        }
        if (response.dragged() || response.drag_stopped())
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let grab = root
                .data(|data| data.get_temp::<f32>(id))
                .unwrap_or_default();
            let requested = (pointer.x - grab - body_left).clamp(COLUMN_MIN_WIDTH_LEFT, max_width);
            app.save_dialogs_width_ratio(requested / app.emoji_panel.split_basis(body_width));
        }
        response.on_hover_and_drag_cursor(egui::CursorIcon::ResizeHorizontal);
    }
    panel
}

fn has_folders(app: &RAyugramApp) -> bool {
    app.filters
        .iter()
        .filter(|filter| !app.ayu.hide_all_chats_folder || filter.id != 0)
        .count()
        > 1
}

pub(super) fn rail_width(app: &RAyugramApp, window_width: f32) -> f32 {
    if !app.settings.horizontal_folders && has_folders(app) && window_width >= WINDOW_MIN_WIDTH + WINDOW_FILTERS_WIDTH {
        WINDOW_FILTERS_WIDTH
    } else {
        0.0
    }
}

use crate::ui::settings_folders::arrangement;

fn folder_tabs(ui: &mut egui::Ui, app: &mut RAyugramApp, action: &mut Vec<MainAction>) {
    let mut choice = None;
    let mut movement=None;
    egui::ScrollArea::horizontal()
        .id_salt("dialog-filter-tabs")
        .content_margin(egui::Margin::ZERO)
        .max_height(34.)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let mut strip=arrangement::Strip::new(ui,true);
                for filter in &app.filters {
                    if app.ayu.hide_all_chats_folder && filter.id == 0 {
                        continue;
                    }
                    let title = filter_title(filter);
                    let title = if filter.id == 0 {
                        "Все".into()
                    } else {
                        title
                    };
                    let selected = app.active_filter_id == filter.id;
                    let label = if filter.id == 0 { &title } else { app.display_text(&title) };
                    let response = folders::tab(ui, app, filter, label, selected);
                    strip.item(ui,filter.id,&response);
                    if response.clicked() {
                        action.push(MainAction::SelectFilter(filter.id));
                    }
                    if let Some(value)=crate::ui::settings_folders::manage::menu(&response,app,filter.id) {
                        choice=Some(value);
                    }
                }
                movement=strip.finish(ui,app);
            });
        });
    arrangement::apply(app,movement);
    if let Some(value)=choice { crate::ui::settings_folders::manage::apply(app,value,false); }
}

pub(super) fn navigation_rail(
    root: &mut egui::Ui,
    app: &mut RAyugramApp,
    action: &mut Vec<MainAction>,
) {
    let width = WINDOW_FILTERS_WIDTH;
    let mut choice = None;
    let mut movement=None;
    egui::Panel::left("navigation-rail")
        .exact_size(width)
        .resizable(false)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(palette_color("sideBarBg"))
                .inner_margin(egui::Margin::ZERO),
        )
        .show(root, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.set_width(width);
            let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 54.0), Sense::click());
            if response.is_pointer_button_down_on() {
                ui.painter()
                    .rect_filled(rect, 0.0, palette_color("sideBarBgRipple"));
            }
            paint_icon(
                ui.painter(),
                &app.assets.dialogs_menu,
                Rect::from_center_size(rect.center(), Vec2::splat(32.0)),
                palette_color("sideBarTextFg"),
            );
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                app.show_menu = !app.show_menu;
            }
            let area = crate::ui::scroll::vertical(ui, "dialog-filters", false)
                .auto_shrink([false, false])
                .content_margin(egui::Margin::ZERO)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    ui.set_width(width);
                    let mut strip=arrangement::Strip::new(ui,false);
                    for filter in &app.filters {
                        if app.ayu.hide_all_chats_folder && filter.id == 0 {
                            continue;
                        }
                        let title = filter_title(filter);
                        let response = folder_button(
                            ui,
                            app.settings.folder_tab_mode,
                            if app.ayu.hide_notification_counters {
                                0
                            } else {
                                app.folder_unread(filter.id)
                            },
                            if app.ayu.hide_notification_counters {
                                false
                            } else {
                                app.folder_unread_muted(filter.id)
                            },
                            app.assets.sidebar.folder_icon(
                                filter,
                                !app.show_archive && app.active_filter_id == filter.id,
                            ),
                            if filter.id == 0 { &title } else { app.display_text(&title) },
                            !app.show_archive && app.active_filter_id == filter.id,
                            Some((app,filter)),
                        );
                        strip.item(ui,filter.id,&response);
                        if !app.show_archive && app.active_filter_id == filter.id {
                            folders::reveal(ui, &response, app, filter.id, false);
                        }
                        if response.clicked() {
                            action.push(MainAction::SelectFilter(filter.id));
                        }
                        if let Some(value)=crate::ui::settings_folders::manage::menu(&response,app,filter.id) {
                            choice=Some(value);
                        }
                    }
                    movement=strip.finish(ui,app);
                    crate::ui::experimental::favorite::rail(ui,app, |ui,mode,title|{
                        folder_button(ui,mode,0,false,None,title,false,None)
                    });
                    if folder_button(
                        ui,
                        app.settings.folder_tab_mode,
                        0,
                        false,
                        Some(app.assets.sidebar.edit_icon()),
                        "Ред.",
                        false,
                        None,
                    )
                    .clicked()
                    {
                        app.open_settings(crate::ui::SettingsPage::Folders);
                    }
                });
            crate::ui::scroll::overlay(ui, &area, crate::ui::scroll::Kind::FolderRail);
        });
    arrangement::apply(app,movement);
    if let Some(value)=choice { crate::ui::settings_folders::manage::apply(app,value,false); }
}

fn filter_title(filter: &crate::telegram::filters::ChatFilter) -> String {
    if filter.id == 0 {
        return "Все чаты".to_owned();
    }
    match &filter.title {
        grammers_tl_types::enums::TextWithEntities::Entities(title) => title.text.clone(),
    }
}

fn folder_button(
    ui: &mut egui::Ui,
    mode: crate::config::FolderTabMode,
    unread: usize,
    muted: bool,
    texture: Option<&egui::TextureHandle>,
    title: &str,
    selected: bool,
    source: Option<(&RAyugramApp,&crate::telegram::filters::ChatFilter)>,
) -> Response {
    let font = semibold(11.0);
    let mut job = egui::text::LayoutJob::simple_singleline(
        title.to_owned(),
        font.clone(),
        if selected {
            palette_color("sideBarTextFgActive")
        } else {
            palette_color("sideBarTextFg")
        },
    );
    job.wrap.max_width = 60.0;
    job.wrap.max_rows = 3;
    job.halign = Align::Center;
    let label = crate::ui::rich_text::folder::Title::new(ui,source,job);
    let galley = &label.galley;
    let font_height = galley.rows.first().map_or(0.0, |row| row.size.y);
    let icons = mode.icons(false);
    let labels = mode.labels();
    let height = if labels {
        (if icons { 62. } else { 44. }) + (galley.size().y - font_height).max(0.)
    } else {
        54.
    };
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(WINDOW_FILTERS_WIDTH, height), Sense::click_and_drag());
    let painter = ui.painter().with_clip_rect(rect);
    if selected {
        painter.rect_filled(rect, 0.0, palette_color("sideBarBgActive"));
    } else if response.is_pointer_button_down_on() {
        painter.rect_filled(rect, 0.0, palette_color("sideBarBgRipple"));
    }
    if icons && let Some(texture) = texture {
        if labels {
            crate::ui::sidebar::paint_folder_icon(&painter, texture, rect);
        } else {
            paint_icon(&painter, texture, Rect::from_center_size(rect.center(),
                Vec2::splat(crate::ui::sidebar::FOLDER_ICON_SIZE)), Color32::WHITE);
        }
    }
    if labels {
        label.paint(ui,&painter,Pos2::new(rect.center().x, rect.top() + if icons { 40. } else { 15. }));
    }
    if unread > 0 {
        let text = if unread > 999 {
            "99+".into()
        } else {
            unread.to_string()
        };
        let galley = painter.layout_no_wrap(text, semibold(12.0), Color32::WHITE);
        let width = (galley.size().x + 8.0).max(17.0);
        let left = (rect.width() / 2. + if icons { 3. } else { 15. }).min(rect.width() - width - 10.);
        let badge = Rect::from_min_size(rect.min + Vec2::new(left, if icons { 7. } else { 1. }), Vec2::new(width, 17.));
        painter.rect_filled(
            badge.expand(2.0),
            10.5,
            if selected {
                palette_color("sideBarBgActive")
            } else if response.is_pointer_button_down_on() {
                palette_color("sideBarBgRipple")
            } else {
                palette_color("sideBarBg")
            },
        );
        painter.rect_filled(
            badge,
            8.5,
            if muted && !selected {
                palette_color("sideBarBadgeBgMuted")
            } else {
                palette_color("sideBarBadgeBg")
            },
        );
        painter.galley(badge.center() - galley.size() / 2.0, galley, Color32::WHITE);
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, title));
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if labels { response } else { response.on_hover_text(title) }
}

pub(super) fn archive_back(ui:&egui::Ui,app:&RAyugramApp,rect:Rect)->bool{
    // historyTopBarBack inherits the 32px info back mask and its 11px inset.
    let back = Rect::from_min_size(rect.min, Vec2::new(52.0, 54.0));
    let response = crate::ui::widgets::info_back(ui, back, ui.scope_id().with("archive-back"));
    if let Some((label, muted)) = app.archive_back_badge() {
        let tint = palette_color("dialogsUnreadFg");
        let text = ui.painter().layout_no_wrap(label, semibold(12.), tint);
        let size = Vec2::new((text.size().x + 10.).max(19.), 19.);
        let badge = Rect::from_min_size(egui::pos2(back.right() - size.x, back.top() + 6.), size);
        let bg = palette_color(if muted { "dialogsUnreadBgMuted" } else { "dialogsUnreadBg" });
        ui.painter().rect_filled(badge, 10., bg);
        ui.painter().galley(badge.center() - text.size() / 2., text, tint);
    }
    response.clicked()
}

fn archive_header(ui: &mut egui::Ui, app: &mut RAyugramApp, action: &mut Vec<MainAction>) {
    use crate::ui::archive_preferences::menu;
    let separate=app.in_archive_window();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 54.0), Sense::hover());
    let compact = search::collapsed_width(app) > 0.0;
    search::collapsed_stories(
        ui,
        app,
        Rect::from_min_max(
            // TopBarWidget::titleLeft is the 52 px back button (or
            // 17 px root padding) plus a normal space. The first
            // story photo starts at this point after 4 + 4 px.
            rect.min + Vec2::new(if separate { 12. } else { 47. }, 10.),
            rect.max - Vec2::new(44.0, 9.),
        ),
    );
    let escape=!separate && ui.is_enabled()
        && (app.selected_chat.is_none() || (app.compose_message.is_none()
            && super::history_escape(ui,app).is_some()))
        && !app.show_menu && !app.show_settings && !app.show_logout && !app.show_read_all
        && !egui::Popup::is_any_open(ui.ctx()) && ui.memory(|m|m.top_modal_layer().is_none())
        && ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape));
    if !separate && (archive_back(ui,app,rect) || escape) {
        app.story_view.expanded = false;
        action.push(MainAction::Select(ARCHIVE_ROW_ID));
    }
    if !compact {
        ui.painter().text(
            Pos2::new(rect.left() + if separate { 20. } else { 55. }, rect.center().y),
            Align2::LEFT_CENTER,
            "Архив",
            semibold(16.0),
            palette_color("windowBoldFg"),
        );
    }
    let menu = Rect::from_min_size(
        egui::pos2(rect.right() - 44., rect.top()),
        egui::vec2(44., 54.),
    );
    let button = ui
        .interact(menu, ui.scope_id().with("archive-menu"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let dots = crate::ui::assets::load_adaptive_mask(
        ui.ctx(),
        "archive-menu-dots",
        [
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/title_menu_dots.png"
            ),
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/title_menu_dots@2x.png"
            ),
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/title_menu_dots@3x.png"
            ),
        ],
    );
    paint_icon(
        ui.painter(),
        &dots,
        Rect::from_min_size(menu.min + Vec2::new(15., 17.), Vec2::new(8., 20.)),
        palette_color(if button.hovered() {
            "menuIconFgOver"
        } else {
            "menuIconFg"
        }),
    );
    menu::show(ui,&button,app,menu::Origin::Header);
}

// None is a read row, Some(0) a manual mark, otherwise the visible count.
// Keep the Mini App hit target and the painted button in agreement.
fn chat_counter(chat: &Chat, dialog: Option<&crate::telegram::filters::FilterDialog>) -> Option<i32> {
    if let Some(badge) = dialog.and_then(|d| d.forum_badge) {
        return (badge.topics > 0).then(|| badge.counter());
    }
    (chat.unread > 0 || dialog.is_some_and(|d| d.unread_mark)).then_some(chat.unread.max(0))
}

fn main_app_available(chat: &Chat, counter: Option<i32>, streamer: bool) -> bool {
    chat.bot && chat.bot_has_main_app && counter.is_none() && !streamer
}

#[test]
fn mini_app_button_replaces_only_an_empty_unread_slot() {
    let mut chat = crate::app::test_dialog(42);
    chat.bot = true;
    assert!(!main_app_available(&chat, chat_counter(&chat, None), false));
    chat.bot_has_main_app = true;
    assert!(main_app_available(&chat, chat_counter(&chat, None), false));
    assert!(!main_app_available(&chat, Some(0), false));
    assert!(!main_app_available(&chat, None, true));
    chat.unread = 1;
    assert!(!main_app_available(&chat, chat_counter(&chat, None), false));
    let row = Rect::from_min_size(Pos2::ZERO, Vec2::new(260., 62.));
    assert_eq!(main_app_rect(row).min, Pos2::new(174., 32.));
}

fn main_app_rect(row: Rect) -> Rect {
    Rect::from_min_size(
        Pos2::new(row.right() - DIALOG_PADDING_RIGHT - 76., row.top() + 32.),
        Vec2::new(76., 20.),
    )
}

fn row_action(app: &RAyugramApp, chat: &Chat, response: &Response) -> MainAction {
    let id = chat.id;
    let counter = chat_counter(chat, app.filter_dialogs.get(&id));
    if main_app_available(chat, counter, app.ayu.streamer_mode)
        && response.interact_pointer_pos().is_some_and(|p| main_app_rect(response.rect).contains(p))
    {
        return MainAction::OpenMiniApp(id, chat.title.clone());
    }
    avatar_action(
        app,
        chat,
        response.rect.width(),
        response.interact_pointer_pos().map(|pos| pos.x - response.rect.left()),
    )
}

fn avatar_action(app: &RAyugramApp, chat: &Chat, width: f32, x: Option<f32>) -> MainAction {
    // Dialogs::InnerWidget::isUserpicPressOnWide includes the padding
    // around the photo. The entire narrow row always selects a chat.
    if !app.ayu.streamer_mode && width > 10. + 46. + 10.
        && x.is_some_and(|x| (0.0..DIALOG_NAME_LEFT).contains(&x))
    {
        if chat.id != app.account.id && !app.ayu.disable_stories
            && app.dialog_story_counts(chat.id).total > 0
        {
            return MainAction::OpenStories(chat.id);
        }
        if let Some(id) = chat.marks.linked_community
            && !(app.forum.community_mode && app.forum.chat == Some(id))
        {
            return MainAction::LinkedCommunity { id, member: chat.id };
        }
    }
    MainAction::Select(chat.id)
}

fn community_badge(chat: &Chat) -> bool {
    chat.marks.linked_community.is_some()
        && !chat.is_online()
        && !chat.marks.call_not_empty
        && !chat.marks.subscribed
}

fn paint_community_badge(painter: &egui::Painter, avatar_center: Pos2, background: Color32) {
    // Dialogs::Row::PaintCornerBadgeFrame, 16 px with (-3,-3)
    // skip. The transparent 2 px outline is centered on the edge.
    let center = avatar_center + Vec2::splat(23. + 3. - 8.);
    painter.circle_filled(center, 9., background);
    painter.circle_filled(center, 7., palette_color("windowFg"));
    let stroke = egui::Stroke::new(1., palette_color("windowBg"));
    let middle = center + egui::vec2(0., 2.);
    for side in [-4., 4.] {
        painter.line_segment([center + egui::vec2(side, -2.), middle], stroke);
    }
}

fn paint_dialog<'a>(
    ui: &mut egui::Ui,
    app: &'a RAyugramApp,
    chat: &'a Chat,
    now: chrono::DateTime<Local>,
    icons: &RowIcons,
    show_pin: bool,
    sender_title: impl FnOnce(i64) -> Option<&'a str>,
) -> (Response, Option<i32>, Option<i64>) {
    paint_dialog_inner(ui,app,chat,now,icons,show_pin,sender_title,None,None)
}

fn paint_dialog_inner<'a>(
    ui: &mut egui::Ui,
    app: &'a RAyugramApp,
    chat: &'a Chat,
    now: chrono::DateTime<Local>,
    icons: &RowIcons,
    show_pin: bool,
    sender_title: impl FnOnce(i64) -> Option<&'a str>,
    peer_query: Option<&'a str>,
    key_hover: Option<bool>,
) -> (Response, Option<i32>, Option<i64>) {
    let id = chat.id;
    let direct_topics = peer_query.is_none().then(|| crate::ui::direct_topics::preview(app, chat)).flatten();
    let dialog = app.filter_dialogs.get(&id);
    let muted = dialog.is_some_and(|dialog| dialog.muted);
    let draft = app
        .drafts
        .get(&id)
        .filter(|draft| !draft.trim().is_empty())
        .filter(|_| !chat.direct_messages || app.direct_channel_admin(id) != Some(true))
        .map(String::as_str);
    let album = if peer_query.is_some() || app.ayu.streamer_mode || draft.is_some() {
        None
    } else {
        app.dialog_albums.get(chat)
    };
    let topic_preview = app.forum_previews.get(&id);
    let avatar = (chat.kind == ChatKind::Saved)
        .then_some(&app.assets.saved)
        .or_else(|| app.avatar_for(id).filter(|_| !chat.marks.inaccessible));
    chat_row(
        ui,
        app,
        chat,
        app.selected_chat == Some(id) && app.channel_tools.discussion.is_none(),
        now,
        dialog.is_some_and(|d| d.folder_id == Some(1) || d.unread_muted()),
        muted && app.settings.experimental.mute_icon,
        draft,
        icons,
        ChatRowStyle {
            title: &crate::ayu::filters::display_text(app.chat_display_title(chat), app.ayu.filter_zalgo),
            avatar,
            pinned: &app.assets.pinned,
            archive: &app.assets.archive,
            fallback: if app.ayu.streamer_mode || avatar.is_some() {
                None
            } else {
                crate::ui::cached_fallback_texture(ui.ctx(), id, app.ayu.avatar_corners)
            },
            streamer: app.ayu.streamer_mode,
            album,
            preview_sender: chat.preview_sender.as_deref().or_else(|| {
                let id = chat.preview_sender_id?;
                if id == app.account.id {
                    return Some("Вы");
                }
                app.saved_authors
                    .get(&id)
                    .map(|a| a.name.as_str())
                    .or_else(|| sender_title(id))
            }),
            archive_preview: None,
            counter: chat_counter(chat, dialog),
            show_pin,
            read: chat.outbox_read(chat.top_message),
            avatar_corners: app.ayu.avatar_corners,
            stories: if chat.kind == ChatKind::Saved {
                Default::default()
            } else {
                app.dialog_story_counts(id)
            },
            single_corner_radius: app.ayu.single_corner_radius,
            forum_topics: topic_preview,
            direct_topics,
            result: None,
            key_hover,
            tags: if peer_query.is_none() { folders::tags(app, chat.id).collect() } else { Vec::new() },
            peer_query,
        },
    )
}

pub(super) fn message_row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    source: &Chat,
    message: &crate::telegram::search::MessageHit,
) -> Response {
    paint_message_row(ui, app, source, message, None)
}

fn paint_message_row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    source: &Chat,
    message: &crate::telegram::search::MessageHit,
    key_hover: Option<bool>,
) -> Response {
    // All FakeRow entries are exactly one dialog row high. Avoid resolving
    // senders, allocating textures and cloning chat data off screen.
    let size = Vec2::new(ui.available_width(), crate::ui::style::metrics::DIALOG_ROW_HEIGHT);
    if !ui.is_rect_visible(Rect::from_min_size(ui.next_widget_position(), size)) {
        return ui.allocate_exact_size(size, Sense::click()).1;
    }
    let scoped = app.global_search.request.as_ref().and_then(|r| r.chat).is_some();
    let mut chat = if scoped {
        matches::display_from(app, source, message)
    } else {
        source.clone()
    };
    chat.timestamp = message.timestamp;
    chat.unread = 0;
    chat.outgoing = message.outgoing;
    chat.presence = None;
    chat.top_message = message.id;
    chat.preview = app.display_text(&message.preview).to_owned();
    chat.preview_style = message.style.clone();
    chat.preview_thumbnail = message.thumbnail.clone();
    let id = chat.id;
    let avatar = (chat.kind == ChatKind::Saved)
        .then_some(&app.assets.saved)
        .or_else(|| app.avatar_for(id).filter(|_| !chat.marks.inaccessible));
    let icons = row_icons(ui.ctx());
    let (response, _, _) = chat_row(
        ui,
        app,
        &chat,
        false,
        Local::now(),
        false,
        false,
        None,
        &icons,
        ChatRowStyle {
            title: &crate::ayu::filters::display_text(app.chat_display_title(&chat), app.ayu.filter_zalgo),
            avatar,
            fallback: if app.ayu.streamer_mode || avatar.is_some() {
                None
            } else {
                crate::ui::cached_fallback_texture(ui.ctx(), id, app.ayu.avatar_corners)
            },
            pinned: &app.assets.pinned,
            archive: &app.assets.archive,
            streamer: app.ayu.streamer_mode,
            preview_sender: (!scoped || source.broadcast).then_some(message.prefix.as_deref()).flatten(),
            archive_preview: None,
            read: message.outgoing && source.outbox_read(message.id),
            counter: None,
            show_pin: false,
            album: None,
            avatar_corners: app.ayu.avatar_corners,
            stories: Default::default(),
            single_corner_radius: app.ayu.single_corner_radius,
            forum_topics: None,
            direct_topics: None,
            result: Some(message),
            key_hover,
            tags: Vec::new(),
            peer_query: None,
        },
    );
    if id != 0 && ui.is_rect_visible(response.rect) {
        app.request_avatar(id);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn chat_list(ui: &mut egui::Ui, app: &mut RAyugramApp, action: &mut Vec<MainAction>) {
    if let Some(folder)=crate::ui::dialog_quick::folder_swipe(ui,app) {
        action.push(MainAction::SelectFilter(folder));
    }
    if let Some(req) = crate::ui::dialog_quick::confirmation(ui, app) {
        action.push(MainAction::DialogQuick(req));
    }
    if app.visible_chats.is_empty() {
        app.set_dialog_avatar_viewport(0..0);
        if app.show_archive {return;}
        use crate::telegram::store_settings::bot_payments::label;
        let filter=app.active_filter_id;
        let (phrase,link)=if app.loading_chats || app.has_more_chats {
            (label("lng_contacts_loading",0,"Загрузка...", &[]),None)
        }else if filter!=0{
            (label("lng_no_chats_filter",0,"В этой папке пока нет чатов.", &[]),Some(label("lng_filters_context_edit",0,"Настроить папку",&[])))
        }else{
            (label("lng_no_chats",0,"Здесь будут Ваши чаты", &[]),Some(label("lng_add_contact_button",0,"Добавить контакт",&[])))
        };
        ui.add_space(if link.is_some(){53.}else{71.});
        ui.vertical_centered(|ui|{
            ui.label(RichText::new(phrase).size(13.).color(palette_color("windowSubTextFg")));
            if let Some(link)=link.filter(|_|!app.ayu.streamer_mode) {
                ui.add_space(18.);
                if ui.link(RichText::new(link).size(13.).color(palette_color("windowActiveTextFg"))).clicked() {
                    if filter!=0 {
                        use crate::ui::settings_folders::manage;
                        manage::apply(app,manage::Action::Edit(filter),false);
                    }else{
                        use crate::ui::directory;
                        directory::open(app,directory::Page::Add);
                    }
                }
            }
        });
        return;
    }
    let height = ui.available_height().max(100.0);
    let now = Local::now();
    let icons = row_icons(ui.ctx());
    let active_filter = app
        .filters
        .iter()
        .find(|filter| filter.id == app.active_filter_id);
    let chats = app
        .chats
        .iter()
        .chain(&app.archived_chats)
        .map(|chat| (chat.id, chat))
        .collect::<HashMap<_, _>>();
    ui.spacing_mut().item_spacing.y = 0.0;
    let forum_row = |id| !app.ayu.streamer_mode && chats.get(&id).is_some_and(|chat| chat.forum);
    let direct_preview = |id| chats.get(&id).and_then(|chat| crate::ui::direct_topics::preview(app, chat));
    use crate::ui::archive_preferences::{layout,menu};
    let compact_archive=layout(app).collapsed;
    let mut offsets = Vec::with_capacity(app.visible_chats.len() + 1);
    offsets.push(0.);
    for &id in &app.visible_chats {
        let tagged = folders::tags(app, id).next().is_some();
        let height = if id==ARCHIVE_ROW_ID && compact_archive {menu::COMPACT_HEIGHT} else {
            folders::row_height(forum_row(id) || direct_preview(id).is_some(), tagged)
        };
        offsets.push(offsets.last().copied().unwrap() + height);
    }
    let mut context = None;
    let mut archive_response = None;
    let mut refresh_topics = Vec::new();
    let mut refresh_albums = Vec::new();
    let mut refresh_direct = Vec::new();
    let mut visible = 0..0;
    let output = crate::ui::scroll::vertical(
        ui,
        ("dialogs", ui.ctx().viewport_id(), app.show_archive, app.active_filter_id),
        false,
    )
    .max_height(height)
    .show_viewport(ui, |ui, viewport| {
        ui.set_height(*offsets.last().unwrap());
        if let Some(target) = search::take_reveal(ui,app)
            && let Some(index) = app.visible_chats.iter().position(|id| *id == target)
        {
            let y = ui.max_rect().top();
            let target_rect = Rect::from_x_y_ranges(ui.max_rect().x_range(),
                y+offsets[index]..=y+offsets[index+1]);
            ui.scroll_to_rect(target_rect,None);
        }
        let first = offsets
            .partition_point(|y| *y <= viewport.min.y)
            .saturating_sub(1)
            .min(app.visible_chats.len());
        let last = offsets
            .partition_point(|y| *y < viewport.max.y)
            .min(app.visible_chats.len());
        visible = first.min(last)..last;
        // AyuGram's preloadRowsData and visibleTopBottomUpdated use three screenfuls.
        let preload_bottom = viewport.max.y + 3. * viewport.height();
        let preload_end = offsets
            .partition_point(|y| *y < preload_bottom)
            .min(app.visible_chats.len());
        let bounds = Rect::from_x_y_ranges(
            ui.max_rect().x_range(),
            ui.max_rect().top() + offsets[first]..=ui.max_rect().top() + offsets[last.max(first)],
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(bounds), |ui| {
            ui.skip_ahead_auto_ids(first);
            for index in first..last {
                let id = app.visible_chats[index];
                if id == ARCHIVE_ROW_ID {
                    let (chat, names) = archive_summary(app);
                    let response=if compact_archive {menu::collapsed(ui,app)}else{chat_row(
                        ui,
                        app,
                        &chat,
                        app.show_archive && app.selected_chat.is_none(),
                        now,
                        true,
                        false,
                        None,
                        &icons,
                        ChatRowStyle {
                            title: &chat.title,
                            avatar: None,
                            pinned: &app.assets.pinned,
                            archive: &app.assets.archive,
                            fallback: None,
                            streamer: app.ayu.streamer_mode,
                            preview_sender: None,
                            archive_preview: Some(names),
                            read: false,
                            counter: chat_counter(&chat, None),
                            show_pin: false,
                            album: None,
                            avatar_corners: app.ayu.avatar_corners,
                            stories: app.dialog_story_counts(id),
                            single_corner_radius: app.ayu.single_corner_radius,
                            forum_topics: None,
                            direct_topics: None,
                            result: None,
                        key_hover: None,
                            tags: Vec::new(),
                            peer_query: None,
                        },
                    ).0};
                    let mut separate=false;
                    if response.clicked() {
                        let chosen=if compact_archive {MainAction::Select(id)} else {row_action(app,&chat,&response)};
                        separate=matches!(chosen,MainAction::Select(_)) && ui.input(|i|i.modifiers.ctrl);
                        if !separate {action.push(chosen);}
                    }
                    archive_response=Some((response,separate));
                    continue;
                }
                let Some(chat) = chats.get(&id).copied() else {
                    continue;
                };
                if forum_row(id) {
                    refresh_topics.push((id, chat.top_message, chat.unread));
                } else if chat.direct_messages && !app.ayu.streamer_mode {
                    refresh_direct.push((id, chat.top_message, chat.unread));
                }
                if !app.ayu.streamer_mode
                    && !app.drafts.get(&id).is_some_and(|s| !s.trim().is_empty())
                    && let Some(key) = crate::telegram::dialog_album::Key::for_chat(chat)
                {
                    refresh_albums.push(key);
                }
                let first_shape = crate::ui::dialog_quick::paint_start(ui);
                let show_pin = if app.active_filter_id == 0 || app.show_archive {
                    chat.pinned
                } else {
                    active_filter.is_some_and(|filter| filter.pinned_index(id).is_some())
                };
                let (response, topic, direct_topic) =
                    paint_dialog(ui, app, chat, now, &icons, show_pin, |sender| {
                        chats.get(&sender).map(|chat| chat.title.as_str())
                    });
                if super::preview::row(ui, app, chat, &response) {
                    continue;
                }
                if super::entry_menu::wants(&response, app, chat.id) {
                    context = Some((Chat::clone(chat), response.clone()));
                }
                let (swiped, requested) =
                    crate::ui::dialog_quick::row(ui, app, chat, &response, first_shape);
                if let Some(req) = requested {
                    action.push(MainAction::DialogQuick(req));
                }
                if !swiped && let Some(topic) = direct_topic {
                    action.push(MainAction::SelectDirectTopic(id, topic));
                } else if !swiped && let Some(topic) = topic {
                    action.push(MainAction::SelectForumTopic(id, topic));
                } else if !swiped && response.clicked() {
                    action.push(row_action(app, chat, &response));
                }
                app.request_avatar(id);
            }
            for &id in &app.visible_chats[last..preload_end.max(last)] {
                if chats.get(&id).is_some_and(|chat| chat.kind != ChatKind::Saved) {
                    app.request_avatar(id);
                }
            }
            if app.has_more_chats
                && !app.show_archive
                && !app.loading_chats
                && preload_end >= app.visible_chats.len()
            {
                action.push(MainAction::LoadMoreChats);
            }
        });
    });
    if let Some((response,separate))=archive_response {
        if separate {
            app.open_peer_window(ARCHIVE_ROW_ID);
        }
        menu::show(ui,&response,app,menu::Origin::List);
    }
    if let Some((chat, response)) = context {
        super::entry_menu::dialog(&response, app, &chat);
    }
    app.set_dialog_avatar_viewport(visible);
    for (id, top, unread) in refresh_direct {
        crate::ui::direct_topics::prefetch(app, id, top, unread);
    }
    for key in refresh_albums {
        app.request_dialog_album(key);
    }
    for (id, top, unread) in refresh_topics {
        app.request_forum_preview(id, top, unread);
    }
    crate::ui::scroll::overlay(ui, &output, crate::ui::scroll::Kind::ChatList);
    search::sync_story_scroll(ui, app, &output);
    search::results::to_top(ui,&output);
}

struct ArchiveNames<'a> {
    shown: Vec<(&'a str, bool)>,
    remaining: usize,
}

// data_folder.cpp: reorderLastHistories / ComposeFolderListEntryText.
fn archive_summary(app: &RAyugramApp) -> (Chat, ArchiveNames<'_>) {
    const SHOWN: usize = 8;
    let chats = &app.archived_chats;
    let pins = chats.partition_point(|chat| chat.pinned || chat.pin_order.is_some());
    let mut recent: Vec<_> = chats.iter().take(pins + SHOWN).collect();
    recent.sort_by_key(|chat| std::cmp::Reverse(chat.dialog_timestamp()));
    recent.truncate(if chats.len() == SHOWN + 1 {
        SHOWN - 1
    } else {
        SHOWN
    });
    let unread = |chat: &Chat| chat_counter(chat, app.filter_dialogs.get(&chat.id)).is_some();
    let names = ArchiveNames {
        remaining: chats.len() - recent.len(),
        shown: recent
            .into_iter()
            .map(|chat| (chat.title.as_str(), unread(chat)))
            .collect(),
    };
    let preview = if chats.is_empty() {
        let (total, unread) = app.archive_story_counts();
        if unread > 0 {
            let noun = super::plural_ru(
                unread as i32,
                "новая история",
                "новые истории",
                "новых историй",
            );
            format!("{unread} {noun}")
        } else if total > 0 {
            let noun = super::plural_ru(total as i32, "история", "истории", "историй");
            format!("{total} {noun}")
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    let folder = Chat {
        id: ARCHIVE_ROW_ID,
        title: if app.show_archive {
            "Назад к чатам".to_owned()
        } else {
            "Архив".to_owned()
        },
        username: None,
        kind: ChatKind::Archive,
        preview,
        top_message: 0,
        preview_sender: None,
        preview_sender_id: None,
        preview_style: Default::default(),
        name_color: None,
        preview_thumbnail: None,
        timestamp: 0,
        unread: chats.iter().filter(|chat| unread(chat)).count() as i32,
        outgoing: false,
        pinned: false,
        bot: false,
        bot_has_main_app: false,
        marks: Default::default(),
        pin_order: None,
        read_outbox_max_id: 0,
        verified: false,
        scam: false,
        fake: false,
        presence: None,
        members_count: None,
        broadcast: false,
        forum: false,
        community: false,
        direct_messages: false,
        auto_translation: false,
    };
    (folder, names)
}

impl ArchiveNames<'_> {
    fn layout(&self, width: f32, normal: Color32, highlighted: Color32) -> egui::text::LayoutJob {
        let mut job = egui::text::LayoutJob {
            wrap: egui::text::TextWrapping::truncate_at_width(width),
            break_on_newline: false,
            ..Default::default()
        };
        let base = egui::TextFormat::simple(FontId::proportional(13.0), normal);
        let unread = egui::TextFormat::simple(semibold(13.0), highlighted);
        for (i, &(name, emphasized)) in self.shown.iter().enumerate() {
            if i > 0 {
                job.append(", ", 0.0, base.clone());
            }
            job.append(
                name,
                0.0,
                if emphasized {
                    unread.clone()
                } else {
                    base.clone()
                },
            );
        }
        if self.remaining > 0 {
            let count = self.remaining as i32;
            let noun = super::plural_ru(count, "чат", "чата", "чатов");
            job.append(&format!(" и ещё {count} {noun}"), 0.0, base);
        }
        job
    }
}

#[cfg(test)]
#[test]
fn archive_preview_orders_names_by_message_date_and_emphasizes_unread() {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let (template, _) = archive_summary(&app);
    app.archived_chats = (1..=9)
        .map(|id| Chat {
            id,
            title: format!("Чат {id}"),
            timestamp: id,
            unread: if id == 9 { 12 } else { 0 },
            pinned: id == 1,
            ..template.clone()
        })
        .collect();
    crate::chat_ordering::sort_chats(&mut app.archived_chats);
    let (folder, names) = archive_summary(&app);
    assert_eq!(folder.unread, 1);
    assert_eq!(names.remaining, 2);
    assert_eq!(names.shown.first(), Some(&("Чат 9", true)));
    assert_eq!(names.shown.last(), Some(&("Чат 3", false)));
    let job = names.layout(150.0, Color32::GRAY, Color32::WHITE);
    assert_eq!(job.wrap.max_rows, 1);
    assert_eq!(job.sections[0].format.font_id, semibold(13.0));
    assert_eq!(job.sections.last().unwrap().format.color, Color32::GRAY);
    assert!(job.text.ends_with("Чат 3 и ещё 2 чата"));
}

#[derive(Clone)]
struct InlineThumbnail {
    pixels: Arc<[u8]>,
    texture: TextureHandle,
}

/// The personal-channel row uses the same small arrow and thumbnail as a dialog.
pub(crate) fn paint_post_prefix(ui: &egui::Ui, start: Pos2, chat: Option<&Chat>, forwarded: bool) -> f32 {
    let thumbnail = chat.and_then(|c| inline_thumbnail(ui.ctx(), c));
    let mut skip = 0.;
    if forwarded {
        paint_icon(ui.painter(), &row_icons(ui.ctx()).forwarded,
            Rect::from_min_size(start - Vec2::new(0., 8.), Vec2::splat(16.)), palette_color("dialogsTextFg"));
        skip += if thumbnail.is_some() { 18. } else { 17. };
    }
    if let Some(texture) = thumbnail {
        let rect = Rect::from_min_size(start + Vec2::new(skip, -8.), Vec2::splat(16.));
        ui.painter().add(egui::epaint::RectShape::filled(rect, 2., Color32::WHITE)
            .with_texture(texture.id(), Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.))));
        skip += 19.;
    }
    skip
}

fn inline_thumbnail(ctx: &egui::Context, chat: &Chat) -> Option<TextureHandle> {
    let thumbnail = chat.preview_thumbnail.as_ref()?;
    if chat.top_message > 0 && thumbnail.message_id != chat.top_message {
        return None;
    }
    Some(inline_texture(ctx, chat.id, thumbnail))
}

// Scoped search can borrow an author's avatar. Always address thumbnails
// by their source dialog, even when several rows share the same author.
fn inline_texture(ctx: &egui::Context, dialog: i64, thumbnail: &crate::model::ChatPreviewThumbnail) -> TextureHandle {
    let pixels = &thumbnail.pixels;
    let id = egui::Id::unique(("dialog-thumbnail", dialog, thumbnail.message_id));
    if let Some(cached) = ctx.data(|data| data.get_temp::<InlineThumbnail>(id))
        && cached.pixels == *pixels
    {
        return cached.texture;
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([CHAT_PREVIEW_SIDE; 2], pixels);
    let texture = ctx.load_texture("dialog-thumbnail", image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|data| {
        data.insert_temp(
            id,
            InlineThumbnail {
                pixels: Arc::clone(pixels),
                texture: texture.clone(),
            },
        )
    });
    texture
}

struct ChatRowStyle<'a> {
    title: &'a str,
    avatar: Option<&'a egui::TextureHandle>,
    fallback: Option<egui::TextureHandle>,
    pinned: &'a egui::TextureHandle,
    archive: &'a egui::TextureHandle,
    streamer: bool,
    preview_sender: Option<&'a str>,
    archive_preview: Option<ArchiveNames<'a>>,
    read: bool,
    counter: Option<i32>,
    show_pin: bool,
    album: Option<&'a crate::telegram::dialog_album::Preview>,
    avatar_corners: i32,
    stories: crate::media::stories::StoryCounts,
    single_corner_radius: bool,
    forum_topics: Option<&'a crate::telegram::forum_preview::Preview>,
    direct_topics: Option<&'a [crate::telegram::saved::Source]>,
    result: Option<&'a crate::telegram::search::MessageHit>,
    key_hover: Option<bool>,
    tags: Vec<(&'a str, i32)>,
    peer_query: Option<&'a str>,
}

fn chat_row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    selected: bool,
    now: chrono::DateTime<Local>,
    muted_chat: bool,
    mute_icon: bool,
    draft: Option<&str>,
    icons: &RowIcons,
    style: ChatRowStyle<'_>,
) -> (Response, Option<i32>, Option<i64>) {
    let ChatRowStyle {
        title,
        avatar,
        fallback,
        pinned,
        archive,
        streamer,
        preview_sender,
        archive_preview,
        read,
        counter,
        show_pin,
        album,
        avatar_corners,
        stories,
        single_corner_radius,
        forum_topics,
        direct_topics,
        result,
        key_hover,
        tags,
        peer_query,
    } = style;
    let message_result = result.is_some();
    let join = chat.join_notice().filter(|_| !message_result && peer_query.is_none());
    let preview_sender = preview_sender.filter(|_| join.is_none());
    let album = album.filter(|_| join.is_none());
    let forum = chat.forum && !streamer && !message_result && peer_query.is_none();
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(
            ui.available_width(),
            folders::row_height(forum || direct_topics.is_some(), !tags.is_empty()),
        ),
        Sense::click(),
    );
    if !ui.is_rect_visible(rect) {
        return (response, None, None);
    }
    let painter = ui.painter().with_clip_rect(rect);
    let fallback = if streamer { None } else { fallback };
    let avatar = if streamer { None } else { avatar };
    let title_text = if streamer { "…" } else { title };
    if selected {
        painter.rect_filled(
            rect,
            0.0,
            if response.is_pointer_button_down_on() {
                palette_color("dialogsRippleBgActive")
            } else {
                palette_color("dialogsBgActive")
            },
        );
    } else if response.is_pointer_button_down_on() {
        painter.rect_filled(rect, 0.0, palette_color("dialogsRippleBg"));
    } else if key_hover.unwrap_or_else(|| response.hovered()) {
        painter.rect_filled(rect, 0.0, palette_color("dialogsBgOver"));
    }

    if !tags.is_empty() {
        folders::paint_tags(ui, rect, &tags, forum || direct_topics.is_some(), selected);
    }
    let avatar_center = Pos2::new(rect.left() + 33.0, rect.top() + 31.0);
    let has_stories = !streamer && stories.total > 0;
    let photo_size = if has_stories { 40.0 } else { 46.0 };
    let photo_rect = Rect::from_center_size(avatar_center, Vec2::splat(photo_size));
    if chat.kind == ChatKind::Archive {
        painter.circle_filled(
            avatar_center,
            photo_size / 2.0,
            palette_color("historyPeerArchiveUserpicBg"),
        );
        paint_icon(
            &painter,
            archive,
            Rect::from_center_size(avatar_center, Vec2::splat(24.0 * photo_size / 46.0)),
            Color32::WHITE,
        );
    } else if let Some(texture) = avatar.or(fallback.as_ref()) {
        if chat.direct_messages && !single_corner_radius {
            paint_monoforum(&painter, texture, photo_rect);
        } else if chat.forum && !single_corner_radius {
            crate::ui::avatar::paint_forum(&painter,texture,photo_rect);
        } else {
            paint_icon(&painter, texture, photo_rect, Color32::WHITE);
        }
        if chat.marks.inaccessible && !streamer {
            crate::ui::avatar::paint_inaccessible(&painter, photo_rect);
        } else if avatar.is_none() {
            paint_letter(&painter, photo_rect, title_text, Color32::WHITE);
        }
    }
    if has_stories {
        let rounding = if chat.forum && !single_corner_radius {
            46.0 * 0.3
        } else {
            search::avatar_rounding(avatar_corners, 46.0)
        };
        search::paint_story_outline(
            &painter,
            Rect::from_center_size(avatar_center, Vec2::splat(46.0)),
            rounding,
            stories,
            selected,
            false,
        );
        if stories.live {
            let label = painter.layout_no_wrap("ЭФИР".into(), semibold(8.0), Color32::WHITE);
            let badge = Rect::from_center_size(
                avatar_center + egui::vec2(0.0, 23.0),
                egui::vec2(label.size().x + 6.0, 11.0),
            );
            painter.rect_filled(badge, 5.0, palette_color("attentionButtonFg"));
            painter.galley(badge.center() - label.size() / 2.0, label, Color32::WHITE);
        }
    }
    if !streamer
        && chat.is_online()
        && chat.kind == ChatKind::Private
        && let Some(corners) = AvatarCorners::new(avatar_corners, DEFAULT_AVATAR_CORNERS)
            .or_else(|| AvatarCorners::new(DEFAULT_AVATAR_CORNERS, DEFAULT_AVATAR_CORNERS))
    {
        let ring = if selected {
            palette_color("dialogsBgActive")
        } else if response.hovered() {
            palette_color("dialogsBgOver")
        } else {
            palette_color("windowBg")
        };
        paint_online_badge(
            &painter,
            Rect::from_center_size(avatar_center, Vec2::splat(46.0)),
            corners,
            if selected {
                Color32::WHITE
            } else {
                palette_color("dialogsOnlineBadgeFg")
            },
            ring,
        );
    }

    if !streamer && !message_result && chat.marks.call_not_empty
        && !chat.marks.subscribed && grammers_session::types::PeerId::from_bot_api_dialog_id(chat.id)
            .is_some_and(|id|id.kind()==grammers_session::types::PeerKind::Channel)
        && let Some(corners) = AvatarCorners::new(avatar_corners, DEFAULT_AVATAR_CORNERS)
            .or_else(|| AvatarCorners::new(DEFAULT_AVATAR_CORNERS, DEFAULT_AVATAR_CORNERS))
    {
        let ring = palette_color(if selected {"dialogsBgActive"} else if key_hover.unwrap_or_else(||response.hovered()) {"dialogsBgOver"} else {"dialogsBg"});
        crate::ui::calls::live::badge(&painter,app.account.id,chat.id,avatar_center,corners,selected,ring);
    }
    if !streamer && !message_result && community_badge(chat) {
        let background = if selected {
            palette_color("dialogsBgActive")
        } else if key_hover.unwrap_or_else(|| response.hovered()) {
            palette_color("dialogsBgOver")
        } else {
            palette_color("dialogsBg")
        };
        paint_community_badge(&painter, avatar_center, background);
    }
    let hover = key_hover.unwrap_or_else(|| response.hovered());
    let row_color = |normal, over, active| {
        palette_color(if selected {
            active
        } else if hover {
            over
        } else {
            normal
        })
    };
    let text_color = row_color("dialogsNameFg", "dialogsNameFgOver", "dialogsNameFgActive");
    let muted = row_color("dialogsTextFg", "dialogsTextFgOver", "dialogsTextFgActive");
    let service = row_color(
        "dialogsTextFgService",
        "dialogsTextFgServiceOver",
        "dialogsTextFgServiceActive",
    );
    let date_color = row_color("dialogsDateFg", "dialogsDateFgOver", "dialogsDateFgActive");
    let date = if peer_query.is_none(){format_list_time(chat.dialog_timestamp(),now)}else{String::new()};
    let date_galley = painter.layout_no_wrap(date, FontId::proportional(13.0), date_color);
    let date_visible = date_galley.size().x > 0.0;
    let date_left = rect.right() - DIALOG_PADDING_RIGHT - date_galley.size().x;

    let mut name_left = rect.left() + DIALOG_NAME_LEFT;
    let type_icon = if streamer || chat.kind == ChatKind::Archive {
        None
    } else if chat.bot && matches!(chat.kind, ChatKind::Private | ChatKind::Saved) {
        Some((&icons.bot, 16.0, 11.0, 1.0, 3.0))
    } else if chat.broadcast {
        Some((&icons.channel, 12.0, 11.0, 3.0, 4.0))
    } else if chat.forum {
        Some((&icons.forum, 19.0, 10.0, 1.0, 4.0))
    } else if !chat.direct_messages && matches!(chat.kind, ChatKind::Group | ChatKind::Channel) {
        Some((&icons.chat, 16.0, 10.0, 1.0, 4.0))
    } else {
        None
    };
    let marks = crate::ui::peer_list_badges::Title::row(app, chat, streamer, hover, selected);
    let name_top = rect.top() + DIALOG_NAME_TOP;
    if let Some(skip) = marks.leading(ui, app, Pos2::new(name_left, name_top)) {
        name_left += skip;
    } else if let Some((texture, width, height, offset_x, offset_y)) = type_icon {
        paint_icon(
            &painter,
            texture,
            Rect::from_min_size(
                Pos2::new(
                    name_left + offset_x,
                    rect.top() + DIALOG_NAME_TOP + offset_y,
                ),
                Vec2::new(width, height),
            ),
            text_color,
        );
        // style::icon::width includes its left padding (dialogsChatTypeSkip follows it).
        name_left += offset_x + width + 3.0;
    }
    let send_icon = if peer_query.is_none() && !streamer && draft.is_none() && join.is_none() && chat.outgoing && chat.kind != ChatKind::Saved
    {
        Some(if read {
            (&icons.received, 17.0)
        } else {
            (&icons.sent, 12.0)
        })
    } else {
        None
    };
    let send_skip = send_icon.map_or(0.0, |_| 20.0);
    // PaintRowTopRight reserves the date before measuring the title
    // and badge. Elide the name first even next to the messages label.
    let title_right = (if date_visible {
        date_left - DIALOG_DATE_SKIP
    } else {
        rect.right() - DIALOG_PADDING_RIGHT
    }) - send_skip;
    // dialogs_layout.style: 8px mask and dialogsMuteIconSkip (4px).
    let title_width = (title_right - name_left - if mute_icon { 12. } else { 0. }).max(0.0);
    let name_bounds = Rect::from_min_size(Pos2::new(name_left, name_top), Vec2::new(title_width, 22.));
    let used = marks.paint(ui, app, name_bounds, title_text, text_color);
    if mute_icon && used > 0. {
        let icon = crate::ui::appearance::source_texture(ui,
            include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_mute.png"));
        let x = name_left + used + 4.;
        paint_icon(&painter, &icon, Rect::from_min_size(
            Pos2::new(x, name_top + 5.), Vec2::splat(8.)),
            row_color("dialogsUnreadBgMuted", "dialogsUnreadBgMutedOver", "dialogsUnreadBgMutedActive"));
    }
    if let Some(query) = peer_query {
        search::paint_handle(ui,rect,chat,query,selected,streamer);
        return (response, None, None);
    }
    if date_visible && date_galley.size().x > 0.0 {
        painter.galley(
            Pos2::new(date_left, rect.top() + 10.0),
            date_galley,
            date_color,
        );
    }
    if let Some((texture, width)) = send_icon {
        paint_icon(
            &painter,
            texture,
            Rect::from_min_size(
                Pos2::new(
                    date_left - DIALOG_DATE_SKIP - send_skip + (20.0 - width),
                    rect.top() + 14.0,
                ),
                Vec2::new(width, 10.0),
            ),
            row_color(
                "dialogsSentIconFg",
                "dialogsSentIconFgOver",
                "dialogsSentIconFgActive",
            ),
        );
    }

    let unread = counter.filter(|_| !streamer && draft.is_none()).map(|count| {
        let text = if count > 0 {
            count.to_string()
        } else {
            String::new()
        };
        let text_width = painter
            .layout_no_wrap(text.clone(), semibold(12.0), Color32::WHITE)
            .size()
            .x;
        (
            text,
            (text_width + 2.0 * DIALOG_UNREAD_PADDING).max(DIALOG_UNREAD_HEIGHT),
        )
    });
    let open_app = !message_result && main_app_available(chat, counter, streamer);
    let pin = !streamer && unread.is_none() && show_pin && !open_app;
    let trailing_width = unread
        .as_ref()
        .map_or(if open_app { 81.0 } else if pin { 25.0 } else { 0.0 }, |(_, width)| {
            *width + DIALOG_UNREAD_PADDING
        });
    let mut preview_rect = Rect::from_min_max(
        Pos2::new(
            rect.left() + DIALOG_NAME_LEFT,
            rect.top()
                + if forum || direct_topics.is_some() {
                    FORUM_TOPIC_TOP + FORUM_TOPIC_HEIGHT
                } else if !tags.is_empty() {
                    30.
                } else {
                    DIALOG_TEXT_TOP
                },
        ),
        Pos2::new(
            rect.right() - DIALOG_PADDING_RIGHT - trailing_width,
            rect.bottom() - 4.0,
        ),
    );
    let topics_line = Rect::from_min_max(
        Pos2::new(preview_rect.left(), rect.top() + FORUM_TOPIC_TOP),
        Pos2::new(
            preview_rect.right(),
            rect.top() + FORUM_TOPIC_TOP + FORUM_TOPIC_HEIGHT,
        ),
    );
    let topic_click = if forum && draft.is_none() {
        preview_rect.max.x = rect.right() - DIALOG_PADDING_RIGHT;
        paint_forum_topics(
            ui,
            &painter,
            chat,
            topics_line,
            forum_topics,
            text_color,
            muted,
            selected,
            response.hovered(),
        )
    } else {
        None
    };
    let mut direct_topic_click = None;
    let preview_color = muted;
    if let Some(names) = archive_preview.filter(|names| !streamer && !names.shown.is_empty()) {
        let job = names.layout(preview_rect.width().max(0.0), preview_color, text_color);
        let galley = painter.layout_job(job);
        painter
            .with_clip_rect(preview_rect)
            .galley(preview_rect.min, galley, preview_color);
    } else {
        let preview_font = FontId::proportional(13.0);
        let join_style = crate::model::ChatPreviewText { service: true, ..Default::default() };
        let (preview, style) = match (join, album) {
            (Some(notice), _) => (&notice.text, &join_style),
            (_, Some(album)) => (&album.text, &album.style),
            _ => (&chat.preview, &chat.preview_style),
        };
        let images = if streamer || draft.is_some() || peer_query.is_some() || join.is_some() {
            &[][..]
        } else if let Some(album) = album {
            album.images.as_slice()
        } else if chat.top_message > 0 && chat.preview_thumbnail.as_ref().is_some_and(|t| t.message_id != chat.top_message) {
            &[]
        } else {
            chat.preview_thumbnail.as_slice()
        };
        let (prefix, prefix_color, body) = if streamer {
            (String::new(), preview_color, "…".to_owned())
        } else if let Some(draft) = draft {
            (
                "Черновик".to_owned(),
                if selected {
                    palette_color("dialogsDraftFgActive")
                } else {
                    palette_color("dialogsDraftFg")
                },
                format!(": {draft}"),
            )
        } else if let Some(sender) = preview_sender {
            let ink = if direct_topics.is_some() { text_color } else { service };
            (format!("{sender}:"), ink, format!(" {preview}"))
        } else {
            (String::new(), preview_color, preview.clone())
        };
        let media_style = !streamer && draft.is_none() && style.service;
        let label = media_style && style.label_end.is_some();
        let preview_color = if media_style && !label { service } else { preview_color };
        let prefix_width = emoji_width(ui, &prefix, &preview_font, prefix_color);
        if let Some(rows) = direct_topics {
            let extra = if style.forwarded || style.reply_to_story {
                16. + if style.forwarded { 1. } else { 4. } + if images.is_empty() { 0. } else { 1. }
            } else if !prefix.is_empty() && !images.is_empty() { 5. } else { 0. };
            let media = if !images.is_empty() { 18. * images.len() as f32 + 3. }
                else if media_style && style.icon.is_some() { 21. } else { 0. };
            let result = direct::paint(ui, app, chat, rows, &response, selected, topics_line,
                text_color, muted, |ui| prefix_width + extra + media
                    + emoji_width(ui, if media + extra > 0. { body.trim_start() } else { &body }, &preview_font, preview_color));
            direct_topic_click = result.clicked;
            preview_rect.max.x -= result.reserve;
        }
        let preview_painter = painter.with_clip_rect(preview_rect);
        let mut body_left = preview_rect.left() + prefix_width;
        let mut body = body.as_str();
        let forwarded = !streamer
            && draft.is_none()
            && (chat.preview_style.forwarded || chat.preview_style.reply_to_story)
            && preview_rect.right() - body_left > 16.0;
        if forwarded {
            paint_icon(
                &preview_painter,
                if chat.preview_style.forwarded { &icons.forwarded } else { &icons.reply_story },
                Rect::from_min_size(
                    Pos2::new(body_left, preview_rect.top() + 1.0),
                    Vec2::splat(16.0),
                ),
                if media_style && !selected { service } else { muted },
            );
            let text_skip = if chat.preview_style.forwarded { 1. } else { 4. };
            body_left += 16. + text_skip + if images.is_empty() { 0. } else { 1. };
            body = body.trim_start();
        }
        let thumbnail_skip = if prefix.is_empty() || forwarded {
            0.0
        } else {
            5.0
        };
        if !images.is_empty() && preview_rect.right() >= body_left + thumbnail_skip + 18.0 {
            body_left += thumbnail_skip;
            for meta in images {
                if preview_rect.right() < body_left + 18.0 {
                    break;
                }
                let texture = inline_texture(ui.ctx(), result.map_or(chat.id, |hit| hit.chat_id), meta);
                let image_rect = Rect::from_min_size(
                    Pos2::new(body_left, preview_rect.top() + 1.0),
                    Vec2::splat(16.0),
                );
                let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                let radius = if meta.round { 8. } else { 2. };
                preview_painter.add(
                    egui::epaint::RectShape::filled(image_rect, radius, Color32::WHITE)
                        .with_texture(texture.id(), uv),
                );
                if meta.play {
                    paint_icon(&preview_painter, &icons.mini_play, image_rect, palette_color("videoPlayIconFg"));
                }
                body_left += 18.0;
            }
            body_left += 3.0;
            body = body.trim_start();
        } else if media_style && let Some(icon) = style.icon {
            use crate::model::PreviewIcon;
            let texture = match icon {
                PreviewIcon::File => &icons.file,
                PreviewIcon::Audio => &icons.audio,
                PreviewIcon::Location => &icons.location,
                PreviewIcon::Contact => &icons.contact,
                PreviewIcon::Poll => &icons.poll,
                PreviewIcon::Giveaway => &icons.giveaway,
                PreviewIcon::VoiceCall => if chat.outgoing { &icons.call_outgoing }else{ &icons.call_incoming },
                PreviewIcon::VideoCall => if chat.outgoing { &icons.video_call_outgoing }else{ &icons.video_call_incoming },
            };
            let size = if icon == PreviewIcon::Giveaway { 16. } else { 18. };
            let icon_rect = Rect::from_min_size(
                Pos2::new(body_left, preview_rect.top() + (20. - size) * 0.5),
                Vec2::splat(size),
            );
            paint_icon(&preview_painter, texture, icon_rect, service);
            body_left += size + 3.;
            body = body.trim_start();
        }
        let body_width = (preview_rect.right() - body_left).max(0.0);
        paint_emoji_text(
            &preview_painter,
            ui,
            &prefix,
            &preview_font,
            prefix_color,
            preview_rect.left_top(),
        );
        let at = Pos2::new(body_left, preview_rect.top());
        if !streamer && draft.is_none()
            && (label || !style.spoilers.is_empty() || !style.formatting.is_empty()
                || result.is_some_and(|hit| !hit.highlights.is_empty()))
        {
            matches::paint(ui, &preview_painter, app, (chat.id, chat.top_message), style, result,
                preview, body, at, preview_color, service, body_width);
        } else {
            let body_text = ellipsize_emoji(ui, body, preview_font.clone(), preview_color, body_width);
            paint_emoji_text(&preview_painter, ui, &body_text, &preview_font, preview_color, at);
        }
    }

    if open_app {
        let badge = main_app_rect(rect);
        let (bg, fg) = if selected {
            (palette_color("windowFgActive"), palette_color("windowBgActive"))
        } else {
            let over = response.hover_pos().is_some_and(|p| badge.contains(p));
            (palette_color(if over { "activeButtonBgOver" } else { "activeButtonBg" }), palette_color("activeButtonFg"))
        };
        painter.rect_filled(badge, 10., bg);
        painter.text(badge.center(), egui::Align2::CENTER_CENTER, "Открыть", semibold(13.), fg);
    } else if let Some((text, width)) = unread {
        let badge = Rect::from_min_size(
            Pos2::new(
                rect.right() - DIALOG_PADDING_RIGHT - width,
                rect.top() + 33.5,
            ),
            Vec2::new(width, DIALOG_UNREAD_HEIGHT),
        );
        let (background, foreground) = if selected {
            if muted_chat {
                (palette_color("dialogsUnreadBgMutedActive"), Color32::WHITE)
            } else {
                (
                    palette_color("dialogsUnreadBgActive"),
                    palette_color("dialogsUnreadFgActive"),
                )
            }
        } else if muted_chat {
            (
                if response.hovered() {
                    palette_color("dialogsUnreadBgMutedOver")
                } else {
                    palette_color("dialogsUnreadBgMuted")
                },
                Color32::WHITE,
            )
        } else if response.hovered() {
            (palette_color("dialogsUnreadBgOver"), Color32::WHITE)
        } else {
            (palette_color("dialogsUnreadBg"), Color32::WHITE)
        };
        if text.is_empty() {
            painter.circle_filled(badge.center(), 4.0, background);
        } else {
            painter.rect_filled(badge, DIALOG_UNREAD_HEIGHT / 2.0, background);
            painter.text(
                badge.center(),
                Align2::CENTER_CENTER,
                text,
                semibold(12.0),
                foreground,
            );
        }
    } else if pin {
        paint_icon(
            &painter,
            pinned,
            Rect::from_min_size(
                Pos2::new(
                    rect.right() - DIALOG_PADDING_RIGHT - 20.0,
                    rect.top() + 34.0,
                ),
                Vec2::splat(20.0),
            ),
            if selected {
                palette_color("dialogsUnreadBgMutedActive")
            } else if response.hovered() {
                palette_color("dialogsUnreadBgMutedOver")
            } else {
                palette_color("dialogsUnreadBgMuted")
            },
        );
    }
    (
        response.on_hover_cursor(egui::CursorIcon::PointingHand),
        topic_click,
        direct_topic_click,
    )
}

fn paint_forum_topics(
    ui: &egui::Ui,
    painter: &egui::Painter,
    chat: &Chat,
    line: Rect,
    topics: Option<&crate::telegram::forum_preview::Preview>,
    name: Color32,
    preview: Color32,
    selected: bool,
    hovered: bool,
) -> Option<i32> {
    if line.width() < 10. {
        return None;
    }
    let painter = painter.with_clip_rect(line.expand2(Vec2::new(0., 1.)));
    let can_retry = topics.is_some_and(|preview| preview.pending.is_none());
    let Some(topics) = topics.and_then(|preview| preview.topics.as_deref()) else {
        painter.text(
            line.min,
            Align2::LEFT_TOP,
            if can_retry {
                "Темы недоступны"
            } else {
                "Загрузка…"
            },
            FontId::proportional(13.),
            preview,
        );
        return None;
    };
    if topics.is_empty() {
        painter.text(
            line.min,
            Align2::LEFT_TOP,
            "Нет тем",
            FontId::proportional(13.),
            preview,
        );
        return None;
    }
    let first = topics
        .iter()
        .position(|topic| topic.top_message == chat.top_message)
        .unwrap_or(0);
    let mut left = line.left();
    let mut opened = None;
    for (index, topic) in topics[first..].iter().chain(&topics[..first]).enumerate() {
        let jump = index == 0 && !selected && topic.unread && topic.top_message > 0;
        let color = if topic.unread { name } else { preview };
        let font = if topic.unread {
            semibold(13.)
        } else {
            FontId::proportional(13.)
        };
        let title = match &topic.icon {
            Some(icon) => format!("{icon} {}", topic.title),
            None => topic.title.clone(),
        };
        let available = (line.right() - left - if jump { 14. } else { 0. }).max(0.);
        if available < 10. {
            break;
        }
        let title = ellipsize_emoji(ui, &title, font.clone(), color, available);
        let width = emoji_width(ui, &title, &font, color).min(available);
        if jump {
            let pill = Rect::from_min_size(
                egui::pos2(left - 7., line.top() - 2.),
                Vec2::new(width + 21., 21.),
            );
            let button = ui.interact(
                pill.intersect(line.expand2(Vec2::new(7., 0.))),
                egui::Id::unique(("forum-topic-preview", chat.id, topic.id)),
                Sense::click(),
            );
            let bg = palette_color(if button.hovered() || hovered {
                "dialogsRippleBg"
            } else {
                "dialogsBgOver"
            });
            ui.painter_at(line.expand2(Vec2::new(8., 2.)))
                .rect_filled(pill, 11., bg);
            let arrow = crate::ui::assets::load_adaptive_mask(
                ui.ctx(),
                "forum-topic-jump",
                [
                    include_bytes!(
                        "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_topic_arrow.png"
                    ),
                    include_bytes!(
                        "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_topic_arrow@2x.png"
                    ),
                    include_bytes!(
                        "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_topic_arrow@3x.png"
                    ),
                ],
            );
            paint_icon(
                &painter,
                &arrow,
                Rect::from_min_size(
                    egui::pos2(left + width + 3., line.top() + 3.),
                    Vec2::new(8., 12.),
                ),
                preview,
            );
            if button
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                opened = Some(topic.id);
            }
        }
        paint_emoji_text(
            &painter,
            ui,
            &title,
            &font,
            color,
            egui::pos2(left, line.top()),
        );
        left += width + if jump { 22. } else { 8. };
    }
    opened
}

#[test]
fn forum_preview_opens_the_thread_instead_of_group_history() {
    use crate::telegram::forum_preview::{Preview, Topic};
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let mut room = super::tests::private_chat(42);
    room.kind = ChatKind::Group;
    room.forum = true;
    room.top_message = 117;
    room.unread = 5;
    room.preview = "Последнее сообщение в теме".into();
    app.chats.push(room);
    app.chats.push(super::tests::private_chat(66));
    let mut preview = Preview::new(std::time::Instant::now());
    preview.topics = Some(vec![
        Topic {
            id: 1,
            notify: None,
            title: "Общие вопросы".into(),
            icon: Some("#".into()),
            top_message: 112,
            unread: false,
        },
        Topic {
            id: 71,
            notify: None,
            title: "Обсуждения".into(),
            icon: Some("🔎".into()),
            top_message: 117,
            unread: true,
        },
    ]);
    app.forum_previews.insert(42, preview);
    let mut frame = |events| {
        let mut result = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000., 600.))),
                events,
                ..Default::default()
            },
            |ui| crate::ui::show_main_with_attach_callbacks(&mut app, ui, Default::default()),
        );
        result.textures_delta.clear();
        result
    };
    frame(vec![]);
    let out = frame(vec![]);
    let topic = ctx
        .read_response(egui::Id::unique(("forum-topic-preview", 42_i64, 71_i32)))
        .unwrap();
    assert!(out.shapes.iter().any(
        |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text.contains("Обсуждения"))
    ));
    let pos = topic.rect.center();
    for pressed in [true, false] {
        frame(vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
    }
    assert_eq!(app.selected_chat, Some(42));
    assert_eq!(app.forum.topic_id(42), Some(71));
    assert!(app.loading_messages.contains(&42));
}

pub(in crate::ui) fn emoji_layout(
    ui: &egui::Ui,
    text: &str,
    font: &FontId,
    color: Color32,
) -> std::sync::Arc<egui::Galley> {
    let job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font.clone(), color);
    ui.painter().layout_job(job)
}

fn emoji_width(ui: &egui::Ui, text: &str, font: &FontId, color: Color32) -> f32 {
    emoji_layout(ui, text, font, color).size().x
}

pub(in crate::ui) fn ellipsize_emoji(
    ui: &egui::Ui,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> String {
    let fits = |candidate: &str| emoji_width(ui, candidate, &font, color) <= max_width;
    if text.is_empty() || fits(text) {
        return text.to_owned();
    }
    use unicode_segmentation::UnicodeSegmentation;
    let boundaries: Vec<_> = text.grapheme_indices(true).map(|(byte, _)| byte).collect();
    let mut low = 0;
    let mut high = boundaries.len().saturating_sub(1);
    while low < high {
        let mid = (low + high).div_ceil(2);
        if fits(&format!("{}…", &text[..boundaries[mid]])) {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    format!("{}…", &text[..boundaries[low]])
}

#[cfg(test)]
#[test]
fn emoji_elision_preserves_grapheme_clusters() {
    let ctx = egui::Context::default();
    crate::ui::theme::install_theme(&ctx);
    let mut result = ctx.run_ui(Default::default(), |ui| {
        let font = FontId::proportional(13.0);
        let text = "A🏳️‍🌈B";
        let width = emoji_width(ui, "A…", &font, palette_color("windowFg")) + 2.0;
        assert_eq!(
            ellipsize_emoji(ui, text, font, palette_color("windowFg"), width),
            "A…"
        );
    });
    result.textures_delta.clear();
}

#[cfg(test)]
#[test]
fn splitter_drags_when_main_panel_occupies_adjacent_area() {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let width = 1000.0;
    let initial = (width * app.dialogs_width_ratio()).round();
    let press = Pos2::new(initial + 3.0, 200.0);
    let drag = press + Vec2::new(90.0, 0.0);
    let primary = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    for events in [
        vec![],
        vec![egui::Event::PointerMoved(press)],
        vec![primary(press, true)],
        vec![egui::Event::PointerMoved(drag)],
        vec![primary(drag, false)],
    ] {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 600.0))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            crate::ui::show_main_with_attach_callbacks(
                &mut app,
                ui,
                crate::ui::AttachCallbacks::default(),
            );
        });
        output.textures_delta.clear();
    }
    assert_eq!((width * app.dialogs_width_ratio()).round(), initial + 90.0);
}
fn paint_emoji_text(
    painter: &egui::Painter,
    ui: &egui::Ui,
    text: &str,
    font: &FontId,
    color: Color32,
    pos: Pos2,
) {
    let galley = emoji_layout(ui, text, font, color);
    painter.galley(pos, galley, color);
}

pub(crate) fn ellipsize(ui: &egui::Ui, text: &str, font: FontId, max_width: f32) -> String {
    let fits = |candidate: String| {
        ui.painter()
            .layout_no_wrap(candidate, font.clone(), palette_color("windowFg"))
            .size()
            .x
            <= max_width
    };
    if fits(text.to_owned()) {
        return text.to_owned();
    }
    let mut low = 0;
    let mut high = text.chars().count();
    while low < high {
        let middle = (low + high).div_ceil(2);
        let candidate = format!("{}…", text.chars().take(middle).collect::<String>());
        if fits(candidate) {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    format!("{}…", text.chars().take(low).collect::<String>())
}

#[test]
fn linked_community_hit_area_routing_and_badge_priority() {
    let mut app = RAyugramApp::isolated(&egui::Context::default());
    let mut chat = crate::app::test_dialog(81);
    let id = -1_000_000_000_103;
    chat.marks.linked_community = Some(id);
    assert!(community_badge(&chat));
    for x in [0., 33., 51., 67.99] {
        assert!(matches!(avatar_action(&app, &chat, 260., Some(x)),
            MainAction::LinkedCommunity { id: dest, member: 81 } if dest == id));
    }
    for (width, x) in [(66., Some(33.)), (260., None), (260., Some(-1.)), (260., Some(68.))] {
        assert!(matches!(avatar_action(&app, &chat, width, x), MainAction::Select(81)));
    }
    app.ayu.streamer_mode = true;
    assert!(matches!(avatar_action(&app, &chat, 260., Some(51.)), MainAction::Select(81)));
    chat.marks.subscribed = true;
    assert!(!community_badge(&chat));
    chat.marks.subscribed = false;
    chat.marks.call_not_empty = true;
    assert!(!community_badge(&chat));
    chat.marks.call_not_empty = false;
    chat.presence = Some(crate::model::Presence::Online { expires: i32::MAX });
    assert!(!community_badge(&chat));
}

#[test]
fn outbox_marks_broadcast_and_normal_bot_posts_but_not_user_or_support_chats() {
    let mut chat = crate::app::test_dialog(81);
    chat.read_outbox_max_id = 4;
    assert!(chat.outbox_read(4));
    assert!(!chat.outbox_read(5));
    chat.broadcast = true;
    assert!(chat.outbox_read(5));
    assert!(!chat.outbox_read(0));
    chat.broadcast = false;
    chat.bot = true;
    assert!(chat.outbox_read(5));
    chat.marks.support = true;
    assert!(!chat.outbox_read(5));
}

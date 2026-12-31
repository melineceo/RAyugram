use super::channel_tools::{menu_rights, resource};
use super::style::semibold_font;
use super::theme::color;
use crate::app::RAyugramApp;
use crate::model::{Chat, ChatKind};
use crate::telegram::forum::{Change, Community, Cursor, GENERAL, IconCatalog, IconChoice, Topic};
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Vec2};
use unicode_segmentation::UnicodeSegmentation;

#[path = "forum_editor.rs"]
mod editor;

const HEADER: f32 = 54.;
const ROW: f32 = 62.;
const CHAT_RAIL: f32 = 65.;

#[derive(Default)]
pub(crate) struct State {
    pub chat: Option<i64>,
    pub selected: Option<i32>,
    /// A folder can replace the list of topics without closing the active topic.
    pub sidebar_hidden: bool,
    pub current: Option<Topic>,
    pub community_mode: bool,
    pub community: Option<Community>,
    pub count: Option<i32>,
    pub focus_message: Option<i32>,
    pub all: bool,
    pub mode_initialized: bool,
    pub mode_request: Option<(u64, bool)>,
    pub topics: Vec<Topic>,
    pub query: String,
    pub next: Option<Cursor>,
    pub pending: Option<u64>,
    pub loading_more: bool,
    pub needs_refresh: bool,
    pub lookup: Option<u64>,
    pub editing: Option<u64>,
    pub editor: Option<Editor>,
    pub icons: Option<IconCatalog>,
    pub icon_packs: std::collections::HashMap<i64, Vec<IconChoice>>,
    pub icons_request: Option<u64>,
    pub icons_error: Option<String>,
    pub icon_search_request: Option<(u64, crate::telegram::forum::IconQuery)>,
    pub icon_search: Option<(
        crate::telegram::forum::IconQuery,
        Result<crate::telegram::forum::IconSearch, String>,
    )>,
    pub error: Option<String>,
    searching: bool,
}

impl State {
    pub fn in_topics(&self, chat: i64) -> bool {
        self.chat == Some(chat) && !self.all
    }

    pub fn topic_id(&self, chat: i64) -> Option<i32> {
        self.selected.filter(|_| self.in_topics(chat))
    }
}

pub enum Editor {
    Title(editor::TopicEditor),
    Delete { id: i32, title: String },
}

pub fn sidebar(root: &mut egui::Ui, app: &mut RAyugramApp, chat: &Chat, width: f32) -> f32 {
    if !chat.community && app.selected_chat == Some(chat.id) {
        super::channel_tools::ensure_details(app, chat);
    }
    let show_rail = !app.settings.forum_hide_chats_list && width >= CHAT_RAIL * 2.;
    let rail = if show_rail {
        let opacity = root.ctx().animate_bool_with_time(
            egui::Id::unique("forum-chat-rail-fade"), true,
            if super::power::effective(root.ctx()).interface { 0.2 } else { 0.0 },
        );
        let bg = color("dialogsBg").lerp_to_gamma(color("dialogsBgOver"), opacity);
        let active = app.selected_chat;
        let response = egui::Panel::left("forum-chat-rail")
            .exact_size(CHAT_RAIL)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(bg))
            .show(root, |ui| chat_rail(ui, app, active))
            .response;
        let edge = response.rect;
        root.painter().vline(
            edge.right() - 0.5 / root.ctx().pixels_per_point(),
            edge.y_range(), egui::Stroke::new(1. / root.ctx().pixels_per_point(), color("shadowFg")),
        );
        CHAT_RAIL
    } else {
        0.
    };
    egui::Panel::left("forum-topic-pane")
        .exact_size(width - rail)
        .resizable(false)
        .show_separator_line(false)
        .frame(egui::Frame::new().fill(color("dialogsBg")))
        .show(root, |ui| topics(ui, app, chat))
        .response
        .rect
        .right()
}

fn chat_rail(ui: &mut egui::Ui, app: &mut RAyugramApp, selected: Option<i64>) {
    ui.spacing_mut().item_spacing.y = 0.;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(CHAT_RAIL, HEADER), Sense::hover());
    if icon_button(
        ui,
        rect,
        "forum-rail-search",
        resource!("top_bar_search"),
        "Поиск",
    )
    .clicked()
    {
        app.close_forum_panel();
        ui.memory_mut(|memory| memory.request_focus(egui::Id::unique("chat-search")));
    }
    let mut clicked = None;
    let chats = app
        .chats
        .iter()
        .chain(&app.archived_chats)
        .map(|chat| (chat.id, chat))
        .collect::<std::collections::HashMap<_, _>>();
    egui::ScrollArea::vertical()
        .id_salt("forum-rail")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show_rows(
            ui,
            ROW - ui.spacing().item_spacing.y,
            app.visible_chats.len(),
            |ui, range| {
                for &id in &app.visible_chats[range] {
                    let archive = id == crate::model::ARCHIVE_ROW_ID;
                    let chat = chats.get(&id).copied();
                    let (rect, response) = ui.allocate_exact_size(
                        Vec2::new(CHAT_RAIL, ROW - ui.spacing().item_spacing.y),
                        Sense::click(),
                    );
                    let active = selected == Some(id);
                    if response.hovered() || active {
                        ui.painter().rect_filled(
                            rect,
                            0.,
                            color(if active {
                                "dialogsBgActive"
                            } else {
                                "dialogsBgOver"
                            }),
                        );
                    }
                    let stories = app.dialog_story_counts(id);
                    let has_stories = !app.ayu.streamer_mode && stories.total > 0;
                    let size = if has_stories { 40. } else { 46. };
                    let photo = Rect::from_center_size(rect.center(), Vec2::splat(size));
                    let title = if archive {
                        ui.painter().circle_filled(
                            photo.center(),
                            size / 2.,
                            color("historyPeerArchiveUserpicBg"),
                        );
                        super::paint_icon(
                            ui.painter(),
                            &app.assets.archive,
                            Rect::from_center_size(photo.center(), Vec2::splat(24. * size / 46.)),
                            Color32::WHITE,
                        );
                        "Архив"
                    } else if let Some(chat) = chat {
                        let title = app.chat_display_title(chat);
                        if chat.kind == ChatKind::Saved {
                            super::paint_icon(
                                ui.painter(),
                                &app.assets.saved,
                                photo,
                                Color32::WHITE,
                            );
                        } else if let Some(texture) = app.avatar_for(id) {
                            super::paint_icon(ui.painter(), texture, photo, Color32::WHITE);
                        } else if let Some(texture) =
                            super::cached_fallback_texture(ui.ctx(), id, app.ayu.avatar_corners)
                        {
                            super::paint_icon(ui.painter(), &texture, photo, Color32::WHITE);
                            super::avatar::paint_letter(ui.painter(), photo, title, Color32::WHITE);
                            app.request_avatar(id);
                        }
                        title
                    } else {
                        continue;
                    };
                    if has_stories {
                        let rounding = if chat.is_some_and(|chat| chat.forum)
                            && !app.ayu.single_corner_radius
                        {
                            46. * 0.3
                        } else {
                            crate::ayu::userpic::AvatarCorners::new(
                                app.ayu.avatar_corners,
                                crate::ayu::userpic::DEFAULT_AVATAR_CORNERS,
                            )
                            .map_or(23., |shape| shape.radius(46.) as f32)
                        };
                        super::chats::paint_story_outline(
                            ui.painter(),
                            Rect::from_center_size(photo.center(), Vec2::splat(46.)),
                            rounding,
                            stories,
                            active,
                            false,
                        );
                    }
                    if let Some(chat) = chat.filter(|chat| chat.unread > 0) {
                        let muted = app
                            .filter_dialogs
                            .get(&id)
                            .is_some_and(|dialog| dialog.muted);
                        badge(
                            ui,
                            rect.right_bottom() - Vec2::new(7., 8.),
                            chat.unread,
                            muted,
                        );
                    }
                    if response.on_hover_text(title).clicked() {
                        clicked = Some(id);
                    }
                }
            },
        );
    if let Some(id) = clicked {
        app.select_chat(id);
    }
}

pub fn topics(ui: &mut egui::Ui, app: &mut RAyugramApp, chat: &Chat) {
    ui.spacing_mut().item_spacing.y = 0.;
    if app.forum.chat != Some(chat.id) {
        return;
    }
    if app.forum.needs_refresh && app.forum.query.is_empty() {
        app.load_forum(false);
    }
    let rights = menu_rights(app, chat.id).unwrap_or_default();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), HEADER), Sense::hover());
    let back = Rect::from_min_size(rect.min, Vec2::new(52., HEADER));
    let menu = Rect::from_min_size(
        egui::pos2(rect.right() - 48., rect.top()),
        Vec2::new(48., HEADER),
    );
    if icon_button(ui, back, "forum-back", resource!("info/info_back"), "Назад").clicked() {
        if app.forum.searching {
            app.forum.searching = false;
            app.forum_query(String::new());
        } else {
            app.close_forum_panel();
        }
        return;
    }
    let mut query = app.forum.query.clone();
    if app.forum.searching {
        let field = Rect::from_min_max(
            egui::pos2(back.right(), rect.top() + 9.),
            rect.right_bottom() - Vec2::new(8., 9.),
        );
        if ui
            .put(
                field,
                egui::TextEdit::singleline(&mut query)
                    .id(egui::Id::unique("forum-topic-query"))
                    .hint_text("Поиск тем"),
            )
            .changed()
        {
            app.forum_query(query);
        }
    } else {
        let title_rect = Rect::from_min_max(
            egui::pos2(back.right() + 4., rect.top()),
            menu.left_bottom(),
        );
        let labels = ui.painter_at(title_rect);
        let title = super::chats::ellipsize(
            ui,
            app.chat_display_title(chat),
            semibold_font(13.),
            title_rect.width(),
        );
        labels.text(
            title_rect.left_top() + Vec2::new(0., 9.),
            Align2::LEFT_TOP,
            title,
            semibold_font(13.),
            color("windowFg"),
        );
        labels.text(
            title_rect.left_top() + Vec2::new(0., 29.),
            Align2::LEFT_TOP,
            super::chats::chat_status(chat).0,
            FontId::proportional(13.),
            color("windowSubTextFg"),
        );
        forum_menu(ui, app, chat, menu, rights);
    }
    if !chat.community && !app.forum.searching {
        super::calls::live::show(ui,app,chat);
    }
    if let Some(error) = &app.forum.error {
        ui.label(egui::RichText::new(error).color(color("attentionButtonFg")));
        if ui.button("Повторить загрузку").clicked() {
            app.load_forum(false);
        }
    }
    if chat.community {
        community_rows(ui, app);
        return;
    }
    if app.forum.topics.is_empty() {
        ui.add_space(18.);
        ui.vertical_centered(|ui| {
            if app.forum.pending.is_some() {
                ui.spinner();
            } else if app.forum.error.is_none() {
                ui.label(
                    egui::RichText::new(if app.forum.query.is_empty() {
                        "Нет тем"
                    } else {
                        "Темы не найдены"
                    })
                    .color(color("windowSubTextFg")),
                );
            }
        });
    }
    let mut selected = None;
    let mut change = None;
    let mut editor = None;
    let mut page = false;
    let rows: Vec<_> = app
        .forum
        .topics
        .iter()
        .filter(|topic| !topic.hidden || rights.manage_topics)
        .collect();
    egui::ScrollArea::vertical()
        .id_salt(("forum-topics", chat.id, &app.forum.query))
        .auto_shrink([false, false])
        .show_rows(
            ui,
            ROW - ui.spacing().item_spacing.y,
            rows.len(),
            |ui, range| {
                page = range.end == rows.len()
                    && app.forum.next.is_some()
                    && app.forum.error.is_none();
                for topic in &rows[range] {
                    let response = topic_row(
                        ui,
                        topic,
                        app.forum.selected == Some(topic.id),
                        &mut app.emoji_panel.media,
                    );
                    if response.clicked() {
                        selected = Some(topic.id);
                    }
                    response.context_menu(|ui| {
                        if rights.manage_topics || topic.mine {
                            if ui.button("Изменить тему").clicked() {
                                editor = Some(Editor::Title(editor::TopicEditor::new(Some(topic))));
                                ui.close();
                            }
                            if ui
                                .button(if topic.closed {
                                    "Возобновить тему"
                                } else {
                                    "Закрыть тему"
                                })
                                .clicked()
                            {
                                change = Some(Change::Closed {
                                    id: topic.id,
                                    closed: !topic.closed,
                                });
                                ui.close();
                            }
                        }
                        if rights.manage_topics {
                            if ui
                                .button(if topic.pinned {
                                    "Открепить тему"
                                } else {
                                    "Закрепить тему"
                                })
                                .clicked()
                            {
                                change = Some(Change::Pinned {
                                    id: topic.id,
                                    pinned: !topic.pinned,
                                });
                                ui.close();
                            }
                            if topic.id == GENERAL
                                && ui
                                    .button(if topic.hidden {
                                        "Показать тему"
                                    } else {
                                        "Скрыть тему"
                                    })
                                    .clicked()
                            {
                                change = Some(Change::Hidden {
                                    hidden: !topic.hidden,
                                });
                                ui.close();
                            }
                        }
                        if topic.id != GENERAL
                            && rights.delete_topics
                            && ui
                                .button(
                                    egui::RichText::new("Удалить тему")
                                        .color(color("attentionButtonFg")),
                                )
                                .clicked()
                        {
                            editor = Some(Editor::Delete {
                                id: topic.id,
                                title: topic.title.clone(),
                            });
                            ui.close();
                        }
                    });
                }
            },
        );
    if page {
        app.load_forum(true);
    }
    for command in std::mem::take(&mut app.emoji_panel.media.commands) {
        app.send(command);
    }
    if let Some(id) = selected {
        app.select_forum_topic(chat.id, id);
    }
    if let Some(change) = change {
        app.edit_forum(change);
    }
    if let Some(editor) = editor {
        app.forum.editor = Some(editor);
    }
}

fn forum_menu(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    chat: &Chat,
    rect: Rect,
    rights: crate::telegram::channel_tools::MenuRights,
) {
    use super::channel_settings::{Mode, open};
    use super::history_menu::{arrow, confirm_leave, history_popup_frame, menu_style, submenu};

    let response = ui.interact(rect, ui.scope_id().with("forum-menu"), Sense::click());
    let popup = egui::Popup::menu(&response);
    let active = response.hovered() || response.clicked() || popup.is_open();
    if active {
        ui.painter()
            .circle_filled(rect.center(), 20., color("windowBgOver"));
    }
    let dots = super::assets::load_adaptive_mask(
        ui.ctx(),
        "forum-menu",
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
    super::paint_icon(
        ui.painter(),
        &dots,
        Rect::from_center_size(rect.center(), Vec2::new(8., 20.)),
        color(if active { "windowFg" } else { "menuIconFg" }),
    );
    let width = 212.;
    popup
        .anchor(rect.right_top() + Vec2::new(-6., 45.))
        .align(egui::RectAlign::BOTTOM_END)
        .width(width)
        .style(menu_style)
        .frame(history_popup_frame())
        .show(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            macro_rules! row {
                ($ui:ident, $icon:literal, $label:literal) => {
                    row!($ui, $icon, $label, "windowFg")
                };
                ($ui:ident, $icon:literal, $label:literal, $color:literal) => {{
                    let icon =
                        super::assets::load_adaptive_mask($ui.ctx(), $icon, resource!($icon));
                    super::chats::menu_row_with_padding(
                        $ui,
                        Some(&icon),
                        $label,
                        color($color),
                        10.,
                    )
                }};
            }
            if chat.community {
                if row!(ui, "menu/search", "Обновить список чатов").clicked() {
                    app.load_forum(false);
                    ui.close();
                }
                return;
            }
            if rights.create_topics {
                if row!(ui, "menu/discussion", "Создать тему").clicked() {
                    app.forum.editor = Some(Editor::Title(editor::TopicEditor::new(None)));
                    ui.close();
                }
                menu_separator(ui);
            }
            if row!(ui, "menu/info", "Информация о группе").clicked() {
                app.select_chat(chat.id);
                super::peer_info::open(app, chat.id);
                ui.close();
            }
            if row!(ui, "menu/mode_messages", "Единый чат").clicked() {
                app.set_forum_view(true);
                ui.close();
            }
            if app.forum.topics.len() > 1 && row!(ui, "menu/search", "Поиск").clicked() {
                app.forum.searching = true;
                ui.memory_mut(|memory| memory.request_focus(egui::Id::unique("forum-topic-query")));
                ui.close();
            }
            if rights.manage && row!(ui, "menu/manage", "Управление группой").clicked()
            {
                open(app, chat, Mode::Manage);
                ui.close();
            }
            if rights.invite_members && row!(ui, "menu/invite", "Добавить участников").clicked()
            {
                open(app, chat, Mode::Invite);
                ui.close();
            }
            if rights.boost && row!(ui, "menu/boosts", "Проголосовать").clicked() {
                open(app, chat, Mode::Boost);
                ui.close();
            }
            if rights.active_call {
                if row!(ui, "menu/video_chat", "Войти в видеочат").clicked() {
                    open(app, chat, Mode::Call);
                    ui.close();
                }
            } else if rights.manage_call {
                let button = row!(ui, "menu/video_chat", "Видеочат");
                arrow(ui, button.rect);
                submenu(ui, &button, |ui| {
                    ui.set_width(244.);
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    if row!(ui, "menu/start_stream", "Начать видеочат").clicked() {
                        open(app, chat, Mode::Call);
                        ui.close();
                    }
                    if row!(ui, "menu/reschedule", "Анонсировать видеочат").clicked()
                    {
                        open(app, chat, Mode::ScheduleCall);
                        ui.close();
                    }
                    if row!(ui, "menu/start_stream_with", "Трансляция с помощью...").clicked()
                    {
                        open(app, chat, Mode::Rtmp);
                        ui.close();
                    }
                });
            }
            if rights.joined || !rights.creator {
                menu_separator(ui);
            }
            if !rights.creator && row!(ui, "menu/report", "Пожаловаться").clicked() {
                super::history_menu::open_report(app, chat.id);
                ui.close();
            }
            if rights.joined {
                if row!(ui, "menu/leave", "Покинуть группу", "attentionButtonFg").clicked()
                {
                    confirm_leave(app, chat);
                    ui.close();
                }
            }
        });
}

fn menu_separator(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 14.), Sense::hover());
    ui.painter()
        .rect_filled(rect.shrink2(Vec2::new(0., 4.)), 0., color("windowBgOver"));
}

fn community_rows(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    let Some(community) = &app.forum.community else {
        if app.forum.pending.is_some() {
            ui.vertical_centered(|ui| {
                ui.spinner();
            });
        }
        return;
    };
    let mut selected = None;
    egui::ScrollArea::vertical().show(ui, |ui| {
        for (joined, title) in [(true, "Ваши чаты"), (false, "Доступные чаты")]
        {
            if !community.peers.iter().any(|link| link.joined == joined) {
                continue;
            }
            ui.label(egui::RichText::new(title).color(color("windowActiveTextFg")));
            for link in community.peers.iter().filter(|link| link.joined == joined) {
                let Some(id) = link.peer.id().bot_api_dialog_id() else {
                    continue;
                };
                let title = link.peer.name().unwrap_or_default();
                let (row, response) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::click());
                if response.hovered() {
                    ui.painter().rect_filled(row, 0., color("dialogsBgOver"));
                }
                let photo = Rect::from_center_size(
                    egui::pos2(row.left() + 28., row.center().y),
                    Vec2::splat(40.),
                );
                if let Some(texture) = app.avatar_for(id) {
                    super::paint_icon(ui.painter(), texture, photo, Color32::WHITE);
                } else if let Some(texture) =
                    super::cached_fallback_texture(ui.ctx(), id, app.ayu.avatar_corners)
                {
                    super::paint_icon(ui.painter(), &texture, photo, Color32::WHITE);
                    super::avatar::paint_letter(ui.painter(), photo, title, Color32::WHITE);
                    app.request_avatar(id);
                }
                ui.painter_at(row).text(
                    egui::pos2(row.left() + 56., row.center().y),
                    Align2::LEFT_CENTER,
                    title,
                    semibold_font(13.),
                    color("dialogsNameFg"),
                );
                if response.on_hover_text(title).clicked() {
                    selected = Some(link.peer.clone());
                }
            }
        }
    });
    if let Some(peer) = selected {
        app.open_discovered_peer(&peer);
    }
}

pub fn community_info(ui: &mut egui::Ui, app: &RAyugramApp, chat: &Chat) {
    ui.add_space(32.);
    ui.vertical_centered(|ui| {
        ui.heading(app.chat_display_title(chat));
        if let Some(community) = &app.forum.community {
            if !community.about.is_empty() {
                ui.label(&community.about);
            }
            if community.peers.is_empty() {
                ui.label("Нет доступных чатов");
            }
        }
    });
}

pub fn back_to_topics(ui: &mut egui::Ui, app: &mut RAyugramApp, chat: i64) {
    egui::Panel::top(("back-to-forum-topics", chat))
        .exact_size(38.)
        .frame(egui::Frame::new().fill(color("windowBg")))
        .show(ui, |ui| {
            let rect = ui.available_rect_before_wrap();
            let response = ui.allocate_rect(rect, Sense::click());
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "Показать темы",
                semibold_font(13.),
                color("windowActiveTextFg"),
            );
            if response.clicked() {
                app.set_forum_view(false);
            }
        });
}

pub fn tabs(ui: &mut egui::Ui, app: &mut RAyugramApp, chat: &Chat) {
    if app.forum.needs_refresh {
        app.load_forum(false);
    }
    let mut selected = None;
    let mut more = false;
    egui::Panel::top(("forum-tabs", chat.id))
        .exact_size(40.)
        .frame(
            egui::Frame::new()
                .fill(color("windowBg"))
                .inner_margin(egui::Margin::symmetric(6, 4)),
        )
        .show(ui, |ui| {
            egui::ScrollArea::horizontal()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if app.forum.pending.is_some() && app.forum.topics.is_empty() {
                            ui.spinner();
                        }
                        if let Some(error) = &app.forum.error {
                            ui.label(error);
                        }
                        for topic in app.forum.topics.iter().filter(|topic| !topic.hidden) {
                            let active = app.forum.selected == Some(topic.id);
                            let font = semibold_font(13.);
                            let title =
                                super::chats::ellipsize(ui, &topic.title, font.clone(), 153.);
                            let galley = ui.painter().layout_no_wrap(
                                title,
                                font,
                                color(if active {
                                    "windowActiveTextFg"
                                } else {
                                    "windowFg"
                                }),
                            );
                            let (rect, response) = ui.allocate_exact_size(
                                Vec2::new(galley.size().x + 42., 32.),
                                Sense::click(),
                            );
                            if ui.is_rect_visible(rect) {
                                if active || response.hovered() {
                                    ui.painter().rect_filled(rect, 16., color("windowBgOver"));
                                }
                                paint_topic_icon(
                                    ui,
                                    topic,
                                    Rect::from_center_size(
                                        rect.left_center() + Vec2::new(17., 0.),
                                        Vec2::splat(19.),
                                    ),
                                    active,
                                    &mut app.emoji_panel.media,
                                );
                                let at = rect.left_center() + Vec2::new(31., -galley.size().y / 2.);
                                ui.painter().galley(at, galley, color("windowFg"));
                            }
                            if response.clicked() {
                                selected = Some(topic.id);
                            }
                        }
                        if app.forum.next.is_some() && ui.button("Ещё темы").clicked() {
                            more = true;
                        }
                    });
                });
        });
    for command in std::mem::take(&mut app.emoji_panel.media.commands) {
        app.send(command);
    }
    if let Some(topic) = selected {
        app.select_forum_topic(chat.id, topic);
    }
    if more {
        app.load_forum(true);
    }
}

fn topic_row(
    ui: &mut egui::Ui,
    topic: &Topic,
    selected: bool,
    media: &mut super::emoji_panel::sticker_selector::Library,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), ROW - ui.spacing().item_spacing.y),
        Sense::click(),
    );
    let fg = color(if selected {
        "dialogsNameFgActive"
    } else {
        "dialogsNameFg"
    });
    let muted = color(if selected {
        "dialogsTextFgActive"
    } else {
        "dialogsTextFg"
    });
    if selected || response.hovered() {
        ui.painter().rect_filled(
            rect,
            0.,
            color(if selected {
                "dialogsBgActive"
            } else {
                "dialogsBgOver"
            }),
        );
    }
    let icon_rect = Rect::from_min_size(rect.left_top() + Vec2::new(10., 7.), Vec2::splat(21.));
    paint_topic_icon(ui, topic, icon_rect, selected, media);
    let date = crate::model::format_list_time(i64::from(topic.date), chrono::Local::now());
    let date = if topic.date == 0 { "" } else { &date };
    let time = ui.painter().text(
        rect.right_top() + Vec2::new(-10., 10.),
        Align2::RIGHT_TOP,
        date,
        FontId::proportional(12.),
        muted,
    );
    let mut name_right = time.left() - 4.;
    if let Some(read) = topic.read_outbox.filter(|_| !topic.closed) {
        let (key, asset, width) = if read {
            ("forum-received", resource!("dialogs/dialogs_received"), 18.)
        } else {
            ("forum-sent", resource!("dialogs/dialogs_sent"), 13.)
        };
        let status = super::assets::load_adaptive_mask(ui.ctx(), key, asset);
        name_right -= width;
        super::paint_icon(
            ui.painter(),
            &status,
            Rect::from_min_size(
                egui::pos2(name_right, rect.top() + 11.),
                Vec2::new(width, 12.),
            ),
            color(if selected {
                "dialogsSentIconFgActive"
            } else {
                "dialogsSentIconFg"
            }),
        );
    }
    if topic.closed {
        let lock = super::assets::load_adaptive_mask(
            ui.ctx(),
            "forum-closed",
            resource!("chat/mini_lock"),
        );
        name_right -= 11.;
        super::paint_icon(
            ui.painter(),
            &lock,
            Rect::from_min_size(egui::pos2(name_right, rect.top() + 11.), Vec2::splat(11.)),
            color(if selected {
                "dialogsTextFgActive"
            } else {
                "dialogsUnreadBgMuted"
            }),
        );
    }
    let name = Rect::from_min_max(
        rect.left_top() + Vec2::new(39., 8.),
        egui::pos2((name_right - 3.).max(rect.left() + 39.), rect.top() + 30.),
    );
    ui.painter_at(name).text(
        name.min,
        Align2::LEFT_TOP,
        super::chats::ellipsize(ui, &topic.title, semibold_font(13.), name.width()),
        semibold_font(13.),
        fg,
    );
    let preview = Rect::from_min_max(
        rect.left_top() + Vec2::new(39., 30.),
        rect.right_bottom()
            - Vec2::new(
                if topic.unread > 0 || topic.pinned {
                    29.
                } else {
                    9.
                },
                4.,
            ),
    );
    let font = FontId::proportional(13.);
    let sender = topic
        .preview_sender
        .as_ref()
        .map_or_else(String::new, |name| format!("{name}: "));
    let message = topic
        .preview
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let text = super::chats::ellipsize(
        ui,
        &format!("{sender}{message}"),
        font.clone(),
        preview.width(),
    );
    let sender_end = text
        .char_indices()
        .nth(sender.chars().count())
        .map_or(text.len(), |(index, _)| index);
    let (author, body) = text.split_at(sender_end);
    let author_color = color(if selected {
        "dialogsTextFgServiceActive"
    } else {
        "dialogsTextFgService"
    });
    let mut job = egui::text::LayoutJob::default();
    job.append(
        author,
        0.,
        egui::TextFormat::simple(font.clone(), author_color),
    );
    job.append(body, 0., egui::TextFormat::simple(font, muted));
    let painter = ui.painter_at(preview);
    painter.galley(preview.min, painter.layout_job(job), muted);
    if topic.unread > 0 {
        badge(
            ui,
            rect.right_bottom() - Vec2::new(8., 11.),
            topic.unread,
            false,
        );
    } else if topic.pinned {
        let pin = super::assets::load_adaptive_mask(
            ui.ctx(),
            "forum-pinned",
            resource!("dialogs/dialogs_pinned"),
        );
        super::paint_icon(
            ui.painter(),
            &pin,
            Rect::from_center_size(rect.right_bottom() - Vec2::new(16., 22.), Vec2::splat(16.)),
            color(if selected {
                "dialogsUnreadBgMutedActive"
            } else {
                "dialogsUnreadBgMuted"
            }),
        );
    }
    response.on_hover_text(&topic.title)
}

pub(super) fn paint_topic_icon(
    ui: &egui::Ui,
    topic: &Topic,
    rect: Rect,
    selected: bool,
    media: &mut super::emoji_panel::sticker_selector::Library,
) {
    if let Some(icon) = &topic.icon {
        let animate = super::power::effective(ui.ctx()).emoji_chat;
        let tint = if icon.uses_text_color() {
            color(if selected {
                "dialogsNameFgActive"
            } else {
                "dialogsNameFg"
            })
        } else {
            Color32::WHITE
        };
        if media.paint_preview(ui, icon, rect, animate, tint) {
            return;
        }
        if let Some(index) = super::emoji_panel::emoji::index_of(&icon.emoji) {
            super::emoji_panel::emoji::paint_emoji(ui.painter(), index, rect, Color32::WHITE);
            return;
        }
    }
    let tint = color(if selected {
        "dialogsTextFgActive"
    } else {
        "dialogsTextFg"
    });
    paint_topic_background(
        ui,
        rect,
        topic.id == GENERAL,
        topic.icon_color,
        &topic.title,
        tint,
        11.,
    );
}

pub(super) fn paint_topic_background(
    ui: &egui::Ui,
    rect: Rect,
    general: bool,
    color_id: i32,
    title: &str,
    tint: Color32,
    font: f32,
) {
    macro_rules! art {
        ($file:literal) => {
            include_bytes!(concat!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/art/topic_icons/",
                $file,
                ".svg"
            ))
        };
    }
    let (name, bytes): (&str, &[u8]) = if general {
        ("general", art!("general"))
    } else {
        match color_id {
            0x6fb9f0 => ("blue", art!("blue")),
            0xffd67e => ("yellow", art!("yellow")),
            0xcb86db => ("violet", art!("violet")),
            0x8eee98 => ("green", art!("green")),
            0xff93b2 => ("rose", art!("rose")),
            0xfb6f5f => ("red", art!("red")),
            _ => ("gray", art!("gray")),
        }
    };
    let texture = super::assets::load_topic_art(ui.ctx(), name, bytes, rect.width().round() as u32);
    super::paint_icon(
        ui.painter(),
        &texture,
        rect,
        if general { tint } else { Color32::WHITE },
    );
    if !general
        && let Some(initial) = title.graphemes(true).find_map(|cluster| {
            if super::emoji_panel::emoji::index_of(cluster).is_some() {
                None
            } else {
                cluster
                    .chars()
                    .next()
                    .filter(|letter| letter.is_alphanumeric())
            }
        })
    {
        ui.painter().text(
            rect.center() - Vec2::Y,
            Align2::CENTER_CENTER,
            initial.to_string(),
            semibold_font(font),
            Color32::WHITE,
        );
    }
}

fn badge(ui: &egui::Ui, right: egui::Pos2, count: i32, muted: bool) {
    let text = ui.painter().layout_no_wrap(
        count.to_string(),
        semibold_font(11.),
        color("dialogsUnreadFg"),
    );
    let rect = Rect::from_min_max(right - Vec2::new(text.size().x + 10., 17.), right);
    ui.painter().rect_filled(
        rect,
        9.,
        color(if muted {
            "dialogsUnreadBgMuted"
        } else {
            "dialogsUnreadBg"
        }),
    );
    ui.painter().galley(
        rect.center() - text.size() / 2.,
        text,
        color("dialogsUnreadFg"),
    );
}

fn icon_button(
    ui: &mut egui::Ui,
    rect: Rect,
    key: &'static str,
    masks: [&[u8]; 3],
    title: &str,
) -> egui::Response {
    let result = ui.interact(rect, ui.scope_id().with(key), Sense::click());
    let icon = super::assets::load_adaptive_mask(ui.ctx(), key, masks);
    super::paint_icon(
        ui.painter(),
        &icon,
        Rect::from_center_size(rect.center(), Vec2::splat(24.)),
        color(if result.hovered() {
            "menuIconFgOver"
        } else {
            "menuIconFg"
        }),
    );
    result.on_hover_text(title)
}

pub fn closed_bar(ui: &mut egui::Ui, app: &mut RAyugramApp, chat: i64) -> bool {
    let Some(topic) = app
        .forum
        .current
        .as_ref()
        .filter(|topic| app.forum.in_topics(chat) && topic.closed)
    else {
        return false;
    };
    let id = topic.id;
    let allow = topic.mine || menu_rights(app, chat).is_some_and(|rights| rights.manage_topics);
    let clicked = egui::Panel::top(("forum-closed", chat))
        .exact_size(48.)
        .frame(egui::Frame::new().fill(color("windowBg")))
        .show(ui, |ui| {
            let rect = ui.available_rect_before_wrap();
            let response = ui.allocate_rect(
                rect,
                if allow {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                if allow {
                    "Возобновить тему"
                } else {
                    "Тема закрыта"
                },
                semibold_font(13.),
                color(if allow {
                    "windowActiveTextFg"
                } else {
                    "windowSubTextFg"
                }),
            );
            response.clicked()
        })
        .inner;
    if clicked {
        app.edit_forum(Change::Closed { id, closed: false });
    }
    !allow
}

pub fn dialog(root: &mut egui::Ui, app: &mut RAyugramApp) {
    let editing_title = matches!(app.forum.editor, Some(Editor::Title(_)));
    app.emoji_panel.media.topic_picker_visible(editing_title);
    if editing_title {
        editor::show(root, app);
        return;
    }
    let Some(editor) = app.forum.editor.as_mut() else {
        return;
    };
    let mut close = false;
    let mut submit = None;
    let modal = egui::Modal::new(egui::Id::unique("forum-topic-editor")).show(root.ctx(), |ui| {
        ui.set_width(320.);
        let pending = app.forum.editing.is_some();
        match editor {
            Editor::Title(_) => unreachable!(),
            Editor::Delete { id, title } => {
                ui.heading("Удалить тему");
                ui.label(format!("Удалить тему «{title}» и все сообщения в ней?"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            !pending,
                            egui::Button::new(
                                egui::RichText::new("Удалить").color(color("attentionButtonFg")),
                            ),
                        )
                        .clicked()
                    {
                        submit = Some(Change::Delete { id: *id });
                    }
                    close = ui.button("Отмена").clicked();
                });
            }
        }
        if let Some(error) = &app.forum.error {
            ui.label(error);
        }
    });
    if let Some(change) = submit {
        app.edit_forum(change);
    }
    if (close || modal.should_close()) && app.forum.editing.is_none() {
        app.forum.editor = None;
    }
}

use super::{Editor, paint_topic_background};
use crate::app::RAyugramApp;
use crate::telegram::{
    forum::{
        Change, GENERAL, ICON_COLORS, IconCatalog, IconChoice, IconGroup, IconPack, IconQuery,
        Topic,
    },
    stickers::Item,
};
use crate::ui::{
    assets,
    channel_settings::modal_footer_button,
    channel_tools::resource,
    emoji_panel::{emoji, sticker_selector::Library},
    paint_icon, power,
    theme::{color, semibold},
    window,
};
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, Vec2};
use std::time::Duration;

const PREVIEW_HOLD: f64 = 0.4;
const SEARCH_DELAY: f64 = 0.4;

pub struct TopicEditor {
    id: Option<i32>,
    title: String,
    color: i32,
    icon: Option<Item>,
    pack: Option<i64>,
    query: String,
    query_changed_at: f64,
    group: Option<i64>,
    hold: Option<(Item, f64)>,
    premium_icon: Option<(Item, Option<String>, f64)>,
    focused: bool,
    title_error: bool,
}

impl TopicEditor {
    pub(super) fn new(topic: Option<&Topic>) -> Self {
        let index = (uuid::Uuid::new_v4().into_bytes()[0] as usize) % ICON_COLORS.len();
        Self {
            id: topic.map(|topic| topic.id),
            title: topic.map_or_else(String::new, |topic| topic.title.clone()),
            color: topic.map_or(ICON_COLORS[index], |topic| topic.icon_color),
            icon: topic.and_then(|topic| topic.icon.clone()),
            pack: None,
            query: String::new(),
            query_changed_at: 0.,
            group: None,
            hold: None,
            premium_icon: None,
            focused: false,
            title_error: false,
        }
    }

    fn change(&self) -> Change {
        let title = self.title.trim().into();
        let icon = self.icon.as_ref().map(|icon| icon.doc.id());
        match self.id {
            Some(id) => Change::Title {
                id,
                title,
                icon: (id != GENERAL).then_some(icon.unwrap_or(0)),
            },
            None => Change::Create {
                title,
                color: self.color,
                icon,
            },
        }
    }
}

pub(super) fn show(root: &mut egui::Ui, app: &mut RAyugramApp) {
    let Some(Editor::Title(mut edit)) = app.forum.editor.take() else {
        return;
    };
    let general = edit.id == Some(GENERAL);
    let creating = edit.id.is_none();
    let pending = app.forum.editing.is_some();
    let account_premium = app.account.premium;
    let body = window::body_rect(root);
    let id = egui::Id::unique(("forum-topic-editor", app.forum.chat, edit.id));
    let mut close = false;
    let mut submit = false;
    let mut load = None;
    let mut search = None;
    let mut show_premium = false;
    let modal = egui::Modal::new(id)
        .area(
            egui::Modal::default_area(id)
                .constrain_to(body)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO),
        )
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(root.ctx(), |ui| {
            ui.set_width(320_f32.min((body.width() - 20.).max(180.)));
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let (top, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 123.), Sense::hover());
            ui.painter().text(
                top.min + Vec2::new(24., 14.),
                Align2::LEFT_TOP,
                if creating {
                    "Новая тема"
                } else {
                    "Изменить тему"
                },
                semibold(17.),
                color("boxTitleFg"),
            );
            let art = Rect::from_min_size(top.min + Vec2::new(24., 67.), Vec2::splat(26.));
            if creating && edit.icon.is_none() {
                let button = ui
                    .interact(art.expand(4.), id.with("color"), Sense::click())
                    .on_hover_text("Изменить цвет");
                if button.clicked() && !pending {
                    let index = ICON_COLORS
                        .iter()
                        .position(|id| *id == edit.color)
                        .unwrap_or_default();
                    edit.color = ICON_COLORS[(index + 1) % ICON_COLORS.len()];
                }
            }
            let animate = power::effective(ui.ctx()).emoji_panel;
            let media = &mut app.emoji_panel.media;
            if let Some(icon) = &edit.icon {
                paint_icon_item(ui, media, icon, art, animate);
            } else {
                paint_topic_background(
                    ui,
                    art,
                    general,
                    edit.color,
                    edit.title.trim(),
                    color("windowSubTextFg"),
                    13.,
                );
            }
            let field =
                Rect::from_min_max(top.min + Vec2::new(70., 77.), top.max - Vec2::new(22., 20.));
            let title_id = id.with("title");
            let active = ui.memory(|memory| memory.has_focus(title_id)) || !edit.focused;
            let floating = active || !edit.title.is_empty();
            let title = ui.put(
                field,
                egui::TextEdit::singleline(&mut edit.title)
                    .id(title_id)
                    .hint_text(if floating {
                        ""
                    } else {
                        "Название темы"
                    })
                    .font(FontId::proportional(15.))
                    .margin(egui::Margin::ZERO)
                    .frame(egui::Frame::NONE)
                    .char_limit(128)
                    .interactive(!pending),
            );
            if !edit.focused {
                title.request_focus();
                edit.focused = true;
            }
            if title.changed() {
                edit.title_error = false;
            }
            if floating {
                ui.painter().text(
                    field.left_top() - Vec2::new(0., 17.),
                    Align2::LEFT_TOP,
                    "Название темы",
                    FontId::proportional(13.),
                    color(if edit.title_error {
                        "attentionButtonFg"
                    } else if active {
                        "windowActiveTextFg"
                    } else {
                        "windowSubTextFg"
                    }),
                );
            }
            let enter = title.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            ui.painter().hline(
                field.x_range(),
                field.bottom(),
                Stroke::new(
                    if active || edit.title_error { 2. } else { 1. },
                    color(if edit.title_error {
                        "attentionButtonFg"
                    } else if active {
                        "windowActiveTextFg"
                    } else {
                        "shadowFg"
                    }),
                ),
            );
            if !general {
                let (note, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 60.), Sense::hover());
                ui.painter().rect_filled(note, 0., color("windowBgOver"));
                let text = ui.painter().layout(
                    "Придумайте название и выберите значок темы".into(),
                    FontId::proportional(13.),
                    color("windowSubTextFg"),
                    note.width() - 44.,
                );
                ui.painter().galley(
                    note.min + Vec2::new(22., 9.),
                    text,
                    color("windowSubTextFg"),
                );
                let list_height = (body.height() - 342.).clamp(52., 188.);
                (load, search) = picker(
                    ui,
                    media,
                    &app.forum,
                    &mut edit,
                    (list_height, account_premium, pending, animate),
                );
            }
            if let Some(error) = &app.forum.error {
                ui.colored_label(color("attentionButtonFg"), error);
            }
            let (footer, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 54.), Sense::hover());
            let (save, right) = modal_footer_button(
                ui,
                footer,
                footer.right() - 10.,
                if creating {
                    "Создать"
                } else {
                    "Сохранить"
                },
                !pending,
            );
            (close, _) = modal_footer_button(ui, footer, right, "Отмена", !pending);
            if !pending && (save || enter) {
                submit = !edit.title.trim().is_empty();
                if !submit {
                    edit.title_error = true;
                    title.request_focus();
                }
            }
            show_premium = draw_premium_toast(ui, media, &mut edit, body, animate);
            if show_premium {
                close = false;
            }
            draw_held_preview(ui, media, &mut edit, body, animate);
        });
    for command in std::mem::take(&mut app.emoji_panel.media.commands) {
        app.send(command);
    }
    if (close || (modal.should_close() && !show_premium)) && !pending {
        return;
    }
    let change = submit.then(|| edit.change());
    app.forum.editor = Some(Editor::Title(edit));
    if let Some(pack) = load {
        app.load_forum_icons(pack);
    }
    if let Some(query) = search {
        app.search_forum_icons(query);
    }
    if let Some(change) = change {
        app.edit_forum(change);
    }
    if show_premium {
        app.forum.editor = None;
        app.open_settings(crate::ui::SettingsPage::Premium);
    }
}

type PackRequest = Option<Option<(i64, i64)>>;

fn picker(
    ui: &mut egui::Ui,
    media: &mut Library,
    state: &super::State,
    edit: &mut TopicEditor,
    settings: (f32, bool, bool, bool),
) -> (PackRequest, Option<IconQuery>) {
    let (height, _, _, animate) = settings;
    let Some(IconCatalog {
        defaults,
        packs,
        groups,
    }) = &state.icons
    else {
        ui.add_space(85.);
        let retry = loading(ui, height, state.icons_error.as_deref());
        return (
            (state.icons_request.is_none() && (state.icons_error.is_none() || retry))
                .then_some(None),
            None,
        );
    };
    let mut cover_request = None;
    let mut pack_request = None;
    let mut cloud_request = None;
    pack_tabs(
        ui,
        media,
        &mut edit.pack,
        packs,
        &state.icon_packs,
        animate,
        &mut cover_request,
        false,
    );
    search_field(ui, media, edit, groups, animate);
    let group = groups
        .iter()
        .find(|group| Some(group.id) == edit.group);
    let text = edit.query.trim();
    let query = if let Some(group) = group {
        Some(IconQuery {
            stickers: false,
            emoticon: group.emoticons.concat(),
            text: group.emoticons.join(" "),
            offset: 0,
        })
    } else {
        (!text.is_empty()).then(|| IconQuery {
            stickers: false,
            text: text.to_owned(),
            emoticon: emoji::index_of(text).map_or_else(String::new, |_| text.to_owned()),
            offset: 0,
        })
    };
    let result = query.as_ref().and_then(|query| {
        state
            .icon_search
            .as_ref()
            .filter(|(key, _)| key == query)
            .map(|(_, result)| result)
    });
    let cloud = result.and_then(|value| value.as_ref().ok());
    let search_packs = cloud.map_or(&[][..], |page| page.packs.as_slice());
    let mut grid_height = height;
    if !search_packs.is_empty() {
        pack_tabs(
            ui,
            media,
            &mut edit.pack,
            search_packs,
            &state.icon_packs,
            animate,
            &mut cover_request,
            true,
        );
        grid_height = (height - 36.).max(16.);
    }
    let selected_pack = edit.pack.and_then(|id| {
        packs
            .iter()
            .chain(search_packs)
            .find(|pack| pack.set.id == id)
    });
    let remaining = edit.query_changed_at + SEARCH_DELAY - ui.input(|input| input.time);
    if remaining > 0. && query.is_some() {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(remaining));
    }
    let can_search = state.icon_search_request.is_none() && remaining <= 0.;
    let mut rows = Vec::new();
    if let Some(pack) = selected_pack {
        match state.icon_packs.get(&pack.set.id) {
            Some(items) => {
                ui.add_space(3.);
                ui.horizontal(|ui| {
                    ui.add_space(13.);
                    ui.label(
                        egui::RichText::new(&pack.set.title)
                            .font(semibold(13.))
                            .color(color("emojiPanHeaderFg")),
                    );
                });
                let items = items.iter().collect::<Vec<_>>();
                icon_grid(
                    ui,
                    media,
                    edit,
                    &items,
                    defaults,
                    false,
                    (
                        (grid_height - 21.).max(16.),
                        settings.1,
                        settings.2,
                        animate,
                    ),
                    Some(&pack.set.title),
                );
            }
            None => {
                let retry = loading(ui, grid_height, state.icons_error.as_deref());
                if state.icons_error.is_none() || retry {
                    pack_request = Some((pack.set.id, pack.set.access_hash));
                }
            }
        }
    } else if let Some(query) = query {
        let lower = query.text.to_lowercase();
        let matches = |choice: &&IconChoice| {
            if let Some(group) = group {
                group
                    .emoticons
                    .iter()
                    .any(|value| choice.item.emoji == *value || choice.keywords.contains(value))
            } else {
                choice.item.emoji.contains(&lower)
                    || choice
                        .keywords
                        .iter()
                        .any(|word| word.to_lowercase().contains(&lower))
            }
        };
        let mut ids = std::collections::HashSet::new();
        rows.extend(
            defaults
                .iter()
                .chain(
                    packs
                        .iter()
                        .filter_map(|pack| state.icon_packs.get(&pack.set.id))
                        .flatten(),
                )
                .filter(matches)
                .filter(|choice| ids.insert(choice.item.doc.id())),
        );
        if let Some(cloud) = cloud {
            rows.extend(
                cloud
                    .items
                    .iter()
                    .filter(|choice| ids.insert(choice.item.doc.id())),
            );
        }
        if rows.is_empty() && (result.is_none() || result.is_some_and(Result::is_err)) {
            let retry = loading(
                ui,
                grid_height,
                result
                    .and_then(|value| value.as_ref().err())
                    .map(String::as_str),
            );
            if can_search && (result.is_none() || retry) {
                cloud_request = Some(query);
            }
        } else {
            let at_end = icon_grid(
                ui,
                media,
                edit,
                &rows,
                defaults,
                false,
                (grid_height, settings.1, settings.2, animate),
                None,
            );
            if can_search {
                cloud_request = if result.is_none() {
                    Some(query)
                } else if at_end {
                    cloud
                        .and_then(|page| page.next)
                        .map(|offset| IconQuery { offset, ..query })
                } else {
                    None
                };
            }
        }
    } else {
        rows.extend(defaults.iter());
        icon_grid(ui, media, edit, &rows, defaults, true, settings, None);
    }
    let load = (state.icons_request.is_none())
        .then(|| pack_request.or(cover_request.filter(|_| state.icons_error.is_none())))
        .flatten()
        .map(Some);
    (load, cloud_request)
}

fn loading(ui: &mut egui::Ui, height: f32, error: Option<&str>) -> bool {
    let mut retry = false;
    ui.allocate_ui(Vec2::new(ui.available_width(), height), |ui| {
        ui.set_min_height(height);
        ui.add_space(if error.is_some() {
            12.
        } else {
            (height - 20.).max(0.) * 0.5
        });
        ui.vertical_centered(|ui| {
            if let Some(error) = error {
                ui.label(error);
                retry = ui.button("Повторить").clicked();
            } else {
                ui.spinner();
            }
        });
    });
    retry
}

fn pack_tabs(
    ui: &mut egui::Ui,
    media: &mut Library,
    selected: &mut Option<i64>,
    packs: &[IconPack],
    items: &std::collections::HashMap<i64, Vec<IconChoice>>,
    animate: bool,
    missing_cover: &mut Option<(i64, i64)>,
    searching: bool,
) {
    egui::ScrollArea::horizontal()
        .id_salt(("topic-icon-packs", searching))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(3.);
                if !searching {
                    let response = tab(ui, selected.is_none(), "Недавние");
                    let recent = assets::load_adaptive_mask(
                        ui.ctx(),
                        "topic-icons-recent",
                        resource!("emoji/emoji_recent"),
                    );
                    paint_icon(
                        ui.painter(),
                        &recent,
                        Rect::from_center_size(response.rect.center(), Vec2::splat(24.)),
                        color(if selected.is_none() {
                            "emojiSubIconFgActive"
                        } else {
                            "emojiIconFg"
                        }),
                    );
                    if response.clicked() {
                        *selected = None;
                    }
                }
                for pack in packs {
                    let set = &pack.set;
                    let response = tab(ui, *selected == Some(set.id), &set.title);
                    if ui.is_rect_visible(response.rect) {
                        if let Some(cover) = pack.cover.as_ref().or_else(|| {
                            items
                                .get(&set.id)
                                .and_then(|items| items.first())
                                .map(|choice| &choice.item)
                        }) {
                            paint_icon_item(
                                ui,
                                media,
                                cover,
                                Rect::from_center_size(response.rect.center(), Vec2::splat(24.)),
                                animate,
                            );
                        } else if !items.contains_key(&set.id) && missing_cover.is_none() {
                            *missing_cover = Some((set.id, set.access_hash));
                        }
                    }
                    if response.clicked() {
                        *selected = if searching && *selected == Some(set.id) {
                            None
                        } else {
                            Some(set.id)
                        };
                    }
                }
            });
        });
}

fn tab(ui: &mut egui::Ui, active: bool, label: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(30., 36.), Sense::click());
    if active || response.hovered() {
        ui.painter()
            .rect_filled(rect.shrink2(Vec2::new(1., 4.)), 8., color("windowBgOver"));
    }
    response
        .on_hover_text(label)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn search_field(
    ui: &mut egui::Ui,
    media: &mut Library,
    edit: &mut TopicEditor,
    groups: &[IconGroup],
    animate: bool,
) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 49.), Sense::hover());
    let pill = Rect::from_min_max(r.min + Vec2::new(8., 10.), r.max - Vec2::new(9., 6.));
    let field_id = ui.scope_id().with("topic-icon-search-field");
    let typing = !edit.query.is_empty();
    let selected = groups
        .iter()
        .find(|group| Some(group.id) == edit.group);
    ui.painter().rect_filled(pill, 17., color("windowBgOver"));
    let button = Rect::from_min_size(pill.min, Vec2::splat(33.));
    let icon = if selected.is_some() {
        assets::load_adaptive_mask(ui.ctx(), "topic-icons-back", resource!("emoji/emoji_back"))
    } else {
        assets::load_adaptive_mask(
            ui.ctx(),
            "topic-icons-search",
            resource!("emoji/emoji_search_input"),
        )
    };
    paint_icon(
        ui.painter(),
        &icon,
        Rect::from_center_size(button.center(), Vec2::splat(24.)),
        color("emojiIconFg"),
    );
    if ui
        .interact(button, field_id.with("open"), Sense::click())
        .clicked()
    {
        if selected.is_some() {
            edit.group = None;
            edit.pack = None;
        } else {
            ui.memory_mut(|memory| memory.request_focus(field_id));
        }
    }
    let field_width = if typing { pill.width() - 66. } else { 88. };
    let field = Rect::from_min_max(
        button.right_top() + Vec2::new(2., 7.),
        pill.left_bottom() + Vec2::new(33. + field_width, -5.),
    );
    if selected.is_none() {
        let response = ui.put(
            field,
            egui::TextEdit::singleline(&mut edit.query)
                .id(field_id)
                .hint_text("Поиск")
                .margin(egui::Margin::ZERO)
                .frame(egui::Frame::NONE)
                .font(FontId::proportional(13.)),
        );
        if response.changed() {
            edit.pack = None;
            edit.query_changed_at = ui.input(|input| input.time);
        }
    }
    if typing {
        let clear = Rect::from_min_size(pill.right_top() - Vec2::new(33., 0.), Vec2::splat(33.));
        let center = clear.center();
        let stroke = Stroke::new(1., color("emojiIconFg"));
        ui.painter()
            .line_segment([center - Vec2::splat(4.), center + Vec2::splat(4.)], stroke);
        ui.painter().line_segment(
            [center + Vec2::new(-4., 4.), center + Vec2::new(4., -4.)],
            stroke,
        );
        if ui
            .interact(clear, field_id.with("clear"), Sense::click())
            .clicked()
        {
            edit.query.clear();
            edit.group = None;
            edit.pack = None;
        }
    } else {
        let bounds = Rect::from_min_max(
            egui::pos2(
                pill.left() + if selected.is_some() { 33. } else { 119. },
                pill.top(),
            ),
            pill.right_bottom(),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(bounds), |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(bounds));
            egui::ScrollArea::horizontal()
                .id_salt("topic-icon-groups")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for group in groups {
                            let (rect, button) =
                                ui.allocate_exact_size(Vec2::new(30., 33.), Sense::click());
                            if !ui.is_rect_visible(rect) {
                                continue;
                            }
                            let active = edit.group == Some(group.id);
                            if active || button.hovered() {
                                ui.painter().rect_filled(
                                    rect.shrink(2.),
                                    15.,
                                    color("windowBgRipple"),
                                );
                            }
                            let art = Rect::from_center_size(rect.center(), Vec2::splat(22.));
                            if let Some(icon) = &group.icon {
                                paint_icon_item_tinted(
                                    ui,
                                    media,
                                    icon,
                                    art,
                                    animate,
                                    color(if active { "emojiSubIconFgActive" } else { "emojiIconFg" }),
                                );
                            } else if let Some(index) = group.emoticons.iter().find_map(|value| crate::ui::emoji_panel::emoji::index_of(value)) {
                                crate::ui::emoji_panel::emoji::paint_emoji(ui.painter(), index, art, Color32::WHITE);
                            }
                            let button = button
                                .on_hover_text(&group.title)
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if button.clicked() {
                                edit.group = Some(group.id);
                                edit.pack = None;
                                edit.query_changed_at = f64::NEG_INFINITY;
                                if selected.is_none() {
                                    button.scroll_to_me(Some(egui::Align::Center));
                                }
                            }
                        }
                    });
                });
        });
    }
}

fn icon_grid(
    ui: &mut egui::Ui,
    media: &mut Library,
    edit: &mut TopicEditor,
    rows: &[&IconChoice],
    defaults: &[IconChoice],
    show_default: bool,
    (height, premium, pending, animate): (f32, bool, bool, bool),
    pack_title: Option<&str>,
) -> bool {
    ui.spacing_mut().interact_size.y = 34.;
    let count = rows.len() + usize::from(show_default);
    let columns = (((ui.available_width() - 12.) / 34.).floor() as usize).max(1);
    let scroll = egui::ScrollArea::vertical()
        .id_salt(("topic-icon-grid", edit.pack, edit.group, &edit.query))
        .max_height(height)
        .auto_shrink([false, false])
        .show_rows(ui, 34., count.div_ceil(columns), |ui, range| {
            for row in range {
                ui.horizontal(|ui| {
                    ui.add_space(8.);
                    for index in row * columns..((row + 1) * columns).min(count) {
                        let choice = index
                            .checked_sub(usize::from(show_default))
                            .and_then(|index| rows.get(index))
                            .copied();
                        let item = choice.map(|choice| &choice.item);
                        let (rect, button) =
                            ui.allocate_exact_size(Vec2::splat(34.), Sense::click());
                        let button = button.on_hover_cursor(egui::CursorIcon::PointingHand);
                        if button.hovered() {
                            ui.painter()
                                .rect_filled(rect.shrink(1.), 6., color("windowBgOver"));
                        }
                        let art = rect.shrink(5.);
                        let locked = item.is_some_and(|item| {
                            !premium
                                && !defaults
                                    .iter()
                                    .any(|choice| choice.item.doc.id() == item.doc.id())
                        });
                        if let Some(item) = item {
                            paint_icon_item(ui, media, item, art, animate);
                            if !pending && button.is_pointer_button_down_on() && edit.hold.is_none()
                            {
                                edit.hold = Some((item.clone(), ui.input(|input| input.time)));
                            }
                        } else {
                            paint_topic_background(
                                ui,
                                art,
                                false,
                                edit.color,
                                edit.title.trim(),
                                Color32::WHITE,
                                12.,
                            );
                        }
                        let previewed = edit.hold.as_ref().is_some_and(|(_, started)| {
                            ui.input(|input| input.time) - started >= PREVIEW_HOLD
                        });
                        if button.clicked() && !pending && !previewed {
                            if locked && let Some(item) = item {
                                let until = ui.input(|input| input.time) + 3.;
                                edit.premium_icon =
                                    Some((item.clone(), pack_title.map(str::to_owned), until));
                            } else {
                                edit.icon = item.cloned();
                                edit.premium_icon = None;
                            }
                        }
                    }
                });
            }
        });
    if count == 0 {
        ui.painter().text(
            scroll.inner_rect.center(),
            Align2::CENTER_CENTER,
            "Ничего не найдено",
            FontId::proportional(13.),
            color("windowSubTextFg"),
        );
    }
    scroll.state.clamped_offset().y + scroll.inner_rect.height() + 34. >= scroll.content_size.y
}

fn draw_premium_toast(
    ui: &mut egui::Ui,
    media: &mut Library,
    edit: &mut TopicEditor,
    body: Rect,
    animate: bool,
) -> bool {
    let Some((item, pack, until)) = &edit.premium_icon else {
        return false;
    };
    let remaining = until - ui.input(|input| input.time);
    if remaining <= 0. {
        edit.premium_icon = None;
        return false;
    }
    ui.ctx()
        .request_repaint_after(Duration::from_secs_f64(remaining));
    let toast = Rect::from_center_size(
        body.center_bottom() - Vec2::new(0., 44.),
        Vec2::new((body.width() - 16.).min(380.), 58.),
    );
    let layer = egui::LayerId::new(
        egui::Order::Tooltip,
        ui.scope_id().with("topic-icon-premium"),
    );
    let toast_ui = egui::Ui::new(
        ui.ctx().clone(),
        layer.id,
        egui::UiBuilder::new().layer_id(layer).max_rect(toast),
    );
    toast_ui.painter().rect_filled(toast, 8., color("toastBg"));
    let art = Rect::from_center_size(toast.left_center() + Vec2::new(33., 0.), Vec2::splat(30.));
    paint_icon_item(&toast_ui, media, item, art, animate);
    let text_pos = toast.min + Vec2::new(62., 10.);
    toast_ui.painter().text(
        text_pos,
        Align2::LEFT_TOP,
        pack.as_deref().unwrap_or("Telegram Premium"),
        semibold(13.),
        color("toastFg"),
    );
    toast_ui.painter().text(
        text_pos + Vec2::new(0., 17.),
        Align2::LEFT_TOP,
        "Этот эмодзи доступен с Premium",
        FontId::proportional(12.),
        color("toastFg"),
    );
    let action = Rect::from_center_size(
        toast.right_center() - Vec2::new(49., 0.),
        Vec2::new(92., 44.),
    );
    toast_ui.painter().text(
        action.center(),
        Align2::CENTER_CENTER,
        "Подробнее",
        semibold(13.),
        color("mediaviewTextLinkFg"),
    );
    toast_ui
        .interact(action, layer.id.with("open"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn draw_held_preview(
    ui: &mut egui::Ui,
    media: &mut Library,
    edit: &mut TopicEditor,
    body: Rect,
    animate: bool,
) {
    if !ui.input(|input| input.pointer.primary_down()) {
        edit.hold = None;
        return;
    }
    let Some((item, started)) = &edit.hold else {
        return;
    };
    let remaining = started + PREVIEW_HOLD - ui.input(|input| input.time);
    if remaining > 0. {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(remaining));
        return;
    }
    let layer = egui::LayerId::new(
        egui::Order::Tooltip,
        ui.scope_id().with("topic-icon-preview"),
    );
    let mut preview = egui::Ui::new(
        ui.ctx().clone(),
        layer.id,
        egui::UiBuilder::new().layer_id(layer).max_rect(body),
    );
    preview.set_clip_rect(body);
    preview.painter().rect_filled(body, 0., color("layerBg"));
    let rect = Rect::from_center_size(body.center(), Vec2::splat((body.height() / 3.).min(160.)));
    if !paint_icon_item(&preview, media, item, rect, animate) {
        egui::Spinner::new().size(20.).paint_at(
            &preview,
            Rect::from_center_size(body.center(), Vec2::splat(20.)),
        );
    }
}

fn paint_icon_item(
    ui: &egui::Ui,
    media: &mut Library,
    item: &Item,
    rect: Rect,
    animate: bool,
) -> bool {
    paint_icon_item_tinted(ui, media, item, rect, animate, color("windowFg"))
}

fn paint_icon_item_tinted(
    ui: &egui::Ui,
    media: &mut Library,
    item: &Item,
    rect: Rect,
    animate: bool,
    tint: Color32,
) -> bool {
    let tint = if item.uses_text_color() {
        tint
    } else {
        Color32::WHITE
    };
    media.paint_preview(ui, item, rect, animate, tint)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loaded_picker_renders_in_the_night_theme() {
        let context = egui::Context::default();
        crate::ui::theme::Embedded::Night.select(&context);
        let state = super::super::State {
            icons: Some(IconCatalog {
                defaults: Vec::new(),
                packs: Vec::new(),
                groups: Vec::new(),
            }),
            ..Default::default()
        };
        let mut media = Library::default();
        let mut edit = TopicEditor::new(None);
        let mut output = context.run_ui(egui::RawInput::default(), |ui| {
            ui.set_width(320.0);
            picker(ui, &mut media, &state, &mut edit, (188.0, true, false, true));
        });
        output.textures_delta.clear();
    }
}

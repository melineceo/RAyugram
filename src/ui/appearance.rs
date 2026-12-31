pub(super) mod layer;
use crate::ui::theme::color as palette_color;
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Pos2, Rect, Response, Sense, Vec2};

use crate::ui::{
    assets::{Assets, MenuIcon, paint_icon},
    controls::{paint_toggle, toggle},
    style::SemanticPalette,
    theme::semibold,
};

pub(in crate::ui) mod input_menu;

macro_rules! native_icon {
    ($path:literal) => {
        include_bytes!($path).as_slice()
    };
}

// `settings/settings.style`: the compact no-icon rows use padding (22, 10, 22, 8).
// Settings rows use boxTextStyle (14px) and the profile toggle's right inset.
// `settingsButton` adds 10px above and below the inherited 20px content.
const SETTINGS_ROW_HEIGHT: f32 = crate::ui::style::metrics::SETTINGS_ROW_CONTENT_HEIGHT + 20.0;
const SETTINGS_NO_ICON_ROW_HEIGHT: f32 = crate::ui::style::metrics::SETTINGS_ROW_HEIGHT;
const SETTINGS_ICON_TEXT_LEFT: f32 = crate::ui::style::metrics::SETTINGS_ICON_TEXT_LEFT;
const SETTINGS_TEXT_LEFT: f32 = crate::ui::style::metrics::SETTINGS_TEXT_LEFT;
const SETTINGS_TEXT_SIZE: f32 = crate::ui::style::metrics::BOX_FONT_SIZE;
const SETTINGS_RIGHT_LABEL_SIZE: f32 = crate::ui::style::metrics::BOX_FONT_SIZE;
const SETTINGS_RIGHT_PADDING: f32 = 22.0;
const SETTINGS_TOGGLE_RIGHT: f32 = crate::ui::style::metrics::SETTINGS_TOGGLE_SKIP;
const TOGGLE_WIDTH: f32 = crate::ui::style::metrics::TOGGLE_WIDTH;
const TOGGLE_HEIGHT: f32 = crate::ui::style::metrics::TOGGLE_HEIGHT;
const WALLPAPER_PREVIEW_SIZE: f32 = 76.0;
const WALLPAPER_PREVIEW_RADIUS: f32 = 3.0;
const WALLPAPER_PREVIEW_LEFT: f32 = 22.0;
const WALLPAPER_PREVIEW_TOP: f32 = 11.0;
const WALLPAPER_PREVIEW_BOTTOM: f32 = 12.0;
const WALLPAPER_PREVIEW_SKIP: f32 = 16.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum QuickAction {
    #[default]
    Reply,
    React,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppearanceState {
    pub large_emoji: bool,
    pub emoji_input: super::emoji_panel::input::Options,
    pub loop_animated_stickers: bool,
    pub send_with_ctrl_enter: bool,
    pub dialog_swipe: super::dialog_quick::Action,
    pub quick_action: QuickAction,
    pub corner_reply: bool,
    pub corner_reaction: bool,
    pub next_channel: bool,
    pub adaptive_for_wide: bool,
    pub text_scale_percent: u16,
    pub wallpaper_opacity_percent: u16,
    pub wallpaper_enabled: bool,
    pub wallpaper_tiled: bool,
}

impl Default for AppearanceState {
    fn default() -> Self {
        Self {
            large_emoji: true,
            emoji_input: Default::default(),
            loop_animated_stickers: true,
            send_with_ctrl_enter: false,
            dialog_swipe: Default::default(),
            quick_action: QuickAction::Reply,
            corner_reply: true,
            corner_reaction: true,
            next_channel: true,
            adaptive_for_wide: true,
            text_scale_percent: 100,
            wallpaper_opacity_percent: 100,
            wallpaper_enabled: true,
            wallpaper_tiled: false,
        }
    }
}

#[derive(Default)]
pub struct Actions {
    pub emoji_sets: bool,
    pub sticker_packs: bool,
    pub name_color: bool,
    pub wallpaper: Option<super::wallpapers::Choice>,
    pub font: bool,
    pub archive: bool,
    pub shortcuts: bool,
    pub theme: Option<super::theme::Embedded>,
    pub accent: Option<Option<u32>>,
}

/// Keep the line count of the full layout and minimize its width, as in
/// lib_ui's FindNiceTooltipWidth and FlatLabel::setTryMakeSimilarLines.
pub(super) fn balanced_label(
    ui: &egui::Ui, mut job: egui::text::LayoutJob, min_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut best = ui.painter().layout_job(job.clone());
    if best.rows.len() > 1 {
        let mut high = job.wrap.max_width.floor() as i32;
        let mut low = min_width.max(0.) as i32;
        while high - low > 1 {
            let test = low + (high - low) / 2;
            job.wrap.max_width = test as f32;
            let candidate = ui.painter().layout_job(job.clone());
            if candidate.size().y <= best.size().y {
                best = candidate;
                high = test;
            } else { low = test; }
        }
    }
    best
}

pub(crate) fn check(ui:&mut egui::Ui,label:&str,value:bool)->bool {
    checkbox(ui, label, value, 42.)
}

fn checkbox(ui: &mut egui::Ui, label: &str, value: bool, height: f32) -> bool {
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let fg = palette_color("windowFg");
    let font = FontId::proportional(14.);
    let localized = super::language::text(label);
    let (text, width) = elided_text(ui, &localized, font.clone(), fg, (row.width() - 81.).max(1.));
    // Ui::Checkbox::updateNaturalWidth, defaultBoxCheckbox.width = -46.
    // The check view and the widget include 8px margins on either side.
    let center = row.left_center() + egui::vec2(33., 0.);
    let rect = Rect::from_min_size(
        center - egui::vec2(19., 19.),
        egui::vec2((width + 107.).min((row.width() - 16.).max(1.)), 38.),
    );
    let id = ui.scope_id().with(label);
    let response = ui.interact(rect.intersect(row), id, Sense::click());
    super::settings_search::highlight_choice(ui, label, rect);
    let click = response.clicked();
    response.widget_info(|| egui::WidgetInfo::selected(
        egui::Role::CheckBox, ui.is_enabled(), value ^ click, label,
    ));
    super::controls::check_with_id(
        ui, id, Rect::from_center_size(center, Vec2::splat(22.)), value ^ click, response.hovered(),
    );
    let shortened = text != *localized;
    ui.painter().text(center + egui::vec2(26., 0.), Align2::LEFT_CENTER, text, font, fg);
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if shortened {
        response.on_hover_text(localized.as_ref());
    }
    click
}

pub(super) const ADAPTIVE_LABEL: &str = "Выравнивание для широких экранов";

pub(super) fn adaptive_label() -> &'static str {
    crate::telegram::settings_security::labels::tr("lng_settings_adaptive_wide", ADAPTIVE_LABEL)
}

fn layout_key(ctx: &egui::Context) -> egui::Id {
    egui::Id::unique(("adaptive-chat-layout", ctx.viewport_id()))
}

// Window::Adaptive::chatLayoutValue is independent of adaptiveForWide.
// Otherwise turning this preference off would hide its own checkbox.
pub(super) fn observe_history_width(ui: &egui::Ui) {
    let key = layout_key(ui.ctx());
    let wide = ui.available_width() >= super::window::ADAPTIVE_CHAT_WIDE_WIDTH;
    ui.data_mut(|d| d.insert_temp(key, wide));
}

fn background_options(ui: &mut egui::Ui, state: &mut AppearanceState, can_tile: bool) {
    if can_tile && checkbox(ui, "Замостить фон", state.wallpaper_tiled, 32.) {
        state.wallpaper_tiled = !state.wallpaper_tiled;
    }
    let key = layout_key(ui.ctx());
    if ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false) {
        if checkbox(ui, adaptive_label(), state.adaptive_for_wide, 32.) {
            state.adaptive_for_wide = !state.adaptive_for_wide;
        }
    } else {
        // A search hit can target a folded SlideWrap on a narrow window.
        let pos = ui.next_widget_position() + egui::vec2(0., 16.);
        super::settings_search::highlight(ui, adaptive_label(), Rect::from_min_size(pos, Vec2::ZERO));
    }
    ui.add_space(15.);
}

pub fn show(
    ui: &mut egui::Ui,
    state: &mut AppearanceState,
    app: &mut crate::app::RAyugramApp,
    actions: &mut Actions,
) -> bool {
    let previous = *state;
    let premium=super::settings_store::is_premium(app);
    let accents=&app.settings.theme_accents;
    let font_label=super::font_picker::label(&app.settings.font_family);
    ui.add_space(14.0);
    subsection_title(ui, "Темы");
    let theme = super::theme::Embedded::current();
    actions.theme = super::theme_selector::show(ui, accents);
    if !super::theme::Embedded::custom(){
        actions.accent = super::theme::accent::show(ui, theme, accents[theme as usize]);
    }

    divider_bar(ui);
    ui.add_space(14.0);
    subsection_title(ui, "Настройки темы");
    let color_row = source_settings_row(ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/colors.png"),
        "Цвет имени",None,!app.ayu.streamer_mode);
    actions.name_color=color_row.clicked();
    if !app.ayu.streamer_mode && let Some((color,_))=app.name_color.account_color_sample(){
        super::name_color::indicator(ui,app,color_row.rect.right_center()-egui::vec2(32.,0.),color);
    }
    let switch=source_settings_row(ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/night_mode.png"),
        "Смена темы на ночную",Some(if app.settings.system_night{"Системная"}else{"Нет"}),true).clicked();
    actions.font = source_settings_row(
        ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/fonts.png"),
        "Семейство шрифтов",
        Some(font_label),
        true,
    )
    .clicked();

    if switch {super::desktop_themes::toggle_system(app);}
    ui.add_space(12.0);
    super::desktop_themes::section(ui,app);
    divider_bar(ui);
    ui.add_space(6.0);
    subsection_title(ui, "Обои для чатов");
    actions.wallpaper = wallpaper_row(ui, state, &app.assets.background);
    background_options(ui, state, app.settings.wallpaper_can_tile);
    divider_bar(ui);
    ui.add_space(6.0);
    subsection_title(ui, "Быстрое действие с чатом");
    super::dialog_quick::settings(ui, &mut state.dialog_swipe);

    ui.add_space(12.0);
    subsection_title(ui, "Стикеры и эмодзи");
    super::emoji_panel::input::settings(ui, state, premium);

    actions.sticker_packs=source_settings_row(ui,native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/stickers.png"),
        super::emoji_panel::packs::label(),None,true).clicked();
    actions.emoji_sets=source_settings_row(ui,native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/emoji.png"),
        super::emoji_panel::emoji::sets::title(),None,true).clicked();
    ui.add_space(12.0);
    divider_bar(ui);
    ui.add_space(6.0);
    subsection_title(ui, "Сообщения");
    ui.add_space(5.0); // settingsSendTypeSkip
    if radio_row(ui, "Отправка по Enter", !state.send_with_ctrl_enter) {
        state.send_with_ctrl_enter = false;
    }
    let ctrl_enter = if cfg!(target_os = "macos") { "Отправка по ⌘+Enter" } else { "Отправка по Ctrl+Enter" };
    if radio_row(ui, ctrl_enter, state.send_with_ctrl_enter) {
        state.send_with_ctrl_enter = true;
    }
    ui.add_space(12.0);
    if radio_row(ui, "Ответ по двойному нажатию", state.quick_action == QuickAction::Reply) {
        state.quick_action = QuickAction::Reply;
    }
    let (quick, favorite) = radio_with_action(ui, "Реакция по двойному нажатию", state.quick_action == QuickAction::React, 64.);
    super::emoji_panel::favorites::button(ui, app, favorite);
    if quick {
        state.quick_action = QuickAction::React;
    }
    ui.add_space(5.0);
    if check(ui,"Кнопка ответа в сообщениях",state.corner_reply){state.corner_reply=!state.corner_reply;}
    if check(ui,"Кнопка реакции в сообщениях",state.corner_reaction){state.corner_reaction=!state.corner_reaction;}
    if check(ui,"Пролистывание до следующего канала",state.next_channel){state.next_channel=!state.next_channel;}
    ui.add_space(6.);
    super::desktop_themes::content(ui,app);
    ui.add_space(6.);
    actions.shortcuts = source_settings_row(
        ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/shortcut.png"),
        "Сочетания клавиш",
        None,
        true,
    )
    .clicked();
    actions.archive = source_settings_row(
        ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/archive.png"),
        "Настройки архива",
        None,
        true,
    )
    .clicked();

    *state != previous
}

pub(super) fn radio_row(ui: &mut egui::Ui, label: &str, selected: bool) -> bool {
    radio_with_action(ui, label, selected, 0.).0
}

fn radio_with_action(ui: &mut egui::Ui, label: &str, selected: bool, reserve: f32) -> (bool, Rect) {
    let (mut rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::hover());
    let right = rect.right();
    rect.max.x -= reserve;
    let action = Rect::from_min_max(rect.right_top(), egui::pos2(right, rect.bottom()));
    let response = ui.interact(rect, ui.next_auto_id().with("radio"), Sense::click());
    super::settings_search::highlight(ui, label, rect);
    let center = rect.left_center() + Vec2::new(33.0, 0.0);
    super::controls::paint_radio(ui, response.id, center, selected);
    paint_left_elided(ui, rect, label, FontId::proportional(14.0), palette_color("windowFg"),
        rect.left() + 60.0, rect.right() - 22.0);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, response.enabled(), selected, label));
    (response.on_hover_cursor(CursorIcon::PointingHand).clicked(), action)
}

pub(crate) fn subsection_title(ui: &mut egui::Ui, title: &str) {
    // `layers/layers.style: defaultSubsectionTitle` — boxFontSize semibold,
    // `windowActiveTextFg`, padding margins(22px, 7px, 10px, 9px).
    let palette = SemanticPalette::current();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 35.0), Sense::hover());
    let font = semibold(crate::ui::style::fonts::SUBSECTION_TITLE_FONT_SIZE);
    let (display, _) = elided_text(
        ui,
        &super::language::text(title),
        font.clone(),
        palette.window_active_text_fg,
        rect.width() - SETTINGS_TEXT_LEFT - 10.0,
    );
    let ink = ui.painter().text(
        rect.left_top() + Vec2::new(SETTINGS_TEXT_LEFT, 7.0),
        Align2::LEFT_TOP,
        display,
        font,
        palette.window_active_text_fg,
    );
    super::settings_search::highlight_label(ui, title, ink);
}

pub(crate) fn divider_bar(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 8.0), Sense::hover());
    paint_divider(ui, rect);
}

pub(super) fn paint_divider(ui: &egui::Ui, rect: Rect) {
    macro_rules! divider_masks {
        ($edge:literal) => {
            [
                include_bytes!(concat!(
                    "../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/box_divider_",
                    $edge,
                    ".png"
                ))
                .as_slice(),
                include_bytes!(concat!(
                    "../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/box_divider_",
                    $edge,
                    "@2x.png"
                ))
                .as_slice(),
                include_bytes!(concat!(
                    "../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/box_divider_",
                    $edge,
                    "@3x.png"
                ))
                .as_slice(),
            ]
        };
    }
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, palette_color("boxDividerBg"));
    let color = palette_color("boxDividerFg");
    let top = super::assets::load_adaptive_mask(ui.ctx(), "divider-top", divider_masks!("top"));
    let bottom =
        super::assets::load_adaptive_mask(ui.ctx(), "divider-bottom", divider_masks!("bottom"));
    let size = Vec2::new(rect.width(), 5.0);
    paint_icon(
        painter,
        &top,
        Rect::from_min_size(rect.left_top(), size),
        color,
    );
    paint_icon(
        painter,
        &bottom,
        Rect::from_min_size(rect.left_bottom() - Vec2::new(0.0, 5.0), size),
        color,
    );
}

pub(crate) fn section_divider(ui: &mut egui::Ui) {
    ui.add_space(6.0);
    divider_bar(ui);
    ui.add_space(6.0);
}

pub(crate) fn divider_text(ui: &mut egui::Ui, value: &str) {
    divider_text_sized(ui, value, 13.);
}

pub(crate) fn compact_divider_text(ui: &mut egui::Ui, value: &str) {
    // Fit a single reference line despite small Open Sans advance differences.
    // Keep normal wrapping on narrower panels.
    let max = (ui.available_width() - 2. * SETTINGS_TEXT_LEFT).max(1.);
    let width = ui.painter().layout_no_wrap(
        value.to_owned(), FontId::proportional(13.), palette_color("windowSubTextFg")
    ).size().x;
    let size = (13. * (max - 1.) / width.max(1.)).min(13.);
    divider_text_sized(ui, value, if size >= 12.5 { size } else { 13. });
}

/// Preserve two lines at standard width despite different font advance rounding.
/// Narrow windows and longer translations can still wrap to more lines.
pub(super) fn profile_username_description(ui: &mut egui::Ui, text: &str) {
    let max = (ui.available_width() - 2. * SETTINGS_TEXT_LEFT).max(1.);
    let fg = palette_color("windowSubTextFg");
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), FontId::proportional(13.), fg, max);
    let mut galley = ui.painter().layout_job(job.clone());
    if max >= 347. && galley.rows.len() == 3 {
        for spacing in [-0.10, -0.20, -0.30] {
            job.sections[0].format.extra_letter_spacing = spacing;
            let tighter = ui.painter().layout_job(job.clone());
            if tighter.rows.len() == 2 {
                galley = tighter;
                break;
            }
        }
    }
    draw_divider_text(ui, galley);
}

fn divider_text_sized(ui: &mut egui::Ui, value: &str, size: f32) {
    let palette = SemanticPalette::current();
    let width = ui.available_width();
    let galley = ui.painter().layout(
        value.to_owned(),
        FontId::proportional(size),
        palette.window_sub_text_fg,
        (width - 2.0 * SETTINGS_TEXT_LEFT).max(1.0),
    );
    draw_divider_text(ui, galley);
}

fn draw_divider_text(ui: &mut egui::Ui, galley: std::sync::Arc<egui::Galley>) {
    let palette = SemanticPalette::current();
    let width = ui.available_width();
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(width, galley.size().y + 24.0), Sense::hover());
    paint_divider(ui, rect);
    ui.painter().galley(
        rect.left_top() + Vec2::new(SETTINGS_TEXT_LEFT, 8.0),
        galley,
        palette.window_sub_text_fg,
    );
}

pub(crate) fn divider_text_with_link(ui: &mut egui::Ui, text: &str, link: &str) -> bool {
    divider_text_with_inline_link(ui, &format!("{text} "), link, "")
}

pub(crate) fn divider_text_with_inline_link(
    ui: &mut egui::Ui,
    before: &str,
    link: &str,
    after: &str,
) -> bool {
    wrapped_divider_link(ui,before,&link.replace(' ', "\u{a0}"),after)
}

pub(crate) fn wrapped_divider_link(ui:&mut egui::Ui,before:&str,link:&str,after:&str)->bool {
    divider_link(ui,before,link,after,None)
}

pub(super) fn divider_link(ui:&mut egui::Ui,before:&str,link:&str,after:&str,copy:Option<&str>)->bool {
    paragraph_link(ui,before,link,after,copy,true)
}

pub(super) fn paragraph_link(ui:&mut egui::Ui,before:&str,link:&str,after:&str,copy:Option<&str>,divider:bool)->bool {
    let palette = SemanticPalette::current();
    let width = ui.available_width();
    let font = FontId::proportional(13.0);
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = (width - 2.0 * SETTINGS_TEXT_LEFT).max(1.0);
    job.append(
        before,
        0.0,
        egui::TextFormat::simple(font.clone(), palette.window_sub_text_fg),
    );
    job.append(
        link,
        0.0,
        egui::TextFormat::simple(font.clone(), palette.window_active_text_fg),
    );
    job.append(
        after,
        0.0,
        egui::TextFormat::simple(font, palette.window_sub_text_fg),
    );
    if link.contains(' ') && !before.is_empty() {
        // For wrapping links, fit a word before counting the trailing space
        // as Qt does. Compensate for Open Sans advances at 13 px without
        // moving the panel margins or splitting the translation by hand.
        let trailing = ui.painter().layout_no_wrap(
            " ".into(), FontId::proportional(13.), palette.window_sub_text_fg,
        );
        job.wrap.max_width += trailing.size().x;
        for section in &mut job.sections {
            section.format.extra_letter_spacing = -0.15;
        }
    }
    let galley = ui.painter().layout_job(job);
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(width, galley.size().y + if divider {24.}else{0.}), Sense::hover());
    let pos = rect.left_top() + Vec2::new(SETTINGS_TEXT_LEFT, if divider {8.} else {0.});
    if divider {paint_divider(ui, rect);}
    paint_link(ui, pos, galley, before, link, copy, palette.window_sub_text_fg)
}

pub(super) fn paint_link(
    ui:&mut egui::Ui, pos:Pos2, galley:std::sync::Arc<egui::Galley>, before:&str,
    link:&str, copy:Option<&str>, foreground:egui::Color32,
)->bool {
    let palette = SemanticPalette::current();
    let start = galley.pos_from_cursor(egui::text::CCursor {
        index: egui::text::CharIndex(before.chars().count()),
        prefer_next_row: true,
    });
    let end = galley.pos_from_cursor(egui::text::CCursor::new(
        before.chars().count() + link.chars().count(),
    ));
    let mut spans=Vec::new();
    for row in &galley.rows {
        let bounds=row.rect();
        if bounds.bottom()<=start.top()+0.1 || bounds.top()>=end.bottom()-0.1 {continue;}
        let left=if bounds.contains(start.center()) || (bounds.top()-start.top()).abs()<1. {start.left()}else{bounds.left()};
        let right=if bounds.contains(end.center()) || (bounds.top()-end.top()).abs()<1. {end.right()}else{bounds.right()};
        spans.push(egui::Rect::from_min_max(egui::pos2(left,bounds.top()),egui::pos2(right,bounds.bottom())).translate(pos.to_vec2()));
    }
    ui.painter().galley(pos, galley, foreground);
    let mut hovered=false;
    let mut clicked=false;
    for (i,span) in spans.iter().enumerate() {
        let response=ui.interact(*span,ui.make_persistent_id(("divider-text-link",before,i)),Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if let Some(address)=copy {copy_link_menu(&response,address);}
        hovered|=response.hovered();
        clicked|=response.clicked();
    }
    if hovered {
        for span in spans {
            ui.painter().hline(span.x_range(),span.bottom(),egui::Stroke::new(1.,palette.window_active_text_fg));
        }
    }
    clicked
}

pub(super) fn copy_link_menu(response:&Response,address:&str){
    copy_value_menu(response, "Копировать ссылку", address);
}

// PopupMenu anchors a top-level menu five pixels away from the cursor.
// Preserve that point across frames, including while moving into submenus.
fn menu_point(response: &Response, pressed: bool) -> Option<Pos2> {
    let ctx = &response.ctx;
    let id = egui::Popup::default_response_id(response);
    let saved = id.with("point");
    if pressed {
        let at = response.interact_pointer_pos().unwrap_or(response.rect.center()) + Vec2::new(5., 0.);
        ctx.data_mut(|data| data.insert_temp(saved, at));
        Some(at)
    } else if egui::Popup::is_id_open(ctx, id) {
        ctx.data(|data| data.get_temp(saved))
    } else {
        None
    }
}

pub(super) fn menu_at_pointer(response: &Response) -> Option<egui::Popup<'_>> {
    let at = menu_point(response, response.clicked())?;
    Some(egui::Popup::menu(response)
        .open_memory(response.clicked().then_some(egui::SetOpenCommand::Bool(true)))
        .at_position(at).align(egui::RectAlign::BOTTOM_START).gap(0.))
}

pub(super) fn context_at_pointer(response: &Response) -> Option<egui::Popup<'_>> {
    let at = menu_point(response, response.secondary_clicked())?;
    Some(egui::Popup::context_menu(response).at_position(at).align(egui::RectAlign::BOTTOM_START))
}

pub(super) fn copy_value_menu(response:&Response, label: &str, address:&str){
    let Some(menu)=context_at_pointer(response)else{return};
    menu.frame(super::chats::popup_frame().inner_margin(egui::Margin::symmetric(0,7)))
        .show(|ui|{
            ui.spacing_mut().item_spacing=Vec2::ZERO;
            let label = crate::ui::language::text(label);
            let w = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(13.), palette_color("windowFg")).size().x;
            ui.set_width(156f32.max(w+34.));
            let click=super::chats::menu_row(ui,None,label.as_ref(),palette_color("windowFg"));
            if click.clicked()||click.secondary_clicked(){ui.ctx().copy_text(address.to_owned());ui.close();}
        });
}

pub(crate) fn setting_title_row(ui: &mut egui::Ui, title: &str) {
    settings_row_response(ui, SETTINGS_TEXT_LEFT, title, None, false, true);
}

pub(crate) fn no_icon_settings_row(
    ui: &mut egui::Ui,
    title: &str,
    right: Option<&str>,
    enabled: bool,
) -> Response {
    settings_row_response(ui, SETTINGS_TEXT_LEFT, title, right, enabled, enabled)
}

pub(crate) fn settings_row(
    ui: &mut egui::Ui,
    assets: &Assets,
    icon: MenuIcon,
    title: &str,
    right: Option<&str>,
    enabled: bool,
) -> Response {
    let response =
        settings_row_response(ui, SETTINGS_ICON_TEXT_LEFT, title, right, enabled, enabled);
    settings_icon(ui, &response, &assets.menu[&icon], enabled);
    response
}

pub(crate) fn source_settings_row(
    ui: &mut egui::Ui,
    source: &'static [u8],
    title: &str,
    right: Option<&str>,
    enabled: bool,
) -> Response {
    let response =
        settings_row_response(ui, SETTINGS_ICON_TEXT_LEFT, title, right, enabled, enabled);
    settings_icon(ui, &response, &source_texture(ui, source), enabled);
    response
}

pub(super) fn settings_icon(ui: &egui::Ui, response: &Response, texture: &egui::TextureHandle, enabled: bool) {
    let rect = response.rect;
    paint_icon(
        ui.painter(),
        texture,
        Rect::from_center_size(
            Pos2::new(rect.left() + 32.0, rect.center().y),
            Vec2::splat(24.0),
        ),
        if enabled {
            palette_color("windowBoldFg") // menuIconColor
        } else {
            palette_color("windowSubTextFg")
        },
    );
}

pub(crate) fn source_texture(ui: &egui::Ui, source: &'static [u8]) -> egui::TextureHandle {
    let id = egui::Id::unique(("settings-source-icon", source.as_ptr(), source.len()));
    if let Some(texture) = ui.ctx().data(|data| data.get_temp(id)) {
        return texture;
    }
    let texture = crate::ui::assets::load_mask(ui.ctx(), "settings-source-icon", source);
    ui.ctx()
        .data_mut(|data| data.insert_temp(id, texture.clone()));
    texture
}

pub(super) fn settings_row_response(
    ui: &mut egui::Ui,
    text_left: f32,
    title: &str,
    right: Option<&str>,
    interactive: bool,
    enabled: bool,
) -> Response {
    let palette = SemanticPalette::current();
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(
            ui.available_width(),
            if text_left == SETTINGS_TEXT_LEFT {
                SETTINGS_NO_ICON_ROW_HEIGHT
            } else {
                SETTINGS_ROW_HEIGHT
            },
        ),
        if interactive {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let over = interactive && (response.hovered() || response.is_pointer_button_down_on());
    if over {
        ui.painter().rect_filled(rect, 0.0, palette.window_bg_over);
    }
    super::settings_search::row(ui, title, &response);
    let localized = super::language::text(title);
    let title = localized.as_ref();
    let title_color = if !enabled {
        palette.window_sub_text_fg
    } else if over {
        palette.window_bold_fg_over
    } else {
        palette.window_bold_fg
    };
    let right_color = if enabled {
        palette.window_active_text_fg
    } else {
        palette.window_sub_text_fg
    };
    let title_font = FontId::proportional(SETTINGS_TEXT_SIZE);
    // SettingsButton draws at padding.top (10), and a 14 px Open Sans
    // line has a 19 px box. Use Qt's integer mid-line, including for
    // the 38 px no-icon variant with 8 px of bottom padding.
    let label = |value: &str, font: FontId, ink: Color32, available: f32| {
        let (text, _) = elided_text(ui, value, font.clone(), ink, available);
        let raw = ui.painter().layout_no_wrap(text, font, ink);
        let fitted = super::theme::pixel_text(raw.clone());
        if fitted.size().x <= available { fitted } else { raw }
    };
    let available = rect.width() - text_left - SETTINGS_RIGHT_PADDING;
    let title = label(title, title_font, title_color, available);
    let title_width = title.size().x;
    ui.painter().galley(
        Pos2::new(rect.left() + text_left, rect.center().y - title.size().y / 2.),
        title,
        title_color,
    );
    if let Some(right) = right {
        // CreateRightLabel uses the same text width as the row on its left.
        let right_skip = crate::ui::style::metrics::SETTINGS_RIGHT_SKIP;
        let free = available - title_width - right_skip;
        if free > 0. {
            let right = label(right, FontId::proportional(SETTINGS_RIGHT_LABEL_SIZE), right_color, free);
            ui.painter().galley(
                Pos2::new(rect.right() - right_skip - right.size().x, rect.center().y - right.size().y / 2.),
                right,
                right_color,
            );
        }
    }
    if interactive {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

pub(crate) fn toggle_row(ui: &mut egui::Ui, title: &str, value: &mut bool, enabled: bool) -> bool {
    toggle_row_with_badge(ui, title, value, enabled, false)
}

pub(crate) fn toggle_row_with_badge(
    ui: &mut egui::Ui,
    title: &str,
    value: &mut bool,
    enabled: bool,
    beta: bool,
) -> bool {
    toggle_row_inner(ui, title, value, enabled, beta, None)
}

/// settingsButtonNoIconLocked inherits infoProfileButton's 20 px toggle skip.
pub(super) fn lockable_toggle_row(
    ui: &mut egui::Ui, title: &str, value: &mut bool, enabled: bool, locked: bool,
) -> bool {
    toggle_row_inner(ui, title, value, enabled, false, Some(locked))
}

fn toggle_row_inner(
    ui: &mut egui::Ui,
    title: &str,
    value: &mut bool,
    enabled: bool,
    beta: bool,
    lock: Option<bool>,
) -> bool {
    let palette = SemanticPalette::current();
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), SETTINGS_NO_ICON_ROW_HEIGHT),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let over = enabled && (response.hovered() || response.is_pointer_button_down_on());
    if over {
        ui.painter().rect_filled(rect, 0.0, palette.window_bg_over);
    }
    super::settings_search::row(ui, title, &response);
    let toggle_rect = Rect::from_center_size(
        Pos2::new(
            rect.right() - SETTINGS_TOGGLE_RIGHT - TOGGLE_WIDTH / 2.0,
            rect.center().y,
        ),
        Vec2::new(TOGGLE_WIDTH, TOGGLE_HEIGHT),
    );
    let text_rect = rect.translate(Vec2::new(0.0, 1.0));
    let title_position = Pos2::new(rect.left() + SETTINGS_TEXT_LEFT, text_rect.center().y);
    let title_color = if !enabled {
        palette.window_sub_text_fg
    } else if over {
        palette.window_bold_fg_over
    } else {
        palette.window_bold_fg
    };
    let title_width = paint_left_elided(
        ui,
        text_rect,
        &super::language::text(title),
        FontId::proportional(SETTINGS_TEXT_SIZE),
        title_color,
        title_position.x,
        toggle_rect.left() - SETTINGS_RIGHT_PADDING - if beta { 34.0 } else { 0.0 },
    );
    if beta {
        let badge_rect = Rect::from_min_size(
            Pos2::new(title_position.x + title_width + 4.0, title_position.y - 8.0),
            Vec2::new(34.0, 16.0),
        );
        ui.painter()
            .rect_filled(badge_rect, 4.0, palette.window_bg_active);
        ui.painter().text(
            badge_rect.center(),
            Align2::CENTER_CENTER,
            "BETA",
            semibold(10.0),
            palette.window_fg_active,
        );
    }
    if lock == Some(true) {
        // The row still opens Premium. Never flip the preference or animate
        // the thumb when the user doesn't have access to the switch.
        let open = enabled && response.clicked();
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, title));
        let fg = palette_color(if over { "menuIconFgOver" } else { "menuIconFg" });
        paint_toggle(ui, response.id, toggle_rect, false, palette_color("windowBgActive"), fg);
        let icon = source_texture(ui, native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/info/info_rights_lock@2x.png"));
        paint_icon(ui.painter(), &icon, Rect::from_min_size(toggle_rect.min + Vec2::splat(2.), Vec2::splat(16.)), fg);
        if enabled { response.on_hover_cursor(CursorIcon::PointingHand); }
        open
    } else {
        settings_toggle(ui, response, toggle_rect, title, value, enabled)
    }
}

pub(crate) fn toggle_source_row(
    ui: &mut egui::Ui,
    source: &'static [u8],
    title: &str,
    value: &mut bool,
    enabled: bool,
) -> bool {
    toggle_icon_row(ui, title, value, enabled, |ui, response| {
        settings_icon(ui, response, &source_texture(ui, source), enabled);
    })
}

pub(crate) fn toggle_icon_row(
    ui: &mut egui::Ui,
    title: &str,
    value: &mut bool,
    enabled: bool,
    icon: impl FnOnce(&egui::Ui, &Response),
) -> bool {
    let palette = SemanticPalette::current();
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), SETTINGS_ROW_HEIGHT),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let over = enabled && (response.hovered() || response.is_pointer_button_down_on());
    if over {
        ui.painter().rect_filled(rect, 0.0, palette.window_bg_over);
    }
    super::settings_search::row(ui, title, &response);
    let toggle_rect = Rect::from_center_size(
        Pos2::new(
            rect.right() - SETTINGS_TOGGLE_RIGHT - TOGGLE_WIDTH / 2.0,
            rect.center().y,
        ),
        Vec2::new(TOGGLE_WIDTH, TOGGLE_HEIGHT),
    );
    paint_left_elided(
        ui,
        rect,
        title,
        FontId::proportional(SETTINGS_TEXT_SIZE),
        if !enabled {
            palette.window_sub_text_fg
        } else if over {
            palette.window_bold_fg_over
        } else {
            palette.window_bold_fg
        },
        rect.left() + SETTINGS_ICON_TEXT_LEFT,
        toggle_rect.left() - SETTINGS_RIGHT_PADDING,
    );
    icon(ui, &response);
    settings_toggle(ui, response, toggle_rect, title, value, enabled)
}

pub(super) fn settings_toggle(
    ui: &egui::Ui,
    response: Response,
    rect: Rect,
    title: &str,
    value: &mut bool,
    enabled: bool,
) -> bool {
    let enabled = enabled && response.enabled();
    let changed = enabled && response.clicked();
    if changed {
        *value = !*value;
    }
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, *value, title));
    // `SettingsButton::onStateChanged` applies `toggleOver` across the whole row.
    paint_toggle(
        ui,
        response.id,
        rect,
        *value,
        palette_color("windowBgActive"),
        if enabled && response.hovered() {
            palette_color("menuIconFgOver")
        } else {
            palette_color("menuIconFg")
        },
    );
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand);
    }
    changed
}

pub(crate) fn toggle_at(
    ui: &mut egui::Ui,
    rect: Rect,
    id: egui::Id,
    value: &mut bool,
    enabled: bool,
) -> bool {
    let mut overlay = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    toggle(&mut overlay, id, value, enabled).changed()
}

#[cfg(test)]
#[test]
fn settings_toggle_keeps_full_row_height() {
    let ctx = egui::Context::default();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let start = ui.next_widget_position().y;
        toggle_row(ui, "Один", &mut false, true);
        toggle_row(ui, "Два", &mut true, true);
        assert_eq!(
            ui.next_widget_position().y - start,
            2.0 * SETTINGS_NO_ICON_ROW_HEIGHT
        );
    });
    output.textures_delta.clear();
}

pub(crate) fn paint_left_elided(
    ui: &egui::Ui,
    row: Rect,
    value: &str,
    font: FontId,
    color: Color32,
    left: f32,
    right: f32,
) -> f32 {
    let (value, width) = elided_text(ui, value, font.clone(), color, right - left);
    if !value.is_empty() {
        ui.painter().text(
            Pos2::new(left, row.center().y),
            Align2::LEFT_CENTER,
            value,
            font,
            color,
        );
    }
    width
}

pub(crate) fn elided_text(
    ui: &egui::Ui,
    value: &str,
    font: FontId,
    color: Color32,
    available: f32,
) -> (String, f32) {
    if available <= 0.0 {
        return (String::new(), 0.0);
    }
    let full_width = ui
        .painter()
        .layout_no_wrap(value.to_owned(), font.clone(), color)
        .rect
        .width();
    if full_width <= available {
        return (value.to_owned(), full_width);
    }

    let mut result = "…".to_owned();
    let mut result_width = ui
        .painter()
        .layout_no_wrap(result.clone(), font.clone(), color)
        .rect
        .width();
    if result_width > available {
        return (String::new(), 0.0);
    }
    for (index, _) in value.char_indices() {
        let candidate = format!("{}…", &value[..index]);
        let width = ui
            .painter()
            .layout_no_wrap(candidate.clone(), font.clone(), color)
            .rect
            .width();
        if width > available {
            break;
        }
        result = candidate;
        result_width = width;
    }
    (result, result_width)
}

fn wallpaper_row(
    ui: &mut egui::Ui,
    state: &AppearanceState,
    wallpaper: &egui::TextureHandle,
) -> Option<super::wallpapers::Choice> {
    let palette = SemanticPalette::current();
    let row_height = WALLPAPER_PREVIEW_TOP + WALLPAPER_PREVIEW_SIZE + WALLPAPER_PREVIEW_BOTTOM;
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), row_height), Sense::hover());
    let preview_rect = Rect::from_min_size(
        rect.min + Vec2::new(WALLPAPER_PREVIEW_LEFT, WALLPAPER_PREVIEW_TOP),
        Vec2::splat(WALLPAPER_PREVIEW_SIZE),
    );
    paint_wallpaper(ui, state, wallpaper, preview_rect, WALLPAPER_PREVIEW_RADIUS);

    let controls_left = preview_rect.right() + WALLPAPER_PREVIEW_SKIP;
    for (choice, title, top) in [
        (super::wallpapers::Choice::Gallery, "Выбрать из галереи", 2.),
        (super::wallpapers::Choice::File, "Выбрать файл", 36.),
    ] {
        let origin = egui::pos2(controls_left, rect.top() + WALLPAPER_PREVIEW_TOP + top);
        let galley = ui.painter().layout_no_wrap(
            title.into(),
            FontId::proportional(14.),
            palette.window_active_text_fg,
        );
        let target = Rect::from_min_size(origin, galley.size()).intersect(rect);
        super::settings_search::highlight(ui, title, target.expand(2.));
        let response = ui
            .interact(target.expand(2.), ui.scope_id().with(title), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        ui.painter()
            .with_clip_rect(rect)
            .galley(origin, galley, palette.window_active_text_fg);
        if response.hovered() {
            ui.painter().line_segment(
                [target.left_bottom(), target.right_bottom()],
                egui::Stroke::new(1., palette.window_active_text_fg),
            );
        }
        if response.clicked() {
            return Some(choice);
        }
    }
    None
}
pub(crate) fn paint_wallpaper(
    ui: &egui::Ui,
    state: &AppearanceState,
    wallpaper: &egui::TextureHandle,
    rect: Rect,
    radius: f32,
) {
    if !rect.is_positive() {
        return;
    }
    ui.painter()
        .rect_filled(rect, radius, palette_color("sideBarBg"));
    paint_wallpaper_layer(ui,state,wallpaper,rect,radius,1.);
}

pub(super) fn paint_wallpaper_layer(
    ui:&egui::Ui, state:&AppearanceState, wallpaper:&egui::TextureHandle, rect:Rect, radius:f32, alpha:f32,
) {
    let opacity = state.wallpaper_opacity_percent.min(100);
    if !state.wallpaper_enabled || opacity == 0 {
        return;
    }
    let alpha = (f32::from(opacity)*2.55*alpha).round() as u8;
    let size = wallpaper.size_vec2();
    let scale = (rect.width() / size.x).max(rect.height() / size.y);
    let uv = if state.wallpaper_tiled {
        Rect::from_min_size(Pos2::ZERO, rect.size() * ui.ctx().pixels_per_point() / size)
    } else {
        Rect::from_center_size(egui::pos2(0.5, 0.5), rect.size() / (size * scale))
    };
    let tint = Color32::from_white_alpha(alpha);
    if radius == 0.0 {
        ui.painter().image(wallpaper.id(), rect, uv, tint);
        return;
    }
    egui::Image::new(wallpaper)
        .uv(uv)
        .tint(tint)
        .corner_radius(radius)
        .paint_at(ui, rect);
}

#[cfg(test)]
#[test]
fn wallpaper_draws_one_untiled_image_and_honors_saved_settings() {
    let context = egui::Context::default();
    let texture = context.load_texture(
        "wallpaper-test",
        egui::ColorImage::filled([1, 1], palette_color("sideBarBg")),
        Default::default(),
    );
    for (enabled, opacity, expected) in
        [(true, 100, 1), (true, 37, 1), (false, 100, 0), (true, 0, 0)]
    {
        let state = AppearanceState {
            wallpaper_enabled: enabled,
            wallpaper_opacity_percent: opacity,
            ..Default::default()
        };
        let mut output = context.run_ui(Default::default(), |ui| {
            paint_wallpaper(
                ui,
                &state,
                &texture,
                Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 900.0)),
                0.0,
            );
        });
        let meshes = context.tessellate(output.shapes, output.pixels_per_point);
        output.textures_delta.clear();
        let image_quads: usize = meshes
            .iter()
            .filter_map(|p| match &p.primitive {
                egui::epaint::Primitive::Mesh(mesh) if mesh.texture_id == texture.id() => {
                    Some(mesh.indices.len() / 6)
                }
                _ => None,
            })
            .sum();
        assert_eq!(image_quads, expected);
    }
}

use eframe::egui::{self, Align2, Color32, FontId, Id, Pos2, Rect, Response, Sense, Stroke, Vec2};

use super::{
    assets::MenuIcon,
    theme::{color as palette_color, semibold},
    widgets::avatar,
};
use crate::{app::RAyugramApp, ui::SettingsPage};

mod about;
mod snow;

pub enum DrawerAction {
    SelectChat(i64),
    ReadLocal,
    ReadServer,
}

// window_main_menu.style and window.style (mainMenuButton used by MainMenu::setupMenu).
const DRAWER_WIDTH: f32 = 274.0;
const COVER_HEIGHT: f32 = 134.0;
const ROW_HEIGHT: f32 = 40.0;
const ROW_ICON_LEFT: f32 = 21.0;
const ROW_TEXT_LEFT: f32 = 61.0;
const ROW_RIGHT_PADDING: f32 = 20.0;
const ROW_TOGGLE_SKIP: f32 = 19.0;
const TOP_SKIP: f32 = 6.0;
const FOOTER_HEIGHT_MIN: f32 = 80.0;

const HOME: &str = "https://ayugram.one";
const SOURCE: &str = "https://github.com/AyuGram/AyuGramDesktop";
const LICENSE: &str = "https://github.com/AyuGram/AyuGramDesktop/blob/dev/LICENSE";
const CHANGELOG: &str = "https://github.com/AyuGram/AyuGramDesktop/releases";
const ABOUT_ID: &str = "drawer-about";

macro_rules! masks {
    ($source:literal, $name:literal) => {
        [
            include_bytes!(concat!($source, $name, ".png")),
            include_bytes!(concat!($source, $name, "@2x.png")),
            include_bytes!(concat!($source, $name, "@3x.png")),
        ]
    };
}

pub fn show_main_menu(app: &mut RAyugramApp, root: &mut egui::Ui) -> Option<DrawerAction> {
    if about::show(root, app) || !app.menu_animation.is_visible() {
        return None;
    }
    let viewport = super::window::body_rect(root);
    let drawer = app.menu_animation.rect_for(Rect::from_min_size(
        viewport.min,
        Vec2::new(DRAWER_WIDTH, viewport.height()),
    ));
    let outside = Rect::from_min_max(
        Pos2::new(drawer.right().max(viewport.left()), viewport.top()),
        viewport.max,
    );
    let enabled = app.show_menu && root.is_enabled();
    let mut close = enabled
        && !egui::Popup::is_any_open(root.ctx())
        && root.memory(|memory| memory.top_modal_layer().is_none())
        && root.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    egui::Area::new(Id::unique("main-menu-backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(viewport.min)
        .default_size(viewport.size())
        .constrain(false)
        .fade_in(false)
        .show(root.ctx(), |ui| {
            ui.set_clip_rect(viewport);
            let response = ui.allocate_rect(outside, Sense::click());
            ui.painter().rect_filled(
                outside,
                0.,
                palette_color("layerBg").gamma_multiply(app.menu_animation.progress()),
            );
            paint_drawer_shadow(ui, drawer, viewport);
            close |= enabled && response.clicked();
        });
    let accounts = Id::unique(("drawer-accounts", app.account.id));
    let mut result = None;
    egui::Area::new(Id::unique("main-menu-drawer"))
        .order(egui::Order::Foreground)
        .fixed_pos(drawer.min)
        .default_size(drawer.size())
        .constrain(false)
        .fade_in(false)
        .show(root.ctx(), |ui| {
            ui.set_clip_rect(viewport);
            ui.allocate_rect(drawer, Sense::hover());
            ui.painter()
                .rect_filled(drawer, 0., palette_color("mainMenuBg"));
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(drawer)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| {
                    if !enabled {
                        ui.visuals_mut().disabled_alpha = 1.;
                        ui.disable();
                    }
                    let cover =
                        Rect::from_min_size(drawer.min, Vec2::new(DRAWER_WIDTH, COVER_HEIGHT));
                    close |= show_cover(ui, app, cover, accounts);
                    let items = Rect::from_min_max(cover.left_bottom(), drawer.right_bottom());
                    ui.scope_builder(egui::UiBuilder::new().max_rect(items), |ui| {
                        show_items(ui, app, items.height(), accounts, &mut result, &mut close);
                    });
                },
            );
        });
    if close {
        app.show_menu = false;
        root.ctx().request_repaint();
    }
    result
}

fn show_cover(ui: &mut egui::Ui, app: &mut RAyugramApp, cover: Rect, accounts: Id) -> bool {
    let account_ui = accounts.with("expanded");
    let expanded = ui.data(|data| data.get_temp::<bool>(account_ui).unwrap_or(false));
    let picture = Rect::from_min_size(cover.min + Vec2::new(24., 20.), Vec2::splat(48.));
    if app.account.id != 0 {
        app.request_avatar(app.account.id);
    }
    let picture_button = ui.interact(picture, accounts.with("avatar"), Sense::click());
    let toggle_button = ui.interact(
        Rect::from_min_max(cover.min + Vec2::new(0., 84.), cover.max),
        accounts.with("toggle"),
        Sense::click(),
    );
    for response in [picture_button.clone(), toggle_button.clone()] {
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), expanded, "Аккаунты")
        });
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }

    let status = super::ayu_settings::profile_status(app);
    let badge = (status.is_none() && !app.ayu.streamer_mode
        && !app.ayu.hide_premium_statuses
        && app.profile.as_ref().is_some_and(|profile| profile.premium))
    .then(|| {
        super::assets::load_adaptive_mask(
            ui.ctx(),
            "drawer-premium",
            masks!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                "dialogs/dialogs_premium"
            ),
        )
    });
    let name = app.display_text(&app.account.name);
    let font = semibold(13.);
    let color = palette_color("windowBoldFg");
    let extra = super::profile_badges::current(app);
    let primary_width = if status.is_some(){24.}else if badge.is_some(){22.}else{0.};
    let reserved = primary_width + if extra.is_some(){24.}else{0.};
    let (name, width) = super::appearance::elided_text(
        ui,
        name,
        font.clone(),
        color,
        cover.width() - 26. - 60. - reserved,
    );
    let position = cover.min + Vec2::new(26., 84.);
    ui.painter()
        .text(position, Align2::LEFT_TOP, name, font, color);
    // The seasonal cover is behind the child widgets, over the painted name.
    snow::paint(ui, cover, app.settings.embedded_theme, app.menu_animation.progress() == 1.);
    paint_account_avatar(ui, app, picture);
    if let Some(document) = status {
        app.emoji_panel.media.paint_inline_preview(
            ui, document, Rect::from_min_size(position + Vec2::new(width + 3., -1.), Vec2::splat(20.)),
            super::power::effective(ui.ctx()).emoji_status, palette_color("dialogsVerifiedIconBg"),
        );
    } else if let Some(badge) = badge {
        crate::ui::paint_icon(
            ui.painter(),
            &badge,
            Rect::from_min_size(position + Vec2::new(width + 4., 0.), Vec2::new(18., 16.)),
            palette_color("dialogsVerifiedIconBg"),
        );
    }
    if status.is_some() || primary_width!=0. {
        let target=Rect::from_min_size(position+Vec2::new(width+3.,-1.),Vec2::splat(20.));
        super::emoji_panel::status::button(ui,app,target,true);
    }
    if let Some(badge)=extra{
        super::profile_badges::paint(ui,app,badge,position+Vec2::new(width+primary_width+14.,9.));
    }
    let link = draw_link(
        ui,
        Id::unique("drawer-ayu-settings"),
        cover.min + Vec2::new(26., 103.),
        "Настройки AyuGram",
        FontId::proportional(13.),
        palette_color("windowActiveTextFg"),
    );
    if link.clicked() {
        app.open_settings(SettingsPage::Ayu);
    } else if picture_button.clicked() || toggle_button.clicked() {
        ui.data_mut(|data| data.insert_temp(account_ui, !expanded));
        ui.ctx().request_repaint();
    }
    let center = cover.right_bottom() - Vec2::splat(30.);
    let progress = ui.ctx().animate_bool_with_time(
        accounts.with("arrow"),
        expanded,
        super::power::interface_duration(ui.ctx(), 0.2),
    );
    let rotation = egui::emath::Rot2::from_angle(progress * std::f32::consts::PI);
    ui.painter().add(egui::Shape::line(
        [Vec2::new(-6., -3.), Vec2::new(0., 3.), Vec2::new(6., -3.)]
            .into_iter()
            .map(|point| center + rotation * point)
            .collect(),
        Stroke::new(1.5, palette_color("windowSubTextFg")),
    ));
    horizontal_rule(ui, cover.left(), cover.right(), cover.bottom() - 1.);
    link.clicked()
}

fn show_items(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    height: f32,
    accounts: Id,
    result: &mut Option<DrawerAction>,
    close: &mut bool,
) {
    let style = &mut ui.spacing_mut().scroll;
    style.floating = true;
    style.bar_width = 4.;
    style.floating_width = 4.;
    style.floating_allocated_width = 0.;
    let width = ui.available_width();
    egui::ScrollArea::vertical()
        .id_salt("main-menu-items")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_min_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let start = ui.cursor().top();
            ui.add_space(TOP_SKIP);
            if ui.data(|data| {
                data.get_temp::<bool>(accounts.with("expanded"))
                    .unwrap_or(false)
            }) {
                *close |= account_rows(ui, app);
                divider(ui);
            }
            if super::archive_preferences::layout(app).in_menu
            && (!app.archived_chats.is_empty() || app.archive_story_counts().0>0) {
            use super::archive_preferences::menu;
            use crate::model::ARCHIVE_ROW_ID;
            let (rect,response)=ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_HEIGHT),Sense::click());
            let ink=row_background(ui,rect,&response);
            let icon=super::assets::load_adaptive_mask(ui.ctx(),"main-menu-archive",super::channel_tools::resource!("menu/archive_open"));
            super::assets::paint_icon(ui.painter(),&icon,
                Rect::from_min_size(rect.min+Vec2::new(ROW_ICON_LEFT,8.),Vec2::splat(24.)),palette_color("windowBoldFg"));
            paint_row_text(ui,rect,crate::telegram::settings_security::labels::tr("lng_archived_name","Архив"),ink,false);
            menu::unread_badge(ui,app,rect,true);
            menu::show(ui,&response,app,menu::Origin::Drawer);
            if response.clicked() {
                if ui.input(|i|i.modifiers.ctrl) {
                    app.open_peer_window(ARCHIVE_ROW_ID);
                } else if !app.show_archive {
                    *result=Some(DrawerAction::SelectChat(ARCHIVE_ROW_ID));
                }
                *close=true;
            }
            divider(ui);
        }
        if app.ayu.show_my_profile_in_drawer {
                if row(ui, &app.assets, MenuIcon::Profile, "Мой профиль", None).clicked()
                {
                    super::peer_info::open_self(app);
                    *close = true;
                }
            }
            let bots = app.extras.bots.as_deref().unwrap_or_default();
            if app.ayu.show_bots_in_drawer {
                for bot in bots.iter().filter(|b|app.extras.attach.icons.contains_key(&b.id)) {
                    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_HEIGHT), Sense::click());
                    let color = row_background(ui,rect,&response);
                    let icon_rect = Rect::from_min_size(rect.min + Vec2::new(ROW_ICON_LEFT, 8.),Vec2::splat(24.));
                    if let Some(icon)=app.extras.attach.icons.get(&bot.id){
                        crate::ui::paint_icon(ui.painter(),icon,icon_rect,palette_color("windowBoldFg"));
                    }
                    paint_row_text(ui,rect,&bot.title,color,false);
                    super::extras::attach::context(app,bot,&response);
                    if response.clicked() {
                        app.extras.launch=Some(bot.clone());
                        *close=true;
                    }
                }
            }
            if app.ayu.show_my_profile_in_drawer || (app.ayu.show_bots_in_drawer && !bots.is_empty()) {
                divider(ui);
            }
            for (visible, icon, label, page) in [
                (
                    app.ayu.show_new_group_in_drawer,
                    MenuIcon::Groups,
                    "Создать группу",
                    super::directory::Page::Group,
                ),
                (
                    app.ayu.show_new_channel_in_drawer,
                    MenuIcon::Channel,
                    "Создать канал",
                    super::directory::Page::Channel,
                ),
                (
                    app.ayu.show_contacts_in_drawer,
                    MenuIcon::Contacts,
                    "Контакты",
                    super::directory::Page::Contacts,
                ),
            ] {
                if visible && row(ui, &app.assets, icon, label, None).clicked() {
                    super::directory::open(app, page);
                    *close = true;
                }
            }
            if app.ayu.show_calls_in_drawer
                && row(ui, &app.assets, MenuIcon::Calls, "Звонки", None).clicked()
            {
                app.open_call_log();
                *close = true;
            }
            if app.ayu.show_saved_messages_in_drawer
                && row(ui, &app.assets, MenuIcon::Saved, "Избранное", None).clicked()
            {
                *result = Some(DrawerAction::SelectChat(app.account.id));
                *close = true;
            }
            if app.ayu.show_l_read_toggle_in_drawer
                && row(
                    ui,
                    &app.assets,
                    MenuIcon::LocalRead,
                    "Прочитать всё локально",
                    None,
                )
                .clicked()
            {
                *result = Some(DrawerAction::ReadLocal);
            }
            if app.ayu.show_s_read_toggle_in_drawer
                && row(
                    ui,
                    &app.assets,
                    MenuIcon::ServerRead,
                    "Прочитать всё на сервере",
                    None,
                )
                .clicked()
            {
                *result = Some(DrawerAction::ReadServer);
                *close = true;
            }
            if row(ui, &app.assets, MenuIcon::Settings, "Настройки", None).clicked() {
                app.open_settings(SettingsPage::Main);
                *close = true;
            }
            if app.ayu.show_night_mode_toggle_in_drawer {
                night_mode_row(ui, app);
            }
            if app.ayu.show_ghost_toggle_in_drawer {
                let active = app
                    .ayu
                    .ghost_profile(app.account.id as u64)
                    .is_ghost_mode_active();
                if row(
                    ui,
                    &app.assets,
                    MenuIcon::Ghost,
                    "Режим призрака",
                    Some(active),
                )
                .clicked()
                {
                    app.set_ghost_mode(!active);
                }
            }
            if app.ayu.show_streamer_toggle_in_drawer
                && row(
                    ui,
                    &app.assets,
                    MenuIcon::Streamer,
                    "Режим стримера",
                    Some(app.ayu.streamer_enabled()),
                )
                .clicked()
            {
                app.set_streamer_mode(!app.ayu.streamer_enabled());
            }
            let footer_height = (height - (ui.cursor().top() - start)).max(FOOTER_HEIGHT_MIN);
            *close |= footer(ui, footer_height);
        });
}

fn night_mode_row(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    use super::theme::Embedded::{Classic, Night, NightGreen};
    let dark = matches!(app.settings.embedded_theme, Night | NightGreen);
    if row(ui, &app.assets, MenuIcon::Night, "Ночной режим", Some(dark)).clicked() {
        let saved = app.settings.day_and_night[usize::from(!dark)];
        let theme = match (dark, saved) {
            (true, Night | NightGreen) => Classic,
            (false, theme) if !matches!(theme, Night | NightGreen) => Night,
            _ => saved,
        };
        app.set_embedded_theme(theme);
    }
}

fn row(
    ui: &mut egui::Ui,
    assets: &crate::ui::Assets,
    icon: MenuIcon,
    label: &str,
    checked: Option<bool>,
) -> Response {
    let id = Id::unique(("main-menu-row", icon));
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_HEIGHT), Sense::hover());
    let response = ui.interact(rect, id, Sense::click());
    let color = row_background(ui, rect, &response);
    response.widget_info(|| match checked {
        Some(value) => {
            egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), value, label)
        }
        None => egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label),
    });
    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.left() + ROW_ICON_LEFT, rect.top() + 8.),
        Vec2::splat(24.),
    );
    crate::ui::paint_icon(
        ui.painter(),
        &assets.menu[&icon],
        icon_rect,
        palette_color("windowBoldFg"),
    );
    paint_row_text(ui, rect, &super::language::text(label), color, checked.is_some());
    if let Some(value) = checked {
        let size = Vec2::new(32., 18.);
        let pos = Pos2::new(
            rect.right() - ROW_TOGGLE_SKIP - size.x,
            rect.center().y - size.y / 2.,
        );
        super::controls::paint_toggle(
            ui,
            id,
            Rect::from_min_size(pos, size),
            value,
            palette_color("windowBgActive"),
            palette_color(if response.hovered() {
                "menuIconFgOver"
            } else {
                "menuIconFg"
            }),
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn row_background(ui: &egui::Ui, rect: Rect, response: &Response) -> Color32 {
    if response.is_pointer_button_down_on() {
        ui.painter()
            .rect_filled(rect, 0., palette_color("windowBgRipple"));
    } else if response.hovered() || response.has_focus() {
        ui.painter()
            .rect_filled(rect, 0., palette_color("windowBgOver"));
    }
    palette_color(if response.hovered() {
        "windowBoldFgOver"
    } else {
        "windowBoldFg"
    })
}

fn paint_row_text(ui: &egui::Ui, rect: Rect, label: &str, color: Color32, toggle: bool) {
    let margin = if toggle { ROW_TOGGLE_SKIP + 32. } else { 0. };
    let font = semibold(13.);
    let available = rect.width() - ROW_TEXT_LEFT - ROW_RIGHT_PADDING - margin;
    let (label, _) = super::appearance::elided_text(ui, label, font.clone(), color, available);
    ui.painter().text(
        Pos2::new(rect.left() + ROW_TEXT_LEFT, rect.center().y + 1.),
        Align2::LEFT_CENTER,
        label,
        font,
        color,
    );
}

fn paint_account_avatar(ui: &mut egui::Ui, app: &RAyugramApp, rect: Rect) {
    let name = app.display_text(&app.account.name);
    let texture = (!app.ayu.streamer_mode)
        .then(|| app.avatars.get(&app.account.id))
        .flatten();
    if texture.is_some() {
        avatar(ui, rect, texture, name, app.account.id);
    } else if let Some(texture) =
        crate::ui::cached_fallback_texture(ui.ctx(), app.account.id, app.ayu.avatar_corners)
    {
        super::paint_icon(ui.painter(), &texture, rect, Color32::WHITE);
        if !app.ayu.streamer_mode {
            super::avatar::paint_letter(ui.painter(), rect, name, Color32::WHITE);
        }
    }
}

pub(super) fn account_rows(ui: &mut egui::Ui, app: &mut RAyugramApp) -> bool {
    let mut close = false;
    if app.accounts.rows.len() > 1 {
        for index in 0..app.accounts.rows.len() {
            let entry = &app.accounts.rows[index];
            let slot = entry.slot;
            let active = entry.id == app.account.id;
            if account_row(ui, app, entry) {
                if !active {
                    app.accounts.activate(slot);
                }
                close = true;
            }
        }
    }
    if app.accounts.can_add() {
        let label = "Добавить аккаунт";
        let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_HEIGHT), Sense::click());
        let color = row_background(ui, rect, &response);
        let center = rect.left_center() + Vec2::new(33., 0.);
        ui.painter().circle_filled(center, 10., palette_color("windowBgActive"));
        let icon = super::assets::load_adaptive_mask(ui.ctx(), "account-list-add",
            masks!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/", "settings/add"));
        super::paint_icon(ui.painter(), &icon, Rect::from_center_size(center, Vec2::splat(20.)), palette_color("windowFgActive"));
        paint_row_text(ui, rect, &super::language::text(label), color, false);
        super::settings_search::highlight(ui, label, rect);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            app.accounts.add();
            close = true;
        }
    }
    close
}

fn account_row(ui: &mut egui::Ui, app: &RAyugramApp, entry: &crate::app::accounts::Entry) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_HEIGHT), Sense::click());
    let color = row_background(ui, rect, &response);
    let name = app.display_text(&entry.name);
    let active = app.account.id == entry.id;
    let center = Pos2::new(rect.left() + 35., rect.center().y);
    let picture = Rect::from_center_size(center, Vec2::splat(26.));
    if active {
    paint_account_avatar(ui, app, picture);
    let rounding = crate::ayu::userpic::AvatarCorners::new(
        app.ayu.avatar_corners,
        crate::ayu::userpic::DEFAULT_AVATAR_CORNERS,
    )
    .map_or(16., |shape| shape.radius(32.) as f32);
    ui.painter().rect_stroke(
        picture.expand(3.),
        rounding,
        Stroke::new(2., palette_color("windowBgActive")),
        egui::StrokeKind::Middle,
    );
    } else {
        let texture = (!app.ayu.streamer_mode).then(|| app.accounts.avatars.get(&entry.id)).flatten();
        avatar(ui, picture, texture, name, entry.id);
    }
    let count = app.accounts.unread.get(&entry.id).copied().unwrap_or_default();
    let mut text_rect = rect;
    if !active && count > 0 && !app.ayu.hide_notification_counters && !app.ayu.streamer_mode {
        let text = ui.painter().layout_no_wrap(count.to_string(), semibold(11.), palette_color("windowFgActive"));
        let width = (text.size().x + 10.).max(18.);
        let center = rect.right_center() - Vec2::new(ROW_RIGHT_PADDING + width / 2., 0.);
        ui.painter().rect_filled(Rect::from_center_size(center, Vec2::new(width, 18.)), 9., palette_color("windowBgActive"));
        ui.painter().galley(center - text.size() / 2., text, palette_color("windowFgActive"));
        text_rect.max.x -= width + 6.;
    }
    paint_row_text(ui, text_rect, name, color, false);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), active, name)
    });
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn paint_drawer_shadow(ui: &egui::Ui, drawer: Rect, viewport: Rect) {
    let rect = Rect::from_min_size(drawer.right_top(), Vec2::new(10., viewport.height()));
    let mask = super::assets::load_adaptive_mask(
        ui.ctx(),
        "drawer-box-shadow",
        masks!(
            "../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/",
            "round_shadow_box_left"
        ),
    );
    ui.painter().image(
        mask.id(),
        rect,
        Rect::from_min_max(egui::pos2(1., 0.), egui::pos2(0., 1.)),
        palette_color("windowShadowFg"),
    );
}

fn divider(ui: &mut egui::Ui) {
    ui.add_space(TOP_SKIP);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.), Sense::hover());
    horizontal_rule(ui, rect.left(), rect.right(), rect.top());
    ui.add_space(TOP_SKIP);
}

fn horizontal_rule(ui: &egui::Ui, left: f32, right: f32, y: f32) {
    ui.painter().rect_filled(
        Rect::from_min_max(egui::pos2(left, y), egui::pos2(right, y + 1.)),
        0.,
        palette_color("shadowFg"),
    );
}

fn draw_link(
    ui: &egui::Ui,
    id: Id,
    pos: Pos2,
    label: &str,
    font: FontId,
    color: Color32,
) -> Response {
    let galley = ui.painter().layout_no_wrap(label.into(), font, color);
    let rect = Rect::from_min_size(pos, galley.size());
    let response = ui.interact(rect, id, Sense::click());
    ui.painter().galley(pos, galley, color);
    if response.hovered() || response.has_focus() {
        ui.painter()
            .hline(rect.x_range(), rect.bottom(), Stroke::new(1., color));
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, ui.is_enabled(), label));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn version_label() -> String {
    let arch = if cfg!(all(windows, target_arch = "x86_64")) {
        " x64"
    } else if cfg!(all(windows, target_arch = "aarch64")) {
        " arm64"
    } else {
        ""
    };
    format!("{}{arch}", env!("CARGO_PKG_VERSION"))
}

fn version_link(ui: &egui::Ui, id: Id, pos: Pos2, label: &str) -> Response {
    let hit = draw_link(
        ui, id, pos, label, FontId::proportional(13.), palette_color("windowSubTextFg"),
    ).on_hover_text("История версий AyuGram Desktop");
    if hit.clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(CHANGELOG));
    }
    hit
}

fn footer(ui: &mut egui::Ui, height: f32) -> bool {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let tint = palette_color("windowSubTextFg");
    let x = rect.left() + 25.;
    let footer_height = |font| ui.fonts_mut(|fonts| fonts.row_height(&font));
    let bold = semibold(13.);
    let top = rect.bottom() - 38. - footer_height(bold.clone());
    if draw_link(
        ui,
        Id::unique("drawer-home"),
        egui::pos2(x, top),
        "RAyugram Desktop",
        bold,
        tint,
    )
    .clicked()
    {
        ui.ctx().open_url(egui::OpenUrl::new_tab(HOME));
    }
    let font = FontId::proportional(13.);
    let y = rect.bottom() - 17. - footer_height(font.clone());
    let version = version_link(
        ui, Id::unique("drawer-version"), egui::pos2(x, y),
        &format!("Версия {}", version_label()),
    );
    let dash = ui.painter().layout_no_wrap(" – ".into(), font.clone(), tint);
    let about_x = version.rect.right() + dash.size().x;
    ui.painter().galley(version.rect.right_top(), dash, tint);
    if draw_link(
        ui,
        Id::unique("drawer-about-link"),
        egui::pos2(about_x, y),
        "О программе",
        font,
        tint,
    )
    .clicked()
    {
        ui.data_mut(|data| data.insert_temp(Id::unique(ABOUT_ID), true));
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn drawer_matches_source_geometry_and_clicks_across_the_toggle_row() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.account.id = 42;
        app.account.name = "Проверка".into();
        app.ayu.show_l_read_toggle_in_drawer = true;
        app.ayu.show_streamer_toggle_in_drawer = true;
        app.show_menu = true;
        let start = Instant::now() - Duration::from_secs(1);
        app.menu_animation.set_visible(true, start);
        app.menu_animation.update(&ctx, Instant::now());

        let frame = |app: &mut RAyugramApp, events| {
            let mut action = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960., 768.))),
                    events,
                    ..Default::default()
                },
                |ui| action = show_main_menu(app, ui),
            );
            output.textures_delta.clear();
            action
        };
        let rect = |key| {
            ctx.read_response(Id::unique(("main-menu-row", key)))
                .unwrap()
                .rect
        };
        let click = |app: &mut RAyugramApp, pos| {
            let mut action = None;
            for pressed in [true, false] {
                action = frame(
                    app,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                )
                .or(action);
            }
            action
        };
        frame(&mut app, vec![]);
        frame(&mut app, vec![]);
        assert_eq!(
            rect(MenuIcon::Profile),
            Rect::from_min_size(egui::pos2(0., 140.), Vec2::new(DRAWER_WIDTH, ROW_HEIGHT))
        );
        assert_eq!(rect(MenuIcon::Groups).top(), 193.);
        assert_eq!(rect(MenuIcon::LocalRead).top(), 393.);
        assert!(matches!(
            click(&mut app, rect(MenuIcon::LocalRead).center()),
            Some(DrawerAction::ReadLocal)
        ));
        assert!(app.show_menu);
        click(
            &mut app,
            rect(MenuIcon::Streamer).left_center() + egui::vec2(80., 0.),
        );
        assert!(app.ayu.streamer_mode);
        click(
            &mut app,
            rect(MenuIcon::Streamer).right_center() - egui::vec2(35., 0.),
        );
        assert!(!app.ayu.streamer_mode);

        let arrow = egui::pos2(244., 104.);
        click(&mut app, arrow);
        frame(&mut app, vec![]);
        assert_eq!(rect(MenuIcon::Profile).top(), 193.);
        click(&mut app, arrow);
        frame(&mut app, vec![]);
        assert_eq!(rect(MenuIcon::Profile).top(), 140.);
        click(&mut app, egui::pos2(330., 120.));
        assert!(!app.show_menu);
    }
}

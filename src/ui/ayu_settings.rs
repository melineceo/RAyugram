use crate::ui::theme::color as palette_color;
use std::ops::RangeInclusive;

mod suggestion;
mod advanced;
mod cover;
pub(crate) mod intro;
mod layer;
#[cfg(test)]
mod tests;
pub(crate) use suggestion::Suggestion;

use eframe::egui::{self, Align2, FontId, Pos2, Rect, Sense, Vec2};

use crate::{
    app::RAyugramApp,
    ayu::{
        ghost::{GhostModeAccountSettings, SendWithoutSoundOption},
        settings::{
            AyuSettings, ChannelBottomButton, ContextMenuVisibility, PeerIdDisplay, checks,
            TranslationProvider,
        },
        userpic::AvatarCorners,
    },
    ui::{
        appearance::{
            divider_bar, divider_text, elided_text, no_icon_settings_row, paint_left_elided,
            section_divider, setting_title_row, settings_row, source_settings_row, source_texture,
            subsection_title, settings_toggle, toggle_row, toggle_row_with_badge, toggle_source_row,
        },
        assets::MenuIcon,
        paint_icon,
        style::SemanticPalette,
        theme::{avatar_gradient, semibold},
        widgets::avatar,
    },
};

macro_rules! native_icon {
    ($path:literal) => {
        include_bytes!($path).as_slice()
    };
}

macro_rules! header_masks {
    ($path:literal) => {
        [
            include_bytes!(concat!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                $path,
                ".png"
            ))
            .as_slice(),
            include_bytes!(concat!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                $path,
                "@2x.png"
            ))
            .as_slice(),
            include_bytes!(concat!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                $path,
                "@3x.png"
            ))
            .as_slice(),
        ]
    };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsPage {
    #[default]
    Main,
    Ayu,
    AyuGhost,
    AyuFilters,
    AyuGeneral,
    AyuAppearance,
    AyuChats,
    AyuOther,
    Account,
    AccountBots,
    Chat,
    Shortcuts,
    Experimental,
    Folders,
    Privacy,
    HistoryTtl,
    Blocked,
    Notifications,
    Devices,
    Websites,
    Advanced,
    Storage,
    Downloads,
    AudioVideo,
    Power,
    Premium,
    Stars,
    Topup,
    Business,
    Gift,
    Language,
}

// Info::LayerWidget::countGeometry is shared by settings and profiles.
pub(super) fn layer_size(viewport:Rect, desired:f32)->(f32,f32){
    const MINIMAL_WIDTH: f32 = 324.;
    const HORIZONTAL_MARGIN:f32 = 48.;
    if viewport.width() < MINIMAL_WIDTH + 2. * HORIZONTAL_MARGIN {
        (viewport.width(),0.)
    }else{
        (desired.min(viewport.width()-2.*HORIZONTAL_MARGIN),(viewport.height()/24.).floor().clamp(20.,40.))
    }
}

pub(super) fn panel_id() -> egui::Id {
    egui::Id::unique("settings-panel")
}

pub fn show_ayu_settings(app: &mut RAyugramApp, root: &mut egui::Ui, _left: f32) {
    if !app.show_settings {
        if app.power.standalone() {
            super::power::show(root.ctx(), app);
            return;
        }
        app.power.close();
    }
    if app.peer_qr.is_some() || !app.settings_animation.is_visible() || (app.show_settings && app.peer_info.in_settings()) {
        return;
    }
    const DESIRED_WIDTH: f32 = 392.0;
    const GIFT_BOX_WIDTH: f32 = 364.0;
    const HEADER_HEIGHT: f32 = 56.0;

    // A menu may consume Escape and disappear while this frame is being drawn.
    let popup_was_open = egui::Popup::is_any_open(root.ctx());
    let page = app.settings_page;
    #[cfg(windows)]
    if page!=SettingsPage::Advanced {app.shell_links.checked=false;app.shell_links.passcode_error=false;}
    if app.show_settings && page == SettingsPage::Main {
        super::settings_privacy::prefetch(app);
    }
    let viewport = super::window::body_rect(root);
    let (width,top_margin)=layer_size(viewport,if page == SettingsPage::Gift { GIFT_BOX_WIDTH } else { DESIRED_WIDTH });

    let available_height = (viewport.height() - top_margin).max(0.0);
    let searching = page == SettingsPage::Main && app.settings_search_active;
    let store_title = super::settings_store::subpage_title(app, page);
    let nested_title = match page {
        SettingsPage::Notifications => app.notification_settings.title(),
        SettingsPage::Privacy | SettingsPage::Blocked => app.privacy_overview.title(),
        SettingsPage::Folders => None,
        SettingsPage::AyuFilters => app.ayu_filter_ui.title(),
        _ => store_title,
    };
    let nested_title = nested_title.map(str::to_owned);
    let artwork = (store_title.is_none()
        && matches!(page, SettingsPage::Premium | SettingsPage::Stars | SettingsPage::Business))
        || (page == SettingsPage::Stars && super::settings_store::stars_cover(app));
    // A result can lead to Main, where the user can open a second search.
    // Keep the scroll and query for each of those screens independently.
    let depth = app.settings_search_return.len();
    let content_height_id =
        egui::Id::unique(("settings-content-height", page as u8, depth, searching, &nested_title));
    let (fresh, source) = layer::enter(root.ctx(), &mut app.settings_scroll_path, content_height_id);
    let layer = layer::Layer::load(root.ctx(), content_height_id, available_height, top_margin);
    let height = layer.height;
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    let final_panel = Rect::from_min_size(
        Pos2::new(
            viewport.center().x - width / 2.0,
            viewport.top() + top_margin,
        ),
        Vec2::new(width, height),
    );
    let slide_distance = final_panel.left() - viewport.left() + width;
    let panel = final_panel.translate(Vec2::new(
        app.settings_animation.slide_x(slide_distance),
        0.0,
    ));
    let clip = panel.intersect(viewport);
    let clip = if clip.is_positive() {
        clip
    } else {
        Rect::NOTHING
    };
    let mut close = false;
    let mut backdrop_click = None;

    egui::Area::new(egui::Id::unique("settings-backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(viewport.min)
        .default_size(viewport.size())
        .constrain(false)
        .fade_in(false)
        .show(root.ctx(), |ui| {
            ui.set_clip_rect(viewport);
            let response = ui.allocate_rect(viewport, Sense::click());
            ui.painter().rect_filled(
                viewport,
                0.0,
                egui::Color32::from_black_alpha(app.settings_animation.overlay_alpha()),
            );
            if response.clicked() {
                backdrop_click = response.interact_pointer_pos();
            }
        });
    let panel_response =
        egui::Area::new(panel_id())
            .order(egui::Order::Foreground)
            .fixed_pos(panel.min)
            .default_size(panel.size())
            .constrain(false)
            .fade_in(false)
            .show(root.ctx(), |ui| {
                ui.set_clip_rect(clip);
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(panel)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                    |ui| {
                        egui::Frame::new()
                            .fill(palette_color("windowBg"))
                            .inner_margin(egui::Margin::ZERO)
                            .corner_radius(layer.corners())
                            .show(ui, |ui| {
                                ui.set_width(width);
                                ui.spacing_mut().item_spacing.y = 0.0;
                                let kind = if searching {
                                    HeaderKind::Section
                                } else if page == SettingsPage::Main && depth > 0 {
                                    HeaderKind::NestedMain
                                } else {
                                    match page {
                                        SettingsPage::Main => HeaderKind::Main,
                                        SettingsPage::Chat => HeaderKind::Themes,
                                        SettingsPage::Experimental if app.settings_scroll_path.len()==1 => HeaderKind::DirectExperimental,
                                        SettingsPage::Experimental => HeaderKind::Experimental,
                                        SettingsPage::Downloads => HeaderKind::Downloads{
                                            direct:app.settings_scroll_path.len()==1,
                                            search:app.storage_ui.downloads.can_search(),
                                        },
                                        SettingsPage::AudioVideo if app.media_settings.standalone => HeaderKind::Standalone,
                                        SettingsPage::Folders if app.folder_actions.standalone => HeaderKind::Standalone,
                                        SettingsPage::AyuFilters if app.ayu_filter_ui.mode.is_none() => HeaderKind::Filters,
                                        SettingsPage::AyuFilters if app.ayu_filter_ui.can_exclude() => HeaderKind::DialogRules,
                                        SettingsPage::AyuFilters => HeaderKind::Rules,
                                        SettingsPage::Account if !app.ayu.streamer_mode
                                            && app.privacy.title().is_none()
                                            && app.account.username.as_ref().is_some_and(|name| !name.is_empty()) => HeaderKind::Account,
                                        SettingsPage::Premium | SettingsPage::Business if artwork => HeaderKind::Artwork,
                                        _ => HeaderKind::Section,
                                    }
                                };
                                let title = if searching {
                                    "Поиск"
                                } else {
                                    nested_title.as_deref().unwrap_or(page_title(page))
                                };
                                let header_rect = Rect::from_min_size(
                                    ui.cursor().min, Vec2::new(width, HEADER_HEIGHT),
                                );
                                let mut header = if artwork {
                                    HeaderActions::default()
                                } else {
                                    ui.allocate_space(header_rect.size());
                                    if page==SettingsPage::Downloads && app.storage_ui.downloads.active_header(){
                                        downloads_header(ui,header_rect,app)
                                    }else{
                                        draw_header(ui, header_rect, title, kind)
                                    }
                                };
                                let search_height = if searching {
                                    super::settings_search::input(ui, &mut app.settings_search)
                                } else if page == SettingsPage::Shortcuts {
                                    super::shortcuts::pinned_search(ui, fresh)
                                } else if page == SettingsPage::Experimental {
                                    super::experimental::pinned_search(ui, fresh, app)
                                } else {
                                    0.0
                                };
                                let pinned_height = if page == SettingsPage::Blocked {
                                    super::settings_search::begin_rows(ui, page);
                                    super::settings_privacy::pinned_blocked(ui, app)
                                } else { 0.0 };
                                // Business::createPinnedToTop has equal min/max heights.
                                // Premium's cover, in contrast, shrinks with the scroll.
                                let fixed_cover = artwork && page == SettingsPage::Business;
                                let header_height = if fixed_cover {
                                    super::settings_store::business::pinned_cover(ui, app)
                                } else if artwork {
                                    0.
                                } else {
                                    HEADER_HEIGHT + search_height + pinned_height
                                };
                                let footer_height = super::settings_store::footer_height(app, page);
                                let salt = ("settings-scroll", page as u8, depth, searching, &nested_title);
                                if fresh {
                                    super::scroll::reset(ui, salt);
                                    reset_expanded_groups(ui.ctx(), page);
                                }
                                let scroll = super::scroll::vertical(ui, salt, false)
                                .scroll_source(source)
                                .auto_shrink([false, true])
                                .max_width(width)
                                .max_height((height - header_height - footer_height - layer.bottom).max(0.0))
                                .content_margin(layer.scroll_margin())
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    super::settings_search::begin_rows(ui, page);
                                    match page {
                                        SettingsPage::Main if searching => super::settings_search::results(ui, app),
                                        SettingsPage::Main => main_settings(ui, app),
                                        SettingsPage::Ayu => ayu_main_settings(ui, app),
                                        SettingsPage::AyuGhost => ayu_ghost_settings(ui, app),
                                        SettingsPage::AyuFilters => ayu_filter_settings(ui, app),
                                        SettingsPage::AyuGeneral => ayu_general_settings(ui, app),
                                        SettingsPage::AyuAppearance => {
                                            ayu_appearance_settings(ui, app)
                                        }
                                        SettingsPage::AyuChats => ayu_chat_settings(ui, app),
                                        SettingsPage::AyuOther => ayu_other_settings(ui, app),
                                        SettingsPage::Account => account_settings(ui, app),
                                        SettingsPage::AccountBots => super::settings_store::business::account_bots(ui, app),
                                        SettingsPage::Chat => chat_settings(ui, app),
                                        SettingsPage::Shortcuts => {
                                            super::shortcuts::editor(ui, app)
                                        }
                                        SettingsPage::Devices | SettingsPage::Websites => {
                                            crate::ui::settings_devices::show(ui, app)
                                        }
                                        SettingsPage::Notifications => {
                                            crate::ui::settings_notifications::show(ui, app)
                                        }
                                        SettingsPage::Privacy | SettingsPage::HistoryTtl | SettingsPage::Blocked => {
                                            crate::ui::settings_privacy::show(ui, app)
                                        }
                                        SettingsPage::Folders => {
                                            crate::ui::settings_folders::show(ui, app)
                                        }
                                        SettingsPage::Advanced => advanced_settings(ui, app),
                                        SettingsPage::Experimental => super::experimental::show(ui,app),
                                        SettingsPage::Storage => super::settings_storage::show(ui, app),
                                        SettingsPage::Downloads=>super::settings_storage::downloads::show(ui,app,(available_height-HEADER_HEIGHT).max(0.)),
                                        SettingsPage::AudioVideo => {
                                            super::settings_media::show(ui, app)
                                        }
                                        SettingsPage::Power => main_settings(ui, app),
                                        SettingsPage::Premium => {
                                            super::settings_store::premium(ui, app, header_rect.top())
                                        }
                                        SettingsPage::Stars => {
                                            super::settings_store::stars(ui, app)
                                        }
                                        SettingsPage::Topup => {
                                            super::settings_store::topup(ui, app)
                                        }
                                        SettingsPage::Business => {
                                            super::settings_store::business(ui, app)
                                        }
                                        SettingsPage::Gift => super::settings_store::gift(ui, app),
                                        SettingsPage::Language => app.open_settings(SettingsPage::Language),
                                    }
                                });
                                super::settings_search::finish_rows(ui);
                                layer.record(ui.ctx(), content_height_id, header_height + footer_height, &scroll);
                                if !artwork && scroll.state.clamped_offset().y > 0.0 {
                                    let top = scroll.inner_rect.left_top();
                                    ui.painter().rect_filled(
                                        Rect::from_min_size(top, Vec2::new(width, 1.0)),
                                        0.0,
                                        palette_color("shadowFg"),
                                    );
                                }
                                let cover_visible = if artwork && !fixed_cover {
                                    (super::settings_store::cover_height(ui) - scroll.state.clamped_offset().y).max(HEADER_HEIGHT)
                                } else {
                                    0.0
                                };
                                super::scroll::overlay_with_top_inset(ui, &scroll, super::scroll::Kind::Dialogs, cover_visible);
                                if footer_height > 0.0 {
                                    super::settings_store::subscription_footer(ui, app, page);
                                }
                                ui.add_space(layer.bottom);
                                if artwork {
                                    let collapsed = !fixed_cover && cover_visible <= HEADER_HEIGHT + 1.0;
                                    if !fixed_cover && (collapsed || page == SettingsPage::Stars)
                                        && scroll.state.clamped_offset().y > 0.5
                                    {
                                        ui.painter().rect_filled(header_rect, 0.0, palette_color("boxBg"));
                                        if kind == HeaderKind::Artwork && ui.visuals().dark_mode {
                                            for _ in 0..2 {
                                                ui.painter().rect_filled(header_rect, 0.0, palette_color("shadowFg"));
                                            }
                                        }
                                    }
                                    header = draw_header(ui, header_rect, if collapsed { store_title.unwrap_or(page_title(page)) } else { "" }, kind);
                                }
                                if header.back {
                                    navigate_back(app, page);
                                }
                                close |= header.close;
                                if header.search && page==SettingsPage::Downloads{
                                    app.storage_ui.downloads.search();
                                }else if header.search {
                                    app.settings_search.clear();
                                    app.settings_search_active = true;
                                    super::settings_search::request_focus(ui.ctx());
                                }
                                if kind == HeaderKind::Account && header.qr {
                                    super::peer_qr::profile(app);
                                }
                                if header.add { app.ayu_filter_ui.add(); }
                                if header.exclude { app.ayu_filter_ui.exclude = true; }
                                if let Some(menu) = header.menu {
                                    // infoLayerTopBarMenuPosition, excluding the popup's outer shadow.
                                    let origin = menu.rect.min + Vec2::new(48. - 5., 37.);
                                    egui::Popup::menu(&menu)
                                        .anchor(Rect::from_min_size(origin, Vec2::ZERO))
                                        .align(egui::RectAlign::BOTTOM_END)
                                        .frame(super::chats::popup_frame().inner_margin(egui::Margin::symmetric(0, 5)))
                                        .show(|ui| {
                                        ui.spacing_mut().item_spacing.y = 0.0;
                                        if matches!(kind,HeaderKind::DirectExperimental|HeaderKind::Experimental) { super::experimental::menu(ui,app); return; }
                                        if kind==HeaderKind::Themes { super::desktop_themes::menu(ui,app); return; }
                                        if page==SettingsPage::Downloads{
                                            super::settings_storage::downloads::menu(ui,app);
                                            return;
                                        }
                                        if kind == HeaderKind::Filters {
                                            super::settings_ayu_filters::menu(ui, app);
                                            return;
                                        }
                                        let add = super::language::text("Добавить аккаунт");
                                        let edit = super::language::key_text("lng_settings_information", "Изменить профиль");
                                        let logout = super::language::key_text("lng_settings_logout", "Выйти");
                                        let can_add = app.accounts.can_add();
                                        let width = [can_add.then_some(&add), Some(&edit), Some(&logout)]
                                            .into_iter()
                                            .flatten()
                                            .map(|label| ui.painter().layout_no_wrap(
                                                label.to_string(), FontId::proportional(13.), palette_color("windowFg")
                                            ).size().x.ceil() + 54. + 17.)
                                            .fold(156.0_f32, f32::max).min(300.);
                                        ui.set_width(width);
                                        if can_add && settings_menu_action(ui, app, MenuIcon::AddAccount, &add, false) {
                                            app.accounts.add();
                                            close = true;
                                            ui.close();
                                        }
                                        if settings_menu_action(ui, app, MenuIcon::Edit, &edit, false) {
                                            app.open_settings(SettingsPage::Account);
                                            ui.close();
                                        }
                                        if settings_menu_action(ui, app, MenuIcon::Leave, &logout, true) {
                                            close = true;
                                            app.show_logout = true;
                                            ui.close();
                                        }
                                    });
                                }
                            });
                    },
                );
            });

    if backdrop_click.is_some_and(|position| !panel_response.response.rect.contains(position))
        && !super::settings_store::keeps_settings_open(app, page)
    {
        close = true;
    }
    if app.show_settings && !close {
        if super::settings_search::take_copy(root.ctx()) {
            app.suggestion.link_copied();
        }
        if page == SettingsPage::AyuFilters {
            super::settings_ayu_filters::overlay(root, app);
        }
        if matches!(page, SettingsPage::Main | SettingsPage::Account) {
            super::settings_profile::show(root, app);
        }
        if matches!(page,SettingsPage::Account|SettingsPage::Chat){
            super::name_color::show(root,app);
        }
        if matches!(page, SettingsPage::Main | SettingsPage::Account | SettingsPage::Privacy | SettingsPage::HistoryTtl | SettingsPage::Blocked) {
            super::settings_privacy::overlay(root,app);
        }
        if matches!(page,SettingsPage::Devices|SettingsPage::Websites) {
            super::settings_devices::overlay(root,app);
        }
        if matches!(page,SettingsPage::Advanced|SettingsPage::Storage|SettingsPage::Downloads) {
            super::settings_storage::overlay(root,app);
        }
        if matches!(page, SettingsPage::AccountBots | SettingsPage::Business) {
            if let Some(close_all) = super::settings_store::business::audience_overlay(root, app) {
                if close_all { close = true; } else { navigate_back(app,page); }
            }
        }
        if page==SettingsPage::Notifications {
            super::settings_notifications::overlay(root,app);
        }
        suggestion::copied_toast(root, app);
        #[cfg(windows)]
        if page==SettingsPage::Advanced {advanced::overlay(root,app);}
        super::power::show(root.ctx(), app);
    }
    if app.show_settings
        && !app.forwarding.selecting()
        && !app.themes.modal()
        && !app.emoji_panel.favorites.open()
        && !popup_was_open
        && !egui::Popup::is_any_open(root.ctx())
        && root
            .ctx()
            .memory(|memory| memory.top_modal_layer().is_none())
        && root
            .ctx()
            .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        if (app.settings_page == SettingsPage::AudioVideo && app.media_settings.standalone)
            || (!app.settings_search_active && app.settings_page == SettingsPage::Main
                && app.settings_search_return.is_empty()) {
            close = true;
        } else {
            navigate_back(app, app.settings_page);
        }
    }
    if close && !(matches!(page,SettingsPage::AccountBots|SettingsPage::Business)
        && super::settings_store::business::check_bots_before_close(app, true)) {
        // Info::WrapWidget closes the whole layer on X/backdrop. Its
        // back arrow and Escape use the navigation stack instead.
        if page == SettingsPage::HistoryTtl && app.privacy_overview.standalone_timer {
            app.peer_info.dismiss_timer_layer();
        }
        close_panel(app);
    }
}

pub(super) fn close_panel(app:&mut RAyugramApp){
    if app.peer_info.editing_self {
        app.peer_info = Default::default();
    }
    super::experimental::clear_return(&app.context);
    let page=app.settings_page;
    app.folder_actions.standalone = false;
    app.language.close();
    app.name_color.close();
    super::settings_profile::photo::close(app);
    if page == SettingsPage::AyuFilters { app.ayu_filter_ui.reset(); }
    app.suggestion.close();
    #[cfg(windows)]
    {app.shell_links.checked=false;app.shell_links.passcode_error=false;}
    app.power.close();
    app.privacy.leave();
    app.privacy_overview.leave();
    app.notification_settings.back();
    app.alerts.cancel_preview();
    app.devices.close();
    app.storage_ui.close();
    super::settings_store::close(app, app.settings_page);
    app.show_settings = false;
    app.settings_account_from_menu = false;
    app.settings_search_active = false;
    app.settings_search_return.clear();
    app.settings_search.clear();
}

fn settings_menu_action(ui: &mut egui::Ui, app: &RAyugramApp, icon: MenuIcon, label: &str, attention: bool) -> bool {
    let ink = palette_color(if attention { "attentionButtonFg" } else { "windowFg" });
    let response = super::chats::menu_row(ui, Some(&app.assets.menu[&icon]), label, ink);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    // Ui::Menu::Action accepts either mouse button, unlike its top bar toggle.
    response.clicked() || response.secondary_clicked()
}

fn navigate_back(app: &mut RAyugramApp, page: SettingsPage) {
    if matches!(page,SettingsPage::AccountBots|SettingsPage::Business)
        && super::settings_store::business::check_bots_before_close(app, false) {
        return;
    }
    if page == SettingsPage::AccountBots {
        super::settings_store::business::close_editor(app);
    }
    let handled = match page {
        SettingsPage::AyuFilters => app.ayu_filter_ui.back(),
        SettingsPage::Privacy | SettingsPage::Blocked | SettingsPage::HistoryTtl => app.privacy.back() || app.privacy_overview.back(),
        SettingsPage::Notifications => app.notification_settings.back(),
        SettingsPage::Downloads=>app.storage_ui.downloads.back(),
        SettingsPage::Folders => app.folder_actions.modal() || app.folder_editor.back(),
        SettingsPage::Account => app.privacy.back() || app.profile_editor.back(),
        SettingsPage::Premium | SettingsPage::Stars | SettingsPage::Business | SettingsPage::Gift | SettingsPage::Topup =>
            super::settings_store::navigate_back(app, page),
        _ => false,
    };
    if !handled {
        if (matches!(page,SettingsPage::Experimental|SettingsPage::Downloads) && app.settings_scroll_path.len()==1)
            || (page == SettingsPage::HistoryTtl && app.privacy_overview.standalone_timer)
            || (page == SettingsPage::Folders && app.folder_actions.standalone) {
            close_panel(app);
            return;
        }
        app.storage_ui.close();
        if matches!(page, SettingsPage::Privacy | SettingsPage::Blocked | SettingsPage::HistoryTtl) {
            app.privacy.leave();
            app.privacy_overview.leave();
        }
        if !app.settings_search_active
            && app.settings_search_return.last().is_some_and(|(target, _)| *target == page)
            && let Some((_, query)) = app.settings_search_return.pop() {
            app.settings_page = SettingsPage::Main;
            app.settings_search_active = true;
            app.settings_search = query;
            super::settings_search::request_focus(&app.context);
            return;
        } else if page == SettingsPage::Account && app.peer_info.editing_self {
            super::peer_info::back_from_editor(app);
        } else if page == SettingsPage::Account && app.settings_account_from_menu {
            app.show_settings = false;
            app.show_menu = true;
            app.settings_account_from_menu = false;
        } else {
            app.settings_page = super::experimental::back(&app.context,page).unwrap_or_else(||parent_page(page));
        }
    }
    app.settings_search_active = false;
    app.settings_search.clear();
}

#[derive(Debug, Default)]
struct HeaderActions {
    back: bool,
    close: bool,
    search: bool,
    qr: bool,
    add: bool,
    exclude: bool,
    menu: Option<egui::Response>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HeaderKind {
    Main,
    NestedMain,
    Standalone,
    Themes,
    DirectExperimental,
    Experimental,
    Filters,
    Rules,
    DialogRules,
    Downloads { direct:bool, search:bool },
    Section,
    Account,
    Artwork,
}

fn downloads_header(ui:&mut egui::Ui,r:Rect,app:&mut RAyugramApp)->HeaderActions {
    use super::settings_storage::downloads::{self,files};
    if app.storage_ui.downloads.selected_count()==0{
        let back=header_button(ui,Rect::from_min_size(r.min,Vec2::new(60.,56.)),"Назад","settings-back",
            10.,Vec2::splat(32.),header_masks!("info/info_back"),false).clicked();
        let close=header_button(ui,Rect::from_min_size(r.right_top()-Vec2::new(48.,0.),Vec2::new(48.,56.)),
            "Закрыть","settings-close",4.,Vec2::splat(32.),header_masks!("info/info_close"),false).clicked();
        app.storage_ui.downloads.search_field(ui,Rect::from_min_max(
            r.min+Vec2::new(60.,6.),r.max-Vec2::new(48.,6.)));
        return HeaderActions{back,close,..Default::default()};
    }
    let clear=header_button(ui,Rect::from_min_size(r.min,Vec2::new(48.,56.)),"Отменить выбор",
        "downloads-clear",10.,Vec2::splat(32.),header_masks!("info/info_close"),false).clicked();
    text(ui,r.left()+48.,r.top()+17.,&files(app.storage_ui.downloads.selected_count()),semibold(16.),
        palette_color("boxTitleFg"),r.width()-148.);
    let remove=header_button(ui,Rect::from_min_size(r.right_top()-Vec2::new(51.,0.),Vec2::new(45.,56.)),
        "Удалить с диска","downloads-delete",11.,Vec2::splat(24.),header_masks!("info/info_media_delete"),false).clicked();
    let forward=downloads::can_forward_selection(app) && header_button(ui,
        Rect::from_min_size(r.right_top()-Vec2::new(96.,0.),Vec2::new(45.,56.)),
        "Переслать выбранное","downloads-forward",11.,Vec2::splat(24.),header_masks!("info/info_media_forward"),false).clicked();
    if clear{app.storage_ui.downloads.back();}
    if remove{app.storage_ui.downloads.confirm_selected();}
    if forward{app.storage_ui.downloads.forward_selected();}
    HeaderActions::default()
}

fn draw_header(
    ui: &egui::Ui,
    rect: Rect,
    title: &str,
    kind: HeaderKind,
) -> HeaderActions {
    let show_back = !matches!(kind, HeaderKind::Main | HeaderKind::Standalone | HeaderKind::DirectExperimental | HeaderKind::Downloads{direct:true,..});
    let show_search = matches!(kind, HeaderKind::Main | HeaderKind::NestedMain | HeaderKind::Downloads{search:true,..});
    let force_light = kind == HeaderKind::Artwork;
    let back = show_back
        && header_button(
            ui,
            Rect::from_min_size(rect.min, Vec2::new(60.0, 56.0)),
            "Назад",
            "settings-back",
            10.0,
            Vec2::splat(32.0),
            header_masks!("info/info_back"),
            force_light,
        )
        .clicked();
    let close_rect = Rect::from_min_size(
        Pos2::new(rect.right() - 48.0, rect.top()),
        Vec2::new(48.0, 56.0),
    );
    let close = header_button(
        ui,
        close_rect,
        "Закрыть",
        "settings-close",
        4.0,
        Vec2::splat(32.0),
        header_masks!("info/info_close"),
        force_light,
    )
    .clicked();
    let menu_rect = Rect::from_min_size(
        close_rect.left_top() - Vec2::new(40.0, 0.0),
        Vec2::new(40.0, 56.0),
    );
    let menu = (show_search || matches!(kind,HeaderKind::Filters|HeaderKind::Downloads{..}|HeaderKind::Themes|HeaderKind::Experimental|HeaderKind::DirectExperimental)).then(|| {
        header_button(
            ui,
            menu_rect,
            "Действия",
            "settings-menu",
            16.0,
            Vec2::new(8.0, 20.0),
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
            false,
        )
    });
    let search_rect = close_rect.translate(Vec2::new(-88.0, 0.0));
    let search = show_search
        && header_button(
            ui,
            search_rect,
            "Поиск",
            "settings-search",
            7.0,
            Vec2::splat(32.0),
            header_masks!("top_bar_search"),
            false,
        )
        .clicked();
    let qr = kind == HeaderKind::Account
        && header_button(
            ui,
            menu_rect,
            "QR-код",
            "settings-account-qr",
            8.0,
            Vec2::splat(24.0),
            header_masks!("menu/qr_code"),
            false,
        ).clicked();
    let rules = matches!(kind, HeaderKind::Rules | HeaderKind::DialogRules);
    let add = rules && header_button(ui, menu_rect, "Добавить", "filters-add", 8.,
        Vec2::splat(24.), header_masks!("menu/add"), false).clicked();
    let exclude_rect = menu_rect.translate(Vec2::new(-40., 0.));
    let exclude = kind == HeaderKind::DialogRules && header_button(ui, exclude_rect,
        "Исключённые фильтры", "filters-exclude", 8., Vec2::splat(24.), header_masks!("menu/tag_remove"), false).clicked();
    let title_left = rect.left() + if show_back { 60.0 } else { 24.0 };
    let title_right = if show_search {
        search_rect.left()
    } else if kind == HeaderKind::DialogRules {
        exclude_rect.left()
    } else if rules || matches!(kind,HeaderKind::Account|HeaderKind::Filters|HeaderKind::Downloads{..}|HeaderKind::Themes|HeaderKind::Experimental|HeaderKind::DirectExperimental) {
        menu_rect.left()
    } else {
        close_rect.left()
    };
    let fg = palette_color("boxTitleFg");
    let font = semibold(16.0);
    let (title, _) = elided_text(
        ui, &super::language::text(title), font.clone(), fg, title_right - title_left,
    );
    let run = crate::ui::theme::pixel_text(ui.painter().layout_no_wrap(title, font, fg));
    ui.painter().galley(Pos2::new(title_left, rect.top() + 17.0), run, fg);
    HeaderActions {
        back,
        close,
        search,
        qr,
        add,
        exclude,
        menu,
    }
}

pub(super) fn header_button(
    ui: &egui::Ui,
    rect: Rect,
    label: &str,
    key: &'static str,
    offset: f32,
    size: Vec2,
    masks: [&'static [u8]; 3],
    force_light: bool,
) -> egui::Response {
    let response = ui.interact(rect, ui.scope_id().with(key), Sense::click());
    let pressed = response.is_pointer_button_down_on();
    let color = if force_light { egui::Color32::WHITE } else { palette_color(if response.hovered() || pressed || response.has_focus() {
        "boxTitleCloseFgOver"
    } else {
        "boxTitleCloseFg"
    }) };
    if pressed || response.has_focus() {
        ui.painter().circle_filled(
            rect.left_top() + Vec2::new(offset + size.x / 2., 28.0),
            20.0,
            palette_color("windowBgOver"),
        );
    }
    let texture = super::assets::load_adaptive_mask(ui.ctx(), key, masks);
    let mask_rect = Rect::from_min_size(
        Pos2::new(rect.left() + offset, rect.center().y - size.y / 2.0),
        size,
    );
    paint_icon(ui.painter(), &texture, mask_rect, color);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
#[test]
fn settings_header_keeps_back_and_close_hit_targets_separate() {
    let ctx = egui::Context::default();
    let mut actions = HeaderActions::default();
    let mut frame = |events| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(392.0, 200.0))),
                events,
                ..Default::default()
            },
            |ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 56.0), Sense::hover());
                actions = draw_header(ui, rect, "Длинный заголовок страницы настроек", HeaderKind::Section);
            },
        );
        output.textures_delta.clear();
        (actions.back, actions.close)
    };
    frame(Vec::new());
    for (x, back, close) in [(25.0, true, false), (385.0, false, true)] {
        let pos = Pos2::new(x, 28.0);
        for pressed in [true, false] {
            let actions = frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
            assert_eq!(actions.0, back && !pressed);
            assert_eq!(actions.1, close && !pressed);
        }
    }
}

#[cfg(test)]
#[test]
fn settings_profile_qr_fills_whole_modules_and_leaves_the_quiet_zone() {
    let ctx = egui::Context::default();
    let link = "https://t.me/example_user";
    let mut texture = None;
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        texture = qr_texture(ui.ctx(), link);
    });
    let id = texture.unwrap().id();
    let delta = output.textures_delta.set.get(&id).unwrap().last().unwrap();
    let egui::ImageData::Color(image) = &delta.image;
    let image = image.clone();
    output.textures_delta.clear();
    let code = qrcode::QrCode::new(link.as_bytes()).unwrap();
    let scale = image.width() / (code.width() + 8);
    for y in 0..image.height() {
        for x in 0..image.width() {
            let expected = match ((x / scale).checked_sub(4), (y / scale).checked_sub(4)) {
                (Some(column), Some(row))
                    if column < code.width()
                        && row < code.width()
                        && code[(column, row)] == qrcode::Color::Dark =>
                {
                    egui::Color32::BLACK
                }
                _ => egui::Color32::WHITE,
            };
            assert_eq!(image[(x, y)], expected);
        }
    }
}

fn parent_page(page: SettingsPage) -> SettingsPage {
    match page {
        SettingsPage::AyuGhost
        | SettingsPage::AyuFilters
        | SettingsPage::AyuGeneral
        | SettingsPage::AyuAppearance
        | SettingsPage::AyuChats
        | SettingsPage::AyuOther => SettingsPage::Ayu,
        SettingsPage::Shortcuts => SettingsPage::Chat,
        SettingsPage::Storage|SettingsPage::Downloads|SettingsPage::Experimental => SettingsPage::Advanced,
        SettingsPage::AccountBots => SettingsPage::Account,
        SettingsPage::Devices | SettingsPage::Websites | SettingsPage::Blocked | SettingsPage::HistoryTtl => SettingsPage::Privacy,
        SettingsPage::Topup => SettingsPage::Stars,
        _ => SettingsPage::Main,
    }
}

fn page_title(page: SettingsPage) -> &'static str {
    match page {
        SettingsPage::Main => "Настройки",
        SettingsPage::Ayu => "",
        SettingsPage::AyuGhost => "AyuGram",
        SettingsPage::AyuFilters => "Фильтры",
        SettingsPage::AyuGeneral => "Основные",
        SettingsPage::AyuAppearance => "Оформление",
        SettingsPage::AyuChats => "Чаты",
        SettingsPage::AyuOther => "Другое",
        SettingsPage::Account => "Информация",
        SettingsPage::AccountBots => "Автоматизация чатов",
        SettingsPage::Chat => "Настройки чатов",
        SettingsPage::Shortcuts => "Сочетания клавиш",
        SettingsPage::Folders => "Папки с чатами",
        SettingsPage::Privacy => "Конфиденциальность",
        SettingsPage::HistoryTtl => "Автоудаление сообщений",
        SettingsPage::Blocked => "Заблокированные пользователи",
        SettingsPage::Notifications => "Уведомления и звуки",
        SettingsPage::Devices => "Активные сеансы",
        SettingsPage::Websites => "Подключённые сайты",
        SettingsPage::Advanced => "Продвинутые настройки",
        SettingsPage::Experimental => "Экспериментальные настройки",
        SettingsPage::Downloads=>crate::telegram::settings_security::labels::tr("lng_downloads_section","Загрузки"),
        SettingsPage::Storage => crate::telegram::settings_security::labels::tr("lng_local_storage_title","Память устройства"),
        SettingsPage::AudioVideo => "Звук и камера",
        SettingsPage::Power => super::power::MENU_TITLE,
        SettingsPage::Premium => "Telegram Premium",
        SettingsPage::Stars => "Мои звёзды",
        SettingsPage::Topup => "Купить звёзды",
        SettingsPage::Business => "Telegram для бизнеса",
        SettingsPage::Gift => "Отправить подарок",
        SettingsPage::Language => "Язык",
    }
}

pub(super) fn ai_icon(ui:&egui::Ui, center:egui::Pos2,size:u32,tint:egui::Color32) {
            for (name, bytes) in [
                ("ai-letters", native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/chat/ai_letters.svg")),
                ("ai-star1", native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/chat/ai_star1.svg")),
                ("ai-star2", native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/chat/ai_star2.svg")),
            ] {
                let key = egui::Id::unique(("field-icon", name, size));
                let texture = ui.ctx().data(|d| d.get_temp(key)).unwrap_or_else(|| {
                    let texture = super::assets::load_svg_mask(ui.ctx(), name, bytes, size);
                    ui.ctx().data_mut(|d| d.insert_temp(key, texture.clone()));
                    texture
                });
                paint_icon(ui.painter(), &texture, Rect::from_center_size(center, Vec2::splat(20.)),
                    tint);
            }
}

fn main_settings(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    settings_cover(ui, app);
    divider_bar(ui);
    suggestion::show(ui, app);
    ui.add_space(6.0);
    for (icon, title, page) in [
        (MenuIcon::Premium, "Настройки AyuGram", SettingsPage::Ayu),
        (MenuIcon::Profile, "Мой аккаунт", SettingsPage::Account),
        (
            MenuIcon::Notifications,
            "Уведомления и звуки",
            SettingsPage::Notifications,
        ),
        (MenuIcon::Lock, "Конфиденциальность", SettingsPage::Privacy),
        (MenuIcon::Chat, "Настройки чатов", SettingsPage::Chat),
        (MenuIcon::Folder, "Папки с чатами", SettingsPage::Folders),
        (
            MenuIcon::Manage,
            "Продвинутые настройки",
            SettingsPage::Advanced,
        ),
        (
            MenuIcon::AudioVideo,
            "Звук и камера",
            SettingsPage::AudioVideo,
        ),
        (
            MenuIcon::Power,
            super::power::MENU_TITLE,
            SettingsPage::Power,
        ),
        (MenuIcon::Translate, "Язык", SettingsPage::Language),
    ] {
        let value = (page == SettingsPage::Language).then_some(app.settings.language.name.as_str());
        if settings_row(ui, &app.assets, icon, title, value, true).clicked() {
            app.open_settings(page);
        }
        if title == "Настройки AyuGram" {
            section_divider(ui);
        }
    }
    {
        section_divider(ui);
        let mut default_scale = app.settings.interface_scale_percent == 0;
        if toggle_source_row(
            ui,
            native_icon!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/show_in_chat.png"
            ),
            "Масштаб по умолчанию",
            &mut default_scale,
            true,
        ) {
            app.set_interface_scale(if default_scale {
                0
            } else {
                app.interface_scale
            });
        }
        crate::ui::scale::slider(ui, app);
        ui.add_space(6.0);
        section_divider(ui);
    }
    super::settings_store::rows(ui, app, "");
    for (icon, title, url) in [
        (
            MenuIcon::Faq,
            "Вопросы о Telegram",
            "https://telegram.org/faq",
        ),
        (
            MenuIcon::Features,
            "Возможности Telegram",
            "https://t.me/TelegramTips",
        ),
    ] {
        if settings_row(ui, &app.assets, icon, title, None, true).clicked() {
            if let Some(username) = url.strip_prefix("https://t.me/") {
                app.open_public_username(username);
                app.show_settings = false;
            } else {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
            }
        }
    }
    support_row(ui, app);
    ui.add_space(6.0);
}

fn settings_cover(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    const RIGHT_SKIP: f32 = 20.0;
    const QR_SIZE: f32 = 34.0;
    const QR_INSET: f32 = 5.0;

    let (cover, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 96.0), Sense::hover());
    let hidden = app.ayu.streamer_mode;
    let account = app.account.clone();
    let picture = Rect::from_min_size(cover.min + Vec2::new(22.0, 8.0), Vec2::splat(72.0));
    super::settings_search::highlight_round(ui, "Выбрать фотографию", picture.expand(4.));
    if !hidden {
        app.request_avatar(account.id);
    }
    avatar(
        ui,
        picture,
        (!hidden).then(|| app.avatars.get(&account.id)).flatten(),
        app.display_text(&account.name),
        account.id,
    );

    let left = cover.left() + 112.0;
    let right = cover.right() - RIGHT_SKIP;
    let username = (!hidden)
        .then_some(account.username.as_deref())
        .flatten()
        .map(|name| name.trim_start_matches('@'))
        .filter(|name| !name.is_empty());
    let status = profile_status(app);
    let extera = super::profile_badges::current(app);
    let badge = (!hidden)
        .then_some(app.profile.as_ref())
        .flatten()
        .and_then(|profile| {
            if profile.verified {
                Some(("cover-verified", header_masks!("profile_verified_star")))
            } else if profile.premium && !app.ayu.hide_premium_statuses {
                Some(("cover-premium", header_masks!("profile_premium")))
            } else {
                None
            }
        });

    let available = right - left;
    let name_available = available
        - if username.is_some() {
            QR_SIZE + RIGHT_SKIP
        } else {
            0.0
        };
    let primary_width = if status.is_some() {24.} else if badge.is_some(){22.} else {0.};
    let name_pos = Pos2::new(left, cover.top() + 12.0);
    let width = cover::field(ui, app, cover::Field::Name, name_pos,
        name_available - primary_width - if extera.is_some() { 24. } else { 0. });
    if let Some(document) = status {
        app.emoji_panel.media.paint_inline_preview(
            ui, document, Rect::from_min_size(name_pos + Vec2::new(width + 3., 1.), Vec2::splat(20.)),
            super::power::effective(ui.ctx()).emoji_status, palette_color("profileVerifiedCheckBg"),
        );
    } else if let Some((key, masks)) = badge {
        let texture = super::assets::load_adaptive_mask(ui.ctx(), key, masks);
        let badge_rect =
            Rect::from_min_size(name_pos + Vec2::new(width + 4.0, 2.0), Vec2::splat(18.0));
        paint_icon(
            ui.painter(),
            &texture,
            badge_rect,
            palette_color("profileVerifiedCheckBg"),
        );
        if key == "cover-verified" {
            let checkmark = super::assets::load_adaptive_mask(
                ui.ctx(),
                "cover-verified-check",
                header_masks!("profile_verified_check"),
            );
            paint_icon(
                ui.painter(),
                &checkmark,
                badge_rect,
                palette_color("profileVerifiedCheckFg"),
            );
        }
    }
    if status.is_some() || badge.is_some_and(|(key,_)|key=="cover-premium") {
        let target=Rect::from_min_size(name_pos+Vec2::new(width+3.,1.),Vec2::splat(20.));
        super::emoji_panel::status::button(ui,app,target,false);
    }
    if let Some(extra)=extera {
        super::profile_badges::paint(ui,app,extra,name_pos+Vec2::new(width+primary_width+14.,11.));
    }
    cover::field(ui, app, cover::Field::Id, Pos2::new(left, cover.top()+37.), available);
    if let Some(username) = username {
        let link = format!("https://t.me/{username}");
        let name = format!("@{username}");
        let y = cover.top() + 58.0;
        let font = FontId::proportional(13.0);
        let color = palette_color("windowSubTextFg");
        let width = text(ui, left, y, &name, font, color, available);
        let copy = ui.interact(
            Rect::from_min_size(Pos2::new(left, y), Vec2::new(width, 18.)),
            ui.scope_id().with("settings-copy-username"),
            Sense::click(),
        ).on_hover_cursor(egui::CursorIcon::PointingHand);
        if copy.hovered() {
            ui.painter().hline(left..=left+width, y+15., (1., color));
        }
        if copy.clicked() {
            ui.ctx().copy_text(link.clone());
            app.suggestion.link_copied();
        }

        let button = Rect::from_center_size(
            Pos2::new(right + QR_INSET - QR_SIZE / 2.0, cover.center().y),
            Vec2::splat(QR_SIZE),
        );
        let response = ui
            .interact(
                button,
                ui.scope_id().with("settings-profile-qr"),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("QR-код");
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "QR-код"));
        if response.is_pointer_button_down_on() || response.has_focus() {
            ui.painter().circle_filled(
                button.center(),
                QR_SIZE / 2.0,
                palette_color("windowBgRipple"),
            );
        }
        let texture = super::assets::load_adaptive_mask(
            ui.ctx(),
            "settings-profile-qr",
            header_masks!("menu/qr_code"),
        );
        paint_icon(
            ui.painter(),
            &texture,
            Rect::from_center_size(button.center(), Vec2::splat(24.0)),
            palette_color("windowActiveTextFg"),
        );
        if response.clicked(){super::peer_qr::profile(app);}
    } else if !hidden {
        let add = Rect::from_min_size(Pos2::new(left, cover.top() + 58.), Vec2::new(available, 18.));
        text(ui, left, add.top(), "Указать имя пользователя", FontId::proportional(13.), palette_color("windowActiveTextFg"), available);
        if ui.interact(add, ui.scope_id().with("set-username"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            app.profile_editor.edit(crate::telegram::settings_profile::Change::Username(String::new()));
        }
    }
    if !hidden && app.profile.is_some() && !app.profile_editor.pending {
        let photo = ui.interact(picture, ui.scope_id().with("settings-photo"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let upload=Rect::from_min_max(picture.left_bottom()-Vec2::new(0.,24.),picture.right_bottom());
        if photo.hovered(){
            let overlay=ui.painter_at(upload);
            overlay.circle_filled(picture.center(),picture.width()/2.,egui::Color32::from_black_alpha(140));
            let icon=super::assets::load_adaptive_mask(ui.ctx(),"settings-upload-photo",header_masks!("settings/photo"));
            paint_icon(&overlay,&icon,Rect::from_center_size(upload.center(),Vec2::splat(24.)),egui::Color32::WHITE);
        }
        let choose=photo.clicked()&&(photo.interact_pointer_pos().is_some_and(|p|upload.contains(p))||!app.profile.as_ref().is_some_and(|p|p.has_photo));
        super::settings_profile::photo::button(app,&photo,choose,true);
        if photo.clicked()&&!choose{super::settings_profile::open_photo(app);}
    }

}

pub(super) fn profile_status(app: &RAyugramApp) -> Option<i64> {
    if app.ayu.streamer_mode || app.ayu.hide_premium_statuses { return None; }
    let (choice, until) = app.profile.as_ref()?.emoji_status?;
    let document = choice.document;
    (document != 0 && until.is_none_or(|time| i64::from(time) > chrono::Utc::now().timestamp())).then_some(document)
}


pub(super) fn qr_texture(ctx: &egui::Context, link: &str) -> Option<egui::TextureHandle> {
    let key = egui::Id::unique(("settings-profile-qr-texture", link));
    if let Some(texture) = ctx.data(|data| data.get_temp(key)) {
        return Some(texture);
    }
    let code = qrcode::QrCode::new(link.as_bytes()).ok()?;
    let modules = code.width() + 8;
    let scale = (200 / modules).max(1);
    let size = modules * scale;
    let mut image = egui::ColorImage::filled([size; 2], egui::Color32::WHITE);
    for y in 0..code.width() {
        for x in 0..code.width() {
            if code[(x, y)] == qrcode::Color::Dark {
                let left = (x + 4) * scale;
                let top = (y + 4) * scale;
                for row in top..top + scale {
                    let start = row * size + left;
                    image.pixels[start..start + scale].fill(egui::Color32::BLACK);
                }
            }
        }
    }
    let texture = ctx.load_texture("settings-profile-qr", image, egui::TextureOptions::NEAREST);
    ctx.data_mut(|data| data.insert_temp(key, texture.clone()));
    Some(texture)
}

fn support_row(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    let id = egui::Id::unique("settings-support-confirm");
    if source_settings_row(
        ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/discussion.png"),
        "Задать вопрос",
        None,
        true,
    )
    .clicked()
    {
        ui.data_mut(|data| data.insert_temp(id, true));
    }
    if !ui.data(|data| data.get_temp::<bool>(id).unwrap_or(false)) {
        return;
    }
    let dialog = egui::Modal::new(id).show(ui.ctx(), |ui| {
        ui.set_max_width(300.0);
        ui.label("На вопросы о Telegram отвечают волонтёры. Ответ может занять некоторое время.");
        ui.horizontal(|ui| {
            if ui.button("Вопросы о Telegram").clicked() {
                ui.ctx()
                    .open_url(egui::OpenUrl::new_tab("https://telegram.org/faq"));
                return true;
            }
            if ui.button("Спросить").clicked() {
                app.open_telegram_support();
                return true;
            }
            false
        })
        .inner
    });
    if dialog.inner || dialog.should_close() {
        ui.data_mut(|data| data.remove::<bool>(id));
    }
}

fn ayu_main_settings(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    let (logo_row, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 100.0), Sense::hover());
    // currentAppLogoPad uses 12px of transparent padding on each side of the 256px logo.
    let logo_size = Vec2::splat(100.0 * (256.0 - 24.0) / 256.0);
    super::app_icons::draw(ui, &app.ayu.app_icon, Rect::from_center_size(logo_row.center(), logo_size));
    ui.add_space(6.0);
    centered(
        ui,
        0.0,
        concat!("RAyugram Desktop v", env!("CARGO_PKG_VERSION")),
        semibold(16.0),
        palette_color("boxTitleFg"),
    );
    ui.add_space(6.0);
    centered(
        ui,
        16.0,
        "Форк Telegram Desktop с расширенной кастомизацией и запрещённым функционалом.",
        FontId::proportional(13.0),
        palette_color("windowFg"),
    );
    ui.add_space(24.0);
    divider_bar(ui);
    ui.add_space(6.0);
    subsection_title(ui, "Категории");
    for (source, title, page) in [
        (
            native_icon!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/group_reactions.png"
            ),
            "AyuGram",
            SettingsPage::AyuGhost,
        ),
        (
            native_icon!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/tag_filter.png"
            ),
            "Фильтры",
            SettingsPage::AyuFilters,
        ),
        (
            native_icon!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/all_media.png"
            ),
            "Основные",
            SettingsPage::AyuGeneral,
        ),
        (
            native_icon!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/palette.png"
            ),
            "Оформление",
            SettingsPage::AyuAppearance,
        ),
        (
            native_icon!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/chat_bubble.png"
            ),
            "Чаты",
            SettingsPage::AyuChats,
        ),
        (
            native_icon!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/favorite.png"
            ),
            "Другое",
            SettingsPage::AyuOther,
        ),
    ] {
        if source_settings_row(ui, source, title, None, true).clicked() {
            app.settings_page = page;
        }
    }
    section_divider(ui);
    subsection_title(ui, "Ссылки");
    for (source, title, right, url) in [
        (
            native_icon!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/channel.png"
            ),
            "Канал",
            "@ayugram",
            "https://t.me/ayugram",
        ),
        (
            native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/chats.png"),
            "Чаты",
            "@ayugramchat",
            "https://t.me/ayugramchat",
        ),
        (
            native_icon!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/translate.png"
            ),
            "Перевод",
            "Crowdin",
            "https://translate.ayugram.one",
        ),
        (
            native_icon!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/ip_address.png"
            ),
            "Документация",
            "docs.ayugram.one",
            "https://docs.ayugram.one",
        ),
    ] {
        if source_settings_row(ui, source, title, Some(right), true).clicked() {
            if right.starts_with('@') {
                app.open_public_username(right.trim_start_matches('@'));
                app.show_settings = false;
            } else {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
            }
        }
    }
    ui.add_space(6.0);
}

fn ayu_ghost_settings(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    ui.add_space(6.0);
    let mut settings = app.ayu.clone();
    let account_id = app.account.id as u64;
    let original_ghost = settings.ghost_profile(account_id).into_owned();
    let mut ghost = original_ghost.clone();
    subsection_title(ui, "Режим призрака");
    ghost_essentials(ui, &mut ghost);

    let mut mark_read = ghost.mark_read_after_action();
    if toggle_row(
        ui,
        "Отмечать прочитанным при действии",
        &mut mark_read,
        true,
    ) {
        ghost.set_mark_read_after_action(mark_read);
        if mark_read {
            ghost.set_use_scheduled_messages(false);
        }
    }
    ui.add_space(6.0);
    divider_text(
        ui,
        "Автоматически читает сообщение при отправке нового или при реакции на сообщение.",
    );

    ui.add_space(6.0);
    let mut scheduled = ghost.use_scheduled_messages();
    if toggle_row(
        ui,
        "Использовать отложенные сообщения",
        &mut scheduled,
        true,
    ) {
        ghost.set_use_scheduled_messages(scheduled);
        if scheduled {
            ghost.set_mark_read_after_action(false);
        }
    }
    ui.add_space(6.0);
    divider_text(
        ui,
        "Автоматически ставит задержку в ~12 секунд (дольше для сообщений с вложениями) при отправке сообщений. При использовании этой функции вы не будете появляться в сети.\nНе рекомендуется использовать на слабом интернете.",
    );

    ui.add_space(6.0);
    let mut sound = ghost.send_without_sound() as usize;
    if choice_row(
        ui,
        "ghost-send-without-sound",
        "Отправлять без звука",
        &["Никогда", "В режиме призрака", "Всегда"],
        &mut sound,
        true,
    ) {
        ghost.set_send_without_sound(match sound {
            1 => SendWithoutSoundOption::InGhostMode,
            2 => SendWithoutSoundOption::Always,
            _ => SendWithoutSoundOption::Never,
        });
    }
    ui.add_space(6.0);
    divider_text(ui, "Отправляет сообщения по умолчанию без звука.");

    ui.add_space(6.0);
    let mut suggest = ghost.suggest_ghost_mode_before_viewing_story();
    if toggle_row(
        ui,
        "Предлагать призрака для сторис",
        &mut suggest,
        true,
    ) {
        ghost.set_suggest_ghost_mode_before_viewing_story(suggest);
    }
    ui.add_space(6.0);
    divider_text(
        ui,
        "Показывает предупреждение перед открытием сторис, предлагая включить режим призрака.",
    );

    let mut changed = ghost != original_ghost;
    if changed {
        settings.ghost_profile_mut(account_id).copy_from(&ghost);
    }

    ui.add_space(6.0);
    subsection_title(ui, "Режим шпиона");
    changed |= toggle_row(
        ui,
        "Сохранять удалённые сообщения",
        &mut settings.save_deleted_messages,
        true,
    );
    changed |= toggle_row(
        ui,
        "Сохранять историю правок",
        &mut settings.save_messages_history,
        true,
    );
    section_divider(ui);
    changed |= toggle_row(
        ui,
        "Сохранять в чатах с ботами",
        &mut settings.save_for_bots,
        true,
    );

    section_divider(ui);
    subsection_title(ui, "Другое");
    changed |= toggle_row(
        ui,
        "Локальный Telegram Premium",
        &mut settings.local_premium,
        true,
    );
    changed |= toggle_row(ui, "Отключить рекламу", &mut settings.disable_ads, true);
    ui.add_space(6.0);

    if changed {
        app.update_ayu_settings(|target| *target = settings);
    }
}

fn ghost_essentials(ui: &mut egui::Ui, ghost: &mut GhostModeAccountSettings) {
    let mut entries = [
        NestedRow {
            title: "Не читать сообщения",
            value: !ghost.send_read_messages(),
            locked: ghost.send_read_messages_locked(),
        },
        NestedRow {
            title: "Не читать истории",
            value: !ghost.send_read_stories(),
            locked: ghost.send_read_stories_locked(),
        },
        NestedRow {
            title: "Не отправлять «онлайн»",
            value: !ghost.send_online_packets(),
            locked: ghost.send_online_packets_locked(),
        },
        NestedRow {
            title: "Не отправлять «печатает»",
            value: !ghost.send_upload_progress(),
            locked: ghost.send_upload_progress_locked(),
        },
        NestedRow {
            title: "Автоматический «офлайн»",
            value: ghost.send_offline_packet_after_online(),
            locked: ghost.send_offline_packet_after_online_locked(),
        },
    ];
    let locked_count = entries.iter().filter(|entry| entry.locked).count();
    let can_lock = locked_count + 1 < entries.len();
    collapsible_row(
        ui,
        "ghost-essentials",
        "Режим призрака",
        &mut entries,
        true,
        true,
        Some("Кликните с SHIFT на любую доступную опцию, чтобы зафиксировать её значение."),
        can_lock,
    );
    ghost.set_send_read_messages(!entries[0].value);
    ghost.set_send_read_messages_locked(entries[0].locked);
    ghost.set_send_read_stories(!entries[1].value);
    ghost.set_send_read_stories_locked(entries[1].locked);
    ghost.set_send_online_packets(!entries[2].value);
    ghost.set_send_online_packets_locked(entries[2].locked);
    ghost.set_send_upload_progress(!entries[3].value);
    ghost.set_send_upload_progress_locked(entries[3].locked);
    ghost.set_send_offline_packet_after_online(entries[4].value);
    ghost.set_send_offline_packet_after_online_locked(entries[4].locked);
}

struct NestedRow<'a> {
    title: &'a str,
    value: bool,
    locked: bool,
}

fn reset_expanded_groups(ctx: &egui::Context, page: SettingsPage) {
    // Each new AyuGram section constructs its SlideWrap hidden. The values
    // of the actual checkboxes live independently of the expanded state.
    let groups: &[&str] = match page {
        SettingsPage::AyuGeneral => &["similar-channels", "confirmations", "bigger-webview"],
        SettingsPage::AyuChats => &["hide-reactions"],
        SettingsPage::AyuGhost => &["ghost-essentials"],
        _ => return,
    };
    ctx.data_mut(|data| {
        for &key in groups {
            data.remove::<bool>(egui::Id::unique(key));
        }
    });
}

fn check_group<const N: usize>(
    ui: &mut egui::Ui,
    id: &str,
    title: &str,
    settings: &mut AyuSettings,
    checks: [checks::Check; N],
    toggled_when_all: bool,
) -> bool {
    let mut rows = checks.map(|c| NestedRow {
        title: c.title,
        value: (c.read)(settings),
        locked: false,
    });
    if !collapsible_row(ui, id, title, &mut rows, toggled_when_all, false, None, false) {
        return false;
    }
    for (check, row) in checks.iter().zip(rows) {
        (check.write)(settings, row.value);
    }
    true
}

fn collapsible_row(
    ui: &mut egui::Ui,
    id_salt: &str,
    title: &str,
    entries: &mut [NestedRow<'_>],
    toggled_when_all: bool,
    lockable: bool,
    description: Option<&str>,
    can_lock: bool,
) -> bool {
    let palette = SemanticPalette::current();
    let id = egui::Id::unique(id_salt);
    let previous = ui.ctx().data(|data| data.get_temp::<bool>(id));
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.0), Sense::hover());
    // AyuSectionBuilder::AddInnerToggle reserves rightsButtonToggleWidth
    // for a separate button. Clicking the text only expands its children.
    let title_rect = Rect::from_min_max(rect.min, Pos2::new(rect.right() - 70.0, rect.bottom()));
    let switch_rect = Rect::from_min_max(title_rect.right_top(), rect.max);
    let response = ui.interact(title_rect, id.with("title"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let switch = ui.interact(switch_rect, id.with("master"), Sense::click());
    super::settings_search::row(ui, title, &response);
    for part in [&response, &switch] {
        if part.hovered() || part.is_pointer_button_down_on() {
            ui.painter().rect_filled(part.rect, 0.0, palette.window_bg_over);
        }
    }
    ui.painter().rect_filled(
        Rect::from_center_size(title_rect.right_center() - Vec2::new(0.5,0.), Vec2::new(1.,18.)),
        0.0, palette.window_bg_over,
    );
    let checked = entries.iter().filter(|entry| entry.value).count();
    let count = format!("  {checked}/{}", entries.len());
    let count_width = ui
        .painter()
        .layout_no_wrap(count.clone(), semibold(14.0), palette.window_bold_fg)
        .rect
        .width();
    let title_width = paint_left_elided(
        ui,
        rect,
        title,
        FontId::proportional(14.0),
        palette.window_bold_fg,
        rect.left() + 22.0,
        title_rect.right() - count_width - 30.0,
    );
    let count_left = rect.left() + 22.0 + title_width.ceil() + 2.0;
    ui.painter().text(
        Pos2::new(count_left, rect.center().y),
        Align2::LEFT_CENTER,
        count,
        semibold(14.0),
        palette.window_bold_fg,
    );
    let arrow_rect = Rect::from_center_size(
        Pos2::new((count_left + count_width + 12.0).min(title_rect.right() - 12.0), rect.center().y),
        Vec2::splat(24.0),
    );
    let expanded = previous.unwrap_or(false) ^ response.clicked();
    ui.ctx().data_mut(|data| data.insert_temp(id, expanded));
    let duration = if previous.is_none() {
        0.0
    } else {
        super::power::interface_duration(ui.ctx(), 0.15)
    };
    let progress = ui.ctx().animate_bool_with_time_and_easing(
        id.with("slide"), expanded, duration, egui::emath::easing::cubic_out,
    );
    paint_expand_arrow(ui, arrow_rect, progress, palette.window_bold_fg);

    let unlocked_total = entries.iter().filter(|entry| !entry.locked).count();
    let unlocked_checked = entries
        .iter()
        .filter(|entry| !entry.locked && entry.value)
        .count();
    let mut master = if toggled_when_all {
        unlocked_total > 0 && unlocked_checked == unlocked_total
    } else {
        unlocked_checked > 0
    };
    let toggle_rect = Rect::from_center_size(
        Pos2::new(rect.right() - 36.0, rect.center().y),
        Vec2::new(32.0, 18.0),
    );
    let mut changed = settings_toggle(ui, switch, toggle_rect, title, &mut master, unlocked_total > 0);
    if changed {
        for entry in entries.iter_mut() {
            if !entry.locked {
                entry.value = master;
            }
        }
    }
    if progress > 0.0 {
        // In the reference the children keep their full geometry throughout
        // the 150 ms slide. Only their clip and the next row's top move.
        let width = ui.available_width();
        let footer = description.map_or(0.0, |text| {
            ui.painter().layout(
                text.to_owned(), FontId::proportional(13.0), palette.window_sub_text_fg,
                (width - 44.0).max(1.0),
            ).size().y + 24.0 + 6.0
        });
        let full = Vec2::new(width, 38.0 * entries.len() as f32 + footer);
        let (clip, _) = ui.allocate_exact_size(Vec2::new(width, full.y * progress), Sense::hover());
        let mut body = ui.new_child(egui::UiBuilder::new()
            .id_salt(id).max_rect(Rect::from_min_size(clip.min, full)));
        body.set_clip_rect(body.clip_rect().intersect(clip));
        for entry in entries {
            changed |= nested_checkbox_row(&mut body, expanded, entry, lockable, can_lock);
        }
        if let Some(description) = description {
            divider_text(&mut body, description);
        }
    }
    changed
}

fn nested_checkbox_row(
    ui: &mut egui::Ui,
    expanded: bool,
    entry: &mut NestedRow<'_>,
    lockable: bool,
    can_lock: bool,
) -> bool {
    let palette = SemanticPalette::current();
    let sense = if expanded { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.0), sense);
    if response.is_pointer_button_down_on() && !entry.locked {
        ui.painter().rect_filled(rect, 0.0, palette_color("windowBgRipple"));
    }
    let opacity = if entry.locked { 0.4 } else { 1.0 };
    let check_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 57.0, rect.top() + 8.0),
        Vec2::splat(22.0),
    );
    if entry.value {
        ui.painter()
            .rect_filled(check_rect, 2.0, dimmed(palette.window_bg_active, opacity));
        let points = [
            Pos2::new(check_rect.left() + 5.0, check_rect.center().y),
            Pos2::new(check_rect.left() + 9.5, check_rect.center().y + 4.5),
            Pos2::new(check_rect.right() - 5.0, check_rect.center().y - 5.0),
        ];
        ui.painter().line_segment(
            [points[0], points[1]],
            egui::Stroke::new(2.0, dimmed(palette.window_fg_active, opacity)),
        );
        ui.painter().line_segment(
            [points[1], points[2]],
            egui::Stroke::new(2.0, dimmed(palette.window_fg_active, opacity)),
        );
    } else {
        ui.painter().rect_stroke(
            check_rect,
            2.0,
            egui::Stroke::new(2.0, dimmed(palette.checkbox_fg, opacity)),
            egui::StrokeKind::Inside,
        );
    }
    let (title, _) = elided_text(
        ui,
        entry.title,
        FontId::proportional(14.0),
        dimmed(palette.window_fg, opacity),
        rect.right() - 8.0 - (rect.left() + 94.0),
    );
    ui.painter().text(
        Pos2::new(rect.left() + 94.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(14.0),
        dimmed(palette.window_fg, opacity),
    );
    let mut changed = false;
    if response.clicked() {
        let shift = ui.input(|input| input.modifiers.shift);
        if lockable && shift {
            if entry.locked || can_lock {
                entry.locked = !entry.locked;
                changed = true;
            }
        } else if !entry.locked {
            entry.value = !entry.value;
            changed = true;
        }
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    changed
}

fn paint_expand_arrow(ui: &egui::Ui, rect: Rect, progress: f32, color: egui::Color32) {
    let texture = source_texture(
        ui,
        native_icon!(
            "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/info/edit/expand_arrow_small.png"
        ),
    );
    let angle = progress * std::f32::consts::PI;
    egui::Image::new(&texture)
        .tint(color)
        .rotate(angle, Vec2::splat(0.5))
        .paint_at(ui, rect);
}

fn dimmed(color: egui::Color32, opacity: f32) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        (f32::from(color.a()) * opacity).round() as u8,
    )
}

fn ayu_filter_settings(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    if crate::ui::settings_ayu_filters::show(ui, app) {
        return;
    }
    let mut settings = app.ayu.clone();
    let mut changed = false;
    ui.add_space(6.0);
    subsection_title(ui, "Фильтры сообщений");
    changed |= toggle_row(
        ui,
        "Включить фильтры",
        &mut settings.filters_enabled,
        true,
    );
    changed |= toggle_row(
        ui,
        "Включить общие фильтры в чатах",
        &mut settings.filters_enabled_in_chats,
        true,
    );
    changed |= toggle_row(
        ui,
        "Скрывать от пользователей в ЧС",
        &mut settings.hide_from_blocked,
        true,
    );
    section_divider(ui);
    let count = app.ayu_filters.rules.iter().filter(|r| r.dialog.is_none()).count();
    if no_icon_settings_row(
        ui,
        "Общие фильтры",
        (count > 0).then(|| count.to_string()).as_deref(),
        true,
    )
    .clicked()
    {
        app.ayu_filter_ui.mode = Some(crate::ui::settings_ayu_filters::Mode::Regex);
    }
    if no_icon_settings_row(
        ui,
        "Теневой бан",
        (!app.ayu.shadow_ban_ids.is_empty())
            .then(|| app.ayu.shadow_ban_ids.len().to_string())
            .as_deref(),
        true,
    )
    .clicked()
    {
        app.ayu_filter_ui.mode = Some(crate::ui::settings_ayu_filters::Mode::Shadow);
    }
    super::settings_ayu_filters::dialog_rows(ui, app);
    ui.add_space(6.0);

    if changed {
        app.update_ayu_settings(|target| *target = settings);
    }
}

fn ayu_general_settings(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    let mut settings = app.ayu.clone();
    let mut changed = false;
    ui.add_space(6.0);
    subsection_title(ui, "Перевод сообщений");
    let mut provider = translation_provider_index(settings.translation_provider);
    if choice_row_with_badge(
        ui,
        "translation-provider",
        "Провайдер перевода",
        &["Telegram", "Google", "Yandex"],
        &mut provider,
    ) {
        settings.translation_provider = match provider {
            1 => TranslationProvider::Google,
            2 => TranslationProvider::Yandex,
            _ => TranslationProvider::Telegram,
        };
        changed = true;
    }
    section_divider(ui);

    subsection_title(ui, "Основные");
    changed |= toggle_row(ui, "Скрыть сторис", &mut settings.disable_stories, true);
    changed |= toggle_row(
        ui,
        "Отключить предупреждение при открытии ссылок",
        &mut settings.disable_open_link_warning,
        true,
    );
    changed |= check_group(
        ui, "similar-channels", "Отключить похожие каналы",
        &mut settings, checks::SIMILAR_CHANNELS, true,
    );
    changed |= toggle_row(
        ui,
        "Отключить задержку уведомлений",
        &mut settings.disable_notifications_delay,
        true,
    );
    section_divider(ui);
    changed |= toggle_row_with_badge(
        ui,
        "Фильтр \"Zalgo\"",
        &mut settings.filter_zalgo,
        true,
        true,
    );
    changed |= toggle_row(
        ui,
        "Улучшить предпросмотр ссылок",
        &mut settings.improve_link_previews,
        true,
    );
    changed |= check_group(
        ui, "confirmations", "Подтверждения",
        &mut settings, checks::CONFIRMATIONS, false,
    );
    changed |= toggle_row(
        ui,
        "Показывать секунды у сообщений",
        &mut settings.show_message_seconds,
        true,
    );
    let mut peer_id = peer_id_display_index(settings.show_peer_id);
    if choice_row(
        ui,
        "show-peer-id",
        "Показывать ID диалога",
        &["Скрыть", "Telegram API", "Bot API"],
        &mut peer_id,
        true,
    ) {
        settings.show_peer_id = match peer_id {
            1 => PeerIdDisplay::TelegramApi,
            2 => PeerIdDisplay::BotApi,
            _ => PeerIdDisplay::Hidden,
        };
        changed = true;
    }
    section_divider(ui);
    subsection_title(ui, "Webview");
    changed |= toggle_row(
        ui,
        "Подменять платформу как Android",
        &mut settings.spoof_webview_as_android,
        true,
    );
    changed |= check_group(
        ui, "bigger-webview", "Увеличить размер окна",
        &mut settings, checks::BIGGER_WINDOW, false,
    );
    ui.add_space(6.0);

    if changed {
        app.update_ayu_settings(|target| *target = settings);
    }
}

fn translation_provider_index(provider: TranslationProvider) -> usize {
    match provider {
        TranslationProvider::Telegram => 0,
        TranslationProvider::Google => 1,
        TranslationProvider::Yandex => 2,
        TranslationProvider::Native => 3,
    }
}

fn peer_id_display_index(display: PeerIdDisplay) -> usize {
    match display {
        PeerIdDisplay::Hidden => 0,
        PeerIdDisplay::TelegramApi => 1,
        PeerIdDisplay::BotApi => 2,
    }
}

fn ayu_appearance_settings(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    let mut settings = app.ayu.clone();
    let mut changed = false;
    ui.add_space(6.0);
    subsection_title(ui, "Иконка приложения");
    changed |= super::app_icons::picker(ui, &mut settings.app_icon);
    if cfg!(any(target_os = "windows", target_os = "macos")) {
        divider_bar(ui);
        ui.add_space(6.0);
        changed |= toggle_row(
            ui,
            "Скрыть счётчик уведомлений на иконке",
            &mut settings.hide_notification_badge,
            true,
        );
        ui.add_space(6.0);
        divider_text(
            ui,
            "Скрывает счётчик уведомлений на иконке приложения на панели задач и в трее.",
        );
        ui.add_space(6.0);
    } else {
        divider_bar(ui);
        ui.add_space(6.0);
    }

    avatar_corners_title(ui, settings.avatar_corners);
    avatar_corners_preview(ui, app, settings.avatar_corners);
    let mut corners = settings.avatar_corners.clamp(0, 23) as u16;
    if slider_row(
        ui,
        "avatar-corners",
        &mut corners,
        0..=23,
        SliderLayout {
            left: 22.0,
            top: 4.0,
            bottom: 8.0,
        },
        false,
    ) {
        settings.avatar_corners = i32::from(corners);
        changed = true;
    }
    changed |= toggle_row(
        ui,
        "Единое закругление",
        &mut settings.single_corner_radius,
        true,
    );
    ui.add_space(6.0);
    divider_text(ui, "Форумы будут иметь ту же форму, что и чаты.");
    ui.add_space(6.0);

    subsection_title(ui, "Оформление");
    changed |= toggle_row(
        ui,
        "Переключатели в стиле MD3",
        &mut settings.material_switches,
        true,
    );
    changed |= toggle_row(
        ui,
        "Отключить кастомные фоны",
        &mut settings.disable_custom_backgrounds,
        true,
    );
    changed |= toggle_row(
        ui,
        "Скрыть премиум статусы",
        &mut settings.hide_premium_statuses,
        true,
    );
    if no_icon_settings_row(
        ui,
        "Шрифт кода",
        Some(crate::ui::font_picker::label(&settings.mono_font)),
        true,
    )
    .clicked()
    {
        crate::ui::font_picker::open(
            app,
            crate::ui::font_picker::Mode::Monospace,
            &settings.mono_font,
            ui.ctx(),
        );
    }

    section_divider(ui);
    subsection_title(ui, "Папки");
    changed |= toggle_row(
        ui,
        "Скрыть счётчики уведомлений на папках",
        &mut settings.hide_notification_counters,
        true,
    );
    changed |= toggle_row(
        ui,
        "Скрыть \"Все чаты\"",
        &mut settings.hide_all_chats_folder,
        true,
    );

    section_divider(ui);
    subsection_title(ui, "Трей");
    changed |= toggle_row(
        ui,
        "Включить режим призрака",
        &mut settings.show_ghost_toggle_in_tray,
        true,
    );
    if cfg!(any(target_os = "windows", target_os = "macos")) {
        changed |= toggle_row(
            ui,
            "Включить режим стримера",
            &mut settings.show_streamer_toggle_in_tray,
            true,
        );
    }

    section_divider(ui);
    subsection_title(ui, "Боковое меню");
    changed |= toggle_source_row(
        ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/profile.png"),
        "Мой профиль",
        &mut settings.show_my_profile_in_drawer,
        true,
    );
    if app.extras.has_drawer_bots() {
        changed |= toggle_source_row(
            ui,
            native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/bot.png"),
            "Боты",
            &mut settings.show_bots_in_drawer,
            true,
        );
    }
    changed |= toggle_source_row(
        ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/groups.png"),
        "Создать группу",
        &mut settings.show_new_group_in_drawer,
        true,
    );
    changed |= toggle_source_row(
        ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/channel.png"),
        "Создать канал",
        &mut settings.show_new_channel_in_drawer,
        true,
    );
    changed |= toggle_source_row(
        ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/name_show.png"),
        "Контакты",
        &mut settings.show_contacts_in_drawer,
        true,
    );
    changed |= toggle_source_row(
        ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/phone.png"),
        "Звонки",
        &mut settings.show_calls_in_drawer,
        true,
    );
    changed |= toggle_source_row(
        ui,
        native_icon!(
            "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/saved_messages.png"
        ),
        "Избранное",
        &mut settings.show_saved_messages_in_drawer,
        true,
    );
    changed |= toggle_source_row(
        ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/ayu/lread.png"),
        "Прочитать всё локально",
        &mut settings.show_l_read_toggle_in_drawer,
        true,
    );
    changed |= toggle_source_row(
        ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/ayu/sread.png"),
        "Прочитать всё на сервере",
        &mut settings.show_s_read_toggle_in_drawer,
        true,
    );
    changed |= toggle_source_row(
        ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/night_mode.png"),
        "Ночной режим",
        &mut settings.show_night_mode_toggle_in_drawer,
        true,
    );
    changed |= toggle_source_row(
        ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/ayu/ghost.png"),
        "Режим призрака",
        &mut settings.show_ghost_toggle_in_drawer,
        true,
    );
    if cfg!(any(target_os = "windows", target_os = "macos")) {
        changed |= toggle_source_row(
            ui,
            native_icon!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/ayu/streamer.png"
            ),
            "Режим стримера",
            &mut settings.show_streamer_toggle_in_drawer,
            true,
        );
    }
    ui.add_space(6.0);

    if changed {
        app.update_ayu_settings(|target| *target = settings);
    }
}

fn avatar_corners_title(ui: &mut egui::Ui, corners: i32) {
    let palette = SemanticPalette::current();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.0), Sense::hover());
    let position = Pos2::new(rect.left() + 22.0, rect.top() + 7.0);
    let label = if corners == 0 {
        "КВАДРАТ".to_owned()
    } else if corners >= 23 {
        "КРУГ".to_owned()
    } else {
        corners.to_string()
    };
    let badge_width = (ui
        .painter()
        .layout_no_wrap(label.clone(), semibold(10.0), palette.window_fg_active)
        .rect
        .width()
        + 8.0)
        .max(24.0);
    super::settings_search::highlight(ui, "Закругление аватарок", rect);
    let (title, title_width) = elided_text(
        ui,
        "Закругление аватарок",
        semibold(14.0),
        palette.window_active_text_fg,
        rect.right() - 10.0 - position.x - badge_width - 4.0,
    );
    ui.painter().text(
        position,
        Align2::LEFT_TOP,
        title,
        semibold(14.0),
        palette.window_active_text_fg,
    );
    let badge = Rect::from_min_size(
        Pos2::new(position.x + title_width + 4.0, position.y + 1.0),
        Vec2::new(badge_width, 16.0),
    );
    ui.painter()
        .rect_filled(badge, 4.0, palette.window_bg_active);
    ui.painter().text(
        badge.center(),
        Align2::CENTER_CENTER,
        label,
        semibold(10.0),
        palette.window_fg_active,
    );
}

fn avatar_corners_preview(ui: &mut egui::Ui, app: &mut RAyugramApp, corners: i32) {
    let palette = SemanticPalette::current();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 62.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.is_pointer_button_down_on() {
        ui.painter().rect_filled(rect, 0., palette_color("windowBgRipple"));
    }
    if response.clicked() {
        app.show_settings = false;
        app.open_public_username("AyuGramReleases");
    }
    if !ui.is_rect_visible(rect) { return; }
    let avatar_rect = Rect::from_min_size(rect.min + Vec2::new(22.0, 8.0), Vec2::splat(46.0));
    let radius = AvatarCorners::new(corners.clamp(0, 23), 23)
        .map(|corners| corners.radius(46.0) as f32)
        .unwrap_or(23.0);
    let chat_id = crate::telegram::RELEASES_CHANNEL;
    app.request_avatar(chat_id);
    if let Some(texture) = app.avatar_for(chat_id) {
        egui::Image::new(texture).corner_radius(radius).paint_at(ui, avatar_rect);
    } else {
        let (top, _) = avatar_gradient(2_331_068_091);
        ui.painter().rect_filled(avatar_rect, radius, top);
        ui.painter().text(avatar_rect.center(), Align2::CENTER_CENTER, "AR", semibold(15.0), palette.window_fg_active);
    }
    let text_left = rect.left() + 80.0;
    let text_width = (rect.right() - 10.0 - text_left).max(0.0);
    let (name, name_width) = elided_text(
        ui,
        "AyuGram Releases",
        semibold(13.0),
        palette.dialogs_name_fg,
        text_width,
    );
    ui.painter().text(
        rect.min + Vec2::new(80.0, 10.0),
        Align2::LEFT_TOP,
        name,
        semibold(13.0),
        palette.dialogs_name_fg,
    );
    let badge = super::assets::load_adaptive_mask(
        ui.ctx(), "preview-extera-official", header_masks!("ayu/dialogs_extera_official"),
    );
    paint_icon(
        ui.painter(),
        &badge,
        Rect::from_min_size(rect.min + Vec2::new(80.0 + name_width, 10.0), Vec2::new(18., 16.)),
        palette_color("dialogsVerifiedIconBg"),
    );
    let (message, _) = elided_text(
        ui,
        "Better late than never",
        FontId::proportional(13.0),
        palette.dialogs_text_fg,
        text_width,
    );
    ui.painter().text(
        rect.min + Vec2::new(80.0, 34.0),
        Align2::LEFT_TOP,
        message,
        FontId::proportional(13.0),
        palette.dialogs_text_fg,
    );
}

fn ayu_chat_settings(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    const CONTEXT_BOX: &str = "Выберите, когда показывать пункт";
    const CONTEXT_OPTIONS: [&str; 3] = ["Скрывать", "Показывать", "В расширенное"];

    let mut settings = app.ayu.clone();
    let mut changed = false;
    ui.add_space(6.0);
    subsection_title(ui, "Стикеры и эмодзи");
    changed |= toggle_row(
        ui,
        "Показывать только добавленные стикеры и смайлики",
        &mut settings.show_only_added_emojis_and_stickers,
        true,
    );
    changed |= toggle_row(
        ui,
        "Бесконечные недавние стикеры",
        &mut settings.unlimited_recent_stickers,
        true,
    );
    changed |= check_group(
        ui, "hide-reactions", "Скрыть реакции",
        &mut settings, checks::HIDE_REACTIONS, false,
    );
    section_divider(ui);

    subsection_title(ui, "Группы и каналы");
    let mut bottom = channel_bottom_button_index(settings.channel_bottom_button);
    if choice_row(
        ui,
        "channel-bottom-button",
        "Нижняя кнопка в каналах",
        &["Скрыть", "Выкл. уведомления", "Обсудить"],
        &mut bottom,
        true,
    ) {
        settings.channel_bottom_button = match bottom {
            1 => ChannelBottomButton::MuteUnmute,
            2 => ChannelBottomButton::DiscussWithFallback,
            _ => ChannelBottomButton::Hidden,
        };
        changed = true;
    }
    changed |= toggle_row(
        ui,
        "Быстрые админ-действия",
        &mut settings.quick_admin_shortcuts,
        true,
    );
    changed |= toggle_row(
        ui,
        "Отключить приветственный стикер",
        &mut settings.disable_greeting_sticker,
        true,
    );
    changed |= toggle_row(
        ui,
        "Показывать ф-ию снимка сообщений",
        &mut settings.show_message_shot,
        true,
    );
    ui.add_space(6.0);
    super::appearance::compact_divider_text(ui, "Позволяет сделать скриншот выделенных сообщений.");
    ui.add_space(6.0);

    subsection_title(ui, "Сообщения");
    message_preview(ui, &settings, app);
    changed |= toggle_row(
        ui,
        "Заменить иконками",
        &mut settings.replace_bottom_info_with_icons,
        true,
    );
    if !settings.replace_bottom_info_with_icons {
        changed |= edit_text_row(
            ui,
            "deleted-mark",
            "Метка удалёнок",
            "🧹",
            &mut settings.deleted_mark,
        );
        changed |= edit_text_row(
            ui,
            "edited-mark",
            "Метка изменённого",
            "изменено",
            &mut settings.edited_mark,
        );
    }
    changed |= toggle_row(
        ui,
        "Убрать хвост у сообщений",
        &mut settings.remove_message_tail,
        true,
    );
    changed |= toggle_row(
        ui,
        "Скрыть боковую кнопку \"Поделиться\"",
        &mut settings.hide_fast_share,
        true,
    );
    changed |= toggle_row(
        ui,
        "Отключить цветные ответы",
        &mut settings.simple_quotes_and_replies,
        true,
    );
    changed |= toggle_row_with_badge(
        ui,
        "Полупрозрачные удалёнки",
        &mut settings.semi_transparent_deleted_messages,
        true,
        true,
    );
    section_divider(ui);

    setting_title_row(ui, "Закругление сообщений");
    let mut radius = settings.message_bubble_radius.clamp(0, 16) as u16;
    if slider_row(
        ui,
        "message-bubble-radius",
        &mut radius,
        0..=16,
        SliderLayout {
            left: 22.0,
            top: 4.0,
            bottom: 8.0,
        },
        true,
    ) {
        settings.message_bubble_radius = i32::from(radius);
        changed = true;
    }
    section_divider(ui);
    setting_title_row(ui, "Размер сообщений (мультипликатор)");
    let mut wide = ((settings.wide_multiplier - 1.0) / 0.05)
        .round()
        .clamp(0.0, 60.0) as u16;
    if slider_row(
        ui,
        "wide-message-multiplier",
        &mut wide,
        0..=60,
        SliderLayout {
            left: 22.0,
            top: 4.0,
            bottom: 8.0,
        },
        true,
    ) {
        settings.wide_multiplier = 1.0 + f64::from(wide) * 0.05;
        changed = true;
    }
    ui.add_space(6.0);
    divider_text(
        ui,
        "Вы можете изменить ширину сообщений для более комфортного использования на широких мониторах.",
    );
    ui.add_space(6.0);

    subsection_title(ui, "Элементы контекстного меню");
    let mut visibility =
        context_menu_visibility_index(settings.show_reactions_panel_in_context_menu);
    if choice_source_row(
        ui,
        native_icon!(
            "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/read_reactions.png"
        ),
        "ctx-reactions-panel",
        CONTEXT_BOX,
        "Панель реакций",
        &CONTEXT_OPTIONS,
        &mut visibility,
        true,
    ) {
        settings.show_reactions_panel_in_context_menu =
            context_menu_visibility_from_index(visibility);
        changed = true;
    }
    visibility = context_menu_visibility_index(settings.show_views_panel_in_context_menu);
    if choice_source_row(
        ui,
        native_icon!(
            "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/show_in_chat.png"
        ),
        "ctx-views-panel",
        CONTEXT_BOX,
        "Панель просмотров",
        &CONTEXT_OPTIONS,
        &mut visibility,
        true,
    ) {
        settings.show_views_panel_in_context_menu = context_menu_visibility_from_index(visibility);
        changed = true;
    }
    visibility = context_menu_visibility_index(settings.show_hide_message_in_context_menu);
    if choice_source_row(
        ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/clear.png"),
        "ctx-hide-message",
        CONTEXT_BOX,
        "Скрыть",
        &CONTEXT_OPTIONS,
        &mut visibility,
        true,
    ) {
        settings.show_hide_message_in_context_menu = context_menu_visibility_from_index(visibility);
        changed = true;
    }
    visibility = context_menu_visibility_index(settings.show_user_messages_in_context_menu);
    if choice_source_row(
        ui,
        native_icon!(
            "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/auto_delete.png"
        ),
        "ctx-user-messages",
        CONTEXT_BOX,
        "Сообщения пользователя",
        &CONTEXT_OPTIONS,
        &mut visibility,
        true,
    ) {
        settings.show_user_messages_in_context_menu =
            context_menu_visibility_from_index(visibility);
        changed = true;
    }
    visibility = context_menu_visibility_index(settings.show_message_details_in_context_menu);
    if choice_source_row(
        ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/info.png"),
        "ctx-message-details",
        CONTEXT_BOX,
        "Детали",
        &CONTEXT_OPTIONS,
        &mut visibility,
        true,
    ) {
        settings.show_message_details_in_context_menu =
            context_menu_visibility_from_index(visibility);
        changed = true;
    }
    visibility = context_menu_visibility_index(settings.show_repeat_message_in_context_menu);
    if choice_source_row(
        ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/ayu/repeat.png"),
        "ctx-repeat-message",
        CONTEXT_BOX,
        "Повторить сообщение",
        &CONTEXT_OPTIONS,
        &mut visibility,
        true,
    ) {
        settings.show_repeat_message_in_context_menu =
            context_menu_visibility_from_index(visibility);
        changed = true;
    }
    if settings.filters_enabled {
        visibility = context_menu_visibility_index(settings.show_add_filter_in_context_menu);
        if choice_source_row(
            ui,
            native_icon!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/add_to_folder.png"
            ),
            "ctx-add-filter",
            CONTEXT_BOX,
            "Быстрое добавление Regex-фильтра",
            &CONTEXT_OPTIONS,
            &mut visibility,
            true,
        ) {
            settings.show_add_filter_in_context_menu =
                context_menu_visibility_from_index(visibility);
            changed = true;
        }
    }
    ui.add_space(6.0);
    divider_text(
        ui,
        "Расширенные пункты меню будут показаны, если вы зажмёте клавишу CTRL или SHIFT при клике правой кнопкой мыши на сообщение.",
    );
    ui.add_space(6.0);

    subsection_title(ui, "Элементы поля сообщения");
    for (source, title, value) in [
        (
            native_icon!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/ayu/message_field/attach.png"
            ),
            "Вложение",
            &mut settings.show_attach_button_in_message_field,
        ),
        (
            native_icon!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/ayu/message_field/commands.png"
            ),
            "Команды",
            &mut settings.show_commands_button_in_message_field,
        ),
        (
            native_icon!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/ayu/message_field/ttl.png"
            ),
            "TTL",
            &mut settings.show_auto_delete_button_in_message_field,
        ),
        (
            native_icon!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/ayu/message_field/emoji.png"
            ),
            "Эмодзи и стикеры",
            &mut settings.show_emoji_button_in_message_field,
        ),
        (
            native_icon!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/ayu/message_field/voice.png"
            ),
            "Запись голосового сообщения",
            &mut settings.show_microphone_button_in_message_field,
        ),
        (
            native_icon!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/settings/gift.png"
            ),
            "Подарок",
            &mut settings.show_gift_button_in_message_field,
        ),
    ] {
        changed |= toggle_source_row(ui, source, title, value, true);
    }
    changed |= super::appearance::toggle_icon_row(
        ui, "ИИ-редактор", &mut settings.show_ai_editor_button_in_message_field, true,
        |ui, response| {
            let size = (20. * ui.ctx().pixels_per_point()).ceil() as u32;
            let center = response.rect.left_center() + Vec2::new(32., 0.);
            ai_icon(ui,center,size,palette_color("windowBoldFg"));
        },
    );
    section_divider(ui);
    subsection_title(ui, "Всплывающие окна поля сообщения");
    super::settings_search::popup_rows(ui);
    changed |= toggle_source_row(
        ui,
        native_icon!(
            "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/ayu/message_field/attach.png"
        ),
        "Вложение",
        &mut settings.show_attach_popup,
        true,
    );
    changed |= toggle_source_row(
        ui,
        native_icon!(
            "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/ayu/message_field/emoji.png"
        ),
        "Эмодзи и стикеры",
        &mut settings.show_emoji_popup,
        true,
    );
    ui.add_space(6.0);

    if changed {
        app.update_ayu_settings(|target| *target = settings);
    }
}

fn channel_bottom_button_index(button: ChannelBottomButton) -> usize {
    match button {
        ChannelBottomButton::Hidden => 0,
        ChannelBottomButton::MuteUnmute => 1,
        ChannelBottomButton::DiscussWithFallback => 2,
    }
}

fn context_menu_visibility_index(visibility: ContextMenuVisibility) -> usize {
    match visibility {
        ContextMenuVisibility::Hidden => 0,
        ContextMenuVisibility::Visible => 1,
        ContextMenuVisibility::VisibleWithModifier => 2,
    }
}

fn context_menu_visibility_from_index(index: usize) -> ContextMenuVisibility {
    match index {
        0 => ContextMenuVisibility::Hidden,
        2 => ContextMenuVisibility::VisibleWithModifier,
        _ => ContextMenuVisibility::Visible,
    }
}

fn message_preview(ui: &mut egui::Ui, settings: &AyuSettings, app: &RAyugramApp) {
    let palette = SemanticPalette::current();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 132.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, palette.window_bg);
    if app.appearance.wallpaper_enabled && app.appearance.wallpaper_opacity_percent > 0 {
        let alpha =
            ((u32::from(app.appearance.wallpaper_opacity_percent.min(100)) * 255) / 100) as u8;
        let [width, height] = app.assets.background.size();
        let size = Vec2::new(width as f32, height as f32);
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        let tint = egui::Color32::from_white_alpha(alpha);
        let mut y = rect.top();
        while y < rect.bottom() {
            let mut x = rect.left();
            while x < rect.right() {
                ui.painter().image(
                    app.assets.background.id(),
                    Rect::from_min_size(Pos2::new(x, y), size),
                    uv,
                    tint,
                );
                x += size.x;
            }
            y += size.y;
        }
    }
    let opacity = ui.opacity();
    if settings.semi_transparent_deleted_messages {
        ui.multiply_opacity(0.7);
    }
    super::chats::settings_preview(ui, rect, settings, app);
    ui.set_opacity(opacity);
    ui.add_space(4.0);
}

mod donations;

fn ayu_other_settings(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    let mut settings = app.ayu.clone();
    let mut changed = false;
    ui.add_space(6.0);
    subsection_title(ui, "Поддержка");
    donations::rows(ui);
    ui.add_space(6.0);
    if super::appearance::divider_link(ui,"","Поддержите разработку"," и получите уникальный значок!",Some("tg://support")){
        super::profile_badges::show_support(app);
    }

    ui.add_space(6.0);
    subsection_title(ui, "Другое");
    changed |= toggle_source_row(
        ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/report.png"),
        "Отчёты об ошибках",
        &mut settings.crash_reporting,
        true,
    );
    ui.add_space(6.0);
    divider_text(
        ui,
        "После непредвиденного завершения работы RAyugram предложит сохранить отчёт об ошибке на компьютере. Отчёт никуда не отправляется.",
    );

    ui.add_space(6.0);
    #[cfg(windows)]
    if source_settings_row(
        ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/link.png"),
        "Ассоциировать ссылки с RAyugram",
        None,
        true,
    ).clicked() {
        let message=match crate::desktop::protocols::register(){
            Ok(())=>"Готово".to_owned(),
            Err(e)=>e.to_string(),
        };
        app.suggestion.result=Some((message,std::time::Instant::now()));
    }
    let id = egui::Id::unique("ayu-reset-settings-confirmation");
    let mut open = ui.ctx().data(|data| data.get_temp(id)).unwrap_or(false);
    if source_settings_row(
        ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/restore.png"),
        "Сбросить настройки",
        None,
        true,
    )
    .clicked()
    {
        open = true;
    }
    let mut reset = false;
    if open {
        let modal = egui::Modal::new(id.with("confirm"))
            .frame(egui::Frame::new().fill(palette_color("boxBg")).corner_radius(6.))
            .show(ui.ctx(), |ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::new(320.,128.), Sense::hover());
                let mut job = egui::text::LayoutJob::default();
                job.wrap.max_width = 272.;
                for (part,font) in [("Вы уверены, что хотите сбросить ",FontId::proportional(14.)),("все",semibold(14.)),(" настройки AyuGram до стандартных?",FontId::proportional(14.))] {
                    job.append(part, 0., egui::TextFormat { font_id:font, color:palette_color("windowFg"),line_height:Some(22.),..Default::default() });
                }
                ui.painter().galley(r.min + Vec2::new(24.,22.),ui.painter().layout_job(job),palette_color("windowFg"));
                for (label, offset, width) in [("Отмена",106.,78.),("Да",35.,46.)] {
                    let rect=Rect::from_center_size(r.right_bottom()-Vec2::new(offset,27.),Vec2::new(width,36.));
                    let resp=ui.interact(rect,id.with(label),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    if resp.hovered() {ui.painter().rect_filled(rect,5.,palette_color("windowBgOver"));}
                    ui.painter().text(rect.center(),Align2::CENTER_CENTER,label,semibold(14.),palette_color("windowActiveTextFg"));
                    if resp.clicked() {
                        reset=label=="Да";
                        open=false;
                    }
                }
            });
        open &= !modal.should_close();
    }
    if reset {
        settings = AyuSettings::default();
        open = false;
        app.update_ayu_settings(|target| target.reset());
        app.suggestion.result=Some(("Готово".into(),std::time::Instant::now()));
        changed = false;
    }
    ui.ctx().data_mut(|data| data.insert_temp(id, open));
    ui.add_space(6.0);

    if changed {
        app.update_ayu_settings(|target| *target = settings);
    }
}

fn account_settings(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    use crate::telegram::settings_profile::Change;
    use crate::ui::settings_profile;


    let profile = app.profile.clone();
    let enabled = profile.is_some()
        && !app.ayu.streamer_mode
        && !app.profile_loading
        && !app.profile_editor.pending;
    profile_cover(ui, app, profile.as_ref(), enabled);
    let Some(profile) = profile else {
        ui.vertical_centered(|ui| {
            if app.profile_loading {
                ui.spinner();
            } else if ui.link("Повторить загрузку профиля").clicked() {
                app.request_profile();
            }
        });
        return;
    };

    settings_profile::inline_bio(ui, app, &profile);
    divider_text(
        ui,
        "Любые подробности, например: возраст, род занятий или город.\nПример: 23 года, дизайнер из Санкт-Петербурга.",
    );
    ui.add_space(6.0);

    let name = profile_row(
        ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/profile.png"),
        "Имя",
        app.display_text(&profile.name),
        "Копировать имя",
        &profile.name,
        enabled,
    );
    if name.clicked() {
        app.profile_editor.edit(Change::Name {
            first: profile.first_name.clone(),
            last: profile.last_name.clone(),
        });
    }

    if let Some(phone) = profile.phone.as_deref() {
        settings_profile::phone::row(ui,app,phone);
    }

    let (username_label, username) = match profile.username.as_deref() {
        Some(name) => ("Имя пользователя", name),
        None => ("t.me/username", "Указать"),
    };
    if profile_row(
        ui,
        native_icon!(
            "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/payment_email.png"
        ),
        username_label,
        app.display_text(username),
        "Копировать имя пользователя",
        profile.username.as_deref().unwrap_or_default(),
        enabled,
    )
    .clicked()
    {
        app.profile_editor.edit(Change::Username(
            profile.editable_username.unwrap_or_default(),
        ));
    }
    ui.add_space(6.0);
    super::appearance::profile_username_description(
        ui,
        &super::language::text("С помощью имени пользователя другие люди смогут связаться с Вами в Telegram, не зная Вашего телефона."),
    );

    ui.add_space(6.0);
    let channel = profile.personal_channel.as_ref();
    let title = channel.map_or("Добавить", |channel| channel.title.as_str());
    if profile_row(
        ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/channel.png"),
        "Личный канал",
        app.display_text(title),
        "Копировать",
        channel.map_or("", |channel| channel.title.as_str()),
        enabled,
    )
    .clicked()
    {
        settings_profile::open_personal_channel(app);
    }

    if !app.ayu.streamer_mode {
        let status = super::settings_store::bot_label(app);
        let label = "Автоматизация чатов";
        let row = super::appearance::settings_row_response(ui, 60., label, status.as_deref(), enabled, enabled);
        for (name, mask) in [
            ("ai-letters", native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/chat/ai_letters.svg")),
            ("ai-star1", native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/chat/ai_star1.svg")),
            ("ai-star2", native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/chat/ai_star2.svg")),
        ] {
            let key = egui::Id::unique(("profile-bot-icon", name));
            let icon = ui.ctx().data(|d| d.get_temp(key)).unwrap_or_else(|| {
                let icon = super::assets::load_svg_mask(ui.ctx(), name, mask, 20);
                ui.ctx().data_mut(|d| d.insert_temp(key, icon.clone()));
                icon
            });
            paint_icon(ui.painter(), &icon, Rect::from_center_size(row.rect.left_center() + Vec2::new(32., 0.), Vec2::splat(20.)), palette_color("windowBoldFg"));
        }
        let w = ui.painter().layout_no_wrap(label.into(), FontId::proportional(14.), palette_color("windowBoldFg")).size().x;
        let badge = Rect::from_center_size(row.rect.left_center() + Vec2::new(87. + w, 0.), Vec2::new(45., 16.));
        if badge.right() + 30. < row.rect.right() - status.as_deref().map_or(0., |s| ui.painter().layout_no_wrap(s.into(), FontId::proportional(14.), palette_color("windowActiveTextFg")).size().x) {
            ui.painter().rect_filled(badge, 4., palette_color("windowBgActive"));
            ui.painter().text(badge.center(), Align2::CENTER_CENTER, "НОВОЕ", semibold(10.), palette_color("windowFgActive"));
        }
        if row.clicked() { app.settings_page = SettingsPage::AccountBots; }
    }
    let color_row = source_settings_row(
        ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/colors.png"),
        "Цвет имени",
        None,
        !app.ayu.streamer_mode,
    );
    if !app.ayu.streamer_mode
        && let Some((color, circle)) = app.name_color.account_color_sample()
    {
        let right = color_row.rect.right() - 23.0;
        let center_y = color_row.rect.center().y;
        if circle {
            super::name_color::indicator(ui,app,Pos2::new(right - 10.,center_y),color);
        } else {
            let name = if profile.first_name.is_empty() {
                &profile.name
            } else {
                &profile.first_name
            };
            let (name, text_width) = elided_text(ui, name, semibold(13.0), color, 110.0);
            let rect = Rect::from_min_size(
                Pos2::new(right - text_width - 16.0, center_y - 10.0),
                Vec2::new(text_width + 16.0, 20.0),
            );
            ui.painter()
                .rect_filled(rect, 10.0, color.gamma_multiply(0.18));
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                name,
                semibold(13.0),
                color,
            );
        }
    }
    if color_row.clicked() && app.name_color.open() {
        app.request_name_color(None);
    }
    ui.add_space(6.0);
    divider_bar(ui);

    ui.add_space(6.0);
    let birthday = profile
        .birthday
        .as_ref()
        .and_then(|birthday| birthday.text());
    if profile_row(
        ui,
        native_icon!(
            "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/gift_premium.png"
        ),
        "День рождения",
        app.display_text(birthday.as_deref().unwrap_or("Добавить")),
        "Копировать",
        birthday.as_deref().unwrap_or_default(),
        enabled,
    )
    .clicked()
    {
        app.profile_editor
            .edit(settings_profile::birthday_draft(profile.birthday.as_ref()));
    }
    ui.add_space(6.0);
    let (summary, link) = match profile.birthday_contacts_only {
        Some(true) => (
            "Ваш день рождения могут видеть только контакты.",
            "Изменить ›",
        ),
        _ => (
            "Вы можете выбрать, кто видит Ваш день рождения.",
            "Настройки ›",
        ),
    };
    if crate::ui::appearance::divider_text_with_link(ui, summary, link) {
        app.privacy
            .open(crate::telegram::settings_privacy::Key::Birthday);
    }
    ui.add_space(6.0);

    super::main_menu::account_rows(ui, app);
}

fn profile_cover(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    profile: Option<&crate::telegram::profile::UserProfile>,
    enabled: bool,
) {
    let palette = SemanticPalette::current();
    let name = profile.map_or(&app.account.name, |profile| &profile.name);
    ui.add_space(6.0);
    let (cover, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 162.0), Sense::hover());
    let photo = Rect::from_min_size(
        Pos2::new(cover.center().x - 50.0, cover.top() + 2.0),
        Vec2::splat(100.0),
    );
    avatar(
        ui,
        photo,
        (!app.ayu.streamer_mode)
            .then(|| app.avatars.get(&app.account.id))
            .flatten(),
        app.display_text(name),
        app.account.id,
    );
    let open_photo = enabled && profile.is_some_and(|profile| profile.has_photo);
    let picture = ui.interact(
        photo,
        ui.make_persistent_id(("open-own-profile-photo", app.account.id)),
        if open_photo {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let camera_rect = Rect::from_min_size(
        photo.right_bottom() + Vec2::new(6.0 - 32.0, -32.0),
        Vec2::splat(32.0),
    );
    let camera = ui.interact(
        camera_rect,
        ui.make_persistent_id(("change-own-profile-photo", app.account.id)),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let color = if !enabled {
        palette.window_bg_over
    } else if camera.is_pointer_button_down_on() {
        palette.active_button_bg_ripple
    } else if camera.hovered() {
        palette.active_button_bg_over
    } else {
        palette.active_button_bg
    };
    ui.painter()
        .circle_filled(camera_rect.center(), 18.0, palette_color("boxBg"));
    ui.painter()
        .circle_filled(camera_rect.center(), 16.0, color);
    let icon = crate::ui::assets::load_adaptive_mask(
        ui.ctx(),
        "settings-upload-photo",
        header_masks!("settings/photo"),
    );
    paint_icon(
        ui.painter(),
        &icon,
        Rect::from_center_size(camera_rect.center(), Vec2::splat(24.0)),
        if enabled {
            palette.active_button_fg
        } else {
            palette.window_sub_text_fg
        },
    );
    centered_cover_text(
        ui,
        cover,
        cover.top() + 109.0,
        app.display_text(name),
        semibold(17.0),
        palette.window_fg,
    );
    if let Some((status, online)) = profile.and_then(|profile| {
        crate::telegram::profile::presence_text(&profile.presence, chrono::Local::now())
    }) {
        centered_cover_text(
            ui,
            cover,
            cover.top() + 132.0,
            &status,
            FontId::proportional(13.0),
            if online {
                palette.window_active_text_fg
            } else {
                palette.window_sub_text_fg
            },
        );
    }
    if enabled{
        let camera=camera.on_hover_cursor(egui::CursorIcon::PointingHand);
        super::settings_profile::photo::button(app,&camera,camera.clicked(),false);
    }
    if open_photo&&picture.on_hover_cursor(egui::CursorIcon::PointingHand).clicked(){
        super::settings_profile::open_photo(app);
    }
}

fn centered_cover_text(
    ui: &egui::Ui,
    rect: Rect,
    top: f32,
    value: &str,
    font: FontId,
    color: egui::Color32,
) {
    let available = (rect.width() - 40.0).max(0.0);
    let (value, _) = elided_text(ui, value, font.clone(), color, available);
    ui.painter().text(
        Pos2::new(rect.center().x, top),
        Align2::CENTER_TOP,
        value,
        font,
        color,
    );
}

fn profile_row(
    ui: &mut egui::Ui,
    source: &'static [u8],
    label: &str,
    value: &str,
    copy_label: &str,
    copy: &str,
    enabled: bool,
) -> egui::Response {
    let response = source_settings_row(ui, source, label, Some(value), enabled);
    if enabled && !copy.is_empty() {
        super::appearance::copy_value_menu(&response, copy_label, copy);
    }
    response
}

fn chat_settings(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    let mut appearance = app.appearance;
    let mut actions = crate::ui::appearance::Actions::default();
    if crate::ui::appearance::show(
        ui,
        &mut appearance,
        app,
        &mut actions,
    ) {
        app.set_appearance(appearance);
    }
    if let Some(theme) = actions.theme {
        app.set_embedded_theme(theme);
    }
    if let Some(accent) = actions.accent {
        app.set_theme_accent(accent);
    }
    if actions.name_color && app.name_color.open() {
        app.request_name_color(None);
    }
    if actions.shortcuts {
        super::shortcuts::open(ui.ctx(), app);
    }
    if actions.font {
        crate::ui::font_picker::open(
            app,
            crate::ui::font_picker::Mode::Proportional,
            &app.settings.font_family,
            ui.ctx(),
        );
    }
    crate::ui::wallpapers::show(ui, app, actions.wallpaper);
    if actions.sticker_packs {crate::ui::emoji_panel::packs::manage(app);}
    crate::ui::emoji_panel::emoji::sets::show(ui,app,actions.emoji_sets);
    crate::ui::archive_preferences::show(ui.ctx(), app, actions.archive);
}

fn advanced_settings(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    ui.add_space(5.);
    subsection_title(ui, "Данные и память");
    super::settings_connection::row(ui,app);
    super::settings_storage::advanced(ui, app);
    ui.add_space(6.);
    section_divider(ui);
    super::auto_download::section(ui, app);
    ui.add_space(6.);
    section_divider(ui);
    advanced::section(ui,app);
    #[cfg(windows)]
    {
        section_divider(ui);
        subsection_title(ui,"Проверка орфографии");
        if toggle_row(ui,"Системная проверка орфографии",&mut app.settings.system_spellcheck,true) {
            app.settings_save_after=Some(std::time::Instant::now()+std::time::Duration::from_millis(500));
        }
    }
    section_divider(ui);
    subsection_title(ui, "Версия приложения");
    setting_title_row(ui, concat!("Версия: ", env!("CARGO_PKG_VERSION")));
    section_divider(ui);
    if source_settings_row(
        ui,
        native_icon!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/experimental.png"),
        "Экспериментальные настройки",
        None,
        true,
    ).clicked() {
        app.open_settings(SettingsPage::Experimental);
    }
    ui.add_space(6.);
}

fn choice_row(
    ui: &mut egui::Ui,
    id: &str,
    title: &str,
    options: &[&str],
    selected: &mut usize,
    enabled: bool,
) -> bool {
    *selected = (*selected).min(options.len().saturating_sub(1));
    if !enabled {
        no_icon_settings_row(ui, title, options.get(*selected).copied(), false);
        return false;
    }
    let id = egui::Id::unique(id);
    let mut open = ui.ctx().data(|data| data.get_temp(id)).unwrap_or(false);
    if no_icon_settings_row(ui, title, options.get(*selected).copied(), true).clicked() {
        open = true;
    }
    let changed = choice_modal(ui, id, title, options, selected, &mut open);
    ui.ctx().data_mut(|data| data.insert_temp(id, open));
    changed
}

fn choice_row_with_badge(
    ui: &mut egui::Ui,
    id: &str,
    title: &str,
    options: &[&str],
    selected: &mut usize,
) -> bool {
    let palette = SemanticPalette::current();
    *selected = (*selected).min(options.len().saturating_sub(1));
    let id = egui::Id::unique(id);
    let mut open = ui.ctx().data(|data| data.get_temp(id)).unwrap_or(false);
    let response = no_icon_settings_row(ui, title, options.get(*selected).copied(), true);
    let title_width = ui
        .painter()
        .layout_no_wrap(
            title.to_owned(),
            FontId::proportional(14.0),
            palette.window_bold_fg,
        )
        .rect
        .width();
    let badge = Rect::from_min_size(
        Pos2::new(
            response.rect.left() + 22.0 + title_width + 4.0,
            response.rect.center().y - 8.0,
        ),
        Vec2::new(34.0, 16.0),
    );
    ui.painter()
        .rect_filled(badge, 4.0, palette.window_bg_active);
    ui.painter().text(
        badge.center(),
        Align2::CENTER_CENTER,
        "BETA",
        semibold(10.0),
        palette.window_fg_active,
    );
    if response.clicked() {
        open = true;
    }
    let changed = choice_modal(ui, id, title, options, selected, &mut open);
    ui.ctx().data_mut(|data| data.insert_temp(id, open));
    changed
}

fn choice_source_row(
    ui: &mut egui::Ui,
    source: &'static [u8],
    id: &str,
    box_title: &str,
    title: &str,
    options: &[&str],
    selected: &mut usize,
    enabled: bool,
) -> bool {
    *selected = (*selected).min(options.len().saturating_sub(1));
    if !enabled {
        source_settings_row(ui, source, title, options.get(*selected).copied(), false);
        return false;
    }
    let id = egui::Id::unique(id);
    let mut open = ui.ctx().data(|data| data.get_temp(id)).unwrap_or(false);
    if source_settings_row(ui, source, title, options.get(*selected).copied(), true).clicked() {
        open = true;
    }
    let changed = choice_modal(ui, id, box_title, options, selected, &mut open);
    ui.ctx().data_mut(|data| data.insert_temp(id, open));
    changed
}

fn choice_modal(
    ui: &mut egui::Ui,
    id: egui::Id,
    box_title: &str,
    options: &[&str],
    selected: &mut usize,
    open: &mut bool,
) -> bool {
    if !*open {
        return false;
    }
    // SingleChoiceBox applies only a changed radio selection. OK just closes.
    let id = id.with("box");
    let mut selection = None;
    let modal = egui::Modal::new(id)
        .area(egui::Modal::default_area(id).anchor(Align2::CENTER_CENTER, Vec2::new(0., 12.)))
        .frame(egui::Frame::new().fill(palette_color("boxBg")).corner_radius(6.))
        .backdrop_color(egui::Color32::from_black_alpha(128))
        .show(ui.ctx(), |ui| {
            let width = 320_f32.min(ui.ctx().input(|i| i.content_rect().width()));
            let height = 110. + options.len() as f32 * 42.;
            let (r, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
            paint_left_elided(ui, r.translate(Vec2::new(0., 24. - height / 2.)), box_title,
                semibold(16.), palette_color("windowBoldFg"), r.left() + 24., r.right() - 24.);
            for (index, option) in options.iter().enumerate() {
                let center = r.min + Vec2::new(35., 67. + index as f32 * 42.);
                let row = Rect::from_center_size(Pos2::new(r.center().x, center.y), Vec2::new(width - 48., 38.));
                let button = ui.interact(row, id.with(index), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                let active = *selected == index;
                let color = palette_color(if active { "windowBgActive" } else { "windowSubTextFg" });
                if button.hovered() {
                    ui.painter().circle_filled(center, 17., palette_color("windowBgOver"));
                }
                ui.painter().circle_stroke(center, 9., egui::Stroke::new(2., color));
                if active {
                    ui.painter().circle_filled(center, 5., color);
                }
                paint_left_elided(ui, row, option, FontId::proportional(14.),
                    palette_color("windowFg"), center.x + 23., row.right());
                button.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, active, *option));
                if !active && button.clicked() {
                    selection = Some(index);
                }
            }
            let ok = Rect::from_center_size(r.right_bottom() - Vec2::new(35., 27.), Vec2::new(48., 36.));
            let button = ui.interact(ok, id.with("ok"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            if button.hovered() {
                ui.painter().rect_filled(ok, 5., palette_color("windowBgOver"));
            }
            ui.painter().text(ok.center(), Align2::CENTER_CENTER, "OK", semibold(14.), palette_color("windowActiveTextFg"));
            button.clicked()
        });
    if modal.inner || modal.should_close() || selection.is_some() {
        *open = false;
    }
    if let Some(index) = selection {
        *selected = index;
    }
    selection.is_some()
}

fn edit_text_row(
    ui: &mut egui::Ui,
    id: &str,
    title: &str,
    default: &str,
    value: &mut String,
) -> bool {
    let id = egui::Id::unique(id);
    let mut draft = ui
        .ctx()
        .data(|data| data.get_temp::<Option<String>>(id))
        .unwrap_or(None);
    if no_icon_settings_row(ui, title, Some(value.as_str()), true).clicked() {
        draft = Some(value.clone());
    }
    let mut changed = false;
    if let Some(mut current) = draft {
        let mut open = true;
        let mut save = false;
        let mut close = false;
        egui::Window::new(title)
            .id(id)
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ui.ctx(), |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut current)
                        .hint_text(title)
                        .desired_width(280.0),
                );
                ui.horizontal(|ui| {
                    if ui.button("Сбросить").clicked() {
                        current = default.to_owned();
                    }
                    if ui.button("Сохранить").clicked() {
                        save = true;
                    }
                    if ui.button("Отмена").clicked() {
                        close = true;
                    }
                });
            });
        if save {
            *value = current;
            changed = true;
            draft = None;
        } else if open && !close {
            draft = Some(current);
        } else {
            draft = None;
        }
    }
    ui.ctx().data_mut(|data| data.insert_temp(id, draft));
    changed
}

struct SliderLayout {
    left: f32,
    top: f32,
    bottom: f32,
}

fn slider_row(
    ui: &mut egui::Ui,
    id: &str,
    value: &mut u16,
    range: RangeInclusive<u16>,
    layout: SliderLayout,
    show_value: bool,
) -> bool {
    let SliderLayout { left, top, bottom } = layout;
    let palette = SemanticPalette::current();
    let row_height = top + 15.0 + bottom;
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), row_height), Sense::hover());
    let value_text = show_value.then(|| {
        if id == "wide-message-multiplier" {
            format!("{:.2}", 1.0 + f64::from(*value) * 0.05)
        } else {
            value.to_string()
        }
    });
    let value_width = value_text.as_ref().map_or(0.0, |value| {
        ui.painter()
            .layout_no_wrap(
                value.clone(),
                FontId::proportional(13.0),
                palette.window_active_text_fg,
            )
            .rect
            .width()
    });
    let slider_left = rect.left() + left;
    let slider_right = (rect.right() - 22.0 - value_width).max(slider_left + 15.0);
    let slider_rect = Rect::from_min_max(
        Pos2::new(slider_left, rect.top() + top),
        Pos2::new(slider_right, rect.top() + top + 15.0),
    );
    let changed = ui
        .scope_builder(
            egui::UiBuilder::new()
                .max_rect(slider_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                crate::ui::controls::settings_slider(
                    ui,
                    ui.scope_id().with(("settings-slider", id)),
                    value,
                    range,
                    true,
                )
            },
        )
        .inner
        .changed();
    if let Some(value_text) = value_text {
        ui.painter().text(
            Pos2::new(rect.right() - 22.0, slider_rect.center().y),
            Align2::RIGHT_CENTER,
            value_text,
            FontId::proportional(13.0),
            palette.window_active_text_fg,
        );
    }
    changed
}

fn centered(ui: &mut egui::Ui, inset: f32, value: &str, font: FontId, color: egui::Color32) {
    let width = ui.available_width();
    let mut job = egui::text::LayoutJob::simple(
        value.to_owned(),
        font,
        color,
        (width - inset * 2.0).max(1.0),
    );
    job.halign = egui::Align::Center;
    let galley = ui.painter().layout_job(job);
    let (row, _) = ui.allocate_exact_size(Vec2::new(width, galley.size().y), Sense::hover());
    ui.painter().galley(row.center_top(), galley, color);
}

fn text(
    ui: &egui::Ui,
    x: f32,
    y: f32,
    value: &str,
    font: FontId,
    color: egui::Color32,
    available: f32,
) -> f32 {
    let (value, width) = elided_text(ui, value, font.clone(), color, available);
    ui.painter()
        .text(Pos2::new(x, y), Align2::LEFT_TOP, value, font, color);
    width
}

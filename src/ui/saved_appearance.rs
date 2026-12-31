use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, TextureHandle, Vec2};
use std::collections::{HashMap, HashSet};

use super::{
    appearance, assets, history_menu,
    theme::{self, color, semibold},
    wallpapers,
};
use crate::{
    app::RAyugramApp,
    model::{Chat, ChatKind},
    telegram::{
        Command,
        history_menu::Request,
        wallpapers::{
            ChatAppearance, ChatAppearancePeer, ChatSelection, ChatTheme, ContentProtection,
        },
    },
};

#[derive(Default)]
pub(crate) struct State {
    open: Option<i64>,
    peer: Option<i64>,
    peers: HashMap<i64, ChatAppearancePeer>,
    dirty: HashSet<i64>,
    selected_chat: Option<i64>,
    dark: bool,
    catalog: bool,
    themes: Vec<ChatTheme>,
    pending_thumbs: HashSet<i64>,
    thumbnails: HashMap<i64, Option<TextureHandle>>,
    selected: Option<String>,
    chosen: Option<String>,
    wallpaper_texture: Option<TextureHandle>,
    pub(super) rotation: super::wallpapers::rotation::Rotation,
    custom_document: bool,
    suppress_custom: bool,
    wallpaper: Option<i64>,
    error: Option<(i64, String)>,
}

impl State {
    pub fn receive(
        &mut self,
        ctx: &egui::Context,
        peer: i64,
        data: ChatAppearance,
        catalog: bool,
        applied: bool,
        dark: bool,
        selected: bool,
    ) {
        self.peers.insert(peer, data.peer);
        if applied && self.open == Some(peer) {
            self.open = None;
        }
        if !selected {
            return;
        }
        self.peer = Some(peer);
        self.dark = dark;
        self.catalog = catalog;
        self.chosen = data.selected.clone();
        self.selected = data.selected;
        self.wallpaper = data.wallpaper;
        self.custom_document = data.custom_document;
        self.suppress_custom = data.suppress_custom;
        self.rotation = super::wallpapers::rotation::Rotation::new(data.image.as_ref().and_then(|d|d.gradient.clone()));
        self.wallpaper_texture = data.image.map(|image| {
            assets::wallpaper_texture(
                ctx,
                "peer-chat-background",
                &image.bitmap,
                egui::TextureOptions::LINEAR,
            )
        });
        self.themes = data.themes;
        self.error = None;
    }

    pub fn peer(&self, chat: i64) -> Option<ChatAppearancePeer> {
        self.peers.get(&chat).copied()
    }

    pub fn is_open(&self, chat: i64) -> bool {
        self.open == Some(chat)
    }

    pub fn update_protection(&mut self, chat: i64, protection: ContentProtection) {
        if let Some(peer) = self.peers.get_mut(&chat) {
            peer.protection = protection;
        }
    }

    pub fn invalidate(&mut self, chat: i64, selected: bool) {
        if selected || self.peers.contains_key(&chat) {
            self.dirty.insert(chat);
        }
        if self.error.as_ref().is_some_and(|(id, _)| *id == chat) {
            self.error = None;
        }
    }

    pub fn set_error(&mut self, chat: i64, error: String) {
        self.error = Some((chat, error));
    }

    pub fn wallpaper(&self, chat: i64) -> Option<i64> {
        (self.peer == Some(chat))
            .then_some(self.wallpaper)
            .flatten()
    }

    pub fn thumbnail(
        &mut self,
        ctx: &egui::Context,
        id: i64,
        bitmap: Option<std::sync::Arc<image::RgbaImage>>,
    ) {
        if self.pending_thumbs.remove(&id) {
            self.thumbnails.insert(
                id,
                bitmap.map(|image| {
                    assets::wallpaper_texture(
                        ctx,
                        "saved-theme-preview",
                        &image,
                        egui::TextureOptions::LINEAR,
                    )
                }),
            );
        }
    }
}

fn dark() -> bool {
    matches!(
        theme::Embedded::current(),
        theme::Embedded::Night | theme::Embedded::NightGreen
    )
}

pub(super) fn toggle(app: &mut RAyugramApp, chat: i64) {
    let state = &mut app.history_menu.appearance;
    if state.open == Some(chat) {
        state.open = None;
    } else {
        state.open = Some(chat);
        state.chosen = if state.peer == Some(chat) {
            state.selected.clone()
        } else {
            None
        };
        state.error = None;
    }
}

pub(super) fn apply(app: &mut RAyugramApp, chat: i64, selection: ChatSelection) {
    history_menu::send(
        app,
        chat,
        Request::SetChatAppearance {
            dark: dark(),
            selection,
            suppress_custom: app.ayu.disable_custom_backgrounds,
        },
    );
}

pub(super) fn paint_background(ui:&egui::Ui, app:&RAyugramApp, chat:i64, texture:&TextureHandle) {
    let state=&app.history_menu.appearance;
    if state.open==Some(chat) && state.chosen!=state.selected {
        super::appearance::paint_wallpaper(ui,&Default::default(),texture,ui.clip_rect(),0.);
    } else {
        state.rotation.paint(ui,texture,&Default::default());
    }
}

pub(super) fn background(app: &RAyugramApp, chat: i64) -> Option<&TextureHandle> {
    let state = &app.history_menu.appearance;
    if state.peer != Some(chat) {
        return None;
    }
    if state.open == Some(chat) && state.chosen != state.selected {
        return state
            .themes
            .iter()
            .find(|theme| Some(&theme.emoji) == state.chosen.as_ref())
            .and_then(|theme| theme.paper.as_ref())
            .and_then(|paper| state.thumbnails.get(&paper.id))
            .and_then(Option::as_ref);
    }
    if state.custom_document && app.ayu.disable_custom_backgrounds != state.suppress_custom {
        return None;
    }
    state.wallpaper_texture.as_ref()
}

pub(super) fn sent_color(app: &RAyugramApp, chat: i64) -> Option<Color32> {
    let state = &app.history_menu.appearance;
    if state.peer != Some(chat) {
        return None;
    }
    let selected = if state.open == Some(chat) {
        &state.chosen
    } else {
        &state.selected
    };
    let theme = state
        .themes
        .iter()
        .find(|theme| Some(&theme.emoji) == selected.as_ref())?;
    theme.sent.first().map(|color| rgb_color(*color))
}

pub(super) fn bar(ui: &mut egui::Ui, app: &mut RAyugramApp, dialog: &Chat) -> bool {
    let chat = dialog.id;
    let state = &mut app.history_menu.appearance;
    if state.selected_chat != Some(chat) {
        state.selected_chat = Some(chat);
        if state.open != Some(chat) {
            state.open = None;
        }
        if state.error.as_ref().is_some_and(|(id, _)| *id != chat) {
            state.error = None;
        }
    }
    if !matches!(dialog.kind, ChatKind::Saved | ChatKind::Private)
        || matches!(chat, 489000 | 1271266957)
    {
        return false;
    }
    let state = &app.history_menu.appearance;
    let open = state.open == Some(chat);
    let pending = history_menu::appearance_pending(app);
    let connected = app.worker.is_some();
    let current_dark = dark();
    let matching = state.peer == Some(chat) && state.dark == current_dark
        && (!state.custom_document || state.suppress_custom == app.ayu.disable_custom_backgrounds);
    let failed = state.error.as_ref().is_some_and(|(id, _)| *id == chat);
    if connected
        && !pending
        && !failed
        && (state.dirty.contains(&chat)
            || state
                .peer(chat)
                .is_none_or(|peer| peer.has_appearance && !matching)
            || (open && (!matching || !state.catalog)))
    {
        app.history_menu.appearance.dirty.remove(&chat);
        history_menu::send(
            app,
            chat,
            Request::ChatAppearance {
                dark: current_dark,
                catalog: open,
                suppress_custom: app.ayu.disable_custom_backgrounds,
            },
        );
    }
    if !open {
        return false;
    }
    let builtin = app.assets.background.clone();
    let mut commands = Vec::new();
    let mut choose = false;
    let mut apply_theme = false;
    let mut retry = false;
    let state = &mut app.history_menu.appearance;
    egui::Panel::bottom(("saved-chat-theme", chat))
        .exact_size(212.)
        .frame(egui::Frame::new().fill(color("windowBg")))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let (heading, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 50.), Sense::hover());
            ui.painter().text(
                heading.left_center() + Vec2::new(22., 0.),
                Align2::LEFT_CENTER,
                "Выбрать тему",
                semibold(16.),
                color("boxTitleFg"),
            );
            let close = Rect::from_center_size(
                heading.right_center() - Vec2::new(24., 0.),
                Vec2::splat(40.),
            );
            let response = ui.interact(close, ui.scope_id().with("theme-close"), Sense::click());
            ui.painter().text(
                close.center(),
                Align2::CENTER_CENTER,
                "×",
                FontId::proportional(22.),
                color(if response.hovered() {
                    "boxTitleCloseFgOver"
                } else {
                    "boxTitleCloseFg"
                }),
            );
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                state.open = None;
            }
            ui.horizontal(|ui| {
                ui.add_space(12.);
                egui::ScrollArea::horizontal()
                    .id_salt("saved-chat-themes")
                    .auto_shrink([false, true])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 10.;
                        ui.horizontal(|ui| {
                            if card(ui, None, state.chosen.is_none(), Some(&builtin)) {
                                state.chosen = None;
                            }
                            for theme in state.themes.iter().filter(|_| state.peer == Some(chat)) {
                                let tex = theme
                                    .paper
                                    .as_ref()
                                    .and_then(|paper| state.thumbnails.get(&paper.id))
                                    .and_then(Option::as_ref);
                                let (shown, clicked) = theme_card(
                                    ui,
                                    theme,
                                    state.chosen.as_ref() == Some(&theme.emoji),
                                    tex,
                                );
                                if clicked {
                                    state.chosen = Some(theme.emoji.clone());
                                }
                                if shown
                                    && connected
                                    && let Some(paper) = &theme.paper
                                    && state.pending_thumbs.len() < 6
                                    && !state.thumbnails.contains_key(&paper.id)
                                    && state.pending_thumbs.insert(paper.id)
                                {
                                    commands.push(Command::WallpaperImage(paper.clone(), true, 0));
                                }
                            }
                            if pending && (!matching || !state.catalog) {
                                ui.spinner();
                            }
                        });
                    });
            });
            let footer = ui.available_rect_before_wrap();
            ui.allocate_rect(footer, Sense::hover());
            let changed = state.peer == Some(chat) && state.chosen != state.selected;
            let label = if changed {
                "Применить"
            } else {
                "Изменить обои"
            };
            let text =
                ui.painter()
                    .layout_no_wrap(label.into(), semibold(13.), color("lightButtonFg"));
            let button =
                Rect::from_center_size(footer.center(), Vec2::new(text.size().x + 30., 34.));
            let enabled = connected && !pending && matching && state.catalog;
            let response = ui.interact(
                button,
                ui.scope_id().with("theme-apply"),
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            if enabled && response.hovered() {
                ui.painter()
                    .rect_filled(button, 4., color("lightButtonBgOver"));
            }
            ui.painter().galley(
                button.center() - text.size() * 0.5,
                text,
                color("lightButtonFg"),
            );
            if enabled
                && response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
            {
                apply_theme = changed;
                choose = !changed;
            }
            if connected && !pending && failed {
                let rect = Rect::from_center_size(
                    egui::pos2(footer.left() + 62., footer.center().y),
                    Vec2::new(110., 32.),
                );
                if ui
                    .put(rect, egui::Button::new("Повторить").frame(false))
                    .clicked()
                {
                    retry = true;
                }
            }
        });
    let chosen = state.chosen.clone();
    for command in commands {
        app.send(command);
    }
    if apply_theme {
        apply(app, chat, ChatSelection::Theme(chosen));
    } else if retry {
        app.history_menu.appearance.error = None;
        history_menu::send(
            app,
            chat,
            Request::ChatAppearance {
                dark: dark(),
                catalog: true,
                suppress_custom: app.ayu.disable_custom_backgrounds,
            },
        );
    }
    if choose {
        wallpapers::open_peer(app, chat);
    }
    true
}

fn theme_card(
    ui: &mut egui::Ui,
    theme: &ChatTheme,
    active: bool,
    texture: Option<&TextureHandle>,
) -> (bool, bool) {
    let visible = ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, Vec2::new(80., 108.)));
    (visible, card(ui, Some(theme), active, texture))
}

fn card(
    ui: &mut egui::Ui,
    theme: Option<&ChatTheme>,
    active: bool,
    texture: Option<&TextureHandle>,
) -> bool {
    let (cell, response) = ui.allocate_exact_size(Vec2::new(80., 108.), Sense::click());
    if ui.is_rect_visible(cell) {
        ui.painter().rect_filled(cell, 5., color("windowBgOver"));
        if let Some(theme) = theme {
            if let Some(texture) = texture {
                appearance::paint_wallpaper(ui, &Default::default(), texture, cell, 5.);
            }
            let sent = theme
                .sent
                .first()
                .map_or(color("msgOutBg"), |rgb| rgb_color(*rgb));
            for (x, y, fg) in [(26., 12., sent), (6., 40., color("msgInBg"))] {
                ui.painter().rect_filled(
                    Rect::from_min_size(cell.min + Vec2::new(x, y), Vec2::new(48., 22.)),
                    11.,
                    fg,
                );
            }
            ui.painter().text(
                cell.center_bottom() - Vec2::new(0., 25.),
                Align2::CENTER_CENTER,
                &theme.emoji,
                FontId::proportional(24.),
                Color32::WHITE,
            );
        } else {
            ui.painter().text(
                cell.center() - Vec2::new(0., 20.),
                Align2::CENTER_CENTER,
                "Без\nтемы",
                FontId::proportional(13.),
                color("windowSubTextFg"),
            );
            let p = cell.center_bottom() - Vec2::new(0., 25.);
            let stroke = egui::Stroke::new(5., Color32::from_rgb(0xf4, 0x44, 0x44));
            ui.painter()
                .line_segment([p + Vec2::new(-9., -9.), p + Vec2::new(9., 9.)], stroke);
            ui.painter()
                .line_segment([p + Vec2::new(-9., 9.), p + Vec2::new(9., -9.)], stroke);
        }
        if active || response.hovered() {
            ui.painter().rect_stroke(
                cell.expand(3.),
                7.,
                egui::Stroke::new(
                    2.,
                    color(if active {
                        "windowBgActive"
                    } else {
                        "windowSubTextFg"
                    }),
                ),
                egui::StrokeKind::Inside,
            );
        }
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn rgb_color(rgb: i32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

#[test]
fn custom_background_switch_keeps_pattern_and_other_chat_isolated() {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let state = &mut app.history_menu.appearance;
    state.peer = Some(17);
    state.wallpaper_texture = Some(ctx.load_texture("test-paper",
        egui::ColorImage::filled([2,2],egui::Color32::WHITE), egui::TextureOptions::LINEAR));
    app.ayu.disable_custom_backgrounds = true;
    assert!(background(&app, 17).is_some());
    assert!(background(&app, 18).is_none());
    app.history_menu.appearance.custom_document = true;
    assert!(background(&app, 17).is_none());
    app.ayu.disable_custom_backgrounds = false;
    assert!(background(&app, 17).is_some());
    app.history_menu.appearance.suppress_custom = true;
    assert!(background(&app, 17).is_none());
    app.ayu.disable_custom_backgrounds = true;
    assert!(background(&app, 17).is_some());
}

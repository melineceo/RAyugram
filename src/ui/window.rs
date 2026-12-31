//! Window-level metrics from `window/window.style`.
#![allow(dead_code)]

use eframe::egui::{self, Rect};

/// `windowMinWidth`
pub const WINDOW_MIN_WIDTH: f32 = 380.0;
/// `windowMinHeight`
pub const WINDOW_MIN_HEIGHT: f32 = 480.0;
/// The custom Windows caption consumes client-area height.
#[cfg(target_os = "windows")]
pub const CAPTION_HEIGHT: f32 = 24.0;
#[cfg(not(target_os = "windows"))]
pub const CAPTION_HEIGHT: f32 = 0.0;
/// `windowDefaultWidth`
pub const WINDOW_DEFAULT_WIDTH: f32 = 800.0;
/// `windowDefaultHeight`
pub const WINDOW_DEFAULT_HEIGHT: f32 = 600.0;
/// `windowBigDefaultWidth`
pub const WINDOW_BIG_DEFAULT_WIDTH: f32 = 1024.0;
/// `windowBigDefaultHeight`
pub const WINDOW_BIG_DEFAULT_HEIGHT: f32 = 768.0;
/// `columnMinimalWidthLeft`
pub const COLUMN_MIN_WIDTH_LEFT: f32 = 260.0;
/// `columnMaximalWidthLeft`
pub const COLUMN_MAX_WIDTH_LEFT: f32 = 540.0;
/// `columnMinimalWidthMain`
pub const COLUMN_MIN_WIDTH_MAIN: f32 = 380.0;
/// `columnMinimalWidthThird`; the default third-column preference is clamped to this width.
pub const COLUMN_MIN_WIDTH_THIRD: f32 = 292.0;
/// `adaptiveChatWideWidth`
pub const ADAPTIVE_CHAT_WIDE_WIDTH: f32 = 880.0;
/// `windowFiltersWidth` (filters side bar)
pub const WINDOW_FILTERS_WIDTH: f32 = 72.0;

/// SessionController::computeColumnLayout uses the width remaining after the folder rail.
pub(crate) fn one_column(body_width: f32) -> bool {
    body_width < COLUMN_MIN_WIDTH_LEFT + COLUMN_MIN_WIDTH_MAIN
}

/// Modal centers are relative to the client area below the custom caption.
pub(crate) fn dialog_offset(ctx: &egui::Context) -> egui::Vec2 {
    let key = caption_key(ctx);
    let height = ctx.data(|data| {
        if data.get_temp::<usize>(key).is_some() {
            data.get_temp::<f32>(key.with("height")).unwrap_or(CAPTION_HEIGHT)
        } else {
            0.
        }
    });
    egui::vec2(0., height / 2.)
}

fn caption_key(ctx:&egui::Context) -> egui::Id {
    let id=egui::Id::unique("windows-caption-hwnd");
    if ctx.viewport_id()==egui::ViewportId::ROOT { id } else {id.with(ctx.viewport_id())}
}

#[cfg(windows)]
pub(super) fn work_area(ctx: &egui::Context) -> Option<Rect> {
    let key = caption_key(ctx);
    let handle = ctx.data(|d| d.get_temp::<usize>(key))?;
    super::media_view::work_area(handle as isize, ctx.pixels_per_point())
}

pub(crate) fn body_rect(ui: &egui::Ui) -> Rect {
    ui.max_rect()
}

#[cfg(target_os = "windows")]
mod windows;
#[cfg(windows)]
pub(crate) mod capture;
pub(crate) mod third;
pub(in crate::ui) mod context;

#[cfg(target_os = "windows")]
pub(crate) use windows::{child_height_adjustment, monitor_index, show_caption, show_chat_caption, thread_window, thread_window_except};


pub(crate) fn story_viewport(
    root: &mut egui::Ui,
    app: &mut crate::app::RAyugramApp,
    _frame: &eframe::Frame,
) {
    use super::stories;
    if !stories::is_open(app) {
        return;
    }
    let ctx = root.ctx().clone();
    if !stories::showing_media(app) {
        stories::show(root,app);
        return;
    }
    #[cfg(windows)]
    if !ctx.embed_viewports() {
        use super::media_view::{self,window::State};
        let parent = media_view::parent_window(_frame);
        let mut window = app.story_view.window.take().unwrap_or_else(|| State::new(app.settings.media_view_window));
        let builder=window.builder(&ctx, parent);
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("story-media-view"),
            builder,
            |ui,class| {
                if ui.input(|input|input.viewport().close_requested()) {
                    stories::close(app);
                    return;
                }
                let native=class!=egui::ViewportClass::EmbeddedWindow;
                app.story_view.owner=if native { window.handle(ui) } else { parent };
                stories::show(ui,app);
                if native && window.chrome(ui,ui.ctx().content_rect()) {
                    stories::close(app);
                }
                super::chats::show_status_notice(ui,app);
            },
        );
        if window.preferences!=app.settings.media_view_window {
            app.settings.media_view_window=window.preferences;
            app.settings_save_after=Some(std::time::Instant::now()+std::time::Duration::from_millis(500));
        }
        if stories::is_open(app){
            app.story_view.window=Some(window);
        } else {
            ctx.request_repaint();
        }
        return;
    }
    let rect=ctx.content_rect();
    egui::Area::new(egui::Id::unique("story-overlay"))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .movable(false)
        .show(&ctx, |ui| {
            ui.set_min_size(rect.size());
            stories::show(ui,app);
            super::chats::show_status_notice(ui,app);
        });
}

/// lib_ui PopupMenu::focusOutEvent checks the entire popup chain. On Windows
/// winit can report the owner's loss one frame before the child gains focus.
/// Keep the transition local to this menu, not to the application as a whole.
#[derive(Default, Clone, Copy, Debug)]
pub(super) struct MenuFocus(Option<f64>);

impl MenuFocus {
    pub(super) fn left_chain(&mut self, owner: &egui::Ui, inside: bool) -> bool {
        let lost = self.expired(inside, owner.input(|i| i.time));
        if self.0.is_some() && !lost {
            owner.ctx().request_repaint_after(std::time::Duration::from_millis(30));
        }
        lost
    }

    fn expired(&mut self, inside: bool, now: f64) -> bool {
        if inside {
            self.0 = None;
            return false;
        }
        now - *self.0.get_or_insert(now) >= 0.15
    }
}

#[test]
fn focus_transfer_to_format_menu_does_not_close_it() {
    let mut chain = MenuFocus::default();
    assert!(!chain.expired(false, 0.2));
    assert!(!chain.expired(true, 0.25));
    assert!(!chain.expired(false, 0.6));
    assert!(chain.expired(false, 0.8));
    assert!(!chain.expired(true, 0.9));
}

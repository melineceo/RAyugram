//! ChatTheme::rotateComplexGradientBackground. Work off the UI thread and
//! retain just the current texture and one target for a 200 ms transition.
use super::*;
use crate::ui::{appearance::AppearanceState, power, saved_appearance};
use render::Gradient;
use std::time::{Duration, Instant};

const FADE: Duration = Duration::from_millis(200);

#[derive(Default)]
pub(crate) struct Rotation {
    pub(super) gradient: Option<Arc<Gradient>>,
    step: u8,
    current: Option<TextureHandle>,
    target: Option<(TextureHandle, Instant)>,
    pending: Option<mpsc::Receiver<Option<RgbaImage>>>,
}

impl Rotation {
    pub(crate) fn new(gradient: Option<Arc<Gradient>>) -> Self {
        Self {
            gradient,
            ..Default::default()
        }
    }
    fn rotate(&mut self, ctx: &egui::Context) {
        let Some(gradient) = self.gradient.as_ref() else {
            return;
        };
        if self.pending.is_some() || self.target.is_some() || !power::effective(ctx).chat_background
        {
            return;
        }
        let step = (self.step + 1) % 16;
        let (tx, rx) = mpsc::sync_channel(1);
        let gradient = gradient.clone();
        let wake = ctx.clone();
        if std::thread::Builder::new()
            .name("chat-gradient".into())
            .spawn(move || {
                let result = gradient.phase(step).ok();
                if tx.send(result).is_ok() {
                    wake.request_repaint()
                }
            })
            .is_ok()
        {
            self.pending = Some(rx);
        }
    }
    fn tick(&mut self, ctx: &egui::Context, prefs: power::Preferences) {
        if !prefs.chat_background {
            self.pending = None;
            self.target = None;
            return;
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(Some(image)) => {
                    self.target = Some((texture(ctx, &image, false), Instant::now()));
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Empty) => return,
                _ => self.pending = None,
            }
        }
        if let Some((_, at)) = &self.target {
            if at.elapsed() >= FADE || !prefs.interface {
                self.current = self.target.take().map(|(texture, _)| texture);
                self.step = (self.step + 1) % 16;
            } else {
                ctx.request_repaint();
            }
        }
    }
    pub(in crate::ui) fn paint(
        &self,
        ui: &egui::Ui,
        base: &TextureHandle,
        state: &AppearanceState,
    ) {
        let rect = ui.clip_rect();
        crate::ui::appearance::paint_wallpaper(
            ui,
            state,
            self.current.as_ref().unwrap_or(base),
            rect,
            0.,
        );
        if let Some((image, at)) = &self.target {
            let opacity = (at.elapsed().as_secs_f32() / FADE.as_secs_f32()).min(1.);
            crate::ui::appearance::paint_wallpaper_layer(ui, state, image, rect, 0., opacity);
        }
    }
}

pub(crate) fn tick(app: &mut RAyugramApp, ctx: &egui::Context) {
    let prefs = power::effective(ctx);
    app.wallpapers.rotation.tick(ctx, prefs);
    app.history_menu.appearance.rotation.tick(ctx, prefs);
}

pub(crate) fn sent(app: &mut RAyugramApp, chat: i64) {
    if app.selected_chat != Some(chat) || app.extras.rendering_shot {
        return;
    }
    if saved_appearance::background(app, chat).is_some() {
        app.history_menu.appearance.rotation.rotate(&app.context);
    } else if app.appearance.wallpaper_enabled && app.appearance.wallpaper_opacity_percent > 0 {
        app.wallpapers.rotation.rotate(&app.context);
    }
}

pub(super) fn restore(paths: &AppPaths, key: i64) -> Option<Arc<Gradient>> {
    use std::io::Read;
    let mut data = Vec::new();
    std::fs::File::open(file_path(paths, key).with_extension("gradient"))
        .ok()?
        .take(32 * 1024 * 1024 + 97)
        .read_to_end(&mut data)
        .ok()?;
    Gradient::decode(&data).map(Arc::new)
}

#[test]
fn rotation_is_independent_of_interface_fade_and_ignores_static_wallpapers() {
    let ctx = egui::Context::default();
    let mut power = power::State::default();
    let disabled = power::Preferences {
        automatic: false,
        chat_background: false,
        ..Default::default()
    };
    power.sync(&ctx, disabled);
    let mut state = Rotation::new(Gradient::decode(b"[[1,2,3],25]\n").map(Arc::new));
    state.rotate(&ctx);
    assert!(state.pending.is_none());
    let manual = power::Preferences {
        chat_background: true,
        interface: false,
        ..disabled
    };
    power.sync(&ctx, manual);
    let mut flat = Rotation::default();
    flat.rotate(&ctx);
    assert!(flat.pending.is_none());
    let (tx, rx) = mpsc::channel();
    state.pending = Some(rx);
    tx.send(Some(RgbaImage::new(1, 1))).unwrap();
    state.tick(&ctx, manual);
    assert_eq!(state.step, 1);
    assert!(state.current.is_some() && state.target.is_none());
    state.target = Some((state.current.clone().unwrap(), Instant::now()));
    state.tick(&ctx, disabled);
    assert!(state.target.is_none());
    assert_eq!(state.step, 1);
}

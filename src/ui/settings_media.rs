use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, FontId, Pos2, Rect, Sense, Vec2};
use serde::{Deserialize, Serialize};

use super::{
    appearance::{
        divider_text, no_icon_settings_row, paint_left_elided, section_divider, subsection_title,
        toggle_row,
    },
    settings_devices,
    theme::{color, semibold},
};
use crate::{
    app::RAyugramApp,
    media::voice::{self, AudioDevice, InputMeter},
    telegram::settings_devices::Action,
};

const DEFAULT_DEVICE: &str = "По умолчанию";
const INPUT_DEVICE: &str = "Устройство записи";
const OUTPUT_DEVICE: &str = "Устройство воспроизведения";
const METER_UPDATE_INTERVAL: Duration = Duration::from_millis(100);
const METER_ANIMATION_DURATION: Duration = Duration::from_millis(200);

#[derive(Clone, Default, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Preferences {
    pub input: Option<AudioDevice>,
    pub output: Option<AudioDevice>,
    pub camera: Option<String>,
    pub calls: Option<CallDevices>,
    pub noise_suppression: bool,
    pub push_to_talk: PushToTalk,
    pub call_window: Option<[f32;4]>,
    pub group_call_window: Option<[f32;4]>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct PushToTalk {
    pub enabled: bool,
    pub combination: Option<(u16, u8, String)>,
    pub delay_ms: u16,
}

impl Default for PushToTalk {
    fn default() -> Self {
        Self { enabled: false, combination: None, delay_ms: 20 }
    }
}

/// Absent overrides follow the normal devices. For old saved preferences
/// both inner None values explicitly use the system defaults.
#[derive(Clone, Default, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct CallDevices {
    pub input: Option<AudioDevice>,
    pub output: Option<AudioDevice>,
    follow_input: bool,
    follow_output: bool,
}

impl Preferences {
    pub fn call_devices(&self) -> CallDevices {
        let mut devices = self.calls.clone().unwrap_or_default();
        if self.calls.is_none() || devices.follow_input {
            devices.input = self.input.clone();
        }
        if self.calls.is_none() || devices.follow_output {
            devices.output = self.output.clone();
        }
        devices.follow_input = false;
        devices.follow_output = false;
        devices
    }

    // ChooseCaptureDeviceBox/ChoosePlaybackDeviceBox pass kDefaultDeviceId.
    // The small in-call menu passes an empty id, restoring that side's fallback.
    pub(super) fn set_call_device(&mut self, input: bool, device: Option<AudioDevice>, fallback: bool) {
        let follow = fallback && device.is_none();
        let devices = self.calls.get_or_insert_with(|| CallDevices {
            follow_input: true, follow_output: true, ..Default::default()
        });
        if input {
            devices.input = device;
            devices.follow_input = follow;
        } else {
            devices.output = device;
            devices.follow_output = follow;
        }
        if devices.follow_input && devices.follow_output { self.calls = None; }
    }

    fn use_shared_devices(&mut self, shared: bool) {
        self.calls = (!shared).then(|| self.call_devices());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum DeviceKind {
    Playback,
    Microphone,
    CallPlayback,
    CallMicrophone,
    #[cfg(windows)]
    Camera,
}

impl DeviceKind {
    fn row(self) -> &'static str {
        match self {
            Self::Playback | Self::CallPlayback => OUTPUT_DEVICE,
            Self::Microphone => INPUT_DEVICE,
            Self::CallMicrophone => "Микрофон",
            #[cfg(windows)]
            Self::Camera => INPUT_DEVICE,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::CallMicrophone => INPUT_DEVICE,
            #[cfg(windows)]
            Self::Camera => "Камера",
            _ => self.row(),
        }
    }
}

#[derive(Default)]
pub struct State {
    pub(super) standalone: bool,
    loaded: bool,
    chooser: Option<DeviceKind>,
    input: AudioDevices,
    output: AudioDevices,
    meter: MeterState,
    calls_account: Option<(i64, u64)>,
    #[cfg(windows)]
    camera: CameraState,
    #[cfg(windows)]
    system_error: Option<String>,
}

#[derive(Default)]
struct AudioDevices {
    devices: Vec<AudioDevice>,
    error: Option<String>,
}

impl AudioDevices {
    fn refresh(&mut self, input: bool) {
        match voice::devices(input) {
            Ok(devices) => {
                self.devices = devices;
                self.error = None;
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }
}

#[derive(Default)]
pub(super) struct MeterState {
    capture: Option<InputMeter>,
    error: Option<String>,
    sample_time: Option<Instant>,
    from: f32,
    to: f32,
}

impl MeterState {
    pub(super) fn start(&mut self, selected: Option<&AudioDevice>) {
        *self = Self::default();
        match InputMeter::start(selected) {
            Ok(capture) => {
                self.capture = Some(capture);
                self.sample_time = Some(Instant::now());
            }
            Err(error) => self.error = Some(format!("Не удалось проверить микрофон. {error:#}")),
        }
    }

    pub(super) fn level(&mut self, ctx: &egui::Context) -> f32 {
        let Some(capture) = &self.capture else {
            return 0.;
        };
        if capture.failed() {
            *self = Self {
                error: Some("Не удалось получить звук с микрофона".into()),
                ..Self::default()
            };
            return 0.;
        }
        let now = Instant::now();
        let elapsed = now - self.sample_time.unwrap_or(now);
        let blend = (elapsed.as_secs_f32() / METER_ANIMATION_DURATION.as_secs_f32()).min(1.);
        let level = egui::lerp(self.from..=self.to, blend);
        let next_sample = if elapsed >= METER_UPDATE_INTERVAL {
            self.from = level;
            self.to = capture.take_level();
            self.sample_time = Some(now);
            METER_UPDATE_INTERVAL
        } else {
            METER_UPDATE_INTERVAL - elapsed
        };
        let next_paint = if (self.to - level).abs() > 1. / 44. {
            next_sample.min(Duration::from_millis(16))
        } else {
            next_sample
        };
        ctx.request_repaint_after(next_paint);
        level
    }
}

#[cfg(windows)]
#[derive(Default)]
struct CameraState {
    sources: Vec<crate::media::camera::Camera>,
    searching: Option<std::sync::mpsc::Receiver<Result<Vec<crate::media::camera::Camera>, String>>>,
    requested: bool,
    preview: Option<crate::media::camera::Preview>,
    texture: Option<egui::TextureHandle>,
    frame: Option<std::sync::Arc<egui::ColorImage>>,
    error: Option<String>,
}

impl State {
    fn refresh(&mut self, ctx: &egui::Context) {
        self.loaded = true;
        self.input.refresh(true);
        self.output.refresh(false);
        #[cfg(windows)]
        self.camera.refresh(ctx);
        #[cfg(not(windows))]
        let _ = ctx;
    }

    pub(crate) fn leave(&mut self) {
        if self.loaded {
            *self = Self::default();
        }
    }

    pub(crate) fn stop_tests(&mut self) {
        self.meter = MeterState::default();
        #[cfg(windows)]
        if self.camera.requested || !self.camera.sources.is_empty() {
            self.camera.error = None;
            self.camera.requested = false;
            self.camera.clear_preview();
        }
    }
}

pub(super) fn show(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    // Settings::Calls starts a local meter and mirrored preview on entry.
    let testing = app.show_settings && app.settings_page == super::SettingsPage::AudioVideo
        && !app.calls.active() && !app.settings_search_active
        && ui.input(|i| i.focused && i.viewport().minimized != Some(true));
    let state = &mut app.media_settings;
    if !state.loaded {
        state.refresh(ui.ctx());
    }

    ui.add_space(6.);
    subsection_title(ui, "Колонки и наушники");
    let output_changed = audio_choice(
        ui,
        DeviceKind::Playback,
        &mut state.chooser,
        &mut state.output,
        &mut app.settings.audio.output,
    );

    section_divider(ui);
    if !testing {
        state.stop_tests();
    } else if state.meter.capture.is_none() && state.meter.error.is_none() {
        state.meter.start(app.settings.audio.input.as_ref());
    }
    subsection_title(ui, "Микрофон");
    let input_changed = audio_choice(
        ui,
        DeviceKind::Microphone,
        &mut state.chooser,
        &mut state.input,
        &mut app.settings.audio.input,
    );
    if input_changed && testing {
        state.meter.start(app.settings.audio.input.as_ref());
    }
    paint_meter(ui, state.meter.level(ui.ctx()));
    if let Some(error) = state.meter.error.as_deref() {
        divider_text(ui, error);
    }

    let calls_changed = call_devices_section(ui, state, &mut app.settings.audio);
    #[cfg(windows)]
    let camera_changed = camera_section(
        ui,
        &mut state.chooser,
        &mut state.camera,
        &mut app.settings.audio.camera,
        testing,
    );
    #[cfg(not(windows))]
    let camera_changed = false;

    section_divider(ui);
    subsection_title(ui, "Другие настройки");
    calls_setting(ui, app);
    #[cfg(windows)]
    {
        let state = &mut app.media_settings;
        if no_icon_settings_row(ui, "Перейти к системным настройкам звука", None, true).clicked()
        {
            state.system_error = std::process::Command::new("control.exe")
                .arg("mmsys.cpl")
                .spawn()
                .err()
                .map(|error| format!("Не удалось открыть настройки звука. {error}"));
        }
        if let Some(error) = state.system_error.as_deref() {
            divider_text(ui, error);
        }
    }
    ui.add_space(6.);
    if input_changed || output_changed || camera_changed || calls_changed {
        app.send(crate::telegram::Command::Call(crate::telegram::calls::Action::Devices(app.settings.audio.clone())));
        app.settings_save_after = Some(Instant::now() + Duration::from_millis(400));
    }
}

fn call_devices_section(ui: &mut egui::Ui, state: &mut State, prefs: &mut Preferences) -> bool {
    section_divider(ui);
    subsection_title(ui, "Звонки и видеочаты");
    let mut shared = prefs.calls.is_none();
    let mut changed = toggle_row(ui, "Использовать эти устройства для звонков", &mut shared, true);
    if changed {
        prefs.use_shared_devices(shared);
        if matches!(state.chooser, Some(DeviceKind::CallPlayback | DeviceKind::CallMicrophone)) {
            state.chooser = None;
        }
    }
    let id = ui.scope_id().with("calls/different-devices");
    let amount = ui.ctx().animate_bool_with_time(id, !shared, 0.15);
    if amount > 0. {
        let mut devices = prefs.call_devices();
        // Keep the surrounding section stationary while the two rows slide in.
        let height = 2. * super::style::metrics::SETTINGS_ROW_HEIGHT;
        let original = ui.available_rect_before_wrap();
        let mut content = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(original));
        let mut clip = original;
        clip.max.y = clip.min.y + height * amount;
        content.shrink_clip_rect(clip);
        if shared {
            content.disable();
        }
        if audio_choice(&mut content, DeviceKind::CallPlayback, &mut state.chooser,
            &mut state.output, &mut devices.output) {
            prefs.set_call_device(false, devices.output, false);
            changed = true;
        }
        if audio_choice(&mut content, DeviceKind::CallMicrophone, &mut state.chooser,
            &mut state.input, &mut devices.input) {
            prefs.set_call_device(true, devices.input, false);
            changed = true;
        }
        ui.add_space(amount * content.min_rect().height());
    }
    changed
}

pub(super) fn calls_setting(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    if app.account.id == 0 {
        return;
    }
    let account = (app.account.id, app.auth_generation);
    if app.media_settings.calls_account != Some(account) {
        app.media_settings.calls_account = Some(account);
        if !app.devices.pending {
            settings_devices::request(app, Action::Load);
        }
    }
    let current = app
        .devices
        .snapshot
        .as_ref()
        .and_then(|devices| devices.sessions.iter().find(|session| session.current))
        .map(|current| !current.call_requests_disabled);
    let mut enabled = current.unwrap_or(false);
    let label = "Приём звонков на этом устройстве";
    let editable = current.is_some() && !app.devices.pending;
    let changed = if app.settings_page == super::SettingsPage::Notifications {
        super::appearance::toggle_source_row(
            ui,
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/calls_receive@2x.png"
            ),
            label,
            &mut enabled,
            editable,
        )
    } else {
        toggle_row(ui, label, &mut enabled, editable)
    };
    if changed {
        settings_devices::request(app, Action::SetCallsDisabled(!enabled));
    }
    if !app.devices.pending {
        if let Some(error) = &app.devices.error {
            divider_text(ui, error);
            if no_icon_settings_row(ui, "Обновить настройку звонков", None, true).clicked()
            {
                settings_devices::request(app, Action::Load);
            }
        } else if current.is_none() {
            divider_text(ui, "Telegram не вернул текущий сеанс.");
        }
    }
}

fn link_button(
    ui: &mut egui::Ui,
    area: Rect,
    id: &str,
    label: &str,
    galley: std::sync::Arc<egui::Galley>,
) -> egui::Response {
    let response = ui.interact(area, ui.scope_id().with(id), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if response.is_pointer_button_down_on() {
        ui.painter()
            .rect_filled(area, 6., color("lightButtonBgRipple"));
    } else if response.hovered() || response.has_focus() {
        ui.painter()
            .rect_filled(area, 6., color("lightButtonBgOver"));
    }
    ui.painter().galley(
        area.center() - galley.size() * 0.5,
        galley,
        color("lightButtonFg"),
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn paint_meter(ui: &mut egui::Ui, level: f32) {
    // settingsLevelMeterPadding and defaultLevelMeter.
    let (area, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.), Sense::hover());
    let start = area.min + Vec2::new(22., 10.);
    let bounds = Rect::from_min_max(
        start,
        Pos2::new((area.right() - 20.).max(start.x), start.y + 18.),
    );
    let painter = ui.painter().with_clip_rect(bounds);
    let active = color("mediaPlayerActiveFg");
    let inactive = color("mediaPlayerInactiveFg");
    for index in 0..44 {
        let rect =
            Rect::from_min_size(start + Vec2::new(index as f32 * 8., 0.), Vec2::new(3., 18.));
        let fill = if (index + 1) as f32 / 44. <= level {
            active
        } else {
            inactive
        };
        painter.rect_filled(rect, 1., fill);
    }
}

fn audio_choice(
    ui: &mut egui::Ui,
    kind: DeviceKind,
    chooser: &mut Option<DeviceKind>,
    catalog: &mut AudioDevices,
    value: &mut Option<AudioDevice>,
) -> bool {
    let current = value
        .as_ref()
        .and_then(|device| catalog.devices.iter().position(|entry| entry == device));
    let name = current.map_or(DEFAULT_DEVICE, |index| catalog.devices[index].name.as_str());
    if no_icon_settings_row(ui, kind.row(), Some(name), true).clicked() {
        catalog.refresh(matches!(kind, DeviceKind::Microphone | DeviceKind::CallMicrophone));
        *chooser = Some(kind);
    }
    if let Some(error) = &catalog.error {
        divider_text(ui, error);
    }
    if *chooser != Some(kind) {
        return false;
    }
    let current = value
        .as_ref()
        .and_then(|device| catalog.devices.iter().position(|entry| entry == device));
    let unavailable = value
        .as_ref()
        .filter(|_| current.is_none())
        .map(|device| device.name.as_str());
    let options = catalog.devices.iter().map(|device| {
        if device.occurrence == 0 {
            std::borrow::Cow::Borrowed(device.name.as_str())
        } else {
            std::borrow::Cow::Owned(format!("{} ({})", device.name, device.occurrence + 1))
        }
    });
    let Some(choice) = choose_device(ui, kind, chooser, options, current, unavailable) else {
        return false;
    };
    let selected = choice.map(|index| catalog.devices[index].clone());
    let changed = *value != selected;
    *value = selected;
    changed
}

fn choose_device(
    ui: &mut egui::Ui,
    kind: DeviceKind,
    chooser: &mut Option<DeviceKind>,
    names: impl Iterator<Item = impl AsRef<str>>,
    current: Option<usize>,
    unavailable: Option<&str>,
) -> Option<Option<usize>> {
    let id = egui::Id::unique(("settings-device-choice", kind));
    let available = ui.ctx().content_rect().size();
    let mut choice = None;
    let area = egui::Modal::default_area(id)
        .anchor(Align2::CENTER_CENTER, super::window::dialog_offset(ui.ctx()));
    let modal = egui::Modal::new(id)
        .area(area)
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(ui.ctx(), |ui| {
            ui.set_width(320_f32.min((available.x - 20.).max(100.)));
            ui.spacing_mut().item_spacing.y = 0.;
            let (header, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 46.), Sense::hover());
            ui.painter().text(
                header.min + Vec2::new(24., 13.),
                Align2::LEFT_TOP,
                kind.title(),
                semibold(16.),
                color("boxTitleFg"),
            );
            egui::ScrollArea::vertical()
                .max_height((available.y - 140.).clamp(42., 492.))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if device_option(ui, DEFAULT_DEVICE, current.is_none(), true) {
                        choice = Some(None);
                    }
                    for (index, name) in names.enumerate() {
                        if device_option(ui, name.as_ref(), current == Some(index), true) {
                            choice = Some(Some(index));
                        }
                    }
                    if let Some(name) = unavailable {
                        subsection_title(ui, "Недоступные устройства");
                        device_option(ui, name, true, false);
                    }
                });
            let (footer, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 64.), Sense::hover());
            let galley =
                ui.painter()
                    .layout_no_wrap("ОК".into(), semibold(14.), color("lightButtonFg"));
            let area = Rect::from_min_size(
                Pos2::new(footer.right() - 40. - galley.size().x, footer.bottom() - 44.),
                Vec2::new(galley.size().x + 30., 34.),
            );
            link_button(ui, area, "confirm", "ОК", galley).clicked()
        });
    if choice.is_some() || modal.inner || modal.should_close() {
        *chooser = None;
    }
    choice
}

fn device_option(ui: &mut egui::Ui, name: &str, selected: bool, enabled: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 42.),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, enabled, selected, name)
    });
    let hovered = enabled && (response.hovered() || response.has_focus());
    if hovered || response.is_pointer_button_down_on() {
        ui.painter().rect_filled(rect, 0., color("windowBgOver"));
    }
    let center = Pos2::new(rect.left() + 35., rect.center().y);
    let outline = color(if enabled && selected {
        "windowBgActive"
    } else {
        "checkboxFg"
    });
    ui.painter()
        .circle_stroke(center, 10., egui::Stroke::new(2., outline));
    if selected {
        ui.painter().circle_filled(center, 6., outline);
    }
    paint_left_elided(
        ui,
        rect,
        name,
        FontId::proportional(14.),
        color(if enabled {
            "boxTextFg"
        } else {
            "windowSubTextFg"
        }),
        rect.left() + 58.,
        rect.right() - 24.,
    );
    if enabled {
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    } else {
        false
    }
}

#[cfg(windows)]
impl CameraState {
    fn refresh(&mut self, ctx: &egui::Context) {
        if self.searching.is_some() {
            return;
        }
        let (send, receive) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = send.send(crate::media::camera::list().map_err(|error| format!("{error:#}")));
            ctx.request_repaint();
        });
        self.searching = Some(receive);
    }

    fn poll_devices(&mut self) {
        if let Some(search) = &self.searching {
            match search.try_recv() {
                Ok(result) => {
                    self.searching = None;
                    match result {
                        Ok(sources) => self.sources = sources,
                        Err(reason) => self.error = Some(reason),
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.searching = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
    }

    fn clear_preview(&mut self) {
        self.preview = None;
        self.texture = None;
        self.frame = None;
    }

    fn update_preview(&mut self, ctx: &egui::Context, selected: &Option<String>) {
        if !self.requested {
            return;
        }
        if self.preview.is_none() {
            match crate::media::camera::Preview::try_start(selected.clone(), ctx.clone()) {
                Ok(Some(preview)) => self.preview = Some(preview),
                Ok(None) => ctx.request_repaint_after(Duration::from_millis(50)),
                Err(error) => {
                    self.requested = false;
                    self.error = Some(error.to_string());
                }
            }
        }
        match self
            .preview
            .as_ref()
            .and_then(crate::media::camera::Preview::take_frame)
        {
            Some(Ok(image)) => {
                let frame = std::sync::Arc::new(image);
                self.frame = Some(frame.clone());
                let image = egui::ImageData::Color(frame);
                if let Some(texture) = &mut self.texture {
                    texture.set(image, egui::TextureOptions::LINEAR);
                } else {
                    self.texture = Some(ctx.load_texture(
                        "camera-preview",
                        image,
                        egui::TextureOptions::LINEAR,
                    ));
                }
            }
            Some(Err(error)) => {
                self.requested = false;
                self.error = Some(format!("Не удалось получить изображение с камеры. {error}"));
                self.clear_preview();
            }
            None => {}
        }
    }
}

#[cfg(windows)]
fn camera_section(
    ui: &mut egui::Ui,
    chooser: &mut Option<DeviceKind>,
    state: &mut CameraState,
    selected: &mut Option<String>,
    testing: bool,
) -> bool {
    state.poll_devices();
    if state.sources.is_empty() {
        state.requested = false;
        state.clear_preview();
        if *chooser == Some(DeviceKind::Camera) {
            *chooser = None;
        }
        if let Some(error) = &state.error {
            divider_text(ui, error);
        }
        return false;
    }
    section_divider(ui);
    subsection_title(ui, "Камера");
    let changed = camera_device_row(ui, chooser, state, selected);
    if changed {
        state.error = None;
    }
    state.requested = testing && state.error.is_none();
    state.update_preview(ui.ctx(), selected);
    if state.texture.is_some() {
        camera_preview(ui, state, f32::INFINITY);
    }
    if let Some(error) = &state.error {
        divider_text(ui, error);
    }
    changed
}

#[cfg(windows)]
fn camera_device_row(
    ui: &mut egui::Ui,
    chooser: &mut Option<DeviceKind>,
    state: &mut CameraState,
    selected: &mut Option<String>,
) -> bool {
    let kind = DeviceKind::Camera;
    let current = selected
        .as_ref()
        .and_then(|id| state.sources.iter().position(|camera| &camera.id == id));
    let name = current.map_or(DEFAULT_DEVICE, |index| state.sources[index].name.as_str());
    if no_icon_settings_row(ui, kind.row(), Some(name), true).clicked() {
        state.refresh(ui.ctx());
        *chooser = Some(kind);
    }
    let mut changed = false;
    if *chooser == Some(kind)
        && let Some(choice) = choose_device(
            ui,
            kind,
            chooser,
            state.sources.iter().map(|camera| &camera.name),
            current,
            None,
        )
    {
        let next = choice.map(|index| state.sources[index].id.clone());
        changed = *selected != next;
        if changed {
            *selected = next;
            state.clear_preview();
        }
    }
    changed
}

/// Like AddCameraSubsection(saveToSettings = false), keep the device selection
/// local to the photo dialog, including when returning from the crop editor.
#[cfg(windows)]
pub(crate) struct PhotoCamera {
    state: CameraState,
    selected: Option<String>,
    chooser: Option<DeviceKind>,
}

#[cfg(windows)]
impl PhotoCamera {
    pub(crate) fn new(
        sources: Vec<crate::media::camera::Camera>,
        selected: Option<String>,
    ) -> Self {
        Self {
            state: CameraState {
                sources,
                requested: true,
                ..Default::default()
            },
            selected,
            chooser: None,
        }
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, max_height: f32) -> Result<(), String> {
        self.state.poll_devices();
        if self.state.sources.is_empty() {
            return Err("Камера недоступна".into());
        }
        if camera_device_row(ui, &mut self.chooser, &mut self.state, &mut self.selected) {
            self.state.requested = true;
        }
        self.state.update_preview(ui.ctx(), &self.selected);
        if let Some(error) = self.state.error.take() {
            return Err(error);
        }
        let rect = camera_preview(ui, &self.state, max_height);
        if self.state.frame.is_none() {
            ui.put(rect, egui::Spinner::new());
        }
        Ok(())
    }

    pub(crate) fn frame(&self) -> Option<&egui::ColorImage> {
        self.state.frame.as_deref()
    }
}

#[cfg(all(test, windows))]
#[test]
fn photo_device_choice_is_local_and_escape_closes_only_the_top_dialog() {
    use egui::{Event, Key, Modifiers, PointerButton};

    let ctx = egui::Context::default();
    super::theme::install_theme(&ctx);
    let prefs = Preferences {
        camera: Some("a".into()),
        ..Default::default()
    };
    let cameras = ["a", "b"].map(|id| crate::media::camera::Camera {
        name: format!("Camera {id}"),
        id: id.into(),
    });
    let mut picker = PhotoCamera::new(cameras.into(), prefs.camera.clone());
    // Dispatch UI events to the actual row and modal, without starting capture.
    picker.chooser = Some(DeviceKind::Camera);
    let frame = |picker: &mut PhotoCamera, events| {
        let mut closed = false;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(802., 656.))),
                events,
                ..Default::default()
            },
            |root| {
                let modal =
                    egui::Modal::new(egui::Id::unique("test-camera")).show(root.ctx(), |ui| {
                        ui.set_width(364.);
                        camera_device_row(
                            ui,
                            &mut picker.chooser,
                            &mut picker.state,
                            &mut picker.selected,
                        );
                    });
                closed |= modal.should_close();
            },
        );
        output.textures_delta.clear();
        let option = output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.job.text == "Camera b" => {
                Some(t.pos + Vec2::splat(5.))
            }
            _ => None,
        });
        (closed, option)
    };
    let escape = |pressed| {
        vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]
    };
    frame(&mut picker, vec![]);
    frame(&mut picker, vec![]);
    assert!(!frame(&mut picker, escape(true)).0);
    assert!(picker.chooser.is_none());
    frame(&mut picker, escape(false));
    assert!(frame(&mut picker, escape(true)).0);
    picker.chooser = Some(DeviceKind::Camera);
    frame(&mut picker, escape(false));
    let pos = frame(&mut picker, vec![]).1.expect("missing second camera");
    for button in [PointerButton::Secondary, PointerButton::Primary] {
        for pressed in [true, false] {
            let events = vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ];
            assert!(!frame(&mut picker, events).0);
        }
        if button == PointerButton::Secondary {
            assert!(picker.chooser.is_some());
            assert_eq!(picker.selected, prefs.camera);
        }
    }
    assert!(picker.chooser.is_none());
    assert_eq!(picker.selected.as_deref(), Some("b"));
    assert_eq!(prefs.camera.as_deref(), Some("a"));
}

#[cfg(windows)]
fn camera_preview(ui: &mut egui::Ui, state: &CameraState, max_height: f32) -> Rect {
    // AddCameraSubsection uses the device aspect ratio up to 4:3, plus a 10px shadow inset.
    let source_aspect = state.texture.as_ref().map_or(9. / 16., |image| {
        let size = image.size_vec2();
        size.y / size.x
    });
    let aspect = source_aspect.min(3. / 4.);
    let width = (ui.available_width() - 44.)
        .min(max_height / aspect)
        .max(1.);
    let height = (width * aspect).floor().max(1.);
    let (row, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), height + 20.),
        Sense::hover(),
    );
    let rect = Rect::from_center_size(row.center(), Vec2::new(width, height));
    paint_camera_shadow(ui, rect);
    if let Some(texture) = &state.texture {
        let margin = (1. - aspect / source_aspect) * 0.5;
        egui::Image::new(texture)
            .uv(Rect::from_min_max(
                Pos2::new(1., margin),
                Pos2::new(0., 1. - margin),
            ))
            .corner_radius(6.)
            .paint_at(ui, rect);
    } else {
        ui.painter().rect_filled(rect, 6., color("windowBgOver"));
    }
    rect
}

#[test]
fn shared_and_separate_call_devices_round_trip() {
    let mic = AudioDevice { name: "Вход".into(), occurrence: 1 };
    let speakers = AudioDevice { name: "Выход".into(), occurrence: 0 };
    let mut audio = Preferences {
        input: Some(mic.clone()),
        output: Some(speakers.clone()),
        ..Default::default()
    };
    audio.use_shared_devices(false);
    audio.input = None;
    assert_eq!(audio.call_devices().input, Some(mic));
    audio.calls.as_mut().unwrap().output = None;
    audio.push_to_talk.enabled = true;
    audio.push_to_talk.combination = Some((0x20, 2, "Ctrl + Space".into()));
    audio.noise_suppression = true;
    let mut restored: Preferences =
        serde_json::from_value(serde_json::to_value(&audio).unwrap()).unwrap();
    assert_eq!(restored.call_devices(), audio.call_devices());
    assert_eq!(restored.call_devices().output, None);
    assert_eq!(restored.push_to_talk.combination, audio.push_to_talk.combination);
    assert!(restored.push_to_talk.enabled && restored.noise_suppression);
    restored.use_shared_devices(true);
    assert_eq!(restored.call_devices(), CallDevices { input: None, output: Some(speakers), ..Default::default() });
}

#[test]
fn in_call_selection_does_not_overwrite_general_devices() {
    let dev = |name:&str| AudioDevice { name:name.into(), occurrence:0 };
    let mut p = Preferences { input:Some(dev("mic")), output:Some(dev("speakers")), ..Default::default() };
    p.set_call_device(true, Some(dev("headset")), true);
    p.output = Some(dev("monitor"));
    assert_eq!(p.input, Some(dev("mic")));
    assert_eq!(p.call_devices().output, p.output);
    assert_eq!(p.call_devices().input, Some(dev("headset")));
    p.set_call_device(false, None, false);
    assert_eq!(p.call_devices().output, None);
    assert_eq!(p.output, Some(dev("monitor")));
    p.set_call_device(true, None, true);
    let mut p:Preferences=serde_json::from_value(serde_json::to_value(p).unwrap()).unwrap();
    p.input=Some(dev("other"));
    assert_eq!(p.call_devices().input, p.input);
    assert_eq!(p.call_devices().output, None);
    p.set_call_device(false, None, true);
    assert!(p.calls.is_none());
    assert_eq!(p.call_devices().output, p.output);
}

#[cfg(windows)]
fn paint_camera_shadow(ui: &egui::Ui, frame: Rect) {
    // boxRoundShadow uses 10px edges and 23px square corner masks.
    if frame.width() < 26. || frame.height() < 26. {
        return;
    }
    macro_rules! mask {
        ($side:literal) => {
            super::assets::load_adaptive_mask(
                ui.ctx(),
                concat!("camera-preview-shadow-", $side),
                [
                    include_bytes!(concat!(
                        "../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/round_shadow_box_",
                        $side,
                        ".png"
                    ))
                    .as_slice(),
                    include_bytes!(concat!(
                        "../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/round_shadow_box_",
                        $side,
                        "@2x.png"
                    ))
                    .as_slice(),
                    include_bytes!(concat!(
                        "../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/round_shadow_box_",
                        $side,
                        "@3x.png"
                    ))
                    .as_slice(),
                ],
            )
        };
    }
    let outer = frame.expand(10.);
    let x = [
        outer.left(),
        outer.left() + 23.,
        outer.right() - 23.,
        outer.right(),
    ];
    let y = [
        outer.top(),
        outer.top() + 23.,
        outer.bottom() - 23.,
        outer.bottom(),
    ];
    let left = mask!("left");
    let top_left = mask!("top_left");
    let bottom_left = mask!("bottom_left");
    let top = mask!("top");
    let bottom = mask!("bottom");
    let tint = color("windowShadowFg");
    for (row, col, texture) in [
        (0, 0, &top_left),
        (0, 1, &top),
        (0, 2, &top_left),
        (1, 0, &left),
        (1, 2, &left),
        (2, 0, &bottom_left),
        (2, 1, &bottom),
        (2, 2, &bottom_left),
    ] {
        let mut rect =
            Rect::from_min_max(Pos2::new(x[col], y[row]), Pos2::new(x[col + 1], y[row + 1]));
        match (row, col) {
            (0, 1) => rect.max.y = frame.top(),
            (1, 0) => rect.max.x = frame.left(),
            (1, 2) => rect.min.x = frame.right(),
            (2, 1) => rect.min.y = frame.bottom(),
            _ => {}
        }
        let (u1, u2) = if col == 2 { (1., 0.) } else { (0., 1.) };
        let uv = Rect::from_min_max(Pos2::new(u1, 0.), Pos2::new(u2, 1.));
        ui.painter().image(texture.id(), rect, uv, tint);
    }
}

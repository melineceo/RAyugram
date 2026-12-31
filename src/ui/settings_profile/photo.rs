//! UserpicButton has two entry points. Only the main settings cover has a
//! peer, so only that menu gets the public-photo action and profile emoji.
use super::{Change, RAyugramApp, submit};
use crate::{
    media::DecodedMedia,
    telegram::{
        settings_privacy::Key,
        settings_profile::photo::{self, Source, Upload},
    },
    ui::{
        calls::join,
        media_view::editor::{Editor as Picture, Outcome},
        peer_info::{PhotoSelector, PhotoSource},
        send_files::gif::editor::Editor as Video,
        theme::color,
    },
};
use eframe::egui::{self, Align2, Color32, Key as KeyCode, Modifiers, Rect, Vec2, vec2};
use std::sync::{Arc, mpsc};

pub(in crate::ui) fn clipboard_image_available() -> bool {
    #[cfg(all(windows, not(test)))]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn IsClipboardFormatAvailable(format: u32) -> i32;
        }
        // CF_DIB / CF_DIBV5. Never read the image before an explicit selection.
        unsafe { IsClipboardFormatAvailable(8) != 0 || IsClipboardFormatAvailable(17) != 0 }
    }
    #[cfg(any(not(windows), test))]
    false
}

enum Stage {
    Picture(Box<Picture>),
    Video {
        editor: Video,
        bytes: Arc<[u8]>,
        media: DecodedMedia,
    },
    Waiting(mpsc::Receiver<Result<Prepared, String>>),
}
enum Prepared {
    Source(Source),
    Upload(Upload),
    Cancel,
}
#[derive(Default)]
pub(in crate::ui) struct State {
    picker: PhotoSelector,
    ready: bool,
    images_only: bool,
    contact: bool,
    stage: Option<Stage>,
    pub(super) error: Option<String>,
}
impl State {
    pub(in crate::ui) fn active(&self) -> bool {
        self.stage.is_some() || self.error.is_some() || self.picker.editing()
    }

    fn menu(
        &mut self,
        response: &egui::Response,
        open: bool,
        main: bool,
        panel: &crate::ui::emoji_panel::EmojiPanelState,
        _camera: Option<String>,
    ) -> bool {
        if !self.ready {
            self.ready = true;
            #[cfg(not(test))]
            self.picker.prepare(&response.ctx, _camera);
        }
        if !self.active() {
            match self.picker.profile_popup(response, open, main, self.images_only, self.contact, panel) {
                Some(PhotoSource::File) => self.choose(&response.ctx, false),
                Some(PhotoSource::Clipboard) => self.choose(&response.ctx, true),
                Some(PhotoSource::Public) => return true,
                None => {}
            }
        }
        false
    }

    pub(in crate::ui) fn peer_button(&mut self, button: &egui::Response, app: &RAyugramApp, images_only:bool) {
        self.images_only=images_only;
        self.menu(
            button,
            button.clicked(),
            false,
            &app.emoji_panel,
            app.settings.audio.camera.clone(),
        );
    }

    /// A peer edit is a draft. It must never dispatch a personal photo update.
    pub(in crate::ui) fn peer_overlay(
        &mut self,
        root: &egui::Ui,
        app: &mut RAyugramApp,
    ) -> Option<Upload> {
        self.contact_overlay(root, app).map(Upload::for_peer)
    }

    pub(in crate::ui) fn contact_button(&mut self, button:&egui::Response, app:&RAyugramApp){
        self.images_only = true;
        self.contact = true;
        self.ready = true;
        // Never probe the camera for EditContactBox.
        self.menu(button, button.clicked(), false, &app.emoji_panel, None);
    }

    pub(in crate::ui) fn contact_overlay(&mut self, root:&egui::Ui, app:&mut RAyugramApp) -> Option<Upload> {
        let queued = app.emoji_panel.media.commands.len();
        let upload = self.overlay(root, app);
        let commands = &mut app.emoji_panel.media.commands;
        for cmd in commands.split_off(queued.min(commands.len())) {
            app.send(cmd);
        }
        upload
    }

    fn run(
        &mut self,
        ctx: &egui::Context,
        f: impl FnOnce() -> Result<Prepared, String> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        self.stage = Some(Stage::Waiting(rx));
        self.error = None;
        std::thread::spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint();
        });
    }
    fn open(&mut self, ctx: &egui::Context, source: Source) {
        self.stage = Some(match source {
            Source::Photo(img) => {
                let bitmap = egui::ColorImage::from_rgba_unmultiplied(
                    [img.width() as usize, img.height() as usize],
                    &img,
                );
                Stage::Picture(Box::new(Picture::profile(ctx, &bitmap)))
            }
            Source::Movie {
                bytes,
                proxy,
                fps,
                rate,
            } => Stage::Video {
                editor: Video::profile(ctx, &proxy, fps, rate),
                bytes,
                media: proxy,
            },
        });
        ctx.request_repaint();
    }
    pub(in crate::ui) fn choose(&mut self, ctx: &egui::Context, from_clipboard: bool) {
        let images_only=self.images_only;
        self.run(ctx, move || {
            if from_clipboard {
                let data = arboard::Clipboard::new()
                    .and_then(|mut c| c.get_image())
                    .map_err(|_| "В буфере обмена нет изображения.")?;
                let image = image::RgbaImage::from_raw(
                    data.width as u32,
                    data.height as u32,
                    data.bytes.into_owned(),
                )
                .ok_or("Не удалось открыть изображение.")?;
                return photo::prepare(image).map(|img| Prepared::Source(Source::Photo(img)));
            }
            let Some(path) = rfd::FileDialog::new()
                .set_title("Выберите изображение")
                .add_filter(
                    if images_only {"Images"} else {"Image and Video Files"},
                    if images_only {&["gif","jpeg","jpg","png","webp"][..]}
                    else {&["gif", "jpeg", "jpg", "mov", "mp4", "m4v", "png", "webp"][..]},
                )
                .add_filter("Все файлы", &["*"])
                .pick_file()
            else {
                return Ok(Prepared::Cancel);
            };
            if images_only {
                photo::load_picture(&path).map(Prepared::Source)
            }else{
                photo::load(&path).map(Prepared::Source)
            }
        });
    }
    fn stage(&mut self, root: &egui::Ui, app: &mut RAyugramApp) -> Option<Upload> {
        let ctx = root.ctx();
        match self.stage.as_mut()? {
            Stage::Waiting(rx) => match rx.try_recv() {
                Ok(Ok(Prepared::Upload(upload))) => {
                    self.stage = None;
                    return Some(upload);
                }
                Ok(Ok(Prepared::Source(source))) => self.open(ctx, source),
                Ok(Ok(Prepared::Cancel)) => self.stage = None,
                Ok(Err(message)) => {
                    self.stage = None;
                    self.error = Some(message);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.stage = None;
                    self.error = Some("Не удалось открыть файл.".into());
                }
                Err(mpsc::TryRecvError::Empty) => {
                    let panel = join::dialog(root, "profile-photo-loading").show(ctx, |ui| {
                        ui.add_sized(vec2(64., 64.), egui::Spinner::new());
                    });
                    if panel.should_close() {
                        self.stage = None;
                    }
                    return None;
                }
            },
            Stage::Picture(editor) => {
                let area = crate::ui::window::body_rect(root);
                let view = join::dialog(root, "profile-photo-editor")
                    .frame(egui::Frame::NONE)
                    .backdrop_color(Color32::TRANSPARENT)
                    .show(ctx, |ui| {
                        let (r, _) = ui.allocate_exact_size(area.size(), egui::Sense::hover());
                        let escape = !egui::Popup::is_any_open(ui.ctx())
                            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, KeyCode::Escape));
                        editor.show_with_escape(ui, r, &mut app.emoji_panel.media, true, escape)
                    });
                match view.inner {
                    Outcome::Cancel => self.stage = None,
                    Outcome::Send { image, .. } => {
                        self.run(ctx, move || Upload::picture(image).map(Prepared::Upload))
                    }
                    Outcome::Keep => {}
                }
            }
            Stage::Video {
                editor,
                bytes,
                media,
            } => match editor.show(root, media) {
                Some(true) => {
                    let edit = editor.edit;
                    let bytes = bytes.clone();
                    self.run(ctx, move || {
                        Upload::movie(&bytes, edit).map(Prepared::Upload)
                    });
                }
                Some(false) => self.stage = None,
                None => {}
            },
        }
        None
    }

    fn overlay(&mut self, root: &egui::Ui, app: &mut RAyugramApp) -> Option<Upload> {
        let ctx = root.ctx();
        let picker = &mut self.picker;
        picker.prepare_emoji(root, &mut app.emoji_panel);
        if picker.editing() {
            let body = crate::ui::window::body_rect(root);
            let max_h = (body.height() - 32.).max(80.);
            let builder = picker.builder_open();
            let modal = join::dialog(root, "profile-photo-picker").show(ctx, |ui| {
                ui.set_width((body.width() - 32.).clamp(80., 392.));
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                picker.edit(root, ui, &mut app.emoji_panel, max_h);
            });
            if modal.should_close() && (!builder || !modal.backdrop_response.clicked()) {
                picker.cancel(&mut app.emoji_panel);
            }
            if let Some(jpeg) = picker.jpeg.take() {
                return Some(Upload::composed(jpeg, picker.markup.take()));
            }
            if let Some(photo) = picker.captured.take() {
                self.run(ctx, move || {
                    photo::prepare(photo).map(|img| Prepared::Source(Source::Photo(img)))
                });
            } else if !picker.editing() {
                self.error = picker.error.take();
            }
            return None;
        }
        if let Some(message) = &self.error {
            let modal = join::dialog(root, "profile-photo-error").show(ctx, |ui| {
                egui::Frame::NONE.inner_margin(24.).show(ui, |ui| {
                    ui.set_width(272.);
                    ui.label(message);
                });
                let (r, _) = ui.allocate_exact_size(vec2(320., 54.), egui::Sense::hover());
                let button =
                    Rect::from_center_size(r.right_center() - vec2(40., 0.), vec2(60., 40.));
                ui.painter().text(
                    button.center(),
                    Align2::CENTER_CENTER,
                    "ОК",
                    crate::ui::theme::semibold(14.),
                    color("windowActiveTextFg"),
                );
                ui.interact(button, ui.scope_id().with("ok"), egui::Sense::click())
                    .clicked()
            });
            if modal.inner || modal.should_close() {
                self.error = None;
            }
        }
        self.stage(root, app)
    }
}

pub(in crate::ui) fn button(
    app: &mut RAyugramApp,
    response: &egui::Response,
    open: bool,
    main: bool,
) {
    let photo = app
        .profile_editor
        .photo
        .get_or_insert_with(Default::default);
    if photo.menu(
        response,
        open,
        main,
        &app.emoji_panel,
        app.settings.audio.camera.clone(),
    ) {
        app.privacy.open(Key::Photo);
    }
}

pub(super) fn show(root: &egui::Ui, app: &mut RAyugramApp) -> bool {
    let Some(mut state) = app.profile_editor.photo.take() else {
        return false;
    };
    let queued = app.emoji_panel.media.commands.len();
    let visible = state.active();
    if let Some(upload) = state.overlay(root, app) {
        if app.profile_editor.pending {
            state.error = Some("Дождитесь сохранения изменений профиля.".into());
        } else {
            app.profile_editor.uploading = true;
            submit(app, Change::Photo(upload));
        }
    }
    let commands = &mut app.emoji_panel.media.commands;
    for cmd in commands.split_off(queued.min(commands.len())) {
        app.send(cmd);
    }
    app.profile_editor.photo = Some(state);
    visible
}

#[cfg(test)]
mod tests;

pub(in crate::ui) fn close(app: &mut RAyugramApp) {
    if let Some(mut state) = app.profile_editor.photo.take() {
        state.picker.cancel(&mut app.emoji_panel);
    }
}

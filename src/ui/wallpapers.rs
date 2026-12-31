use crate::ui::theme::color as palette_color;
use crate::{
    app::RAyugramApp,
    config::{AppPaths, Settings},
    storage::atomic::write_atomic,
    telegram::{
        Command,
        wallpapers::{Paper, render},
    },
};
use anyhow::{Context, Result};
use eframe::egui::{self, TextureHandle, TextureOptions, Vec2};
use image::RgbaImage;
use std::{
    collections::{HashMap, HashSet},
    hash::{Hash, Hasher},
    path::PathBuf,
    sync::{Arc, mpsc},
};

#[derive(Clone, Copy)]
pub enum Choice {
    File,
    Gallery,
    PeerGallery(i64),
}
type Bitmap = Arc<RgbaImage>;
enum Stage {
    Closed,
    Gallery,
    Waiting,
    Preview,
}

pub(crate) mod rotation;

struct Candidate {
    gradient: Option<Arc<render::Gradient>>,
    source: Option<i64>,
    image: Option<Bitmap>,
    texture: TextureHandle,
    blurred: bool,
    supports_blur: bool,
}

pub struct Picker {
    pub(super) rotation: rotation::Rotation,
    builtin: TextureHandle,
    current_source: Option<i64>,
    applied: Option<Bitmap>,
    stage: Stage,
    papers: Option<Vec<Paper>>,
    loading: bool,
    thumbnails: HashMap<i64, TextureHandle>,
    pending: HashSet<i64>,
    failed: HashSet<i64>,
    selected: Option<i64>,
    candidate: Option<Candidate>,
    serial: u64,
    error: Option<String>,
    file: Option<mpsc::Receiver<Result<Bitmap, String>>>,
    peer: Option<i64>,
    open_peer: Option<i64>,
}

fn sort_papers(papers: &mut [Paper], current: Option<i64>, theme: super::theme::Embedded) {
    let dark = matches!(
        theme,
        super::theme::Embedded::Night | super::theme::Embedded::NightGreen
    );
    papers.sort_by_key(|p| std::cmp::Reverse((Some(p.id) == current, p.dark == dark)));
}

fn file_path(paths: &AppPaths, key: i64) -> PathBuf {
    paths
        .settings
        .with_file_name(format!("wallpaper-{key:016x}.png"))
}
fn texture(ctx: &egui::Context, image: &RgbaImage, blurred: bool) -> TextureHandle {
    let blurred_image;
    let image = if blurred {
        // BackgroundPreviewBox downscales before blurring to keep the effect independent of source resolution.
        blurred_image = render::blur(image);
        &blurred_image
    } else {
        image
    };
    super::assets::wallpaper_texture(ctx, "chat-wallpaper", image, TextureOptions::LINEAR_REPEAT)
}
impl Picker {
    pub fn restore(
        ctx: &egui::Context,
        background: &mut TextureHandle,
        paths: Option<&AppPaths>,
        settings: &Settings,
        error: &mut Option<String>,
    ) -> Self {
        let builtin = background.clone();
        let mut applied = None;
        if let (Some(key), Some(paths)) = (settings.wallpaper_file, paths) {
            match render::imported(&file_path(paths, key)) {
                Ok(image) => {
                    *background = texture(ctx, &image, settings.wallpaper_blurred);
                    applied = Some(image);
                }
                Err(e) => *error = Some(format!("Не удалось открыть сохранённый фон: {e}")),
            }
        }
        Self {
            builtin,
            current_source: settings.wallpaper_source,
            rotation: rotation::Rotation::new(applied.as_ref().and_then(|_| rotation::restore(paths?,settings.wallpaper_file?))),
            applied,
            stage: Stage::Closed,
            papers: None,
            loading: false,
            thumbnails: Default::default(),
            pending: Default::default(),
            failed: Default::default(),
            selected: None,
            candidate: None,
            serial: 0,
            error: None,
            file: None,
            peer: None,
            open_peer: None,
        }
    }
    pub(crate) fn snapshot(&self)->Bitmap {
        self.applied.clone().unwrap_or_else(||Arc::new(super::assets::embedded_bitmap(super::theme::Embedded::current())))
    }
    pub(crate) fn custom_background(&mut self, ctx:&egui::Context, bitmap: Option<Bitmap>, background:&mut TextureHandle) {
        self.install_background(ctx, super::theme::Embedded::current(), bitmap, background);
    }
    pub(crate) fn restore_override(&self,ctx:&egui::Context,background:&mut TextureHandle,blurred:bool){
        if let Some(image)=self.applied.as_deref(){*background=texture(ctx,image,blurred);}
    }
    pub(crate) fn reset_override(&mut self) {
        self.current_source=None;
        self.applied=None;
        self.rotation=rotation::Rotation::new(None);
    }
    fn install_background(
        &mut self,
        ctx: &egui::Context,
        theme: super::theme::Embedded,
        bitmap: Option<Bitmap>,
        background: &mut TextureHandle,
    ) {
        self.builtin = bitmap.as_deref().map(|image| texture(ctx, image, false))
            .unwrap_or_else(|| super::assets::embedded_background(ctx, theme));
        if let Some(papers) = &mut self.papers {
            sort_papers(papers, self.current_source, theme);
        }
        if self.applied.is_none() {
            *background = self.builtin.clone();
        }
        if let Some(candidate) = &mut self.candidate
            && candidate.image.is_none()
        {
            candidate.texture = self.builtin.clone();
        }
    }
    pub fn clear_gallery(&mut self) {
        self.stage = Stage::Closed;
        self.papers = None;
        self.loading = false;
        self.thumbnails.clear();
        self.pending.clear();
        self.failed.clear();
        self.candidate = None;
        self.file = None;
        self.peer = None;
        self.open_peer = None;
        self.selected = None;
        self.error = None;
        self.serial = self.serial.wrapping_add(1);
    }
    pub fn catalog(&mut self, result: Result<Vec<Paper>, String>, current: Option<i64>) {
        self.loading = false;
        match result {
            Ok(mut papers) => {
                self.current_source = current;
                sort_papers(&mut papers, current, super::theme::Embedded::current());
                self.papers = Some(papers);
            }
            Err(e) => self.error = Some(e),
        }
    }
    pub fn receive(
        &mut self,
        ctx: &egui::Context,
        id: i64,
        small: bool,
        token: u64,
        result: Result<render::Rendered, String>,
    ) {
        if small {
            if !self.pending.remove(&id) {
                return;
            }
            match result {
                Ok(img) => {
                    self.thumbnails.insert(id, texture(ctx, &img.bitmap, false));
                }
                Err(_) => {
                    self.failed.insert(id);
                }
            }
            return;
        }
        if token != self.serial
            || !matches!(self.stage, Stage::Waiting)
            || self.selected != Some(id)
        {
            return;
        }
        match result {
            Ok(image) => {
                let paper = self
                    .papers
                    .as_ref()
                    .and_then(|v| v.iter().find(|p| p.id == id));
                let supports = paper.is_some_and(|p| !p.pattern && p.document.is_some());
                let blur = supports && paper.is_some_and(|p| p.blurred);
                self.preview(ctx, Some(id), Some(image.bitmap), supports, blur);
                if let Some(candidate)=&mut self.candidate {candidate.gradient=image.gradient;}
            }
            Err(e) => {
                self.error = Some(e);
                self.stage = Stage::Gallery;
            }
        }
    }
    fn preview(
        &mut self,
        ctx: &egui::Context,
        source: Option<i64>,
        image: Option<Bitmap>,
        supports_blur: bool,
        blurred: bool,
    ) {
        let shown = image
            .as_ref()
            .map_or_else(|| self.builtin.clone(), |i| texture(ctx, i, blurred));
        self.candidate = Some(Candidate {
            gradient: None,
            source,
            image,
            texture: shown,
            blurred,
            supports_blur,
        });
        self.stage = Stage::Preview;
    }
    pub fn install_request(
        &self,
        previous: Option<i64>,
    ) -> Option<grammers_tl_types::functions::account::InstallWallPaper> {
        let candidate = self.candidate.as_ref()?;
        let id = candidate.source?;
        if previous == Some(id) {
            return None;
        }
        Some(
            self.papers
                .as_ref()?
                .iter()
                .find(|paper| paper.id == id)?
                .install_request(candidate.blurred),
        )
    }
    pub fn apply(
        &mut self,
        _ctx: &egui::Context,
        paths: Option<&AppPaths>,
        settings: &mut Settings,
        background: &mut TextureHandle,
    ) -> Result<()> {
        let candidate = self.candidate.as_ref().context("Фон не выбран")?;
        let previous = settings.wallpaper_file;
        let mut next = settings.clone();
        next.wallpaper_enabled = true;
        next.wallpaper_opacity_percent = 100;
        next.wallpaper_tiled = false;
        next.wallpaper_can_tile = candidate.supports_blur
            && candidate.image.as_ref().is_some_and(|img| {
                img.pixels()
                    .skip(1)
                    .any(|pixel| pixel != img.get_pixel(0, 0))
            });
        next.wallpaper_source = candidate.source;
        next.wallpaper_blurred = candidate.blurred;
        next.wallpaper_file = match &candidate.image {
            Some(bitmap) => {
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                bitmap.dimensions().hash(&mut hasher);
                bitmap.as_raw().hash(&mut hasher);
                let gradient = candidate.gradient.as_deref().map(render::Gradient::encode).transpose()?;
                if let Some(bytes) = &gradient {bytes.hash(&mut hasher);}
                let key = hasher.finish() as i64;
                if let Some(paths) = paths {
                    let file = file_path(paths, key);
                    if let Some(bytes) = &gradient {write_atomic(&file.with_extension("gradient"),bytes)?;}
                    if !file.exists() {
                        write_atomic(&file, &render::png(bitmap)?)?;
                    }
                }
                Some(key)
            }
            None => None,
        };
        if let Some(paths) = paths {
            paths.save_settings(&next)?;
            if let Some(key) = previous
                && Some(key) != next.wallpaper_file
            {
                let _ = std::fs::remove_file(file_path(paths, key));
                let _ = std::fs::remove_file(file_path(paths,key).with_extension("gradient"));
            }
        }
        self.current_source = candidate.source;
        if let Some(papers) = &mut self.papers {
            sort_papers(
                papers,
                self.current_source,
                super::theme::Embedded::current(),
            );
        }
        self.rotation = rotation::Rotation::new(candidate.gradient.clone());
        self.applied = candidate.image.clone();
        *background = candidate.texture.clone();
        *settings = next;
        self.candidate = None;
        self.stage = Stage::Closed;
        Ok(())
    }
}

pub fn show(ui: &mut egui::Ui, app: &mut RAyugramApp, choice: Option<Choice>) {
    let mut commands = Vec::new();
    let peer_current = app
        .selected_chat
        .and_then(|chat| app.history_menu.appearance.wallpaper(chat));
    let picker = &mut app.wallpapers;
    if let Some(choice) = choice {
        picker.error = None;
        match choice {
            Choice::Gallery | Choice::PeerGallery(_) => {
                picker.peer = match choice {
                    Choice::PeerGallery(id) => Some(id),
                    _ => None,
                };
                picker.stage = Stage::Gallery;
                if picker.papers.is_none() && !picker.loading {
                    if app.worker.is_some() {
                        picker.loading = true;
                        commands.push(Command::ListWallpapers);
                    } else {
                        picker.error =
                            Some("Для загрузки галереи требуется соединение с Telegram".into());
                    }
                }
            }
            Choice::File => {
                picker.peer = None;
                choose_file(ui, picker);
            }
        }
    }
    if let Some(result) = picker.file.as_ref().and_then(|rx| rx.try_recv().ok()) {
        picker.file = None;
        match result {
            Ok(image) => picker.preview(ui.ctx(), None, Some(image), true, false),
            Err(e) if e.is_empty() => {
                picker.stage = if picker.peer.is_some() {
                    Stage::Gallery
                } else {
                    Stage::Closed
                };
            }
            Err(e) => {
                picker.stage = Stage::Waiting;
                picker.error = Some(e);
            }
        }
    }
    let mut apply = false;
    if !matches!(picker.stage, Stage::Closed) {
        let modal = egui::Modal::new(egui::Id::unique("wallpaper-picker"))
            .frame(
                egui::Frame::new()
                    .fill(palette_color("boxBg"))
                    .corner_radius(6.)
                    .inner_margin(10),
            )
            .backdrop_color(palette_color("layerBg"))
            .show(ui.ctx(), |ui| {
                if picker.peer.is_some() {
                    ui.set_width(344.0_f32.min((ui.ctx().content_rect().width() - 40.).max(100.)));
                } else {
                    ui.set_max_width(380.);
                }
                match picker.stage {
                    Stage::Gallery => {
                        let peer_gallery = picker.peer.is_some();
                        if peer_gallery {
                            if peer_gallery_header(ui) {
                                choose_file(ui, picker);
                                return false;
                            }
                            ui.spacing_mut().item_spacing.y = 0.;
                        } else {
                            ui.heading("Фон чата");
                        }
                        if picker.loading {
                            ui.spinner();
                        }
                        let mut selected = None;
                        let columns = 3;
                        let custom = picker.peer.is_none()
                            && picker.applied.is_some()
                            && app.settings.wallpaper_source.is_none();
                        let cloud_start = 1 + usize::from(custom);
                        let count = cloud_start + picker.papers.as_ref().map_or(0, Vec::len);
                        let available = ui.ctx().content_rect();
                        let width =
                            ((ui.available_width() - 20.) / columns as f32).clamp(20., 108.);
                        let height = width * 193. / 108.;
                        egui::ScrollArea::vertical()
                            .max_height(if peer_gallery {
                                (available.height() - 162.).clamp(60., 432.)
                            } else {
                                available.height() * 0.65
                            })
                            .show_rows(ui, height + 10., count.div_ceil(columns), |ui, rows| {
                                for row in rows {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 10.;
                                        for i in row * columns..((row + 1) * columns).min(count) {
                                            let paper = i
                                                .checked_sub(cloud_start)
                                                .and_then(|i| picker.papers.as_ref()?.get(i));
                                            let (rect, r) = ui.allocate_exact_size(
                                                Vec2::new(width, height),
                                                egui::Sense::click(),
                                            );
                                            let thumb = match paper {
                                                None if custom && i == 0 => {
                                                    Some(&app.assets.background)
                                                }
                                                None => Some(&picker.builtin),
                                                Some(p) => picker.thumbnails.get(&p.id),
                                            };
                                            if let Some(thumb) = thumb {
                                                super::appearance::paint_wallpaper(
                                                    ui,
                                                    &Default::default(),
                                                    thumb,
                                                    rect,
                                                    4.,
                                                );
                                            } else if let Some(p) = paper {
                                                ui.painter().rect_filled(
                                                    rect,
                                                    4.,
                                                    palette_color("sideBarBg"),
                                                );
                                                if picker.pending.len() < 6
                                                    && !picker.failed.contains(&p.id)
                                                    && picker.pending.insert(p.id)
                                                {
                                                    commands.push(Command::WallpaperImage(
                                                        p.clone(),
                                                        true,
                                                        picker.serial,
                                                    ));
                                                }
                                            }
                                            let current = match paper {
                                                Some(p) => {
                                                    Some(p.id)
                                                        == if picker.peer.is_some() {
                                                            peer_current
                                                        } else {
                                                            app.settings.wallpaper_source
                                                        }
                                                }
                                                None => {
                                                    if custom {
                                                        i == 0
                                                    } else {
                                                        if picker.peer.is_some() {
                                                            peer_current.is_none()
                                                        } else {
                                                            app.settings.wallpaper_file.is_none()
                                                        }
                                                    }
                                                }
                                            };
                                            if current && peer_gallery {
                                                let center =
                                                    rect.right_bottom() - Vec2::new(19., 19.);
                                                ui.painter().circle_filled(
                                                    center,
                                                    14.,
                                                    palette_color("windowBgActive"),
                                                );
                                                let stroke =
                                                    egui::Stroke::new(1.8, egui::Color32::WHITE);
                                                ui.painter().circle_stroke(center, 14., stroke);
                                                ui.painter().line_segment(
                                                    [
                                                        center + Vec2::new(-5., 0.),
                                                        center + Vec2::new(-1.5, 3.5),
                                                    ],
                                                    stroke,
                                                );
                                                ui.painter().line_segment(
                                                    [
                                                        center + Vec2::new(-1.5, 3.5),
                                                        center + Vec2::new(5., -3.5),
                                                    ],
                                                    stroke,
                                                );
                                            } else if current {
                                                ui.painter().rect_stroke(
                                                    rect,
                                                    4.,
                                                    egui::Stroke::new(
                                                        2.,
                                                        palette_color("windowBgActive"),
                                                    ),
                                                    egui::StrokeKind::Inside,
                                                );
                                            }
                                            if r.on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .clicked()
                                            {
                                                selected = Some((custom && i == 0, paper.cloned()));
                                            }
                                        }
                                    });
                                    if peer_gallery {
                                        ui.add_space(10.);
                                    }
                                }
                            });
                        if let Some((custom, paper)) = selected {
                            picker.error = None;
                            match paper {
                                None if custom => picker.preview(
                                    ui.ctx(),
                                    None,
                                    picker.applied.clone(),
                                    true,
                                    app.settings.wallpaper_blurred,
                                ),
                                None => picker.preview(ui.ctx(), None, None, false, false),
                                Some(p) => {
                                    picker.serial = picker.serial.wrapping_add(1);
                                    picker.selected = Some(p.id);
                                    picker.stage = Stage::Waiting;
                                    commands.push(Command::WallpaperImage(p, false, picker.serial));
                                }
                            }
                        }
                        if picker.error.is_some()
                            && app.worker.is_some()
                            && ui.button("Повторить").clicked()
                        {
                            picker.error = None;
                            picker.loading = true;
                            commands.push(Command::ListWallpapers);
                        }
                    }
                    Stage::Waiting => {
                        if picker.error.is_none() {
                            ui.spinner();
                        }
                    }
                    Stage::Preview => {
                        let candidate = picker.candidate.as_mut().unwrap();
                        ui.heading("Предпросмотр фона");
                        let size = (ui.ctx().content_rect().height() * 0.55).min(350.);
                        let (rect, _) = ui.allocate_exact_size(
                            Vec2::splat(size.min(ui.ctx().content_rect().width() - 40.).max(1.)),
                            egui::Sense::hover(),
                        );
                        super::appearance::paint_wallpaper(
                            ui,
                            &Default::default(),
                            &candidate.texture,
                            rect,
                            4.,
                        );
                        preview_messages(ui, rect, &app.assets);
                        if candidate.supports_blur
                            && ui.checkbox(&mut candidate.blurred, "Размыть").changed()
                            && let Some(image) = &candidate.image
                        {
                            candidate.texture = texture(ui.ctx(), image, candidate.blurred);
                        }
                        if let Some(url) = picker
                            .papers
                            .as_ref()
                            .and_then(|papers| {
                                papers.iter().find(|p| Some(p.id) == candidate.source)
                            })
                            .and_then(|p| p.share_url(candidate.blurred))
                            && ui.button("Скопировать ссылку").clicked()
                        {
                            ui.ctx().copy_text(url);
                        }
                        if ui.button("Применить").clicked() {
                            apply = true;
                        }
                    }
                    Stage::Closed => {}
                }
                if let Some(error) = &picker.error {
                    ui.colored_label(palette_color("dialogsDraftFg"), error);
                }
                if matches!(picker.stage, Stage::Gallery) && picker.peer.is_some() {
                    let (footer, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 44.),
                        egui::Sense::hover(),
                    );
                    super::channel_settings::modal_footer_button(
                        ui,
                        footer,
                        footer.right(),
                        "Закрыть",
                        true,
                    )
                    .0
                } else {
                    ui.button("Отмена").clicked()
                }
            });
        if modal.inner || modal.should_close() {
            picker.stage = Stage::Closed;
            picker.file = None;
            picker.peer = None;
            picker.candidate = None;
            picker.serial = picker.serial.wrapping_add(1);
        }
    }
    let peer_selection = if apply {
        picker.peer.zip(picker.candidate.as_ref().map(|candidate| {
            use crate::telegram::wallpapers::ChatSelection;
            if let Some(paper) = picker.papers.as_ref().and_then(|papers| {
                papers
                    .iter()
                    .find(|paper| Some(paper.id) == candidate.source)
            }) {
                ChatSelection::Wallpaper(Some(paper.clone()), candidate.blurred)
            } else if let Some(image) = &candidate.image {
                ChatSelection::File(image.clone(), candidate.blurred)
            } else {
                ChatSelection::Wallpaper(None, false)
            }
        }))
    } else {
        None
    };
    if peer_selection.is_some() {
        picker.stage = Stage::Closed;
        picker.peer = None;
        picker.candidate = None;
    }
    for command in commands {
        app.send(command);
    }
    if let Some((chat, selection)) = peer_selection {
        super::saved_appearance::apply(app, chat, selection);
    } else if apply && let Err(error) = app.apply_wallpaper() {
        app.wallpapers.error = Some(error.to_string());
    }
}

fn peer_gallery_header(ui: &mut egui::Ui) -> bool {
    use egui::{Align2, FontId, Rect, Sense};
    let width = ui.available_width();
    let (title, _) = ui.allocate_exact_size(Vec2::new(width, 38.), Sense::hover());
    ui.painter().text(
        title.left_center() + Vec2::new(14., -5.),
        Align2::LEFT_CENTER,
        "Выбрать обои",
        super::theme::semibold(16.),
        palette_color("boxTitleFg"),
    );
    let (file, response) = ui.allocate_exact_size(Vec2::new(width, 48.), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(
            file.expand2(Vec2::new(10., 0.)),
            0.,
            palette_color("windowBgOver"),
        );
    }
    let icon = super::assets::load_adaptive_mask(
        ui.ctx(),
        "wallpaper-choose-file",
        [
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/image.png"
            ),
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/image@2x.png"
            ),
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/image@3x.png"
            ),
        ],
    );
    super::assets::paint_icon(
        ui.painter(),
        &icon,
        Rect::from_center_size(file.left_center() + Vec2::new(25., 0.), Vec2::splat(24.)),
        palette_color("menuIconFg"),
    );
    ui.painter().text(
        file.left_center() + Vec2::new(69., 0.),
        Align2::LEFT_CENTER,
        "Выбрать файл",
        FontId::proportional(13.),
        palette_color("windowFg"),
    );
    let (divider, _) = ui.allocate_exact_size(Vec2::new(width, 8.), Sense::hover());
    ui.painter().rect_filled(
        divider.expand2(Vec2::new(10., 0.)),
        0.,
        palette_color("windowBgOver"),
    );
    ui.add_space(10.);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

pub(super) fn open_peer(app: &mut RAyugramApp, chat: i64) {
    app.wallpapers.open_peer = Some(chat);
}

pub(super) fn show_peer(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    let opened = |chat| app.selected_chat == Some(chat) || app.forum.chat == Some(chat);
    let choice = app
        .wallpapers
        .open_peer
        .take()
        .filter(|chat| opened(*chat));
    if choice.is_some() || app.wallpapers.peer.is_some() {
        if choice.is_none() && app.wallpapers.peer.is_some_and(|chat| !opened(chat)) {
            app.wallpapers.stage = Stage::Closed;
            app.wallpapers.peer = None;
            app.wallpapers.candidate = None;
            app.wallpapers.file = None;
        } else {
            show(ui, app, choice.map(Choice::PeerGallery));
        }
    }
}

fn choose_file(ui: &egui::Ui, picker: &mut Picker) {
    let (sender, receiver) = mpsc::channel();
    picker.file = Some(receiver);
    picker.stage = Stage::Waiting;
    picker.selected = None;
    let ctx = ui.ctx().clone();
    std::thread::spawn(move || {
        let result = rfd::FileDialog::new()
            .add_filter("Изображения", &["jpg", "jpeg", "png", "webp", "gif"])
            .pick_file()
            .map(|path| render::imported(&path).map_err(|error| error.to_string()));
        let _ = sender.send(result.unwrap_or_else(|| Err(String::new())));
        ctx.request_repaint();
    });
}

fn preview_messages(ui: &egui::Ui, rect: egui::Rect, assets: &crate::ui::Assets) {
    use super::bubble::{AyuBubbleSettings, BubbleGeometry, paint_bubble};
    if rect.width() < 170. {
        return;
    }
    let palette = super::style::SemanticPalette::current();
    let painter = ui.painter().with_clip_rect(rect);
    let mut bottom = rect.bottom() - 12.;
    for (out, text) in [
        (
            true,
            "Даже не знаю, как после этого воспринимать тебя всерьёз.",
        ),
        (
            false,
            "Эх, молодёжь с вашим техно! Слушали бы классику. Хассельхоффа, например!",
        ),
    ] {
        let galley = painter.layout(
            text.into(),
            egui::FontId::proportional(13.),
            palette_color("windowFg"),
            (rect.width() - 94.).max(48.),
        );
        let geometry = BubbleGeometry::layout(
            galley.size(),
            rect.width(),
            out,
            false,
            false,
            AyuBubbleSettings::default(),
        );
        let offset = egui::vec2(
            if out {
                rect.right() - geometry.bubble_rect.right() - 12.
            } else {
                rect.left()
            },
            bottom - geometry.outer_rect.height(),
        );
        let geometry = geometry.translated(offset);
        paint_bubble(
            &painter,
            assets,
            geometry,
            AyuBubbleSettings::default(),
            &palette,
            out,
            false,
        );
        painter.galley(geometry.content_rect.min, galley, palette_color("windowFg"));
        bottom = geometry.outer_rect.top();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_preview_apply_reload_cancel_and_reset_preserve_real_pixels() {
        let dir = std::env::temp_dir().join(format!(
            "rayugram-wallpaper-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let paths = AppPaths {
            settings: dir.join("settings.toml"),
            session: dir.join("unused-session"),
            ayu_settings: dir.join("ayu.json"),
            ayu_database: dir.join("unused-db"),
            ayu_media: dir.join("unused-media"),
        };
        let file = dir.join("import.png");
        let input = RgbaImage::from_fn(8, 4, |x, y| {
            image::Rgba([x as u8 * 20, y as u8 * 20, 112, 255])
        });
        std::fs::write(&file, render::png(&input).unwrap()).unwrap();
        let image = render::imported(&file).unwrap();
        let ctx = egui::Context::default();
        let builtin = ctx.load_texture(
            "builtin",
            egui::ColorImage::filled([1, 1], egui::Color32::BLACK),
            TextureOptions::LINEAR_REPEAT,
        );
        let mut texture = builtin.clone();
        let mut settings = Settings::default();
        let mut error = None;
        let mut picker = Picker::restore(&ctx, &mut texture, Some(&paths), &settings, &mut error);
        picker.preview(&ctx, None, Some(image.clone()), true, false);
        picker.clear_gallery();
        assert!(settings.wallpaper_file.is_none());
        assert_eq!(texture.id(), builtin.id());
        picker.preview(&ctx, None, Some(image), true, true);
        picker
            .apply(&ctx, Some(&paths), &mut settings, &mut texture)
            .unwrap();
        let cached = file_path(&paths, settings.wallpaper_file.unwrap());
        std::fs::remove_file(file).unwrap();
        let mut loaded: Settings =
            toml::from_str(&std::fs::read_to_string(&paths.settings).unwrap()).unwrap();
        let mut restored = builtin.clone();
        let mut next = Picker::restore(&ctx, &mut restored, Some(&paths), &loaded, &mut error);
        assert!(error.is_none());
        assert_eq!(next.applied.as_deref(), Some(&input));
        assert!(loaded.wallpaper_blurred);
        let custom_id = restored.id();
        next.preview(&ctx, None, None, false, false);
        next.install_background(&ctx, crate::ui::theme::Embedded::DayBlue, None, &mut restored);
        assert_eq!(next.candidate.as_ref().unwrap().texture.id(), next.builtin.id());
        next.preview(&ctx, None, Some(Arc::new(input.clone())), true, false);
        let pending_id = next.candidate.as_ref().unwrap().texture.id();
        next.custom_background(&ctx, Some(Arc::new(input.clone())), &mut restored);
        assert_eq!(next.candidate.as_ref().unwrap().texture.id(), pending_id);
        assert_ne!(next.builtin.id(), pending_id);
        assert_eq!(restored.id(), custom_id);
        assert_eq!(next.applied.as_deref(), Some(&input));
        next.preview(&ctx, None, None, false, false);
        next.apply(&ctx, Some(&paths), &mut loaded, &mut restored)
            .unwrap();
        assert!(loaded.wallpaper_file.is_none());
        assert_eq!(restored.id(), next.builtin.id());
        assert_ne!(restored.id(), custom_id);
        assert!(!cached.exists());
        std::fs::remove_file(&paths.settings).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}

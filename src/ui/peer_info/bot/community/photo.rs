use super::*;
use crate::telegram::{
    Command,
    stickers::{Item, Shelf},
};
use crate::ui::emoji_panel::{EmojiChoice, EmojiPanelState, emoji};
use image::{RgbaImage, imageops};
use std::sync::{Arc, mpsc};
use tokio::sync::oneshot;

const SIDE: u32 = 640;
mod colors;
type Palette = [[u8;3];4];
// PaletteGradients rotates each of its four-color sets by 180 degrees.
// Store this order in the picker and in the markup sent to Telegram.
const fn rotated(mut sets:[Palette;7])->[Palette;7]{
    let mut i=0;
    while i<7{
        let [a,b,c,d]=sets[i];
        sets[i]=[c,d,a,b];
        i+=1;
    }
    sets
}
const PALETTE: [Palette;7] = rotated([
    [
        [32, 226, 205],
        [14, 225, 241],
        [77, 141, 255],
        [43, 191, 255],
    ],
    [
        [69, 247, 183],
        [31, 241, 217],
        [94, 182, 251],
        [31, 206, 235],
    ],
    [[193, 229, 38], [128, 223, 43], [9, 210, 96], [94, 220, 64]],
    [
        [255, 212, 18],
        [255, 167, 67],
        [245, 105, 78],
        [245, 119, 44],
    ],
    [
        [246, 167, 48],
        [255, 119, 66],
        [246, 72, 132],
        [239, 91, 65],
    ],
    [
        [255, 178, 58],
        [254, 126, 98],
        [249, 75, 160],
        [251, 92, 128],
    ],
    [
        [255, 114, 169],
        [226, 105, 255],
        [131, 124, 255],
        [176, 99, 255],
    ],
]);

fn gradient(size:u32,colors:Palette)->RgbaImage{gradient_of(size,&colors)}
fn gradient_of(size:u32,colors:&[[u8;3]])->RgbaImage{
    if colors.len()<=2{
        let a=colors[0];
        let b=colors[colors.len()-1];
        return RgbaImage::from_fn(size,size,|x,y|{
            let factor=(size-x+y)as f32/(2.*size as f32);
            let mut rgba=[255;4];
            for i in 0..3{rgba[i]=(a[i]as f32+(b[i]as f32-a[i]as f32)*factor).round()as u8;}
            image::Rgba(rgba)
        })
    }
    // lib_ui/image/image_prepare.cpp, 45 degree phase with inverted Y.
    const CENTRES: [(f32, f32); 4] = [(0.6, 0.8), (0.25, 0.4), (0.4, 0.2), (0.75, 0.6)];
    static WEIGHTS: std::sync::LazyLock<Vec<[f32; 4]>> = std::sync::LazyLock::new(|| {
        (0..4096)
            .map(|index| {
                let x = (index % 64) as f32 / 64. - 0.5;
                let y = (index / 64) as f32 / 64. - 0.5;
                let (s, c) = (0.784 * (x * x + y * y)).sin_cos();
                let u = (0.5 + x * c - y * s).clamp(0., 1.);
                let v = (0.5 + x * s + y * c).clamp(0., 1.);
                let weights = CENTRES.map(|(a, b)| (0.9 - (u - a).hypot(v - b)).max(0.).powi(4));
                let sum: f32 = weights.iter().sum();
                weights.map(|x| x / sum)
            })
            .collect()
    });
    let mesh = RgbaImage::from_fn(64, 64, |x, y| {
        let mut weights = WEIGHTS[(64 * y + x) as usize];
        if colors.len()==3{
            let sum=weights[..3].iter().sum::<f32>().max(f32::EPSILON);
            weights=weights.map(|w|w/sum);
        }
        let mut rgb = [0f32; 3];
        for (color, w) in colors.iter().zip(weights) {
            for (channel, value) in rgb.iter_mut().zip(color) {
                *channel += *value as f32 * w;
            }
        }
        image::Rgba([rgb[0] as u8, rgb[1] as u8, rgb[2] as u8, 255])
    });
    imageops::resize(&mesh, size, size, imageops::FilterType::Triangle)
}
#[cfg(test)]
fn compose(size: u32, colors: [[u8; 3]; 4], fg: &RgbaImage) -> RgbaImage {
    compose_of(size,&colors,fg)
}
fn compose_of(size:u32,colors:&[[u8;3]],fg:&RgbaImage)->RgbaImage{
    let mut bg = gradient_of(size, colors);
    let w = (size as f32 * std::f32::consts::FRAC_1_SQRT_2).round() as u32;
    let (x, y) = fg.dimensions();
    let ratio = w as f32 / x.max(y).max(1) as f32;
    let mut icon = imageops::resize(
        fg,
        ((x as f32 * ratio) as u32).max(1),
        ((y as f32 * ratio) as u32).max(1),
        imageops::FilterType::Triangle,
    );
    // PreviewPainter clips the centred foreground to a 25% relative radius.
    let radius = w as f32 / 8.;
    let centre = vec2(icon.width() as f32, icon.height() as f32) / 2.;
    for (x, y, pixel) in icon.enumerate_pixels_mut() {
        let offset = (vec2(x as f32 + 0.5, y as f32 + 0.5) - centre).abs();
        let corner = (offset - Vec2::splat(w as f32 * 0.5 - radius)).max(Vec2::ZERO);
        pixel.0[3] = (pixel.0[3] as f32 * (radius + 0.5 - corner.length()).clamp(0., 1.)) as u8;
    }
    imageops::overlay(
        &mut bg,
        &icon,
        ((size - icon.width()) / 2) as i64,
        ((size - icon.height()) / 2) as i64,
    );
    bg
}

struct Builder {
    palette: [[u8; 3]; 4],
    samples: Vec<egui::TextureHandle>,
    fg: Option<Arc<RgbaImage>>,
    animation: Option<crate::ui::MediaContent>,
    poster: Option<egui::TextureHandle>,
    previous: Option<(egui::TextureHandle, Instant)>,
    preview: Option<egui::TextureHandle>,
    document: Option<i64>,
    item: Option<Item>,
    round: bool,
    color_count: usize,
    custom:Option<(Palette,usize,egui::TextureHandle)>,
    colors:Option<Box<colors::Editor>>,
    pending: Option<oneshot::Receiver<Result<crate::media::DecodedMedia, String>>>,
    initial: bool,
}
impl Builder {
    fn new(ctx: &egui::Context, palette_index: usize) -> Self {
        Self {
            samples: PALETTE
                .iter()
                .map(|c| assets::load_image(ctx, "userpic-swatch", gradient(60, *c)))
                .collect(),
            palette: PALETTE[palette_index],
            fg: None,
            animation: None,
            poster: None,
            previous: None,
            preview: None,
            document: None,
            item: None,
            round:false,
            color_count:4,
            custom:None,
            colors:None,
            pending: None,
            initial: true,
        }
    }

    fn choose(&mut self, ctx: &egui::Context, commands: &mut Vec<Command>, item: Item) {
        let id = item.doc.id();
        if self.document == Some(id) {
            return;
        }
        self.document = Some(id);
        self.item=Some(item.clone());
        let (reply, pending) = oneshot::channel();
        self.pending = Some(pending);
        commands.push(Command::AvatarSticker {
            item,
            side: (100. * ctx.pixels_per_point()).round().clamp(1., 256.) as u32,
            reply,
        });
    }
    fn show(
        &mut self,
        root: &egui::Ui,
        ui: &mut egui::Ui,
        panel: &mut EmojiPanelState,
        max_h: f32,
        error: &mut Option<String>,
    ) -> Option<Result<RgbaImage, ()>> {
        if let Some(rx) = &mut self.pending
            && let Some(result) = match rx.try_recv() {
                Ok(result) => Some(result),
                Err(oneshot::error::TryRecvError::Empty) => None,
                Err(oneshot::error::TryRecvError::Closed) => {
                    Some(Err("Не удалось открыть стикер".to_owned()))
                }
            }
        {
            self.pending = None;
            let id = self.document.expect("pending avatar has a document");
            match result.and_then(|media| panel.media.avatar_artwork(ui.ctx(), id, media)) {
                Ok((image, animation)) => {
                    self.fg = Some(image);
                    self.animation = animation;
                    self.poster = None;
                    *error = None;
                }
                Err(e) => {
                    self.document = None;
                    self.item = None;
                    self.fg=None;
                    self.animation=None;
                    self.poster=None;
                    *error = Some(e);
                }
            }
        }
        let (r, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), max_h.min(496.)), Sense::hover());
        ui.painter().rect_filled(r, 6., color("boxDividerBg"));
        let back = Rect::from_center_size(r.min + vec2(28., 28.), Vec2::splat(40.));
        mask(
            ui,
            "community-back",
            resource!("info/info_back"),
            back.center(),
            24.,
            color("windowFg"),
        );
        if ui
            .interact(back, ui.scope_id().with("back"), Sense::click())
            .clicked()
        {
            return Some(Err(()));
        }
        let save = Rect::from_center_size(r.right_top() + vec2(-60., 28.), vec2(98., 38.));
        let enabled = self.fg.is_some() && self.pending.is_none();
        ui.painter().text(
            save.center(),
            Align2::CENTER_CENTER,
            "Сохранить",
            crate::ui::theme::semibold(14.),
            color(if enabled {
                "windowFg"
            } else {
                "windowSubTextFg"
            }),
        );
        if enabled
            && ui
                .interact(save, ui.scope_id().with("save"), Sense::click())
                .clicked()
        {
            return self
                .fg
                .as_ref()
                .map(|fg|Ok(compose_of(SIDE,&self.palette[..self.color_count],fg)));
        }
        let at = r.center_top();
        let size = (r.height() - 330.).clamp(40., 100.);
        let pic = Rect::from_center_size(at + vec2(0., 36. + size / 2.), Vec2::splat(size));
        let transition = crate::ui::power::interface_duration(ui.ctx(), 0.150);
        let progress = self.previous.as_ref().map_or(1., |(_, start)| {
            if transition == 0. {
                1.
            } else {
                (start.elapsed().as_secs_f32() / transition).min(1.)
            }
        });
        if progress < 1.
            && let Some((tex, _)) = &self.previous
        {
            egui::Image::new(tex)
                .corner_radius(size * if self.round{0.5}else{0.3})
                .paint_at(ui, pic);
            ui.ctx().request_repaint();
        } else {
            self.previous = None;
        }
        let bg = self.preview.get_or_insert_with(|| {
            assets::load_image(ui.ctx(), "community-gradient", gradient_of(200,&self.palette[..self.color_count]))
        });
        egui::Image::new(&*bg)
            .corner_radius(size * if self.round{0.5}else{0.3})
            .tint(Color32::from_white_alpha((255. * progress) as u8))
            .paint_at(ui, pic);
        if self.animation.is_none()
            && self.poster.is_none()
            && let Some(fg) = &self.fg
        {
            self.poster = Some(assets::load_image(
                ui.ctx(),
                "community-emoji",
                (**fg).clone(),
            ));
        }
        let frame = self
            .animation
            .as_ref()
            .map(|anim| {
                let enabled = crate::ui::power::effective(ui.ctx()).panel_stickers;
                let (frame, delay) = anim.frame_with_loop(enabled, false);
                if let Some(delay) = delay {
                    ui.ctx().request_repaint_after(delay);
                }
                frame
            })
            .or(self.poster.as_ref());
        if let Some(frame) = frame {
            let side = (size * std::f32::consts::FRAC_1_SQRT_2).round();
            let dims = frame.size_vec2();
            let target = Rect::from_center_size(pic.center(), dims * (side / dims.max_elem()));
            let radius = (side / 8. - 0.5 * (side - target.size().min_elem())).max(0.);
            egui::Image::new(frame)
                .corner_radius(radius)
                .paint_at(ui, target);
        }
        if self.pending.is_some() && self.fg.is_none() {
            ui.put(pic, egui::Spinner::new());
        }
        let base = pic.bottom();
        for (y, t) in [
            (26., "Выберите фон"),
            (
                111.,
                error.as_deref().unwrap_or("Выберите стикер или эмодзи"),
            ),
        ] {
            ui.painter().text(
                pos2(r.center().x, base + y),
                Align2::CENTER_CENTER,
                t,
                FontId::proportional(13.),
                color("windowSubTextFg"),
            );
        }
        let strip =
            Rect::from_min_size(pos2(r.left() + 23., base + 42.), vec2(r.width() - 46., 47.));
        ui.painter().rect_filled(strip, 6., color("windowBg"));
        let step = (strip.width() - 18.) / 8.;
        for (i, c) in PALETTE.iter().enumerate() {
            let center = strip.left_center() + vec2(9. + step * (i as f32 + 0.5), 0.);
            let spot = Rect::from_center_size(center, Vec2::splat(step.min(30.)));
            if ui
                .interact(spot, ui.scope_id().with(i), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                if self.palette != *c || self.color_count!=4 {
                    self.palette = *c;
                    self.color_count=4;
                    self.previous = self.preview.take().map(|bg| (bg, Instant::now()));
                    ui.ctx().request_repaint();
                }
            }
            crate::ui::chats::paint_rounded_texture(
                ui.painter(),
                &self.samples[i],
                spot,
                15.into(),
            );
            let progress = ui.ctx().animate_bool_with_time(
                ui.scope_id().with(("chosen-color", i)),
                self.palette == *c && self.color_count==4,
                crate::ui::power::interface_duration(ui.ctx(), 0.12),
            );
            if progress > 0. {
                ui.painter().circle_stroke(
                    center,
                    spot.width() / 2. + 1.5 - 5.5 * progress,
                    Stroke::new(3., color("boxBg").gamma_multiply(progress)),
                );
            }
        }
        let plus = Rect::from_center_size(
            strip.right_center() - vec2(9. + step / 2., 0.),
            Vec2::splat(30.),
        );
        let add = ui
            .interact(plus, ui.scope_id().with("gradient"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let active=self.custom.as_ref().is_some_and(|(c,n,_)|*n==self.color_count&&self.palette[..*n]==c[..*n]);
        if let Some((palette,count,tex))=&self.custom{
            crate::ui::chats::paint_rounded_texture(ui.painter(), tex,plus,15.into());
            for dx in [-4.,0.,4.] {ui.painter().circle_filled(plus.center()+vec2(dx,0.),1.,color("boxBg"));}
            if active {ui.painter().circle_stroke(plus.center(),11.,Stroke::new(3.,color("boxBg")));}
            if add.clicked()&&!active{
                self.palette=*palette;
                self.color_count=*count;
                self.previous=self.preview.take().map(|bg|(bg,Instant::now()));
            }
        }else{
            mask(ui,"community-add",resource!("info/info_colors_add"),plus.center(),24.,color("menuIconFg"));
        }
        if add.clicked()&&(active||self.custom.is_none()){
            self.colors=Some(Box::new(colors::Editor::new(self.palette,self.color_count)));
        }
        if let Some(editor)=&mut self.colors&&let Some(commit)=editor.show(root){
            if commit {
                self.palette=editor.palette;
                self.color_count=editor.count;
                self.previous=self.preview.take().map(|bg|(bg,Instant::now()));
                self.custom=Some((self.palette,self.color_count,assets::load_image(ui.ctx(),"avatar-chosen-color",gradient_of(60,&self.palette[..self.color_count]))));
            }
            self.colors=None;
            ui.ctx().request_repaint();
        }
        let panel_rect = Rect::from_min_max(
            pos2(strip.left(), base + 127.),
            r.right_bottom() - vec2(23., 26.),
        );
        if panel_rect.height() > 80. {
            ui.painter().rect_filled(panel_rect, 6., color("windowBg"));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(panel_rect));
            child.shrink_clip_rect(panel_rect);
            if let Some(choice) = panel.avatar_picker(&mut child, panel_rect) {
                *error = None;
                self.initial = false;
                match choice {
                    EmojiChoice::Plain(index) => {
                        self.pending = None;
                        self.document = None;
                        self.item=None;
                        self.fg = emoji::active_cell(ui.ctx(),index).map(Arc::new);
                        self.animation = None;
                        self.poster = None;
                    }
                    EmojiChoice::Custom(item) => {
                        self.choose(ui.ctx(), &mut panel.media.commands, item);
                    }
                }
                ui.ctx().request_repaint();
            }
        }
        None
    }
}

use crate::ui::avatar_crop::Crop;

#[cfg(windows)]
fn mirrored_frame(img: &egui::ColorImage) -> RgbaImage {
    RgbaImage::from_fn(img.width() as u32, img.height() as u32, |x, y| {
        image::Rgba(img[(img.width() - 1 - x as usize, y as usize)].to_array())
    })
}

enum Page {
    Emoji(Builder),
    Crop(Crop),
    #[cfg(windows)]
    Camera,
}

pub(in crate::ui) enum PhotoSource { File, Clipboard, Public }
#[derive(Default)]
pub(in crate::ui) struct Photo {
    pub jpeg: Option<Arc<[u8]>>,
    pub markup:Option<grammers_tl_types::enums::VideoSize>,
    pub captured:Option<RgbaImage>,
    pub profile_shelf:Option<Shelf>,
    pub menu_anchor:Option<egui::Pos2>,
    preview: Option<egui::TextureHandle>,
    pub error: Option<String>,
    page: Option<Page>,
    file: Option<mpsc::Receiver<anyhow::Result<Option<RgbaImage>>>>,
    #[cfg(windows)]
    camera: Option<String>,
    #[cfg(windows)]
    devices: Option<mpsc::Receiver<Vec<crate::media::camera::Camera>>>,
    #[cfg(windows)]
    sources: Vec<crate::media::camera::Camera>,
    #[cfg(windows)]
    live: Option<crate::ui::settings_media::PhotoCamera>,
    clipboard: bool,
    default_background: Option<egui::TextureHandle>,
    menu_visible: bool,
    emoji_order: Vec<usize>,
    emoji_cursor: usize,
    emoji_index: usize,
    color_index: usize,
    menu_background: Option<egui::TextureHandle>,
    menu_previous: Option<egui::TextureHandle>,
    menu_art: Option<crate::ui::MediaContent>,
    next_emoji: f64,
}

fn card(ui: &egui::Ui, r: Rect, scale: f32, round: f32, degrees: f32, alpha: f32) {
    let side = r.width() * scale;
    let radius = side * round;
    let pivot = r.min + vec2(0., r.height() * 0.75);
    let rot = egui::emath::Rot2::from_angle(degrees.to_radians());
    let center = vec2(side / 2., radius - side / 2.);
    let points = (0..32)
        .map(|i| {
            let a = std::f32::consts::FRAC_PI_2 * (i / 8) as f32;
            let direction = Vec2::angled(a + std::f32::consts::FRAC_PI_4);
            let corner = direction * std::f32::consts::SQRT_2 * (side / 2. - radius);
            pivot
                + rot
                    * (center
                        + corner
                        + radius
                            * Vec2::angled(a + (i % 8) as f32 * std::f32::consts::FRAC_PI_2 / 7.))
        })
        .collect::<Vec<_>>();
    let bg = color("windowBg");
    ui.painter().add(egui::Shape::convex_polygon(
        points,
        bg.lerp_to_gamma(color("windowSubTextFg"), alpha),
        Stroke::new(1.5, bg),
    ));
}

impl Photo {
    pub fn prepare(&mut self, _ctx: &egui::Context, _camera: Option<String>) {
        #[cfg(windows)]
        {
            self.camera = _camera;
            let (tx, rx) = mpsc::channel();
            self.devices = Some(rx);
            let ctx = _ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(crate::media::camera::list().unwrap_or_default());
                ctx.request_repaint();
            });
        }
    }
    pub fn editing(&self) -> bool {
        self.page.is_some()
    }
    pub fn busy(&self) -> bool {
        self.file.is_some()
    }
    pub fn builder_open(&self) -> bool {
        matches!(self.page, Some(Page::Emoji(_)))
    }
    pub fn cancel(&mut self, panel: &mut EmojiPanelState) {
        #[cfg(windows)]
        if matches!(self.page, Some(Page::Crop(_))) && self.live.is_some() {
            self.page = Some(Page::Camera);
            return;
        }
        self.finish(panel);
    }
    fn finish(&mut self, panel: &mut EmojiPanelState) {
        #[cfg(windows)]
        {
            self.live = None;
        }
        if self.builder_open() {
            panel.close_avatar_picker();
        }
        self.page = None;
    }
    fn start_file(&mut self, ctx: &egui::Context, from_clipboard: bool) {
        let (tx, rx) = mpsc::channel();
        self.file = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = (|| -> anyhow::Result<Option<RgbaImage>> {
                if from_clipboard {
                    let image = arboard::Clipboard::new()?.get_image()?;
                    return Ok(Some(
                        RgbaImage::from_raw(
                            image.width as u32,
                            image.height as u32,
                            image.bytes.into_owned(),
                        )
                        .ok_or_else(|| anyhow::anyhow!("Нет изображения"))?,
                    ));
                }
                let Some(path) = rfd::FileDialog::new()
                    .add_filter("Изображения", &["jpg", "jpeg", "png", "webp", "bmp"])
                    .pick_file()
                else {
                    return Ok(None);
                };
                let image = image::ImageReader::open(path)?
                    .with_guessed_format()?
                    .decode()?;
                Ok(Some(image.into_rgba8()))
            })();
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    pub fn prepare_emoji(&mut self, ui: &egui::Ui, panel: &mut EmojiPanelState) {
        let media = &mut panel.media;
        if !self.menu_visible
            && !matches!(self.page, Some(Page::Emoji(Builder { initial: true, .. })))
        {
            return;
        }
        let shelf=self.profile_shelf.unwrap_or(Shelf::GroupPhoto);
        media.request(shelf);
        let Some(items) = media
            .items(shelf)
            .filter(|items| !items.is_empty())
        else {
            return;
        };
        let now = ui.input(|i| i.time);
        use std::hash::{BuildHasher, RandomState};
        if self.emoji_order.len() != items.len() {
            let seed = RandomState::new();
            self.emoji_order = (0..items.len()).collect();
            self.emoji_order
                .sort_by_cached_key(|index| seed.hash_one(index));
            self.emoji_cursor = 0;
            self.emoji_index = self.emoji_order[0];
        }
        if self.menu_visible && now >= self.next_emoji {
            let next = self.emoji_order[self.emoji_cursor];
            let candidate = &items[next];
            // Keep the previous artwork on screen until the next one is ready.
            if let Some(art) = media.menu_artwork(candidate.doc.id()) {
                self.emoji_index = next;
                let color = RandomState::new().hash_one(next) as usize % PALETTE.len();
                if self.menu_art.is_some() && self.color_index != color {
                    self.color_index = color;
                    self.menu_previous = self.menu_background.take();
                }
                self.menu_art = Some(art);
                self.next_emoji = now + 1.5;
                self.emoji_cursor = (self.emoji_cursor + 1) % items.len();
            } else if media.preview_failed(candidate.doc.id()) {
                self.emoji_cursor = (self.emoji_cursor + 1) % items.len();
                self.next_emoji = now + 1.5;
            }
        }
        let item = items[self.emoji_index].clone();
        let upcoming = items[self.emoji_order[self.emoji_cursor]].clone();
        if let Some(Page::Emoji(builder)) = &mut self.page {
            if builder.initial {
                builder.initial = false;
                builder.choose(ui.ctx(), &mut media.commands, item);
            }
        } else if self.menu_visible {
            media.request_preview(&upcoming);
            if self.next_emoji > now {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(
                        self.next_emoji - now,
                    ));
            }
        }
        self.menu_visible = false;
    }
    fn poll_camera(&mut self) {
        #[cfg(windows)]
        if let Some(available) = self.devices.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.sources = available;
            self.devices = None;
        }
    }
    pub fn button(&mut self, ui: &mut egui::Ui, panel: &EmojiPanelState, r: Rect) {
        self.poll_camera();
        if let Some(result) = self.file.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.file = None;
            match result {
                Ok(Some(image)) => {
                    self.page = Some(Page::Crop(Crop::new(ui.ctx(), image)));
                    ui.ctx().request_repaint();
                }
                Ok(None) => {}
                Err(_) => self.error = Some("Не удалось открыть фотографию".into()),
            }
        }
        let resp = ui
            .interact(
                r,
                ui.scope_id().with("community-photo"),
                if self.busy() {
                    Sense::hover()
                } else {
                    Sense::click()
                },
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        card(ui, r, 0.7, 0.16, -16., 0.3);
        card(ui, r, 0.82, 0.22, -9., 0.5);
        ui.painter()
            .rect_filled(r.expand(1.5), 23., color("windowBg"));
        if let Some(tex) = &self.preview {
            crate::ui::chats::paint_rounded_texture(ui.painter(), tex, r, 22.into());
            if resp.hovered() {
                ui.painter()
                    .rect_filled(r, 22., Color32::from_black_alpha(102));
            }
        } else {
            let tex = self.default_background.get_or_insert_with(|| {
                let top = color("historyPeer4UserpicBg");
                let bottom = color("historyPeer4UserpicBg2");
                let image = RgbaImage::from_fn(144, 144, |_, y| {
                    image::Rgba(top.lerp_to_gamma(bottom, y as f32 / 143.).to_array())
                });
                assets::load_image(ui.ctx(), "community-new-photo", image)
            });
            crate::ui::chats::paint_rounded_texture(ui.painter(), tex, r, 22.into());
        }
        if self.preview.is_none() || resp.hovered() {
            let icon = assets::load_adaptive_mask(
                ui.ctx(),
                "community-camera",
                resource!("new_chat_photo"),
            );
            assets::paint_icon(
                ui.painter(),
                &icon,
                Rect::from_min_size(r.min + vec2(21., 23.), vec2(30., 27.)),
                color("activeButtonFg"),
            );
        }
        if resp.clicked() {
            self.begin_menu();
        }
        self.menu_visible = false;
        egui::Popup::menu(&resp)
            .open_memory(resp.clicked().then_some(egui::SetOpenCommand::Bool(true)))
            .at_pointer_fixed()
            .width(174.)
            .frame(crate::ui::history_menu::history_popup_frame())
            .show(|ui| {
                ui.set_width(if self.clipboard { 224. } else { 174. });
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                if menu_entry(ui, "Файл", "community-file", resource!("menu/image")) {
                    ui.close();
                    self.start_file(ui.ctx(), false);
                }
                #[cfg(windows)]
                if !self.sources.is_empty()
                    && menu_entry(ui, "Камера", "community-cam", resource!("menu/photo_set"))
                {
                    ui.close();
                    self.live = Some(crate::ui::settings_media::PhotoCamera::new(
                        self.sources.clone(),
                        self.camera.clone(),
                    ));
                    self.page = Some(Page::Camera);
                    ui.ctx().request_repaint();
                }
                if self.clipboard
                    && menu_entry(
                        ui,
                        "Вставить из буфера обмена",
                        "community-clipboard",
                        resource!("menu/image"),
                    )
                {
                    ui.close();
                    self.start_file(ui.ctx(), true);
                }
                self.emoji_action(ui,panel);
            });
    }
    fn begin_menu(&mut self) {
        self.error = None;
        self.emoji_order.clear();
        self.menu_art = None;
        self.menu_background = None;
        self.menu_previous = None;
        self.color_index = std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), ())
            as usize
            % PALETTE.len();
        self.next_emoji = 0.;
        self.clipboard = crate::ui::settings_profile::photo::clipboard_image_available();
    }
    fn emoji_action(&mut self,ui:&mut egui::Ui,panel:&EmojiPanelState) {
        if !self.menu_visible {
            self.menu_visible = true;
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(1500));
        }
        let (rect, resp) =
            ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(rect, 4., color("windowBgOver"));
        }
        let center = rect.left_center() + vec2(if self.profile_shelf.is_some(){27.}else{23.}, 0.);
        let bg = self.menu_background.get_or_insert_with(|| {
            assets::load_image(
                ui.ctx(),
                "community-menu-gradient",
                gradient(44, PALETTE[self.color_index]),
            )
        });
        let tile = Rect::from_center_size(center, Vec2::splat(22.));
        let duration = crate::ui::power::interface_duration(ui.ctx(), 0.150);
        let mut alpha = 1.;
        if let (Some(previous), Some(art)) = (&self.menu_previous, &self.menu_art) {
            if duration > 0. && art.started.elapsed().as_secs_f32() < duration {
                egui::Image::new(previous)
                    .corner_radius(if self.profile_shelf.is_some(){11.}else{7.})
                    .paint_at(ui, tile);
                alpha = art.started.elapsed().as_secs_f32() / duration;
                ui.ctx().request_repaint();
            } else {
                self.menu_previous = None;
            }
        }
        egui::Image::new(&*bg)
            .corner_radius(if self.profile_shelf.is_some(){11.}else{7.})
            .tint(Color32::from_white_alpha((alpha * 255.) as u8))
            .paint_at(ui, tile);
        if let Some(art) = &self.menu_art {
            let animate = panel.media.animate_avatar()
                && crate::ui::power::effective(ui.ctx()).panel_stickers;
            let (frame, delay) = art.frame_with_loop(animate, false);
            let size = frame.size_vec2();
            egui::Image::new(frame).corner_radius(2.).paint_at(
                ui,
                Rect::from_center_size(center, size * (16. / size.max_elem())),
            );
            if let Some(delay) = delay {
                ui.ctx().request_repaint_after(delay);
            }
        }
        ui.painter().text(
            rect.left_center() + vec2(if self.profile_shelf.is_some(){54.}else{50.}, 0.),
            Align2::LEFT_CENTER,
            "Выбрать эмодзи",
            FontId::proportional(13.),
            color("windowFg"),
        );
        if resp.clicked() || (self.profile_shelf.is_some() && resp.secondary_clicked()) {
            self.menu_visible = false;
            ui.close();
            let mut builder=Builder::new(ui.ctx(), self.color_index);
            builder.round=self.profile_shelf.is_some();
            self.page = Some(Page::Emoji(builder));
            ui.ctx().request_repaint();
        }
    }

    pub fn profile_popup(&mut self,button:&egui::Response,open:bool,main:bool,images_only:bool,contact:bool,panel:&EmojiPanelState)->Option<PhotoSource>{
        let mut action=None;
        self.poll_camera();
        if open {
            self.begin_menu();
            self.profile_shelf=Some(if main{Shelf::ProfilePhoto}else{Shelf::GroupPhoto});
            self.menu_anchor=Some(button.interact_pointer_pos().unwrap_or(button.rect.center())+vec2(5.,0.));
        }
        let anchor=self.menu_anchor?;
        let width=if contact{187.}else if main{238.}else if self.clipboard{212.}else{174.};
        self.menu_visible=false;
        let popup=egui::Popup::menu(button)
            .open_memory(open.then_some(egui::SetOpenCommand::Bool(true)))
            .at_position(anchor)
            .align(egui::RectAlign::BOTTOM_START)
            .width(width)
            .frame(crate::ui::history_menu::history_popup_frame())
            .show(|ui|{
                ui.set_width(width);
                ui.spacing_mut().item_spacing=Vec2::ZERO;
                let row=|ui:&mut egui::Ui,text:&str,key,resource|{
                    let (r,response)=ui.allocate_exact_size(vec2(ui.available_width(),34.),Sense::click());
                    if response.hovered(){ui.painter().rect_filled(r,0.,color("windowBgOver"));}
                    mask(ui,key,resource,r.left_center()+vec2(27.,0.),24.,color("menuIconFgOver"));
                    ui.painter().text(r.left_center()+vec2(54.,0.),Align2::LEFT_CENTER,text,FontId::proportional(13.),color("windowFg"));
                    // Like Ui::Menu::Action, accept either button on a row.
                    // The camera that opens the menu stays primary-only.
                    response.clicked() || response.secondary_clicked()
                };
                if row(ui,if contact{"Фотография"}else if images_only{"Файл"}else{"Фото или видео"},"avatar-file",resource!("menu/image")){
                    action=Some(PhotoSource::File);ui.close();
                }
                #[cfg(windows)]
                if !contact&&!self.sources.is_empty()&&row(ui,"Камера","avatar-camera",resource!("menu/photo_set")){
                    ui.close();
                    self.live=Some(crate::ui::settings_media::PhotoCamera::new(self.sources.clone(),self.camera.clone()));
                    self.page=Some(Page::Camera);
                }
                if self.clipboard&&row(ui,if contact{"Из буфера обмена"}else{"Вставить из буфера"},"avatar-clipboard",resource!("menu/image")){
                    action=Some(PhotoSource::Clipboard);ui.close();
                }
                self.emoji_action(ui,panel);
                if main&&row(ui,"Добавить публичное фото","avatar-public",resource!("menu/profile")){
                    action=Some(PhotoSource::Public);ui.close();
                }
            });
        if popup.is_none()||action.is_some()||self.editing(){self.menu_anchor=None;self.menu_visible=false;}
        action
    }
    fn save(&mut self, ctx: &egui::Context, rgb: RgbaImage) {
        let mut bytes = Vec::new();
        let rgb = image::DynamicImage::ImageRgba8(rgb);
        if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, if self.profile_shelf.is_some(){87}else{88})
            .encode_image(&rgb.to_rgb8())
            .is_err()
        {
            self.error = Some("Не удалось сохранить фотографию".into());
            return;
        }
        self.preview = Some(assets::load_image(
            ctx,
            "community-preview",
            rgb.thumbnail(144, 144).into_rgba8(),
        ));
        self.jpeg = Some(bytes.into());
        self.error = None;
    }
    pub fn edit(&mut self, root: &egui::Ui, ui: &mut egui::Ui, panel: &mut EmojiPanelState, max_h: f32) {
        if self.builder_open(){panel.media.avatar_shelf=self.profile_shelf;}
        let result = match &mut self.page {
            Some(Page::Emoji(b)) => b.show(root, ui, panel, max_h, &mut self.error),
            Some(Page::Crop(c)) => c.show(ui, max_h,false),
            #[cfg(windows)]
            Some(Page::Camera) => {
                let Some(cam) = self.live.as_mut() else {
                    self.page = None;
                    return;
                };
                heading(ui, "Камера", 48.);
                if let Err(err) = cam.show(ui, max_h - 162.) {
                    self.error = Some(err);
                    self.finish(panel);
                    return;
                }
                let frame = cam.frame();
                let mut out = None;
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 54.),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        ui.add_space(10.);
                        if group::footer(ui, "Продолжить", frame.is_some())
                            && let Some(img) = frame
                        {
                            out = Some(Ok(mirrored_frame(img)));
                        } else if group::footer(ui, "Отмена", true) {
                            out = Some(Err(()));
                        }
                    },
                );
                if let Some(Ok(rgba)) = out {
                    if self.profile_shelf.is_some(){
                        self.captured=Some(rgba);
                        self.finish(panel);
                    }else{
                        self.page = Some(Page::Crop(Crop::new(ui.ctx(), rgba)));
                    }
                    return;
                }
                out
            }
            None => None,
        };
        if let Some(result) = result {
            if let Ok(img) = result {
                self.markup=match &self.page{
                    Some(Page::Emoji(b)) if self.profile_shelf.is_some() && panel.media.animate_avatar()=>
                        b.item.as_ref().and_then(|item|crate::telegram::settings_profile::photo::markup(item,&b.palette[..b.color_count])),
                    _=>None,
                };
                self.finish(panel);
                self.save(ui.ctx(), img);
            } else {
                self.cancel(panel);
            }
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn mirror_is_applied_once_and_crop_cancel_returns_to_device() {
        let ctx = egui::Context::default();
        let mut panel = EmojiPanelState::default();
        let mut two = egui::ColorImage::filled([2, 1], Color32::BLUE);
        two[(1, 0)] = Color32::RED;
        let image = mirrored_frame(&two);
        assert_eq!(image.get_pixel(0, 0).0, Color32::RED.to_array());
        assert_eq!(image.get_pixel(1, 0).0, Color32::BLUE.to_array());
        let mut photo = Photo {
            live: Some(crate::ui::settings_media::PhotoCamera::new(vec![], None)),
            page: Some(Page::Crop(Crop::new(&ctx, image))),
            ..Default::default()
        };
        photo.cancel(&mut panel);
        assert!(matches!(photo.page, Some(Page::Camera)));
        photo.cancel(&mut panel);
        assert!(photo.live.is_none() && !photo.editing() && photo.jpeg.is_none());
    }

    #[test]
    fn avatar_reselect_and_palette_do_not_restart_or_accept_late_frames() {
        let ctx = egui::Context::default();
        let mut b = Builder::new(&ctx, 0);
        let mut commands = Vec::new();
        let item = crate::telegram::stickers::test_item;
        b.choose(&ctx, &mut commands, item(12));
        b.palette = PALETTE[1];
        b.choose(&ctx, &mut commands, item(12));
        assert_eq!(commands.len(), 1);
        let Command::AvatarSticker { reply, side, .. } = commands.pop().unwrap() else {
            panic!()
        };
        assert_eq!(side, 100);
        assert!(!reply.is_closed());
        b.choose(&ctx, &mut commands, item(14));
        assert!(reply.is_closed());
        let Command::AvatarSticker { reply, .. } = commands.pop().unwrap() else {
            panic!()
        };
        drop(b);
        assert!(reply.is_closed());
    }

    #[test]
    fn profile_preview_preserves_the_selected_palette_and_masks_square_edges() {
        let ctx = egui::Context::default();
        let b = Builder::new(&ctx, 2);
        assert_eq!(b.palette, PALETTE[2]);
        let bg = gradient(100, b.palette);
        let solid = RgbaImage::from_pixel(30, 30, image::Rgba([71, 8, 55, 255]));
        let result = compose(100, b.palette, &solid);
        assert_eq!(result.get_pixel(14, 14), bg.get_pixel(14, 14));
        assert_eq!(result.get_pixel(50, 50), solid.get_pixel(0, 0));
        assert!(bg.get_pixel(50, 5)[0] > bg.get_pixel(50, 95)[0]);
    }

    #[test]
    fn bounds_and_photo_are_local_until_confirmed() {
        let ctx = egui::Context::default();
        let mut crop = Crop::new(&ctx, RgbaImage::new(800, 400));
        assert_eq!(crop.bounds(), (200, 0, 400));
        crop.center = vec2(-1., 2.);
        crop.zoom = 2.;
        assert_eq!(crop.bounds(), (0, 200, 200));
        let image = compose(
            SIDE,
            PALETTE[4],
            &RgbaImage::from_pixel(20, 20, image::Rgba([1, 15, 186, 255])),
        );
        assert_eq!(image.get_pixel(320, 320).0, [1, 15, 186, 255]);
        let mut draft = Draft::default();
        draft.photo.save(&ctx, image);
        draft.name = "Demo".into();
        draft.advance();

        let Some(Community::CreateCommunity {
            photo: Some(bytes), ..
        }) = draft.action(Step::Visibility, None, &[])
        else {
            panic!()
        };
        let encoded = image::load_from_memory(&bytes).unwrap();
        assert_eq!((encoded.width(), encoded.height()), (640, 640));
        assert!(draft.photo.preview.is_some());
    }
}

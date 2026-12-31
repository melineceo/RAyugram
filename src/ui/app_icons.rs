//! AyuAssets::CreateImage, IconPicker and the 32 px Window::GenerateCounterLayer.
use super::theme::color;
use eframe::egui::{self, Color32, Rect, Sense, Vec2, vec2};
use resvg::tiny_skia as sk;
#[cfg(windows)]
mod catalog;

macro_rules! logo {
    ($key:literal, $ext:literal) => {
        (
            $key,
            include_bytes!(concat!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/art/ayu/",
                $key,
                "/app.",
                $ext
            )),
        )
    };
}

// Keep the persistent default key so existing default profiles follow the EXE.
// Custom choices keep their names, including the original AyuGram artwork.
const APP_ICO: &[u8] = include_bytes!("../../assets/brand/cosmos/07-veil-andromeda.ico");

// Only the bundled artwork is read here. Its small frames have already
// been rendered from the master at each Windows taskbar / tray size.
fn packaged_frame(side: u32) -> Option<&'static [u8]> {
    let n = u16::from_le_bytes([APP_ICO[4], APP_ICO[5]]) as usize;
    let entry = APP_ICO[6..].chunks_exact(16).take(n).find(|e| {
        let size = if e[0] == 0 { 256 } else { u32::from(e[0]) };
        size == side && e[0] == e[1]
    })?;
    let len = u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize;
    let start = u32::from_le_bytes(entry[12..16].try_into().ok()?) as usize;
    APP_ICO.get(start..start.checked_add(len)?)
}

pub(super) fn app_png() -> &'static [u8] {
    packaged_frame(256).expect("embedded 256 px application icon")
}
const CLASSIC: &str = "ayugram";
const ORBIT: &str = "orbit";
const COLUMNS: usize = 4;

const ICONS: &[(&str, &[u8])] = &[
    ("default", APP_ICO),
    logo!("alt", "svg"),
    logo!("discord", "svg"),
    logo!("spotify", "svg"),
    logo!("extera", "svg"),
    logo!("nothing", "svg"),
    logo!("bard", "svg"),
    logo!("yaplus", "svg"),
    logo!("win95", "png"),
    logo!("chibi", "png"),
    logo!("chibi2", "png"),
    logo!("extera2", "svg"),
    (ORBIT, include_bytes!("../../assets/brand/orbit.svg")),
    (
        CLASSIC,
        include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/art/ayu/default/app.svg"),
    ),
];

fn index(key: &str) -> usize {
    ICONS
        .iter()
        .position(|(name, _)| *name == key)
        .unwrap_or_default()
}

fn raster(i: usize, side: u32) -> sk::Pixmap {
    let mut out = sk::Pixmap::new(side, side).unwrap();
    let (name, full) = ICONS[i];
    let bytes = if name == "default" {
        let frame = packaged_frame(side).unwrap_or_else(app_png);
        if frame.starts_with(&40u32.to_le_bytes()) {
            // The 16–48px Windows DIBs are bottom-up BGRA, followed by
            // a 1-bit fallback mask. Use the full per-pixel alpha instead.
            let stride = side as usize * 4;
            let rows = frame[40..40 + side as usize * stride].chunks_exact(stride);
            for (row, src) in out.pixels_mut().chunks_exact_mut(side as usize).zip(rows.rev()) {
                for (p, bgra) in row.iter_mut().zip(src.chunks_exact(4)) {
                    *p = sk::ColorU8::from_rgba(bgra[2], bgra[1], bgra[0], bgra[3]).premultiply();
                }
            }
            return out;
        }
        frame
    } else if name == ORBIT && side <= 32 {
        include_bytes!("../../assets/brand/orbit-small.svg").as_slice()
    } else {
        full
    };
    if bytes.starts_with(b"\x89PNG") {
        let rgba = image::load_from_memory(bytes)
            .expect("embedded AyuGram logo")
            .resize_exact(side, side, image::imageops::FilterType::Lanczos3)
            .to_rgba8();
        for (p, src) in out.pixels_mut().iter_mut().zip(rgba.pixels()) {
            let [r, g, b, a] = src.0;
            *p = sk::ColorU8::from_rgba(r, g, b, a).premultiply();
        }
    } else {
        let tree = resvg::usvg::Tree::from_data(bytes, &Default::default())
            .expect("embedded AyuGram vector logo");
        let size = side as f32;
        resvg::render(
            &tree,
            sk::Transform::from_scale(size / tree.size().width(), size / tree.size().height()),
            &mut out.as_mut(),
        );
        if name == ORBIT {
            // Both Orbit SVGs have a transparent silhouette and a lit outer rim.
            return out;
        }
        let mut mask = sk::Mask::new(side, side).unwrap();
        let radius = size / 2.;
        let circle = sk::PathBuilder::from_circle(radius, radius, radius).unwrap();
        mask.fill_path(
            &circle,
            sk::FillRule::Winding,
            true,
            sk::Transform::identity(),
        );
        out.apply_mask(&mask);
    }
    out
}

pub(super) fn draw(ui: &egui::Ui, name: &str, rect: Rect) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let i = index(name);
    let pixels = (rect.width() * ui.ctx().pixels_per_point())
        .round()
        .clamp(1., 512.) as u32;
    let id = egui::Id::unique(("ayu-logo", i, pixels));
    let texture = ui
        .data(|d| d.get_temp::<egui::TextureHandle>(id))
        .unwrap_or_else(|| {
            let side = pixels as usize;
            let logo = raster(i, pixels);
            let image = egui::ColorImage::from_rgba_premultiplied([side, side], logo.data());
            let handle = ui
                .ctx()
                .load_texture(ICONS[i].0, image, egui::TextureOptions::LINEAR);
            ui.data_mut(|d| d.insert_temp(id, handle.clone()));
            handle
        });
    egui::Image::new(&texture).paint_at(ui, rect);
}

pub(super) fn picker(ui: &mut egui::Ui, current: &mut String) -> bool {
    let w = ui.available_width();
    let cell = ((w - 44.) / COLUMNS as f32).floor();
    let rows = ICONS.len().div_ceil(COLUMNS);
    let height = 10. + cell * (rows - 1) as f32 + 72. + 8.;
    let (bounds, _) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
    let mut changed = false;
    for (i, &(name, _)) in ICONS.iter().enumerate() {
        let start = bounds.min
            + vec2(
                22. + ((cell - 64.) / 2.).floor() + (i % COLUMNS) as f32 * cell,
                10. + (i / COLUMNS) as f32 * cell,
            );
        let rect = Rect::from_min_size(start, Vec2::splat(64.));
        let id = ui.scope_id().with(("icon-choice", i));
        let r = ui.interact(rect, id, Sense::click());
        if (r.is_pointer_button_down_on() && ui.input(|input| input.pointer.any_pressed())
            || r.clicked()
            || r.secondary_clicked())
            && index(current) != i
        {
            *current = name.into();
            changed = true;
        }
        let opacity =
            ui.ctx()
                .animate_bool_with_time_and_easing(id, index(current) == i, 0.2, |t| {
                    1. - (1. - t).powi(3)
                });
        if opacity > 0. {
            ui.painter().rect_filled(
                rect.translate(Vec2::splat(4.)).expand(2.),
                12.,
                color("boxDividerBg").gamma_multiply(opacity),
            );
        }
        draw(ui, name, rect.translate(Vec2::splat(4.)).shrink(4.));
    }
    changed
}

fn counter_text(n: usize) -> String {
    if n >= 1000 {
        format!("..{:02}", n % 100)
    } else {
        n.to_string()
    }
}

fn badge(icon: &mut sk::Pixmap, label: &str, bg: Color32, fg: Color32) {
    draw_badge(icon,label,bg,fg,false)
}

fn draw_badge(icon: &mut sk::Pixmap, label: &str, bg: Color32, fg: Color32, tray:bool) {
    let (size, delta, radius): (f32, f32, f32) = match (tray,label.len()) {
        (true, 1) => (32.,8.,16.),
        (true, _) => (32.,4.,12.),
        (false, 1) => (22., 9., 16.),
        (false, 2) => (20., 4., 14.),
        _ => (16., 2., 8.),
    };
    let Some(text) = super::text_outline::text_path(
        label,
        size,
        include_bytes!("../../assets/fonts/OpenSans-Regular.ttf"),
    ) else {
        return;
    };
    let scale = icon.width() as f32 / 64.;
    let b = text.bounds();
    let (w, h) = (
        (b.width() + 2. * delta + 2.).min(if tray {64.} else {32.}),
        (size * 1.36_f32).round(),
    );
    let r = radius.min(w / 2.).min(h / 2.);
    let mut path = sk::PathBuilder::new();
    path.move_to(r, 0.);
    path.line_to(w - r, 0.);
    path.quad_to(w, 0., w, r);
    path.line_to(w, h - r);
    path.quad_to(w, h, w - r, h);
    path.line_to(r, h);
    path.quad_to(0., h, 0., h - r);
    path.line_to(0., r);
    path.quad_to(0., 0., r, 0.);
    path.close();
    let mut fill = |path: &sk::Path, c: Color32, x: f32, y: f32| {
        let mut paint = sk::Paint::default();
        paint.set_color_rgba8(c.r(), c.g(), c.b(), c.a());
        let matrix =
            sk::Transform::from_scale(scale, scale).pre_translate(64. - w + x, 64. - h + y);
        icon.fill_path(path, &paint, sk::FillRule::Winding, matrix, None);
    };
    fill(&path.finish().unwrap(), bg, 0., 0.);
    fill(
        &text,
        fg,
        (w - b.width()) / 2. - b.left(),
        (h - b.height()) / 2. - b.top(),
    );
}

/// The notification area uses a separate 16px counter (tray_win.cpp),
/// not the small version of the window / taskbar badge.
#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TrayImage {
    index:usize, side:u32, dark:Option<bool>, count:usize, bg:Color32, fg:Color32,
}

#[cfg(windows)]
impl TrayImage {
    pub fn new(name:&str,side:u32,dark:Option<bool>,unread:usize,muted:bool)->Self {
        Self {
            index: if dark.is_some(){0}else{index(name)},
            side:side.clamp(12,128), dark,
            count: if dark.is_some(){usize::from(unread!=0)}else if unread>=100{100+unread%10}else{unread},
            bg:color(if muted {"trayCounterBgMute"} else {"trayCounterBg"}),
            fg:color("trayCounterFg"),
        }
    }
    pub fn pixels(self)->sk::Pixmap{
        let Some(dark)=self.dark else {
            let mut out=raster(self.index,self.side);
            if self.count>0 {
                let text=if self.count<100 {self.count.to_string()}else{format!("..{}",self.count%10)};
                draw_badge(&mut out,&text,self.bg,self.fg,true);
            }
            return out;
        };
        let mut out=sk::Pixmap::new(self.side,self.side).unwrap();
        let tree=resvg::usvg::Tree::from_data(include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/tray_monochrome.svg"),&Default::default()).expect("AyuGram monochrome tray resource");
        let scale=self.side as f32/16.;
        resvg::render(&tree,sk::Transform::from_scale(scale,scale), &mut out.as_mut());
        for p in out.pixels_mut() {
            let a=p.alpha();
            *p=if dark {sk::ColorU8::from_rgba(255,255,255,a)} else {
                sk::ColorU8::from_rgba(0,0,0,((u16::from(a)*228+127)/255) as u8)
            }.premultiply();
        }
        if self.count!=0 {
            let mut paint=sk::Paint::default();
            let c=self.bg;
            paint.set_color_rgba8(c.r(),c.g(),c.b(),c.a());
            // QPainter uses the rectangle (1.7, 9.5, 4.4, 4.4).
            let dot=sk::PathBuilder::from_circle(3.9,11.7,2.2).unwrap();
            out.fill_path(&dot,&paint,sk::FillRule::Winding,sk::Transform::from_scale(scale,scale),None);
        }
        out
    }
}

// MainWindow::updateTaskbarAndIconCounters gives Explorer an unbadged
// large icon and a separate counter. Hosts without overlays need both
// composited in the lower right corner, unlike Shell_NotifyIcon.
#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TaskbarImage {
    base: TrayImage,
    count: usize,
}

#[cfg(windows)]
impl TaskbarImage {
    pub fn new(name: &str, side: u32, count: usize, muted: bool) -> Self {
        Self { base: TrayImage::new(name, side, None, 0, muted), count }
    }

    pub fn shell_index(self) -> usize {
        let name = ICONS[self.base.index].0;
        catalog::WINDOWS_ICONS.iter().position(|&(key, _)| key == name).unwrap_or_default()
    }

    pub fn logo(self, embed_count: bool) -> sk::Pixmap {
        let mut out = self.base.pixels();
        if embed_count && self.count != 0 {
            badge(&mut out, &counter_text(self.count), self.base.bg, self.base.fg);
        }
        out
    }

    pub fn overlay(self) -> Option<sk::Pixmap> {
        if self.count == 0 { return None; }
        let half = self.base.side / 2;
        let mut layer = sk::Pixmap::new(half * 2, half * 2)?;
        badge(&mut layer, &counter_text(self.count), self.base.bg, self.base.fg);
        layer.clone_rect(sk::IntRect::from_xywh(half as i32, half as i32, half, half)?)
    }
}

pub(crate) fn update_window(ctx: &egui::Context, name: &str, unread: usize, muted: bool) {
    let i = index(name);
    let bg = color(if muted {
        "trayCounterBgMute"
    } else {
        "trayCounterBg"
    });
    let fg = color("trayCounterFg");
    let id = egui::Id::unique("ayu-window-icon");
    let state = (i, unread, bg, fg);
    if ctx.data(|d| d.get_temp::<(usize, usize, Color32, Color32)>(id)) == Some(state) {
        return;
    }
    // winit updates ICON_SMALL. The native tray host owns ICON_BIG.
    #[cfg(windows)]
    let icon = TrayImage::new(name, 32, None, unread, muted).pixels();
    #[cfg(not(windows))]
    let icon = {
        let logo_id = egui::Id::unique(("ayu-window-base", i));
        let mut icon = ctx.data_mut(|d| {
            d.get_temp_mut_or_insert_with(logo_id, || raster(i, 128)).clone()
        });
        if unread > 0 {
            badge(&mut icon, &counter_text(unread), bg, fg);
        }
        icon
    };
    let rgba = icon
        .pixels()
        .iter()
        .flat_map(|p| {
            let p = p.demultiply();
            [p.red(), p.green(), p.blue(), p.alpha()]
        })
        .collect();
    let data = egui::IconData {
        rgba,
        width: icon.width(),
        height: icon.height(),
    };
    ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(data.into())));
    ctx.data_mut(|d| d.insert_temp(id, state));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn veil_is_the_default_for_existing_profiles_windows_and_the_color_tray() {
        assert!(ICONS[index("default")].1 == APP_ICO);
        assert!(app_png() == include_bytes!("../../assets/brand/cosmos/07-veil-andromeda-256.png"));
        assert_eq!(index("unknown"), index("default"));
        assert_eq!(image::load_from_memory(app_png()).unwrap().width(), 256);
        #[cfg(windows)]
        assert_eq!(ICONS.len(), catalog::WINDOWS_ICONS.len());
        for (i, (key, _)) in ICONS.iter().enumerate() {
            #[cfg(windows)]
            assert_eq!(TaskbarImage::new(key, 32, 0, false).shell_index(), i);
            assert_eq!(index(key), i, "duplicate key {key}");
        }
        for side in [16,20,24,28,32,36,40,44,48,56,64,72,80,96,128,160,192,256] {
            let frame = packaged_frame(side).unwrap();
            if side <= 48 {
                assert_eq!(&frame[4..8], &side.to_le_bytes());
                assert_eq!(&frame[8..12], &(2 * side).to_le_bytes());
                assert_eq!(&frame[14..16], &32u16.to_le_bytes());
            } else {
                let png = image::load_from_memory(frame).unwrap();
                assert_eq!((png.width(), png.height()), (side,side));
            }
            let veil = raster(index("default"), side);
            assert_ne!(veil.data(), raster(index(CLASSIC), side).data());
            assert_eq!(veil.pixel(0, 0).unwrap().alpha(), 0);
            // The approved star field is slightly translucent between the wings.
            assert!(veil.pixel(side / 2, side / 2).unwrap().alpha() >= 253);
            assert!(veil.pixel(side * 4 / 7, side * 3 / 8).unwrap().alpha() > 240);
            #[cfg(windows)]
            if side <= 128 {
                let tray = TrayImage::new("default", side, None, 0, false);
                assert_eq!(veil.data(), tray.pixels().data());
            }
        }
    }

    #[test]
    fn orbit_keeps_the_original_choices_and_uses_a_legible_tray_mark() {
        assert_eq!(index("default"), 0);
        assert_eq!(index("alt"), 1);
        let orbit = index(ORBIT);
        assert_ne!(orbit, index("default"));
        for side in [16, 20, 24, 32, 48, 64, 128, 256] {
            let pixmap = raster(orbit, side);
            assert_eq!(pixmap.pixel(0, 0).unwrap().alpha(), 0);
            assert_eq!(pixmap.pixel(side / 2, side / 2).unwrap().alpha(), 255);
            assert!(pixmap.data() != raster(index("default"), side).data());
            #[cfg(windows)]
            {
                let tray = TrayImage::new(ORBIT, side, None, 7, false).pixels();
                let base = raster(orbit, tray.width());
                let top = base.data().len() / 4;
                assert!(tray.data()[..top] == base.data()[..top]);
                assert!(tray.data() != base.data());
            }
        }
    }

    #[test]
    fn picker_reserves_the_last_row_and_ignores_empty_cells() {
        use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, pos2};
        let ctx = egui::Context::default();
        let mut current = String::from("default");
        let mut frame = |events: Vec<Event>| {
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(392., 550.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    picker(ui, &mut current);
                    assert!(ui.next_widget_position().y > 335.);
                },
            );
            output.textures_delta.clear();
            current.clone()
        };
        frame(vec![]);
        let mut click = |pos, button| {
            let event = |pressed| Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(vec![Event::PointerMoved(pos), event(true)]);
            frame(vec![event(false)])
        };
        for button in [PointerButton::Primary, PointerButton::Secondary] {
            assert_eq!(click(pos2(66., 304.), button), ORBIT);
            assert_eq!(click(pos2(153., 304.), button), CLASSIC);
            assert_eq!(click(pos2(240., 304.), button), CLASSIC);
            assert_eq!(click(pos2(66., 44.), button), "default");
        }
    }

    #[test]
    fn assets_and_unread_overlay() {
        assert_eq!(counter_text(12305), "..05");
        for i in 0..ICONS.len() {
            let mut base = raster(i, 64);
            assert!(base.pixels().iter().filter(|p| p.alpha() > 128).count() > 500);
            let original = base.clone();
            badge(&mut base, "72", Color32::RED, Color32::WHITE);
            assert_ne!(base.data(), original.data());
            assert_eq!(&base.data()[..64 * 32 * 4], &original.data()[..64 * 32 * 4]);
        }
    }
}

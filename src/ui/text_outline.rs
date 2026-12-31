use eframe::egui::Pos2;
use resvg::tiny_skia as sk;

pub(super) fn text_path(text: &str, size: f32, data: &[u8]) -> Option<sk::Path> {
    use skrifa::{
        FontRef, MetadataProvider,
        instance::{LocationRef, Size},
        outline::{DrawSettings, OutlinePen},
    };
    struct Pen {
        path: sk::PathBuilder,
        origin: Pos2,
    }
    impl OutlinePen for Pen {
        fn move_to(&mut self, x: f32, y: f32) {
            self.path.move_to(self.origin.x + x, self.origin.y - y);
        }
        fn line_to(&mut self, x: f32, y: f32) {
            self.path.line_to(self.origin.x + x, self.origin.y - y);
        }
        fn quad_to(&mut self, ax: f32, ay: f32, x: f32, y: f32) {
            self.path.quad_to(
                self.origin.x + ax,
                self.origin.y - ay,
                self.origin.x + x,
                self.origin.y - y,
            );
        }
        fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
            self.path.cubic_to(
                self.origin.x + ax,
                self.origin.y - ay,
                self.origin.x + bx,
                self.origin.y - by,
                self.origin.x + x,
                self.origin.y - y,
            );
        }
        fn close(&mut self) {
            self.path.close();
        }
    }
    let font = FontRef::new(data).ok()?;
    let origin = Pos2::ZERO;
    let mut pen = Pen {
        path: sk::PathBuilder::new(),
        origin,
    };
    let (glyphs, chars) = (font.outline_glyphs(), font.charmap());
    let metrics = font.glyph_metrics(Size::new(size), LocationRef::default());
    for ch in text.chars() {
        if ch == '\n' {
            pen.origin.x = origin.x;
            pen.origin.y += 1.25 * size;
            continue;
        }
        let Some(id) = chars.map(ch) else {
            continue;
        };
        if let Some(glyph) = glyphs.get(id) {
            let _ = glyph.draw(
                DrawSettings::unhinted(Size::new(size), LocationRef::default()),
                &mut pen,
            );
        }
        pen.origin.x += metrics.advance_width(id).unwrap_or(size / 2.);
    }
    pen.path.finish()
}

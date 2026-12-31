//! Match the integral Windows advances used for the small Open Sans labels
//! in the desktop client. Measuring an integral total but drawing the original
//! fractional run moves long words and inline click targets apart.
use eframe::egui::{Align, Galley, Rect};
use std::sync::Arc;

fn keep_original(text: &Galley) -> bool {
    !cfg!(windows) || text.job.justify || text.rows.is_empty()
        || text.text().chars().any(|ch| !matches!(ch, '\n' | ' '..='~' | '\u{a0}'..='\u{024f}' | '\u{0400}'..='\u{052f}' | '\u{2000}'..='\u{206f}' | '\u{2116}'))
        || text.job.sections.iter().any(|s| s.leading_space != 0.)
        || text.rows.iter().any(|r| {
            // Leave bidi, combining characters, colour glyphs, links with extra
            // decorations and complex shaping to the original renderer.
            r.visuals.glyph_vertex_range != (0..r.visuals.mesh.vertices.len())
                || r.glyphs.iter().any(|g| {
                    g.is_color || g.advance_width<=0.
                })
        })
}

/// Fast measurement for left-aligned, single-line labels. Avoid rebuilding
/// meshes for offscreen history entries when computing bubble widths.
pub(crate) fn label_width(text: &Galley) -> f32 {
    if keep_original(text)
        || text.rows.len() != 1
        || text.job.halign != Align::LEFT
        || text.job.wrap.max_width.is_finite()
    {
        return text.size().x;
    }
    let scale = text.pixels_per_point;
    text.rows[0]
        .glyphs
        .iter()
        .map(|g| (g.advance_width * scale).round())
        .sum::<f32>()
        / scale
}

pub(crate) fn pixel_text(mut text: Arc<Galley>) -> Arc<Galley> {
    if keep_original(&text) {
        return text;
    }
    let scale = text.pixels_per_point;
    let align = text.job.halign;
    let limit = text.job.wrap.max_width;
    // The layout cache remains immutable. Change the logical cells and their
    // corresponding quads together, keeping the atlas and shape indices intact.
    let out = Arc::make_mut(&mut text);
    out.rect = Rect::ZERO;
    out.mesh_bounds = Rect::NOTHING;
    for placed in &mut out.rows {
        let glyphs = &placed.row.glyphs;
        if let (Some(start), Some(last)) = (
            glyphs.iter().position(|g| !g.chr.is_whitespace()),
            glyphs.iter().rposition(|g| !g.chr.is_whitespace()),
        ) {
            let advance = |g: &eframe::egui::epaint::text::Glyph| (g.advance_width * scale).round();
            let width = glyphs[start..=last].iter().map(advance).sum::<f32>();
            if width / scale <= limit && glyphs.first().is_some_and(|g| g.pos.x <= 0.01) {
                let mut x = if align == Align::LEFT {
                    0.
                } else {
                    -glyphs[..start].iter().map(advance).sum::<f32>()
                };
                let row = Arc::make_mut(&mut placed.row);
                for g in &mut row.glyphs {
                    let dx = (x - (g.pos.x * scale).round()) / scale;
                    g.pos.x = x / scale;
                    let step = advance(g);
                    g.advance_width = step / scale;
                    x += step;
                    if !g.uv_rect.is_nothing() && dx != 0. {
                        let begin = g.first_vertex as usize;
                        if let Some(quad) = row.visuals.mesh.vertices.get_mut(begin..begin + 4) {
                            for v in quad {
                                v.pos.x += dx;
                            }
                        }
                    }
                }
                row.size.x = match align {
                    Align::LEFT => x,
                    _ => width,
                } / scale;
                placed.pos.x = match align {
                    Align::LEFT => 0.,
                    Align::Center => -(width * 0.5).round() / scale,
                    Align::RIGHT => -width / scale,
                };
                row.visuals.mesh_bounds = row.visuals.mesh.calc_bounds();
            }
        }
        out.rect |= placed.rect();
        out.mesh_bounds |= placed.visuals.mesh_bounds.translate(placed.pos.to_vec2());
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{self, Color32, FontId};
    #[test]
    fn russian_labels_keep_their_cells_quads_and_cached_input_consistent() {
        let ctx = egui::Context::default();
        crate::ui::install_theme(&ctx);
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let raw = ui.painter().layout_no_wrap(
                "2 комментария".into(),
                super::super::semibold(13.),
                Color32::WHITE,
            );
            let original = raw.rows[0].glyphs.last().unwrap().pos;
            let aligned = pixel_text(raw.clone());
            assert_eq!(label_width(&raw), aligned.size().x);
            assert_eq!(raw.rows[0].glyphs.last().unwrap().pos, original);
            if cfg!(windows) {
                let mut x = 0.;
                for (before, after) in raw.rows[0].glyphs.iter().zip(&aligned.rows[0].glyphs) {
                    assert_eq!(after.pos.x, x);
                    if !before.uv_rect.is_nothing() {
                        let i = before.first_vertex as usize;
                        let a = raw.rows[0].visuals.mesh.vertices[i];
                        let b = aligned.rows[0].visuals.mesh.vertices[i];
                        assert_eq!(b.uv, a.uv);
                        assert_eq!(b.pos.x - a.pos.x, x - before.pos.x.round());
                    }
                    x += before.advance_width.round();
                }
                assert_eq!(aligned.size().x, x);
            }
            let complex = ui.painter().layout_no_wrap(
                "текст e\u{301}".into(),
                FontId::proportional(13.),
                Color32::WHITE,
            );
            assert!(Arc::ptr_eq(&pixel_text(complex.clone()), &complex));
        });
        output.textures_delta.clear();
    }
}

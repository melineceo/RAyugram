//! Info::Profile::BadgeTooltip and infoGiftTooltip in info.style.
use super::*;

const DELAY: f32 = 1.;
const FADE: f32 = 0.2;
const GAP: f32 = 1.0;
const HEIGHT: f32 = 20.;
const GLARE: f32 = 3. * HEIGHT;

fn animation(width: f32, elapsed: f32, animate: bool) -> Option<(f32, f32, f32)> {
    // TopBar::setupUniqueBadgeTooltip waits a second. The first glare
    // starts at the end of fade-in; the last fade overlaps the final pause.
    let range = width + GLARE;
    let duration = (320. * range / GLARE).floor() / 1000.;
    let period = GAP + duration;
    let hide_at = 3. * period - 1.5 * FADE;
    let time = elapsed - DELAY;
    let no_glare = -GLARE * 0.5;
    if time < 0. {
        return Some((0., no_glare, -time));
    }
    if !animate {
        return (time < hide_at).then_some((1., no_glare, hide_at - time));
    }
    let ease = |t: f32| (1. - (t / FADE).clamp(0., 1.).powi(2)).sqrt();
    if time < FADE {
        return Some((1. - ease(time), no_glare, 0.));
    }
    if time >= hide_at {
        return (time < hide_at + FADE).then(|| (ease(time - hide_at), no_glare, 0.));
    }
    let phase = (time - FADE) % period;
    if phase >= duration {
        return Some((1., no_glare, (period - phase).min(hide_at - time)));
    }
    Some((1., (range * phase / duration).round() + no_glare, 0.))
}

pub(super) fn paint(
    ui: &egui::Ui,
    rect: Rect,
    cover: Rect,
    item: &t::EmojiStatusCollectible,
    started: Option<Instant>,
    opacity: f32,
) {
    let Some(started) = started.filter(|_| opacity > 0.) else {
        return;
    };
    let elapsed = started.elapsed().as_secs_f32();
    if elapsed > 12. || item.title.is_empty() {
        return;
    }
    let font = crate::ui::theme::semibold(11.);
    let text = ellipsize(ui, &item.title, font.clone(), (cover.width() - 36.).max(1.));
    let galley = ui.painter().layout_no_wrap(text, font, Color32::WHITE);
    let width = galley.size().x.ceil() + 16.;
    let animate = crate::ui::power::interface_duration(ui.ctx(), 1.) > 0.;
    let Some((shown, light, wait)) = animation(width, elapsed, animate) else {
        return;
    };
    ui.ctx()
        .request_repaint_after(Duration::from_secs_f32(wait.max(1. / 60.)));
    if shown <= 0. {
        return;
    }
    let x = (rect.center().x - 1. - width / 2.).round().clamp(
        cover.left() + 10.,
        (cover.right() - 10. - width).max(cover.left() + 10.),
    );
    let y = (rect.top() - 30. - 12. * (1. - shown))
        .round()
        .max(cover.top() + 10.);
    let body = Rect::from_min_size(pos2(x, y), vec2(width, HEIGHT));
    let mut p = ui.painter().clone();
    p.set_opacity(shown * opacity);
    let edge = rgb(item.edge_color);
    let middle = rgb(item.center_color);
    let ink = rgb(item.text_color);
    let a = rect.center().x - 1.;
    let strength = |x: f32| {
        if animate {
            (1. - (x - light).abs() / (GLARE / 2.)).max(0.)
        } else {
            0.
        }
    };
    // The arrow and the capsule share the same gradient. Only the highlight
    // moves, the hit target underneath stays on the collectible badge.
    let fill = |x: f32| {
        Color32::from(egui::lerp(
            egui::Rgba::from(edge)..=egui::Rgba::from(middle),
            strength(x),
        ))
    };
    if a > x + 14. && a < body.right() - 14. {
        let tip = pos2(a, body.bottom());
        p.add(egui::Shape::convex_polygon(
            vec![tip - vec2(4., 1.), tip + vec2(0., 4.), tip + vec2(4., -1.)],
            fill(a - x),
            Stroke::NONE,
        ));
    }
    p.rect_filled(body, 10., edge);
    if animate && light > -GLARE / 2. && light < width + GLARE / 2. {
        let mut mesh = egui::Mesh::default();
        let mut prev = None;
        let mut outline = Vec::new();
        for i in 0..=width as i32 {
            let dx = i as f32;
            let inset = (10. - dx.min(width - dx)).max(0.);
            let half = (100. - inset * inset).max(0.).sqrt();
            let top = pos2(x + dx, body.center().y - half);
            let bottom = top + vec2(0., 2. * half);
            let k = mesh.vertices.len() as u32;
            mesh.colored_vertex(top, fill(dx));
            mesh.colored_vertex(bottom, fill(dx));
            if let Some((t, b)) = prev {
                mesh.add_triangle(k - 2, k - 1, k);
                mesh.add_triangle(k - 1, k + 1, k);
                let level = strength(dx - 0.5);
                if level > 0. {
                    let stroke = Stroke::new(1., ink.gamma_multiply(level));
                    outline.push(egui::Shape::line_segment([t, top], stroke));
                    if (dx - (a - x)).abs() >= 4. {
                        outline.push(egui::Shape::line_segment([b, bottom], stroke));
                    }
                }
            }
            prev = Some((top, bottom));
        }
        p.add(mesh);
        // The glare runs over both the pill border and the pointer.
        if a > x + 14. && a < body.right() - 14. {
            for side in [-1., 1.] {
                let base = pos2(a + 4. * side, body.bottom());
                let tip = pos2(a, body.bottom() + 4.);
                let stroke = Stroke::new(1., ink.gamma_multiply(strength(a - x + 2. * side)));
                outline.push(egui::Shape::line_segment([base, tip], stroke));
            }
        }
        p.extend(outline);
    }
    p.galley(body.min + vec2(8., 2.), galley, Color32::WHITE);
}

#[cfg(test)]
mod tests {
    #[test]
    fn tooltip_waits_for_the_cover_then_slides_into_position() {
        let frame = |t, motion| super::animation(120., t, motion).unwrap();
        assert_eq!(frame(0., true), (0., -30., 1.));
        assert!(frame(1.1, true).0 > 0. && frame(1.1, true).0 < 0.2);
        assert_eq!(frame(1.1, false).0, 1.);
        assert_eq!(frame(1.2, true).0, 1.);
        assert!(frame(6.68, true).0 < 1.);
        assert!(super::animation(120., 6.68, false).is_none());
    }

    #[test]
    fn three_glints_then_the_label_disappears() {
        let w = 120.;
        let period = 1.96;
        for n in 0..3 {
            let (opacity, light, wait) =
                super::animation(w, 1.2 + n as f32 * period + 0.48, true).unwrap();
            assert!((light - 60.).abs() < 0.01);
            assert_eq!((opacity, wait), (1., 0.));
        }
        assert!(super::animation(w, 1. + period * 3., true).is_none());
    }
}

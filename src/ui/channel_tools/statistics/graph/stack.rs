//! Stacked bars, stacked percentages and the local per-day zoom.
use super::*;

pub(super) fn bounds(v: &View, from: usize, to: usize, mut high: f32) -> (f32, f32) {
    let mut low = f32::MAX;
    for (l, &enabled) in v.data.lines.iter().zip(&v.active) {
        if enabled {
            low = low.min(l.y[from..=to].iter().copied().min().unwrap_or(0).max(0) as f32);
        }
    }
    if low >= high {
        for l in &v.data.lines {
            low = low.min(l.y.iter().copied().min().unwrap_or(0).max(0) as f32);
            high = high.max(l.y.iter().copied().max().unwrap_or(1) as f32);
        }
    }
    if low >= high {
        low = 0.;
    }
    (low, high.max(1.))
}
pub(super) fn sum(v: &View, k: usize) -> f32 {
    v.data
        .lines
        .iter()
        .zip(&v.active)
        .filter(|(_, on)| **on)
        .map(|(l, _)| l.y[k].max(0) as f32)
        .sum()
}

pub(super) fn paint(s: &Series, v: &View, p: &egui::Painter, mini: bool, stride: usize) {
    let mut previous: Option<(f32, Vec<f32>)> = None;
    for k in (s.start..=s.end).step_by(stride) {
        let top = (k + stride - 1).min(s.end);
        let j = if s.stacked && stride > 1 {
            (k..=top)
                .max_by(|&a, &b| sum(v, a).total_cmp(&sum(v, b)))
                .unwrap_or(k)
        } else {
            k
        };
        let total = if s.percentages { sum(v, j) } else { s.peaks[0] }.max(1.);
        let mut bottom = s.r.bottom();
        let x = s.x(k);
        let mut levels = Vec::with_capacity(v.active.len() + 1);
        levels.push(bottom);
        for (i, line) in v.data.lines.iter().enumerate() {
            let h = if v.active[i] {
                s.r.height() * (line.y[j].max(0) as f32 / total)
            } else {
                0.
            };
            let y = bottom - h;
            let c = s.colors[i];
            if s.stacked && h > 0. {
                let step = s.r.width() / s.range.size() / s.n as f32;
                let left = x - step * 0.5;
                let c = if !mini && v.point.is_some_and(|i| !(k..=top).contains(&i)) {
                    c.gamma_multiply(0.52)
                } else {
                    c
                };
                p.rect_filled(
                    Rect::from_min_max(pos2(left, y), pos2(left + step * stride as f32, bottom)),
                    0.,
                    c,
                );
            } else if s.percentages
                && v.active[i]
                && let Some((px, ys)) = &previous
                && (h > 0. || ys[i] > ys[i + 1])
            {
                let shape = vec![
                    pos2(*px, ys[i]),
                    pos2(*px, ys[i + 1]),
                    pos2(x, y),
                    pos2(x, bottom),
                ];
                p.add(Shape::convex_polygon(shape, c, Stroke::NONE));
            }
            levels.push(y);
            bottom = y;
        }
        if s.percentages {
            previous = Some((x, levels));
        }
    }
}

pub(super) fn detail(v: &View, k: usize) -> View {
    let n = v.data.x.len();
    let start = k.saturating_sub(4).min(n.saturating_sub(9));
    let end = (start + 10).min(n);
    let mut data = (*v.data).clone();
    data.x = data.x[start..end].to_vec();
    for line in &mut data.lines {
        line.y = line.y[start..end].to_vec();
    }
    data.default_zoom = (0, end - start - 1);
    data.zoom = None;
    let mut sub = View::new(Arc::new(data));
    sub.active.clone_from(&v.active);
    let step = 1. / (end - start) as f32;
    sub.range = Range {
        a: (k - start) as f32 * step,
        b: ((k - start + 1) as f32 * step).min(1.),
    };
    sub
}

pub(super) fn selected(v: &View) -> (usize, usize) {
    let n = v.data.x.len();
    let start = ((v.range.a * n as f32).round() as usize).min(n - 1);
    let end = ((v.range.b * n as f32).round() as usize)
        .saturating_sub(1)
        .clamp(start, n - 1);
    (start, end)
}
pub(super) fn bands(ui: &egui::Ui, v: &View, r: Rect) {
    let step = r.width() / v.data.x.len() as f32;
    for j in 0..v.data.x.len() {
        let mut bottom = r.bottom();
        let total = sum(v, j).max(1.);
        let left = r.left() + step * j as f32;
        for (i, line) in v.data.lines.iter().enumerate() {
            if !v.active[i] || line.y[j] <= 0 {
                continue;
            }
            let y = bottom - r.height() * line.y[j] as f32 / total;
            ui.painter().rect_filled(
                Rect::from_min_max(pos2(left, y), pos2(left + step, bottom)),
                0.,
                ink(line.color.as_deref(), i),
            );
            bottom = y;
        }
    }
}

pub(super) fn pie(ui: &egui::Ui, v: &View, area: Rect) {
    use std::f32::consts::{FRAC_PI_2, TAU};
    let center = area.center() - vec2(0., 1.);
    let radius = (area.width() * 0.217).min(area.height() * 0.46);
    let (a, b) = selected(v);
    let totals = v
        .data
        .lines
        .iter()
        .zip(&v.active)
        .map(|(line, &active)| {
            if active {
                line.y[a..=b]
                    .iter()
                    .fold(0i64, |sum, y| sum.saturating_add((*y).max(0)))
            } else {
                0
            }
        })
        .collect::<Vec<_>>();
    let total = totals.iter().map(|&s| s as f64).sum::<f64>();
    if total == 0. {
        return;
    }
    let hover = ui
        .interact(area, ui.make_persistent_id("pie"), Sense::hover())
        .hover_pos()
        .map(|p| ((p - center).angle() + FRAC_PI_2).rem_euclid(TAU));
    let mut start = 0.;
    let mut detail = None;
    for (i, &value) in totals.iter().enumerate() {
        if value == 0 {
            continue;
        }
        let part = (value as f64 / total) as f32;
        let line = &v.data.lines[i];
        let c = ink(line.color.as_deref(), i);
        let end = start + TAU * part;
        let active = hover.is_some_and(|angle| angle >= start && angle < end);
        let direction = Vec2::angled((start + end) * 0.5 - FRAC_PI_2);
        let origin = if active && part < 1. {
            center + direction * 6.
        } else {
            center
        };
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(origin, c);
        let steps = (part * 128.).ceil() as u32;
        for j in 0..=steps {
            let angle = start + (end - start) * j as f32 / steps as f32 - FRAC_PI_2;
            mesh.colored_vertex(origin + Vec2::angled(angle) * radius, c);
            if j > 0 {
                mesh.add_triangle(0, j, j + 1);
            }
        }
        ui.painter().add(Shape::mesh(mesh));
        if part > 0.035 {
            let pos = if part >= 0.999 {
                origin
            } else {
                origin + direction * radius * 0.63
            };
            ui.painter().text(
                pos,
                Align2::CENTER_CENTER,
                format!("{}%", (100. * part).round()),
                FontId::proportional(11. + part * 15.),
                Color32::WHITE,
            );
        }
        if active {
            detail = Some((&line.label, value, c));
        }
        start = end;
    }
    if let Some((name, value, ink)) = detail {
        let tip = Rect::from_min_size(area.min + vec2(1., 6.), vec2(148., 34.));
        ui.painter()
            .rect_filled(tip.expand(2.), 6., color("shadowFg"));
        ui.painter().rect_filled(tip, 6., color("boxBg"));
        let label = ui.painter().text(
            tip.right_center() - vec2(10., 0.),
            Align2::RIGHT_CENTER,
            value,
            semibold(12.),
            ink,
        );
        single(
            ui,
            tip.left_center() + vec2(10., 0.),
            (label.left() - tip.left() - 20.).max(1.),
            name,
            FontId::proportional(12.),
            color("boxTextFg"),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(n: usize) -> View {
        let line = |value| crate::telegram::channel_tools::statistics::Line {
            label: String::new(),
            color: None,
            y: vec![value; n],
            hidden: false,
        };
        View::new(Arc::new(Chart {
            x: (0..n as i64).collect(),
            lines: vec![line(2), line(7)],
            default_zoom: (0, n - 1),
            hide_footer: false,
            zoom: None,
        }))
    }
    #[test]
    fn local_zoom_never_includes_the_adjacent_day() {
        for n in [1, 2, 9, 10, 11, 40] {
            let mut v = sample(n);
            v.toggle(0);
            for index in 0..n {
                let day = detail(&v, index);
                let (a, b) = selected(&day);
                assert_eq!(a, b);
                assert_eq!(day.data.x[a], index as i64);
                assert_eq!(sum(&day, a), 7.);
            }
        }
    }
    #[test]
    fn sources_count_only_visible_series_and_rescale() {
        let mut v = sample(10);
        let r = Rect::from_min_size(Pos2::ZERO, vec2(350., 159.));
        let max = |v: &View| Series::new(v, Kind::Sources, r, Range::FULL).peaks[0];
        assert_eq!(max(&v), 9.);
        v.toggle(1);
        assert_eq!(max(&v), 2.);
        assert!(!v.toggle(0));
    }
}

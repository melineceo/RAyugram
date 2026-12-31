use std::collections::HashMap;

use eframe::egui::{self, Pos2, Rect, Vec2, pos2, vec2};

use crate::model::{MediaKind, Message};

const MAX_ITEMS: usize = 10;
const MAX_WIDTH: f32 = 430.0;
const MIN_WIDTH: f32 = 100.0;
const GAP: f32 = 4.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Kind {
    Grid,
    Files,
}

fn kind(message: &Message) -> Option<Kind> {
    let media = message.media.as_ref()?;
    if message.grouped_id == Some(0)
        || message.grouped_id.is_none()
        || message.is_service
        || media.round
        || media.ttl_seconds.is_some()
        || media.geo.is_some()
    {
        return None;
    }
    match media.kind {
        MediaKind::Photo | MediaKind::Video | MediaKind::Gif => Some(Kind::Grid),
        MediaKind::Audio | MediaKind::Document => Some(Kind::Files),
        MediaKind::Sticker => None,
    }
}

#[derive(Default)]
pub(super) struct Groups<'a>(HashMap<(i64, Kind), Vec<&'a Message>>);

impl<'a> Groups<'a> {
    pub(super) fn new(messages: impl Iterator<Item = &'a Message>) -> Self {
        let mut groups = Self::default();
        for message in messages {
            if let Some(key) = Self::key(message) {
                groups.0.entry(key).or_default().push(message);
            }
        }
        groups.0.retain(|_, parts| {
            parts.sort_unstable_by_key(|part| part.id);
            parts.truncate(MAX_ITEMS);
            parts.len() > 1
        });
        groups
    }

    fn key(message: &Message) -> Option<(i64, Kind)> {
        Some((message.grouped_id?, kind(message)?))
    }

    pub(super) fn is_leader_or_single(&self, message: &Message) -> bool {
        Self::key(message)
            .and_then(|key| self.0.get(&key))
            .is_none_or(|parts| {
                parts[0].id == message.id || parts.iter().all(|part| part.id != message.id)
            })
    }

    pub(super) fn report_ids(&self, message: &Message) -> Vec<i32> {
        Self::key(message)
            .and_then(|key| self.0.get(&key))
            .filter(|parts| parts.iter().any(|part| part.id == message.id))
            .map(|parts| parts.iter().map(|part| part.id).collect())
            .unwrap_or_else(|| vec![message.id])
    }

    pub(super) fn for_leader(&self, message: &Message) -> Option<(Kind, &[&'a Message])> {
        let key = Self::key(message)?;
        let parts = self.0.get(&key)?;
        (parts[0].id == message.id).then_some((key.1, parts))
    }
}

pub(super) fn caption<'a>(kind: Kind, items: &[&'a Message]) -> Option<&'a Message> {
    if kind == Kind::Files {
        return items.last().copied().filter(|item| !item.text.is_empty());
    }
    let mut captioned = items.iter().copied().filter(|item| !item.text.is_empty());
    let first = captioned.next()?;
    captioned.next().is_none().then_some(first)
}

pub(in crate::ui) struct Grid {
    pub(in crate::ui) cells: Vec<Rect>,
    pub(in crate::ui) size: Vec2,
}

impl Grid {
    pub(super) fn new(ratios: &[f32], width: f32) -> Self {
        let ratios: Vec<_> = ratios.iter().map(|r| r.clamp(0.1, 10.0)).collect();
        let mut cells = grid_layout(&ratios);
        let natural_width = cells.iter().map(Rect::right).fold(0.0, f32::max);
        let factor = width / natural_width.max(1.0);
        let scaled_gap = (GAP * factor).round();
        let max_right = natural_width;
        let max_bottom = cells.iter().map(Rect::bottom).fold(0.0, f32::max);
        for rect in &mut cells {
            // GroupedMedia::countCurrentSize rounds both edges rather than rounding tile widths.
            let round_edge = |edge: f32, gap: bool| {
                if gap {
                    ((edge + GAP) * factor).round() - scaled_gap
                } else {
                    (edge * factor).round()
                }
            };
            *rect = Rect::from_min_max(
                pos2(
                    (rect.left() * factor).round(),
                    (rect.top() * factor).round(),
                ),
                pos2(
                    round_edge(rect.right(), rect.right() < max_right),
                    round_edge(rect.bottom(), rect.bottom() < max_bottom),
                ),
            );
        }
        Self {
            cells,
            size: vec2(
                (natural_width * factor).round(),
                (max_bottom * factor).round(),
            ),
        }
    }

    // attach_album_preview.cpp uses half the history gap and minimum width.
    pub(in crate::ui) fn attachment(ratios:&[f32])->Self {
        let cells=grid_layout_for(ratios,308.,MIN_WIDTH/2.,GAP/2.);
        let height=cells.iter().map(Rect::bottom).fold(0.,f32::max);
        Self{cells,size:vec2(308.,height)}
    }

    pub(in crate::ui) fn corners(&self, rect: Rect, outer: egui::CornerRadius) -> egui::CornerRadius {
        let left = rect.left() == 0.0;
        let top = rect.top() == 0.0;
        let right = rect.right() == self.size.x;
        let bottom = rect.bottom() == self.size.y;
        egui::CornerRadius {
            nw: if left && top { outer.nw } else { 0 },
            ne: if right && top { outer.ne } else { 0 },
            sw: if left && bottom { outer.sw } else { 0 },
            se: if right && bottom { outer.se } else { 0 },
        }
    }
}

// ui/grouped_layout.cpp, LayoutMediaGroup. The hard-coded layouts are Telegram's
// square, stacked and side-by-side cases. Wide groups use its row-scoring rules.
fn grid_layout(r:&[f32])->Vec<Rect>{
    grid_layout_for(r,MAX_WIDTH,MIN_WIDTH,GAP)
}

fn grid_layout_for(r:&[f32],max_width:f32,min_width:f32,gap:f32) -> Vec<Rect> {
    let width = max_width;
    let available = width - gap;
    let average = (1.0 + r.iter().sum::<f32>()) / r.len() as f32;
    let rect = |x, y, w, h| Rect::from_min_size(Pos2::new(x, y), vec2(w, h));
    let wide = |r: f32| r > 1.2;
    let square = |r| (0.8..=1.2).contains(&r);
    if r.len() >= 5 || r.iter().any(|&r| r > 2.0) {
        return complex_layout(r,average,max_width,min_width,gap);
    }
    match *r {
        [a, b] if wide(a) && wide(b) && average > 1.4 && b - a < 0.2 => {
            let h = (width / a).min(width / b).min(available * 0.5).round();
            vec![rect(0., 0., width, h), rect(0., h + gap, width, h)]
        }
        [a, b] => {
            let right = if (wide(a) && wide(b)) || (square(a) && square(b)) {
                (available * 0.5).floor()
            } else {
                (0.4 * available)
                    .max(available / a / (1. / a + 1. / b))
                    .round()
                    .min(available - 1.5 * min_width)
            };
            let left = available - right;
            let h = (left / a).min(right / b).round().min(width);
            vec![rect(0., 0., left, h), rect(left + gap, 0., right, h)]
        }
        [a, b, c] if a < 0.8 => {
            let third = (available / 2.).min(b * available / (b + c)).round();
            let second = available - third;
            let right = (available / 2.)
                .min(third * c)
                .min(second * b)
                .round()
                .max(min_width);
            let left = (width * a).round().min(available - right);
            vec![
                rect(0., 0., left, width),
                rect(left + gap, 0., right, second),
                rect(left + gap, second + gap, right, third),
            ]
        }
        [a, b, c] => {
            let top = (width / a).min(available * 0.66).round();
            let left = (available / 2.).floor();
            let height = (available - top).min((left / b).min(left / c).round());
            vec![
                rect(0., 0., width, top),
                rect(0., top + gap, left, height),
                rect(left + gap, top + gap, available - left, height),
            ]
        }
        [a, b, c, d] if wide(a) => {
            let top = (width / a).min(available * 0.66).round();
            let span = width - 2. * gap;
            let base_height = (span / (b + c + d)).round();
            let left = (span * 0.4).min(base_height * b).round().max(min_width);
            let right = min_width.max(span * 0.33).max(base_height * d).round();
            let center = span - left - right;
            if center <= 0.0 {
                return complex_layout(r,average,max_width,min_width,gap);
            }
            let height = (available - top).min(base_height);
            vec![
                rect(0., 0., width, top),
                rect(0., top + gap, left, height),
                rect(left + gap, top + gap, center, height),
                rect(left + center + 2. * gap, top + gap, right, height),
            ]
        }
        [a, b, c, d] => {
            let left = (width * a).min(available * 0.6).round();
            let right_natural = ((width - 2. * gap) / (1. / b + 1. / c + 1. / d)).round();
            let right = right_natural.min(available - left).max(min_width);
            let first = (right_natural / b).round();
            let second = (right_natural / c).round();
            let third = width - first - second - 2. * gap;
            vec![
                rect(0., 0., left, width),
                rect(left + gap, 0., right, first),
                rect(left + gap, first + gap, right, second),
                rect(left + gap, first + second + 2. * gap, right, third),
            ]
        }
        [a] => vec![rect(0., 0., width, width / a)],
        _ => Vec::new(),
    }
}

fn complex_layout(ratios:&[f32],average:f32,max_width:f32,min_width:f32,gap:f32) -> Vec<Rect> {
    let ratios: Vec<_> = ratios
        .iter()
        .map(|&ratio| {
            if average > 1.1 {
                ratio.clamp(1., 2.75)
            } else {
                ratio.clamp(0.6667, 1.)
            }
        })
        .collect();
    fn row_counts(
        remaining: usize,
        counts: &mut [usize],
        limits: &[usize],
        row: usize,
        visit: &mut impl FnMut(&[usize]),
    ) {
        if row == counts.len() {
            if remaining == 0 {
                visit(counts);
            }
            return;
        }
        let rows_after = counts.len() - row - 1;
        let lower = remaining
            .saturating_sub(limits[row + 1..].iter().sum())
            .max(1);
        let upper = limits[row].min(remaining.saturating_sub(rows_after));
        for count in lower..=upper {
            counts[row] = count;
            row_counts(remaining - count, counts, limits, row + 1, visit);
        }
    }
    let height =
        |ratios: &[f32]| (max_width - (ratios.len() - 1) as f32 * gap) / ratios.iter().sum::<f32>();
    let goal = (max_width * 4. / 3.).floor();
    let mut best = f32::INFINITY;
    let mut optimal = Vec::new();
    let mut consider = |counts: &[usize]| {
        let mut all = 0.;
        let mut minimum = f32::INFINITY;
        let mut start = 0;
        for &count in counts {
            let row_height = height(&ratios[start..start + count]);
            start += count;
            all += row_height;
            minimum = minimum.min(row_height);
        }
        let mut difference = (all + (counts.len() - 1) as f32 * gap - goal).abs();
        if minimum < min_width {
            difference *= 1.5;
        }
        if counts.windows(2).any(|pair| pair[0] > pair[1]) {
            difference *= 1.5;
        }
        if difference < best {
            optimal = counts.to_vec();
            best = difference;
        }
    };
    for rows in 2..=4 {
        let mut counts = [0; 4];
        let mut limits = [3; 4];
        if rows == 3 && average < 0.85 {
            limits[1] = 4;
        }
        row_counts(
            ratios.len(),
            &mut counts[..rows],
            &limits[..rows],
            0,
            &mut consider,
        );
    }
    let mut offset = 0;
    let mut y = 0.;
    optimal
        .iter()
        .flat_map(|&count| {
            let row = &ratios[offset..offset + count];
            offset += count;
            let natural = height(row);
            let row_height = natural.round();
            let top = y;
            y += row_height + gap;
            let mut x = 0.;
            row.iter().enumerate().map(move |(i, ratio)| {
                let width = if i == count - 1 {
                    max_width - x
                } else {
                    (ratio * natural).round()
                };
                let rect = Rect::from_min_size(pos2(x, top), vec2(width, row_height));
                x += width + gap;
                rect
            })
        })
        .collect()
}

#[cfg(test)]
#[test]
fn album_layout_preserves_mosaic_and_rounded_outer_corners() {
    let grid = Grid::new(&[1., 0.55, 2.4, 0.5], 430.);
    assert_eq!(grid.cells[0].size(), vec2(430., 430.));
    assert_eq!(grid.cells[1].top(), 434.);
    assert_eq!(grid.cells[3].right(), 430.);
    let radius = egui::CornerRadius::same(16);
    assert_eq!(
        grid.corners(grid.cells[0], radius),
        egui::CornerRadius {
            nw: 16,
            ne: 16,
            sw: 0,
            se: 0
        }
    );
    assert_eq!(
        grid.corners(grid.cells[2], radius),
        egui::CornerRadius::ZERO
    );
    assert_eq!(
        grid.corners(grid.cells[3], radius),
        egui::CornerRadius {
            nw: 0,
            ne: 0,
            sw: 0,
            se: 16
        }
    );
}

#[cfg(test)]
#[test]
fn ten_square_photos_use_two_double_rows_and_two_triple_rows() {
    let grid = Grid::new(&[1.; 10], 430.);
    let mut rows = Vec::<(f32, usize)>::new();
    for cell in &grid.cells {
        match rows.last_mut() {
            Some((top, count)) if *top == cell.top() => *count += 1,
            _ => rows.push((cell.top(), 1)),
        }
    }
    assert_eq!(rows, [(0., 2), (217., 2), (434., 3), (579., 3)]);
    assert_eq!(grid.size, vec2(430., 720.));
}

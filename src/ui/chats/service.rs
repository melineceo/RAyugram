//! Ayu's time is a skip block, not a word in the service sentence.
//! See history_view_service_message.cpp and ayu/ui/ayu_styles.style.
mod direction;
mod notices;
pub(super) use notices::show_notice;
#[cfg(test)]
mod tests;

use super::{MSG_SERVICE_MARGIN as MARGIN, MSG_SERVICE_PADDING as PAD};
use crate::ui::rich_text::advances;
use crate::ui::theme::{color, semibold};
use eframe::egui::{self, Color32, Galley, Painter, Pos2, Rect, pos2, vec2};
use std::sync::Arc;

const LINE: f32 = 18.;
const BADGE_GAP: f32 = 8.;
const TRAILING: f32 = 3.;
const BADGE_PAD: f32 = 7.;
const LAST_LINE_ADD: f32 = 9.;

pub(in crate::ui) struct Layout {
    text: Arc<Galley>,
    offsets: Option<Vec<usize>>,
    time: Option<Arc<Galley>>,
    lines: Vec<f32>,
    extra: f32,
    width: f32,
}
impl Layout {
    /// Service::countGeometry and pointState use the row between the margins.
    /// Painting and links still use the actual text and clock widths.
    pub(in crate::ui) fn hit_rect(left: f32, top: f32, width: f32, height: f32) -> Rect {
        Rect::from_min_size(
            pos2(left + MARGIN[0], top),
            vec2((width - MARGIN[0] - MARGIN[2]).max(1.), height),
        )
    }

    pub(in crate::ui) fn new(ui: &egui::Ui, text: &str, time: Option<&str>, width: f32) -> Self {
        let fg = color("msgServiceFg");
        let limit = (width - MARGIN[0] - MARGIN[2] - PAD[0] - PAD[2]).max(40.);
        let layout = |label: &str, max_width, visual| {
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = max_width;
            job.append(
                label,
                0.,
                egui::TextFormat {
                    font_id: semibold(13.),
                    color: fg,
                    line_height: Some(LINE),
                    ..Default::default()
                },
            );
            direction::isolate(&mut job, visual);
            advances::layout(ui, job)
        };
        let mut text = layout(text, limit, false);
        let mut offsets = None;
        let mut last_rtl = false;
        if let Some(visual) = direction::order(&text) {
            text = layout(&visual.text, f32::INFINITY, true);
            last_rtl = visual.last_rtl;
            offsets = Some(visual.glyph_offsets(&text));
        }
        let time = time.filter(|t| !t.is_empty()).map(|t| {
            advances::layout(
                ui,
                egui::text::LayoutJob::simple_singleline(t.to_owned(), semibold(11.), fg),
            )
        });
        let extra = time.as_ref().map_or(0., |g| {
            (g.size().x + 2. * BADGE_PAD + BADGE_GAP + TRAILING - PAD[2]).max(0.)
        });
        let mut lines = text
            .rows
            .iter()
            .map(|row| row.rect().width())
            .collect::<Vec<_>>();
        if let Some(last) = lines.last_mut()
            && (!last_rtl || time.is_none())
            && *last + extra <= limit
        {
            *last += extra;
        } else {
            lines.push(extra);
        }
        let width = lines.iter().copied().fold(0., f32::max) + PAD[0] + PAD[2];
        Self {
            text,
            offsets,
            time,
            lines,
            extra,
            width,
        }
    }
    pub(in crate::ui) fn height(&self) -> f32 {
        PAD[1] + self.lines.len() as f32 * LINE + PAD[3]
    }
    fn x(&self, center: f32, i: usize) -> f32 {
        (center - self.lines[i] / 2.).floor()
    }
    pub(in crate::ui) fn paint(&self, p: &Painter, center: f32, top: f32) -> Rect {
        let at = pos2(center, top);
        let full = Rect::from_min_size(
            at - vec2(self.width / 2., 0.),
            vec2(self.width, self.height()),
        );
        let bg = color("msgServiceBg");
        let last = self.lines.len() - 1;
        let mut previous = 0.;
        for (i, &w) in self.lines.iter().enumerate() {
            let add = if i == last && i > 0 && w > self.extra && w < self.lines[i - 1] {
                LAST_LINE_ADD
            } else {
                0.
            };
            let width = w + PAD[0] + PAD[2] + add;
            let y = top + LINE * i as f32;
            let rect = Rect::from_min_size(
                pos2((center - width / 2.).floor(), y),
                vec2(width, LINE + PAD[1] + PAD[3]),
            );
            p.rect_filled(rect, 12., bg);
            if i != 0 {
                let bridge = width.min(previous);
                p.rect_filled(
                    Rect::from_center_size(pos2(center, y + PAD[1]), vec2(bridge, LINE)),
                    0.,
                    bg,
                );
            }
            previous = width;
        }
        let y = top + PAD[1];
        for (index, row) in self.text.rows.iter().enumerate() {
            let at = pos2(self.x(center, index), y + index as f32 * LINE);
            let paint = if self.text.rows.len() > 1 {
                p.with_clip_rect(Rect::from_min_max(
                    pos2(full.left(), at.y),
                    pos2(full.right(), at.y + LINE),
                ))
            } else {
                p.clone()
            };
            paint.galley(
                at - row.pos.to_vec2(),
                self.text.clone(),
                color("msgServiceFg"),
            );
        }
        if let Some(time) = &self.time {
            let w = self.lines[last] - self.extra;
            let height = time.size().y + 4.;
            let at = pos2(
                self.x(center, last) + w + if w > 0.001 { BADGE_GAP } else { 0. },
                y + last as f32 * LINE + ((LINE - height) / 2.).trunc(),
            );
            let rect = Rect::from_min_size(at, time.size() + vec2(2. * BADGE_PAD, 4.));
            p.rect_filled(rect, 10., Color32::from_black_alpha(30));
            p.galley(
                at + vec2(BADGE_PAD, 2.),
                time.clone(),
                color("msgServiceFg"),
            );
        }
        full
    }
    fn underline(&self, p: &Painter, center: f32, top: f32, range: &std::ops::Range<usize>) {
        let mut visual = 0;
        let mut logical = 0;
        for (i, row) in self.text.rows.iter().enumerate() {
            let left = self.x(center, i);
            let y = top + PAD[1] + (i + 1) as f32 * LINE - 2.;
            let mut run: Option<(f32, f32)> = None;
            for g in &row.glyphs {
                let offset = self
                    .offsets
                    .as_ref()
                    .and_then(|v| v.get(visual))
                    .copied()
                    .unwrap_or(logical);
                if range.contains(&offset) {
                    let right = left + g.pos.x + g.advance_width;
                    run = Some((run.map_or(left + g.pos.x, |r| r.0), right));
                } else if let Some((x, end)) = run.take() {
                    p.hline(x..=end, y, (1., color("msgServiceFg")));
                }
                visual += 1;
                logical += g.chr.len_utf16();
            }
            if let Some((x, end)) = run {
                p.hline(x..=end, y, (1., color("msgServiceFg")));
            }
            if row.ends_with_newline {
                visual += 1;
                logical += 1;
            }
        }
    }

    /// Return a UTF-16 offset only on a painted glyph, never on the clock.
    pub(in crate::ui) fn character(&self, center: f32, top: f32, hover: Pos2) -> Option<usize> {
        let row = ((hover.y - top - PAD[1]) / LINE).floor();
        if row < 0. {
            return None;
        }
        let i = row as usize;
        let line = self.text.rows.get(i)?;
        let x = hover.x - self.x(center, i);
        let index = line
            .glyphs
            .iter()
            .position(|g| x >= g.pos.x && x < g.pos.x + g.advance_width)?;
        let before = self.text.rows[..i]
            .iter()
            .map(|r| r.glyphs.len() + usize::from(r.ends_with_newline))
            .sum::<usize>();
        if let Some(offsets) = &self.offsets {
            return offsets.get(before + index).copied();
        }
        Some(
            self.text
                .text()
                .chars()
                .take(before + index)
                .map(char::len_utf16)
                .sum(),
        )
    }
}

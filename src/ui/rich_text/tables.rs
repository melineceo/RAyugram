//! A rich message still has one logical text buffer. Replace only the table
//! row geometry. Cell separators each consume one cursor slot, so selection,
//! custom emoji and link offsets continue to address the original text.
use super::*;
use crate::text::tables::Table;
use egui::{
    Id, Pos2, pos2,
    text::{CCursor, CCursorRange},
    vec2,
};
use std::{ops::Range, sync::OnceLock};
mod grid;
mod paint;
struct Placed {
    outer: Rect,
    content: Pos2,
    galley: Arc<Galley>,
    header: bool,
    chars: Range<usize>,
}
struct Grid {
    size: Vec2,
    border: bool,
    cells: Vec<Placed>,
}
pub(in crate::ui) struct Layout {
    id: Id,
    grid: Arc<Grid>,
    chars: Range<usize>,
    visible: Rect,
    scroll: f32,
    scale: f32,
    selected: bool,
}
impl Layout {
    fn shift(&self) -> Vec2 {
        self.visible.min.to_vec2() - vec2(self.scroll, 0.)
    }
    pub(super) fn overflow(&self) -> f32 {
        (self.grid.size.x - self.visible.width()).max(0.)
    }
    fn covered_by(&self, selection: &CCursorRange) -> bool {
        let [a, b] = selection.sorted_cursors();
        a.index.0 <= self.chars.start && b.index.0 >= self.chars.end
    }
}
type Slot = Arc<OnceLock<Option<Arc<Grid>>>>;
#[derive(Default)]
struct CreateSlot;
impl egui::cache::ComputerMut<Id, Slot> for CreateSlot {
    fn compute(&mut self, _: Id) -> Slot {
        Slot::default()
    }
}
// Avoid holding the egui state lock while measuring the cell text.
fn cached(ui: &egui::Ui, id: Id, build: impl FnOnce() -> Option<Grid>) -> Option<Arc<Grid>> {
    let slot = ui.memory_mut(|m| {
        m.caches
            .cache::<egui::cache::FrameCache<Slot, CreateSlot>>()
            .get(id)
            .clone()
    });
    slot.get_or_init(|| build().map(Arc::new)).clone()
}
struct RowInfo {
    offset: usize,
    chars: usize,
}
fn positions(base: &Galley) -> Vec<RowInfo> {
    let mut offset = 0;
    let mut chars = 0;
    base.rows
        .iter()
        .map(|row| {
            let result = RowInfo { offset, chars };
            offset += row.glyphs.iter().map(|g| g.chr.len_utf16()).sum::<usize>()
                + usize::from(row.ends_with_newline);
            chars += row.glyphs.len() + usize::from(row.ends_with_newline);
            result
        })
        .collect()
}
fn rebuild_bounds(g: &mut Galley) {
    g.mesh_bounds = Rect::NOTHING;
    g.num_indices = 0;
    g.num_vertices = 0;
    for row in &g.rows {
        g.mesh_bounds = g
            .mesh_bounds
            .union(row.visuals.mesh_bounds.translate(row.pos.to_vec2()));
        g.num_indices += row.visuals.mesh.indices.len();
        g.num_vertices += row.visuals.mesh.vertices.len();
    }
}
// Validate an entire layout before touching the original. Old local
// snapshots, translated text and invalid spans keep the plain fallback.
pub(in crate::ui) fn arrange(
    ui: &egui::Ui,
    key: (i64, i64, i32),
    layout: &mut blocks::MessageText,
    text: &TextWithEntities,
    tables: &[Table],
    width: f32,
    font_size: f32,
    selected: bool,
) -> bool {
    if tables.is_empty() {
        return false;
    }
    let Some((g, tables, translations)) = build(
        ui,
        key,
        &layout.galley,
        text,
        tables,
        width,
        font_size,
        selected,
    ) else {
        return false;
    };
    for quote in &mut layout.quotes {
        if let Some((_, dy)) = translations
            .iter()
            .rev()
            .find(|(at, _)| *at <= quote.rect.bottom())
        {
            quote.rect = quote.rect.translate(vec2(0., *dy));
        }
    }
    layout.galley = g;
    layout.tables = tables;
    true
}
type Output = (Arc<Galley>, Vec<Layout>, Vec<(f32, f32)>);
fn build(
    ui: &egui::Ui,
    key: (i64, i64, i32),
    base: &Arc<Galley>,
    text: &TextWithEntities,
    tables: &[Table],
    width: f32,
    font_size: f32,
    selected: bool,
) -> Option<Output> {
    let scale = font_size / 13.;
    let map = Utf16Map::new(&text.text);
    // The text shaper may reserve an extra trailing space beyond the viewport.
    if !width.is_finite() || width <= 0. || base.job.text != text.text {
        return None;
    }
    let guides = positions(base);
    let mut output = base.clone();
    let g = Arc::make_mut(&mut output);
    g.rows.clear();
    let root = Id::unique(("article-table", ui.ctx().viewport_id(), key));
    let signature = root.with((
        &base.job,
        width.to_bits(),
        scale.to_bits(),
        base.pixels_per_point.to_bits(),
    ));
    let mut pending = tables.iter().peekable();
    let mut layouts = Vec::new();
    let mut translations = Vec::new();
    let mut dy = ARTICLE_TOP_SKIP;
    let mut i = 0;
    let headings = text
        .entities
        .iter()
        .filter(|e| matches!(e.kind, EntityKind::Heading(_)))
        .map(|e| e.range.offset)
        .collect::<BTreeSet<_>>();
    while i < base.rows.len() {
        let start = guides[i].offset;
        let mut next = pending.peek().copied();
        let hard = i == 0 || base.rows[i - 1].ends_with_newline;
        let is_table = next.is_some_and(|t| t.range.offset == start);
        if hard && i > 0 {
            let skip = if is_table && next.is_some_and(|t| !t.caption.is_empty()) {
                6.
            } else if is_table {
                8.
            } else if headings.contains(&start) {
                10.
            } else {
                4.
            };
            dy += (skip * scale).round();
        }
        translations.push((base.rows[i].pos.y, dy));
        if !is_table {
            let mut row = base.rows[i].clone();
            row.pos.y += dy;
            g.rows.push(row);
            i += 1;
            continue;
        }
        if !hard {
            return None;
        }
        let src = next.take()?;
        pending.next();
        let end = src.range.end()?;
        if end > map.utf16_len() {
            return None;
        }
        let stop = guides.partition_point(|row| row.offset <= end);
        if stop <= i {
            return None;
        }
        let after = guides.get(stop).map_or(map.utf16_len(), |r| r.offset);
        let tail = stop != base.rows.len();
        if after != end + usize::from(tail) {
            return None;
        }
        let id = root.with(layouts.len());
        let grid = cached(ui, signature.with(src), || {
            grid::layout(ui, &base.job, &map, src, width, scale)
        })?;
        let top = base.rows[i].pos.y + dy;
        let visible = Rect::from_min_size(pos2(0., top), vec2(grid.size.x.min(width), grid.size.y));
        let overflow = (grid.size.x - width).max(0.);
        let scroll = ui
            .data(|d| d.get_temp::<f32>(id))
            .unwrap_or(0.)
            .clamp(0., overflow);
        let first = guides[i].chars;
        let count = map.slice(src.range).ok()?.chars().count();
        let mut consumed = 0;
        // Positioned rows stay in logical (copy) order, including rows
        // with the same Y belonging to different columns.
        for (n, cell) in grid.cells.iter().enumerate() {
            if cell.chars.start != consumed {
                return None;
            }
            let at = cell.content.to_vec2() + vec2(-scroll, top);
            for mut row in cell.galley.rows.iter().cloned() {
                row.pos += at;
                consumed += row.glyphs.len() + usize::from(row.ends_with_newline);
                g.rows.push(row);
            }
            if n + 1 != grid.cells.len() || tail {
                g.rows.last_mut()?.ends_with_newline = true;
                consumed += 1;
            }
        }
        if consumed != count + usize::from(tail) {
            return None;
        }
        layouts.push(Layout {
            id,
            grid,
            chars: first..first + count,
            visible,
            scroll,
            scale,
            selected,
        });
        let next_y = visible.bottom()
            + if overflow > 0. {
                (scale * 13.).round()
            } else {
                0.
            };
        dy = next_y - base.rows[stop - 1].rect().bottom();
        i = stop;
    }
    if pending.next().is_some() {
        return None;
    }
    g.rect.max.y += dy;
    g.rect.max.x = width;
    rebuild_bounds(g);
    Some((output, layouts, translations))
}

pub(in crate::ui) fn cursor(tables: &[Layout], galley: &Galley, point: Vec2) -> CCursor {
    let Some(t) = tables
        .iter()
        .find(|t| t.visible.y_range().contains(point.y))
    else {
        return galley.cursor_from_pos(point);
    };
    let p = (point - t.shift()).to_pos2();
    let distance = |c: &Placed| c.outer.distance_sq_to_pos(p);
    let Some(c) = t
        .grid
        .cells
        .iter()
        .min_by(|l, r| distance(l).total_cmp(&distance(r)))
    else {
        return CCursor::new(t.chars.start);
    };
    let mut result = c.galley.cursor_from_pos(p - c.content);
    result.index.0 += t.chars.start + c.chars.start;
    result
}
pub(in crate::ui) fn expand(tables: &[Layout], range: CCursorRange) -> CCursorRange {
    if tables.is_empty() || range.is_empty() {
        return range;
    }
    let [a, b] = range.sorted_cursors();
    let (mut start, mut end) = (a.index.0, b.index.0);
    for t in tables {
        let from = t.chars.start;
        if start >= t.chars.end || end <= from {
            continue;
        }
        if t.grid
            .cells
            .iter()
            .any(|c| start >= from + c.chars.start && end <= from + c.chars.end)
        {
            continue;
        }
        start = start.min(from);
        end = end.max(t.chars.end);
    }
    if (start, end) == (a.index.0, b.index.0) {
        range
    } else {
        CCursorRange::two(CCursor::new(start), CCursor::new(end))
    }
}

/// A selection crossing cells is painted on the table as one block. Keep
/// leading/trailing paragraphs and partial cells in the normal text pass.
pub(in crate::ui) fn text_runs(
    tables: &[Layout],
    range: CCursorRange,
    mut draw: impl FnMut(CCursorRange),
) {
    let [mut start, end] = range.sorted_cursors();
    for t in tables.iter().filter(|t| t.covered_by(&range)) {
        if start.index.0 < t.chars.start {
            draw(CCursorRange::two(start, CCursor::new(t.chars.start)));
        }
        start = CCursor::new(t.chars.end);
    }
    if start.index < end.index {
        draw(CCursorRange::two(start, end));
    }
}

#[cfg(test)]
mod tests;

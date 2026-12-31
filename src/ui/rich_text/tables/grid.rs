//! Measure cells in logical pixels. Share spare width until short columns
//! reach their preferred widths, then distribute what remains. A spanning
//! cell sees the internal separators as part of its available space.
use super::*;
use crate::text::tables::{Align, Cell, Table};
use egui::vec2;
use std::ops::Range;
const COLUMNS: usize = 20; // Iv::RichMessageLimits
struct Measure<'a> {
    src: &'a Cell,
    x: Range<usize>,
    y: Range<usize>,
    preferred: i32,
    job: LayoutJob,
    laid: Option<Arc<Galley>>,
    height: i32,
}
fn cell_job(job: &LayoutJob, bytes: Range<usize>, header: bool, scale: f32) -> Option<LayoutJob> {
    let text = job.text.get(bytes.clone())?.to_owned();
    let mut out = LayoutJob {
        text,
        ..Default::default()
    };
    let first = job
        .sections
        .partition_point(|s| usize::from(s.byte_range.end) <= bytes.start);
    for s in &job.sections[first..] {
        let start = usize::from(s.byte_range.start).max(bytes.start);
        if start >= bytes.end {
            break;
        }
        let end = usize::from(s.byte_range.end).min(bytes.end);
        let mut format = s.format.clone();
        format.extra_letter_spacing = 0.;
        format.line_height = Some(((if header { 20. } else { 18. }) * scale).round());
        out.sections.push(LayoutSection {
            leading_space: 0.,
            byte_range: (start - bytes.start).into()..(end - bytes.start).into(),
            format,
        });
    }
    if out.sections.is_empty() {
        if !out.text.is_empty() {
            return None;
        }
        out.sections.push(LayoutSection {
            leading_space: 0.,
            byte_range: 0.into()..0.into(),
            format: TextFormat::simple(FontId::proportional(13. * scale), Color32::TRANSPARENT),
        });
    }
    Some(out)
}
fn span(sizes: &[i32], range: Range<usize>, border: i32) -> i32 {
    sizes[range.clone()].iter().sum::<i32>() + (range.len() as i32 - 1) * border
}
fn spread(sizes: &mut [i32], delta: i32) {
    if delta <= 0 || sizes.is_empty() {
        return;
    }
    let n = sizes.len() as i32;
    for (i, v) in sizes.iter_mut().enumerate() {
        *v += delta / n + i32::from((i as i32) < delta % n);
    }
}
fn widths(
    cells: &[Measure<'_>],
    count: usize,
    width: i32,
    pad: i32,
    border: i32,
    scale: f32,
) -> Vec<i32> {
    let min = (96. * scale).round() as i32;
    let mut sizes = vec![2 * pad + (3. * scale).round().max(1.) as i32; count];
    let mut wanted = vec![0; count];
    let mut merged = Vec::new();
    for cell in cells {
        if cell.x.len() == 1 {
            let col = cell.x.start;
            wanted[col] = wanted[col].max(cell.preferred);
            sizes[col] = sizes[col].max(wanted[col].min(min));
        } else {
            merged.push(cell);
        }
    }
    merged.sort_by_key(|c| (c.x.len(), c.y.start, c.x.start));
    for c in &merged {
        let missing = c.preferred.min(min) - span(&sizes, c.x.clone(), border);
        spread(&mut sizes[c.x.clone()], missing);
    }
    let mut free = width - sizes.iter().sum::<i32>() - (count as i32 + 1) * border;
    while free > 0 {
        let active = sizes.iter().zip(&wanted).filter(|(v, w)| v < w).count() as i32;
        if active == 0 {
            break;
        }
        let step = (free / active).max(1);
        for (size, &target) in sizes.iter_mut().zip(&wanted) {
            let delta = (target - *size).clamp(0, step.min(free));
            *size += delta;
            free -= delta;
        }
    }
    for c in merged {
        if free <= 0 {
            break;
        }
        let delta = (c.preferred - span(&sizes, c.x.clone(), border)).clamp(0, free);
        spread(&mut sizes[c.x.clone()], delta);
        free -= delta;
    }
    spread(&mut sizes, free);
    sizes
}
fn cumulative(sizes: &[i32], border: i32) -> Vec<i32> {
    let mut pos = border;
    std::iter::once(border)
        .chain(sizes.iter().map(|&value| {
            pos += value + border;
            pos
        }))
        .collect()
}
fn shift(alignment: &Align, free: f32) -> f32 {
    match alignment {
        Align::Start => 0.,
        Align::Center => (free / 2.).floor(),
        Align::End => free,
    }
    .max(0.)
}
// QCharAttributes accepts a break after the hyphen in a compound
// word. Epaint prioritises an earlier space. Use the already measured
// unwrapped run to find such breaks without adding any cursor characters.
fn compound_lines(
    ui: &egui::Ui,
    job: &LayoutJob,
    natural: &Galley,
    header: bool,
    scale: f32,
) -> Option<Arc<Galley>> {
    if !job.text.contains('-') || !job.text.contains(' ') || natural.rows.len() != 1 {
        return None;
    }
    let glyphs = &natural.rows.first()?.glyphs;
    let width = job.wrap.max_width;
    let mut start = 0;
    let mut breaks = Vec::new();
    let mut changed = false;
    while start < glyphs.len() {
        let mut stop = start;
        let mut space = None;
        let mut dash = None;
        while let Some(g) = glyphs.get(stop) {
            if g.chr == ' ' {
                space = Some(stop + 1);
            } else if g.max_x() - glyphs[start].pos.x > width + 0.5 {
                break;
            } else if g.chr == '-'
                && stop > start
                && glyphs[stop - 1].chr.is_alphabetic()
                && glyphs.get(stop + 1).is_some_and(|g| g.chr.is_alphabetic())
            {
                dash = Some(stop + 1);
            }
            stop += 1;
        }
        if stop == glyphs.len() {
            break;
        }
        let cut = space.max(dash)?;
        changed |= dash == Some(cut) && space.is_some();
        breaks.push(cut);
        start = cut;
    }
    if !changed {
        return None;
    }
    let mut result = natural.clone();
    result.rows.clear();
    let mut offset = 0;
    let mut begin = 0;
    let mut y = 0.;
    let mut right = 0_f32;
    breaks.push(glyphs.len());
    for end in breaks {
        let next = offset
            + glyphs[begin..end]
                .iter()
                .map(|g| g.chr.len_utf8())
                .sum::<usize>();
        let part = cell_job(job, offset..next, header, scale)?;
        let laid = advances::layout(ui, part);
        let mut row = laid.rows.first()?.clone();
        let last = row.glyphs.iter().rev().find(|g| g.chr != ' ')?;
        if last.max_x() > width + 0.5 || laid.rows.len() != 1 {
            return None;
        }
        row.pos.y += y;
        y += laid.size().y;
        right = right.max(laid.size().x.min(width));
        result.rows.push(row);
        begin = end;
        offset = next;
    }
    result.job = Arc::new(job.clone());
    result.rect.max = result.rect.min + vec2(right, y);
    rebuild_bounds(&mut result);
    Some(Arc::new(result))
}

pub(super) fn layout(
    ui: &egui::Ui,
    job: &LayoutJob,
    map: &Utf16Map<'_>,
    src: &Table,
    width: f32,
    scale: f32,
) -> Option<Grid> {
    let px = |v: f32| (v * scale).round() as i32;
    let pad = px(6.);
    let vertical = if src.compact { px(8.) / 2 } else { px(8.) };
    let border = i32::from(src.bordered);
    let mut occupied = [0usize; COLUMNS];
    let mut count = 0usize;
    let mut cells = Vec::new();
    let mut offset = src.range.offset;
    for (y, row) in src.rows.iter().enumerate() {
        if y > 0 {
            offset += 1;
        }
        let mut cursor = 0;
        for (i, cell) in row.iter().enumerate() {
            if i > 0 {
                offset += 1;
            }
            if cell.range.offset != offset {
                return None;
            }
            offset = cell.range.end()?;
            let until = (y + usize::from(cell.rowspan.max(1))).min(src.rows.len());
            let n = usize::from(cell.colspan.max(1)).min(COLUMNS);
            let start = (cursor..COLUMNS).find(|&x| {
                occupied[x..(x + n).min(COLUMNS)]
                    .iter()
                    .all(|&end| end <= y)
            })?;
            cursor = (start + n).min(COLUMNS);
            occupied[start..cursor].fill(until);
            count = count.max(cursor);
            let bytes = map.range_to_utf8(cell.range).ok()?;
            let job = cell_job(job, bytes, cell.header, scale)?;
            let galley = advances::layout(ui, job.clone());
            let preferred = galley.size().x.ceil() as i32 + 2 * pad;
            cells.push(Measure {
                src: cell,
                x: start..cursor,
                y: y..until,
                preferred,
                job,
                laid: Some(galley),
                height: 0,
            });
        }
    }
    if count == 0 || offset != src.range.end()? {
        return None;
    }
    let w = width.round().max(1.) as i32;
    let widths = widths(&cells, count, w, pad, border, scale);
    let mut heights = vec![0; src.rows.len()];
    let mut merged = Vec::new();
    for (i, c) in cells.iter_mut().enumerate() {
        let available = span(&widths, c.x.clone(), border);
        if available < c.preferred {
            c.job.wrap.max_width = (available - 2 * pad).max(1) as f32;
            c.laid = compound_lines(ui, &c.job, c.laid.as_deref()?, c.src.header, scale)
                .or_else(|| Some(advances::layout(ui, std::mem::take(&mut c.job))));
        }
        c.height =
            (c.laid.as_ref()?.size().y.ceil() as i32).max(px(if c.src.header { 20. } else { 18. }))
                + 2 * vertical;
        if c.y.len() == 1 {
            heights[c.y.start] = heights[c.y.start].max(c.height);
        } else {
            merged.push(i);
        }
    }
    merged.sort_by_key(|&i| cells[i].y.len());
    for i in merged {
        let c = &cells[i];
        let missing = c.height - span(&heights, c.y.clone(), border);
        spread(&mut heights[c.y.clone()], missing);
    }
    let xs = cumulative(&widths, border);
    let ys = cumulative(&heights, border);
    let mut result = Vec::with_capacity(cells.len());
    let mut previous = src.range.offset;
    let mut chars = 0;
    for c in cells {
        let r = Rect::from_min_max(
            egui::pos2(xs[c.x.start] as f32, ys[c.y.start] as f32),
            egui::pos2((xs[c.x.end] - border) as f32, (ys[c.y.end] - border) as f32),
        );
        let mut galley = c.laid?;
        if c.src.horizontal != Align::Start {
            for row in &mut Arc::make_mut(&mut galley).rows {
                row.pos.x = shift(&c.src.horizontal, r.width() - 2. * pad as f32 - row.size.x);
            }
        }
        let top = vertical as f32 + shift(&c.src.vertical, r.height() - c.height as f32);
        let content = r.min + vec2(pad as f32, top);
        // Tabs and newlines are single code points in the copied text.
        chars += c.src.range.offset.checked_sub(previous)?;
        let start = chars;
        chars += galley.job.text.chars().count();
        previous = c.src.range.end()?;
        result.push(Placed {
            outer: r,
            content,
            galley,
            header: c.src.header || (src.striped && c.y.start % 2 == 0),
            chars: start..chars,
        });
    }
    Some(Grid {
        size: vec2(*xs.last()? as f32, *ys.last()? as f32),
        border: src.bordered,
        cells: result,
    })
}
#[test]
fn span_distribution_keeps_all_space_and_assigns_remainder_to_first() {
    let mut cols = [30, 30, 20];
    spread(&mut cols[..2], 15);
    assert_eq!(cols, [38, 37, 20]);
    assert_eq!(span(&cols, 0..2, 1), 76);
}

//! Paragraphs with Telegram blockquote entities. Width, quote marks and
//! margins follow historyTextStyle / lib_ui::Text::String::quotePadding.
use super::*;
use crate::ui::{assets, channel_tools::resource};
use egui::{Id, Pos2, Ui, pos2, vec2};

const LEFT: f32 = 10.;
const RIGHT: f32 = 20.;
const PADDING: f32 = 2.;
const SKIP: f32 = 4.;
const COLLAPSED: usize = 3;

// historyTextStyle.pre in chat_helpers.style. The copy header is UI,
// never part of the text or its UTF-16 selection offsets.
const PRE_RIGHT: f32 = 4.;
const PRE_HEADER: f32 = 20.;

struct Code {
    range: Utf16Range,
    header: Arc<Galley>,
}

fn header_text(language: &str) -> &str {
    if language.is_empty() {
        "копировать"
    } else {
        language
    }
}

fn header_job(language: &str, font: FontId, color: Color32, width: f32) -> LayoutJob {
    let mut job = LayoutJob::simple_singleline(header_text(language).into(), font, color);
    job.wrap.max_width = (width - LEFT - 20.).max(1.);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job
}

// Message::monospaceMaxWidth admits a wider bubble only for a wide
// preformatted block. Ordinary text and inline code retain msgMaxWidth.
pub(in crate::ui) fn width_limit(
    ui: &Ui,
    text: &TextWithEntities,
    font_size: f32,
    normal: f32,
    available: f32,
) -> f32 {
    if available <= normal
        || !text
            .entities
            .iter()
            .any(|e| matches!(e.kind, EntityKind::Pre { .. }))
    {
        return normal.min(available);
    }
    let map = Utf16Map::new(&text.text);
    let mut limit = normal;
    for entity in &text.entities {
        if !matches!(entity.kind, EntityKind::Pre { .. }) {
            continue;
        }
        let Ok(value) = map.slice(entity.range) else {
            continue;
        };
        let galley =
            ui.painter()
                .layout_no_wrap(value.into(), FontId::monospace(font_size), Color32::WHITE);
        limit = limit
            .max(galley.size().x.ceil() + LEFT + PRE_RIGHT + 2. * crate::ui::bubble::MSG_PADDING_X);
        if limit >= available {
            return available;
        }
    }
    limit
}

fn notice_id(ctx: &egui::Context) -> Id {
    Id::unique(("code-copied", ctx.viewport_id()))
}

pub(in crate::ui) fn show_notice(ui: &Ui) {
    let id = notice_id(ui.ctx());
    if let Some(start) = ui.data(|d| d.get_temp::<std::time::Instant>(id))
        && crate::ui::peer_info::show_notice(ui, start, "Код скопирован в буфер обмена.")
    {
        ui.data_mut(|d| d.remove::<std::time::Instant>(id));
    }
}

pub(in crate::ui) struct MessageText {
    pub galley: Arc<Galley>,
    pub(in crate::ui) quotes: Vec<Quote>,
    pub ends_in_quote: bool,
    pub(in crate::ui) tables: Vec<tables::Layout>,
}

impl std::ops::Deref for MessageText {
    type Target = Galley;
    fn deref(&self) -> &Galley {
        &self.galley
    }
}

pub(in crate::ui) struct Quote {
    key: Id,
    pub(super) rect: Rect,
    collapsed: bool,
    expanded: bool,
    lines: usize,
    code: Option<Code>,
}

fn prepare(
    ui: &Ui,
    key: (i64, i64, i32),
    text: &TextWithEntities,
    colors: &TextColors,
    width: f32,
    mut sections: Vec<LayoutSection>,
    font_size: f32,
) -> MessageText {
    let plain = || MessageText {
        galley: ui
            .painter()
            .layout_job(job_with_colors(text, colors, sections.clone(), width)),
        quotes: vec![],
        ends_in_quote: false,
        tables: Vec::new(),
    };
    let mut ranges: Vec<_> = text
        .entities
        .iter()
        .filter_map(|e| match e.kind {
            EntityKind::Blockquote { collapsed } if e.range.length > 0 => {
                Some((e.range, collapsed, None))
            }
            EntityKind::Pre { ref language } if e.range.length > 0 => {
                Some((e.range, false, Some(language.as_str())))
            }
            _ => None,
        })
        .collect();
    if ranges.is_empty() {
        return plain();
    }
    ranges.sort_by_key(|r| r.0.offset);
    // Paint a single rounded background, including whitespace between lines.
    for section in &mut sections {
        if section.format.background == PRE_BG {
            section.format.line_height = Some(18. * font_size / 13.);
            section.format.background = Color32::TRANSPARENT;
        } else if section.format.background == colors.quote_bg() {
            section.format.background = Color32::TRANSPARENT;
        }
    }
    let narrow = |right: f32| {
        ui.painter().layout_job(job_with_colors(
            text,
            colors,
            sections.clone(),
            (width - LEFT - right).max(1.),
        ))
    };
    let quoted = ranges.iter().any(|v| v.2.is_none()).then(|| narrow(RIGHT));
    let code = ranges
        .iter()
        .any(|v| v.2.is_some())
        .then(|| narrow(PRE_RIGHT));
    let mut galley = ui
        .painter()
        .layout_job(job_with_colors(text, colors, sections, width));
    let layout = Arc::make_mut(&mut galley);
    let normal = std::mem::take(&mut layout.rows);
    let mut wide = normal.split_inclusive(|row| row.ends_with_newline);
    let mut compact = quoted
        .as_ref()
        .map(|g| g.rows.split_inclusive(|row| row.ends_with_newline));
    let mut pre = code
        .as_ref()
        .map(|g| g.rows.split_inclusive(|row| row.ends_with_newline));
    let mut offset = 0;
    let mut y = 0.;
    let mut active = None;
    let mut quotes: Vec<Quote> = Vec::new();
    let mut max_width = 0_f32;
    let mut bounds = Rect::NOTHING;
    let mut vertices = 0;
    let mut indices = 0;
    for paragraph in text.text.split('\n') {
        let Some(regular) = wide.next() else {
            break;
        };
        let indented = compact
            .as_mut()
            .and_then(|rows| rows.next())
            .unwrap_or(regular);
        let code_rows = pre.as_mut().and_then(|rows| rows.next()).unwrap_or(regular);
        let length = paragraph.encode_utf16().count();
        let quote = ranges.iter().find(|(range, _, _)| {
            range
                .intersection(Utf16Range::new(offset, length.max(1)))
                .is_some()
        });
        offset += length + 1;
        let next = quote.map(|(range, _, _)| range.offset);
        if active != next {
            if active.is_some() {
                y += PADDING + SKIP;
            }
            if let Some(&(range, collapsed, language)) = quote {
                let key = Id::unique(("quote-block", ui.ctx().viewport_id(), key, range.offset));
                let expanded = collapsed
                    && (crate::ui::chats::quote::previewing(ui)
                        || ui.data(|d| d.get_temp::<bool>(key).unwrap_or(false)));
                y += SKIP;
                let code = language.map(|lang| Code {
                    range,
                    header: ui.painter().layout_job(header_job(
                        lang,
                        FontId::monospace(font_size),
                        colors.mono,
                        width,
                    )),
                });
                let header_width = code.as_ref().map_or(0., |c| {
                    (c.header.size().x + 2. * LEFT + 16.).max(40.).min(width)
                });
                quotes.push(Quote {
                    code,
                    key,
                    rect: Rect::from_min_size(pos2(0., y), vec2(header_width, 0.)),
                    collapsed,
                    expanded,
                    lines: 0,
                });
                y += PADDING + if language.is_some() { PRE_HEADER } else { 0. };
            }
            active = next;
        }
        let rows = match quote {
            Some((_, _, Some(_))) => code_rows,
            Some(_) => indented,
            None => regular,
        };
        for line in rows {
            let mut row = line.clone();
            row.pos = pos2(0., y);
            if let Some(q) = quotes.last_mut().filter(|_| active.is_some()) {
                row.pos.x += LEFT;
                q.lines += 1;
                let right = if q.code.is_some() { PRE_RIGHT } else { RIGHT };
                let w = if q.code.is_some() && !line.ends_with_newline && rows.len() > 1 {
                    width
                } else {
                    (line.size.x + LEFT + right).min(width)
                };
                q.rect.max.x = q.rect.max.x.max(w);
                max_width = max_width.max(q.rect.width());
                if q.collapsed && !q.expanded && q.lines > COLLAPSED {
                    // Keep every character, including non-BMP emoji and paragraph
                    // breaks, so the cursor after a fold still maps to Telegram's
                    // original UTF-16 offsets. No hidden glyph can receive a hit.
                    row.pos.y = (y - 1.).max(0.);
                    let hidden = Arc::make_mut(&mut row.row);
                    hidden.size = Vec2::ZERO;
                    hidden.visuals = Default::default();
                    for glyph in &mut hidden.glyphs {
                        glyph.first_vertex = 0;
                    }
                    layout.rows.push(row);
                    continue;
                }
                q.rect.max.y = y + line.size.y + PADDING;
            } else {
                max_width = max_width.max(line.size.x);
            }
            y += line.size.y;
            bounds = bounds.union(line.visuals.mesh_bounds.translate(row.pos.to_vec2()));
            vertices += line.visuals.mesh.vertices.len();
            indices += line.visuals.mesh.indices.len();
            layout.rows.push(row);
        }
    }
    if active.is_some() {
        y += PADDING + SKIP;
    }
    layout.rect = Rect::from_min_size(Pos2::ZERO, vec2(max_width, y));
    layout.mesh_bounds = bounds;
    layout.num_vertices = vertices;
    layout.num_indices = indices;
    MessageText {
        galley,
        quotes,
        ends_in_quote: active.is_some(),
        tables: Vec::new(),
    }
}

#[allow(clippy::too_many_arguments)]
pub(in crate::ui) fn layout(
    ui: &Ui,
    key: (i64, i64, i32),
    text: &TextWithEntities,
    colors: &TextColors,
    width: f32,
    revealed: bool,
    font_size: f32,
    library: &Library,
) -> MessageText {
    let sections = sections_for(text, colors, revealed, font_size, |id| {
        library.has_preview(id)
    });
    if !text.entities.iter().any(|e| {
        matches!(
            e.kind,
            EntityKind::Blockquote { .. } | EntityKind::Pre { .. }
        )
    }) {
        return MessageText {
            galley: advances::layout(ui, job_with_colors(text, colors, sections, width)),
            quotes: vec![],
            ends_in_quote: false,
            tables: Vec::new(),
        };
    }
    prepare(ui, key, text, colors, width, sections, font_size)
}

impl Quote {
    pub(super) fn paint(&self, ui: &Ui, hit: &Response, colors: &TextColors, copy: bool) -> bool {
        let r = self.rect.translate(hit.rect.min.to_vec2());
        if !ui.is_rect_visible(r) {
            return false;
        }
        let p = ui.painter();

        if let Some(code) = &self.code {
            let header = Rect::from_min_size(r.min, vec2(r.width(), PRE_HEADER));
            let fg = colors.mono;
            let corners = |top, bottom| egui::CornerRadius {
                nw: top,
                ne: top,
                sw: bottom,
                se: bottom,
            };
            let alpha = |a| Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), a);
            p.rect_filled(header, corners(5, 0), alpha(76));
            p.rect_filled(
                Rect::from_min_max(header.left_bottom(), r.max),
                corners(0, 5),
                PRE_BG,
            );
            let left = Rect::from_min_size(r.min, vec2(3., r.height()));
            p.with_clip_rect(left.intersect(ui.clip_rect()))
                .rect_filled(r, 5., alpha(229));
            p.galley(r.min + vec2(LEFT, 2.), code.header.clone(), fg);
            let icon = assets::load_adaptive_mask(
                ui.ctx(),
                "history-mini-copy",
                resource!("chat/mini_copy"),
            );
            let scale = ui.ctx().pixels_per_point().ceil().clamp(1., 3.);
            let size = icon.size_vec2() / scale;
            assets::paint_icon(
                p,
                &icon,
                Rect::from_min_size(r.right_top() + vec2(-4. - size.x, 2.), size),
                alpha(229),
            );
            if copy && hit.hover_pos().is_some_and(|point| header.contains(point)) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                return hit.clicked();
            }
            return false;
        }

        p.rect_filled(r, 5., colors.quote_bg());
        let left = Rect::from_min_size(r.min, vec2(3., r.height()));
        p.with_clip_rect(left.intersect(ui.clip_rect()))
            .rect_filled(r, 5., colors.quote);
        let scale = ui.ctx().pixels_per_point().ceil().clamp(1., 3.);
        let mark = assets::load_adaptive_mask(
            ui.ctx(),
            "history-mini-quote",
            resource!("chat/mini_quote"),
        );
        let size = mark.size_vec2() / scale;
        assets::paint_icon(
            p,
            &mark,
            Rect::from_min_size(r.right_top() + vec2(-4. - size.x, 4.), size),
            colors.quote,
        );
        if !self.collapsed || self.lines <= COLLAPSED {
            return false;
        }
        let arrow = assets::load_adaptive_mask(
            ui.ctx(),
            "history-quote-expand",
            resource!("intro_country_dropdown"),
        );
        let size = arrow.size_vec2() / scale;
        let uv = if self.expanded {
            Rect::from_min_max(pos2(0., 1.), pos2(1., 0.))
        } else {
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.))
        };
        p.image(
            arrow.id(),
            Rect::from_min_size(r.max - vec2(6., 4.) - size, size),
            uv,
            colors.quote,
        );
        if hit.hover_pos().is_some_and(|pos| r.contains(pos)) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            return hit.clicked();
        }
        false
    }

    pub(super) fn activate(&self, ui: &Ui, text: &TextWithEntities, account: i64) {
        if let Some(code) = &self.code {
            // PreClickHandler copies this block only, with a final line feed.
            if let Ok(mut body) = text.slice(code.range)
                && !body.text.is_empty()
            {
                if !body.text.ends_with('\n') {
                    body.text.push('\n');
                }
                crate::ui::chats::field::clipboard::copy(ui.ctx(), &body, account);
                let id = notice_id(ui.ctx());
                ui.data_mut(|d| d.insert_temp(id, std::time::Instant::now()));
                ui.ctx().request_repaint();
            }
            return;
        }
        ui.data_mut(|d| d.insert_temp(self.key, !self.expanded));
        ui.ctx().request_repaint();
    }
}

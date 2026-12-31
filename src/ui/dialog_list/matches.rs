//! Dialogs::RowPainter::Paint(FakeRow) and text from Dialogs::MessageView.
use super::*;
use crate::{
    telegram::search::MessageHit,
    text::entities::{Entity, EntityKind, TextWithEntities},
};

pub(super) fn display_from(app: &RAyugramApp, source: &Chat, hit: &MessageHit) -> Chat {
    let peers = &app.global_search.page.peers;
    let from = hit
        .display_from
        .or_else(|| hit.outgoing.then_some(app.account.id));
    if let Some(hidden) = hit.hidden_from.as_ref() {
        let mut chat = source.clone();
        chat.id = 0;
        chat.kind = ChatKind::Private;
        chat.title.clone_from(hidden);
        chat.marks = Default::default();
        chat.marks.inaccessible = true;
        chat.verified = false;
        chat.bot = false;
        return chat;
    }
    if let Some(peer) = from.and_then(|id| peers.get(&id)) {
        let mut chat =
            crate::telegram::discovery_chat(peer, crate::telegram::peer_info::title(peer));
        if chat.kind == ChatKind::Saved {
            chat.kind = ChatKind::Private;
        }
        return chat;
    }
    from.and_then(|id| {
        app.chats
            .iter()
            .chain(&app.archived_chats)
            .find(|c| c.id == id)
    })
    .unwrap_or(source)
    .clone()
}

/// Keep the sender, service label, excerpt and emoji positions in the same
/// UTF-16 coordinate space, even when several styles cover the same glyphs.
fn layout(
    ui: &egui::Ui,
    style: &crate::model::ChatPreviewText,
    hit: Option<&MessageHit>,
    preview: &str,
    body: &str,
    ink: Color32,
    accent: Color32,
    width: f32,
    loaded: impl Fn(i64) -> bool,
) -> (
    TextWithEntities,
    std::sync::Arc<egui::Galley>,
    Option<usize>,
) {
    use crate::ui::rich_text;
    let lead = body.strip_suffix(preview).map_or(0, str::len);
    let shift = body[..lead].encode_utf16().count() as isize;
    let mut text = TextWithEntities::plain(body);
    text.entities.extend(
        style
            .formatting
            .iter()
            .filter_map(|e| Some(Entity::new(e.kind.clone(), e.range.shifted(shift)?))),
    );
    text.entities.extend(
        style
            .spoilers
            .iter()
            .filter_map(|s| Some(Entity::new(EntityKind::Spoiler, s.shifted(shift)?))),
    );
    // Only keep valid highlight ranges. Zalgo filtering may change offsets.
    let mut marks: Vec<_> = hit
        .into_iter()
        .flat_map(|h| &h.highlights)
        .map(|r| r.start + lead..r.end + lead)
        .filter(|r| body.get(r.clone()).is_some())
        .collect();
    let quote = hit
        .and_then(|hit| hit.quote_end)
        .map(|pos| pos + lead)
        .filter(|&pos| body.get(pos..).is_some_and(|s| s.starts_with('\u{fffc}')));
    let label = quote.map_or(lead, |pos| pos + '\u{fffc}'.len_utf8());
    if let Some(end) = style.label_end.and_then(|end| label.checked_add(end))
        && body.get(label..end).is_some()
    {
        marks.push(label..end);
    }
    let boundaries = marks
        .iter()
        .flat_map(|r| [r.start, r.end])
        .chain(quote.into_iter().flat_map(|p| [p, label]));
    let colors = rich_text::TextColors::from_text(ink);
    let mut sections =
        rich_text::sections_with_boundaries(&text, &colors, false, 13., loaded, boundaries);
    for section in &mut sections {
        let start = section.byte_range.start;
        let f = &mut section.format;
        if quote.is_some_and(|pos| start == pos.into()) {
            f.color = Color32::TRANSPARENT;
            let advance = ui
                .painter()
                .layout_no_wrap("\u{fffc}".into(), FontId::proportional(13.), ink)
                .size()
                .x;
            section.leading_space = (20. - advance).max(0.);
        } else if f.color != Color32::TRANSPARENT
            && marks
                .iter()
                .any(|r| start >= r.start.into() && start < r.end.into())
        {
            f.color = accent;
            if f.strikethrough.width > 0. {
                f.strikethrough.color = accent;
            }
            if f.underline.width > 0. {
                f.underline.color = accent;
            }
        }
    }
    let job = egui::text::LayoutJob {
        text: body.to_owned(),
        sections,
        wrap: egui::text::TextWrapping {
            max_width: width.max(1.),
            max_rows: 1,
            break_anywhere: true,
            ..Default::default()
        },
        ..Default::default()
    };
    (text, ui.painter().layout_job(job), quote)
}

pub(super) fn paint(
    ui: &egui::Ui,
    painter: &egui::Painter,
    app: &RAyugramApp,
    key: (i64, i32),
    style: &crate::model::ChatPreviewText,
    hit: Option<&MessageHit>,
    preview: &str,
    body: &str,
    at: Pos2,
    ink: Color32,
    accent: Color32,
    width: f32,
) {
    let library = &app.emoji_panel.media;
    let (text, g, quote) = layout(ui, style, hit, preview, body, ink, accent, width, |id| {
        library.has_preview(id)
    });
    painter.galley(at, g.clone(), ink);
    if let Some(pos) = quote
        && let Some(row) = g.rows.first()
    {
        let count = body[..pos].chars().count();
        if count + usize::from(g.elided) < row.glyphs.len() {
            let glyph = &row.glyphs[count];
            let x = glyph.pos.x + glyph.advance_width;
            let icon = crate::ui::assets::load_adaptive_mask(
                ui.ctx(),
                "search-mini-quote",
                crate::ui::channel_tools::resource!("chat/mini_quote"),
            );
            paint_icon(
                painter,
                &icon,
                Rect::from_min_size(at + Vec2::new(x - 18., 3.), Vec2::new(16., 12.)),
                ink,
            );
        }
    }
    if !style.spoilers.is_empty() {
        crate::ui::spoiler::cover(painter, at, &g, &text, ink, None);
    }
    if !style.formatting.is_empty() {
        for (id, slot) in crate::ui::rich_text::inline_emoji_rects(&text, &g, false) {
            let area = slot.translate(at.to_vec2());
            // The final glyph may have been replaced by the ellipsis.
            if !painter.clip_rect().contains(area.center())
                || (g.elided
                    && g.rows
                        .first()
                        .and_then(|row| row.glyphs.last())
                        .is_some_and(|glyph| slot.center().x >= glyph.pos.x))
            {
                continue;
            }
            ui.ctx().data_mut(|d| {
                d.get_temp_mut_or_default::<Vec<i64>>(egui::Id::unique("memberDocuments"))
                    .push(id)
            });
            library.paint_dialog_emoji(
                ui,
                painter,
                egui::Id::unique(("dialog-emoji", key)),
                id,
                area,
                ink,
                crate::ui::power::effective(ui.ctx()).emoji_chat,
            );
        }
    }
}

#[test]
fn preview_emphasis_intersects_search_without_showing_spoiler_or_sender_style() {
    use crate::text::offsets::Utf16Range;
    let ctx = egui::Context::default();
    let body = " курсив ••";
    let mut hit = MessageHit {
        preview: body.trim().into(),
        highlights: vec![0.."кур".len(), "курсив ".len()..body.len() - 1],
        ..Default::default()
    };
    hit.style.formatting = vec![
        EntityKind::Italic,
        EntityKind::Underline,
        EntityKind::Strike,
    ]
    .into_iter()
    .map(|kind| Entity::new(kind, Utf16Range::new(0, 9)))
    .collect();
    hit.style.spoilers.push(Utf16Range::new(7, 2));
    let mut output = ctx.run_ui(Default::default(), |ui| {
        let (_, line, quote) = layout(
            ui,
            &hit.style,
            Some(&hit),
            &hit.preview,
            body,
            Color32::WHITE,
            Color32::RED,
            180.,
            |_| false,
        );
        assert_eq!(quote, None);
        let runs = &line.job.sections;
        assert!(!runs[0].format.italics);
        let first = &runs[1].format;
        assert!(first.italics && first.underline.width > 0. && first.strikethrough.width > 0.);
        assert_eq!(first.color, Color32::RED);
        assert_eq!(runs[2].format.color, Color32::WHITE);
        let last = &runs.last().unwrap().format;
        assert_eq!(last.color, Color32::TRANSPARENT);
        assert_eq!(last.underline.width, 0.);
        assert_eq!(last.strikethrough.width, 0.);
        assert_eq!(line.rows.len(), 1);
    });
    output.textures_delta.clear();
}

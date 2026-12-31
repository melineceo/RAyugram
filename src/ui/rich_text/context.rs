//! HistoryView::AddCopyLinkAction / AddPostLinkAction. The context menu
//! belongs to the bubble, but only its text widget knows which glyph was hit.
use super::*;
use crate::telegram::settings_security::labels::tr;
use egui::{Context, Id, Pos2};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::ui) struct CopyLink {
    pub label: &'static str,
    pub value: String,
}

fn external(value: &str) -> Option<String> {
    if let Some(query) = value.strip_prefix("internal:wrapped?") {
        let parsed = reqwest::Url::parse(&format!("internal:wrapped?{query}")).ok()?;
        let target = parsed
            .query_pairs()
            .find(|(k, _)| k == "url")?
            .1
            .into_owned();
        return (!target.is_empty() && !target.starts_with("internal:")).then_some(target);
    }
    if value.starts_with("internal:") || value.is_empty() {
        return None;
    }
    if has_explicit_scheme(value) {
        return Some(value.to_owned());
    }
    let domain = value.split(['/', '?', '#']).next()?;
    let scheme = if domain.ends_with(".ton") {
        "tonsite"
    } else {
        "https"
    };
    Some(format!("{scheme}://{value}"))
}

impl CopyLink {
    pub(in crate::ui) fn url(value: String) -> Self {
        Self {
            label: tr("lng_context_copy_link", "Копировать ссылку"),
            value,
        }
    }

    pub(in crate::ui) fn for_entity(text: &TextWithEntities, entity: &Entity) -> Option<Self> {
        let shown = Utf16Map::new(&text.text).slice(entity.range).ok()?;
        let label = match &entity.kind {
            EntityKind::TextUrl { url } => return Some(Self::url(external(url)?)),
            EntityKind::Url => return Some(Self::url(external(shown)?)),
            EntityKind::Mention => tr("lng_context_copy_mention", "Копировать имя пользователя"),
            EntityKind::Hashtag | EntityKind::Cashtag => {
                tr("lng_context_copy_hashtag", "Копировать хештег")
            }
            EntityKind::Email => tr(
                "lng_context_copy_email",
                "Копировать адрес электронной почты",
            ),
            EntityKind::Phone => tr("lng_profile_copy_phone", "Копировать телефон"),
            _ => return None,
        };
        Some(Self {
            label,
            value: shown.to_owned(),
        })
    }
}

// cursor_from_pos chooses a caret *between* characters. It includes blank
// space before a wrapped line and misses the right half of the last letter.
// Use the same UTF-16 positions as the spoiler and custom emoji painters.
pub(in crate::ui) fn offset_at(galley: &Galley, p: Vec2) -> Option<usize> {
    let mut offset = 0;
    for row in &galley.rows {
        let hit = p.y >= row.pos.y && p.y < row.pos.y + row.size.y;
        let x = p.x - row.pos.x;
        for glyph in &row.glyphs {
            if hit && x >= glyph.pos.x && x < glyph.max_x() {
                return Some(offset);
            }
            offset += glyph.chr.len_utf16();
        }
        // Several columns can occupy the same vertical interval.
        offset += usize::from(row.ends_with_newline);
    }
    None
}

pub(in crate::ui) fn hovered<'a>(
    r: &Response,
    galley: &Galley,
    text: &'a TextWithEntities,
    revealed: bool,
) -> Option<&'a Entity> {
    let p = r.hover_pos()?;
    if !r.interact_rect.contains(p) {
        return None;
    }
    let offset = offset_at(galley, p - r.rect.min)?;
    text.entities.iter().find(|e| {
        e.kind.is_link() && e.range.contains(offset) && (revealed || !inside_spoiler(text, e.range))
    })
}

pub(in crate::ui) fn underline(
    ui: &egui::Ui,
    r: &Response,
    galley: &Galley,
    range: Utf16Range,
    ink: Color32,
) {
    let mut offset = 0;
    let stroke = Stroke::new(1. / ui.ctx().pixels_per_point(), ink);
    for row in &galley.rows {
        let base = r.rect.min + row.pos.to_vec2();
        let mut from = None;
        let mut to = 0.;
        for glyph in &row.glyphs {
            if row.size.y > 0. && range.contains(offset) {
                from.get_or_insert(base + Vec2::new(glyph.pos.x, glyph.pos.y + 1.5));
                to = base.x + glyph.max_x();
            }
            offset += glyph.chr.len_utf16();
        }
        if let Some(p) = from {
            ui.painter().hline(p.x..=to, p.y, stroke);
        }
        offset += usize::from(row.ends_with_newline);
    }
}

type Key = (i64, i64, i32);

#[derive(Clone)]
struct Hit {
    pass: u64,
    key: Key,
    pos: Pos2,
    target: CopyLink,
}

fn id(ctx: &Context) -> Id {
    Id::unique(("text-context-hit", ctx.viewport_id()))
}

pub(super) fn capture(key: Key, r: &Response, text: &TextWithEntities, entity: &Entity) {
    if !r.container_secondary_clicked() {
        return;
    }
    if let (Some(target), Some(pos)) = (CopyLink::for_entity(text, entity), r.hover_pos()) {
        let hit = Hit {
            pass: r.ctx.cumulative_pass_nr(),
            key,
            pos,
            target,
        };
        let id = id(&r.ctx);
        r.ctx.data_mut(|d| d.insert_temp(id, hit));
    }
}

pub(in crate::ui) fn target(ctx: &Context, key: Key, pos: Pos2) -> Option<CopyLink> {
    let id = id(ctx);
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<Hit>(id))
        .filter(|hit| hit.pass == pass && hit.key == key && hit.pos == pos)
        .map(|hit| hit.target)
}

#[cfg(test)]
mod tests;

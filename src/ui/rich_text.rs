use crate::ui::theme::color as palette_color;
pub(super) mod folder;
pub(super) mod blocks;
pub(super) mod advances;
pub(super) mod context;
pub(super) mod tables;
use std::{collections::BTreeSet, sync::Arc};

use eframe::egui::{
    self, Color32, FontFamily, FontId, Galley, Label, Rect, Response, Stroke, TextFormat, Vec2,
    text::{LayoutJob, LayoutSection},
};

use crate::{
    telegram::directory::{Destination, PeerTarget},
    text::{
        entities::{Entity, EntityKind, TextWithEntities},
        offsets::{Utf16Map, Utf16Range},
    },
    ui::theme::{self, semibold},
};
use super::emoji_panel::{emoji, sticker_selector::Library};

#[derive(Debug, Eq, PartialEq)]
pub(super) enum TextLink {
    Conference(String),
    StickerSet(String),
    Invoice(String),
    Protocol(String),
    AyuSettings(Option<String>),
    External(String),
    HiddenUrl(String),
    Peer(PeerTarget, Destination),
}

impl TextLink {
    pub(super) fn open(self, app: &mut crate::app::RAyugramApp) -> bool {
        match self {
            Self::StickerSet(name)=>{
                super::emoji_panel::packs::open(app,crate::telegram::stickers::packs::Reference::Name(name),app.selected_chat);
                true
            }
            Self::Conference(slug) => {super::call_log::resolve_slug(app,slug);true}
            Self::Protocol(raw) => {super::open_protocol(app,&raw);true}
            Self::Invoice(slug) => {
                super::settings_store::open_invoice(app, crate::telegram::store_settings::bot_payments::Source::Slug(slug));
                true
            }
            Self::AyuSettings(key) => {
                super::settings_search::open_link(app, key.as_deref());
                true
            }
            Self::HiddenUrl(url) => {
                if app.ayu.disable_open_link_warning {
                    app.context.open_url(egui::OpenUrl::new_tab(url));
                } else {
                    app.extras.confirm_url = Some(url);
                }
                false
            }
            Self::External(url) => {
                app.context.open_url(egui::OpenUrl::new_tab(url));
                false
            }
            Self::Peer(target, destination) => {
                app.open_peer_link(target, destination);
                true
            }
        }
    }
}

/// Colour set of a text palette (`TextPalette` in `lib_ui/ui/basic.style:9-21`,
/// instantiated for messages in `SourceFiles/ui/chat/chat.style:115-146`,
/// values from `.upstream/themes/night/colors.tdesktop-theme`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextColors {
    /// `historyTextInFg` / `historyTextOutFg`.
    pub text: Color32,
    /// `historyLinkInFg` / `historyLinkOutFg`.
    pub link: Color32,
    /// `msgInMonoFg` / `msgOutMonoFg`.
    pub mono: Color32,
    /// `msgInDateFg` / `msgOutDateFg`, also the spoiler cover.
    pub spoiler: Color32,
    /// `msgInReplyBarColor` / `msgOutReplyBarColor`, also the quote outline.
    pub quote: Color32,
}

impl TextColors {
    /// Inbox message palette (`inTextPalette`).
    pub fn incoming() -> Self {
        Self {
            text: theme::color("historyTextInFg"),
            link: theme::color("historyLinkInFg"),
            mono: theme::color("msgInMonoFg"),
            spoiler: theme::color("msgInDateFg"),
            quote: theme::color("msgInReplyBarColor"),
        }
    }

    /// Outbox message palette (`outTextPalette`).
    pub fn outgoing() -> Self {
        Self {
            text: theme::color("historyTextOutFg"),
            link: theme::color("historyLinkOutFg"),
            mono: theme::color("msgOutMonoFg"),
            spoiler: theme::color("msgOutDateFg"),
            quote: theme::color("msgOutReplyBarColor"),
        }
    }

    /// Palette for callers that only know the base text colour.
    pub fn from_text(text: Color32) -> Self {
        Self {
            text,
            link: palette_color("windowActiveTextFg"),
            mono: text,
            spoiler: palette_color("windowSubTextFg"),
            quote: palette_color("windowActiveTextFg"),
        }
    }

    /// Inline `Code` and `Pre`: `kDefaultBgOpacity` 0.12 of the mono colour for
    /// quotes and `rgba(0, 0, 0, 192)` for pre blocks in dark themes
    /// (`chat_style.cpp:807-815`, `chat_style.h:47`).
    fn quote_bg(&self) -> Color32 {
        Color32::from_rgba_premultiplied(
            (self.quote.r() as u16 * 31 / 255) as u8,
            (self.quote.g() as u16 * 31 / 255) as u8,
            (self.quote.b() as u16 * 31 / 255) as u8,
            31,
        )
    }
}

const PRE_BG: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 192);

pub fn galley(
    ui: &egui::Ui,
    text: &TextWithEntities,
    color: Color32,
    width: f32,
    reveal_spoilers: bool,
    font_size: f32,
) -> Arc<Galley> {
    galley_with_colors(
        ui,
        text,
        &TextColors::from_text(color),
        width,
        reveal_spoilers,
        font_size,
    )
}

/// Same as [`galley`] with an explicit upstream text palette so that inbox and
/// outbox links / monospace / spoilers / quotes use their real colours.
pub fn galley_with_colors(
    ui: &egui::Ui,
    text: &TextWithEntities,
    colors: &TextColors,
    width: f32,
    reveal_spoilers: bool,
    font_size: f32,
) -> Arc<Galley> {
    let sections = sections_for(text, colors, reveal_spoilers, font_size, |_| false);
    ui.painter()
        .layout_job(job_with_colors(text, colors, sections, width))
}

/// boxes.style / infoLabeledOneLine. Keep the same layout for links,
/// copying and painting when the description wraps in the third column.
pub(super) fn profile_bio(ui: &egui::Ui, text: &TextWithEntities, width: f32) -> Arc<Galley> {
    let colors = TextColors::from_text(theme::color("windowFg"));
    let mut sections = sections_for(text, &colors, false, 13., |_| false);
    for section in &mut sections {
        section.format.line_height = Some(19.);
    }
    ui.painter().layout_job(job_with_colors(text, &colors, sections, width))
}

/// Moderation actions are typeset entirely in Open Sans Italic, including
/// embedded user links. Use the actual face so measurements match the glyphs.
pub(super) fn log_galley(ui: &egui::Ui, text: &TextWithEntities, width: f32, revealed: bool) -> Arc<Galley> {
    let colors = TextColors::incoming();
    let mut sections = sections_for(text, &colors, revealed, 13., |_| false);
    for section in &mut sections {
        let format = &mut section.format;
        if format.italics && format.font_id.family != FontFamily::Monospace {
            let bold = matches!(format.font_id.family, FontFamily::Name(_));
            format.font_id.family = FontFamily::Name(if bold { "OpenSansSemiboldItalic" } else { "OpenSansItalic" }.into());
            format.italics = false;
        }
    }
    advances::layout(ui, job_with_colors(text, &colors, sections, width))
}

pub(super) fn preview_galley(
    ui: &egui::Ui,
    text: &TextWithEntities,
    ink: Color32,
    width: f32,
) -> Arc<Galley> {
    let colors = TextColors::from_text(ink);
    let mut sections = sections_for(text, &colors, false, 13., |_| false);
    for section in &mut sections {
        if section.format.color != Color32::TRANSPARENT {
            section.format.color = ink;
            section.format.background = Color32::TRANSPARENT;
        }
    }
    // Replace paragraph breaks within the preview while keeping UTF-8 and UTF-16
    // offsets unchanged for formatting and concealed spoilers.
    let mut job = job_with_colors(text, &colors, sections, width.max(0.));
    job.text = job.text.replace(['\r', '\n', '\t'], " ");
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    ui.painter().layout_job(job)
}

#[cfg(test)]
#[test]
fn message_preview_elides_paragraphs_into_a_single_row() {
    let context = egui::Context::default();
    let text = TextWithEntities::plain("Заголовок\r\nОписание превью\nЕщё один абзац");
    let mut output = context.run_ui(egui::RawInput::default(), |ui| {
        let galley = preview_galley(ui, &text, Color32::WHITE, 165.);
        assert_eq!(galley.rows.len(), 1);
        assert!(galley.elided);
        assert!(galley.size().x <= 166.);
        assert!(galley.size().y < 30.);
    });
    output.textures_delta.clear();
}

/// Section formats of one message text (fonts, colours, quote/pre backgrounds).
fn sections_for(
    text: &TextWithEntities,
    colors: &TextColors,
    reveal_spoilers: bool,
    font_size: f32,
    loaded_emoji: impl Fn(i64) -> bool,
) -> Vec<LayoutSection> {
    sections_with_boundaries(text, colors, reveal_spoilers, font_size, loaded_emoji, [])
}

/// Dialog search adds color spans and a quote slot which can intersect
/// existing formatting. Keep a single layout for all of those runs.
pub(super) fn sections_with_boundaries(
    text: &TextWithEntities,
    colors: &TextColors,
    reveal_spoilers: bool,
    font_size: f32,
    loaded_emoji: impl Fn(i64) -> bool,
    extra: impl IntoIterator<Item = usize>,
) -> Vec<LayoutSection> {
    let map = Utf16Map::new(&text.text);
    let entities = text
        .entities
        .iter()
        .filter_map(|entity| {
            let bytes = map.range_to_utf8(entity.range).ok()?;
            Some((entity, bytes))
        })
        .collect::<Vec<_>>();
    let mut boundaries = BTreeSet::from([0, text.text.len()]);
    boundaries.extend(extra.into_iter().filter(|&at| text.text.is_char_boundary(at)));
    // TextBlockType::Emoji advances by st::emojiSize + padding regardless
    // of heading font. Give the whole Unicode cluster one normal-sized run.
    let mut heading_icons = BTreeSet::new();
    for (entity, range) in &entities {
        boundaries.extend([range.start, range.end]);
        if matches!(entity.kind, EntityKind::Heading(_)) {
            let mut at = range.start;
            while at < range.end {
                let tail = &text.text[at..range.end];
                if let Some(icon) = emoji::find(tail).filter(|e| e.byte_len != 0) {
                    let next = at + usize::from(icon.byte_len);
                    heading_icons.insert(at);
                    boundaries.extend([at, next]);
                    at = next;
                } else {
                    at += tail.chars().next().unwrap().len_utf8();
                }
            }
        }
    }
    let boundaries = boundaries.into_iter().collect::<Vec<_>>();
    boundaries
        .windows(2)
        .filter_map(|range| {
            let [start, end] = *range else {
                return None;
            };
            if start == end {
                return None;
            }
            let mut format = TextFormat {
                font_id: FontId::proportional(font_size),
                color: colors.text,
                ..Default::default()
            };
            let mut bold = false;
            let mut heading = None;
            let mut monospace = false;
            let mut spoiler = false;
            let mut replace_emoji = false;
            for (entity, entity_range) in &entities {
                if entity_range.start > start || entity_range.end < end {
                    continue;
                }
                match &entity.kind {
                    EntityKind::Bold => bold = true,
                    EntityKind::Heading(level) => heading = Some(*level),
                    EntityKind::Italic => format.italics = true,
                    // Inline `Code` is only monospace + `monoFg`; the background
                    // belongs to `Pre` (`chat_style.cpp:807-815`).
                    EntityKind::Code => monospace = true,
                    EntityKind::Pre { .. } => {
                        monospace = true;
                        format.background = PRE_BG;
                    }
                    EntityKind::Blockquote { .. } => format.background = colors.quote_bg(),
                    EntityKind::Underline => {
                        format.underline = Stroke::new(1.0, colors.text);
                    }
                    EntityKind::Strike => {
                        format.strikethrough = Stroke::new(1.0, colors.text);
                    }
                    EntityKind::Spoiler => spoiler = true,
                    EntityKind::CustomEmoji { document_id }
                        if loaded_emoji(*document_id)
                            && (reveal_spoilers || !inside_spoiler(text, entity.range)) =>
                    {
                        replace_emoji = true;
                    }
                    // Mentions, hashtags, cashtags, URLs, e-mails and text
                    // links all use `linkFg` and are not underlined at rest
                    // (`linkUnderline: kLinkUnderlineActive`,
                    // `basic.style:86`).
                    EntityKind::FormattedDate { .. } => format.color = colors.link,
                    kind if kind.is_link() => format.color = colors.link,
                    _ => {}
                }
            }
            if monospace {
                format.font_id = FontId::new(font_size, FontFamily::Monospace);
                format.color = colors.mono;
            } else if let Some(level) = heading {
                // iv/iv.style, messageMarkdownHeading1Style through Heading6Style.
                let (size, height) = [(19.,27.),(18.,26.),(17.,24.),(16.,23.),(15.,22.),(14.,21.)][level.clamp(1,6) as usize-1];
                format.font_id = if heading_icons.contains(&start) {
                    FontId::proportional(font_size)
                } else { semibold(size * font_size / 13.) };
                format.line_height = Some(height * font_size / 13.);
            } else if bold {
                format.font_id = semibold(font_size);
            }
            if replace_emoji {
                // Message markdown uses the same inline icon box in a heading
                // and the body, while the heading retains its own line height.
                if heading.is_some() {
                    format.font_id = FontId::proportional(font_size);
                }
                // Keep the source glyph's advance and the original text for selection.
                format.color = Color32::TRANSPARENT;
            }
            if spoiler && reveal_spoilers && colors.mono == colors.text {
                format.background = colors.spoiler.gamma_multiply(0.32);
            }
            if spoiler && !reveal_spoilers {
                // The mask is painted separately over the laid-out glyph
                // ranges, so neither the text nor emoji leak between dots.
                format.background = Color32::TRANSPARENT;
                format.color = Color32::TRANSPARENT;
                format.underline = Stroke::NONE;
                format.strikethrough = Stroke::NONE;
            }
            Some(LayoutSection {
                leading_space: 0.0,
                byte_range: start.into()..end.into(),
                format,
            })
        })
        .collect()
}

/// Builds the plain (no emoji) layout job, keeping the section work shared by
/// [`galley_with_colors`] and [`galley_with_emoji`].
fn job_with_colors(
    text: &TextWithEntities,
    _colors: &TextColors,
    sections: Vec<LayoutSection>,
    width: f32,
) -> LayoutJob {
    LayoutJob {
        text: text.text.clone(),
        sections,
        wrap: egui::text::TextWrapping {
            max_width: width,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// history_view_message.cpp Message::richPageRect, chat.style mediaInBubbleSkip.
pub(super) const ARTICLE_TOP_SKIP: f32 = 5.;

/// iv.style messageMarkdownBlockSkips.paragraph. Only hard breaks separate
/// blocks. Moving placed rows also keeps link, spoiler and emoji hits aligned.
pub(super) fn space_markdown_blocks(layout: &mut Arc<Galley>, font_size: f32) {
    let layout = Arc::make_mut(layout);
    let mut shift = ARTICLE_TOP_SKIP;
    for row in &mut layout.rows {
        row.pos.y += shift;
        if row.ends_with_newline {
            shift += (4. * font_size / 13.).round();
        }
    }
    layout.rect.max.y += shift;
    layout.mesh_bounds.min.y += ARTICLE_TOP_SKIP;
    layout.mesh_bounds.max.y += shift;
}

#[test]
fn rich_page_keeps_wrapped_lines_together_and_clears_the_heading() {
    let context = egui::Context::default();
    let mut output = context.run_ui(egui::RawInput::default(), |ui| {
        let original = ui.painter().layout(
            "A long heading that wraps\nBody".into(), FontId::proportional(13.), Color32::WHITE, 70.,
        );
        assert!(original.rows.len() >= 3);
        let mut article = original.clone();
        space_markdown_blocks(&mut article, 13.);
        let last = article.rows.len() - 1;
        for (i, row) in article.rows.iter().enumerate() {
            let expected = if i == last { 9. } else { 5. };
            assert_eq!(row.pos.y, original.rows[i].pos.y + expected);
        }
        assert_eq!(article.size().y, original.size().y + 9.);
    });
    output.textures_delta.clear();
}

pub(super) fn galley_with_emoji(
    ui: &egui::Ui,
    text: &TextWithEntities,
    colors: &TextColors,
    width: f32,
    reveal_spoilers: bool,
    font_size: f32,
    library: &Library,
) -> Arc<Galley> {
    let sections = sections_for(text, colors, reveal_spoilers, font_size, |id| library.has_preview(id));
    ui.painter().layout_job(job_with_colors(text, colors, sections, width))
}

pub(super) fn show(
    ui: &mut egui::Ui,
    id: egui::Id,
    text: &TextWithEntities,
    galley: Arc<Galley>,
    reveal_spoilers: &mut bool,
    selectable: bool,
) -> Option<TextLink> {
    show_label(ui, id, text, galley, reveal_spoilers, selectable).1
}

pub(super) fn show_label(
    ui: &mut egui::Ui,
    id: egui::Id,
    text: &TextWithEntities,
    galley: Arc<Galley>,
    reveal_spoilers: &mut bool,
    selectable: bool,
) -> (Response, Option<TextLink>) {
    let response = if !*reveal_spoilers && hidden_spoilers(text) {
        let (rect, response) = ui.allocate_exact_size(galley.size(), egui::Sense::click());
        ui.painter().galley(rect.min, galley.clone(), Color32::WHITE);
        response
    } else {
        let label = Label::new(galley.clone()).selectable(selectable);
        ui.add(if selectable { label } else { label.sense(egui::Sense::click()) })
    };
    label_action(ui,id,text,galley,reveal_spoilers,response,palette_color("windowSubTextFg"))
}

pub(super) fn label_action(ui:&mut egui::Ui,id:egui::Id,text:&TextWithEntities,galley:Arc<Galley>,
    reveal_spoilers:&mut bool,response:Response,ink:Color32)->(Response,Option<TextLink>){
    if hidden_spoilers(text) {
        let opacity = super::spoiler::opacity(ui.ctx(),id,*reveal_spoilers);
        if opacity > 0. && super::spoiler::cover(
            ui.painter(), response.rect.min, &galley, text, ink.gamma_multiply(opacity), response.hover_pos(),
        ) && !*reveal_spoilers {
            // HistoryView::InitElementTextPart only accepts a left-click.
            // In particular, a URL under the spoiler is not the first target.
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() {
                *reveal_spoilers = true;
                super::spoiler::reveal(ui.ctx(),id);
            }
            return (response,None);
        }
    }
    let Some(entity) = context::hovered(&response, &galley, text, *reveal_spoilers) else {
        return (response,None);
    };
    let link = link(&Utf16Map::new(&text.text), entity);
    if link.is_some() {
        response.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    if !response.clicked() && !response.middle_clicked() {
        return (response, None);
    }
    (response, link)
}

pub(super) fn show_with_emoji(
    ui: &mut egui::Ui,
    message_key: (i64, i64, i32),
    id: egui::Id,
    text: &TextWithEntities,
    layout: blocks::MessageText,
    reveal_spoilers: &mut bool,
    colors: &TextColors,
    selectable: bool,
    outgoing: bool,
    library: &Library,
    mut visible: impl FnMut(i64),
) -> Option<TextLink> {
    let revealed = *reveal_spoilers;
    let galley = layout.galley;
    let allow_selection = selectable && (revealed || !hidden_spoilers(text));
    let sense=if allow_selection{egui::Sense::click_and_drag()}else{egui::Sense::click()};
    let (rect,response)=ui.allocate_exact_size(galley.size(),sense);
    if !ui.is_rect_visible(rect){return None;}
    let mut toggle=None;
    for quote in &layout.quotes {
        if quote.paint(ui,&response,colors,allow_selection && !super::chats::quote::previewing(ui)) {toggle=Some(quote);}
    }
    let mut painted=galley.clone();
    let clip=ui.clip_rect();
    if layout.tables.iter().any(|t|t.overflow()>0.){
        ui.set_clip_rect(clip.intersect(Rect::from_min_max(egui::pos2(rect.left(),clip.top()),egui::pos2(rect.right(),clip.bottom()))));
    }
    let selected=if allow_selection && !super::chats::quote::preview_cursor(ui,&response,&mut painted,outgoing){
        super::fragment::show(ui,message_key,&response,&mut painted,text,outgoing,&layout.tables)
    }else{None};
    for table in &layout.tables{table.paint(ui,rect.min,outgoing);}
    ui.painter().galley(rect.min,painted,colors.text);
    if let Some(entity) = context::hovered(&response, &galley, text, revealed) {
        context::underline(ui, &response, &galley, entity.range, colors.link);
        if selectable {
            context::capture(message_key, &response, text, entity);
        }
    }
    let (response,link)=label_action(ui,id,text,galley.clone(),reveal_spoilers,response,colors.spoiler);
    if link.is_none() && revealed==*reveal_spoilers && let Some(block)=toggle{
        block.activate(ui,text,message_key.0);
    }
    let animate = super::power::effective(ui.ctx()).emoji_chat;
    for (document, rect) in inline_emoji_rects(text, &galley, revealed) {
        let rect = rect.translate(response.rect.min.to_vec2());
        if ui.is_rect_visible(rect) {
            visible(document);
            library.paint_inline_preview(ui, document, rect, animate, colors.text);
        }
    }
    if let Some(selection) = selected.as_ref() {
        for table in &layout.tables {
            table.paint_selection(ui, rect.min, selection);
        }
    }
    ui.set_clip_rect(clip);
    link
}

fn inside_spoiler(text: &TextWithEntities, range: Utf16Range) -> bool {
    text.entities.iter().any(|entity| {
        matches!(entity.kind, EntityKind::Spoiler) && entity.range.intersection(range).is_some()
    })
}

pub(super) fn inline_emoji_rects(text: &TextWithEntities, galley: &Galley, revealed: bool) -> Vec<(i64, Rect)> {
    let mut spans = text.entities.iter().filter_map(|entity| match entity.kind {
        EntityKind::CustomEmoji { document_id }
            if document_id != 0 && !entity.range.is_empty()
                && (revealed || !inside_spoiler(text, entity.range)) =>
        {
            Some((entity.range, document_id))
        }
        _ => None,
    }).collect::<Vec<_>>();
    if spans.is_empty() {
        return Vec::new();
    }
    let map = Utf16Map::new(&text.text);
    spans.retain(|(range, _)| map.range_to_utf8(*range).is_ok());
    spans.sort_unstable_by_key(|(range, _)| range.offset);
    spans.dedup_by_key(|(range, _)| range.offset);
    let mut spans = spans.into_iter().peekable();
    // A heading can precede normal paragraphs in a single rich message.
    let mut section = galley.job.sections.iter().peekable();
    let mut byte = 0usize;
    let mut offset = 0;
    let mut icons = Vec::new();
    for row in &galley.rows {
        for glyph in &row.glyphs {
            while spans.peek().is_some_and(|(range, _)| range.offset < offset) {
                spans.next();
            }
            let Some((range, document)) = spans.peek().copied() else {
                return icons;
            };
            if range.offset == offset && row.size.y>0. {
                while section.peek().is_some_and(|s| s.byte_range.end <= byte.into()) {
                    section.next();
                }
                let scale = section.peek().map_or(1., |s| s.format.font_id.size / 13.);
                let side = (emoji::EMOJI_SIZE * scale * 1.12).round();
                let center = if glyph.is_color && !glyph.uv_rect.is_nothing() {
                    glyph.pos + glyph.uv_rect.offset + glyph.uv_rect.size * 0.5
                } else {
                    glyph.pos + Vec2::new(glyph.advance_width * 0.5, -5.0 * scale)
                };
                icons.push((document, Rect::from_center_size(
                    center + row.pos.to_vec2(), Vec2::splat(side),
                )));
                spans.next();
            }
            offset += glyph.chr.len_utf16();
            byte += glyph.chr.len_utf8();
        }
        byte += usize::from(row.ends_with_newline);
        offset += usize::from(row.ends_with_newline);
    }
    icons
}

pub(super) fn entity_at(response: &Response, galley: &Galley, entity: &Entity, map: &Utf16Map<'_>) -> bool {
    let Some(p) = response.hover_pos().filter(|p| response.interact_rect.contains(*p)) else {
        return false;
    };
    context::offset_at(galley,p-response.rect.min).is_some_and(|offset| entity.range.contains(offset))
        && map.range_to_utf8(entity.range).is_ok()
}

pub(super) fn link(map: &Utf16Map<'_>, entity: &Entity) -> Option<TextLink> {
    use crate::ayu::links::valid_public_username;
    let text = map.slice(entity.range).ok()?;
    let candidate = match &entity.kind {
        EntityKind::TextUrl { url } => url.clone(),
        EntityKind::Url if has_explicit_scheme(text) => text.to_owned(),
        EntityKind::Url => format!("https://{text}"),
        EntityKind::Email => format!("mailto:{text}"),
        EntityKind::Mention => {
            let username = text.strip_prefix('@')?;
            return valid_public_username(username).then(|| {
                TextLink::Peer(PeerTarget::Username(username.to_owned()), Destination::Mention)
            });
        }
        EntityKind::MentionName(mention) if mention.user_id > 0 => {
            let target = PeerTarget::User { id: mention.user_id, access_hash: mention.access_hash };
            return Some(TextLink::Peer(target, Destination::Profile));
        }
        _ => return None,
    };
    if let Some(link)=internal(&candidate){return Some(link)}
    if super::protocol::handles(&candidate){return Some(TextLink::Protocol(candidate))}
    if !safe_external_url(&candidate) { return None; }
    let hidden = matches!(entity.kind, EntityKind::TextUrl { .. }) && text != candidate
        && reqwest::Url::parse(&candidate).is_ok_and(|url| matches!(url.scheme(),"http"|"https"));
    Some(if hidden { TextLink::HiddenUrl(candidate) } else { TextLink::External(candidate) })
}

pub(super) fn internal(candidate:&str)->Option<TextLink>{
    use crate::ayu::links::{AyuLink, parse_ayu_link, parse_private_post_url, parse_public_peer_url};
    if let Some(name)=crate::ayu::links::sticker_set(candidate){
        return Some(TextLink::StickerSet(name));
    }
    if let Some(slug)=crate::ayu::links::conference_slug(candidate) {
        return Some(TextLink::Conference(slug));
    }
    if let Some(slug) = crate::telegram::store_settings::bot_payments::link(candidate) {
        return Some(TextLink::Invoice(slug));
    }
    if let Some(key) = super::settings_search::telegram_target(candidate) {
        return Some(TextLink::AyuSettings(Some(key.into())));
    }
    match parse_ayu_link(candidate) {
        Some(AyuLink::User { id }) => return Some(TextLink::Peer(PeerTarget::Id(id), Destination::Profile)),
        Some(AyuLink::Settings { setting }) => return Some(TextLink::AyuSettings(setting)),
        _ => {}
    }
    let message_destination = |message, topic| match topic {
        Some(topic) => Destination::TopicMessage { topic, message },
        None => Destination::Message(message),
    };
    if let Some((id, message, topic)) = parse_private_post_url(candidate) {
        return Some(TextLink::Peer(PeerTarget::Id(id), message_destination(message, topic)));
    }
    if let Some((username, post, topic, profile)) = parse_public_peer_url(candidate) {
        let destination = if profile {
            Destination::Profile
        } else {
            post.map_or(Destination::Chat, |message| message_destination(message, topic))
        };
        return Some(TextLink::Peer(PeerTarget::Username(username), destination));
    }
    None
}

fn has_explicit_scheme(text: &str) -> bool {
    text.split_once(':').is_some_and(|(scheme, _)| {
        !scheme.is_empty() && scheme.bytes().all(|byte| byte.is_ascii_alphabetic())
    })
}

pub(super) fn safe_external_url(candidate: &str) -> bool {
    if candidate.is_empty()
        || candidate.contains('\\')
        || candidate
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return false;
    }
    let Some((scheme, remainder)) = candidate.split_once(':') else {
        return false;
    };
    if !scheme
        .bytes()
        .next()
        .is_some_and(|byte| byte.is_ascii_alphabetic())
        || !scheme
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
    {
        return false;
    }
    if scheme.eq_ignore_ascii_case("mailto") {
        return valid_email_address(remainder);
    }
    if !["https", "http", "ftp", "itmss", "tg"]
        .iter()
        .any(|allowed| scheme.eq_ignore_ascii_case(allowed))
    {
        return false;
    }
    let Some(remainder) = remainder.strip_prefix("//") else {
        return false;
    };
    let authority = remainder.split(['/', '?', '#']).next().unwrap_or_default();
    valid_authority(authority)
}

#[cfg(test)]
#[test]
fn telegram_author_links_keep_their_destination_inside_the_client() {
    use crate::text::{entities::MentionData, offsets::utf16_len};

    let target = |text: &str, kind| {
        let entity = Entity::new(kind, Utf16Range::new(0, utf16_len(text)));
        link(&Utf16Map::new(text), &entity)
    };
    assert_eq!(
        target("@example_name", EntityKind::Mention),
        Some(TextLink::Peer(PeerTarget::Username("example_name".into()), Destination::Mention)),
    );
    assert_eq!(
        target("Автор", EntityKind::MentionName(MentionData {
            self_id: 1, user_id: 42, access_hash: 99,
        })),
        Some(TextLink::Peer(PeerTarget::User { id: 42, access_hash: 99 }, Destination::Profile)),
    );
    assert_eq!(
        target("https://t.me/example_name?profile", EntityKind::Url),
        Some(TextLink::Peer(PeerTarget::Username("example_name".into()), Destination::Profile)),
    );
    assert_eq!(
        target("https://t.me/example_name/19", EntityKind::Url),
        Some(TextLink::Peer(PeerTarget::Username("example_name".into()), Destination::Message(19))),
    );
    assert_eq!(
        target("https://t.me/example_name/12/19", EntityKind::Url),
        Some(TextLink::Peer(PeerTarget::Username("example_name".into()), Destination::TopicMessage { topic: 12, message: 19 })),
    );
    for url in ["https://t.me/c/1234567890/12/19", "tg://privatepost?channel=1234567890&topic=12&post=19"] {
        assert_eq!(
            target(url, EntityKind::Url),
            Some(TextLink::Peer(PeerTarget::Id(-1001234567890), Destination::TopicMessage { topic: 12, message: 19 })),
        );
    }
    for url in ["https://example.org/t.me", "https://t.me.evil.example/example_name",
        "https://t.me/example_name?start=token"]
    {
        assert_eq!(target(url, EntityKind::Url), Some(TextLink::External(url.into())));
    }
}

fn valid_authority(authority: &str) -> bool {
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host_port)| host_port);
    if let Some(bracketed) = host_port.strip_prefix('[') {
        let Some((host, port)) = bracketed.split_once(']') else {
            return false;
        };
        return !host.is_empty()
            && host.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'.' | b'%' | b'-' | b'_')
            })
            && valid_port(port);
    }
    let Some((host, port)) = host_port.split_once(':') else {
        return valid_host(host_port);
    };
    valid_host(host) && !port.is_empty() && port.parse::<u16>().is_ok()
}

fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.chars().any(char::is_alphanumeric)
        && host
            .chars()
            .all(|ch| ch.is_alphanumeric() || matches!(ch, '.' | '-' | '_'))
}

fn valid_port(port: &str) -> bool {
    port.is_empty()
        || port
            .strip_prefix(':')
            .is_some_and(|port| port.parse::<u16>().is_ok())
}

fn valid_email_address(address: &str) -> bool {
    let Some((local, domain)) = address.split_once('@') else {
        return false;
    };
    !local.is_empty() && !local.contains([':', '/', '?', '#', '@']) && valid_host(domain)
}

pub fn hidden_spoilers(text: &TextWithEntities) -> bool {
    text.entities
        .iter()
        .any(|entity| matches!(entity.kind, EntityKind::Spoiler))
}

pub fn reaction_label(reaction: &crate::reactions::model::ReactionId) -> String {
    use crate::reactions::model::ReactionId;
    match reaction {
        ReactionId::Emoji(value) => value.clone(),
        ReactionId::CustomEmoji(_) | ReactionId::Paid => "⭐".into(),
    }
}

#[cfg(test)]
#[test]
fn spoiler_hides_emoji_bitmap_until_revealed() {
    use crate::text::offsets::Utf16Range;
    let ctx = egui::Context::default();
    crate::ui::theme::install_theme(&ctx);
    let message = TextWithEntities {
        text: "🏳️‍🌈".to_string(),
        entities: vec![Entity::new(EntityKind::Spoiler, Utf16Range::new(0, 6))],
    };
    for reveal in [false, true] {
        let mut frame = ctx.run_ui(Default::default(), |ui| {
            let galley =
                galley_with_colors(ui, &message, &TextColors::incoming(), 100.0, reveal, 13.0);
            let row = &galley.rows[0].row;
            assert!(row.glyphs[0].is_color);
            let vertices = &row.visuals.mesh.vertices[row.visuals.glyph_vertex_range.clone()];
            assert!(
                vertices
                    .iter()
                    .all(|vertex| (vertex.color.a() != 0) == reveal)
            );
        });
        frame.textures_delta.clear();
    }
}

#[cfg(test)]
#[test]
fn inline_custom_emoji_uses_utf16_slots_without_changing_the_text_layout() {
    let ctx = egui::Context::default();
    crate::ui::theme::install_theme(&ctx);
    let message = TextWithEntities {
        text: "😀 First\n🔴 🏳️‍🌈".into(),
        entities: vec![
            Entity::new(EntityKind::CustomEmoji { document_id: 41 }, Utf16Range::new(9, 2)),
            Entity::new(EntityKind::CustomEmoji { document_id: 42 }, Utf16Range::new(12, 6)),
            Entity::new(EntityKind::Spoiler, Utf16Range::new(12, 6)),
        ],
    };
    let mut output = ctx.run_ui(Default::default(), |ui| {
        let colors = TextColors::incoming();
        let fallback = galley_with_colors(ui, &message, &colors, 250.0, false, 13.0);
        let sections = sections_for(&message, &colors, false, 13.0, |id| id == 41);
        let prepared = ui.painter().layout_job(job_with_colors(&message, &colors, sections, 250.0));
        assert_eq!(prepared.text(), message.text);
        assert_eq!(prepared.size(), fallback.size());
        let visible = inline_emoji_rects(&message, &prepared, false);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].0, 41);
        assert!(visible[0].1.center().y > prepared.rows[0].max_y());
        let glyph = &prepared.rows[1].glyphs[0];
        let vertex = &prepared.rows[1].visuals.mesh.vertices[glyph.first_vertex as usize];
        assert_eq!(vertex.color, Color32::TRANSPARENT);
        let revealed = inline_emoji_rects(&message, &prepared, true);
        assert_eq!(revealed.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [41, 42]);
        assert!(revealed[1].1.left() > revealed[0].1.left());
    });
    output.textures_delta.clear();
}

#[cfg(test)]
#[test]
fn markdown_heading_keeps_body_emoji_advance_and_heading_height() {
    let ctx = egui::Context::default();
    crate::ui::theme::install_theme(&ctx);
    let mut output = ctx.run_ui(Default::default(), |ui| {
        for icon in ["🎨", "⚙️", "🏳️‍🌈"] {
            let label = format!("{icon} Заголовок");
            let base = TextWithEntities::plain(&label);
            let mut heading = TextWithEntities::plain(&label);
            heading.entities.push(Entity::new(EntityKind::Heading(2),
                Utf16Range::new(0, label.encode_utf16().count())));
            let layout = |s: &TextWithEntities| galley_with_colors(ui, s,
                &TextColors::incoming(), 408., false, 13.);
            let normal = layout(&base);
            let rich = layout(&heading);
            assert_eq!(rich.text(), label);
            assert_eq!(rich.rows[0].glyphs[0].advance_width, normal.rows[0].glyphs[0].advance_width);
            assert_eq!(rich.job.sections[0].format.line_height, Some(26.));
            assert_eq!(rich.job.sections.last().unwrap().format.font_id.size, 18.);
        }
    });
    output.textures_delta.clear();
}

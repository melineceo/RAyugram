//! lib_ui/ui/text/text.cpp: StringDirection, updateSkipBlock.
//! A service label is a single style run. Wrap the logical string first,
//! then reorder each visible line without changing the underlying entities.
use super::Galley;
use icu_properties::{CodePointMapData, props::BidiMirroringGlyph};
use unicode_bidi::{BidiClass, BidiInfo, bidi_class};
use unicode_segmentation::UnicodeSegmentation;

pub(super) struct Visual {
    pub text: String,
    pub offsets: Vec<usize>,
    pub last_rtl: bool,
}
fn strong_rtl(c: char) -> bool {
    c >= '\u{590}'
        && matches!(
            bidi_class(c),
            BidiClass::R | BidiClass::AL | BidiClass::RLE | BidiClass::RLO | BidiClass::RLI
        )
}

// HarfRust guesses the direction of each section from the first strong
// character. Keep the logical wrap and the final visual order independent
// of that guess and of the fallback font used for an individual name.
pub(super) fn isolate(job: &mut super::egui::text::LayoutJob, visual: bool) {
    if !job.text.chars().any(strong_rtl) {
        return;
    }
    let base = job.sections.pop().expect("one service format");
    let mut start = 0;
    let mut push = |s: usize, e: usize| {
        if s < e {
            let mut part = base.clone();
            part.byte_range = s.into()..e.into();
            job.sections.push(part);
        }
    };
    let joined = |s: &str| {
        s.chars()
            .next()
            .is_some_and(|c| bidi_class(c) == BidiClass::AL)
    };
    let mut words = Vec::new();
    let mut chars = job.text.grapheme_indices(true).peekable();
    while let Some((i, cluster)) = chars.next() {
        if cluster.chars().any(strong_rtl) {
            push(start, i);
            start = i + cluster.len();
            if visual && joined(cluster) {
                // Contextual forms need the complete word in logical order.
                // HarfRust then supplies the visual order within that run.
                while let Some((j, c)) = chars.next_if(|(_, c)| joined(c)) {
                    start = j + c.len();
                }
                if start > i + cluster.len() {
                    words.push(i..start);
                }
            }
            push(i, start);
        }
    }
    push(start, job.text.len());
    for word in words {
        let logical = job.text[word.clone()]
            .graphemes(true)
            .rev()
            .collect::<String>();
        job.text.replace_range(word, &logical);
    }
}

impl Visual {
    pub(super) fn glyph_offsets(self, g: &Galley) -> Vec<usize> {
        if self.text == g.text() {
            return self.offsets;
        }
        // A joined run can contain ligatures and epaint may append invisible
        // continuation glyphs. Never let those change the next link's offset.
        let mut source = self.text.chars().zip(self.offsets).peekable();
        let mut output = Vec::new();
        for row in &g.rows {
            for glyph in &row.glyphs {
                let mut offset = source.peek().map_or(0, |v| v.1);
                if glyph.advance_width > 0. || source.peek().is_some_and(|v| v.0 == glyph.chr) {
                    while let Some((c, at)) = source.next_if(|v| v.0 != '\n') {
                        offset = at;
                        if c == glyph.chr {
                            break;
                        }
                    }
                }
                output.push(offset);
            }
            if row.ends_with_newline {
                let at = source.find(|(c, _)| *c == '\n').map_or(0, |v| v.1);
                output.push(at);
            }
        }
        output
    }
}

pub(super) fn order(galley: &Galley) -> Option<Visual> {
    let text = galley.text();
    if !text.chars().any(strong_rtl) {
        return None;
    }

    let bidi = BidiInfo::new(text, None);
    let mirrors = CodePointMapData::<BidiMirroringGlyph>::new();
    let mut visual = Visual {
        text: String::with_capacity(text.len()),
        offsets: Vec::with_capacity(text.chars().count()),
        last_rtl: false,
    };
    let (mut start, mut utf16) = (0, 0);
    for (index, row) in galley.rows.iter().enumerate() {
        let length: usize = text
            .get(start..)?
            .chars()
            .take(row.glyphs.len())
            .map(char::len_utf8)
            .sum();
        let end = start + length;
        if index != 0 {
            // A soft break consumes a display index but no source character.
            visual.text.push('\n');
            visual.offsets.push(utf16);
        }
        visual.last_rtl = false;
        if start < end {
            let paragraph = bidi
                .paragraphs
                .get(bidi.paragraphs.partition_point(|p| p.range.end <= start))?;
            if end > paragraph.range.end {
                return None;
            }
            visual.last_rtl = paragraph.level.is_rtl();
            let levels = bidi.reordered_levels(paragraph, start..end);
            let mut clusters = Vec::new();
            let mut order = Vec::new();
            for (byte, cluster) in text[start..end].grapheme_indices(true) {
                order.push(levels[start + byte]);
                clusters.push((cluster, utf16));
                utf16 += cluster.encode_utf16().count();
            }
            for i in BidiInfo::reorder_visual(&order) {
                let (cluster, mut at) = clusters[i];
                for ch in cluster.chars() {
                    let shown = if order[i].is_rtl() {
                        mirrors.get(ch).mirroring_glyph.unwrap_or(ch)
                    } else {
                        ch
                    };
                    visual.text.push(shown);
                    visual.offsets.push(at);
                    at += ch.len_utf16();
                }
            }
        }
        if row.ends_with_newline {
            if text.as_bytes().get(end) != Some(&b'\n') {
                return None;
            }
            utf16 += 1;
        }
        start = end + usize::from(row.ends_with_newline);
    }
    (start == text.len()).then_some(visual)
}

//! lib_ui/text/text.cpp counts the padding before the *next* word. On
//! Windows the advances of Open Sans are rounded to device pixels. Keep
//! epaint's shaping and original text (including all Telegram entity offsets).
use super::*;

pub(in crate::ui) fn layout(ui: &egui::Ui, job: LayoutJob) -> Arc<Galley> {
    let base = ui.painter().layout_job(job);
    let width = base.job.wrap.max_width;
    let soft = base.rows.iter().rev().skip(1).any(|r| !r.ends_with_newline);
    if base.elided || !soft && base.rows.len() > 1 {
        return base;
    }
    let Some(adjusted) = adjusted(&base) else {
        return base;
    };
    let extended = adjusted.wrap.max_width > width;
    let mut result = ui.painter().layout_job(adjusted);
    if extended && result.size().x > width {
        // Only a trailing space may extend beyond the content box.
        if result.rows.iter().any(|r| {
            r.glyphs
                .iter()
                .rev()
                .find(|g| !g.chr.is_whitespace())
                .is_some_and(|g| g.max_x() > width + 0.5)
        }) {
            let mut adjusted = (*result.job).clone();
            adjusted.wrap.max_width = width;
            result = ui.painter().layout_job(adjusted);
        } else {
            Arc::make_mut(&mut result).rect.max.x = width;
        }
    }
    result
}

fn adjusted(base: &Galley) -> Option<LayoutJob> {
    let scale = base.pixels_per_point;
    let mut sections = base.job.sections.iter().peekable();
    let mut output = Vec::with_capacity(base.job.sections.len());
    let mut start = 0usize;
    let mut changed = false;
    let mut space = 0_f32;
    let mut first = true;
    for row in &base.rows {
        // Share the spacing correction over an existing run. Never split a
        // combining sequence or reinsert newlines at a soft break.
        let gaps = row.glyphs.len().saturating_sub(usize::from(first));
        let mut delta = 0.;
        let mut end = start;
        for glyph in &row.glyphs {
            let advance = glyph.advance_width * scale;
            if glyph.chr == ' ' {
                space = advance.round() / scale;
            }
            if !glyph.is_color {
                delta += advance.round() - advance;
            }
            end += glyph.chr.len_utf8();
        }
        end += usize::from(row.ends_with_newline);
        if !base.job.text.is_char_boundary(end) {
            return None;
        }
        let spacing = if gaps > 0 {
            delta / (scale * gaps as f32)
        } else {
            0.
        };
        changed |= delta.abs() >= 0.5;
        while start < end {
            let src = *sections.peek()?;
            let until: usize = src.byte_range.end.into();
            let mut section = src.clone();
            if src.byte_range.start != start.into() {
                section.leading_space = 0.;
            }
            section.byte_range = start.into()..until.min(end).into();
            section.format.extra_letter_spacing += spacing;
            output.push(section);
            if until <= end {
                sections.next();
            }
            start = until.min(end);
        }
        first = row.ends_with_newline;
    }
    if start != base.job.text.len() || !changed && base.rows.len() == 1 {
        return None;
    }
    let mut job = (*base.job).clone();
    job.sections = output;
    if base.rows.len() > 1 {
        job.wrap.max_width += space;
    }
    Some(job)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn line_ending_at_408_pixels_does_not_push_the_link_down() {
        let ctx = egui::Context::default();
        crate::ui::install_theme(&ctx);
        let mut out=ctx.run_ui(egui::RawInput::default(),|ui| {
            let paragraph = "Толпа клонов соседа (до 200, у каждого свой мозг), полёт и проход сквозь стены, спавн любых предметов, открытие всех актов и консоль команд. Русский и английский, обновляется сам.";
            let title = "Описание";
            let address="https://example.org";
            let mut job=LayoutJob::default();
            job.wrap.max_width=408.;
            let fmt=TextFormat{font_id:FontId::proportional(13.),..Default::default()};
            job.append(title,0.,TextFormat{font_id:semibold(13.),..fmt.clone()});
            job.append(&format!("\n\n{paragraph}\n"),0.,fmt.clone());
            job.append(address,0.,TextFormat{color:Color32::BLUE,..fmt});
            let original=job.text.clone();
            let g=layout(ui,job);
            assert_eq!(g.text(),original);
            let lines=g.rows.iter().map(|r|r.text()).collect::<Vec<_>>();
            assert_eq!(lines.len(),6,"{lines:?}");
            assert!(lines[2].ends_with("и "));
            assert!(lines[3].ends_with("всех "));
            assert!(lines[4].ends_with("сам."));
            assert_eq!(lines[5],address);
            assert!(g.size().x<=408.);
            assert_eq!(g.job.sections.last().unwrap().format.color,Color32::BLUE);
        });
        out.textures_delta.clear();
    }
}

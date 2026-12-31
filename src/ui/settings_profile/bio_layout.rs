use std::sync::Arc;

use super::{FontId, color, egui};

// QTextEdit allows wrapping a URL after a slash as well as after spaces.
// Keep those breaks visual only: cursor indices and clipboard text refer to
// the original buffer, including supplementary Unicode characters.
pub(super) fn layout(ui: &egui::Ui, text: &dyn egui::TextBuffer, width: f32) -> Arc<egui::Galley> {
    let source = text.as_str();
    let shape = |s: &str| {
        ui.painter().layout(
            s.to_owned(),
            FontId::proportional(14.),
            color("windowFg"),
            width,
        )
    };
    let plain = shape(source);
    if !source.contains('/') || source.contains(['\n', '\r']) || plain.rows.len() < 2 {
        return plain;
    }
    let mut breaks = Vec::new();
    let mut prefix = 0;
    for pair in plain.rows.windows(2) {
        let (line, next) = (&pair[0], &pair[1]);
        prefix += line.glyphs.len();
        let room = width - line.size.x;
        let mut extend = None;
        for (i, g) in next.glyphs.iter().enumerate() {
            if g.chr.is_whitespace() || g.max_x() > room {
                break;
            }
            if g.chr == '/'
                && next
                    .glyphs
                    .get(i + 1)
                    .is_some_and(|v| v.chr != '/' && !v.chr.is_whitespace())
            {
                extend = Some(i + 1);
            }
        }
        if let Some(count) = extend {
            breaks.push(prefix + count);
        }
    }
    if breaks.is_empty() {
        return plain;
    }
    let mut display = String::with_capacity(source.len() + breaks.len());
    let mut breaks = breaks.into_iter().peekable();
    for (i, ch) in source.chars().enumerate() {
        if breaks.next_if_eq(&i).is_some() {
            display.push('\n');
        }
        display.push(ch);
    }
    let mut shaped = shape(&display);
    let galley = Arc::make_mut(&mut shaped);
    galley.job = plain.job.clone();
    for row in &mut galley.rows {
        row.ends_with_newline = false;
    }
    shaped
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn soft_url_wrap_keeps_original_selection_and_text() {
        let ctx = egui::Context::default();
        let _app = crate::app::RAyugramApp::isolated(&ctx);
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let prefix = "Привет 🌟 Мой сайт: https://";
            let text = format!("{prefix}www.example.org/profile");
            let width = ui
                .painter()
                .layout_no_wrap(prefix.into(), FontId::proportional(14.), color("windowFg"))
                .size()
                .x
                + 2.;
            let result = layout(ui, &text, width);
            assert_eq!(result.rows[0].text(), prefix);
            assert_eq!(result.text(), text);
            assert!(result.rows.iter().all(|r| !r.ends_with_newline));
            assert_eq!(
                result.rows.iter().map(|row| row.text()).collect::<String>(),
                text
            );
            let hard = "Мой сайт:\nhttps://example.org".to_owned();
            assert!(layout(ui, &hard, width).rows[0].ends_with_newline);
        });
        out.textures_delta.clear();
    }
}

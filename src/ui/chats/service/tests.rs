use super::*;

fn sample(text: &str, time: Option<&str>, width: f32) -> Layout {
    let ctx = egui::Context::default();
    crate::ui::install_theme(&ctx);
    let mut result = None;
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        result = Some(Layout::new(ui, text, time, width));
    });
    out.textures_delta.clear();
    result.unwrap()
}

#[test]
fn service_tooltips_extend_beyond_links_but_exclude_margins() {
    let note = sample("Имя теперь подписан(а) на канал", Some("15:24"), 627.);
    for width in [627., crate::ui::chats::service_width(1305., true)] {
        let rect = Layout::hit_rect(333., 927., width, note.height());
        assert_eq!(rect.left(), 343.);
        assert_eq!(rect.right(), 333. + width - 10.);
        assert!(!rect.contains(pos2(338., 941.)));
        assert!(!rect.contains(pos2(412., 926.)));
        let side = pos2(412., 941.);
        assert!(rect.contains(side));
        assert!(note.character(rect.center().x, rect.top(), side).is_none());
        assert!(
            note.character(rect.center().x, rect.top(), pos2(rect.center().x, 941.))
                .is_some()
        );
    }
}

#[test]
fn rtl_notice_keeps_the_time_separate_and_only_the_author_clickable_by_offset() {
    let text = "אב теперь подписан(а) на канал";
    let note = sample(text, Some("13:19"), 627.);
    assert_eq!(note.text.text(), "теперь подписан(а) на канал בא");
    assert_eq!(note.height(), 43.);
    let pos = |i: usize| {
        let glyph = &note.text.rows[0].glyphs[i];
        pos2(
            note.x(315., 0) + glyph.pos.x + glyph.advance_width * 0.5,
            10.,
        )
    };
    let count = note.text.rows[0].glyphs.len();
    assert_eq!(note.character(315., 0., pos(count - 1)), Some(0));
    assert_eq!(note.character(315., 0., pos(count - 2)), Some(1));
    assert_eq!(note.character(315., 0., pos(0)), Some(3));
    assert_eq!(note.character(315., 0., pos2(315., 31.)), None);
    assert_eq!(sample(text, None, 627.).height(), 25.);
}

#[test]
fn last_paragraph_controls_the_badge_and_newlines_retain_utf16_positions() {
    let text = "אב\n👋 Martin";
    let note = sample(text, Some("12:35"), 627.);
    assert_eq!(note.text.text(), "בא\n👋 Martin");
    assert_eq!(note.height(), 43.);
    let row = &note.text.rows[1];
    let x = note.x(315., 1) + row.glyphs.iter().find(|g| g.chr == 'M').unwrap().pos.x;
    assert_eq!(note.character(315., 0., pos2(x + 1., 27.)), Some(6));
    let regular = sample("Martin теперь подписан(а) на канал", Some("13:19"), 627.);
    assert!(regular.offsets.is_none());
    assert_eq!(regular.height(), 25.);
}

#[test]
fn rtl_wrap_does_not_add_telegram_offsets_or_split_combining_marks() {
    let text = "בּב שולח הודעה לקבוצה 👋 ABC 12";
    let note = sample(text, Some("13:19"), 149.);
    assert!(note.text.rows.len() >= 2);
    assert!(note.text.text().contains("בּ"));
    let map = note.offsets.as_ref().unwrap();
    let mut seen = Vec::new();
    for (index, ch) in note.text.text().chars().enumerate() {
        if ch != '\n' {
            seen.push(map[index]);
        }
    }
    seen.sort_unstable();
    let expected = text
        .char_indices()
        .map(|(i, _)| text[..i].encode_utf16().count())
        .collect::<Vec<_>>();
    assert_eq!(seen, expected);
}

#[test]
fn joined_name_keeps_paired_brackets_and_a_later_mention_clickable() {
    let original = "Alice عمرو محمد ضيف (فريق) 👋 @final";
    let label = sample(original, Some("12:02"), 627.);
    assert_eq!(label.text.text(), "Alice (فريق) ضيف محمد عمرو 👋 @final");
    let row = &label.text.rows[0];
    let visible: String = row
        .glyphs
        .iter()
        .filter(|g| g.advance_width > 0.)
        .map(|g| g.chr)
        .collect();
    assert!(
        visible.starts_with("Alice (قيرف) فيض دمحم ورمع"),
        "{visible}"
    );
    for ch in ['@', 'م', 'ق', 'f'] {
        let g = row
            .glyphs
            .iter()
            .find(|g| g.chr == ch && g.advance_width > 0.)
            .unwrap();
        let at = pos2(label.x(315., 0) + g.pos.x + g.advance_width / 2., 10.);
        let offset = label.character(315., 0., at).unwrap();
        assert_eq!(original.encode_utf16().nth(offset), Some(ch as u16));
    }
    assert_eq!(label.height(), 25.);
}

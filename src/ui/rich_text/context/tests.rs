use super::*;
use crate::text::offsets::utf16_len;

#[test]
fn clipboard_keeps_typed_destinations_separate_from_captions() {
    let copy = |shown: &str, kind| {
        let text = TextWithEntities::plain(format!("⭐🙂 {shown}"));
        CopyLink::for_entity(
            &text,
            &Entity::new(kind, Utf16Range::new(4, utf16_len(shown))),
        )
    };
    let named = |url: &str| EntityKind::TextUrl { url: url.into() };
    assert_eq!(
        copy("example.org", EntityKind::Url).unwrap().value,
        "https://example.org"
    );
    assert_eq!(
        copy("Карточка", named("https://example.org/x"))
            .unwrap()
            .value,
        "https://example.org/x"
    );
    assert_eq!(
        copy(
            "Карточка",
            named("internal:wrapped?url=https%3A%2F%2Fexample.org%2Fa&other=b")
        )
        .unwrap()
        .value,
        "https://example.org/a"
    );
    assert!(copy("Карточка", named("internal:action")).is_none());
    assert_eq!(
        copy("mail@example.org", EntityKind::Email).unwrap().value,
        "mail@example.org"
    );
    assert_eq!(copy("@test", EntityKind::Mention).unwrap().value, "@test");
    assert_eq!(copy("#тест", EntityKind::Hashtag).unwrap().value, "#тест");
}

#[test]
fn last_half_of_last_letter_is_clickable_but_row_padding_is_not() {
    let ctx = Context::default();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        let g = ui.painter().layout_no_wrap(
            "😀\na\nlong".into(),
            FontId::proportional(13.),
            Color32::WHITE,
        );
        let row = &g.rows[1];
        let x = row.glyphs[0].max_x();
        let y = row.pos.y + row.size.y / 2.;
        assert_eq!(offset_at(&g, Vec2::new(x - 0.1, y)), Some(3));
        assert_eq!(offset_at(&g, Vec2::new(x + 2., y)), None);
    });
    output.textures_delta.clear();
}

use super::*;
use stickers::test_item;

fn document(id: i64) -> e::Document {
    test_item(id).doc.raw.document.unwrap()
}
fn entry(id: i64, sticker: i64, around: Option<i64>, premium: bool) -> e::AvailableEffect {
    t::AvailableEffect {
        id,
        premium_required: premium,
        emoticon: "🔥".to_owned(),
        static_icon_id: Some(8),
        effect_sticker_id: sticker,
        effect_animation_id: around,
    }
    .into()
}

#[test]
fn document_roles_are_independent_and_out_of_order() {
    let rows = parse(t::messages::AvailableEffects {
        hash: 1,
        documents: vec![document(55), document(8), document(12)],
        effects: vec![
            entry(0, 12, None, false),
            entry(-42, 12, Some(55), true),
            entry(-42, 55, None, false),
            entry(72, 77, None, false),
            entry(33, 12, None, false),
            entry(23, 12, Some(13), false),
        ],
    });
    assert_eq!(rows.iter().map(|e| e.id).collect::<Vec<_>>(), [-42, 33]);
    let row = &rows[0];
    assert_eq!(row.sticker.doc.id(), 12);
    assert_eq!(row.icon.as_ref().unwrap().doc.id(), 8);
    assert_eq!(row.around.as_ref().unwrap().doc.id(), 55);
    assert!(rows[1].around.is_none());
    let target = Target {
        account: 7,
        generation: 5,
        chat: 9,
        queue: false,
        direct: None,
        topic: None,
        author: None,
        reply: Some(12),
    };
    let out = test_item(124);
    let selection = row.select(target, &out);
    assert!(!selection.permitted(false) && selection.permitted(true));
    assert_eq!(selection.checked_id(target, &out), Ok(-42));
    assert!(selection.checked_id(target, &row.sticker).is_err());
    for stale in [
        Target { chat: 4, ..target },
        Target {
            reply: None,
            ..target
        },
        Target {
            generation: 6,
            ..target
        },
        Target {
            account: 5,
            ..target
        },
    ] {
        assert!(selection.checked_id(stale, &out).is_err());
    }
    for wrong in [
        Target { chat: -5, ..target },
        Target {
            direct: Some(12),
            ..target
        },
    ] {
        assert!(row.select(wrong, &out).checked_id(wrong, &out).is_err());
    }
}

#[test]
fn sticker_effect_uses_f_video_thumbnail_only() {
    let mut item = test_item(50);
    let build = |key: &str, n| {
        e::VideoSize::Size(t::VideoSize {
            r#type: key.to_owned(),
            w: 512,
            h: 512,
            size: n,
            video_start_ts: None,
        })
    };
    assert!(animation_thumbnail(&item).is_none());
    for (key, bytes, ok) in [("v", 20, false), ("f", 0, false), ("f", 99, true)] {
        let Some(e::Document::Document(d)) = &mut item.doc.raw.document else {
            panic!()
        };
        d.video_thumbs = Some(vec![build("v", 12), build(key, bytes)]);
        assert_eq!(animation_thumbnail(&item).is_some(), ok);
    }
}

#[tokio::test]
async fn closing_preview_stops_work_and_ignores_late_data() {
    let (tx, rx) = oneshot::channel::<Result<(), String>>();
    drop(rx);
    assert!(!answer(tx, async { panic!("closed preview started a download") }).await);
    let (tx, rx) = oneshot::channel::<Result<(), String>>();
    assert!(answer(tx, async { anyhow::bail!("invalid") }).await);
    assert_eq!(rx.await.unwrap(), Err("invalid".into()));
}

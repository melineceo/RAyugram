use super::*;
use crate::text::{
    entities::{Entity, EntityKind as K},
    offsets::Utf16Range,
};
use grammers_tl_types::{
    Deserializable, Serializable,
    enums::{PageBlock as B, RichText as T},
};

fn article() -> Post {
    Post {
        author: None,
        topic: Some(23),
        direct: None,
        reply_to: Some(36),
        details: None,
        edit: None,
        queue: false,
        date: None,
        silent: true,
        premium: true,
        limits: Limits::default(),
        restrictions: Default::default(),
        page: Page::from_message(&TextWithEntities::plain("заголовок")),
        plain: false,
        random: 1988,
    }
}

#[test]
fn article_utf16_marked_runs_split_across_non_bmp_and_preserve_atomic_emoji() {
    let v = TextWithEntities {
        text: "🎬 a🔥b".into(),
        entities: vec![
            Entity::new(K::Bold, Utf16Range::new(0, 7)),
            Entity::new(K::CustomEmoji { document_id: 41 }, Utf16Range::new(4, 2)),
        ],
    };
    let mut f = Field::from_message(&v);
    assert_eq!(f.simple(), Some(v));
    f.format(2..4, Format::Bold, false);
    assert!(!f.covers(2..4, &Format::Bold));
    assert!(f.covers(3..4, &Format::Emoji(41)));
    f.replace(1..1, "🚲", &[]);
    assert!(f.covers(4..5, &Format::Emoji(41)));
    assert_eq!(f.selected(4..5), "🔥");
    f.format(0..4, Format::Mark, true);
    assert_eq!(f.simple(), None);
    let mut users = Vec::new();
    let T::TextConcat(c) = f.rich(&mut users) else {
        panic!()
    };
    assert!(
        c.texts
            .iter()
            .any(|x| matches!(x,T::TextCustomEmoji(e) if e.alt=="🔥" && e.document_id==41))
    );
    f.replace(4..5, "xx", &[]);
    assert!(!f.spans.iter().any(|x| matches!(x.format, Format::Emoji(_))));
}

#[test]
fn article_table_edits_update_dimensions_and_do_not_shift_cell_styles() {
    let mut b = Block::table();
    b.fields[0] = Field::plain("Заголовок");
    b.fields[2] = Field::plain("Имя");
    b.fields[5] = Field::plain("Оля");
    assert_eq!(b.table_change(2, true, false, false, 20), Some(2));
    assert_eq!(b.fields[3].text, "Имя");
    assert_eq!(b.fields[7].text, "Оля");
    assert_eq!(b.table_change(3, false, true, false, 20), Some(7));
    assert_eq!(b.fields[11].text, "Оля");
    assert_eq!(b.table_change(2, true, false, true, 20), Some(2));
    assert_eq!(b.table_change(5, false, false, true, 20), Some(5));
    assert_eq!(b.fields[5].text, "Оля");
    assert_eq!(b.table_change(2, true, false, false, 3), None);
    let BlockKind::Table(ref mut table) = b.kind else {
        panic!()
    };
    table.cells[4].horizontal = 1;
    table.cells[4].vertical = 2;
    table.striped = true;
    assert!(table.cells[1].header);
    assert!(!table.cells[4].header);
    let p = Page { blocks: vec![b] };
    let (q, _) = p.encode(&[]).unwrap();
    let result = Page::from_result(
        &t::RichMessage {
            blocks: q.blocks,
            part: false,
            rtl: false,
            photos: vec![],
            documents: vec![],
        }
        .into(),
    )
    .unwrap();
    assert_eq!(p, result);
}

#[test]
fn article_delayed_write_is_not_an_immediate_send_and_without_premium_does_not_flatten_silently() {
    let mut post = article();
    post.queue = true;
    post.premium = false;
    assert!(post.validate(10).is_err());
    post.date = Some(Date {
        at: 50,
        repeat: None,
        silent: true,
    });
    let text = post.validate(10).unwrap().unwrap();
    assert!(post.validate(50).is_err());
    let Query::Send(q) = post
        .query(e::InputPeer::PeerSelf, 70, Content::Simple(text))
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(q.schedule_date, Some(50));
    assert!(!q.clear_draft && q.silent && q.rich_message.is_none() && q.allow_paid_stars.is_none());
    assert!(
        matches!(q.reply_to,Some(e::InputReplyTo::Message(x)) if x.top_msg_id==Some(23)&&x.reply_to_msg_id==36)
    );
    post.page.blocks[0].kind = BlockKind::Heading(1);
    assert!(post.validate(10).is_err());
    post.plain = true;
    assert_eq!(post.validate(10).unwrap().unwrap().text, "заголовок");
    post.page.blocks.push(Block::table());
    assert!(post.validate(10).is_err());
    post.plain = false;
    post.premium = true;
    assert_eq!(post.validate(10), Ok(None));
    post.limits.cols = 2;
    assert!(post.validate(10).is_err());
    post.limits.cols = 3;
    post.limits.enabled = false;
    assert!(post.validate(10).is_err());
}

#[test]
fn article_nested_blocks_and_buttons_survive_tl_serialization_and_edit() {
    let mut post = article();
    post.page.blocks[0].kind = BlockKind::Heading(2);
    post.page.blocks.push(Block {
        kind: BlockKind::List(List::Check, vec![true, false]),
        fields: vec![Field::plain("🎬"), Field::plain("🌕")],
    });
    post.page.blocks.push(Block {
        kind: BlockKind::Buttons(vec![Button {
            dest: Destination::User(19),
            color: 2,
        }]),
        fields: vec![Field::plain("Чат")],
    });
    let mut f = Field::plain("x^2");
    f.format(0..3, Format::Math, true);
    post.page.blocks.push(Block::text(f));
    let (input, users) = post.page.encode(&[]).unwrap();
    assert_eq!(users, [19]);
    let tl: e::InputRichMessage = input.clone().into();
    let parsed = e::InputRichMessage::from_bytes(&tl.to_bytes()).unwrap();
    let e::InputRichMessage::Message(m) = parsed else {
        panic!()
    };
    assert!(matches!(&m.blocks[0], B::Heading2(_)));
    assert!(
        matches!(&m.blocks[1],B::List(l) if l.items[0].checked() && l.items[1].checkbox() && !l.items[1].checked())
    );
    assert!(matches!(&m.blocks[2],B::ButtonRow(r) if r.buttons.len()==1));
    assert!(matches!(&m.blocks[3],B::Paragraph(p) if matches!(p.text,T::TextMath(_))));
    post.reply_to = None;
    post.edit = Some(7);
    let Query::Edit(q) = post
        .query(e::InputPeer::PeerSelf, 7, Content::Rich(input))
        .unwrap()
    else {
        panic!()
    };
    assert!(q.rich_message.is_some() && q.message.is_none() && q.id == 7);
}

#[test]
fn article_real_upload_ids_are_required_and_attached_once() {
    use std::sync::Arc;
    let item = Arc::new(attachments::Item::from_image(image::RgbaImage::new(8, 8)));
    let b = Block {
        kind: BlockKind::Attachment(File {
            item,
            as_file: false,
            spoiler: true,
        }),
        fields: vec![Field::plain("Снимок")],
    };
    let mut post = article();
    post.page.blocks.extend([b.clone(), b]);
    assert!(post.page.encode(&[]).is_err());
    let media: e::InputMedia = t::InputMediaPhoto {
        spoiler: false,
        live_photo: false,
        id: t::InputPhoto {
            id: 11,
            access_hash: 34,
            file_reference: vec![4, 5],
        }
        .into(),
        ttl_seconds: None,
        video: None,
    }
    .into();
    let (m, _) = post.page.encode(&[media.clone(), media]).unwrap();
    assert_eq!(m.photos.unwrap().len(), 1);
    assert!(matches!(&m.blocks[1],B::Photo(p) if p.spoiler && p.photo_id==11));
    post.restrictions.photos = true;
    assert!(post.validate(100).is_err());
}

#[test]
fn article_ai_generation_carries_no_chat_or_surrounding_draft() {
    let request = generate("таблица".into(), true, None);
    assert!(request.text.is_none() && request.emojify);
    assert!(
        matches!(request.tone,Some(e::InputAiComposeTone::SingleUse(t)) if t.custom_prompt=="таблица")
    );
    let entry = |s: &str, value| {
        t::JsonObjectValue {
            key: s.into(),
            value,
        }
        .into()
    };
    let limits = Limits::config(&[
        entry(
            "rich_message_posting",
            t::JsonString {
                value: "disabled".into(),
            }
            .into(),
        ),
        entry(
            "rich_message_max_media",
            t::JsonNumber { value: 7.0 }.into(),
        ),
    ]);
    assert!(!limits.enabled);
    assert_eq!(limits.media, 7);
}

#[test]
fn article_inbox_reply_is_bound_to_the_selected_sender() {
    let mut post = article();
    let sender: e::InputPeer = grammers_tl_types::types::InputPeerUser {
        user_id: 51,
        access_hash: 12,
    }.into();
    let query = |post: &Post| post.query(e::InputPeer::PeerSelf, -1000000000045,
        Content::Simple(TextWithEntities::plain("test")));
    post.direct = Some((51, sender.clone()));
    assert!(query(&post).is_err()); // Forum and channel inbox are mutually exclusive.
    post.topic = None;
    let Query::Send(sent) = query(&post).unwrap() else { panic!() };
    assert!(matches!(sent.reply_to, Some(e::InputReplyTo::Message(r))
        if r.reply_to_msg_id == 36 && r.top_msg_id.is_none() && r.monoforum_peer_id == Some(sender.clone())));
    post.direct = Some((52, sender));
    assert!(query(&post).is_err());
}

use super::*;
use tl::{Deserializable, Serializable, enums as e, types as t};

pub(super) fn incoming(peer: e::Peer, body: &str) -> t::Message {
    let mut bytes = Vec::new();
    let mut write = |chunk: &[u8]| bytes.extend_from_slice(chunk);
    0u32.serialize(&mut write);
    0u32.serialize(&mut write);
    8i32.serialize(&mut write);
    peer.serialize(&mut write);
    100i32.serialize(&mut write);
    body.to_owned().serialize(&mut write);
    t::Message::from_bytes(&bytes).unwrap()
}

#[test]
fn unsigned_channel_posts_inherit_reply_pattern_but_signed_posts_keep_their_sender() {
    let mut channel = channel_tools::rights_tests::channel();
    channel.broadcast = true;
    channel.color = Some(
        t::PeerColor {
            color: Some(12),
            background_emoji_id: Some(70),
        }
        .into(),
    );
    let mut raw = incoming(
        t::PeerChannel {
            channel_id: channel.id,
        }
        .into(),
        "post",
    );
    raw.post = true;
    for (author, expected) in [(None, Some(70)), (Some(42), None)] {
        raw.from_id = author.map(|user_id| t::PeerUser { user_id }.into());
        let post = e::Message::Message(raw.clone());
        let mut item = convert_raw_message(&post, None, None, author, false, false);
        name_color::apply_post_style(&mut item, &post, &channel);
        assert_eq!(item.sender_id, author);
        assert_eq!(item.sender_background_emoji, expected);
        assert_eq!(item.sender_name_color.is_some(), expected.is_some());
    }
}

#[test]
fn giveaway_from_wire_keeps_prize_through_dialog_and_local_history() {
    let dest=e::Peer::from(t::PeerChannel{channel_id:42});
    let mut raw=incoming(dest.clone(),"");
    raw.media=Some(t::MessageMediaGiveaway{
        only_new_subscribers:true,winners_are_visible:true,channels:vec![42,43],
        countries_iso2:Some(vec!["KZ".into(),"UA".into()]),prize_description:Some("x Test {duration}".into()),
        quantity:1,months:Some(12),stars:None,until_date:1800000000,
    }.into());
    let wire=e::Message::from_bytes(&e::Message::Message(raw).to_bytes()).unwrap();
    let m=convert_raw_message(&wire,None,None,None,false,false);
    assert!(m.edit_forbidden && !m.is_service);
    let g=m.giveaway.as_deref().unwrap();
    assert_eq!(g.channels,[-1000000000042,-1000000000043]);
    assert_eq!(g.artwork(),giveaway::Artwork::Gift(4));
    assert_eq!(g.countries,["KZ","UA"]);
    assert!(g.only_new);
    assert_eq!(g.extra,"x Test {duration}");
    assert_eq!(g.duration(),"на 1 год");
    let mut chat=crate::app::test_dialog(peer_id(&dest));
    set_dialog_preview(&mut chat,&wire,|_|None);
    assert_eq!(chat.preview,"Розыгрыш призов");
    assert_eq!(chat.preview_style.icon,Some(crate::model::PreviewIcon::Giveaway));
    let stored=crate::ayu::database::StoredMessage::from_message(&m);
    let bytes=serde_json::to_vec(&stored).unwrap();
    let back:crate::ayu::database::StoredMessage=serde_json::from_slice(&bytes).unwrap();
    assert_eq!(back.giveaway,m.giveaway);
}

#[test]
fn giveaway_finished_round_trip_keeps_winners_and_unclaimed_separate(){
    let mut raw=incoming(t::PeerChannel{channel_id:44}.into(),"");
    raw.media=Some(t::MessageMediaGiveawayResults{only_new_subscribers:false,refunded:false,
        channel_id:42,additional_peers_count:Some(3),launch_msg_id:4,winners_count:3,unclaimed_count:2,winners:vec![5,7],
        months:None,stars:Some(4600),prize_description:None,until_date:1800000000}.into());
    let wire=e::Message::from_bytes(&e::Message::Message(raw).to_bytes()).unwrap();
    let m=convert_raw_message(&wire,None,None,None,false,false);
    let g=m.giveaway.unwrap();
    assert_eq!(g.artwork(),giveaway::Artwork::Party);
    assert_eq!(g.quantity,3);
    assert_eq!(g.channels,[-1000000000042]);
    assert_eq!(g.stars,4600);
    let r=g.results.unwrap();
    assert_eq!(r.winners,[5,7]);
    assert_eq!((r.launch,r.unclaimed,r.additional_peers),(4,2,3));
}

#[test]
fn giveaway_delivery_roundtrips_without_private_link_or_transaction(){
    let channel=e::Peer::Channel(t::PeerChannel{channel_id:42});
    let gift=e::MessageAction::GiftCode(t::MessageActionGiftCode {
        via_giveaway:true,unclaimed:true,boost_peer:Some(channel.clone()),
        days:360,slug:"private_code".into(),currency:None,amount:None,
        crypto_currency:None,crypto_amount:None,message:None,
    });
    let stars=e::MessageAction::PrizeStars(t::MessageActionPrizeStars {
        unclaimed:false,stars:2600,transaction_id:"private_transaction".into(),
        boost_peer:channel,giveaway_msg_id:205,
    });
    for action in [gift,stars] {
        let raw=e::Message::Service(t::MessageService{
            out:false,mentioned:false,media_unread:false,reactions_are_possible:false,
            silent:false,post:false,legacy:false,id:7,from_id:None,peer_id:t::PeerUser{user_id:11}.into(),
            saved_peer_id:None,reply_to:None,date:1800000000,action,reactions:None,ttl_period:None,
        });
        let wire=e::Message::from_bytes(&raw.to_bytes()).unwrap();
        let msg=convert_raw_message(&wire,None,None,None,false,false);
        let Some(giveaway::Notice::Prize(prize))=msg.notice else{panic!("missing prize")};
        assert_eq!(prize.channel,-1000000000042);
        assert_eq!(msg.text,prize.title());
        assert!(msg.is_service && !msg.text.contains('['));
        assert_eq!(prize.artwork(),giveaway::Artwork::Gift(4));
        let mut chat=crate::app::test_dialog(11);
        set_dialog_preview(&mut chat,&wire,|_|None);
        assert!(chat.preview_style.service);
        assert_eq!(chat.preview,msg.text);
        let cache=serde_json::to_string(&crate::ayu::database::StoredMessage::from_message(&msg)).unwrap();
        assert!(!cache.contains("private_"));
        let restored:crate::ayu::database::StoredMessage=serde_json::from_str(&cache).unwrap();
        assert_eq!(restored.notice,msg.notice);
    }
}

#[test]
fn giveaway_service_launch_and_results_are_not_generic(){
    let mut s=t::MessageService{
        out:false,mentioned:false,media_unread:false,reactions_are_possible:false,
        silent:false,post:true,legacy:false,id:7,from_id:None,peer_id:t::PeerChannel{channel_id:42}.into(),
        saved_peer_id:None,reply_to:None,date:1800000000,
        action:t::MessageActionGiveawayLaunch{stars:Some(3000)}.into(),reactions:None,ttl_period:None,
    };
    let msg=convert_raw_message(&s.clone().into(),None,None,None,false,false);
    assert!(msg.text.contains("3000 звёзд"));
    assert_eq!(msg.notice,Some(giveaway::Notice::Launch(Some(3000))));
    assert!(!msg.service_reactions_allowed);
    let mut chat = crate::app::test_dialog(peer_id(&s.peer_id));
    chat.title = "Канал 🐱".into();
    chat.kind = ChatKind::Channel;
    set_dialog_preview(&mut chat, &s.clone().into(), |_| None);
    assert!(chat.preview.starts_with("Канал 🐱 "));
    assert!(chat.preview.contains("3000 звёзд"));
    let cache: Vec<u8> = serde_json::to_vec(&(41i64, &[&chat])).unwrap();
    let (_, warm): (i64, Vec<Chat>) = serde_json::from_slice(&cache).unwrap();
    assert_eq!(warm[0].preview, chat.preview);
    assert!(warm[0].preview_style.service);
    s.reactions_are_possible = true;
    s.action=t::MessageActionGiveawayResults{stars:true,winners_count:4,unclaimed_count:1}.into();
    let msg=convert_raw_message(&s.into(),None,None,None,false,false);
    assert!(msg.text.contains("победителей"));
    assert_eq!(msg.notice,Some(giveaway::Notice::Results));
    assert!(msg.service_reactions_allowed);
    let bytes = serde_json::to_vec(&crate::ayu::database::StoredMessage::from_message(&msg)).unwrap();
    let restored: crate::ayu::database::StoredMessage = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(restored.notice, msg.notice);
    assert_eq!(restored.formatted.text, msg.text);
}

#[test]
fn scheduled_delivery_survives_transport_and_older_cached_flags_stay_ordinary() {
    let mut entry = incoming(t::PeerUser { user_id: 12 }.into(), "later");
    entry.out = true;
    for delivered in [false, true] {
        entry.from_scheduled = delivered;
        let wire = t::Message::from_bytes(&entry.to_bytes()).unwrap();
        let item = convert_raw_message(&wire.into(), None, None, None, true, false);
        assert!(item.outgoing);
        assert_eq!(item.counts_for_inbox(), delivered);
        let json = serde_json::to_value(&item.filter_meta).unwrap();
        assert_eq!(json.get("from_scheduled").is_some(), delivered);
        let decoded: crate::ayu::filters::MessageMeta = serde_json::from_value(json).unwrap();
        assert_eq!(decoded.from_scheduled, delivered);
    }
}

#[test]
fn notifications_distinguish_socket_messages_from_replay_at_the_same_timestamp() {
    let mut user = incoming(t::PeerUser { user_id: 12 }.into(), "hello");
    let direct = |message: &t::Message, pts| {
        t::UpdateNewMessage {
            message: message.clone().into(),
            pts,
            pts_count: i32::from(pts != 0),
        }
        .into()
    };
    assert!(MessageNotification::from_update(&direct(&user, 0), &[]).is_none());
    assert!(MessageNotification::from_update(&direct(&user, 101), &[]).is_some());
    user.silent = true;
    assert!(
        MessageNotification::from_update(&direct(&user, 102), &[])
            .unwrap()
            .silent
    );
    user.out = true;
    assert!(MessageNotification::from_update(&direct(&user, 103), &[]).is_none());

    let message = incoming(t::PeerChannel { channel_id: 7 }.into(), "post");
    let channel = |pts| {
        t::UpdateNewChannelMessage {
            message: message.clone().into(),
            pts,
            pts_count: i32::from(pts != 0),
        }
        .into()
    };
    assert!(MessageNotification::from_update(&channel(0), &[8]).is_none());
    assert!(MessageNotification::from_update(&channel(0), &[8, 7]).is_some());
    assert!(MessageNotification::from_update(&channel(101), &[]).is_some());
    // Never suppress the message itself while suppressing the notification.
    let item = convert_raw_message(&message.into(), None, None, None, false, false);
    assert_eq!(
        (item.id, item.timestamp, item.text.as_str()),
        (8, 100, "post")
    );
}

#[test]
fn spoiler_in_dialog_and_cached_previews_does_not_leak_after_flattening() {
    use crate::text::offsets::Utf16Range;
    let mut m = incoming(t::PeerUser { user_id: 12 }.into(), "🔥   a😀\nвг!");
    m.entities = Some(vec![
        t::MessageEntitySpoiler {
            offset: 5,
            length: 6,
        }
        .into(),
    ]);
    let mut chat = crate::app::test_dialog(12);
    set_dialog_preview(&mut chat, &m.clone().into(), |_| None);
    assert_eq!(chat.preview, "🔥 •• ••!");
    assert_eq!(chat.preview_style.spoilers, [Utf16Range::new(3, 5)]);
    let message = convert_raw_message(&m.into(), None, None, None, false, false);
    assert_eq!(message.text, "🔥   a😀\nвг!");
    assert!(
        message
            .formatted
            .entities
            .iter()
            .any(|e| e.kind == crate::text::entities::EntityKind::Spoiler)
    );
    let plain = incoming(t::PeerUser { user_id: 12 }.into(), "✅   this\nworks");
    set_dialog_preview(&mut chat, &plain.into(), |_| None);
    assert_eq!(chat.preview, "✅ this works");
    assert!(chat.preview_style.spoilers.is_empty());
}

#[test]
fn spoiler_dialog_hides_service_login_codes_only_for_incoming_service_peers() {
    for (id, expected) in [
        (777000, "Вход ••••••"),
        (489000, "Вход ••••••"),
        (7, "Вход 12-345"),
    ] {
        let mut m = incoming(t::PeerUser { user_id: id }.into(), "Вход 12-345");
        assert_eq!(preview::line(&m).0, expected);
        m.out = true;
        assert_eq!(preview::line(&m).0, "Вход 12-345");
    }
    let m = incoming(t::PeerUser { user_id: 489000 }.into(), "#12345 2026");
    assert_eq!(preview::line(&m).0, "#12345 ••••");
}

#[test]
fn blurred_thumbnail_is_inline_blurred_session_only_and_skips_expiring_pictures() {
    use std::io::Cursor;
    let image = image::RgbaImage::from_fn(80, 40, |x, _| {
        image::Rgba([if x >= 40 { 255 } else { 0 }, 0, 0, 255])
    });
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    let photo = t::Photo {
        has_stickers: false,
        id: 90,
        access_hash: 0,
        file_reference: vec![],
        date: 111,
        sizes: vec![
            t::PhotoCachedSize {
                r#type: "s".into(),
                w: 80,
                h: 40,
                bytes: bytes.into_inner(),
            }
            .into(),
        ],
        video_sizes: None,
        dc_id: 2,
    };
    for (spoiler, ttl_seconds, expected) in [
        (false, None, false),
        (true, Some(1), false),
        (true, None, true),
    ] {
        let m = Media::from_raw(
            t::MessageMediaPhoto {
                spoiler,
                live_photo: false,
                photo: Some(photo.clone().into()),
                ttl_seconds,
                video: None,
            }
            .into(),
        )
        .unwrap();
        let preview = media_preview(&m).unwrap();
        assert_eq!(preview.blurred_thumbnail.is_some(), expected);
        assert_eq!(
            super::preview::blurred_thumbnail(&m, true).is_some(),
            ttl_seconds.is_none()
        );
        if let Some(image) = &preview.blurred_thumbnail {
            assert_eq!(image.dimensions(), (40, 20));
            assert!((1..255).contains(&image.get_pixel(20, 10)[0]));
            assert!(dialog_thumbnail(10, Some(&m)).is_none());
            assert!(
                serde_json::to_value(preview)
                    .unwrap()
                    .get("blurred_thumbnail")
                    .is_none()
            );
        }
    }
}

#[test]
fn broadcast_author_requires_profiles_and_respects_the_selected_sender() {
    let channel: e::Peer = t::PeerChannel { channel_id: 7 }.into();
    let user: e::Peer = t::PeerUser { user_id: 2 }.into();
    let mut post = incoming(channel.clone(), "тест");
    post.post = true;
    post.post_author = Some("подпись".into());
    let mut chat = crate::app::test_dialog(peer_id(&channel));
    chat.kind = ChatKind::Channel;
    chat.broadcast = true;
    assert_eq!(preview::author(&chat, &post, false), (None, None, false));
    assert_eq!(preview::author(&chat, &post, true).0, Some(&channel));
    post.from_id = Some(user.clone());
    assert_eq!(preview::author(&chat, &post, true).0, Some(&user));
    assert_eq!(preview::author(&chat, &post, false).0, None);
    post.post = false;
    chat.kind = ChatKind::Group;
    chat.broadcast = false;
    assert_eq!(preview::author(&chat, &post, false).0, Some(&user));
    post.fwd_from = Some(
        t::MessageFwdHeader {
            imported: false,
            saved_out: false,
            from_id: Some(user.clone()),
            from_name: None,
            date: 1,
            channel_post: Some(7),
            post_author: None,
            saved_from_peer: Some(channel.clone()),
            saved_from_msg_id: Some(2),
            saved_from_id: None,
            saved_from_name: None,
            saved_date: None,
            psa_type: None,
        }
        .into(),
    );
    assert_eq!(
        preview::author(&chat, &post, false),
        (Some(&channel), None, true)
    );
    chat.kind = ChatKind::Saved;
    assert_eq!(
        preview::author(&chat, &post, false),
        (Some(&user), None, false)
    );
}

#[test]
fn dialog_documents_distinguish_label_caption_video_and_animation() {
    let mut data = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(12, 9)
        .write_to(&mut data, image::ImageFormat::Png)
        .unwrap();
    let thumb = t::PhotoCachedSize {
        r#type: "s".into(),
        w: 12,
        h: 9,
        bytes: data.into_inner(),
    };
    let make = |mime: &str, round: bool, animated: bool, thumbs: bool, cover: bool| {
        let video = mime.starts_with("video/");
        let mut attributes = vec![
            t::DocumentAttributeFilename {
                file_name: "Документ.txt".into(),
            }
            .into(),
        ];
        if video {
            attributes.push(
                t::DocumentAttributeVideo {
                    round_message: round,
                    supports_streaming: true,
                    nosound: false,
                    duration: 1.,
                    w: 12,
                    h: 9,
                    preload_prefix_size: None,
                    video_start_ts: None,
                    video_codec: None,
                }
                .into(),
            );
        }
        if animated {
            attributes.push(e::DocumentAttribute::Animated);
        }
        let doc = t::Document {
            id: 99,
            access_hash: 0,
            file_reference: vec![],
            date: 12,
            mime_type: mime.to_owned(),
            size: 300,
            thumbs: thumbs.then(|| vec![thumb.clone().into()]),
            video_thumbs: None,
            dc_id: 1,
            attributes,
        };
        let mut post = incoming(t::PeerUser { user_id: 21 }.into(), "Подпись!");
        post.media = Some(
            t::MessageMediaDocument {
                nopremium: false,
                spoiler: false,
                video,
                round,
                voice: false,
                document: Some(doc.into()),
                alt_documents: None,
                video_cover: cover.then(|| {
                    t::Photo {
                        has_stickers: false,
                        id: 93,
                        access_hash: 0,
                        file_reference: vec![],
                        date: 12,
                        sizes: vec![thumb.clone().into()],
                        video_sizes: None,
                        dc_id: 1,
                    }
                    .into()
                }),
                video_timestamp: None,
                ttl_seconds: None,
            }
            .into(),
        );
        let mut chat = crate::app::test_dialog(21);
        set_dialog_preview(&mut chat, &post.into(), |_| None);
        chat
    };
    let cover = make("video/mp4", false, false, false, true);
    assert!(cover.preview_thumbnail.unwrap().play);
    assert_eq!(cover.preview, "Подпись!");
    let file = make("text/plain", false, false, false, false);
    assert_eq!(file.preview, "Документ.txt, Подпись!");
    assert_eq!(file.preview_style.label_end, Some("Документ.txt".len()));
    assert_eq!(
        file.preview_style.icon,
        Some(crate::model::PreviewIcon::File)
    );
    for (mime, round, animated, play) in [
        ("application/pdf", false, false, false),
        ("video/mp4", false, false, true),
        ("video/mp4", true, false, true),
        ("video/mp4", false, true, false),
    ] {
        let chat = make(mime, round, animated, true, false);
        let thumb = chat.preview_thumbnail.unwrap();
        assert_eq!((thumb.play, thumb.round), (play, round));
        assert_eq!(chat.preview, "Подпись!");
        assert!(chat.preview_style.label_end.is_none());
    }
}

#[test]
fn dialog_album_orders_members_caps_images_and_preserves_just_one_hidden_caption() {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(16, 16)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    let make = |user_id, id, group, body, spoiler| {
        let mut m = incoming(t::PeerUser { user_id }.into(), body);
        m.id = id;
        m.grouped_id = Some(group);
        m.media = Some(
            t::MessageMediaPhoto {
                spoiler,
                live_photo: false,
                video: None,
                ttl_seconds: None,
                photo: Some(
                    t::Photo {
                        has_stickers: false,
                        id: id as i64,
                        access_hash: 0,
                        file_reference: vec![],
                        date: 111,
                        video_sizes: None,
                        dc_id: 2,
                        sizes: vec![
                            t::PhotoCachedSize {
                                r#type: "s".into(),
                                w: 16,
                                h: 16,
                                bytes: bytes.get_ref().clone(),
                            }
                            .into(),
                        ],
                    }
                    .into(),
                ),
            }
            .into(),
        );
        m
    };
    let top = make(42, 15, 20, "", false);
    let mut chat = crate::app::test_dialog(42);
    set_dialog_preview(&mut chat, &top.clone().into(), |_| None);
    let key = dialog_album::Key::for_chat(&chat).unwrap();
    let mut first = make(42, 11, 20, "foo emoji", true);
    first.entities = Some(vec![
        t::MessageEntitySpoiler {
            offset: 4,
            length: 5,
        }
        .into(),
    ]);
    let mut items = vec![
        make(43, 1, 20, "other chat", false).into(),
        make(42, 2, 25, "other group", false).into(),
        top.into(),
    ];
    assert!(dialog_album::prepare(key, &items).is_none());
    items.extend(
        (12..=14)
            .rev()
            .map(|id| e::Message::from(make(42, id, 20, "", false))),
    );
    let counts = dialog_album::prepare(key, &items).unwrap();
    assert!(counts.style.service);
    assert_eq!(counts.text, "4 фото");
    items.extend([first.clone().into(), first.into()]);
    let one = dialog_album::prepare(key, &items).unwrap();
    assert_eq!(one.members, vec![11, 12, 13, 14, 15]);
    assert_eq!(
        one.images.iter().map(|t| t.message_id).collect::<Vec<_>>(),
        vec![12, 13, 14]
    );
    assert!(!one.style.service && one.text.starts_with("foo") && !one.text.contains("emoji"));
    assert_eq!(one.style.spoilers.len(), 1);
    items.push(make(42, 10, 20, "other caption", false).into());
    let many = dialog_album::prepare(key, &items).unwrap();
    assert_eq!(many.text, "6 фото");
    assert!(many.style.spoilers.is_empty() && many.style.service);
    items.retain(|m| !matches!(m, e::Message::Message(v) if v.id == key.top));
    assert!(dialog_album::prepare(key, &items).is_none());
}

#[test]
fn dialog_preview_maps_overlapping_formats_through_whitespace_and_redaction() {
    use crate::text::{
        entities::{Entity, EntityKind::*},
        offsets::Utf16Range,
    };
    let mut m = incoming(t::PeerUser { user_id: 12 }.into(), "  🙂\n   ABC  🙂!  ");
    // UTF-16 2..4 smile, 8..11 letters, 13..15 smile, 15..16 punctuation.
    m.entities = Some(vec![
        t::MessageEntityBold {
            offset: 8,
            length: 3,
        }
        .into(),
        t::MessageEntityTextUrl {
            offset: 8,
            length: 3,
            url: "https://example.org/secret".into(),
        }
        .into(),
        t::MessageEntityCustomEmoji {
            offset: 2,
            length: 2,
            document_id: 71,
        }
        .into(),
        t::MessageEntityItalic {
            offset: 8,
            length: 3,
        }
        .into(),
        t::MessageEntityUnderline {
            offset: 8,
            length: 3,
        }
        .into(),
        t::MessageEntityStrike {
            offset: 8,
            length: 3,
        }
        .into(),
        t::MessageEntitySpoiler {
            offset: 13,
            length: 2,
        }
        .into(),
        t::MessageEntityCustomEmoji {
            offset: 13,
            length: 2,
            document_id: 72,
        }
        .into(),
        t::MessageEntityPre {
            offset: 15,
            length: 3,
            language: "hidden language".into(),
        }
        .into(),
        t::MessageEntityCode {
            offset: 3,
            length: 1,
        }
        .into(),
        t::MessageEntityCode {
            offset: i32::MAX,
            length: i32::MAX,
        }
        .into(),
    ]);
    let mut chat = crate::app::test_dialog(12);
    set_dialog_preview(&mut chat, &m.into(), |_| None);
    assert_eq!(chat.preview, "🙂 ABC •!");
    let range = Utf16Range::new(3, 3);
    assert_eq!(chat.preview_style.spoilers, [Utf16Range::new(7, 1)]);
    assert_eq!(
        chat.preview_style.formatting,
        [
            Entity::new(CustomEmoji { document_id: 71 }, Utf16Range::new(0, 2)),
            Entity::new(Italic, range),
            Entity::new(Underline, range),
            Entity::new(Strike, range),
            Entity::new(Code, Utf16Range::new(8, 1)),
        ]
    );
    let raw = serde_json::to_string(&chat.preview_style).unwrap();
    assert!(!raw.contains("secret") && !raw.contains("language") && !raw.contains("72"));
    let after: crate::model::ChatPreviewText = serde_json::from_str(&raw).unwrap();
    assert_eq!(after.formatting, chat.preview_style.formatting);
    let old: crate::model::ChatPreviewText =
        serde_json::from_str(r#"{"service":false,"icon":null,"forwarded":false}"#).unwrap();
    assert!(old.formatting.is_empty());
    set_dialog_preview(
        &mut chat,
        &incoming(t::PeerUser { user_id: 12 }.into(), "Text").into(),
        |_| None,
    );
    assert!(chat.preview_style.spoilers.is_empty() && chat.preview_style.formatting.is_empty());
}

#[test]
fn channel_photo_service_preview_is_different_from_a_group_on_the_same_peer_kind() {
    let peer: e::Peer = t::PeerChannel { channel_id: 51 }.into();
    let mut chat = crate::app::test_dialog(peer_id(&peer));
    let mut service = t::MessageService {
        out: false,
        mentioned: false,
        media_unread: false,
        reactions_are_possible: false,
        silent: false,
        post: true,
        legacy: false,
        id: 52,
        from_id: None,
        peer_id: peer,
        saved_peer_id: None,
        reply_to: None,
        date: 100,
        action: t::MessageActionChatEditPhoto {
            photo: t::PhotoEmpty { id: 124 }.into(),
        }.into(),
        reactions: None,
        ttl_period: None,
    };
    set_dialog_preview(&mut chat, &service.clone().into(), |_| None);
    assert_eq!(chat.preview, "Фотография канала обновлена");
    assert!(chat.preview_style.service && chat.preview_sender.is_none());
    service.action = e::MessageAction::ChatDeletePhoto;
    assert_eq!(service_text_from(&service, None), "Фотография канала удалена");
    service.post = false;
    assert!(!service_text_from(&service, None).contains("канала"));
}

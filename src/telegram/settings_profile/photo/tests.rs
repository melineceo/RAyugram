use super::*;

fn uploaded() -> Option<e::InputFile> {
    Some(
        t::InputFile {
            id: 123,
            parts: 1,
            name: "local".into(),
            md5_checksum: String::new(),
        }
        .into(),
    )
}

#[test]
fn upload_uses_only_the_source_specific_fields() {
    let colors = [[0x12, 0x34, 0x56], [0xff, 0xaa, 0]];
    let markup = serialize_markup(42, None, &colors);
    let e::VideoSize::EmojiMarkup(emoji) = &markup else {
        panic!()
    };
    assert_eq!(emoji.emoji_id, 42);
    assert_eq!(emoji.background_colors, vec![0x123456, 0xffaa00]);
    let animated = Upload::composed(Arc::from([]), Some(markup.clone()));
    let request = animated.request(None, None).unwrap();
    assert!(request.file.is_none() && request.video.is_none() && request.video_start_ts.is_none());
    assert!(request.video_emoji_markup.is_some() && !request.fallback && request.bot.is_none());
    assert!(animated.request(uploaded(), None).is_err());
    let photo = Upload::composed(Arc::from([]), None);
    assert!(photo.request(None, None).is_err());
    let request = photo.request(uploaded(), None).unwrap();
    assert!(
        request.video_emoji_markup.is_none()
            && request.video_start_ts.is_none()
            && request.file.is_some()
    );
    assert!(photo.request(uploaded(), uploaded()).is_err());
    let video = Upload {
        jpeg: Arc::from([]),
        kind: Kind::Movie {
            bytes: Arc::from([]),
            start: 1.5,
        },
    };
    assert!(video.request(uploaded(), None).is_err());
    let request = video.request(uploaded(), uploaded()).unwrap();
    assert_eq!(request.video_start_ts, Some(1.5));
    assert!(
        request.file.is_some() && request.video.is_some() && request.video_emoji_markup.is_none()
    );
    let stickerset = t::InputStickerSetId {
        id: 22,
        access_hash: 44,
    };
    let e::VideoSize::StickerMarkup(sticker) =
        serialize_markup(55, Some(stickerset.into()), &colors)
    else {
        panic!()
    };
    assert_eq!(sticker.sticker_id, 55);
    assert_eq!(sticker.background_colors, emoji.background_colors);
}

#[test]
fn local_selection_preserves_aspect_and_does_not_send() {
    let image = RgbaImage::from_pixel(32, 16, image::Rgba([255, 255, 255, 0]));
    let prepared = prepare(image).unwrap();
    assert_eq!(prepared.dimensions(), (1280, 640));
    assert_eq!(prepared.get_pixel(0, 0).0, [0, 0, 0, 255]);
    assert!(prepare(RgbaImage::new(32, 3)).is_err());
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/icons/qr-plane.png");
    let Source::Photo(img) = load(&path).unwrap() else {
        panic!()
    };
    let upload = Upload::picture(img).unwrap();
    let jpeg = image::load_from_memory(&upload.jpeg).unwrap();
    assert_eq!((jpeg.width(), jpeg.height()), (640, 640));
    let path = path
        .parent()
        .unwrap()
        .join("../../src/ui/stories/test-h264.mp4");
    let Source::Movie { proxy, .. } = load(&path).unwrap() else {
        panic!()
    };
    assert!(!proxy.frames.is_empty());
}

#[test]
fn edited_peer_uses_explicit_bot_or_chat_target_and_the_chosen_cover() {
    let request = || {
        Upload {
            jpeg: Arc::from([1, 2, 3]),
            kind: Kind::Movie {
                bytes: Arc::from([4, 5, 6]),
                start: 1.5,
            },
        }
        .for_peer()
        .request(uploaded(), uploaded())
        .unwrap()
    };
    let e::InputChatPhoto::InputChatUploadedPhoto(chat) = Upload::chat_request(request()) else {
        panic!()
    };
    assert!(chat.file.is_some() && chat.video.is_some());
    assert_eq!(chat.video_start_ts, Some(1.5));
    let bot = Upload::bot_request(
        request(),
        t::InputUser {
            user_id: 70,
            access_hash: 5,
        }
        .into(),
    );
    assert!(matches!(bot.bot, Some(e::InputUser::User(user)) if user.user_id == 70));
    assert!(bot.file.is_some() && bot.video.is_some() && !bot.fallback);
    assert_eq!(bot.video_start_ts, Some(1.5));
    let artwork = Upload::composed(
        Arc::from([1, 2]),
        Some(serialize_markup(19, None, &[[0, 1, 2]])),
    );
    let peer = artwork.clone().for_peer();
    assert_eq!(peer.cover(), artwork.cover());
    assert!(
        peer.request(uploaded(), None)
            .unwrap()
            .video_emoji_markup
            .is_none()
    );
    assert!(
        artwork
            .request(None, None)
            .unwrap()
            .video_emoji_markup
            .is_some()
    );
}

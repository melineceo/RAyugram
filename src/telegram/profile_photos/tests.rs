use super::*;

pub(super) fn sample(id: i64) -> Item {
    let size = |side: i32, key: &str| {
        e::PhotoSize::Size(t::PhotoSize {
            r#type: key.into(),
            w: side,
            h: side,
            size: side * 2,
        })
    };
    Arc::new(t::Photo {
        id,
        dc_id: 2,
        has_stickers: false,
        access_hash: 17,
        file_reference: vec![2, 3],
        date: 1700000000,
        sizes: vec![size(640, "x"), size(160, "s")],
        video_sizes: Some(vec![
            t::VideoSize {
                r#type: "p".into(),
                w: 160,
                h: 160,
                size: 1000,
                video_start_ts: None,
            }
            .into(),
            t::VideoSize {
                r#type: "u".into(),
                w: 800,
                h: 800,
                size: 10000,
                video_start_ts: Some(0.5),
            }
            .into(),
        ]),
    })
}
#[test]
fn account_photo_pages_use_max_id_and_ignore_empty_photos() {
    let req = list(81);
    assert!(matches!(req.user_id, e::InputUser::UserSelf));
    assert_eq!((req.max_id, req.offset, req.limit), (81, 0, 100));
    let page = e::photos::Photos::Slice(t::photos::PhotosSlice {
        count: 110,
        photos: vec![
            e::Photo::Empty(t::PhotoEmpty { id: 90 }),
            e::Photo::Photo((*sample(81)).clone()),
        ],
        users: vec![],
    });
    let Data::List {
        after,
        count,
        photos,
    } = parse_list(page.clone(), 0)
    else {
        panic!()
    };
    assert_eq!((after, count, photos.len()), (Some(81), 110, 1));
    assert!(matches!(
        parse_list(page, 81),
        Data::List { after: None, .. }
    ));
}
#[test]
fn avatar_files_select_minimum_thumbnail_full_photo_and_largest_real_video() {
    let p = sample(46);
    for (kind, key) in [
        (Kind::Image, "x"),
        (Kind::Thumbnail, "s"),
        (Kind::Video, "u"),
    ] {
        let src = source(&p, kind).unwrap();
        let e::InputFileLocation::InputPhotoFileLocation(loc) = src.location else {
            panic!()
        };
        assert_eq!(
            (
                loc.id,
                loc.access_hash,
                loc.thumb_size.as_str(),
                loc.file_reference
            ),
            (46, 17, key, vec![2, 3])
        );
    }
}
#[test]
fn primary_previous_and_public_photos_cannot_be_confused() {
    let mut change = Change {
        photo: sample(14),
        expected: Some(15),
        action: Action::SetCurrent,
    };
    assert!(write(&change, Some(12)).is_err());
    let Write::Current(req) = write(&change, Some(15)).unwrap() else {
        panic!()
    };
    assert!(
        !req.fallback
            && req.bot.is_none()
            && matches!(req.id, e::InputPhoto::Photo(t::InputPhoto { id: 14, .. }))
    );
    change.action = Action::Remove;
    let Write::Remove(req) = write(&change, Some(15)).unwrap() else {
        panic!()
    };
    assert!(matches!(
        req.id.as_slice(),
        [e::InputPhoto::Photo(t::InputPhoto { id: 14, .. })]
    ));
    change.photo = sample(15);
    let Write::Current(req) = write(&change, Some(15)).unwrap() else {
        panic!()
    };
    assert!(!req.fallback && req.bot.is_none() && matches!(req.id, e::InputPhoto::Empty));
    change.action = Action::SetCurrent;
    assert!(write(&change, Some(15)).is_err());
}
#[cfg(windows)]
#[test]
fn profile_clip_uses_real_mp4_duration() {
    assert!(duration(include_bytes!("../../ui/stories/test-h264.mp4")).unwrap() > 0.);
    assert!(duration(b"not a valid file").is_err());
}

use super::*;
use crate::{
    media::stories::test_source,
    ui::{AttachCallbacks, show_main_with_attach_callbacks},
};
use std::sync::Arc;

fn frame(ctx: &egui::Context, app: &mut RAyugramApp, events: Vec<egui::Event>) {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(380., 480.))),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        if is_open(app) {
            show(ui, app);
        } else {
            show_main_with_attach_callbacks(app, ui, AttachCallbacks::default());
        }
    });
    output.textures_delta.clear();
}

fn click(ctx: &egui::Context, app: &mut RAyugramApp, pos: Pos2) {
    for pressed in [true, false] {
        frame(
            ctx,
            app,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
        );
    }
    frame(ctx, app, vec![]);
}

#[test]
fn stale_cover_and_like_results_leave_pending_requests_intact() {
    let mut view = Viewer::default();
    let key = (5, 2);
    view.covers.insert(key, Cover::Pending(3));
    view.receive_cover(5, 2, 1, Err("late".into()));
    assert!(matches!(view.covers[&key], Cover::Pending(3)));
    view.receive_cover(5, 2, 3, Err("offline".into()));
    assert!(matches!(view.covers[&key], Cover::Failed(_)));
    view.liking.insert(key, true);
    view.liked(5, 2, false, Ok(()));
    assert_eq!(view.liking.get(&key), Some(&true));
    view.liked(5, 2, true, Ok(()));
    assert!(!view.liking.contains_key(&key));
    view.drafts.insert(key, "draft".into());
    view.writing.insert(key, "draft".into());
    view.replied(5, 2, Err("offline".into()));
    assert_eq!(view.drafts[&key], "draft");
    view.writing.insert(key, "draft".into());
    view.drafts.insert(key, "edited".into());
    view.replied(5, 2, Ok(()));
    assert_eq!(view.drafts[&key], "edited");
}

#[tokio::test]
async fn opens_real_source_from_collapsed_strip_then_advances_and_drops_stale_media() {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let pool = grammers_mtsender::SenderPool::new(
        Arc::new(grammers_session::storages::MemorySession::default()),
        1,
    );
    let client = grammers_client::Client::new(pool.handle);
    app.stories
        .push(test_source(&client, 100, false, 1, &[3, 1, 2, 3]));
    app.stories.push(test_source(&client, 200, true, 0, &[5]));
    frame(&ctx, &mut app, vec![]);
    let toggle = ctx
        .read_response(egui::Id::unique("stories-toggle"))
        .unwrap();
    click(&ctx, &mut app, toggle.rect.center());
    assert!(app.story_view.expanded);
    let avatar = ctx
        .read_response(egui::Id::unique(("expanded-story", 100_i64)))
        .unwrap();
    click(&ctx, &mut app, avatar.rect.center());
    assert!(app.story_view.ask);
    assert_eq!(app.story_view.queue[app.story_view.index], (100, 2));
    app.story_view.ask = false;
    load(&mut app);
    let token = app.story_view.token;
    let content = photo();
    app.story_view.receive(token, Ok(content.clone()));
    frame(&ctx, &mut app, vec![]);
    assert!(app.story_view.texture.is_some());
    move_by(&mut app, 1);
    assert_eq!(app.story_view.queue[app.story_view.index], (100, 3));
    app.story_view.receive(token, Ok(content.clone()));
    assert!(app.story_view.content.is_none());
    move_by(&mut app, 1);
    assert!(app.story_view.queue.is_empty());

    app.ayu.set_ghost_mode_enabled(0, true);
    open(&mut app, ARCHIVE_ROW_ID);
    assert_eq!(app.story_view.queue, [(200, 5)]);
    assert!(!app.story_view.ask);
    close(&mut app);
    assert!(app.ayu.ghost_profile(0).is_ghost_mode_active());
    managed(&mut app, 200, 0, Action::HideSource(false), Ok(()));
    assert_eq!(app.archive_story_counts(), (0, 0));
    assert!(
        !app.stories
            .iter()
            .find(|entry| entry.chat_id == 200)
            .unwrap()
            .hidden
    );
    open(&mut app, 200);
    let token = app.story_view.token;
    app.story_view.receive(token, Ok(content.clone()));
    app.account.id = 200;
    app.story_view.confirm_delete = true;
    frame(&ctx, &mut app, vec![]);
    assert!(app.story_view.pending.is_none());
    frame(
        &ctx,
        &mut app,
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }],
    );
    assert!(!app.story_view.confirm_delete);
    assert_eq!(
        app.story_view.queue.get(app.story_view.index),
        Some(&(200, 5))
    );
    managed(
        &mut app,
        200,
        5,
        Action::InProfile(true),
        Err("offline".into()),
    );
    assert!(!app.story_view.content.as_ref().unwrap().in_profile);
    managed(&mut app, 200, 5, Action::InProfile(true), Ok(()));
    assert!(app.story_view.content.as_ref().unwrap().in_profile);
    managed(&mut app, 200, 5, Action::Delete, Ok(()));
    assert!(!app.stories.iter().any(|entry| entry.chat_id == 200));
    assert!(app.story_view.queue.is_empty());
    app.ayu.disable_stories = true;
    open(&mut app, 100);
    assert!(app.story_view.queue.is_empty());
}

pub(super) fn photo() -> Content {
    Content {
        in_profile: false,
        has_sound: false,
        duration: None,
        views: None,
        reactions: None,
        has_viewers: false,
        forwards: 0,
        recent: vec![],
        channel: false,
        can_view_reactions: false,
        can_download: true,
        can_delete: false,
        media_id: 123,
        can_reply: true,
        liked: false,
        share: None,
        expire_date: 0,
        caption: crate::text::entities::TextWithEntities::plain("Photo"),
        edited: false,
        date: 1,
        media: StoryMedia::Photo(Arc::new(egui::ColorImage::filled([2, 3], Color32::WHITE))),
    }
}

use crate::text::{
    entities::{Entity, EntityKind, TextWithEntities},
    offsets::Utf16Range,
};
use egui::{
    Event, Key,
    PointerButton::{Primary, Secondary},
    pos2, vec2,
};

struct Window {
    ctx: egui::Context,
    app: RAyugramApp,
}
impl Window {
    fn new() -> Self {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.account.id = 66;
        app.account.name = "Автор".into();
        app.auth_generation = 7;
        Self { ctx, app }
    }
    fn start(&mut self, content: Content) {
        self.app.ayu.set_ghost_mode_enabled(66, true);
        open_archive(&mut self.app, 66, 9, vec![9, 8]);
        let v = &mut self.app.story_view;
        v.receive(v.token, Ok(content));
        self.settle();
    }
    fn pass(&mut self, events: Vec<Event>) {
        let mut output = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))),
                events,
                focused: true,
                ..Default::default()
            },
            |ui| {
                show(ui, &mut self.app);
            },
        );
        output.textures_delta.clear();
    }
    fn settle(&mut self) {
        for _ in 0..3 {
            self.pass(vec![]);
        }
    }
    fn pointer(&mut self, p: Pos2, b: egui::PointerButton, pressed: bool) {
        self.pass(vec![
            Event::PointerMoved(p),
            Event::PointerButton {
                pos: p,
                button: b,
                pressed,
                modifiers: Default::default(),
            },
        ]);
    }
    fn click(&mut self, x: f32, y: f32, b: egui::PointerButton) {
        for pressed in [true, false] {
            self.pointer(pos2(x, y), b, pressed);
        }
        self.settle();
    }
    fn key(&mut self, key: Key) {
        for pressed in [true, false] {
            self.pass(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Default::default(),
            }]);
        }
        self.settle();
    }
}

#[test]
fn prompt_outside_and_escape_are_strict_cancel_no_is_the_only_ordinary_path() {
    let mut w = Window::new();
    for by_key in [true, false] {
        open_archive(&mut w.app, 66, 9, vec![9]);
        w.settle();
        assert!(w.app.story_view.ask);
        if by_key {
            w.key(Key::Escape);
        } else {
            w.click(75., 150., Primary);
        }
        assert!(!is_open(&w.app));
        assert!(!w.app.ayu.ghost_profile(66).is_ghost_mode_active());
    }
    open_archive(&mut w.app, 66, 9, vec![9]);
    w.settle();
    w.click(468., 350., Primary);
    assert!(showing_media(&w.app));
    assert!(!w.app.ayu.ghost_profile(66).is_ghost_mode_active());
    close(&mut w.app);
    open_archive(&mut w.app, 66, 9, vec![9]);
    w.settle();
    w.click(526., 350., Primary);
    assert!(w.app.story_view.temporary_ghost && showing_media(&w.app));
    assert!(w.app.ayu.ghost_profile(66).is_ghost_mode_active());
    managed(&mut w.app, 66, 9, Action::Delete, Err("offline".into()));
    assert!(showing_media(&w.app));
    assert!(w.app.ayu.ghost_profile(66).is_ghost_mode_active());
    managed(&mut w.app, 66, 9, Action::Delete, Ok(()));
    assert!(!is_open(&w.app));
    assert!(!w.app.ayu.ghost_profile(66).is_ghost_mode_active());
}

#[test]
fn expanded_caption_elides_the_link_under_show_more_and_escape_only_collapses_it() {
    let mut w = Window::new();
    let mut data = photo();
    let text = "12345\n123456789012345678901234567890123\nthird\nfourth\nfifth".to_owned();
    data.caption = TextWithEntities {
        text,
        entities: vec![Entity::new(
            EntityKind::TextUrl {
                url: "https://example.invalid/".into(),
            },
            Utf16Range::new(6, 33),
        )],
    };
    w.start(data);
    w.click(486., 514., Primary);
    assert!(w.app.story_view.caption.full);
    assert!(w.app.extras.confirm_url.is_none());
    assert!(!w.app.story_view.was_running);
    w.key(Key::Escape);
    assert!(is_open(&w.app) && !w.app.story_view.caption.full);
    w.key(Key::ArrowRight);
    assert!(w.app.story_view.content.is_none());
    assert_eq!(w.app.story_view.index, 1);
    w.key(Key::Escape);
    assert!(!is_open(&w.app));
}
#[test]
fn a_hold_temporarily_pauses_a_tap_on_the_image_never_changes_the_index() {
    let mut w = Window::new();
    w.start(photo());
    let center = pos2(400., 270.);
    w.pointer(center, Primary, true);
    assert!(w.app.story_view.pressed);
    assert!(!w.app.story_view.was_running);
    w.pointer(center, Primary, false);
    assert!(!w.app.story_view.pressed);
    assert_eq!(w.app.story_view.index, 0);
    w.click(577., 300., Primary);
    assert_eq!(w.app.story_view.index, 1);
    assert!(w.app.story_view.texture.is_none());
    assert!(w.app.story_view.content.is_none());
}

#[test]
fn header_primary_opens_short_info_and_context_and_footer_use_the_story_menu() {
    let mut w = Window::new();
    w.start(photo());
    w.click(286., 47., Primary);
    assert!(w.app.story_view.viewer_card);
    w.key(Key::Escape);
    assert!(is_open(&w.app) && !w.app.story_view.viewer_card);
    w.click(311., 47., Secondary);
    assert!(w.app.story_view.actions);
    assert!(!w.app.story_view.viewer_card);
    w.key(Key::Escape);
    assert!(is_open(&w.app) && !w.app.story_view.actions);
    // The story viewer is the exception to hover-opening the media dropdown.
    w.pass(vec![Event::PointerMoved(pos2(777., 573.))]);
    w.settle();
    assert!(!w.app.story_view.actions);
    w.click(777., 573., Primary);
    assert!(w.app.story_view.actions);
    w.key(Key::Escape);
    assert!(is_open(&w.app) && !w.app.story_view.actions);
}

#[test]
fn two_top_pins_then_day_groups_and_account_bound_results() {
    let mut w = Window::new();
    let today = 1780319400;
    open_grouped_archive(
        &mut w.app,
        66,
        9,
        vec![
            (1, today - 5 * 86400),
            (2, today - 4 * 86400),
            (9, today),
            (8, today),
            (7, today - 86400),
        ],
        2,
        &Default::default(),
    );
    let v = &mut w.app.story_view;
    assert_eq!(v.day_range(), 2..4);
    let right = Target {
        account: 66,
        generation: 7,
        peer: 66,
        id: 9,
        token: 91,
    };
    assert!(v.matches(right));
    assert!(!v.matches(Target {
        account: 72,
        ..right
    }));
    assert!(!v.matches(Target {
        generation: 8,
        ..right
    }));
    assert!(!v.matches(Target { peer: 99, ..right }));
    assert!(!v.matches(Target { id: 8, ..right }));
    v.index = 0;
    assert_eq!(v.day_range(), 0..2);
    v.index = 4;
    assert_eq!(v.day_range(), 4..5);
    assert!(!right.matches(66, 8));
    assert!(!right.matches(91, 7));
    assert!(right.matches(66, 7));
}

#[test]
fn story_actions_respect_owner_moderator_copy_and_export_permissions() {
    use super::menu::Item::*;
    let mut w = Window::new();
    let mut c = photo();
    c.in_profile = true;
    w.start(c);
    let v = &mut w.app.story_view;
    assert_eq!(
        v.choices(true, false),
        [Profile(false), Copy(false), Delete, Save]
    );
    let c = v.content.as_mut().unwrap();
    c.can_download = false;
    assert_eq!(v.choices(false, false), [Report]);
    v.content.as_mut().unwrap().can_delete = true;
    assert_eq!(v.choices(false, true), [Delete, Stats, Report]);
}

#[test]
fn clicking_outside_a_menu_or_the_viewers_list_consumes_the_click() {
    let mut w = Window::new();
    let mut c = photo();
    c.views = Some(25);
    c.has_viewers = true;
    w.start(c);
    w.click(311., 47., Secondary);
    assert!(w.app.story_view.actions);
    w.click(400., 552., Primary);
    assert!(!w.app.story_view.actions);
    assert!(!w.app.story_view.audience.open);
    w.click(400., 552., Primary);
    assert!(w.app.story_view.audience.open);
    w.click(286., 47., Primary);
    assert!(!w.app.story_view.audience.open);
    assert!(!w.app.story_view.viewer_card);
    assert_eq!(w.app.story_view.index, 0);
    w.app.story_view.queue[0].0 = 77;
    let c = w.app.story_view.content.as_mut().unwrap();
    c.channel = true;
    c.can_reply = false;
    w.settle();
    w.click(311., 47., Secondary);
    assert!(w.app.story_view.actions);
    w.click(516., 576., Primary);
    assert!(!w.app.story_view.actions);
    assert!(w.app.story_view.liking.is_empty());
    w.click(516., 576., Primary);
    assert_eq!(w.app.story_view.liking.get(&(77, 9)), Some(&true));
}

#[test]
fn download_arrow_and_save_as_use_the_same_cancellable_catalog_and_ignore_stale_events() {
    use crate::storage::downloads::tests::Temp;
    let dir = Temp::new();
    let mut w = Window::new();
    w.start(photo());
    let (sender, mut rx) = crate::telegram::TelegramHandle::capture();
    w.app.worker = Some(sender);
    let catalog = dir.manager(66);
    w.app.downloads = Some(catalog.clone());
    w.app.settings.downloads.ask = false;
    let key = (66, 9);
    let path = dir.0.join("photo.jpg");
    let mut received = || {
        while let Ok(cmd) = rx.try_recv() {
            if let Command::SaveStory {
                target,
                media_id,
                preferences,
                ticket,
            } = cmd
            {
                assert_eq!((target.peer, target.id), key);
                assert_eq!(media_id, 123);
                return Some((target, preferences.ask, ticket));
            }
        }
        None
    };
    w.click(731., 573., Primary);
    let (target, ask, first) = received().expect("arrow");
    assert!(!ask);
    first.begin(path.clone(), Some(400));
    first.update(50);
    w.click(731., 573., Primary);
    assert!(received().is_none());
    let rows = catalog.list().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].received(), 50);
    rows[0].cancel();
    assert!(
        first
            .publish(&path, false, || panic!("cancelled"))
            .unwrap()
            .is_none()
    );
    drop(first);
    save::saved(&mut w.app, target, Ok(None));
    assert!(catalog.list().unwrap().is_empty());
    save::begin(&mut w.app, key, true);
    let (next, ask, _second) = received().unwrap();
    assert!(ask);
    save::saved(&mut w.app, target, Err("late".into()));
    assert!(w.app.story_view.saving.notice.is_none());
    save::saved(&mut w.app, next, Ok(Some((path, None))));
    assert!(w.app.story_view.saving.notice.is_some());
    w.app.story_view.content.as_mut().unwrap().can_download = false;
    save::begin(&mut w.app, key, true);
    assert!(received().is_none());
}

#[cfg(windows)]
#[tokio::test]
async fn streaming_failure_retries_current_story_once_without_read_or_save() {
    use crate::telegram::media_view::{PlaybackSource, stream::Stream};
    let mut w = Window::new();
    w.start(photo());
    let (sender, mut rx) = crate::telegram::TelegramHandle::capture();
    w.app.worker = Some(sender);
    let stream = Stream::listen(20, "video/mp4", "mp4", |_| {
        std::future::ready(Ok(Arc::new(vec![0; 20])))
    })
    .await
    .unwrap();
    let v = &mut w.app.story_view;
    v.content.as_mut().unwrap().media = StoryMedia::Video(PlaybackSource::Stream(Arc::new(stream)));
    v.error = Some("test".into());
    v.paused = true;
    v.marked = true;
    v.elapsed = 12.;
    w.settle();
    let mut attempts = 0;
    while let Ok(cmd) = rx.try_recv() {
        match cmd {
            Command::ViewStory {
                target,
                stream,
                archive,
            } => {
                attempts += 1;
                assert!(!stream && archive);
                assert_eq!((target.peer, target.id), (66, 9));
            }
            Command::SaveStory { .. } | Command::ReadStory { .. } => {
                panic!("unexpected side effect")
            }
            _ => (),
        }
    }
    assert_eq!(attempts, 1);
    let v = &mut w.app.story_view;
    assert!(v.paused && v.marked);
    v.receive(v.token, Err("test".into()));
    w.settle();
    assert_eq!(w.app.story_view.index, 0);
    assert!(w.app.story_view.error.is_some());
    assert!(rx.try_recv().is_err());
}

#[test]
fn native_failure_fits_in_the_story_and_retry_retains_pause_and_seen_state() {
    let mut w = Window::new();
    w.start(photo());
    let v = &mut w.app.story_view;
    v.error = Some("Не удалось воспроизвести видео. ".repeat(14));
    v.marked = true;
    v.paused = true;
    let token = v.token;
    w.settle();
    let mut out = w.ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))),
            focused: true,
            ..Default::default()
        },
        |ui| {
            show(ui, &mut w.app);
        },
    );
    let card = Layout::new(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))).card;
    let mut at = None;
    let mut wrapped = false;
    for shape in &out.shapes {
        if let egui::Shape::Text(t) = &shape.shape {
            let text = t.galley.job.text.as_str();
            let bounds = t.galley.rect.translate(t.pos.to_vec2());
            if text == "Повторить" {
                assert_eq!(t.galley.rows.len(), 1);
                assert!(card.contains_rect(bounds));
                at = Some(bounds.center());
            } else if text.starts_with("Не удалось") {
                assert!(
                    t.galley.rows.len() > 1 && card.contains_rect(bounds),
                    "{bounds:?}"
                );
                wrapped = true;
            }
        }
    }
    out.textures_delta.clear();
    assert!(wrapped);
    let at = at.unwrap();
    w.click(at.x, at.y, Primary);
    let v = &w.app.story_view;
    assert_ne!(v.token, token);
    assert!(
        v.error.is_none() && v.paused && v.marked,
        "error={:?}, paused={}, marked={}",
        v.error,
        v.paused,
        v.marked
    );
}

impl Window {
    fn receive_photo(&mut self) {
        let v = &mut self.app.story_view;
        v.receive(v.token, Ok(photo()));
        self.settle();
    }

    fn current(&self) -> (i64, i32) {
        let v = &self.app.story_view;
        v.queue[v.index]
    }
}

#[tokio::test]
async fn strip_remembers_last_segment_on_both_arrows_and_sibling_previews() {
    let pool = grammers_mtsender::SenderPool::new(
        Arc::new(grammers_session::storages::MemorySession::default()),
        1,
    );
    let client = grammers_client::Client::new(pool.handle);
    let mut w = Window::new();
    w.app.stories = vec![
        test_source(&client, 101, false, 1, &[1, 2, 3]),
        test_source(&client, 102, false, 5, &[4, 5]),
        test_source(&client, 103, true, 2, &[8, 9]),
        test_source(&client, 104, false, 6, &[6, 7, 8]),
    ];
    w.app.ayu.set_ghost_mode_enabled(66, true);
    let (sender, mut rx) = crate::telegram::TelegramHandle::capture();
    w.app.worker = Some(sender);
    open_from_strip(&mut w.app, 101);
    w.receive_photo();
    assert_eq!(
        w.app.story_view.queue,
        [(101, 1), (101, 2), (101, 3), (104, 6), (104, 7), (104, 8)]
    );
    assert_eq!(w.current(), (101, 2));
    let next = egui::Id::unique(("story-sibling", 104_i64));
    let sibling = w.ctx.read_response(next).unwrap().rect;
    assert_eq!(sibling.left_top(), pos2(609., 122.));
    assert_eq!(sibling.size(), vec2(200., 356.));
    assert!(w.app.story_view.covers.contains_key(&(104, 7)));

    // Only the active media owns the context menu. Neither a side arrow, a
    // sibling preview nor the dark background can offer its destructive actions.
    for p in [
        pos2(223., 301.),
        pos2(577., 301.),
        pos2(698., 302.),
        pos2(59., 99.),
    ] {
        w.click(p.x, p.y, Secondary);
        assert!(!w.app.story_view.actions);
        assert_eq!(w.current(), (101, 2));
    }
    w.click(577., 300., Primary);
    assert_eq!(w.current(), (101, 3));
    w.receive_photo();
    w.pointer(pos2(696., 300.), Primary, true);
    assert_eq!(w.current(), (104, 7));
    w.pointer(pos2(696., 300.), Primary, false);
    w.receive_photo();
    assert!(w.app.story_view.covers.contains_key(&(101, 3)));
    assert_eq!(w.app.story_view.covers.len(), 2);
    w.key(Key::ArrowRight);
    w.receive_photo();
    assert_eq!(w.current(), (104, 8));

    w.app.stories[0].mark_read(3);
    w.app.refresh_story_counts();
    assert_eq!(w.current(), (104, 8));
    assert_eq!(w.app.story_view.queue[0], (101, 1));
    w.click(80., 300., Primary);
    assert_eq!(w.current(), (101, 3));
    w.receive_photo();
    w.click(577., 300., Primary);
    assert_eq!(w.current(), (104, 8));
    w.key(Key::ArrowLeft);
    w.key(Key::ArrowLeft);
    w.key(Key::ArrowLeft);
    assert_eq!(w.current(), (101, 3));
    w.receive_photo();
    while let Ok(command) = rx.try_recv() {
        assert!(!matches!(
            command,
            Command::ReadStory { .. } | Command::ManageStory { .. }
        ));
    }
    close(&mut w.app);
    assert!(w.app.story_view.covers.is_empty());

    // Opening a profile directly must not inherit the previous feed.
    open(&mut w.app, 104);
    assert_eq!(w.current(), (104, 7));
    assert_eq!(w.app.story_view.queue, [(104, 6), (104, 7), (104, 8)]);
    w.app.refresh_story_counts();
    assert_eq!(w.app.story_view.queue.len(), 3);
}

#[tokio::test]
async fn live_strip_expiry_rebuilds_targets_without_marking_another_author_read() {
    let pool = grammers_mtsender::SenderPool::new(
        Arc::new(grammers_session::storages::MemorySession::default()),
        1,
    );
    let client = grammers_client::Client::new(pool.handle);
    let mut w = Window::new();
    w.app.stories = vec![
        test_source(&client, 100, false, 0, &[1, 2, 3]),
        test_source(&client, 200, false, 0, &[4, 5]),
    ];
    let (sender, mut rx) = crate::telegram::TelegramHandle::capture();
    w.app.worker = Some(sender);
    open_from_strip(&mut w.app, 100);
    w.settle();
    assert!(w.app.story_view.ask);
    w.click(468., 350., Primary);
    w.receive_photo();
    w.app.story_view.paused = true;
    w.app.story_view.elapsed = 0.0;
    w.click(696., 300., Primary);
    assert_eq!(w.current(), (200, 4));
    w.receive_photo();
    w.app.story_view.elapsed = 0.3;
    w.settle();
    let mut seen = Vec::new();
    while let Ok(command) = rx.try_recv() {
        if let Command::ReadStory {
            account,
            generation,
            peer,
            max_id,
            stealth_until: None,
        } = command
        {
            seen.push((account, generation, peer, max_id));
        }
    }
    assert_eq!(seen, [(66, 7, 200, 4)]);
    w.app.stories[0].update(&grammers_tl_types::types::StoryItemDeleted { id: 1 }.into());
    w.app.stories[1].mark_read(4);
    w.app
        .stories
        .insert(0, test_source(&client, 300, false, 1, &[1, 2]));
    w.app
        .stories
        .push(test_source(&client, 400, false, 2, &[1, 2]));
    refresh_sources(&mut w.app);
    assert_eq!(
        w.app.story_view.queue,
        [(300, 1), (300, 2), (100, 2), (100, 3), (200, 4), (200, 5)]
    );
    assert_eq!(w.current(), (200, 4));
    w.settle();
    w.click(80., 300., Primary);
    assert_eq!(w.current(), (100, 2));
    w.receive_photo();
    w.app.stories[1].update(&grammers_tl_types::types::StoryItemDeleted { id: 2 }.into());
    w.app.refresh_story_counts();
    assert!(!is_open(&w.app));
    while let Ok(command) = rx.try_recv() {
        assert!(!matches!(command, Command::ReadStory { .. }));
    }
}

#[tokio::test]
async fn anonymous_requires_a_verified_active_interval_and_local_ghost_remains_independent() {
    use crate::telegram::{clock::server_time, stories::stealth::Mode};
    let pool = grammers_mtsender::SenderPool::new(
        Arc::new(grammers_session::storages::MemorySession::default()),
        1,
    );
    let client = grammers_client::Client::new(pool.handle);
    let mut w = Window::new();
    w.app.account.premium = true;
    let (sender, mut rx) = crate::telegram::TelegramHandle::capture();
    w.app.worker = Some(sender);
    w.app
        .stories
        .push(test_source(&client, 102, false, 0, &[9, 10]));
    let command = source_menu::Choice::Anonymous;
    let mut activate = |w: &mut Window| {
        source_menu::perform(&mut w.app, 102, command);
        w.settle();
        assert!(is_open(&w.app) && !showing_media(&w.app));
        let button = w
            .ctx
            .read_response(egui::Id::unique("story-stealth-action"))
            .expect("premium action")
            .rect;
        assert_eq!(button.size(), vec2(344., 42.));
        w.click(button.center().x, button.center().y, Primary);
        w.click(button.center().x, button.center().y, Primary);
        let mut pending = vec![];
        while let Ok(c) = rx.try_recv() {
            match c {
                Command::ActivateStoryStealth(target) => pending.push(target),
                Command::ViewStory { .. } | Command::ReadStory { .. } => {
                    panic!("opened before server confirmation")
                }
                _ => {}
            }
        }
        assert_eq!(pending.len(), 1);
        pending[0]
    };
    let old = activate(&mut w);
    w.key(Key::Escape);
    assert!(!is_open(&w.app));
    let target = activate(&mut w);
    let mode = Mode {
        active_until: server_time() + 60,
        cooldown_until: server_time() + 180,
    };
    stealth_received(&mut w.app, Some(old.token), Ok(mode));
    w.settle();
    assert!(w.app.story_view.stealth.visible());
    stealth_received(&mut w.app, Some(target.token), Err("offline".into()));
    w.settle();
    assert!(w.app.story_view.stealth.visible());
    assert!(w.app.story_view.queue.is_empty());
    w.key(Key::Escape);
    let target = activate(&mut w);
    stealth_received(&mut w.app, Some(target.token), Ok(mode));
    w.settle();
    assert_eq!(w.current(), (102, 9));
    assert!(w.app.story_view.ask);
    assert!(!w.app.ayu.ghost_profile(66).is_ghost_mode_active());
    w.click(468., 350., Primary);
    assert!(showing_media(&w.app));
    w.receive_photo();
    stealth_received(
        &mut w.app,
        None,
        Ok(Mode {
            active_until: 0,
            ..mode
        }),
    );
    w.settle();
    assert!(!is_open(&w.app));
    assert!(!w.app.ayu.ghost_profile(66).is_ghost_mode_active());

    source_menu::perform(&mut w.app, 102, command);
    w.settle();
    let button = w
        .ctx
        .read_response(egui::Id::unique("story-stealth-action"))
        .unwrap()
        .rect;
    w.click(button.center().x, button.center().y, Primary);
    assert!(!is_open(&w.app));
    while let Ok(command) = rx.try_recv() {
        assert!(!matches!(
            command,
            Command::ActivateStoryStealth(_) | Command::ReadStory { .. }
        ));
    }
}

#[tokio::test]
async fn source_menu_rechecks_permissions_and_routes_only_the_selected_action() {
    use source_menu::{Choice::*, perform};
    let pool = grammers_mtsender::SenderPool::new(
        Arc::new(grammers_session::storages::MemorySession::default()),
        1,
    );
    let client = grammers_client::Client::new(pool.handle);
    let mut w = Window::new();
    let (sender, mut rx) = crate::telegram::TelegramHandle::capture();
    w.app.worker = Some(sender);
    let mut own = test_source(&client, 66, false, 5, &[5]);
    own.is_self = true;
    w.app.stories = vec![own, test_source(&client, 101, false, 0, &[2])];
    perform(&mut w.app, 66, Hide(true));
    perform(&mut w.app, 101, Hide(false));
    perform(&mut w.app, 101, Archive);
    perform(&mut w.app, 66, Anonymous);
    assert!(rx.try_recv().is_err() && !is_open(&w.app));
    perform(&mut w.app, 101, Hide(true));
    assert!(matches!(
        rx.try_recv(),
        Ok(Command::ManageStory {
            account: 66,
            generation: 7,
            peer: 101,
            story: 0,
            action: Action::HideSource(true)
        })
    ));
    assert!(!w.app.stories[1].hidden);
    managed(&mut w.app, 101, 0, Action::HideSource(true), Ok(()));
    assert_eq!(w.app.archive_story_counts(), (1, 1));
    perform(&mut w.app, 101, Hide(false));
    assert!(rx.try_recv().is_err());
    w.app.show_archive = true;
    perform(&mut w.app, 101, Hide(false));
    assert!(matches!(
        rx.try_recv(),
        Ok(Command::ManageStory {
            peer: 101,
            action: Action::HideSource(false),
            ..
        })
    ));
    w.app.show_archive = false;
    perform(&mut w.app, 66, Published);
    assert_eq!(w.app.peer_info.chat, Some(66));
    assert!(!is_open(&w.app));
}

#[tokio::test]
async fn anonymous_view_carries_the_verified_deadline_to_the_worker() {
    use crate::telegram::{clock::server_time, stories::stealth::Mode};

    let pool = grammers_mtsender::SenderPool::new(
        Arc::new(grammers_session::storages::MemorySession::default()),
        1,
    );
    let client = grammers_client::Client::new(pool.handle);
    let mut w = Window::new();
    let (sender, mut rx) = crate::telegram::TelegramHandle::capture();
    w.app.worker = Some(sender);
    w.app.account.premium = true;
    w.app
        .stories
        .push(test_source(&client, 104, false, 0, &[11]));
    let active_until = server_time() + 120;
    stealth_received(
        &mut w.app,
        None,
        Ok(Mode {
            active_until,
            cooldown_until: active_until + 500,
        }),
    );
    source_menu::perform(&mut w.app, 104, source_menu::Choice::Anonymous);
    w.settle();
    assert!(w.app.story_view.ask);
    w.click(468., 350., Primary);
    w.receive_photo();
    mark(&mut w.app);
    let mut deadlines = vec![];
    while let Ok(c) = rx.try_recv() {
        if let Command::ReadStory {
            peer: 104,
            max_id: 11,
            stealth_until,
            ..
        } = c
        {
            deadlines.push(stealth_until);
        }
    }
    assert_eq!(deadlines, [Some(active_until)]);
    close(&mut w.app);
    assert!(!is_open(&w.app));
    assert!(w.app.story_view.stealth.read_deadline(&w.app).is_none());
}

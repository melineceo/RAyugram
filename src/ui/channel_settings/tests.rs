use super::*;
use crate::telegram::group_admin::Group;
use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape};
use grammers_session::types::{PeerAuth, PeerId, PeerRef};

mod boost_request;
mod archive_grid;
mod invite;

fn sample_manage() -> Manage {
    Manage {
        peer: PeerRef {
            id: PeerId::channel_unchecked(42),
            auth: PeerAuth::default(),
        },
        group: Some(Group {
            topics: None,
            history_hidden: None,
            restrictions: None,
            permission_locks: Default::default(),
            reactions: None,
            paid_reactions: Some(false),
            appearance: false,
            can_set_stickers: false,
            welcome: Some(false),
            invites: true,
            invite_count: Some(1),
            join_requests: 0,
            admins: Some(6),
            view_admins: true,
            members: Some(39),
            view_members: true,
            removed: Some(225),
            exceptions: None,
            paid_available: false,
            view_removed: true,
            community: Some(None),
            linked_peer: None,
        }),
        title: "Тестовый канал".into(),
        about: "Описание канала".into(),
        info: true,
        broadcast: true,
        signatures: false,
        profiles: false,
        autotranslation: Some(true),
        autotranslation_level: 3,
        level: 3,
        can_post: true,

        usernames: Default::default(),
        primary_invite: None,
        all_invites: Some(1),
        join_to_write: None,
        join_request: false,
        apply_join_request_to_invites: false,
        has_location: false,
        forum: false,
        topics_min_members: 200,
        name_color: None,
        profile_color: None,
        name_colors: Vec::new(),
        profile_colors: Vec::new(),
        creator: true,
        protected: false,
        public_name: "test_fixture".into(),
        edit_type: true,
        discussion: Some(crate::telegram::channel_settings::discussion::Group {
            title: "Группа обсуждения".into(),
            peer: PeerRef {
                id: PeerId::channel_unchecked(21),
                auth: PeerAuth::default(),
            },
            raw: None,
            forum: false,
            username: None,
            hidden: false,
        }),
        edit_discussion: true,
        direct_price: Some(0),
        charge: crate::telegram::channel_settings::Charge {
            max: 35_000,
            ..Default::default()
        },
        photo: None,
    }
}

#[test]
fn channel_settings_keep_direct_price_draft_and_restore_it_on_escape() {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let mut channel = crate::app::test_dialog(-1_000_000_000_042);
    channel.broadcast = true;
    app.selected_chat = Some(channel.id);
    open(&mut app, &channel, Mode::Manage);
    let panel = app.channel_settings.0.as_mut().unwrap();
    panel.error = None;
    let data = sample_manage();
    panel.changes = Some((data.clone(), data));
    fn frame(ctx: &egui::Context, app: &mut RAyugramApp, events: Vec<Event>) -> egui::FullOutput {
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960., 1048.))),
                events,
                ..Default::default()
            },
            |ui| show(ui, app),
        );
        output.textures_delta.clear();
        output
    }
    frame(&ctx, &mut app, vec![]);
    let output = frame(&ctx, &mut app, vec![]);
    let label = |expected| {
        output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                Shape::Text(text) if text.galley.job.text == expected => {
                    Some(text.galley.rect.translate(text.pos.to_vec2()).center())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("Пропущена строка {expected}"))
    };
    for expected in [
        "Редактировать канал",
        "Тип канала",
        "Группа обсуждения",
        "Переводить сообщения",
        "Подписчики",
        "Чёрный список",
        "225",
        "Партнёрские программы",
        "Добавить канал в сообщество",
    ] {
        label(expected);
    }
    let pos = label("Сообщения каналу");
    for pressed in [true, false] {
        frame(
            &ctx,
            &mut app,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
    let panel = app.channel_settings.0.as_mut().unwrap();
    assert_eq!(panel.group.screen, group::Screen::Direct);
    let (original, draft) = panel.changes.as_mut().unwrap();
    draft.direct_price = Some(-1);
    assert_eq!(
        crate::telegram::channel_settings::Changes::between(original, draft).direct_price,
        Some(-1)
    );
    // Let egui register the newly visible modal as the top layer.
    frame(&ctx, &mut app, vec![]);
    frame(
        &ctx,
        &mut app,
        vec![Event::Key {
            key: Key::Escape,
            physical_key: Some(Key::Escape),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    let panel = app.channel_settings.0.as_ref().unwrap();
    assert_eq!(panel.group.screen, group::Screen::Main);
    let (original, draft) = panel.changes.as_ref().unwrap();
    assert!(crate::telegram::channel_settings::Changes::between(original, draft).is_empty());
}

#[test]
fn type_dialog_matches_broadcast_rules_and_keeps_edits_in_parent_until_commit() {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let mut chat = crate::app::test_dialog(-1_000_000_000_042);
    chat.broadcast = true;
    app.selected_chat = Some(chat.id);
    open(&mut app, &chat, Mode::Manage);
    let panel = app.channel_settings.0.as_mut().unwrap();
    let data = sample_manage();
    panel.error = None;
    panel.changes = Some((data.clone(), data));
    let frame = |app: &mut RAyugramApp, events: Vec<Event>| {
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960., 1048.))),
                events,
                ..Default::default()
            },
            |ui| show(ui, app),
        );
        out.textures_delta.clear();
        out
    };
    let location = |out: &egui::FullOutput, s: &str| {
        out.shapes.iter().find_map(|shape| match &shape.shape {
            Shape::Text(t) if t.galley.job.text == s => {
                Some(t.galley.rect.translate(t.pos.to_vec2()).center())
            }
            _ => None,
        })
    };
    let click = |app: &mut RAyugramApp, s: &str, button: PointerButton| {
        for _ in 0..3 {
            frame(app, vec![]);
        }
        let out = frame(app, vec![]);
        let pos = location(&out, s).unwrap_or_else(|| panic!("no {s}"));
        for pressed in [true, false] {
            frame(
                app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        button,
                        pos,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
    };
    click(&mut app, "Тип канала", PointerButton::Secondary);
    assert_eq!(
        app.channel_settings.0.as_ref().unwrap().group.screen,
        group::Screen::Main
    );
    click(&mut app, "Тип канала", PointerButton::Primary);
    frame(&mut app, vec![]);
    let out = frame(&mut app, vec![]);
    assert!(location(&out, "Заявки на вступление").is_none());
    let prefix = location(&out, "t.me/").unwrap();
    let username = location(&out, "test_fixture").unwrap();
    assert!(
        (prefix.y - username.y).abs() < 1.6,
        "prefix {prefix:?}, username {username:?}"
    );
    click(&mut app, "Запретить копирование", PointerButton::Secondary);
    assert!(
        !app.channel_settings
            .0
            .as_ref()
            .unwrap()
            .changes
            .as_ref()
            .unwrap()
            .1
            .protected
    );
    click(&mut app, "Запретить копирование", PointerButton::Primary);
    click(&mut app, "Отмена", PointerButton::Primary);
    let p = app.channel_settings.0.as_ref().unwrap();
    assert_eq!(p.group.screen, group::Screen::Main);
    assert!(!p.changes.as_ref().unwrap().1.protected);
    click(&mut app, "Тип канала", PointerButton::Primary);
    click(&mut app, "Запретить копирование", PointerButton::Primary);
    click(&mut app, "Сохранить", PointerButton::Primary);
    let p = app.channel_settings.0.as_ref().unwrap();
    assert_eq!(p.group.screen, group::Screen::Main);
    let (original, draft) = p.changes.as_ref().unwrap();
    assert!(!original.protected && draft.protected);
    assert!(p.pending.is_none());
    click(&mut app, "Тип канала", PointerButton::Primary);
    click(&mut app, "Частный канал", PointerButton::Primary);
    frame(&mut app, vec![]);
    let out = frame(&mut app, vec![]);
    assert!(location(&out, "Заявки на вступление").is_some());
    assert!(location(&out, "t.me/").is_none());
    click(&mut app, "Отмена", PointerButton::Primary);
    let (_, draft) = app
        .channel_settings
        .0
        .as_ref()
        .unwrap()
        .changes
        .as_ref()
        .unwrap();
    assert_eq!(draft.public_name, "test_fixture");
}

// Click the actual controls so layout drift and overlapping targets are
// caught along with state changes. Never install a network worker here.
struct Management {
    ctx: egui::Context,
    app: RAyugramApp,
}
impl Management {
    fn group() -> Self {
        use crate::telegram::group_admin::Topics;
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let mut chat = crate::app::test_dialog(-42);
        chat.broadcast = false;
        app.selected_chat = Some(chat.id);
        open(&mut app, &chat, Mode::Manage);
        let p = app.channel_settings.0.as_mut().unwrap();
        p.error = None;
        let mut data = sample_manage();
        data.peer.id = PeerId::chat_unchecked(42);
        data.broadcast = false;
        data.title = "Testa".into();
        data.about.clear();
        data.public_name.clear();
        data.discussion = None;
        data.direct_price = None;
        data.autotranslation = None;
        data.topics_min_members = 0;
        let g = data.group.as_mut().unwrap();
        g.history_hidden = Some(true);
        g.topics = Some(Topics::Disabled);
        g.paid_reactions = None;
        g.view_removed = false;
        g.community = None;
        p.changes = Some((data.clone(), data));
        Self { ctx, app }
    }
    fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
        let mut out = self.ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960., 1048.))),
                events,
                ..Default::default()
            },
            |ui| {
                // The caption occupies 24 px outside the body seen by settings.
                let mut body = ui.max_rect();
                body.min.y += 24.;
                ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                    if let Some(id)=self.app.peer_info.chat
                        && profile_stories(ui,&mut self.app,id,false){return;}
                    show(ui, &mut self.app)
                });
            },
        );
        out.textures_delta.clear();
        out
    }
    fn at(&mut self, s: &str) -> Option<Pos2> {
        // Centered areas recalculate their available height as the content grows.
        for _ in 0..12 {
            self.frame(vec![]);
        }
        self.frame(vec![])
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                Shape::Text(t) if t.galley.job.text == s => {
                    Some(t.galley.rect.translate(t.pos.to_vec2()).center())
                }
                _ => None,
            })
    }
    fn point(&mut self, pos: Pos2, button: PointerButton) {
        for pressed in [true, false] {
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    button,
                    pos,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
    }
    fn click(&mut self, s: &str) {
        let pos = self.at(s).unwrap_or_else(|| {
            let visible = self
                .frame(vec![])
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    Shape::Text(t) => Some(t.galley.job.text.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            panic!("missing {s} in {visible:?}");
        });
        self.point(pos, PointerButton::Primary);
    }
    fn escape(&mut self) {
        self.frame(vec![]);
        for pressed in [true, false] {
            self.frame(vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }
    }
    fn panel(&self) -> &Panel {
        self.app.channel_settings.0.as_ref().unwrap()
    }
    fn group_data(&self) -> &Group {
        self.panel()
            .changes
            .as_ref()
            .unwrap()
            .1
            .group
            .as_ref()
            .unwrap()
    }
}

#[test]
fn history_has_independent_warning_and_legacy_limit_and_never_commits_on_escape() {
    let mut w = Management::group();
    let row = "История для новых участников";
    w.click(row);
    assert!(
        w.at("Новые участники будут видеть не больше 100 последних сообщений.")
            .is_some()
    );
    let pos = w.at("Видна").unwrap();
    assert!((pos.y - 477.).abs() < 2., "{pos:?}");
    w.point(pos, PointerButton::Secondary);
    w.point(egui::pos2(712., 500.), PointerButton::Primary);
    assert_eq!(w.panel().group.screen, group::Screen::History);
    w.click("Новые участники будут видеть полную историю сообщений.");
    w.escape();
    w.click("Назад");
    w.click("Отмена");
    w.escape();
    w.click("Отмена");
    w.click("Всё равно закрыть");
    assert_eq!(w.group_data().history_hidden, Some(true));
    assert_eq!(w.panel().group.screen, group::Screen::Main);
    w.click(row);
    w.click("Видна");
    w.click("Сохранить");
    assert_eq!(w.group_data().history_hidden, Some(false));
    assert_eq!(
        w.panel()
            .changes
            .as_ref()
            .unwrap()
            .0
            .group
            .as_ref()
            .unwrap()
            .history_hidden,
        Some(true)
    );
    assert!(w.panel().pending.is_none());
}

#[test]
fn topics_preserve_layout_while_toggling_and_preserve_hidden_history_draft() {
    use crate::telegram::group_admin::Topics;
    let mut w = Management::group();
    w.click("Темы");
    let p = w.at("Включить темы").unwrap();
    assert!((p.y - 611.).abs() < 2., "{p:?}");
    w.point(p, PointerButton::Secondary);
    assert!(w.at("Вкладки").is_none());
    w.click("Включить темы");
    let list = w.at("Список").unwrap();
    assert!(
        (list.x - 566.).abs() < 2. && (list.y - 695.).abs() < 2.,
        "{list:?}"
    );
    w.click("Список");
    w.click("Включить темы");
    w.click("Включить темы");
    w.click("Сохранить");
    assert!(w.at("История для новых участников").is_none());
    assert_eq!(w.group_data().topics, Some(Topics::List));
    assert_eq!(w.group_data().history_hidden, Some(true));
    assert_eq!(
        w.panel()
            .changes
            .as_ref()
            .unwrap()
            .0
            .group
            .as_ref()
            .unwrap()
            .topics,
        Some(Topics::Disabled)
    );
    w.click("Темы");
    w.click("Вкладки");
    w.click("Отмена");
    assert_eq!(w.group_data().topics, Some(Topics::List));
    w.click("Темы");
    w.click("Включить темы");
    w.click("Сохранить");
    assert!(w.at("История для новых участников").is_some());
    assert_eq!(w.group_data().history_hidden, Some(true));
    assert!(w.panel().pending.is_none());
}

impl Management {
    fn channel(data: Manage) -> Self {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.account.id = 123;
        app.screen = crate::app::Screen::Main;
        let mut chat = crate::app::test_dialog(-1_000_000_000_042);
        chat.kind = crate::model::ChatKind::Channel;
        chat.broadcast = true;
        app.selected_chat = Some(chat.id);
        open(&mut app, &chat, Mode::Manage);
        app.chats.push(chat);
        let p = app.channel_settings.0.as_mut().unwrap();
        p.error = None;
        p.changes = Some((data.clone(), data));
        Self { ctx, app }
    }
}

#[test]
fn direct_price_draft_changes_layout_and_commits_only_to_management() {
    let mut w = Management::channel(sample_manage());
    w.click("Сообщения каналу");
    let link = "t.me/test_fixture?direct";
    let at = w.at(link).unwrap();
    assert!((at.y - 695.).abs() <= 2., "{at:?}");
    let pos = w.at("Принимать сообщения").unwrap();
    w.point(pos, PointerButton::Secondary);
    assert!(w.at(link).is_some());
    w.point(egui::pos2(636., 598.), PointerButton::Primary);
    let price = w.at("35\u{a0}000 звёзд").unwrap();
    assert!((price.y - 551.).abs() < 3., "{price:?}");
    w.click("Принимать сообщения");
    assert!(w.at(link).is_none());
    w.click("Принимать сообщения");
    assert!(w.at("35\u{a0}000 звёзд").is_some());
    w.click("Сохранить");
    assert_eq!(w.panel().group.screen, group::Screen::Main);
    let (a, b) = w.panel().changes.as_ref().unwrap();
    assert_eq!((a.direct_price, b.direct_price), (Some(0), Some(35_000)));
    w.click("Сообщения каналу");
    w.click("Принимать сообщения");
    w.click("Отмена");
    assert_eq!(
        w.panel().changes.as_ref().unwrap().1.direct_price,
        Some(35_000)
    );
}

#[test]
fn direct_link_context_menu_and_share_use_real_editors_without_writing() {
    let mut w = Management::channel(sample_manage());
    w.click("Сообщения каналу");
    let link = w.at("t.me/test_fixture?direct").unwrap();
    w.point(link, PointerButton::Secondary);
    w.click("Получить QR-код");
    assert!(w.app.peer_qr.take().is_some());
    assert_eq!(w.panel().group.screen, group::Screen::Direct);
    w.point(egui::pos2(622., link.y), PointerButton::Primary);
    assert!(w.at("Получить QR-код").is_some());
    w.escape();
    w.click("Поделиться");
    assert!(w.app.forwarding.selecting());
    assert_eq!(w.panel().group.screen, group::Screen::Direct);
    assert_eq!(w.panel().changes.as_ref().unwrap().1.direct_price, Some(0));
}

#[test]
fn discussion_link_and_group_unlink_remain_drafts_and_can_be_restored() {
    use crate::telegram::channel_settings::Changes;
    let mut w = Management::channel(sample_manage());
    w.click("Обсуждение");
    let p = w.at("Группа обсуждения").unwrap();
    assert!((p.y - 485.).abs() <= 2., "{p:?}");
    let unlink = w.at("Отвязать группу").unwrap();
    assert!((unlink.y - 552.).abs() <= 2., "{unlink:?}");
    w.point(unlink, PointerButton::Secondary);
    assert!(w.at("Отвязать группу").is_some());
    w.point(unlink, PointerButton::Primary);
    let (a, b) = w.panel().changes.as_ref().unwrap();
    let change = Changes::between(a, b).discussion.unwrap();
    assert_eq!(change.previous.unwrap().bare_id(), Some(21));
    assert!(change.target.is_none());
    assert!(w.at("Добавить группу").is_some());
    assert!(w.panel().pending.is_none());
    let mut channel = sample_manage();
    channel.broadcast = false;
    channel.direct_price = None;
    let mut w = Management::channel(channel);
    w.app.channel_settings.0.as_mut().unwrap().broadcast = false;
    w.click("Связанный канал");
    w.click("Отвязать канал");
    w.click("Восстановить связь с каналом");
    let (a, b) = w.panel().changes.as_ref().unwrap();
    assert!(b.discussion.is_some());
    assert!(Changes::between(a, b).discussion.is_none());
    assert!(w.panel().pending.is_none());
}

fn discussion_picker() -> Management {
    use crate::telegram::channel_settings::discussion::Page;
    let mut data = sample_manage();
    let sample = data.discussion.take().unwrap();
    data.public_name.clear();
    data.title = "Testac".into();
    let mut w = Management::channel(data);
    w.click("Обсуждение");
    let panel = w.app.channel_settings.0.as_mut().unwrap();
    panel.error = None;
    let groups = (0..11)
        .map(|id| {
            let mut row = sample.clone();
            row.peer.id = PeerId::chat_unchecked(100 + id);
            row.hidden = true;
            row.title = if id == 8 {
                "Testa".into()
            } else {
                format!("Группа {id}")
            };
            row
        })
        .collect();
    group::discussion::loaded(panel, &Page::Groups(groups));
    w
}

#[test]
fn discussion_picker_search_and_private_warning_preserve_query_on_cancel() {
    let mut w = discussion_picker();
    let p = w.at("Создать группу").unwrap();
    assert!((p.y - 526.).abs() <= 2., "{p:?}");
    w.point(egui::pos2(382., 310.), PointerButton::Primary);
    w.frame(vec![Event::Text("testa".into())]);
    let item = w.at("Testa").unwrap();
    assert!((item.y - 359.).abs() <= 2., "{item:?}");
    assert!(w.at("Создать группу").is_none());
    w.point(item, PointerButton::Secondary);
    assert!(w.at("Привязать группу").is_none());
    w.point(item, PointerButton::Primary);
    let p = w.at("Привязать группу").unwrap();
    assert!((p.y - 672.).abs() <= 3., "{p:?}");
    w.click("Отмена");
    assert_eq!(w.at("Testa"), Some(item));
    w.escape();
    assert!(w.at("Создать группу").is_some());
    w.click("Создать группу");
    assert!(w.at("Название группы").is_some());
    assert!(w.at("Testac Chat").is_some());
    w.click("Отмена");
    w.click("Закрыть");
    assert_eq!(w.panel().group.screen, group::Screen::Main);
    assert!(w.panel().changes.as_ref().unwrap().1.discussion.is_none());
}

#[test]
fn discussion_group_confirm_updates_the_target_without_writing() {
    use crate::telegram::channel_settings::{Changes, discussion::Page};
    let mut w = discussion_picker();
    let mut item = sample_manage().discussion.unwrap();
    item.hidden = true;
    group::discussion::loaded(
        w.app.channel_settings.0.as_mut().unwrap(),
        &Page::Confirm(item),
    );
    w.click("Привязать группу");
    assert_eq!(w.panel().group.screen, group::Screen::Main);
    let (a, b) = w.panel().changes.as_ref().unwrap();
    let change = Changes::between(a, b).discussion.unwrap();
    assert!(change.previous.is_none() && change.reveal_history);
    assert_eq!(change.target.unwrap().id.bare_id(), Some(21));
    assert!(w.panel().pending.is_none());
}

#[test]
fn community_form_rejects_empty_title_preserves_draft_and_cancel_is_local() {
    let mut data = sample_manage();
    data.about.clear();
    let mut w = Management::channel(data);
    let p = w.at("Добавить канал в сообщество").unwrap();
    w.point(p, PointerButton::Secondary);
    assert_eq!(w.panel().group.screen, group::Screen::Main);
    w.point(p, PointerButton::Primary);
    let panel = w.app.channel_settings.0.as_mut().unwrap();
    assert_eq!(panel.group.screen, group::Screen::Communities);
    panel.error = None;
    let at = w.at("Создать сообщество").unwrap();
    w.point(at, PointerButton::Secondary);
    assert!(w.at("Новое сообщество").is_none());
    w.point(at, PointerButton::Primary);
    let title = w.at("Название сообщества").unwrap();
    assert!((title.y - 519.).abs() <= 2., "{title:?}");
    w.click("Далее");
    assert!(w.at("Новое сообщество").is_some());
    w.frame(vec![Event::Text("Название сообщества для теста".into())]);
    w.click("Далее");
    let visible = w.at("Виден").unwrap();
    let hidden = w.at("Скрыт").unwrap();
    assert!((visible.y - 455.).abs() <= 2., "{visible:?}");
    assert!((hidden.y - 521.).abs() <= 2., "{hidden:?}");
    w.point(hidden, PointerButton::Primary);
    w.click("Отмена");
    assert!(w.at("Название сообщества для теста").is_some());
    w.escape();
    assert!(w.at("Создать сообщество").is_some());
    w.click("Закрыть");
    assert_eq!(w.panel().group.screen, group::Screen::Main);
    assert_eq!(w.group_data().community, Some(None));
    assert!(w.panel().pending.is_none() && w.panel().error.is_none());
}

#[test]
fn linked_community_removal_is_confirmed_and_partial_success_cannot_resubmit_creation() {
    use crate::telegram::group_admin::Page as Response;
    let mut data = sample_manage();
    data.group.as_mut().unwrap().community = Some(Some(72));
    data.about.clear();
    let mut w = Management::channel(data);
    assert!(w.at("Добавить канал в сообщество").is_none());
    w.click("Убрать канал из сообщества");
    assert!(w.at("Убрать Тестовый канал из сообщества?").is_some());
    w.click("Отмена");
    assert_eq!(w.group_data().community, Some(Some(72)));
    let p = w.app.channel_settings.0.as_mut().unwrap();
    p.group.screen = group::Screen::Communities;
    p.pending = Some(52);
    let id = p.chat;
    let result = Ok(ToolPage::Settings(Page::Group(
        Response::CommunityPhotoFailed,
    )));
    assert!(!receive(&mut w.app, id, 18, &result));
    assert!(receive(&mut w.app, id, 52, &result));
    assert!(w.app.status_notice.as_ref().unwrap().0.contains("создано"));
    assert!(w.app.channel_settings.0.is_none());
    assert!(!receive(&mut w.app, id, 52, &result));
}

#[test]
fn queue_belongs_after_members_and_is_not_offered_without_invite_rights(){
    let mut w=Management::group();
    let name=crate::ui::peer_info::join_requests::title(false);
    assert!(w.at(name).is_none());
    join_request_count(&mut w.app,-44,3);
    assert!(w.at(name).is_none());
    join_request_count(&mut w.app,-42,2);
    let members=w.at("Участники").unwrap();
    let requests=w.at(name).unwrap();
    assert!((requests.y-members.y-38.).abs()<1.);
    w.app.channel_settings.0.as_mut().unwrap().changes.as_mut().unwrap().1.group.as_mut().unwrap().invites=false;
    assert!(w.at(name).is_none());
    w.app.channel_settings.0.as_mut().unwrap().changes.as_mut().unwrap().1.group.as_mut().unwrap().invites=true;
    join_request_count(&mut w.app,-42,0);
    assert!(w.at(name).is_none());
    join_request_count(&mut w.app,-42,1);
    w.click(name);
    assert_eq!(w.app.peer_info.chat,Some(-42));
    assert!(w.app.channel_settings.0.is_none());
}

fn with_invites(private: bool) -> Management {
    use crate::telegram::group_admin::{
        Page as GroupPage,
        invite_links::{Links, Page},
    };
    let mut data = sample_manage();
    if private {
        data.public_name.clear();
    }
    let link = group::sample_link(true);
    data.primary_invite = Some(link.clone());
    let mut w = Management::channel(data);
    w.click("Пригласительные ссылки");
    let p = w.app.channel_settings.0.as_mut().unwrap();
    assert_eq!(p.group.screen, group::Screen::Invites);
    p.pending = None;
    p.error = None;
    p.group.receive(&GroupPage::InviteLinks(Page::List {
        active: Links {
            rows: vec![link],
            next: None,
            owner: None,
            count: 1,
            revoked: false,
        },
        revoked: Links {
            rows: vec![],
            next: None,
            owner: None,
            count: 0,
            revoked: true,
        },
        admins: vec![],
        after_write: false,
        opened: None,
    }));
    w
}

#[test]
fn invite_link_context_menu_opens_qr_and_confirms_revoke_without_resetting() {
    let mut w = with_invites(false);
    let label = w.at("t.me/+example").expect("permanent invitation");
    let dots = egui::pos2(622., label.y);
    w.point(dots, PointerButton::Secondary);
    assert!(w.at("Сбросить").is_none());
    w.point(label, PointerButton::Secondary);
    assert!(w.at("Сбросить").is_some());
    w.click("Получить QR-код");
    assert!(w.app.peer_qr.take().is_some());
    w.point(dots, PointerButton::Primary);
    w.click("Сбросить");
    assert!(w.at("Отмена").is_some());
    w.escape();
    assert!(w.at("Постоянная ссылка").is_some());
    assert!(w.panel().pending.is_none());
    w.click("Поделиться");
    assert!(w.app.forwarding.selecting());
    assert_eq!(w.panel().group.screen, group::Screen::Invites);
}
#[test]
fn invite_custom_date_and_count_are_nested_and_cancel_never_submits() {
    let mut w = with_invites(false);
    let new_link = w.at("Создать новую ссылку").unwrap();
    w.point(new_link, PointerButton::Secondary);
    assert!(w.at("Новая ссылка").is_none());
    w.click("Создать новую ссылку");
    assert!(w.at("Ежемесячная плата").is_none());
    assert!(w.at("Число пользователей").is_some());
    let date = w.at("Другой").unwrap();
    w.point(date, PointerButton::Secondary);
    assert!(w.at("Сбросить ссылку после").is_none());
    w.click("1 час");
    w.click("Другой");
    assert!(w.at("Сбросить ссылку после").is_some());
    w.escape();
    w.click("Другое");
    w.click("Сохранить");
    assert!(w.at("Введите нужное число").is_some());
    w.frame(vec![Event::Text("42".into())]);
    w.click("Сохранить");
    assert!(w.at("42").is_some());
    w.click("Заявки на вступление");
    assert!(
        w.at("42").is_some(),
        "approval unavailable for public channel"
    );
    w.click("Отмена");
    assert!(w.at("Постоянная ссылка").is_some());
    w.escape();
    assert_eq!(w.panel().group.screen, group::Screen::Main);
    assert!(w.panel().pending.is_none());
}
#[test]
fn invite_private_channel_approval_hides_subscription_and_limits() {
    let mut w = with_invites(true);
    w.click("Создать новую ссылку");
    w.click("Ежемесячная плата");
    assert!(w.at("Количество звёзд в месяц").is_some());
    w.click("Заявки на вступление");
    assert!(w.at("Ежемесячная плата").is_some());
    assert!(w.at("Количество звёзд в месяц").is_none());
    assert!(w.at("Число пользователей").is_none());
    w.click("Заявки на вступление");
    assert!(w.at("Количество звёзд в месяц").is_none());
    assert!(w.at("Ежемесячная плата").is_some());
    assert!(w.at("Число пользователей").is_some());
    w.escape();
    assert!(w.at("Постоянная ссылка").is_some());
    assert!(w.panel().pending.is_none());
}

fn appearance_management() -> Management {
    use crate::telegram::{
        group_admin::{
            Page,
            appearance::{Data, Page as Loaded, Style},
        },
        name_color::{Catalog, OptionColor},
    };
    let mut m = Management::group();
    let p = m.app.channel_settings.0.as_mut().unwrap();
    p.broadcast = true;
    p.group.screen = group::Screen::Appearance;
    p.pending = None;
    let main = p.changes.as_mut().unwrap();
    main.1.group.as_mut().unwrap().members = Some(1);
    let mut style = Style::default();
    style.name = Some(5);
    p.group.receive(&Page::Appearance(Loaded::Loaded(Data {
        catalog: Catalog {
            default_name: 5,
            name_preview: "Testac".to_owned(),
            current_name: Default::default(),
            current_profile: Default::default(),
            premium: false,
            name: (0..21).map(OptionColor::sample).collect(),
            profile: (0..16).map(OptionColor::sample).collect(),
        },
        style,
        pack: None,
        level: 0,
        votes: Some(0),
        status_level: 8,
        wallpaper_level: 10,
        profile_icon_level: 7,
        name_icon_level: 4,
        pack_level: 4,
    })));
    m
}

#[test]
fn appearance_uses_scrolling_draft_and_nested_emoji_dismissal() {
    let mut m = appearance_management();
    let button = m.at("Применить стиль").unwrap();
    assert!((button.y - 1004.).abs() <= 3., "{button:?}");
    let at = m.at("Фоновый эмодзи").unwrap();
    m.point(at, PointerButton::Secondary);
    m.escape();
    assert!(m.panel().group.screen == group::Screen::Main);

    let mut m = appearance_management();
    m.click("Фоновый эмодзи");
    assert!(m.panel().group.choosing_emoji());
    m.escape();
    assert!(m.panel().group.screen == group::Screen::Main);
    assert!(m.panel().pending.is_none());
}

fn multi_link_channel() -> Management {
    let mut sample = sample_manage();
    sample.usernames.names = ["test_fixture", "visible_other", "hidden_other"]
        .into_iter()
        .map(|label| grammers_tl_types::types::Username {
            username: label.into(),
            editable: label == "test_fixture",
            active: label != "hidden_other",
            expired: false,
            deletable: false,
        })
        .collect();
    Management::channel(sample)
}

#[test]
fn public_links_have_separate_copy_focus_confirm_and_cancel_paths() {
    let mut m = multi_link_channel();
    m.click("Тип канала");
    m.click("@test_fixture");
    assert!(m.at("Порядок ссылок").is_some());
    assert!(m.ctx.memory(|memory| memory.focused().is_some()));
    let row = m.at("@visible_other").unwrap();
    m.point(row, PointerButton::Secondary);
    assert!(m.at("Копировать").is_some());
    m.click("Копировать");
    m.click("@visible_other");
    assert!(m.at("Скрыть").is_some());
    m.escape();
    assert_eq!(m.panel().group.screen, group::Screen::Type);
    m.click("@hidden_other");
    assert!(m.at("Показать").is_some());
    m.click("Отмена");
    m.click("Частный канал");
    assert!(m.at("@test_fixture").is_none());
    m.click("Отмена");
    let (before, draft) = m.panel().changes.as_ref().unwrap();
    assert_eq!(draft.public_link(), Some("test_fixture"));
    assert!(crate::telegram::channel_settings::Changes::between(before, draft).is_empty());
    assert!(m.panel().pending.is_none());
}

#[test]
fn confirmed_link_changes_survive_escape_without_committing_unrelated_draft_edits() {
    let mut m = multi_link_channel();
    m.click("Тип канала");
    let p = m.app.channel_settings.0.as_mut().unwrap();
    let (_, draft) = p.changes.as_mut().unwrap();
    draft.public_name = "unsaved".into();
    draft.protected = true;
    let mut names = draft.usernames.clone();
    names.names.swap(0, 1);
    names.names[2].active = true;
    update_links(
        p,
        &crate::telegram::channel_settings::usernames::Updated {
            names,
            editable: "test_fixture".into(),
            error: None,
        },
    );
    let (before, draft) = p.changes.as_ref().unwrap();
    let diff = crate::telegram::channel_settings::Changes::between(before, draft);
    assert_eq!(diff.public_name.as_deref(), Some("unsaved"));
    assert_eq!(diff.protected, Some(true));
    assert!(diff.username_order.is_none());
    m.escape();
    let (before, draft) = m.panel().changes.as_ref().unwrap();
    assert!(crate::telegram::channel_settings::Changes::between(before, draft).is_empty());
    assert_eq!(draft.public_link(), Some("visible_other"));
    assert!(draft.usernames.names[2].active);
}

#[test]
fn group_stickers_require_permission_and_allow_local_choice_by_either_button() {
    use crate::telegram::group_admin::{
        Page as GroupPage, Request as Edit,
        appearance::{
            Page as Loaded, Request as Load,
            packs::{Catalog, Kind, Pack},
        },
    };
    let mut m = Management::group();
    assert!(m.at("Выбрать набор стикеров").is_none());
    {
        let (orig, draft) = m
            .app
            .channel_settings
            .0
            .as_mut()
            .unwrap()
            .changes
            .as_mut()
            .unwrap();
        for data in [orig, draft] {
            data.peer.id = PeerId::channel_unchecked(42);
            data.group.as_mut().unwrap().can_set_stickers = true;
        }
    }
    m.click("Выбрать набор стикеров");
    let panel = m.app.channel_settings.0.as_mut().unwrap();
    let request = Request::Group(Edit::Appearance(Load::Packs(Kind::Stickers)));
    assert!(panel.group.pack_begin_read(&request, 51));
    panel.error = None;
    let reply = ToolPage::Settings(Page::Group(GroupPage::Appearance(Loaded::Packs(Catalog {
        kind: Kind::Stickers,
        current: None,
        featured: true,
        sets: vec![
            Pack::fixture(1, Kind::Stickers),
            Pack::fixture(2, Kind::Stickers),
        ],
    }))));
    assert!(!panel.group.pack_read(50, &Err("stale".into())));
    assert!(panel.group.pack_read(51, &Ok(reply)));
    assert!(m.at("Выберите из популярных стикеров").is_some());
    m.click("Набор 1");
    assert!(m.at("test_pack_1").is_some());
    let second = m.at("Набор 2").unwrap();
    m.point(second, PointerButton::Secondary);
    assert!(m.at("test_pack_2").is_some());
    let current = m.at("Набор 2").unwrap();
    m.point(Pos2::new(634., current.y + 12.), PointerButton::Primary);
    assert!(m.at("test_pack_2").is_none());
    m.click("Отмена");
    assert_eq!(m.panel().group.screen, group::Screen::Main);
    m.click("Выбрать набор стикеров");
    m.escape();
    assert_eq!(m.panel().group.screen, group::Screen::Main);
    assert!(m.panel().pending.is_none());
}

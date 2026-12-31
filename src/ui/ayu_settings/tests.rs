use super::*;
use egui::{Event, Modifiers, PointerButton};
use std::time::{Duration, Instant};

fn frame(ctx: &egui::Context, app: &mut RAyugramApp, events: Vec<Event>) -> Vec<(String, Pos2)> {
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960., 1048.))),
            events,
            ..Default::default()
        },
        |root| show_ayu_settings(app, root, 0.),
    );
    output.textures_delta.clear();
    for command in &output.platform_output.commands {
        if let egui::OutputCommand::CopyText(text) = command {
            ctx.data_mut(|data| data.insert_temp(egui::Id::unique("test-clipboard"), text.clone()));
        }
    }
    output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if s.clip_rect.contains(t.pos) => {
                Some((t.galley.job.text.clone(), t.pos + Vec2::new(4., 8.)))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn selected_profile_text_and_whole_id_offer_distinct_copy_commands() {
    use egui::PointerButton::{Primary,Secondary};
    let (ctx, mut app)=setup();
    app.account.name="Первое Второе".into();
    app.account.username=Some("test_person".into());
    let clipboard=||ctx.data(|d|d.get_temp::<String>(egui::Id::unique("test-clipboard")));
    let p=row(&ctx,&mut app,"Первое Второе");
    click(&ctx,&mut app,p,Secondary);
    let option=row(&ctx,&mut app,"Копировать имя");
    assert!((option.y-p.y-23.).abs()<3.);
    click(&ctx,&mut app,option,Primary);
    assert_eq!(clipboard().as_deref(),Some("Первое Второе"));
    let id=row(&ctx,&mut app,"42");
    click(&ctx,&mut app,id,Secondary);
    let option=row(&ctx,&mut app,"Скопировать ID");
    assert!((option.x-id.x-63.).abs()<3.);
    click(&ctx,&mut app,option,Primary);
    assert_eq!(clipboard().as_deref(),Some("42"));
    let p=row(&ctx,&mut app,"Первое Второе");
    let end=p+Vec2::new(35.,0.);
    for (at,pressed) in [(p,true),(end,false)] {
        frame(&ctx,&mut app,vec![Event::PointerMoved(at),Event::PointerButton{pos:at,button:Primary,pressed,modifiers:Modifiers::NONE}]);
        if pressed {frame(&ctx,&mut app,vec![Event::PointerMoved(end)]);}
    }
    click(&ctx,&mut app,p+Vec2::new(13.,0.),Secondary);
    let option=row(&ctx,&mut app,"Копировать выделенное");
    click(&ctx,&mut app,option,Primary);
    let text=clipboard().unwrap();
    assert!(!text.is_empty()&&"Первое".contains(&text),"{text}");
    let p=row(&ctx,&mut app,"@test_person");
    click(&ctx,&mut app,p,Secondary);
    assert_eq!(clipboard(),Some(text));
    click(&ctx,&mut app,p,Primary);
    assert_eq!(clipboard().as_deref(),Some("https://t.me/test_person"));
}

fn check_link_copy(ctx: &egui::Context, app: &mut RAyugramApp, setting: &str) {
    let copied = ctx.data(|data| data.get_temp::<String>(egui::Id::unique("test-clipboard")));
    assert_eq!(copied, Some(format!("https://t.me/ayuSettings?s={setting}")));
    let message = "Ссылка скопирована в буфер обмена.";
    row(ctx, app, message);
    app.suggestion.result.as_mut().unwrap().1 = Instant::now() - Duration::from_millis(1501);
    assert!(!frame(ctx, app, vec![]).iter().any(|(label, _)| label == message));
    assert!(app.suggestion.result.is_none());
}

fn setup() -> (egui::Context, RAyugramApp) {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    app.account.id = 42;
    app.account.name = "Тест".into();
    app.show_settings = true;
    app.settings_animation
        .set_visible(true, Instant::now() - Duration::from_secs(1));
    app.settings_animation.update(&ctx, Instant::now());
    (ctx, app)
}
fn row(ctx: &egui::Context, app: &mut RAyugramApp, title: &str) -> Pos2 {
    frame(ctx, app, vec![]);
    let labels = frame(ctx, app, vec![]);
    labels
        .iter()
        .find(|(s, _)| s == title)
        .unwrap_or_else(|| panic!("{title:?} not found in {labels:?}"))
        .1
}
fn click(ctx: &egui::Context, app: &mut RAyugramApp, pos: Pos2, button: PointerButton) {
    for pressed in [true, false] {
        frame(
            ctx,
            app,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
}

#[test]
fn picker_selects_both_mouse_buttons_without_persisting_a_test_profile() {
    let (ctx, mut app) = setup();
    app.settings_page = SettingsPage::AyuAppearance;
    let p = row(&ctx, &mut app, "Иконка приложения");
    let icon = p + egui::vec2(130., 64.);
    click(&ctx, &mut app, icon, PointerButton::Secondary);
    assert_eq!(app.ayu.app_icon, "alt");
    click(
        &ctx,
        &mut app,
        icon - egui::vec2(87., 0.),
        PointerButton::Primary,
    );
    assert_eq!(app.ayu.app_icon, "default");
}

fn key(ctx: &egui::Context, app: &mut RAyugramApp, key: egui::Key) {
    for pressed in [true, false] {
        frame(
            ctx,
            app,
            vec![Event::Key {
                key,
                pressed,
                repeat: false,
                physical_key: None,
                modifiers: Modifiers::NONE,
            }],
        );
    }
}

#[test]
fn escape_closes_only_the_innermost_search_layer() {
    let (ctx, mut app) = setup();
    app.settings_search_active = true;
    app.settings_search = "кастомные фоны".into();
    let pos = row(&ctx, &mut app, "Отключить кастомные фоны");
    click(&ctx, &mut app, pos, PointerButton::Secondary);
    row(&ctx, &mut app, "Копировать ссылку");
    key(&ctx, &mut app, egui::Key::Escape);
    assert!(!egui::Popup::is_any_open(&ctx));
    assert!(app.settings_search_active);
    assert_eq!(app.settings_search, "кастомные фоны");
    key(&ctx, &mut app, egui::Key::Enter);
    assert_eq!(app.settings_page, SettingsPage::AyuAppearance);
    key(&ctx, &mut app, egui::Key::Escape);
    assert_eq!(app.settings_page, SettingsPage::Main);
    assert!(app.settings_search_active);
    assert_eq!(app.settings_search, "кастомные фоны");
    key(&ctx, &mut app, egui::Key::Escape);
    assert!(!app.settings_search_active);
    assert!(app.show_settings);
    assert!(app.settings_search.is_empty());
}

#[test]
fn import_url_reserves_the_input_and_both_margins_before_submit() {
    let (ctx, mut app) = setup();
    app.settings_page = SettingsPage::AyuFilters;
    let menu = Pos2::new(480. + 196. - 68., row(&ctx, &mut app, "Фильтры").y);
    click(&ctx, &mut app, menu, PointerButton::Primary);
    let import = row(&ctx, &mut app, "Импорт");
    click(&ctx, &mut app, import, PointerButton::Primary);
    let link = row(&ctx, &mut app, "Импортировать по ссылке");
    let button_distance = |app: &mut RAyugramApp| {
        let labels = frame(&ctx, app, vec![]);
        let mut titles = labels
            .iter()
            .filter(|(t, _)| t == "Импорт")
            .map(|(_, p)| p.y);
        let top = titles.next().unwrap();
        titles.next().unwrap() - top
    };
    let before = button_distance(&mut app);
    click(&ctx, &mut app, link, PointerButton::Primary);
    row(&ctx, &mut app, "URL");
    assert!((button_distance(&mut app) - before - 88.).abs() < 1.);
    key(&ctx, &mut app, egui::Key::Escape);
    assert!(app.show_settings && !app.ayu_filter_ui.pending);
}

#[test]
fn filter_menu_navigates_to_a_specific_chat_and_editor_without_writes() {
    let (ctx, mut app) = setup();
    app.settings_page = SettingsPage::AyuFilters;
    let mut chat = crate::ui::chats::tests::private_chat(-42);
    chat.kind = crate::model::ChatKind::Group;
    chat.title = "Группа для теста".into();
    app.chats.push(chat);
    let title = row(&ctx, &mut app, "Фильтры");
    let menu = Pos2::new(480. + 196. - 68., title.y);
    click(&ctx, &mut app, menu, PointerButton::Secondary);
    assert!(!egui::Popup::is_any_open(&ctx));
    click(&ctx, &mut app, menu, PointerButton::Primary);
    let choose = row(&ctx, &mut app, "Выбрать чат");
    let labels = frame(&ctx, &mut app, vec![]);
    assert!(labels.iter().any(|(label, _)| label == "Импорт"));
    assert!(!labels.iter().any(|(label, _)| label == "Экспорт"));
    click(&ctx, &mut app, choose, PointerButton::Primary);
    let peer = row(&ctx, &mut app, "Группа для теста");
    click(&ctx, &mut app, peer, PointerButton::Primary);
    assert!(app.ayu_filter_ui.can_exclude());
    row(&ctx, &mut app, "Здесь пока нет фильтров.");
    click(&ctx, &mut app, menu, PointerButton::Primary);
    row(&ctx, &mut app, "Добавить фильтр");
    let cancel = row(&ctx, &mut app, "Отмена");
    click(&ctx, &mut app, cancel, PointerButton::Primary);
    row(&ctx, &mut app, "Здесь пока нет фильтров.");
    click(
        &ctx,
        &mut app,
        menu - Vec2::new(40., 0.),
        PointerButton::Primary,
    );
    row(&ctx, &mut app, "Общие фильтры");
    assert!(app.ayu_filter_ui.exclude);
    key(&ctx, &mut app, egui::Key::Escape);
    assert!(app.ayu_filter_ui.can_exclude());
    assert!(app.ayu_filters.rules.is_empty());
    assert!(!app.ayu_filter_ui.pending);
}

#[test]
fn chats_preview_uses_the_current_account_and_custom_marks() {
    let (ctx, mut app) = setup();
    app.settings_page = SettingsPage::AyuChats;
    app.ayu.deleted_mark = "удалено".into();
    app.ayu.edited_mark = "изменено".into();
    app.ayu.replace_bottom_info_with_icons = false;
    let author = row(&ctx, &mut app, "Тест");
    let reply = row(&ctx, &mut app, "Update wehn?");
    assert!(author.y < reply.y && (author.x - reply.x).abs() < 1.);
    let labels = frame(&ctx, &mut app, vec![]);
    assert!(
        labels
            .iter()
            .any(|(title, _)| title.starts_with("удалено изменено "))
    );
    app.ayu.replace_bottom_info_with_icons = true;
    app.ayu.streamer_mode = true;
    let labels = frame(&ctx, &mut app, vec![]);
    assert!(
        !labels
            .iter()
            .any(|(title, _)| title == "Тест" || title.starts_with("удалено изменено "))
    );
}

#[test]
fn channel_choice_has_a_link_and_only_applies_a_changed_radio() {
    let (ctx, mut app) = setup();
    app.settings_page = SettingsPage::AyuChats;
    app.ayu.channel_bottom_button = ChannelBottomButton::DiscussWithFallback;
    let pos = row(&ctx, &mut app, "Нижняя кнопка в каналах");
    click(&ctx, &mut app, pos, PointerButton::Secondary);
    let copy = row(&ctx, &mut app, "Копировать ссылку");
    click(&ctx, &mut app, copy, PointerButton::Primary);
    check_link_copy(&ctx, &mut app, "channelBottomButton");
    assert_eq!(
        app.ayu.channel_bottom_button,
        ChannelBottomButton::DiscussWithFallback
    );
    let pos = row(&ctx, &mut app, "Нижняя кнопка в каналах");
    click(&ctx, &mut app, pos, PointerButton::Primary);
    let hide = row(&ctx, &mut app, "Скрыть");
    click(&ctx, &mut app, hide, PointerButton::Secondary);
    key(&ctx, &mut app, egui::Key::Escape);
    assert_eq!(app.settings_page, SettingsPage::AyuChats);
    assert_eq!(
        app.ayu.channel_bottom_button,
        ChannelBottomButton::DiscussWithFallback
    );
    frame(&ctx, &mut app, vec![]);
    click(&ctx, &mut app, pos, PointerButton::Primary);
    let hide = row(&ctx, &mut app, "Скрыть");
    click(&ctx, &mut app, hide, PointerButton::Primary);
    assert_eq!(app.ayu.channel_bottom_button, ChannelBottomButton::Hidden);
    assert!(!frame(&ctx, &mut app, vec![]).iter().any(|(t, _)| t == "OK"));
}

#[test]
fn search_context_menu_navigation_and_highlight_do_not_toggle_settings() {
    let (ctx, mut app) = setup();
    app.settings_search_active = true;
    app.settings_search = "кастомные фоны".to_owned();
    let before = app.ayu.disable_custom_backgrounds;
    let pos = row(&ctx, &mut app, "Отключить кастомные фоны");
    click(&ctx, &mut app, pos, PointerButton::Secondary);
    let copy = row(&ctx, &mut app, "Копировать ссылку");
    click(&ctx, &mut app, copy, PointerButton::Primary);
    assert!(app.settings_search_active);
    check_link_copy(&ctx, &mut app, "disableCustomBackgrounds");
    let pos = row(&ctx, &mut app, "Отключить кастомные фоны");
    click(&ctx, &mut app, pos, PointerButton::Primary);
    assert_eq!(app.settings_page, SettingsPage::AyuAppearance);
    assert!(!app.settings_search_active);
    assert_eq!(app.ayu.disable_custom_backgrounds, before);
}

#[test]
fn keyboard_search_pages_return_and_remove_recent_result() {
    let (ctx, mut app) = setup();
    app.ayu.filters_enabled = false;
    app.settings_search_active = true;
    app.settings_search = "ф".into();
    row(&ctx, &mut app, "Выбрать файл");
    key(&ctx, &mut app, egui::Key::PageDown);
    key(&ctx, &mut app, egui::Key::PageDown);
    key(&ctx, &mut app, egui::Key::Enter);
    assert_eq!(app.settings_page, SettingsPage::AyuFilters);
    assert_eq!(
        app.settings.recent_settings["42"],
        ["filtersEnabledInChats"]
    );
    navigate_back(&mut app, SettingsPage::AyuFilters);
    assert_eq!(app.settings_search, "ф");
    app.settings_search.clear();
    let recent = row(&ctx, &mut app, "Включить общие фильтры в чатах");
    click(&ctx, &mut app, recent, PointerButton::Secondary);
    let remove = row(&ctx, &mut app, "Убрать из недавних");
    click(&ctx, &mut app, remove, PointerButton::Primary);
    assert!(app.settings.recent_settings["42"].is_empty());
    assert!(app.settings_search_active);
}

fn wheel(ctx: &egui::Context, app: &mut RAyugramApp, delta: f32) -> Vec<(String, Pos2)> {
    let cursor = Event::PointerMoved(Pos2::new(470., 704.));
    frame(ctx, app, vec![cursor.clone()]);
    frame(
        ctx,
        app,
        vec![
            cursor,
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                delta: Vec2::new(0., delta),
                modifiers: Modifiers::NONE,
            },
        ],
    );
    for _ in 0..5 {
        frame(ctx, app, vec![]);
    }
    frame(ctx, app, vec![])
}

#[test]
fn privacy_scroll_exposes_the_last_row_and_returns_to_the_same_top() {
    use crate::telegram::settings_privacy::{OverviewAction, OverviewValues};
    let (ctx, mut app) = setup();
    app.settings_page = SettingsPage::Privacy;
    let top = row(&ctx, &mut app, "Время захода");
    let end = wheel(&ctx, &mut app, -6000.);
    let last = end.iter().find(|(text, _)| text == "При неактивности...").unwrap().1;
    // Bottom outer margin, radius, final section skip, half of the 38 px row.
    assert!((last.y - (1048. - 40. - 6. - 6. - 19.)).abs() <= 3., "{last:?}");
    app.privacy_overview.apply(
        OverviewAction::AccountTtl(None),
        Ok(OverviewValues::AccountTtl(730)),
    );
    assert_eq!(row(&ctx, &mut app, "При неактивности..."), last);
    assert!((row(&ctx, &mut app, "24 месяца").y - last.y).abs() < 2.);
    wheel(&ctx, &mut app, 6000.);
    assert_eq!(row(&ctx, &mut app, "Время захода"), top);
}

#[test]
fn settings_back_restores_the_parent_but_reentry_starts_at_the_top() {
    let (ctx, mut app) = setup();
    let initial = row(&ctx, &mut app, "Конфиденциальность");
    wheel(&ctx, &mut app, -6000.);
    let link = row(&ctx, &mut app, "Конфиденциальность");
    assert!(link.y < initial.y);
    click(&ctx, &mut app, link, PointerButton::Primary);
    let before = row(&ctx, &mut app, "Безопасность");
    let bottom = wheel(&ctx, &mut app, -6000.);
    assert!(bottom.iter().any(|(text, _)| text == "При неактивности..."));
    key(&ctx, &mut app, egui::Key::Escape);
    assert_eq!(row(&ctx, &mut app, "Конфиденциальность"), link);
    click(&ctx, &mut app, link, PointerButton::Primary);
    assert_eq!(row(&ctx, &mut app, "Безопасность"), before);
    close_panel(&mut app);
    app.open_settings(SettingsPage::Main);
    assert_eq!(row(&ctx, &mut app, "Конфиденциальность"), initial);
}

#[test]
fn settings_menu_opens_on_primary_and_its_items_accept_both_buttons() {
    for button in [PointerButton::Primary, PointerButton::Secondary] {
        for title in ["Добавить аккаунт", "Изменить профиль", "Выйти"] {
            let (ctx, mut app) = setup();
            let menu = Pos2::new(608., row(&ctx, &mut app, "Настройки").y);
            click(&ctx, &mut app, menu, PointerButton::Secondary);
            assert!(!egui::Popup::is_any_open(&ctx));
            click(&ctx, &mut app, menu, PointerButton::Primary);
            let add = row(&ctx, &mut app, "Добавить аккаунт");
            let edit = row(&ctx, &mut app, "Изменить профиль");
            let logout = row(&ctx, &mut app, "Выйти");
            assert!((add.y - (40. + 37. + 5. + 17.)).abs() <= 3., "{add:?}");
            assert_eq!(edit.y - add.y, 34.);
            assert_eq!(logout.y - edit.y, 34.);
            let target = row(&ctx, &mut app, title);
            click(&ctx, &mut app, target, button);
            assert_eq!(app.accounts.adding(), title == "Добавить аккаунт");
            assert_eq!(app.show_settings, title == "Изменить профиль");
            assert_eq!(app.settings_page == SettingsPage::Account, title == "Изменить профиль");
            assert_eq!(app.show_logout, title == "Выйти");
        }
    }
}

#[test]
fn main_sections_respond_to_left_click_and_back() {
    use SettingsPage::*;
    let (ctx, mut app) = setup();
    for (label, expected) in [
        ("Настройки AyuGram", Ayu),
        ("Мой аккаунт", Account),
        ("Уведомления и звуки", Notifications),
        ("Конфиденциальность", Privacy),
        ("Настройки чатов", Chat),
        ("Папки с чатами", Folders),
        ("Продвинутые настройки", Advanced),
    ] {
        let pos = row(&ctx, &mut app, label);
        click(&ctx, &mut app, pos, PointerButton::Secondary);
        assert_eq!(app.settings_page, Main, "{label}");
        click(&ctx, &mut app, pos, PointerButton::Primary);
        assert_eq!(app.settings_page, expected, "{label}");
        frame(&ctx, &mut app, vec![]);
        navigate_back(&mut app, expected);
        assert_eq!(app.settings_page, Main, "{label}");
        assert!(app.show_settings);
    }
    let pos = row(&ctx, &mut app, "Язык");
    click(&ctx,&mut app,pos,PointerButton::Secondary);
    assert!(!app.language.visible());
    click(&ctx,&mut app,pos,PointerButton::Primary);
    assert!(app.language.visible());
    assert_eq!(app.settings_page,Main);
}
#[test]
fn ayu_category_routes_and_cancel_reset() {
    use SettingsPage::*;
    let (ctx, mut app) = setup();
    app.settings_page = Ayu;
    for (label, expected) in [
        ("AyuGram", AyuGhost),
        ("Фильтры", AyuFilters),
        ("Основные", AyuGeneral),
        ("Оформление", AyuAppearance),
        ("Чаты", AyuChats),
        ("Другое", AyuOther),
    ] {
        let pos = row(&ctx, &mut app, label);
        click(&ctx, &mut app, pos, PointerButton::Primary);
        assert_eq!(app.settings_page, expected);
        frame(&ctx, &mut app, vec![]);
        if expected == AyuOther {
            app.ayu.hide_notification_counters = true;
            let pos = row(&ctx, &mut app, "Сбросить настройки");
            click(&ctx, &mut app, pos, PointerButton::Primary);
            let cancel = row(&ctx, &mut app, "Отмена");
            click(&ctx, &mut app, cancel, PointerButton::Primary);
            assert!(app.ayu.hide_notification_counters);
        }
        navigate_back(&mut app, expected);
        assert_eq!(app.settings_page, Ayu);
    }
}
#[test]
fn reaction_preferences_only_apply_a_changed_draft_on_ok() {
    use crate::telegram::settings_notifications::{ExtraAction, ExtraValues};
    use grammers_tl_types::{
        enums::{NotificationSound, ReactionNotificationsFrom},
        types::ReactionsNotifySettings,
    };
    let (ctx, mut app) = setup();
    app.settings_page = SettingsPage::Notifications;
    app.notification_settings.apply(
        ExtraAction::Reactions(None),
        Ok(ExtraValues::Reactions(ReactionsNotifySettings {
            messages_notify_from: Some(ReactionNotificationsFrom::Contacts),
            stories_notify_from: None,
            poll_votes_notify_from: Some(ReactionNotificationsFrom::Contacts),
            show_previews: true,
            sound: NotificationSound::Default,
        })),
    );
    let pos = row(&ctx, &mut app, "Реакции");
    click(&ctx, &mut app, pos, PointerButton::Secondary);
    assert!(app.notification_settings.title().is_none());
    click(&ctx, &mut app, pos, PointerButton::Primary);
    for action in ["Отмена", "Escape", "OK"] {
        let pos = row(&ctx, &mut app, "Реакциях на сообщения");
        click(&ctx, &mut app, pos, PointerButton::Primary);
        let choice = row(&ctx, &mut app, "От всех");
        click(&ctx, &mut app, choice, PointerButton::Primary);
        let button = row(
            &ctx,
            &mut app,
            if action == "Escape" {
                "Отмена"
            } else {
                action
            },
        );
        if action == "Escape" {
            key(&ctx, &mut app, egui::Key::Escape);
        } else {
            click(&ctx, &mut app, button, PointerButton::Primary);
        }
        assert_eq!(
            app.notification_settings.title(),
            Some("Уведомления о реакциях")
        );
        assert_eq!(app.notification_settings.reaction_pending(), action == "OK");
    }
}

#[test]
fn advanced_independent_switch_and_staged_editor() {
    let (ctx, mut app) = setup();
    app.settings_page = SettingsPage::Advanced;
    let pos = row(&ctx, &mut app, "В группах");
    click(&ctx, &mut app, pos, PointerButton::Secondary);
    assert!(app.settings.auto_download.is_empty());
    click(
        &ctx,
        &mut app,
        Pos2::new(639., pos.y),
        PointerButton::Primary,
    );
    let disabled = app.settings.auto_download.get("42").unwrap().clone();
    for (label, save) in [("Отмена", false), ("Сохранить", true)] {
        let pos = row(&ctx, &mut app, "В группах");
        click(&ctx, &mut app, pos, PointerButton::Primary);
        let photos = row(&ctx, &mut app, "Фотографии");
        click(&ctx, &mut app, photos, PointerButton::Primary);
        let done = row(&ctx, &mut app, label);
        click(&ctx, &mut app, done, PointerButton::Primary);
        assert_eq!(app.settings.auto_download["42"] != disabled, save);
        assert_eq!(app.settings_page, SettingsPage::Advanced);
    }
}

// Exercise every remaining Ayu switch in the actual settings widget with an
// isolated app. A tall viewport keeps rows in nested sections hit-testable.
#[test]
fn extra_ayu_controls_click_and_persist() {
    use crate::ayu::settings::{AyuSettings, ValidationOptions};
    use SettingsPage::*;
    fn draw(ctx: &egui::Context, app: &mut RAyugramApp, events: Vec<Event>) -> Vec<(String, Pos2)> {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960., 5200.))),
                events,
                ..Default::default()
            },
            |root| show_ayu_settings(app, root, 0.),
        );
        output.textures_delta.clear();
        output
            .shapes
            .into_iter()
            .filter_map(|s| {
                if let egui::Shape::Text(t) = s.shape
                    && s.clip_rect.contains(t.pos)
                {
                    Some((t.galley.job.text.clone(), t.pos + Vec2::new(5., 8.)))
                } else {
                    None
                }
            })
            .collect()
    }
    fn press(ctx: &egui::Context, app: &mut RAyugramApp, label: &str, button: PointerButton) {
        draw(ctx, app, vec![]);
        let texts = draw(ctx, app, vec![]);
        let pos = texts
            .iter()
            // A value such as "По…" in the right column can precede
            // the complete "Подарок" row. Only fall back to clipped
            // labels when the requested title is not present in full.
            .find(|(s, _)| s == label)
            .or_else(|| {
                texts
                    .iter()
                    .filter_map(|entry| {
                        let s = &entry.0;
                        let prefix = s.strip_suffix("...").or_else(|| s.strip_suffix('…'))?;
                        (!prefix.is_empty() && label.starts_with(prefix))
                            .then_some((prefix.len(), entry))
                    })
                    .max_by_key(|(len, _)| *len)
                    .map(|(_, entry)| entry)
            })
            .unwrap_or_else(|| panic!("missing {label} in {texts:?}"))
            .1;
        for pressed in [true, false] {
            draw(
                ctx,
                app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
    }
    fn expand(ctx: &egui::Context, app: &mut RAyugramApp, title: &str) {
        press(ctx, app, title, PointerButton::Primary);
        // The final check does not have a hit area until exposed by the slide.
        for _ in 0..10 {
            draw(ctx, app, vec![]);
        }
    }
    let (ctx, mut app) = setup();
    app.ayu.filters_enabled = true;
    macro_rules! toggle {
        ($label:literal,$field:ident) => {{
            let before = app.ayu.$field;
            press(&ctx, &mut app, $label, PointerButton::Primary);
            assert_ne!(app.ayu.$field, before, "{}", $label);
        }};
    }
    app.settings_page = AyuGhost;
    let before = app.ayu.disable_ads;
    press(
        &ctx,
        &mut app,
        "Отключить рекламу",
        PointerButton::Secondary,
    );
    assert_eq!(before, app.ayu.disable_ads);
    assert!(
        draw(&ctx, &mut app, vec![])
            .iter()
            .any(|(t, _)| t == "Копировать ссылку")
    );
    draw(
        &ctx,
        &mut app,
        vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    toggle!("Отключить рекламу", disable_ads);
    app.settings_page = AyuGeneral;
    toggle!(
        "Отключить предупреждение при открытии ссылок",
        disable_open_link_warning
    );
    toggle!(
        "Отключить задержку уведомлений",
        disable_notifications_delay
    );
    toggle!("Улучшить предпросмотр ссылок", improve_link_previews);
    toggle!("Подменять платформу как Android", spoof_webview_as_android);
    expand(&ctx, &mut app, "Отключить похожие каналы");
    let rows = draw(&ctx, &mut app, vec![]);
    let position = |title: &str| {
        rows.iter()
            .find(|(text, _)| text == title)
            .expect("nested option title should fit")
            .1
    };
    let first = position("Сворачивать похожие каналы при входе");
    let second = position("Скрыть вкладку с похожими каналами");
    assert_eq!(second.y - first.y, 38.);
    // The left edge of the separate 70px button must toggle all options
    // without opening or closing their list.
    let pos = Pos2::new(480. + 196. - 62., position("Отключить похожие каналы").y);
    let all = app.ayu.collapse_similar_channels && app.ayu.hide_similar_channels;
    for pressed in [true, false] {
        draw(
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
    assert_eq!(app.ayu.collapse_similar_channels, !all);
    assert_eq!(app.ayu.hide_similar_channels, !all);
    toggle!(
        "Сворачивать похожие каналы при входе",
        collapse_similar_channels
    );
    toggle!("Скрыть вкладку с похожими каналами", hide_similar_channels);
    expand(&ctx, &mut app, "Увеличить размер окна");
    toggle!("Увеличить высоту", increase_webview_height);
    toggle!("Увеличить ширину", increase_webview_width);
    expand(&ctx, &mut app, "Подтверждения");
    toggle!("Для видеосообщений", round_confirmation);
    app.settings_page = AyuAppearance;
    toggle!("Отключить кастомные фоны", disable_custom_backgrounds);
    assert!(
        !draw(&ctx, &mut app, vec![])
            .iter()
            .any(|(name, _)| name == "Боты")
    );
    app.extras.bots = Some(vec![crate::telegram::extras::Bot {
        id: 12,
        title: "Example".into(),
        input: grammers_tl_types::enums::InputUser::Empty,
        disclaimer: false,
    }]);
    toggle!("Боты", show_bots_in_drawer);
    assert!(
        draw(&ctx, &mut app, vec![])
            .iter()
            .any(|(name, _)| name == "Боты")
    );
    toggle!("Включить режим призрака", show_ghost_toggle_in_tray);
    #[cfg(windows)]
    toggle!("Включить режим стримера", show_streamer_toggle_in_tray);
    app.settings_page = AyuChats;
    toggle!("Отключить приветственный стикер", disable_greeting_sticker);
    toggle!("Показывать ф-ию снимка сообщений", show_message_shot);
    toggle!("TTL", show_auto_delete_button_in_message_field);
    toggle!("Подарок", show_gift_button_in_message_field);
    toggle!("ИИ-редактор", show_ai_editor_button_in_message_field);
    macro_rules! choice {
        ($label:literal,$field:ident) => {{
            let before = app.ayu.$field;
            press(&ctx, &mut app, $label, PointerButton::Primary);
            let target = if before == ContextMenuVisibility::Visible {
                "Скрывать"
            } else {
                "Показывать"
            };
            let texts = draw(&ctx, &mut app, vec![]);
            assert!(
                texts.iter().any(|(s, _)| s.starts_with("Выберите, когда")),
                "{}: {:?}",
                $label,
                texts.iter().rev().take(7).collect::<Vec<_>>()
            );
            let pos = texts.iter().rev().find(|(s, _)| s == target).unwrap().1;
            for pressed in [true, false] {
                draw(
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
            assert_ne!(app.ayu.$field, before, "{}", $label);
        }};
    }
    choice!("Скрыть", show_hide_message_in_context_menu);
    choice!("Сообщения пользователя", show_user_messages_in_context_menu);
    choice!("Детали", show_message_details_in_context_menu);
    choice!("Повторить сообщение", show_repeat_message_in_context_menu);
    choice!(
        "Быстрое добавление Regex-фильтра",
        show_add_filter_in_context_menu
    );
    app.settings_page = AyuOther;
    toggle!("Отчёты об ошибках", crash_reporting);
    let old = app.ayu.adaptive_cover_color;
    crate::ui::extras::music::apply(&mut app, crate::ui::extras::music::Action::Color);
    assert_ne!(old, app.ayu.adaptive_cover_color);
    let restored = AyuSettings::from_json_str(
        &app.ayu.to_json_string().unwrap(),
        ValidationOptions {
            native_translation_available: true,
            max_avatar_corners: 50,
        },
    )
    .unwrap();
    assert_eq!(restored.disable_ads, app.ayu.disable_ads);
    assert_eq!(
        restored.disable_custom_backgrounds,
        app.ayu.disable_custom_backgrounds
    );
    assert_eq!(
        restored.collapse_similar_channels,
        app.ayu.collapse_similar_channels
    );
    assert_eq!(
        restored.hide_similar_channels,
        app.ayu.hide_similar_channels
    );
    assert_eq!(
        restored.disable_open_link_warning,
        app.ayu.disable_open_link_warning
    );
    assert_eq!(
        restored.spoof_webview_as_android,
        app.ayu.spoof_webview_as_android
    );
    assert_eq!(
        restored.increase_webview_height,
        app.ayu.increase_webview_height
    );
    assert_eq!(
        restored.increase_webview_width,
        app.ayu.increase_webview_width
    );
    assert_eq!(
        restored.improve_link_previews,
        app.ayu.improve_link_previews
    );
    assert_eq!(
        restored.disable_greeting_sticker,
        app.ayu.disable_greeting_sticker
    );
    assert_eq!(
        restored.show_hide_message_in_context_menu,
        app.ayu.show_hide_message_in_context_menu
    );
    assert_eq!(
        restored.show_user_messages_in_context_menu,
        app.ayu.show_user_messages_in_context_menu
    );
    assert_eq!(
        restored.show_message_details_in_context_menu,
        app.ayu.show_message_details_in_context_menu
    );
    assert_eq!(
        restored.show_repeat_message_in_context_menu,
        app.ayu.show_repeat_message_in_context_menu
    );
    assert_eq!(
        restored.show_add_filter_in_context_menu,
        app.ayu.show_add_filter_in_context_menu
    );
    assert_eq!(restored.show_message_shot, app.ayu.show_message_shot);
    assert_eq!(
        restored.show_auto_delete_button_in_message_field,
        app.ayu.show_auto_delete_button_in_message_field
    );
    assert_eq!(
        restored.show_gift_button_in_message_field,
        app.ayu.show_gift_button_in_message_field
    );
    assert_eq!(
        restored.show_ai_editor_button_in_message_field,
        app.ayu.show_ai_editor_button_in_message_field
    );
    assert_eq!(restored.round_confirmation, app.ayu.round_confirmation);
    assert_eq!(restored.show_bots_in_drawer, app.ayu.show_bots_in_drawer);
    assert_eq!(
        restored.show_ghost_toggle_in_tray,
        app.ayu.show_ghost_toggle_in_tray
    );
    assert_eq!(
        restored.show_streamer_toggle_in_tray,
        app.ayu.show_streamer_toggle_in_tray
    );
    assert_eq!(
        restored.disable_notifications_delay,
        app.ayu.disable_notifications_delay
    );
    assert_eq!(restored.adaptive_cover_color, app.ayu.adaptive_cover_color);
    assert_eq!(restored.crash_reporting, app.ayu.crash_reporting);
}

#[test]
fn download_folder_is_staged_until_save_and_ask_only_hides_the_path(){
    use crate::config::DownloadFolder;
    let (ctx,mut app)=setup();
    app.settings_page=SettingsPage::Advanced;
    let path=row(&ctx,&mut app,"Путь для сохранения");
    click(&ctx,&mut app,path,PointerButton::Secondary);
    assert!(!frame(&ctx,&mut app,vec![]).iter().any(|(s,_)|s=="Выберите путь для сохранения"));
    for end in ["Отмена","Escape","Сохранить"]{
        let path=row(&ctx,&mut app,"Путь для сохранения");
        click(&ctx,&mut app,path,PointerButton::Primary);
        let temp=row(&ctx,&mut app,"Временная папка (создать на время сеанса)");
        click(&ctx,&mut app,temp,PointerButton::Primary);
        assert!(matches!(app.settings.downloads.folder,DownloadFolder::Default));
        if end=="Escape"{
            key(&ctx,&mut app,egui::Key::Escape);
        }else{
            let pos=row(&ctx,&mut app,end);
            click(&ctx,&mut app,pos,PointerButton::Primary);
        }
        assert_eq!(app.settings_page,SettingsPage::Advanced);
        assert_eq!(matches!(app.settings.downloads.folder,DownloadFolder::Temporary),end=="Сохранить");
    }
    let toggle=row(&ctx,&mut app,"Спрашивать путь для сохранения файла");
    click(&ctx,&mut app,toggle,PointerButton::Primary);
    assert!(app.settings.downloads.ask);
    let rows=frame(&ctx,&mut app,vec![]);
    assert!(rows.iter().any(|(s,_)|s=="Управление памятью устройства"));
    assert!(!rows.iter().any(|(s,_)|s=="Путь для сохранения"));
}

#[cfg(windows)]
#[test]
fn system_tray_and_taskbar_respect_secondary_click_and_exclusion(){
    use crate::config::WorkMode::*;
    let (ctx, mut app) = setup();
    app.settings_page=SettingsPage::Advanced;
    let tray="Показывать иконку в трее";
    let task="Показывать иконку на панели задач";
    let mono="Использовать монохромную иконку";
    let close="При закрытии сворачивать на панель задач";
    let p=row(&ctx,&mut app,tray);
    click(&ctx,&mut app,p,PointerButton::Secondary);
    assert_eq!(app.settings.desktop.mode,WindowAndTray);
    click(&ctx,&mut app,p,PointerButton::Primary);
    assert_eq!(app.settings.desktop.mode,WindowOnly);
    assert!(!frame(&ctx,&mut app,vec![]).iter().any(|r|r.0==mono));
    let p=row(&ctx,&mut app,close);
    click(&ctx,&mut app,p,PointerButton::Primary);
    assert!(app.settings.desktop.close_to_taskbar);
    let p=row(&ctx,&mut app,task);
    click(&ctx,&mut app,p,PointerButton::Primary);
    assert_eq!(app.settings.desktop.mode,TrayOnly);
    let p=row(&ctx,&mut app,mono);
    click(&ctx,&mut app,p,PointerButton::Primary);
    assert!(!app.settings.desktop.monochrome);
    let p=row(&ctx,&mut app,tray);
    click(&ctx,&mut app,p,PointerButton::Primary);
    assert_eq!(app.settings.desktop.mode,WindowOnly);
    assert!(app.settings_save_after.is_some());
}

#[cfg(windows)]
#[test]
fn system_installation_switches_operate_only_on_user_click()->std::io::Result<()>{
    use std::fs;
    let (ctx,mut app)=setup();
    let folder=std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&folder)?;
    fs::create_dir(folder.join("auto"))?;
    fs::create_dir(folder.join("send"))?;
    app.shell_links.root=Some(folder.clone());
    app.settings_page=SettingsPage::Advanced;
    let auto="Запускать Telegram при запуске системы";
    let minimize="Запускать в свёрнутом виде";
    let restore="Восстанавливать последние окна";
    let send="Добавить в меню \"Отправить...\"";
    let has_row=|app:&mut RAyugramApp,title:&str|frame(&ctx,app,vec![]).iter().any(|v|v.0==title);
    for (title,dir) in [(auto,"auto"),(send,"send")] {
        let file=folder.join(dir).join("RAyugram.lnk");
        let at=row(&ctx,&mut app,title);
        assert!(!has_row(&mut app,minimize));
        click(&ctx,&mut app,at,PointerButton::Secondary);
        assert!(!file.exists());
        click(&ctx,&mut app,at,PointerButton::Primary);
        assert!(file.is_file());
        if title==auto{
            let p=row(&ctx,&mut app,minimize);
            assert_eq!(p.y-at.y,42.);
            click(&ctx,&mut app,p,PointerButton::Primary);
            assert!(app.settings.desktop.start_minimized);
        }else{assert!(app.settings.desktop.send_to);}
        app.shell_links.checked=false;
        click(&ctx,&mut app,at,PointerButton::Primary);
        assert!(!file.exists());
        assert!(!app.settings.desktop.start_minimized&&!app.settings.desktop.send_to);
        fs::remove_dir(folder.join(dir))?;
    }
    let at=row(&ctx,&mut app,restore);
    click(&ctx,&mut app,at,PointerButton::Primary);
    assert!(app.settings.desktop.restore_windows);
    assert!(app.settings_save_after.is_some());
    fs::remove_dir(folder)?;
    Ok(())
}

#[cfg(windows)]
#[test]
fn association_menu_and_link_only_register_after_a_primary_click() {
    let (ctx,mut app)=setup();
    app.settings_page=SettingsPage::AyuOther;
    const LABEL:&str="Ассоциировать ссылки с RAyugram";
    let pos=row(&ctx,&mut app,LABEL);
    click(&ctx,&mut app,pos,PointerButton::Secondary);
    row(&ctx,&mut app,"Копировать ссылку");
    assert!(app.suggestion.result.is_none());
    key(&ctx,&mut app,egui::Key::Escape);
    assert_eq!(app.settings_page,SettingsPage::AyuOther);
    assert!(app.suggestion.result.is_none());
    // The native test path uses a unique subtree and rolls back every write.
    let pos=row(&ctx,&mut app,LABEL);
    click(&ctx,&mut app,pos,PointerButton::Primary);
    assert_eq!(app.suggestion.result.as_ref().map(|p|p.0.as_str()),Some("Готово"));
}

#[test]
fn support_divider_context_action_does_not_open_the_dialog(){
    let (ctx,mut app)=setup();
    app.settings_page=SettingsPage::AyuOther;
    let label="Поддержите разработку и получите уникальный значок!";
    let pos=row(&ctx,&mut app,label);
    click(&ctx,&mut app,pos,PointerButton::Secondary);
    row(&ctx,&mut app,"Копировать ссылку");
    key(&ctx,&mut app,egui::Key::Escape);
    let pos=row(&ctx,&mut app,label);
    click(&ctx,&mut app,pos,PointerButton::Primary);
    let mut render=|events|{
        let mut out=ctx.run_ui(egui::RawInput{
            screen_rect:Some(Rect::from_min_size(Pos2::ZERO,Vec2::new(802.,632.))),events,..Default::default()
        },|root|{super::super::profile_badges::overlay(root,&mut app);});
        out.textures_delta.clear();
        out.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.job.text.clone()),_=>None}).collect::<Vec<_>>()
    };
    render(vec![]);
    let rows=render(vec![]);
    for title in ["Поддержать разработку","Сделать пожертвование","Отправить подтверждение платежа","Получить значок","Закрыть"]{
        assert!(rows.iter().any(|s|s==title),"{title} {rows:?}");
    }
    render(vec![Event::Key{key:egui::Key::Escape,physical_key:None,pressed:true,repeat:false,modifiers:Modifiers::NONE}]);
    assert!(render(vec![]).is_empty());
    assert_eq!(app.settings_page,SettingsPage::AyuOther);
    assert!(app.sending.is_empty());
}

#[test]
fn notification_search_tone_dialog_and_menu_unwind_without_writes() {
    use crate::telegram::{
        channel_tools::Tone,
        settings_notifications::{Category,ExtraAction,ExtraValues,Values},
    };
    let (ctx,mut app)=setup();
    let private=Category::Private;
    let index=private as usize;
    app.notifications[index].values=Some(Values{until:0,tone:Tone::Default});
    app.notification_settings.apply(ExtraAction::Tones,Ok(ExtraValues::Tones(vec![(654,"Мелодия".into())])));
    app.notification_settings.receive_exceptions(private,Ok(vec![]),std::iter::empty(),&Default::default());
    app.settings_search_active=true;
    app.settings_search="сигнал уведом".into();
    let title="Сигнал уведомлений";
    let pos=row(&ctx,&mut app,title);
    click(&ctx,&mut app,pos,PointerButton::Primary);
    assert_eq!(app.settings_page,SettingsPage::Notifications);
    assert_eq!(app.notification_settings.title(),Some("Личные чаты"));
    let tone=row(&ctx,&mut app,title);
    click(&ctx,&mut app,tone,PointerButton::Secondary);
    assert!(!frame(&ctx,&mut app,vec![]).iter().any(|(s,_)|s=="Звук уведомлений"));
    click(&ctx,&mut app,tone,PointerButton::Primary);
    let saved=row(&ctx,&mut app,"Мелодия");
    click(&ctx,&mut app,saved,PointerButton::Secondary);
    row(&ctx,&mut app,"Удалить");
    key(&ctx,&mut app,egui::Key::Escape);
    row(&ctx,&mut app,"Мелодия");
    key(&ctx,&mut app,egui::Key::Escape);
    row(&ctx,&mut app,title);
    assert_eq!(app.notification_settings.title(),Some("Личные чаты"));
    key(&ctx,&mut app,egui::Key::Escape);
    row(&ctx,&mut app,title);
    assert_eq!(app.settings_page,SettingsPage::Main);
    assert!(app.settings_search_active && app.show_settings);
    assert_eq!(app.settings_search,"сигнал уведом");
    assert!(!app.notifications[index].pending);
    assert_eq!(app.notifications[index].values.unwrap().tone,Tone::Default);
}

#[test]
fn notification_exception_menu_uses_peer_kind_and_both_buttons() {
    use crate::{app::test_dialog,model::ChatKind,telegram::{
        channel_tools::Tone,
        settings_notifications::{Category,ExtraAction,ExtraValues,Values,exceptions::Entry},
    }};
    for (category,kind,id,expected) in [
        (Category::Private,ChatKind::Private,133,"Показать профиль"),
        (Category::Groups,ChatKind::Group,-134,"Информация о группе"),
        (Category::Channels,ChatKind::Channel,-1000000000135,"Описание канала")
    ] {
        let (ctx,mut app)=setup();
        app.settings_page=SettingsPage::Notifications;
        let mut chat=test_dialog(id);
        chat.kind=kind;
        chat.broadcast=category==Category::Channels;
        chat.title="Проверка исключения".into();
        app.notifications[category as usize].values=Some(Values{until:0,tone:Tone::Default});
        app.notification_settings.apply(ExtraAction::Tones,Ok(ExtraValues::Tones(vec![])));
        app.notification_settings.receive_exceptions(category,Ok(vec![Entry{chat,until:i32::MAX,tone:None}]),std::iter::empty(),&Default::default());
        let cat=row(&ctx,&mut app,category.title());
        click(&ctx,&mut app,cat,PointerButton::Primary);
        for button in [PointerButton::Secondary,PointerButton::Primary] {
            let pos=row(&ctx,&mut app,"Проверка исключения");
            click(&ctx,&mut app,pos,button);
            let first=row(&ctx,&mut app,expected);
            let next=row(&ctx,&mut app,"Выбрать звук");
            assert!((next.y-first.y-45.).abs()<=1.);
            if button==PointerButton::Secondary {
                key(&ctx,&mut app,egui::Key::Escape);
                assert_eq!(app.notification_settings.title(),Some(category.title()));
            } else {
                click(&ctx,&mut app,first,PointerButton::Primary);
                assert_eq!(app.peer_info.chat,Some(id));
                assert!(app.peer_info.in_settings());
            }
            assert!(app.show_settings);
            assert_eq!(app.selected_chat,None);
            assert!(!app.notify_pending(id));
        }
    }
}

#[test]
fn experimental_flags_preserve_parent_search_and_route_by_reference(){
    let (ctx,mut app)=setup();
    app.open_settings(SettingsPage::Advanced);
    frame(&ctx,&mut app,vec![]);
    app.open_settings(SettingsPage::Experimental);
    let p=row(&ctx,&mut app,"Keep unmuted unread chats on top");
    click(&ctx,&mut app,p,PointerButton::Secondary);
    let link=row(&ctx,&mut app,"Copy deep link");
    assert!(!app.settings.experimental.unread_on_top);
    click(&ctx,&mut app,link,PointerButton::Secondary);
    let value=ctx.data(|d|d.get_temp::<String>(egui::Id::unique("test-clipboard")));
    assert_eq!(value.as_deref(),Some("tg://settings/experimental/dialogs-unread-on-top"));
    let p=row(&ctx,&mut app,"Keep unmuted unread chats on top");
    click(&ctx,&mut app,p,PointerButton::Primary);
    assert!(app.settings.experimental.unread_on_top);
    let mut test=|id,unread|{
        let mut c=crate::ui::chats::tests::private_chat(id);
        c.pinned=id==1;c.pin_order=None;
        c.unread=unread;
        app.chats.push(c);
    };
    test(1,0);test(2,0);test(3,1);test(4,1);test(5,0);
    app.rebuild_filter();
    assert_eq!(app.visible_chats,vec![1,3,4,2,5]);
    click(&ctx,&mut app,p,PointerButton::Primary);
    app.rebuild_filter();
    assert_eq!(app.visible_chats,vec![1,2,3,4,5]);
    let field=row(&ctx,&mut app,"Поиск");
    click(&ctx,&mut app,field+egui::vec2(20.,0.),PointerButton::Primary);
    assert!(ctx.memory(|m|m.focused().is_some()),"no focused search input at {field:?}");
    frame(&ctx,&mut app,vec![Event::Text("bubble".into())]);
    let p=row(&ctx,&mut app,"Use small message bubble radius");
    assert!(!frame(&ctx,&mut app,vec![]).iter().any(|(s,_)|s=="Chats"));
    click(&ctx,&mut app,p,PointerButton::Primary);
    assert_eq!(app.settings_page,SettingsPage::AyuChats);
    frame(&ctx,&mut app,vec![]);
    key(&ctx,&mut app,egui::Key::Escape);
    assert_eq!(app.settings_page,SettingsPage::Experimental);
    key(&ctx,&mut app,egui::Key::Escape);
    assert_eq!(app.settings_page,SettingsPage::Advanced);
}

#[test]
fn experimental_direct_link_does_not_create_a_phantom_parent(){
    let (ctx,mut app)=setup();
    app.show_settings=false;
    crate::ui::protocol::open_protocol(&mut app,"tg://settings/experimental/dialogs-mute-icon");
    assert_eq!(app.settings_page,SettingsPage::Experimental);
    assert!(!app.settings.experimental.mute_icon);
    row(&ctx,&mut app,"Mute icon in dialogs");
    key(&ctx,&mut app,egui::Key::Escape);
    assert!(!app.show_settings);
}

#[test]
fn shortcut_search_is_pinned_and_does_not_shorten_the_final_shortcut_row(){
    let (ctx,mut app)=setup();
    app.open_settings(SettingsPage::Shortcuts);
    let first=row(&ctx,&mut app,"Закрытие окна");
    let search=row(&ctx,&mut app,"Поиск");
    // frame() returns a click point 8 px below the text origin, not
    // the centre of the 19 px Open Sans line. Compare actual row centres.
    // The pinned search ends at y=142 (40 + 56 + 46) without the caption.
    let center = |hit: f32| hit - 8. + 19. / 2.;
    let first_center = 40. + 56. + 46. + 6. + 38. / 2.;
    assert!((center(first.y) - first_center).abs() <= 0.5, "{first:?}");
    let bottom=wheel(&ctx,&mut app,-6000.);
    assert_eq!(row(&ctx,&mut app,"Поиск"),search);
    let y=bottom.iter().find(|(s,_)|s=="Следующий медиафайл").unwrap().1.y;
    let last_center = 1048. - 40. - 6. - 38. / 2.;
    assert!((center(y) - last_center).abs() <= 1., "last row at {y}");
}

#[test]
fn shortcut_search_edits_filter_with_the_plain_context_menu() {
    use PointerButton::{Primary, Secondary};
    let (ctx, mut app) = setup();
    app.open_settings(SettingsPage::Shortcuts);
    let search = row(&ctx, &mut app, "Поиск");
    click(&ctx, &mut app, search, Secondary);
    let undo = row(&ctx, &mut app, "Отменить");
    let select = row(&ctx, &mut app, "Выбрать всё");
    assert!((select.y - undo.y - 220.).abs() < 2.);
    assert!(!frame(&ctx, &mut app, vec![]).iter().any(|(s, _)| s == "Форматирование"));
    key(&ctx, &mut app, egui::Key::Escape);
    assert!(app.show_settings && !egui::Popup::is_any_open(&ctx));
    assert_eq!(app.settings_page, SettingsPage::Shortcuts);
    click(&ctx, &mut app, search, Primary);
    frame(&ctx, &mut app, vec![Event::Text("запис гол".into())]);
    row(&ctx, &mut app, "Запись голосового сообщения");
    assert!(!frame(&ctx, &mut app, vec![]).iter().any(|(s, _)| s == "Закрытие окна"));
    click(&ctx, &mut app, search, Secondary);
    let select = row(&ctx, &mut app, "Выбрать всё");
    click(&ctx, &mut app, select, Primary);
    click(&ctx, &mut app, search, Secondary);
    let delete = row(&ctx, &mut app, "Удалить");
    click(&ctx, &mut app, delete, Primary);
    row(&ctx, &mut app, "Закрытие окна");
    click(&ctx, &mut app, search, Secondary);
    let undo = row(&ctx, &mut app, "Отменить");
    click(&ctx, &mut app, undo, Primary);
    row(&ctx, &mut app, "Запись голосового сообщения");
    assert!(!frame(&ctx, &mut app, vec![]).iter().any(|(s, _)| s == "Закрытие окна"));
}

#[test]
fn search_theme_commands_copy_locally_and_navigate_without_switching() {
    use PointerButton::{Primary, Secondary};
    let (ctx, mut app) = setup();
    app.settings_search_active = true;
    app.settings_search = "темы".into();
    let night = app.settings.system_night;
    let result = row(&ctx, &mut app, "Смена темы на ночную");
    click(&ctx, &mut app, result, Secondary);
    let copy = row(&ctx, &mut app, "Копировать ссылку");
    click(&ctx, &mut app, copy, Primary);
    let copied = ctx.data(|data| data.get_temp::<String>(egui::Id::unique("test-clipboard")));
    assert_eq!(copied.as_deref(), Some("tg://settings/appearance/auto-night-mode"));
    assert!(app.settings_search_active);
    let result = row(&ctx, &mut app, "Смена темы на ночную");
    click(&ctx, &mut app, result, Primary);
    row(&ctx, &mut app, "Смена темы на ночную");
    assert_eq!(app.settings_page, SettingsPage::Chat);
    assert!(!app.settings_search_active);
    assert_eq!(app.settings.system_night, night);
    key(&ctx, &mut app, egui::Key::Escape);
    assert!(app.settings_search_active);
    assert_eq!(app.settings_search, "темы");
    assert_eq!(app.settings.recent_settings["42"], ["appearance/auto-night-mode"]);
}

#[test]
fn search_main_result_preserves_each_request_across_nested_search_and_back() {
    let (ctx, mut app) = setup();
    app.settings_search_active = true;
    app.settings_search = "заряд".into();
    let item = row(&ctx, &mut app, "Заряд батареи и анимация");
    click(&ctx, &mut app, item, PointerButton::Primary);
    row(&ctx, &mut app, "Мой аккаунт");
    assert!(!app.settings_search_active);
    assert_eq!(app.settings_page, SettingsPage::Main);
    assert_eq!(app.settings_search_return.len(), 1);
    click(&ctx, &mut app, egui::pos2(562., 92.), PointerButton::Primary);
    assert!(app.settings_search_active);
    assert!(app.settings_search.is_empty());
    app.settings_search = "сочетан".into();
    row(&ctx, &mut app, "Сочетания клавиш");
    key(&ctx, &mut app, egui::Key::Enter);
    assert_eq!(app.settings_page, SettingsPage::Shortcuts);
    frame(&ctx, &mut app, vec![]);
    key(&ctx, &mut app, egui::Key::Escape);
    assert_eq!(app.settings_search, "сочетан");
    assert!(app.settings_search_active);
    frame(&ctx, &mut app, vec![]);
    key(&ctx, &mut app, egui::Key::Escape);
    assert!(!app.settings_search_active);
    row(&ctx, &mut app, "Мой аккаунт");
    click(&ctx, &mut app, egui::pos2(310., 92.), PointerButton::Primary);
    assert_eq!(app.settings_search, "заряд");
    assert!(app.settings_search_active);
    let results = frame(&ctx, &mut app, vec![]);
    let second = results.iter().filter(|r| r.0 == "Заряд батареи и анимация").nth(1).unwrap().1;
    click(&ctx, &mut app, second, PointerButton::Primary);
    assert_eq!(app.settings_page, SettingsPage::Advanced);
    assert_eq!(app.settings.recent_settings["42"], [
        "advanced?highlight=advanced/power_saving", "?highlight=main/power",
    ]);
}

#[test]
fn power_direct_link_can_be_cancelled_without_opening_main_settings() {
    let (ctx, mut app) = setup();
    app.show_settings = false;
    app.settings_animation = Default::default();
    let saved = app.settings.power;
    crate::ui::protocol::open_protocol(&mut app, "tg://settings/power-saving/emoji");
    row(&ctx, &mut app, "Энергосбережение");
    assert!(!app.show_settings && app.power.is_open());
    key(&ctx, &mut app, egui::Key::Escape);
    assert!(!app.power.is_open() && !app.show_settings);
    assert_eq!(app.settings.power, saved);
}

#[test]
fn power_search_highlights_the_visible_row_above_its_label_only_during_the_pulse() {
    use crate::ui::{power::MENU_TITLE, theme::color};
    for (index, page) in [(0, SettingsPage::Main), (1, SettingsPage::Advanced)] {
        let (ctx, mut app) = setup();
        app.settings_search_active = true;
        app.settings_search = "заряд".into();
        row(&ctx, &mut app, MENU_TITLE);
        let target = frame(&ctx, &mut app, vec![]).into_iter()
            .filter(|(title, _)| title == MENU_TITLE).nth(index).unwrap().1;
        click(&ctx, &mut app, target, PointerButton::Primary);
        assert_eq!(app.settings_page, page);
        let start = ctx.input(|i| i.time);
        // ScrollArea records the target after measuring the new page and
        // applies the new offset to the next layout. Sample the settled frame.
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![]);
        for (elapsed, visible) in [(0.3, false), (1.15, true), (2.1, false)] {
            let out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960., 1048.))),
                    time: Some(start + elapsed),
                    ..Default::default()
                },
                |root| show_ayu_settings(&mut app, root, 0.),
            );
            let (label_index, pos) = out.shapes.iter().enumerate().find_map(|(i, s)| {
                if let egui::Shape::Text(t) = &s.shape
                    && t.galley.job.text == MENU_TITLE && s.clip_rect.contains(t.pos)
                {
                    return Some((i, t.pos));
                }
                None
            }).expect("visible search target");
            let fill = color("windowBgActive").gamma_multiply(0.4);
            let pulse = out.shapes.iter().position(|s| matches!(&s.shape,
                egui::Shape::Rect(r) if r.fill == fill && r.rect.contains(pos)
                    && r.rect.width() == 392. && s.clip_rect.contains(pos)));
            assert_eq!(pulse.is_some(), visible, "{page:?} at {elapsed}");
            if let Some(pulse) = pulse {
                assert!(pulse > label_index, "overlay must tint the label too");
            }
        }
        assert!(!app.power.is_open());
    }
}

#[test]
fn chat_result_check_is_passive_and_copies_the_exact_control_link() {
    use egui::PointerButton::*;
    let (ctx, mut app) = setup();
    app.settings_search_active = true;
    app.settings_search = "эмодзи".into();
    let initial = app.appearance;
    let name = "Автозамена эмодзи";
    let p = row(&ctx, &mut app, name);
    assert!((p.x - 348.).abs() <= 2., "{p:?}");
    let mark = Pos2::new(p.x - 33., p.y + 10.);
    click(&ctx, &mut app, mark, Secondary);
    let copy = row(&ctx, &mut app, "Копировать ссылку");
    click(&ctx, &mut app, copy, Primary);
    let copied = ctx.data(|d| d.get_temp::<String>(egui::Id::unique("test-clipboard")));
    assert_eq!(copied.as_deref(), Some("tg://settings/appearance?highlight=chat/replace-emoji"));
    assert!(app.settings_search_active);
    assert_eq!(row(&ctx, &mut app, name), p);
    assert!(!egui::Popup::is_any_open(&ctx));
    click(&ctx, &mut app, mark, Primary);
    // First show measures the new scroll area and requests the centered row.
    frame(&ctx, &mut app, vec![]);
    let target = row(&ctx, &mut app, name);
    assert_eq!(app.settings_page, SettingsPage::Chat);
    // This fixture draws the content without Windows' 24px caption.
    let scroll_center = (40. + 56. + 1048.) / 2.;
    assert!((target.y - scroll_center).abs() <= 2., "{target:?}");
    assert_eq!(app.appearance, initial);
    click(&ctx, &mut app, target, Secondary);
    assert!(!egui::Popup::is_any_open(&ctx));
    assert_eq!(app.appearance, initial);
    click(&ctx, &mut app, target, Primary);
    assert_ne!(app.appearance.emoji_input.replace, initial.emoji_input.replace);
    assert_eq!(app.settings.emoji_input.replace, app.appearance.emoji_input.replace);
    key(&ctx, &mut app, egui::Key::Escape);
    assert!(app.settings_search_active);
    assert_eq!(app.settings_search, "эмодзи");
}

#[test]
fn chat_layout_checkbox_tracks_the_history_width_even_when_it_is_off() {
    use egui::PointerButton::*;
    use crate::ui::appearance::{ADAPTIVE_LABEL, observe_history_width};
    let (ctx, mut app) = setup();
    app.open_settings(SettingsPage::Chat);
    let resize = |width| {
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.set_width(width);
            observe_history_width(ui);
        });
        out.textures_delta.clear();
    };
    resize(879.);
    let quick = row(&ctx, &mut app, "Быстрое действие с чатом");
    assert!(!frame(&ctx, &mut app, vec![]).iter().any(|(s,_)| s == ADAPTIVE_LABEL));
    resize(880.);
    let title = row(&ctx, &mut app, ADAPTIVE_LABEL);
    let shifted = row(&ctx, &mut app, "Быстрое действие с чатом");
    assert_eq!(shifted.y - quick.y, 32.);
    assert!(app.appearance.adaptive_for_wide);
    click(&ctx, &mut app, title, Secondary);
    assert!(app.appearance.adaptive_for_wide);
    click(&ctx, &mut app, title, Primary);
    assert!(!app.appearance.adaptive_for_wide && !app.settings.adaptive_for_wide);
    let mut stored = serde_json::to_value(&app.settings).unwrap();
    let read = |s| serde_json::from_value::<crate::config::Settings>(s).unwrap().adaptive_for_wide;
    assert!(!read(stored.clone()));
    stored.as_object_mut().unwrap().remove("adaptive_for_wide");
    assert!(read(stored));
    resize(1400.);
    let tick = row(&ctx, &mut app, ADAPTIVE_LABEL) - egui::vec2(30., 0.);
    click(&ctx, &mut app, tick, Primary);
    assert!(app.appearance.adaptive_for_wide && app.settings.adaptive_for_wide);
    resize(626.);
    assert_eq!(row(&ctx, &mut app, "Быстрое действие с чатом"), quick);
}

#[test]
fn nested_check_result_navigates_without_toggling_or_remembering_expansion() {
    use egui::PointerButton::{Primary, Secondary};
    let (ctx, mut app) = setup();
    app.settings_search_active = true;
    app.settings_search = "увеличить".into();
    let state = app.ayu.increase_webview_height;
    let (label, parent) = ("Увеличить высоту", "Увеличить размер окна");
    let at = row(&ctx, &mut app, label) + Vec2::new(-33., 10.);
    click(&ctx, &mut app, at, Secondary);
    let copy = row(&ctx, &mut app, "Копировать ссылку");
    click(&ctx, &mut app, copy, Primary);
    check_link_copy(&ctx, &mut app, "biggerWindow/Увеличить высоту");
    for iteration in 0..2 {
        let at = row(&ctx, &mut app, label) + Vec2::new(-33., 10.);
        click(&ctx, &mut app, at, Primary);
        let p = row(&ctx, &mut app, parent);
        assert_eq!(app.settings_page, SettingsPage::AyuGeneral);
        assert_eq!(app.ayu.increase_webview_height, state);
        assert!(!frame(&ctx, &mut app, vec![]).iter().any(|(s, _)| s == label));
        if iteration == 1 {
            break;
        }
        click(&ctx, &mut app, p, Primary);
        for _ in 0..12 {
            frame(&ctx, &mut app, vec![]);
        }
        let first = row(&ctx, &mut app, label);
        let second = row(&ctx, &mut app, "Увеличить ширину");
        assert_eq!(second.y - first.y, 38.);
        click(&ctx, &mut app, first, Secondary);
        assert!(!egui::Popup::is_any_open(&ctx));
        key(&ctx, &mut app, egui::Key::Escape);
        assert_eq!(app.settings_search, "увеличить");
        assert!(app.settings_search_active);
    }
}

#[test]
fn reaction_group_clicks_invert_only_the_requested_chat_kinds() {
    use egui::PointerButton::{Primary, Secondary};
    let (ctx, mut app) = setup();
    app.settings_page = SettingsPage::AyuChats;
    app.ayu.show_channel_reactions = true;
    app.ayu.show_group_reactions = true;
    app.ayu.show_private_chat_reactions = true;
    let title = row(&ctx, &mut app, "Скрыть реакции");
    let section = row(&ctx, &mut app, "Группы и каналы");
    click(&ctx, &mut app, title, Primary);
    let intermediate = row(&ctx, &mut app, "Группы и каналы");
    for _ in 0..12 {
        frame(&ctx, &mut app, vec![]);
    }
    let after = row(&ctx, &mut app, "Группы и каналы");
    assert_eq!(after.y - section.y, 3. * 38.);
    assert!(section.y < intermediate.y && intermediate.y < after.y);
    let values = |a: &RAyugramApp| [
        a.ayu.show_channel_reactions, a.ayu.show_group_reactions, a.ayu.show_private_chat_reactions,
    ];
    for (index, name) in ["Каналы", "Группы", "Личные чаты"].into_iter().enumerate() {
        let p = row(&ctx, &mut app, name);
        assert_eq!(p.y - title.y, 38. * (index + 1) as f32);
        click(&ctx, &mut app, p, Secondary);
        assert!(!egui::Popup::is_any_open(&ctx));
        assert_eq!(values(&app), [true; 3]);
        click(&ctx, &mut app, p, Primary);
        let mut expected = [true; 3];
        expected[index] = false;
        assert_eq!(values(&app), expected);
        click(&ctx, &mut app, Pos2::new(640., title.y), Primary);
        assert_eq!(values(&app), [true; 3]);
    }
    click(&ctx, &mut app, Pos2::new(640., title.y), Primary);
    assert_eq!(values(&app), [false; 3]);
}

#[test]
fn history_timer_from_profile_distinguishes_back_escape_and_dismiss_layer() {
    for (button, keep_profile) in [
        (Some(Pos2::new(310., 68.)), true),
        (None, true),
        (Some(Pos2::new(648., 68.)), false),
        (Some(Pos2::new(726., 244.)), false),
    ] {
        let (ctx, mut app) = setup();
        app.chats.push(crate::app::test_dialog(88));
        app.peer_info.chat = Some(88);
        app.open_settings(SettingsPage::HistoryTtl);
        app.privacy_overview.standalone_timer = true;
        row(&ctx, &mut app, "Автоудаление сообщений");
        if let Some(pos) = button {
            click(&ctx, &mut app, pos, PointerButton::Secondary);
            assert!(app.show_settings);
            click(&ctx, &mut app, pos, PointerButton::Primary);
        } else {
            key(&ctx, &mut app, egui::Key::Escape);
        }
        assert!(!app.show_settings && !app.privacy_overview.standalone_timer, "{button:?}");
        assert_eq!(app.peer_info.chat, keep_profile.then_some(88), "{button:?}");
    }
}

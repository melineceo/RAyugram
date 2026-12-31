use super::*;
use crate::ui::{SettingsPage, settings_profile::scenario::Scenario};
use egui::{
    Key,
    PointerButton::{Primary, Secondary},
    pos2,
};

fn settings(desktop: bool, sound: bool) -> Scenario {
    let mut s = Scenario::new(SettingsPage::Notifications);
    s.app.settings.notifications.desktop = desktop;
    s.app.settings.notifications.sound = sound;
    for row in &mut s.app.notifications {
        row.receive(Ok(Values {
            until: 0,
            tone: Tone::Default,
        }));
    }
    let state = &mut s.app.notification_settings;
    for row in &mut state.exceptions.list {
        row.receive(Ok(Vec::new()));
    }
    state
        .tones
        .receive(Ok(vec![(10, "Аудиофайл 8 мая 2025 в 23:31".into())]));
    s.ctx.clear_animations();
    s.rows();
    s
}

#[test]
fn desktop_preview_and_volume_have_independent_switches() {
    for desktop in [true, false] {
        for sound in [true, false] {
            let mut s = settings(desktop, sound);
            for native in [true, false] {
                s.app.settings.notifications.native = native;
                let rows = s.rows();
                let visible = |name: &str| rows.iter().any(|(text, _)| text == name);
                assert_eq!(visible("Громкость"), sound);
                assert_eq!(visible("Дино"), desktop);
                let expected =
                    328. + if desktop { 128. } else { 0. } + if sound { 64. } else { 0. };
                let y = s.point("Уведомления из чатов").y;
                assert!((y - expected).abs() <= 2., "{y}, wanted {expected}");
            }
        }
    }
}
#[test]
fn sound_and_banner_row_respond_to_primary_click_without_changing_each_other() {
    let mut s = settings(false, false);
    for (label, sound) in [("Звук", true), ("Уведомления на рабочем столе", false)]
    {
        let p = s.point(label);
        s.click(p, Secondary);
        assert_eq!(s.app.settings.notifications.sound, !sound);
        assert!(!s.app.settings.notifications.desktop);
        s.click(p, Primary);
        s.ctx.clear_animations();
        assert!(s.app.settings.notifications.sound);
        assert_eq!(s.app.settings.notifications.desktop, !sound);
        assert!(s.rows().iter().any(|(text, _)| text == "Громкость"));
    }
}
#[test]
fn quiet_category_and_nested_tone_popup_close_one_level_at_a_time() {
    let mut s = settings(false, false);
    let p = s.point("Личные чаты");
    s.click(p, Secondary);
    assert!(s.app.notification_settings.page.is_none());
    s.click(p, Primary);
    let p = s.point("Сигнал уведомлений");
    assert!((p.y - 268.).abs() <= 2.);
    assert!(
        !s.rows()
            .iter()
            .any(|(label, _)| label.starts_with("Громкость"))
    );
    s.click(p, Secondary);
    assert!(s.app.notification_settings.tone.is_none());
    s.click(p, Primary);
    s.app.notification_settings.tones.pending = false;
    let item = s.point("Аудиофайл 8 мая 2025 в 23:31");
    assert!((item.y - 514.).abs() <= 2., "{item:?}");
    assert!((s.point("Загрузить звук").y - 552.).abs() <= 2.);
    let no_sound = s.point("Без звука");
    s.click(no_sound, Secondary);
    assert!(!s.rows().iter().any(|(s, _)| s == "Удалить"));
    s.click(pos2(433., item.y), Secondary);
    let delete = s.point("Удалить");
    assert!((delete.y - item.y - 22.).abs() < 2., "{delete:?}");
    s.key(Key::Escape);
    assert!(!s.rows().iter().any(|(s, _)| s == "Удалить"));
    assert!(s.app.notification_settings.tone.is_some());
    s.click(no_sound, Primary);
    let cancel = s.point("Отмена");
    s.click(cancel, Primary);
    assert!(s.app.notification_settings.tone.is_none());
    assert!(matches!(
        s.app.notification_settings.page,
        Some(Page::Category(Category::Private))
    ));
    assert_eq!(s.app.notifications[0].values.unwrap().tone, Tone::Default);
    assert!(!s.app.notifications[0].pending);
}

#[test]
fn exception_picker_preserves_size_and_routes_both_buttons_and_escape() {
    use crate::{app::test_dialog, telegram::filters::test_filter_dialog};
    let mut s = settings(false, false);
    s.app.notification_settings.page = Some(Page::Category(Category::Private));
    for id in 301..327 {
        let mut chat = test_dialog(id);
        chat.title = format!("Чат {id}");
        chat.username = Some(format!("name_{id}"));
        chat.presence = Some(crate::model::Presence::Recently);
        s.app.filter_dialogs.insert(id, test_filter_dialog(id));
        if id < 326 {
            s.app.chats.push(chat);
        } else {
            s.app.archived_chats.push(chat);
        }
    }
    let add = s.point("Добавить исключение");
    s.click(add, Secondary);
    assert!(s.app.notification_settings.picker.is_none());
    s.click(add, Primary);
    let row = s.point("Чат 301");
    assert!((row.y - 155.).abs() < 2., "{row:?}");
    assert!((s.point("был(а) недавно").y - 176.).abs() < 2.);
    for button in [Secondary, Primary] {
        s.click(row, button);
        assert!((s.point("Выбрать звук").y - row.y - 22.).abs() < 2.);
        assert!(
            s.rows()
                .iter()
                .any(|(name, _)| name == "Выключить уведомления")
        );
        s.key(Key::Escape);
        assert!(!s.rows().iter().any(|(name, _)| name == "Выбрать звук"));
        assert!(s.app.notification_settings.picker.is_some());
    }
    let p = pos2(434., 105.);
    s.click(p, Primary);
    s.draw(vec![egui::Event::Text("@name_326".into())]);
    let matched = s.point("Чат 326");
    assert_eq!(matched.y, row.y);
    assert!(!s.rows().iter().any(|(name, _)| name == "Чат 301"));
    s.click(matched, Primary);
    let select = s.point("Выбрать звук");
    s.click(select, Primary);
    s.app.notification_settings.tones.pending = false;
    s.point("Звук уведомлений");
    assert!(!s.rows().iter().any(|(name, _)| name == "Чат 326"));
    s.key(Key::Escape);
    assert!(s.app.notification_settings.tone.is_none());
    assert_eq!(s.point("Чат 326"), matched);
    s.click(p, Secondary);
    s.point("Выбрать всё");
    s.key(Key::Escape);
    assert!(s.app.notification_settings.picker.is_some());
    s.point("Чат 326");
    s.key(Key::Escape);
    assert_eq!(s.point("Чат 301"), row);
    let cancel = s.point("Отмена");
    assert!((cancel.y - 1010.).abs() < 2.);
    s.click(cancel, Primary);
    assert!(s.app.notification_settings.picker.is_none());
    assert!(s.app.notification_settings.adding.is_none());
    assert!(!s.app.notifications[0].pending);
    assert!(s.app.worker.is_none());
}

#[test]
fn time_picker_menu_and_numeric_fields_are_scoped_to_the_draft() {
    let mut s = settings(false, false);
    s.app.notification_settings.page = Some(Page::Category(Category::Private));
    let enabled = s.point("Включить уведомления");
    s.click(enabled, Secondary);
    let p = s.point("Выключить на время…");
    s.click(p, Primary);
    let p = s.point("30 минут");
    s.click(p, Secondary);
    s.ctx.clear_animations();
    assert!((s.point("30 минут").y - 534.).abs() < 2.);
    s.key(Key::PageDown);
    s.ctx.clear_animations();
    assert!((s.point("8 часов").y - 534.).abs() < 2.);
    s.click(pos2(614., 411.), Secondary);
    assert!(!s.rows().iter().any(|(t, _)| t == "Настроить"));
    s.click(pos2(614., 411.), Primary);
    let customize = s.point("Настроить");
    assert!((customize.y - 433.).abs() < 2.);
    s.click(customize, Primary);
    let hours = s.point("8");
    assert!(
        (hours.x - 458.).abs() < 3. && (hours.y - 533.).abs() < 3.,
        "{hours:?}"
    );
    s.click(hours, Secondary);
    s.point("Выбрать всё");
    s.key(Key::Escape);
    s.point("8");
    let p = s.point("Отмена");
    s.click(p, Primary);
    s.point("8 часов");
    s.key(Key::Escape);
    assert!(s.app.notification_settings.mute.is_none());
    assert!(!s.app.notifications[0].pending);
    assert!(s.app.settings.notifications.mute_periods.is_empty());
}

#[test]
fn mute_from_secondary_menu_and_enter_sends_only_the_selected_draft() {
    for custom in [false, true] {
        let mut s = settings(false, false);
        s.app.notification_settings.page = Some(Page::Category(Category::Private));
        let (worker, mut rx) = crate::telegram::TelegramHandle::capture();
        s.app.worker = Some(worker);
        let enabled = s.point("Включить уведомления");
        s.click(enabled, Secondary);
        let picker = s.point("Выключить на время…");
        s.click(picker, Secondary);
        s.point("15 минут");
        s.click(pos2(614., 411.), Primary);
        s.point("Настроить");
        s.key(Key::Escape);
        s.point("15 минут");
        if custom {
            s.click(pos2(614., 411.), Primary);
            let menu = s.point("Настроить");
            s.click(menu, Secondary);
            s.point("8");
        }
        assert!(!s.app.notifications[0].pending);
        let duration = if custom { 8 * 3600 } else { 900 };
        let before = chrono::Utc::now().timestamp() + duration;
        s.key(Key::Enter);
        let after = chrono::Utc::now().timestamp() + duration;
        assert!(s.app.notification_settings.mute.is_none());
        let mut commands = Vec::new();
        while let Ok(command) = rx.try_recv() {
            if let Command::NotifyCategory {
                category: Category::Private,
                change: Some(Change::MuteUntil(until)),
                ..
            } = command
            {
                commands.push(i64::from(until));
            }
        }
        assert_eq!(commands.len(), 1);
        assert!((before..=after).contains(&commands[0]));
        assert_eq!(s.app.settings.notifications.mute_periods.is_empty(), custom);
    }
}

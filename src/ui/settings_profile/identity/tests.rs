use super::*;
use crate::ui::{SettingsPage, settings_profile::scenario::Scenario};
use egui::{Key, PointerButton::*, pos2};
#[test]
fn name_form_follows_keyboard_order_and_unmodified_save_sends_nothing() {
    let mut s = Scenario::new(SettingsPage::Account);
    let name = s.point("Имя");
    s.click(name, Secondary);
    s.point("Копировать имя");
    s.key(Key::Escape);
    s.rows();
    s.click(name, Primary);
    let title = s.point("Редактирование имени");
    assert!((title.y - 438.).abs() < 3., "{title:?}");
    let previous = s.ctx.memory(|m| m.focused()).unwrap();
    s.key(Key::Enter);
    s.rows();
    let last = s.ctx.memory(|m| m.focused()).unwrap();
    assert_ne!(previous, last);
    assert!(!s.app.profile_editor.pending);
    s.key(Key::Enter);
    s.rows();
    assert!(s.app.profile_editor.dialog.is_none() && !s.app.profile_editor.pending);
    assert_eq!(s.app.account.name, "Пример Тест");
}
#[test]
fn name_input_menu_uses_selection_and_undo_does_not_reuse_closed_drafts() {
    let mut s = Scenario::new(SettingsPage::Account);
    let name = s.point("Имя");
    s.click(name, Primary);
    s.rows();
    let input = pos2(390., 500.);
    s.click(input, Secondary);
    let all = s.point("Выбрать всё");
    assert!((all.y - 744.).abs() < 4., "{all:?}");
    s.click(all, Primary);
    s.rows();
    s.click(input, Secondary);
    let delete = s.point("Удалить");
    s.click(delete, Primary);
    let first = |s: &Scenario| match s.app.profile_editor.dialog.as_ref() {
        Some(Dialog::Identity(Fields {
            draft: Change::Name { first, .. },
            ..
        })) => first.clone(),
        _ => panic!("name editor closed too early"),
    };
    assert_eq!(first(&s), "");
    s.rows();
    s.click(input, Secondary);
    let undo = s.point("Отменить");
    s.click(undo, Primary);
    assert_eq!(first(&s), "Пример");
    s.key(Key::Escape);
    s.rows();
    assert!(s.app.profile_editor.dialog.is_none() && s.app.show_settings);
}
#[test]
fn username_keeps_help_below_the_field_and_cancel_discards_changes() {
    let mut s = Scenario::new(SettingsPage::Account);
    let label = s.point("Имя пользователя");
    s.click(label, Primary);
    let heading = s.point("@username");
    assert!((heading.y - 436.).abs() < 4., "{heading:?}");
    let cancel = s.point("Отмена");
    assert!((cancel - pos2(476., 675.)).length() < 5., "{cancel:?}");
    s.draw(vec![egui::Event::Text("!".into())]);
    s.point("Недопустимые символы в имени пользователя.");
    let cancel = s.point("Отмена");
    s.click(cancel, Primary);
    assert!(s.app.profile_editor.dialog.is_none() && !s.app.profile_editor.pending);
    assert_eq!(
        s.app.profile.as_ref().unwrap().editable_username.as_deref(),
        Some("example_user")
    );
}
#[test]
fn username_edits_cancel_previous_reply_and_debounce_network_reads() {
    let (tx, rx) = oneshot::channel();
    let mut check = Check::Pending(rx);
    let now = Instant::now();
    check.edited("available_test", "", now);
    assert!(tx.send(Ok(Availability::Taken)).is_err());
    assert!(matches!(check,Check::Delayed(at)if at==now+Duration::from_millis(200)));
    check.edited("@example", "example", now);
    assert!(matches!(check, Check::Idle));
    check.edited("Имя", "", now);
    assert!(matches!(check, Check::Message(_, false)));
}
#[test]
fn empty_personal_channel_list_and_slow_loading_are_dismissible() {
    let mut s = Scenario::new(SettingsPage::Account);
    let (tx, rx) = oneshot::channel();
    s.app.profile_editor.dialog = Some(Dialog::Channels(Channels::Loading(rx)));
    s.point("Загрузка…");
    s.key(Key::Escape);
    assert!(tx.send(Ok(vec![])).is_err());
    s.app.profile_editor.dialog = Some(Dialog::Channels(Channels::Ready(Ok(vec![]))));
    s.point("Создать канал");
    assert!(!s.rows().iter().any(|(label, _)| label == "Удалить"));
    let done = s.point("Готово");
    assert!((done - pos2(612., 805.)).length() < 4., "{done:?}");
    s.click(done, Primary);
    assert!(s.app.profile_editor.dialog.is_none());
}

use super::*;
use crate::ui::{SettingsPage, settings_profile::scenario::Scenario};
use egui::PointerButton::*;
#[test]
fn phone_spoiler_applies_only_to_active_profile_and_cleartext_is_not_painted() {
    let mut s = Scenario::new(SettingsPage::Account);
    let raw = "79990000001";
    let display = crate::telegram::profile::format_phone(raw);
    s.app.profile.as_mut().unwrap().phone = Some(raw.into());
    let at = s.point("Номер телефона");
    let text = s.point(&display);
    s.click(at, Secondary);
    let copy = s.point("Копировать телефон");
    let spoiler = s.point("Скрыть под спойлер");
    assert_eq!(spoiler.y - copy.y, 34.);
    s.click(spoiler, Primary);
    assert!(s.app.settings.phone_spoiler_accounts.contains(&42));
    assert!(!s.rows().iter().any(|(line, _)| line.contains("999")));
    assert!(s.app.settings_save_after.is_some());
    let config = serde_json::to_string(&s.app.settings).unwrap();
    assert!(!config.contains(raw));
    let settings: crate::config::Settings = serde_json::from_str(&config).unwrap();
    assert!(settings.phone_spoiler_accounts.contains(&42));
    assert!(!settings.phone_spoiler_accounts.contains(&43));
    s.click(text, Primary);
    s.point(&display);
    s.click(at, Secondary);
    let spoiler = s.point("Скрыть под спойлер");
    s.click(spoiler, Primary);
    assert!(s.app.settings.phone_spoiler_accounts.is_empty());
}

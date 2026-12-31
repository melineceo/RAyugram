use super::*;
use crate::ui::{SettingsPage, settings_profile::scenario::Scenario};
use egui::{Key, PointerButton::*, pos2};

fn open_file(s: &mut Scenario, relative: &str) {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    s.app
        .profile_editor
        .photo
        .as_mut()
        .unwrap()
        .open(&s.ctx, photo::load(&file).unwrap());
    s.rows();
}
fn editor(s: &Scenario) -> &State {
    s.app.profile_editor.photo.as_ref().unwrap()
}

#[test]
fn camera_popup_tracks_the_clicked_cover_and_returns_through_the_color_editor() {
    for (page, at, main) in [
        (SettingsPage::Main, pos2(342., 187.), true),
        (SettingsPage::Account, pos2(520., 211.), false),
    ] {
        let mut s = Scenario::new(page);
        s.click(at, Secondary);
        assert!(!s.rows().iter().any(|(label, _)| label == "Фото или видео"));
        s.click(at, Primary);
        let file = s.point("Фото или видео");
        assert!((file.y - at.y - 22.).abs() < 3., "{file:?}");
        assert_eq!(
            s.rows()
                .iter()
                .any(|(label, _)| label == "Добавить публичное фото"),
            main
        );
        let emoji = s.point("Выбрать эмодзи");
        s.click(emoji, Primary);
        let label = s.point("Выберите фон");
        assert!((label.y - 449.).abs() < 3., "{label:?}");
        let plus = pos2(622., 488.);
        s.click(plus, Secondary);
        assert!(!s.rows().iter().any(|(label, _)| label == "Изменить цвета"));
        s.click(plus, Primary);
        // This layer is taller than the avatar selector. Using that selector
        // as its viewport clips the last RGB and HEX rows.
        let title = s.point("Изменить цвета");
        assert!((title.y - 285.).abs() < 3., "{title:?}");
        let h = s.point("H");
        assert!((h.y - 555.).abs() < 3. && (h.x - 580.).abs() < 5., "{h:?}");
        let b = s.point("B");
        assert!((b.y - 703.).abs() < 3., "{b:?}");
        s.key(Key::Escape);
        assert!(!s.rows().iter().any(|(label, _)| label == "Изменить цвета"));
        s.point("Выберите фон");
        s.key(Key::Escape);
        s.rows();
        assert!(s.app.show_settings && s.app.settings_page == page);
        assert!(!editor(&s).picker.editing() && !s.app.profile_editor.pending);
    }
}

#[test]
fn both_menu_buttons_open_public_photo_rules_or_emoji_without_submitting() {
    for button in [Primary, Secondary] {
        let mut s = Scenario::new(SettingsPage::Main);
        let camera = pos2(342., 187.);
        s.click(camera, Primary);
        let public = s.point("Добавить публичное фото");
        s.click(public, button);
        s.rows();
        assert_eq!(s.app.privacy.title(), Some("Фотографии профиля"));
        s.key(Key::Escape);
        s.rows();
        assert!(s.app.privacy.title().is_none() && s.app.show_settings);
        s.click(camera, Primary);
        let emoji = s.point("Выбрать эмодзи");
        s.click(emoji, button);
        s.point("Выберите фон");
        s.key(Key::Escape);
        s.rows();
        assert!(!editor(&s).picker.editing() && !s.app.profile_editor.pending);
        assert!(s.app.show_settings && s.app.settings_page == SettingsPage::Main);
    }
}

#[test]
fn picture_toolbar_enters_drawing_then_confirms_locally_only_after_primary_click() {
    let mut s = Scenario::new(SettingsPage::Account);
    open_file(&mut s, "assets/icons/qr-plane.png");
    let done = s.point("Установить фото");
    assert!((done - pos2(602., 1003.)).length() < 4., "{done:?}");
    s.click(done, Secondary);
    assert!(matches!(editor(&s).stage, Some(Stage::Picture(_))));
    s.click(pos2(493., 1003.), Primary);
    s.point("Готово");
    s.key(Key::Escape);
    s.point("Установить фото");
    s.click(pos2(399., 1003.), Primary);
    s.click(done, Primary);
    let Some(Stage::Waiting(rx)) = editor(&s).stage.as_ref() else {
        panic!("no local encoding job")
    };
    assert!(matches!(
        rx.recv_timeout(std::time::Duration::from_secs(10)),
        Ok(Ok(Prepared::Upload(_)))
    ));
    assert!(!s.app.profile_editor.pending);
}

#[test]
fn video_frame_tap_changes_cover_and_escape_discards_the_upload() {
    let mut s = Scenario::new(SettingsPage::Main);
    open_file(&mut s, "src/ui/stories/test-h264.mp4");
    let hint = s.point("Выберите кадр для миниатюры");
    s.point("00:01.8");
    s.point("~3.1 KB");
    assert!((hint - pos2(480., 962.)).length() < 4., "{hint:?}");
    let cover = |s: &Scenario| match &editor(s).stage {
        Some(Stage::Video { editor, .. }) => editor.edit.cover,
        _ => panic!("expected video editor"),
    };
    let initial = cover(&s);
    let at = pos2(555., 912.);
    s.click(at, Secondary);
    assert_eq!(initial, cover(&s));
    s.click(at, Primary);
    assert!(cover(&s) > initial);
    // A fast drag often arrives as one batch with both press and motion.
    let chosen = cover(&s);
    let from = pos2(274., 912.);
    let to = pos2(346., 912.);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    s.draw(vec![
        egui::Event::PointerMoved(from),
        button(from, true),
        egui::Event::PointerMoved(to),
    ]);
    s.draw(vec![button(to, false)]);
    assert_eq!(cover(&s), chosen);
    s.point("00:00.3 – 00:01.8");
    s.key(Key::Escape);
    s.rows();
    assert!(s.app.show_settings && s.app.settings_page == SettingsPage::Main);
    assert!(!s.app.profile_editor.pending && editor(&s).stage.is_none());
}

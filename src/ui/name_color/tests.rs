use super::*;
use crate::telegram::{
    name_color::{Decoration, OptionColor},
    stickers::{Page, Shelf, test_item},
};
use crate::ui::settings_profile::scenario::Scenario;
use egui::{Key, PointerButton::*};
use std::sync::Arc;

fn gift() -> gifts::Gift {
    let cover = Arc::new(Decoration {
        id: 117,
        model: 18,
        pattern: 19,
        light: vec![0x776655, 0x444444, 0x333333, 0xdddddd],
        dark: vec![],
    });
    gifts::Gift {
        id: 117,
        number: 16,
        total: 482200,
        model: test_item(18),
        pattern: test_item(19),
        cover,
        name: None,
        listing: None,
    }
}

fn data() -> Catalog {
    Catalog {
        name: (0..21).map(OptionColor::sample).collect(),
        profile: (0..16).map(OptionColor::sample).collect(),
        current_name: Current {
            color: Some(17),
            background_emoji: Some(110),
            ..Default::default()
        },
        current_profile: Current {
            gift: Some(gift().cover),
            ..Default::default()
        },
        premium: true,
        default_name: 0,
        name_preview: "Пример Тест".into(),
    }
}
#[test]
fn selected_history_colors_use_the_basic_palette_until_an_extended_color_is_available() {
    let mut colors = Selector::default();
    for (idx, key) in BASIC_SELECTED.iter().enumerate() {
        let plain = PeerNameColor::Palette(idx as i32);
        assert_eq!(colors.history_color(Some(&plain), 18, true), color(key));
        assert_eq!(colors.history_color(None, idx as i64, true), color(key));
    }
    let custom = PeerNameColor::Palette(17);
    assert_eq!(colors.history_color(Some(&custom), 1, true), color("historyPeer2NameFgSelected"));
    colors.loaded(Ok(data()));
    for selected in [false, true] {
        assert_eq!(colors.history_color(Some(&custom), 1, selected), rgb(0x336699));
    }
}

fn open() -> Scenario {
    let mut s = Scenario::new(SettingsPage::Account);
    let row = s.point("Цвет имени");
    s.click(row, Secondary);
    assert!(!s.app.name_color.visible);
    s.click(row, Primary);
    assert!(s.app.name_color.visible);
    s.app.name_color.loaded(Ok(data()));
    s.app
        .name_color
        .editor
        .as_mut()
        .unwrap()
        .gifts
        .test_owned(vec![gift()]);
    s.rows();
    s
}
#[test]
fn previews_switch_independently_and_escape_discards_both() {
    let mut s = open();
    let title = s.point("Предпросмотр цвета");
    assert!((title.y - 183.).abs() < 3., "{title:?}");
    let name = s
        .rows()
        .iter()
        .find(|(caption, point)| caption == "Имя" && point.x > 490.)
        .unwrap()
        .1;
    assert!((name.y - 231.).abs() < 3., "{name:?}");
    s.click(name, Secondary);
    s.point("НОСИТЬ");
    s.click(name, Primary);
    let title = s.point("Предпросмотр цвета");
    assert!((title.y - 92.).abs() < 5., "{title:?}");
    s.point("Ваше исходное сообщение");
    s.point("Посмотреть подарки в продаже ›");
    s.click(pos2(333., 331.), Secondary);
    assert_eq!(
        s.app.name_color.editor.as_ref().unwrap().name.value.color,
        Some(17)
    );
    s.click(pos2(333., 331.), Primary);
    assert_eq!(
        s.app.name_color.editor.as_ref().unwrap().name.value.color,
        Some(0)
    );
    let profile = s.point("Профиль");
    s.click(profile, Primary);
    s.point("НОСИТЬ");
    s.click(pos2(330., 473.), Primary);
    let reset = s.point("Сбросить цвет профиля");
    let editor = s.app.name_color.editor.as_mut().unwrap();
    let change = editor.change(&data()).unwrap();
    assert_eq!((change.tab, change.next.color), (Tab::Profile, Some(0)));
    assert!(change.status_changed() && change.status().is_none());
    assert_eq!(editor.name.value.color, Some(0));
    s.click(reset, Primary);
    assert!(
        s.rows()
            .iter()
            .all(|(text, _)| text != "Сбросить цвет профиля")
    );
    s.key(Key::Escape);
    assert!(s.app.name_color.editor.is_none());
    let old = s.app.name_color.catalog.as_ref().unwrap();
    assert_eq!(
        (old.current_name.color, old.current_profile.gift_id()),
        (Some(17), Some(117))
    );
    assert!(!s.app.name_color.pending);
}
#[test]
fn picker_stays_local_until_submit_and_rejects_context_click() {
    let mut s = open();
    s.app
        .emoji_panel
        .media
        .page(Shelf::Background, Ok(Page::Items(vec![test_item(91)])));
    let row = s.point("Фоновый эмодзи");
    s.click(row, Secondary);
    assert!(s.app.name_color.editor.as_ref().unwrap().picker.is_none());
    s.click(row, Primary);
    s.rows();
    let anchor = s.app.name_color.editor.as_ref().unwrap().picker.unwrap();
    let icon = anchor - vec2(345. - 63., 322. - 24.);
    s.click(icon, Secondary);
    assert!(s.app.name_color.editor.as_ref().unwrap().picker.is_some());
    s.click(icon, Primary);
    let editor = s.app.name_color.editor.as_ref().unwrap();
    assert!(editor.picker.is_none());
    assert_eq!(editor.profile.value.background_emoji, Some(91));
    assert!(editor.profile.value.gift.is_none());
    assert_eq!(
        s.app
            .name_color
            .catalog
            .as_ref()
            .unwrap()
            .current_profile
            .gift_id(),
        Some(117)
    );
    let row = s.point("Фоновый эмодзи");
    s.click(row, Primary);
    s.rows();
    s.key(Key::Escape);
    assert!(s.app.name_color.visible);
    assert!(s.app.name_color.editor.as_ref().unwrap().picker.is_none());
    s.key(Key::Escape);
    assert!(!s.app.name_color.visible);
}
#[test]
fn unchanged_gift_has_no_request_and_unavailable_name_gifts_cannot_be_selected() {
    let mut s = open();
    let editor = s.app.name_color.editor.as_mut().unwrap();
    assert!(editor.change(&data()).is_none());
    let before = editor.name.value.clone();
    editor.name.choose_gift(Tab::Name, &gift());
    assert_eq!(editor.name.value, before);
    let apply = s.point("НОСИТЬ");
    s.click(apply, Secondary);
    assert!(!s.app.name_color.pending && s.app.name_color.visible);
    s.click(apply, Primary);
    assert!(!s.app.name_color.pending && !s.app.name_color.visible);
}
#[test]
fn renders_modal_in_narrow_window_without_network_and_uses_collectible_variant() {
    let mut s = open();
    let value = PeerNameColor::Collectible {
        light: 0x123456,
        dark: Some(0xabcdef),
    };
    s.app
        .name_color
        .catalog
        .as_mut()
        .unwrap()
        .current_name
        .collectible = Some(value);
    assert_eq!(
        s.app.name_color.account_name_color(true),
        Some(rgb(0xabcdef))
    );
    for _ in 0..3 {
        let mut output = s.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(330., 500.))),
                ..Default::default()
            },
            |ui| show(ui, &mut s.app),
        );
        output.textures_delta.clear();
    }
    assert!(s.app.name_color.visible);
}

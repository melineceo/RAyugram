use super::*;
use crate::telegram::channel_settings::archive::{Batch, Rights, Story};
use std::sync::Arc;
#[test]
fn published_album_name_and_profile_back_use_same_modal_without_sending() {
    use crate::telegram::channel_settings::archive::albums::{Catalog, List};
    let mut m = fixture();
    let mut chat = crate::app::test_dialog(-1000000000042);
    chat.broadcast = true;
    m.app.peer_info.chat = Some(chat.id);
    open_profile_stories(&mut m.app, &chat, true, false);
    let p = m.app.channel_settings.0.as_mut().unwrap();
    p.error = None;
    p.archive.publications(&List {
        album: 0,
        catalog: Some(Catalog {
            albums: vec![],
            can_add: true,
            username: None,
        }),
        page: Batch {
            rows: vec![Story {
                id: 1,
                own: true,
                profile: true,
                albums: vec![],
                date: 100,
                duration: Some(27),
                forward: None,
                media: Arc::new(grammers_tl_types::enums::MessageMedia::Empty),
            }],
            next: None,
            rights: Rights {
                edit: true,
                post: true,
                delete: true,
            },
            top: Some(vec![]),
        },
    });
    let title = m.at("Опубликованные истории").unwrap();
    assert!((title.y - 93.).abs() < 2.);
    let plus = m.at("+Добавить альбом").unwrap();
    assert!((plus.y - 145.).abs() < 2.);
    let duration = m.at("00:27").unwrap();
    assert!((duration.y - 298.).abs() < 2.);
    m.point(plus, PointerButton::Secondary);
    assert!(m.at("Новый альбом").is_none());
    m.point(plus, PointerButton::Primary);
    assert!(m.at("Новый альбом").is_some());
    m.click("Создать");
    assert!(m.at("Новый альбом").is_some());
    assert!(m.panel().pending.is_none());
    m.click("Отмена");
    assert!(m.at("Новый альбом").is_none());
    m.point(egui::pos2(310., 93.), PointerButton::Primary);
    assert!(m.app.channel_settings.0.is_none());
    assert_eq!(m.app.peer_info.chat, Some(chat.id));
}

fn fixture() -> Management {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let mut chat = crate::app::test_dialog(-1000000000042);
    chat.broadcast = true;
    app.selected_chat = Some(chat.id);
    app.ayu.disable_stories = false;
    app.ayu.streamer_mode = false;
    open(&mut app, &chat, Mode::Stories);
    let p = app.channel_settings.0.as_mut().unwrap();
    p.error = None;
    p.archive.append(&Batch {
        rows: (1..=6)
            .map(|id| Story {
                id,
                profile: true,
                own: true,
                date: 100,
                duration: Some(27),
                albums: vec![],
                forward: None,
                media: Arc::new(grammers_tl_types::enums::MessageMedia::Empty),
            })
            .collect(),
        next: None,
        top: Some(vec![]),
        rights: Rights {
            edit: true,
            delete: true,
            post: true,
        },
    });
    Management { ctx, app }
}
#[test]
fn channel_archive_grid_geometry_context_selection_and_escape() {
    let mut m = fixture();
    let title = m.at("Архив историй").unwrap();
    assert!((title.y - 93.).abs() < 2., "{title:?}");
    let duration = m.at("00:27").unwrap();
    assert!((duration.y - 314.).abs() < 2., "{duration:?}");
    m.point(egui::pos2(335., 247.), PointerButton::Secondary);
    let pick = m.at("Выделить").unwrap();
    assert!(m.at("Переместить в архив").is_some());
    assert!(m.at("Пожаловаться").is_some());
    m.point(pick, PointerButton::Primary);
    assert!(m.at("1 история").is_some());
    assert!(m.at("00:27").is_none());
    m.point(egui::pos2(418., 267.), PointerButton::Primary);
    assert!(m.at("2 истории").is_some());
    m.point(egui::pos2(418., 267.), PointerButton::Secondary);
    assert!(m.at("Архивировать").is_some());
    assert!(m.at("Удалить выбранное").is_some());
    m.escape();
    assert!(m.at("2 истории").is_some());
    m.point(egui::pos2(526., 249.), PointerButton::Secondary);
    assert!(m.at("Удалить").is_none());
    let pick = m.at("Выделить").unwrap();
    m.point(pick, PointerButton::Secondary);
    assert!(m.at("3 истории").is_some());
    m.escape();
    assert!(m.app.channel_settings.0.is_none());
}
#[test]
fn channel_archive_confirm_cancel_keeps_selection_without_mutation() {
    let mut m = fixture();
    assert!(m.at("Архив историй").is_some());
    m.point(egui::pos2(335., 247.), PointerButton::Secondary);
    m.click("Выделить");
    assert!(m.at("1 история").is_some());
    m.point(egui::pos2(603., 93.), PointerButton::Primary);
    assert!(m.at("ОК").is_some());
    m.click("Отмена");
    assert!(m.at("1 история").is_some());
    m.point(egui::pos2(648., 93.), PointerButton::Primary);
    assert!(m.at("Удалить").is_some());
    m.escape();
    assert!(m.at("1 история").is_some());
    assert!(m.panel().pending.is_none());
    assert!(m.panel().error.is_none());
    m.point(egui::pos2(310., 93.), PointerButton::Primary);
    assert!(m.at("Архив историй").is_some());
    m.app.auth_generation += 1;
    m.frame(vec![]);
    assert!(m.app.channel_settings.0.is_none());
}

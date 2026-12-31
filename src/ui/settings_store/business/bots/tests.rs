use super::*;
use crate::ui::settings_store::business::Editor;
use crate::ui::{SettingsPage, settings_profile::scenario::Scenario};
use egui::{
    Event,
    PointerButton::{Primary, Secondary},
    pos2,
};
use grammers_session::types::{PeerAuth, PeerId, PeerRef};

fn peer(id: i64) -> Recipient {
    Recipient {
        flags: Default::default(),
        id,
        reference: PeerRef {
            id: PeerId::from_bot_api_dialog_id(id).unwrap(),
            auth: PeerAuth::default(),
        },
        title: format!("Тест {id}"),
        username: Some(format!("example{id}bot")),
        online: false,
    }
}
fn screen() -> Scenario {
    let mut s = Scenario::new(SettingsPage::AccountBots);
    s.app.store_settings.business_bots = Some(Vec::new());
    s.app.store_settings.error.clear();
    s.rows();
    s
}
fn draft(s: &Scenario) -> &Draft {
    let Some(Editor::Bots(b)) = &s.app.store_settings.business_editor else {
        panic!("missing bot editor")
    };
    b
}

#[test]
fn links_handles_and_invalid_lookups_follow_parse_username_query() {
    for link in [
        "@example_bot",
        " example_bot ",
        "https://t.me/example_bot?start=1",
        "t.me/example_bot",
        "example_bot?foo=1",
    ] {
        assert_eq!(username(link), Some("example_bot"));
    }
    assert_eq!(username("t.me/my.name"), Some("my.name"));
    for link in ["", "@", "@example bot", "@bad?", "бот"] {
        assert_eq!(username(link), None);
    }
}

#[test]
fn results_dont_grant_access_and_escape_requires_eligible_bot() {
    let mut s = screen();
    s.app.store_settings.business_bot_search = Some(("example_bot".into(), vec![], true));
    s.draw(vec![Event::Text("https://t.me/example_bot".into())]);
    let p = s.point("Этот бот пока не поддерживает режим секретаря.");
    assert!((p.y - 369.).abs() <= 2., "{p:?}");
    assert!(draft(&s).change().is_none());
    s.app.store_settings.business_bot_search = Some(("example_bot".into(), vec![], false));
    s.point("Бот не найден");
    s.app.store_settings.business_bot_search = Some(("example_bot".into(), vec![peer(6)], false));
    let title = s.point("Тест 6");
    s.click(title, Secondary);
    s.click(title, Primary);
    assert!(draft(&s).change().is_none());
    let p = s.point("Управление сообщениями");
    assert!((p.y - 785.).abs() <= 3., "{p:?}");
    s.click(p, Primary);
    let chk = s.point("Чтение сообщений");
    s.click(chk, Primary);
    s.point("1/5");
    let reply = s.point("Ответы на сообщения");
    s.click(reply, Primary);
    s.point("2/5");
    assert!(draft(&s).change().is_none());
    s.key(egui::Key::Escape);
    s.point("Бот не добавлен");
    s.key(egui::Key::Escape);
    assert_eq!(s.app.settings_page, SettingsPage::AccountBots);
    s.key(egui::Key::Escape);
    let leave = s.point("Выйти");
    s.click(leave, Primary);
    s.rows();
    assert_eq!(s.app.settings_page, SettingsPage::Account);
    assert!(
        !s.app
            .store_settings
            .error
            .contains_key(&Query::SaveBusinessBot)
    );
}

#[test]
fn add_only_on_button_and_only_requested_flags_go_in_rpc() {
    let mut s = screen();
    s.app.store_settings.business_bot_search = Some(("example_bot".into(), vec![peer(9)], false));
    s.draw(vec![Event::Text("@example_bot".into())]);
    let add = s.point("Добавить");
    s.click(add, Secondary);
    assert!(draft(&s).change().is_none());
    let profile = s.point("Управление профилем");
    s.click(profile, Primary);
    let username = s.point("Смена имени пользователя");
    s.click(username, Primary);
    s.point("Внимание");
    s.key(egui::Key::Escape);
    let add = s.point("Добавить");
    s.click(add, Primary);
    s.rows();
    let Some(Request::SaveBusinessBot {
        bot,
        disconnect: false,
    }) = draft(&s).change()
    else {
        panic!()
    };
    assert_eq!(bot.peer.id, 9);
    assert!(bot.rights.edit_username);
    assert!(!bot.rights.reply && !bot.rights.read_messages && !bot.rights.transfer_stars);
    assert!(s.app.store_settings.pending.is_empty());
    let mut view = Draft::default();
    view.load(Some(&bot));
    assert!(view.change().is_none());
    view.selected = None;
    assert!(matches!(
        view.change(),
        Some(Request::SaveBusinessBot {
            disconnect: true,
            ..
        })
    ));
}

#[test]
fn audience_filters_private_only_and_rolls_back_cancelled_inclusion() {
    let mut s = screen();
    let mut excluded = crate::app::test_dialog(-4);
    excluded.kind = crate::model::ChatKind::Group;
    excluded.title = "Тест группы".into();
    let mut chat = crate::app::test_dialog(51);
    chat.title = "Чат бота".into();
    chat.bot = true;
    chat.marks.bot_icon = Some(107);
    chat.marks.premium = true;
    chat.marks.status = Some((108, None));
    s.app.chats = vec![chat, excluded];
    s.app.account.premium = true;
    let selected = s.point("Только выбранные чаты");
    assert!((selected.y - 489.).abs() <= 2., "{selected:?}");
    s.click(selected, Primary);
    let p = s.point("Чаты в папке");
    assert!((p.y - 59.).abs() < 2., "{p:?}");
    let new = s.point("Новые чаты");
    assert!((new.y - 187.).abs() < 2., "{new:?}");
    s.point("0 / 100");
    assert!(!s.rows().iter().any(|(name, _)| name == "Тест группы"));
    s.click(new, Secondary);
    s.click(new, Primary);
    s.click(pos2(214., 145.), Primary);
    s.point("Чаты в папке");
    s.key(egui::Key::Escape);
    assert!(draft(&s).audience.all_except);
    assert_eq!(draft(&s).audience.categories, [false; 4]);
    s.rows();
    s.click(selected, Primary);
    let new = s.point("Новые чаты");
    s.click(new, Primary);
    let bot = s.point("Чат бота");
    s.click(bot, Primary);
    s.point("1 / 100");
    let visible = crate::ui::peer_info::take_member_documents(&s.ctx);
    assert!(visible.contains(&107) && visible.contains(&108));
    // The chip and the row must keep separate interactions, even for the same peer.
    let chip = s
        .rows()
        .into_iter()
        .find(|(n, p)| n == "Чат бота" && p.y < 130.)
        .unwrap()
        .1;
    s.click(chip, Secondary);
    s.point("1 / 100");
    s.click(chip, Primary);
    s.point("0 / 100");
    s.click(bot, Primary);
    s.point("1 / 100");
    let save = s.point("Сохранить");
    s.click(save, Primary);
    s.rows();
    assert!(!draft(&s).audience.all_except);
    assert_eq!(draft(&s).audience.categories, [false, true, false, false]);
    assert_eq!(draft(&s).audience.users, [51]);
    let exclude = s.point("Добавить исключения");
    s.click(exclude, Primary);
    s.point("Чаты не в папке");
    assert!(!s.rows().iter().any(|(name, _)| name == "Типы чатов"));
    // The underlying inclusion preview also contains the same label.
    let user = s
        .rows()
        .into_iter()
        .find(|(label, p)| label == "Чат бота" && p.y < 300.)
        .unwrap()
        .1;
    s.click(user, Primary);
    s.point("1 / 100");
    let save = s.point("Сохранить");
    s.click(save, Primary);
    s.rows();
    assert_eq!(draft(&s).audience.excluded, [51]);
    assert!(draft(&s).audience.users.is_empty());
    assert_eq!(draft(&s).audience.categories, [false, true, false, false]);
    assert!(draft(&s).change().is_none());
}

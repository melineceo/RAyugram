use super::*;
use crate::telegram::channel_settings::BoostFeatures;

const LINK: &str = "https://t.me/boost?c=42";

fn channel(level: i32) -> Management {
    let mut settings = sample_manage();
    settings.level = 0;
    settings.autotranslation = Some(false);
    let mut m = Management::channel(settings);
    let p = m.app.channel_settings.0.as_mut().unwrap();
    let id = p.chat;
    p.changes.as_mut().unwrap().1.title = "local draft".to_string();
    p.pending = Some(22);
    p.boost_reason = Some(boost::Reason::Autotranslation(3));
    let status = Boost {
        link: LINK.into(),
        level,
        level_start: 0,
        count: 0,
        next: Some(2),
        mine: 1,
        features: Some(BoostFeatures {
            link_levels: vec![1; 7],
            name_levels: vec![1; 7],
            ..Default::default()
        }),
    };
    let page = Ok(ToolPage::Settings(Page::Boost(status)));
    assert!(!receive(&mut m.app, id, 21, &page));
    assert!(receive(&mut m.app, id, 22, &page));
    m
}

#[test]
fn copy_statistics_and_escape_do_not_vote_or_commit() {
    let mut m = channel(0);
    assert_eq!(m.panel().boost.as_ref().unwrap().mine, 0);
    let title = m.at("Автоперевод сообщений").unwrap();
    assert!((title.y - 190.).abs() < 3., "{title:?}");
    let actions = m.at("Копировать ссылку").unwrap();
    assert!((actions.y - 1004.).abs() < 3., "{actions:?}");
    assert!(m.at("Проголосовать").is_none());
    let link = m.at(LINK).unwrap();
    let stats = egui::pos2(618., link.y);
    for pos in [actions, link, stats] {
        m.point(pos, PointerButton::Secondary);
        assert!(m.app.status_notice.is_none());
        assert_eq!(m.app.peer_info.chat, None);
        assert!(m.panel().pending.is_none());
    }
    for pos in [actions, link] {
        let mut copied = vec![];
        for pressed in [true, false] {
            let out = m.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
            copied.extend(
                out.platform_output
                    .commands
                    .into_iter()
                    .filter_map(|c| match c {
                        egui::OutputCommand::CopyText(s) => Some(s),
                        _ => None,
                    }),
            );
        }
        assert_eq!(copied, [LINK]);
        assert!(m.app.status_notice.take().is_some());
        assert!(m.panel().pending.is_none());
    }
    m.escape();
    assert!(m.panel().boost.is_none() && m.panel().boost_reason.is_none());
    assert_eq!(m.panel().changes.as_ref().unwrap().1.title, "local draft");
    assert_eq!(
        m.panel().changes.as_ref().unwrap().1.autotranslation,
        Some(false)
    );

    let mut m = channel(0);
    let link = m.at(LINK).unwrap();
    let chat = m.panel().chat;
    m.point(egui::pos2(618., link.y), PointerButton::Primary);
    assert!(m.app.channel_settings.0.is_none());
    assert_eq!(m.app.peer_info.chat, Some(chat));
    assert!(m.app.status_notice.is_none());
}
#[test]
fn refreshed_eligibility_requires_an_explicit_click_and_save() {
    let mut m = channel(3);
    assert!(m.panel().boost.is_none() && m.panel().boost_reason.is_none());
    let pos = m.at("Переводить сообщения").unwrap();
    m.point(pos, PointerButton::Secondary);
    let (before, draft) = m.panel().changes.as_ref().unwrap();
    assert_eq!((before.level, draft.level), (3, 3));
    assert_eq!(draft.autotranslation, Some(false));
    m.point(pos, PointerButton::Primary);
    let (before, draft) = m.panel().changes.as_ref().unwrap();
    assert_eq!(before.autotranslation, Some(false));
    assert_eq!(draft.autotranslation, Some(true));
    assert!(m.panel().pending.is_none());
}

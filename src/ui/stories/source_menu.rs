//! The expanded strip and the archived strip share Dialogs::Stories::FillSourceMenu.
use super::*;
use crate::{
    media::stories::StoriesEntry,
    telegram::settings_security::labels::tr,
    ui::{
        assets, channel_tools::resource, chats, history_menu, peer_info, settings_store,
        theme::color,
    },
};
use grammers_client::peer::Peer;

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(in crate::ui) enum Choice {
    Archive,
    Published,
    History,
    Profile,
    Anonymous,
    Hide(bool),
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Kind {
    SelfUser,
    User,
    Group,
    Channel,
}

struct Entry {
    choice: Choice,
    label: &'static str,
    icon: &'static str,
    images: [&'static [u8]; 3],
}

fn kind(source: &StoriesEntry) -> Kind {
    if source.is_self {
        return Kind::SelfUser;
    }
    match &source.peer {
        Peer::User(_) => Kind::User,
        Peer::Group(_) | Peer::Community(_) => Kind::Group,
        Peer::Channel(channel) if channel.raw.megagroup => Kind::Group,
        Peer::Channel(_) => Kind::Channel,
    }
}

fn rows(kind: Kind, hidden: bool, anonymous: bool, locked: bool) -> Vec<Entry> {
    use Choice::*;
    macro_rules! row {
        ($choice:expr, $label:expr, $icon:literal) => {
            Entry {
                choice: $choice,
                label: $label,
                icon: concat!("story-menu-", $icon),
                images: resource!($icon),
            }
        };
    }
    let mut list = match kind {
        Kind::SelfUser => {
            return vec![
                row!(
                    Archive,
                    tr("lng_stories_archive_button", "Архив историй"),
                    "menu/stories_archive_section"
                ),
                row!(
                    Published,
                    tr("lng_stories_my_title", "Опубликованные истории"),
                    "menu/stories_saved_section"
                ),
            ];
        }
        Kind::User => vec![
            row!(
                History,
                tr("lng_profile_send_message", "Отправить сообщение"),
                "menu/chat_bubble"
            ),
            row!(
                Profile,
                tr("lng_context_view_profile", "Показать профиль"),
                "menu/profile"
            ),
        ],
        Kind::Group => vec![
            row!(
                History,
                tr("lng_context_open_group", "Открыть группу"),
                "menu/channel"
            ),
            row!(
                Profile,
                tr("lng_context_view_group", "Информация о группе"),
                "menu/info"
            ),
        ],
        Kind::Channel => vec![
            row!(
                History,
                tr("lng_context_open_channel", "Открыть канал"),
                "menu/channel"
            ),
            row!(
                Profile,
                tr("lng_context_view_channel", "Информация о канале"),
                "menu/info"
            ),
        ],
    };
    if kind == Kind::User && anonymous {
        let label = tr("lng_stories_view_anonymously", "Посмотреть анонимно");
        list.push(if locked {
            row!(Anonymous, label, "menu/stealth_locked")
        } else {
            row!(Anonymous, label, "menu/stealth")
        });
    }
    list.push(if hidden {
        row!(
            Hide(false),
            tr("lng_stories_unarchive", "Показывать истории"),
            "menu/unarchive"
        )
    } else {
        row!(
            Hide(true),
            tr("lng_stories_archive", "Скрыть истории"),
            "menu/archive"
        )
    });
    list
}

fn choices(app: &RAyugramApp, source: &StoriesEntry) -> Vec<Entry> {
    if !source.in_strip
        || source.hidden != app.show_archive
        || app.ayu.disable_stories
        || app.ayu.streamer_mode
    {
        return Vec::new();
    }
    let counts = source.counts();
    let premium = settings_store::is_premium(app);
    let possible = premium
        || app
            .store_settings
            .premium
            .as_ref()
            .is_none_or(|data| !data.purchase_blocked);
    let active = app.story_view.stealth.active(app);
    rows(
        kind(source),
        source.hidden,
        possible && counts.unread > 0 && !counts.live,
        !premium && !active,
    )
}

pub(in crate::ui) fn show(
    response: &egui::Response,
    app: &RAyugramApp,
    source: &StoriesEntry,
) -> Option<Choice> {
    let mut selected = None;
    crate::ui::appearance::context_at_pointer(response)?
        .gap(0.)
        .frame(history_menu::history_popup_frame())
        .show(|ui| {
            let items = choices(app, source);
            if items.is_empty() {
                ui.close();
                return;
            }
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let min = if source.is_self { 236. } else { 215. };
            let width = items
                .iter()
                .map(|item| {
                    ui.painter()
                        .layout_no_wrap(
                            item.label.into(),
                            egui::FontId::proportional(13.),
                            Color32::WHITE,
                        )
                        .size()
                        .x
                        .ceil()
                        + 67.
                })
                .fold(min, f32::max);
            ui.set_width(width);
            for item in items {
                let image = assets::load_adaptive_mask(ui.ctx(), item.icon, item.images);
                let hit = chats::menu_row_with_padding(
                    ui,
                    Some(&image),
                    item.label,
                    color("windowFg"),
                    13.,
                );
                if hit.clicked() || hit.secondary_clicked() {
                    selected = Some(item.choice);
                    ui.close();
                }
            }
        });
    selected
}

pub(in crate::ui) fn perform(app: &mut RAyugramApp, peer: i64, action: Choice) {
    let Some(source) = app.stories.iter().find(|e| e.chat_id == peer) else {
        return;
    };
    if !choices(app, source).iter().any(|e| e.choice == action)
        || source.is_self != (peer == app.account.id)
    {
        return;
    }
    match action {
        Choice::Archive => crate::ui::channel_settings::own_archive(app),
        Choice::Published => peer_info::open_self(app),
        Choice::History => {
            app.ensure_discovery_chat(peer);
            app.select_chat(peer);
        }
        Choice::Profile => {
            let chat = app
                .chats
                .iter()
                .chain(&app.archived_chats)
                .find(|chat| chat.id == peer)
                .cloned()
                .unwrap_or_else(|| {
                    crate::telegram::discovery_chat(
                        &source.peer,
                        crate::telegram::peer_info::title(&source.peer),
                    )
                });
            peer_info::open_link(app, chat);
        }
        Choice::Anonymous => stealth::begin(app, peer),
        Choice::Hide(hidden) => app.send(Command::ManageStory {
            account: app.account.id,
            generation: app.auth_generation,
            peer,
            story: 0,
            action: Action::HideSource(hidden),
        }),
    }
}

#[test]
fn story_menu_respects_the_source_type_and_folder() {
    use Choice::*;
    let actions = |kind, hidden, unread| {
        rows(kind, hidden, unread, false)
            .into_iter()
            .map(|r| r.choice)
            .collect::<Vec<_>>()
    };
    assert_eq!(actions(Kind::SelfUser, false, true), [Archive, Published]);
    assert_eq!(
        actions(Kind::User, false, true),
        [History, Profile, Anonymous, Hide(true)]
    );
    assert_eq!(
        actions(Kind::User, true, false),
        [History, Profile, Hide(false)]
    );
    for k in [Kind::Channel, Kind::Group] {
        assert_eq!(actions(k, false, true), [History, Profile, Hide(true)]);
    }
    assert!(
        rows(Kind::User, false, true, true)[2]
            .icon
            .ends_with("_locked")
    );
}

//! Sticker::refreshLink and the document section of the history menu.
//! Live documents are bound to the active session and are not serialized.
use super::{MainAction, RAyugramApp, message_menu_item};
use crate::{
    model::{MediaKind, MediaPreview, Message},
    telegram::{
        settings_security::labels::tr,
        stickers::{Item, Shelf, packs::Reference},
    },
    ui::emoji_panel::packs,
};
use eframe::egui;

pub(super) enum Action {
    Warm,
    Open(i64, Reference),
    Favorite(std::sync::Arc<Item>, bool),
}

impl Action {
    pub fn apply(self, app: &mut RAyugramApp) {
        if app.ayu.streamer_mode || app.extras.rendering_shot {
            return;
        }
        match self {
            Self::Warm => {
                let library = &mut app.emoji_panel.media;
                library.request(Shelf::Installed);
                library.request(Shelf::Favorites);
                for command in std::mem::take(&mut library.commands) {
                    app.send(command);
                }
            }
            Self::Open(chat, reference) => packs::open(app, reference, Some(chat)),
            Self::Favorite(item, add) => {
                if saved(app, item.doc.id()) == Some(!add) && packs::can_change(app) {
                    packs::set_favorite(app, (*item).clone(), add);
                }
            }
        }
    }
}

pub(super) fn item(app: &RAyugramApp, media: &MediaPreview) -> Option<std::sync::Arc<Item>> {
    if media.kind != MediaKind::Sticker
        || app.ayu.streamer_mode
        || app.extras.rendering_shot
        || media.spoiler
        || media.ttl_seconds.is_some()
    {
        return None;
    }
    media
        .sticker
        .as_ref()
        .filter(|i| i.doc.id() == media.id)
        .cloned()
        .or_else(|| {
            app.emoji_panel
                .media
                .document(media.id)
                .cloned()
                .map(Into::into)
        })
}

pub(super) fn reference(app: &RAyugramApp, media: &MediaPreview) -> Option<Reference> {
    Reference::from_item(item(app, media)?.as_ref())
}

fn saved(app: &RAyugramApp, id: i64) -> Option<bool> {
    app.emoji_panel
        .media
        .items(Shelf::Favorites)
        .map(|list| list.iter().any(|entry| entry.doc.id() == id))
}

fn pack_text(app: &RAyugramApp, reference: &Reference) -> &'static str {
    let installed = app
        .emoji_panel
        .media
        .editor_sets()
        .iter()
        .any(|s| match reference {
            Reference::Id(key) => key.id == s.info.set.id,
            Reference::Name(name) => name.eq_ignore_ascii_case(&s.info.set.short_name),
        });
    if installed {
        tr("lng_context_pack_info", "Посмотреть набор")
    } else {
        tr("lng_context_pack_add", "Добавить стикеры")
    }
}

fn favorite_text(saved: bool) -> &'static str {
    if saved {
        tr("lng_faved_stickers_remove", "Удалить из избранных")
    } else {
        tr("lng_faved_stickers_add", "Добавить в избранные")
    }
}

pub(super) fn labels(app: &RAyugramApp, message: &Message) -> Option<[&'static str; 3]> {
    let item = item(app, message.media.as_ref()?)?;
    Some([
        Reference::from_item(&item)
            .as_ref()
            .map_or("", |r| pack_text(app, r)),
        favorite_text(saved(app, item.doc.id()).unwrap_or(false)),
        tr("lng_context_save_file", "Сохранить как..."),
    ])
}

pub(super) fn context(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: i64,
    message: &Message,
    actions: &mut Vec<MainAction>,
) {
    if message.local_deleted {
        return;
    }
    let Some(media) = message.media.as_ref() else {
        return;
    };
    let Some(item) = item(app, media) else { return };
    actions.push(MainAction::Sticker(Action::Warm));
    if let Some(reference) = Reference::from_item(&item)
        && message_menu_item(ui, "stickers", pack_text(app, &reference))
    {
        actions.push(MainAction::Sticker(Action::Open(chat, reference)));
        ui.close();
    }
    if message.id > 0 {
        let saved = saved(app, media.id);
        let marked = saved.unwrap_or(false);
        if ui
            .add_enabled_ui(saved.is_some() && packs::can_change(app), |ui| {
                message_menu_item(
                    ui,
                    if marked { "unfavorite" } else { "favorite" },
                    favorite_text(marked),
                )
            })
            .inner
        {
            actions.push(MainAction::Sticker(Action::Favorite(item, !marked)));
            ui.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::stickers::{Page, Set, packs::Key, test_item, test_set};
    use grammers_client::media::{Media, Sticker};
    use grammers_tl_types::{enums as e, types as t};

    fn preview() -> MediaPreview {
        let mut item = test_item(29);
        let e::Document::Document(raw) = item.doc.raw.document.as_mut().unwrap() else {
            unreachable!()
        };
        raw.attributes.push(
            t::DocumentAttributeSticker {
                mask: false,
                alt: "🐱".into(),
                mask_coords: None,
                stickerset: t::InputStickerSetId {
                    id: 42,
                    access_hash: 123,
                }
                .into(),
            }
            .into(),
        );
        let sticker = Sticker::from_document(&item.doc).unwrap();
        crate::telegram::media_preview(&Media::Sticker(sticker)).unwrap()
    }

    #[test]
    fn live_sticker_actions_follow_the_current_library_without_storing_references() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.ayu.streamer_mode = false;
        let media = preview();
        let key = Key {
            id: 42,
            access_hash: 123,
        };
        let entry = item(&app, &media).unwrap();
        assert_eq!(entry.doc.id(), 29);
        assert_eq!(reference(&app, &media), Some(Reference::Id(key)));
        let serialized = serde_json::to_string(&media).unwrap();
        assert!(!serialized.contains("file_reference") && !serialized.contains("access_hash"));
        let cached: MediaPreview = serde_json::from_str(&serialized).unwrap();
        assert!(cached.sticker.is_none());
        let mut message = super::super::tests::text_message(37);
        message.media = Some(media);
        assert_eq!(saved(&app, 29), None);
        let before = labels(&app, &message).unwrap();
        app.emoji_panel
            .media
            .page(Shelf::Favorites, Ok(Page::Items(vec![(*entry).clone()])));
        assert_eq!(saved(&app, 29), Some(true));
        assert_eq!(reference(&app, &cached), Some(Reference::Id(key)));
        let set = test_set(42, 1, false);
        app.emoji_panel.media.page(
            Shelf::Installed,
            Ok(Page::Sets(vec![Set {
                key: key.shelf(),
                creator: false,
                hash: 0,
                title: set.title.clone(),
                installed: 42,
                info: crate::telegram::forum::IconPack { set, cover: None },
            }])),
        );
        let after = labels(&app, &message).unwrap();
        assert_ne!(before[0], after[0]);
        assert_ne!(before[1], after[1]);
        assert_eq!(before[2], after[2]);
        app.ayu.streamer_mode = true;
        assert!(labels(&app, &message).is_none());
        app.ayu.streamer_mode = false;
        message.media.as_mut().unwrap().id = 88;
        assert!(labels(&app, &message).is_none());
    }
}

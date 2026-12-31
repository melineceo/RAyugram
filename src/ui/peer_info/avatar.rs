//! UserpicButton on the Info::Profile cover. Stories take precedence on the
//! primary button. The secondary button addresses the photo itself.
use super::{
    Action, Chat, Info, RAyugramApp, Rect, Sense, Vec2, assets, color, egui, menu, pos2, resource,
    vec2,
};
use crate::{
    telegram::{
        profile_photos::peer::{Owner, Picture},
        settings_security::labels::tr,
    },
    ui::{
        appearance,
        chats::{MenuClick, menu_row},
        history_menu,
        media_view::profile::{self, PeerAction},
        settings_profile::photo,
    },
};

pub(super) enum Choice {
    View,
    Report,
    Choose(egui::Context, bool),
}

pub(super) struct Editor {
    picture: Picture,
    session: (i64, u64),
    picker: photo::State,
}

fn button_row(ui: &mut egui::Ui, id: &'static str, art: [&[u8]; 3], label: &str) -> bool {
    let texture = assets::load_adaptive_mask(ui.ctx(), id, art);
    let hit = menu_row(ui, Some(&texture), label, color("windowFg")).menu_click();
    if hit {
        ui.close();
    }
    hit
}

pub(super) fn button(
    ui: &mut egui::Ui,
    rect: Rect,
    picture: Option<&Picture>,
    own_photo: bool,
    stories: bool,
    actions: &mut Vec<Action>,
) {
    let open = own_photo || picture.is_some_and(|p| p.current.is_some());
    let change = picture.is_some_and(|p| p.target.can_change());
    let report = picture.is_some_and(|p| {
        p.target.cover_report
            && p.current
                .as_ref()
                .is_some_and(|f| p.target.can_report(f.id))
    });
    if !open && !change && !stories {
        return;
    }
    let area = if stories { rect.expand(5.) } else { rect };
    let hit = ui.interact(
        area,
        ui.scope_id().with("profile-current-stories"),
        Sense::click(),
    );
    let hit = if open || stories {
        hit.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        hit
    };
    if hit.clicked() {
        if stories {
            actions.push(Action::StoriesViewer);
        } else if open {
            actions.push(Action::Picture(Choice::View));
        }
    }
    if !change && !report && !(open && stories) {
        return;
    }
    let Some(popup) = appearance::context_at_pointer(&hit) else {
        return;
    };
    let key = hit.id.with("clipboard-image");
    if hit.secondary_clicked() && change {
        let available = photo::clipboard_image_available();
        ui.data_mut(|d| d.insert_temp(key, available));
    }
    let clipboard = change && ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    let view = tr("lng_profile_open_photo", "Открыть фото");
    let complain = tr("lng_profile_report", "Пожаловаться");
    let choose = if picture.is_some_and(|p| p.target.owner == Owner::Channel) {
        tr(
            "lng_profile_set_photo_for_channel",
            "Добавить фотографию канала",
        )
    } else {
        tr(
            "lng_profile_set_photo_for_group",
            "Добавить фотографию группы",
        )
    };
    let paste = tr(
        "lng_profile_set_photo_for_from_clipboard",
        "Вставить из буфера обмена",
    );
    let labels = [
        (open, view),
        (report, complain),
        (change, choose),
        (clipboard, paste),
    ];
    let displayed = labels
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, label)| *label)
        .collect::<Vec<_>>();
    let width = menu::menu_width(ui, 156., &displayed);
    popup
        .frame(history_menu::history_popup_frame())
        .width(width)
        .show(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            if open && button_row(ui, "menu/image", resource!("menu/image"), view) {
                actions.push(Action::Picture(Choice::View));
            }
            if report && button_row(ui, "menu/report", resource!("menu/report"), complain) {
                actions.push(Action::Picture(Choice::Report));
            }
            if !change {
                return;
            }
            if open || report {
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 14.), Sense::hover());
                ui.painter().rect_filled(
                    Rect::from_min_max(
                        pos2(r.left(), r.top() + 4.),
                        pos2(r.right(), r.bottom() - 4.),
                    ),
                    0.,
                    color("menuSeparatorFg"),
                );
            }
            if button_row(ui, "menu/photo_set", resource!("menu/photo_set"), choose) {
                actions.push(Action::Picture(Choice::Choose(ui.ctx().clone(), false)));
            }
            if clipboard && button_row(ui, "menu/image", resource!("menu/image"), paste) {
                actions.push(Action::Picture(Choice::Choose(ui.ctx().clone(), true)));
            }
        });
}

fn current(app: &RAyugramApp, id: i64) -> Option<&Picture> {
    let info: &Info = app.peer_info.result.as_ref()?.as_ref().ok()?;
    info.picture
        .as_ref()
        .filter(|p| p.target.id() == Some(id) && app.peer_info.chat == Some(id))
}

pub(super) fn apply(app: &mut RAyugramApp, chat: &Chat, choice: Choice) {
    if app.ayu.streamer_mode
        || app.profile_gallery.is_some()
        || app.peer_info.photo_editor.is_some()
    {
        return;
    }
    let Some(picture) = current(app, chat.id).cloned() else {
        return;
    };
    match choice {
        Choice::View => profile::visit(app, picture, chat.title.clone(), PeerAction::Open),
        Choice::Report => profile::visit(app, picture, chat.title.clone(), PeerAction::Report),
        Choice::Choose(ctx, clipboard) if picture.target.can_change() => {
            let mut picker = photo::State::default();
            picker.choose(&ctx, clipboard);
            app.peer_info.photo_editor = Some(Box::new(Editor {
                picture,
                session: (app.account.id, app.auth_generation),
                picker,
            }));
        }
        Choice::Choose(..) => {}
    }
}

pub(super) fn overlay(root: &egui::Ui, app: &mut RAyugramApp, chat: &Chat) -> bool {
    let Some(mut editor) = app.peer_info.photo_editor.take() else {
        return false;
    };
    if editor.session != (app.account.id, app.auth_generation)
        || app.ayu.streamer_mode
        || editor.picture.target.id() != Some(chat.id)
        || !current(app, chat.id).is_some_and(|p| p.target.can_change())
    {
        return true;
    }
    if let Some(upload) = editor.picker.peer_overlay(root, app) {
        profile::visit(
            app,
            editor.picture,
            chat.title.clone(),
            PeerAction::Upload(upload),
        );
    } else if editor.picker.active() {
        app.peer_info.photo_editor = Some(editor);
    }
    true
}

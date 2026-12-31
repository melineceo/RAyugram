//! AddSaveDocumentAction is shared by history, shared media and the profile
//! player. A chat item is forwarded with its message ID and original caption.
use super::*;
use crate::{
    telegram::peer_info::{Page, Request as ProfileRequest, music as api},
    ui::{assets::MenuIcon, chats, forwarding},
};
use std::collections::HashSet;
type Key = (i64, i32);

#[derive(Default)]
pub(super) struct Cache {
    own: HashSet<i64>,
    last: Option<Instant>,
    loading: Option<u64>,
    add: BTreeMap<u64, i64>,
}
impl Music {
    pub(in crate::ui) fn need_ids(&self) -> bool {
        let state = &self.library;
        state.loading.is_none()
            && state.add.is_empty()
            && state
                .last
                .is_none_or(|age| age.elapsed() >= Duration::from_secs(30))
    }
    pub(in crate::ui) fn in_profile(&self, id: i64) -> bool {
        self.library.own.contains(&id) || self.library.add.values().any(|&v| v == id)
    }
    pub(in crate::ui) fn sync_ids(&mut self, ids: &HashSet<i64>) {
        if self.library.loading.is_some() {
            self.library.loading = None;
        }
        self.library.own.clone_from(ids);
        self.library.last = Some(Instant::now());
    }
    pub(crate) fn owns_save(&self, token: u64) -> bool {
        self.library.loading == Some(token) || self.library.add.contains_key(&token)
    }
    pub(crate) fn save_result(
        &mut self,
        token: u64,
        result: Result<Page, String>,
    ) -> Option<String> {
        let state = &mut self.library;
        if state.loading == Some(token) {
            state.loading = None;
            state.last = Some(Instant::now());
            if let Ok(Page::Playlist(slice)) = result
                && let Some(ids) = slice.saved
            {
                state.own = ids;
            }
            return None;
        }
        let id = state.add.remove(&token)?;
        match result {
            Ok(Page::MusicChanged(done)) if done == id => {
                state.own.insert(id);
                self.saved.insert(id);
                Some(
                    crate::telegram::settings_security::labels::tr(
                        "lng_saved_music_added",
                        "Аудиофайл добавлен в Ваш профиль.",
                    )
                    .to_owned(),
                )
            }
            Err(error) => {
                state.last = None;
                Some(error)
            }
            _ => {
                state.last = None;
                Some("Не удалось обновить плейлист".into())
            }
        }
    }
}
fn request(app: &mut App, q: api::Query, token: u64) {
    let account = app.account.id;
    app.send(Command::PeerProfilePage {
        account,
        chat: account,
        token,
        request: ProfileRequest::Playlist(q),
    });
}
pub(super) fn refresh(app: &mut App) {
    if !app.extras.music.need_ids()
        || app.worker.is_none()
        || app.account.id <= 0
        || app.signing_out
        || app.passcode.locked()
        || app.ayu.streamer_mode
    {
        return;
    }
    let token = app.next_request_id();
    app.extras.music.library.loading = Some(token);
    request(app, api::Query::Ids, token);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::ui) enum Destination {
    Profile,
    Saved,
    Downloads,
}
use Destination::*;
pub(super) fn save(app: &mut App, key: Key, id: i64, destination: Destination) {
    if app.worker.is_none()
        || app.passcode.locked()
        || app.account.id <= 0
        || app.signing_out
        || app.ayu.streamer_mode
        || app.pending_message_actions.contains(&key)
    {
        return;
    }
    let Some(m) = app
        .message_for_action(key.0, key.1)
        .filter(|m| app.allows_copy(key.0, m))
    else {
        return;
    };
    let Some(doc) = history::song(m).filter(|d| d.id() == id) else {
        return;
    };
    match destination {
        Profile if !app.extras.music.in_profile(id) => {
            let Some(input) = api::input(doc) else {
                return;
            };
            let token = app.next_request_id();
            let state = &mut app.extras.music.library;
            // Discard a stale IDs response arriving after this mutation.
            state.loading = None;
            state.add.insert(token, id);
            request(app, api::Query::Change(api::Edit::Add(input)), token);
        }
        Saved if key.0 != app.account.id => forwarding::save_message(app, key.0, key.1),
        Downloads => app.download_media_with_dialog(key.0, key.1, id, true),
        _ => {}
    }
}

pub(in crate::ui) fn destinations(
    ui: &mut egui::Ui,
    app: &App,
    saved: bool,
    from_self: bool,
) -> Option<Destination> {
    let save = assets::load_adaptive_mask(ui.ctx(), "menu/sound_add", resource!("menu/sound_add"));
    let button =
        chats::menu_row_with_padding(ui, Some(&save), "Сохранить в...", color("windowFg"), 35.);
    history_menu::arrow(ui, button.rect);
    let mut result = None;
    // SubMenu measures the leading gap using the parent menu's frame.
    // Give both levels the same zero horizontal margin before measuring.
    history_menu::menu_style(ui.style_mut());
    history_menu::submenu(ui, &button, |ui| {
        ui.set_width(156.);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        for (show, op, icon, label) in [
            (!saved, Profile, MenuIcon::Profile, "Профиль"),
            (!from_self, Saved, MenuIcon::Saved, "Избранное"),
            (true, Downloads, MenuIcon::Download, "Загрузки"),
        ] {
            if !show {
                continue;
            }
            let r = chats::menu_row_with_padding(
                ui,
                app.assets.menu.get(&icon),
                label,
                color("windowFg"),
                14.,
            );
            if r.clicked() || r.secondary_clicked() {
                result = Some(op);
                ui.close();
            }
        }
        ui.add_space(3.);
        let (line, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 6.), egui::Sense::hover());
        ui.painter().rect_filled(line, 0., color("windowBgOver"));
        let (note, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 42.), egui::Sense::hover());
        ui.painter().text(
            note.min + egui::vec2(17., 8.),
            egui::Align2::LEFT_TOP,
            "Выберите, куда будет\nсохранён аудиофайл.",
            egui::FontId::proportional(11.),
            color("windowFg"),
        );
    });
    if result.is_some() {
        ui.close();
    }
    result
}
pub(in crate::ui) fn has_submenu(app: &App, chat: i64, m: &Message) -> bool {
    !app.ayu.streamer_mode
        && app.allows_copy(chat, m)
        && history::song(m)
            .is_some_and(|d| chat != app.account.id || !app.extras.music.in_profile(d.id()))
}
pub(in crate::ui) fn submenu(
    ui: &mut egui::Ui,
    app: &App,
    chat: i64,
    m: &Message,
) -> Option<Action> {
    let id = history::song(m)?.id();
    let choice = destinations(
        ui,
        app,
        app.extras.music.in_profile(id),
        chat == app.account.id,
    )?;
    Some(Action::Save((chat, m.id), id, choice))
}

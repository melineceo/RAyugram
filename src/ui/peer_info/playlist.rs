//! Info::Saved::MusicProvider. The profile list, player queue and saved
//! downloads have distinct lifetimes. Keys here are document ids.
use super::*;
use crate::telegram::{
    forwarding::links::Attachment,
    peer_info::music::{self as api, Edit, Query},
    settings_security::labels::tr,
};
use crate::ui::{calls::join, extras::music, forwarding, history_menu};
use grammers_tl_types::enums::Document;
use std::collections::HashSet;
mod panel;
pub(super) mod row;
pub(in crate::ui) use panel::audio_panel;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Surface {
    Profile,
    Panel,
}

impl Surface {
    fn tracks(self, app: &RAyugramApp) -> &[Document] {
        match self {
            Self::Profile => &app.peer_info.playlist.rows,
            Self::Panel => app.extras.music.rows(),
        }
    }
    fn saved(self, app: &RAyugramApp) -> &HashSet<i64> {
        match self {
            Self::Profile => &app.peer_info.playlist.saved,
            Self::Panel => app.extras.music.saved(),
        }
    }
}

pub(in crate::ui) fn audio_saved(app: &RAyugramApp, peer: i64) -> HashSet<i64> {
    if app.peer_info.chat == Some(peer) {
        app.peer_info.playlist.saved.clone()
    } else {
        HashSet::new()
    }
}

#[derive(Default)]
pub(super) struct List {
    pub pending: Option<u64>,
    pub revision: u64,
    rows: Vec<Document>,
    saved: HashSet<i64>,
    next: Option<i32>,
    initialized: bool,
    edit: Option<Edit>,
    error: Option<String>,
    notice: Option<String>,
    deleting: Option<i64>,
    dirty: bool,
}
impl List {
    pub(super) fn begin(&mut self, token: u64, q: &Query) -> bool {
        if self.pending.is_some() {
            return false;
        }
        match q {
            Query::Ids => return false,
            Query::List(offset) if *offset != self.next.unwrap_or(0) => return false,
            Query::List(_) => self.error = None,
            Query::Change(e) => {
                if !self.rows.iter().any(|d| d.id() == e.id()) {
                    return false;
                }
                self.edit = Some(e.clone());
            }
        }
        self.pending = Some(token);
        true
    }
    fn move_target(&self, from: usize, after: Option<i64>) -> Option<usize> {
        let Some(id) = after else {
            return Some(0);
        };
        let pos = self.rows.iter().position(|d| d.id() == id)?;
        (from != pos).then_some(pos + usize::from(pos < from))
    }
    // Show the new order immediately in this list. Keep the committed queue
    // intact until Telegram confirms the change, including on failure.
    fn pending_move(&self) -> Option<(usize, usize)> {
        let Edit::Move(doc, after) = self.edit.as_ref()? else {
            return None;
        };
        let from = self.rows.iter().position(|d| d.id() == doc.id)?;
        Some((from, self.move_target(from, after.as_ref().map(|d| d.id))?))
    }
    fn complete(&mut self, edit: Edit) {
        let id = edit.id();
        if matches!(edit, Edit::Add(_)) {
            self.saved.insert(id);
            self.dirty = true;
            self.notice =
                Some(tr("lng_saved_music_added", "Аудиофайл добавлен в Ваш профиль.").to_string());
            return;
        }
        let Some(from) = self.rows.iter().position(|d| d.id() == id) else {
            return;
        };
        match edit {
            Edit::Remove(_) => {
                self.rows.remove(from);
                self.next = self.next.map(|offset| offset.saturating_sub(1));
                self.notice = Some(
                    tr(
                        "lng_saved_music_removed",
                        "Аудиофайл удалён из Вашего профиля.",
                    )
                    .to_string(),
                );
            }
            Edit::Move(_, after) => {
                let Some(target) = self.move_target(from, after.map(|d| d.id)) else {
                    return;
                };
                let track = self.rows.remove(from);
                self.rows.insert(target, track);
            }
            _ => return,
        }
        self.dirty = true;
    }
    pub(super) fn receive(
        &mut self,
        result: Result<Page, String>,
        mine: bool,
        info: &mut Option<Result<Info, String>>,
    ) {
        if self.pending.take().is_none() {
            return;
        }
        let edit = self.edit.take();
        match (result, edit) {
            (Ok(Page::Playlist(page)), None) => {
                if let Some(ids) = page.saved {
                    self.saved = ids;
                }
                let mut seen: HashSet<_> = self.rows.iter().map(|d| d.id()).collect();
                self.rows.extend(
                    page.tracks
                        .into_iter()
                        .filter(|d| api::input(d).is_some() && seen.insert(d.id())),
                );
                self.next = page.next;
                self.initialized = true;
                self.dirty = true;
            }
            (Ok(Page::MusicChanged(id)), Some(e))
                if e.id() == id && (mine || matches!(e, Edit::Add(_))) =>
            {
                self.complete(e)
            }
            (Err(error), Some(_)) => self.notice = Some(error),
            (Err(error), None) => self.error = Some(error),
            _ => self.error = Some("Не удалось обновить плейлист".into()),
        }
        if self.dirty
            && let Some(Ok(info)) = info
            && (!self.rows.is_empty() || self.next.is_none())
        {
            info.music = self.rows.first().cloned();
        }
    }
    pub(super) fn more(&self) -> bool {
        self.pending.is_none() && self.error.is_none() && self.next.is_some()
    }
    fn reorder(&self, id: i64, destination: usize) -> Option<Edit> {
        let current = self.rows.iter().position(|d| d.id() == id)?;
        if current == destination || destination >= self.rows.len() {
            return None;
        }
        let after = if destination == 0 {
            None
        } else {
            let predecessor = destination - usize::from(current > destination);
            Some(api::input(self.rows.get(predecessor)?)?)
        };
        Some(Edit::Move(api::input(&self.rows[current])?, after))
    }
}
pub(super) fn open(app: &mut RAyugramApp, id: i64) {
    let list = &mut app.peer_info.playlist;
    if list.pending.is_some() {
        return;
    }
    *list = List {
        revision: list.revision.wrapping_add(1),
        ..Default::default()
    };
    load(app, id);
}
pub(super) fn load(app: &mut RAyugramApp, id: i64) {
    let list = &app.peer_info.playlist;
    if list.pending.is_some() || (list.initialized && list.next.is_none()) {
        return;
    }
    request(
        app,
        id,
        Request::Playlist(Query::List(list.next.unwrap_or(0))),
    );
}
pub(super) fn sync(app: &mut RAyugramApp, id: i64) {
    let list = &mut app.peer_info.playlist;
    if let Some(text) = list.notice.take() {
        app.status_notice = Some((text, Instant::now()));
    }
    if std::mem::take(&mut list.dirty) {
        let list = &app.peer_info.playlist;
        if !app.peer_info.mine {
            app.extras.music.sync_ids(&list.saved);
        } else if list.next.is_none() {
            app.extras
                .music
                .sync_ids(&list.rows.iter().map(|d| d.id()).collect());
        }
        music::update_queue(
            &mut app.extras.music,
            id,
            &list.rows,
            list.next,
            &list.saved,
        );
        if list.rows.is_empty() && list.initialized && list.next.is_none() {
            app.peer_info.view = View::Details;
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Event {
    Play(i64),
    SaveAs(i64),
    Download(i64),
    Reveal(i64),
    Forward(i64),
    Save(i64),
    Add(i64),
    Delete(i64),
    Move(i64, usize),
}
fn file<'a>(
    app: &'a RAyugramApp,
    peer: i64,
    id: i64,
) -> Option<&'a crate::storage::downloads::Row> {
    app.peer_info
        .gallery
        .files
        .as_deref()?
        .shared_row(app.account.id, peer, 0, id)
}
pub(super) fn perform(app: &mut RAyugramApp, chat: &Chat, event: Event) {
    if app.peer_info.view != View::Playlist
        || app.peer_info.chat != Some(chat.id)
        || app.ayu.streamer_mode
    {
        return;
    }
    dispatch(app, chat, event, Surface::Profile)
}

fn dispatch(app: &mut RAyugramApp, chat: &Chat, event: Event, source: Surface) {
    use Event::*;
    if source == Surface::Panel && matches!(event, Add(_) | Delete(_) | Move(..)) {
        if !panel::open_for_edit(app, chat) {
            return;
        }
        return perform(app, chat, event);
    }
    let mine = app.peer_info.mine && chat.id == app.account.id;
    let list = &app.peer_info.playlist;
    let id = match event {
        Play(i)
        | SaveAs(i)
        | Download(i)
        | Reveal(i)
        | Forward(i)
        | Save(i)
        | Add(i)
        | Delete(i)
        | Move(i, _) => i,
    };
    let Some(doc) = source.tracks(app).iter().find(|d| d.id() == id) else {
        return;
    };
    let Some(input) = api::input(doc) else {
        return;
    };
    match event {
        Play(_) if source == Surface::Panel => music::select(app, chat.id, id),
        Play(_) => music::start(app, chat, list.rows.clone(), list.next, id),
        SaveAs(_) | Download(_) => {
            if let Some(transfer) = file(app, chat.id, id).filter(|r| r.active()) {
                if matches!(event, Download(_)) {
                    transfer.cancel();
                }
            } else if let Some(attachment) = api::attachment(doc) {
                app.download_from(chat.id, 0, id, matches!(event, SaveAs(_)), Some(attachment));
            }
        }
        Reveal(_) => {
            if let Some(key) = file(app, chat.id, id).filter(|r| !r.active()).map(|r| r.id)
                && let Some(mut files) = app.peer_info.gallery.files.take()
            {
                files.shared_file(app, key, true);
                app.peer_info.gallery.files = Some(files);
            }
        }
        Forward(_) => forwarding::forward_track(app, chat.id, input, api::title(doc)),
        Save(_) => forwarding::save_profile_item(app, Attachment::Music(input)),
        Add(_) if !mine && !list.saved.contains(&id) => request(
            app,
            chat.id,
            Request::Playlist(Query::Change(Edit::Add(input))),
        ),
        Delete(_) if mine && list.pending.is_none() => app.peer_info.playlist.deleting = Some(id),
        Move(_, position) if mine => {
            if let Some(e) = list.reorder(id, position) {
                request(app, chat.id, Request::Playlist(Query::Change(e)));
            }
        }
        _ => {}
    }
}
pub(super) fn overlay(root: &egui::Ui, app: &mut RAyugramApp, chat: &Chat) -> bool {
    let list = &mut app.peer_info.playlist;
    let Some(id) = list.deleting else {
        return false;
    };
    if app.account.id != chat.id || !app.peer_info.mine || list.pending.is_some() {
        list.deleting = None;
        return false;
    }
    let Some(doc) = list.rows.iter().find(|d| d.id() == id).and_then(api::input) else {
        list.deleting = None;
        return false;
    };
    let modal = join::dialog(root, "remove-saved-song").show(root.ctx(), |ui| {
        let width = (crate::ui::window::body_rect(root).width() - 20.).clamp(200., 320.);
        let question = tr(
            "lng_selected_remove_saved_music",
            "Удалить этот файл из Вашего профиля?",
        );
        let mut layout = egui::text::LayoutJob::simple(
            question.to_string(),
            FontId::proportional(14.),
            color("boxTextFg"),
            width - 48.,
        );
        layout.sections[0].format.line_height = Some(22.);
        let text = ui.painter().layout_job(layout);
        let (r, _) = ui.allocate_exact_size(vec2(width, text.size().y + 84.), Sense::hover());
        ui.painter()
            .galley(r.min + vec2(24., 18.), text, color("boxTextFg"));
        let foot = r.with_min_y(r.bottom() - 54.);
        let (yes, left) =
            history_menu::footer_button(ui, foot, r.right() - 10., "Удалить", true, true, true);
        let no = history_menu::footer_button(ui, foot, left - 6., "Отмена", false, true, true).0;
        (yes, no)
    });
    if modal.should_close() || modal.inner.1 {
        list.deleting = None;
    } else if modal.inner.0 {
        list.deleting = None;
        request(
            app,
            chat.id,
            Request::Playlist(Query::Change(Edit::Remove(doc))),
        );
    }
    true
}
pub(super) fn page(ui: &mut egui::Ui, app: &RAyugramApp, chat: &Chat, actions: &mut Vec<Action>) {
    let list = &app.peer_info.playlist;
    let n = list.rows.len();
    if n > 0 {
        ui.add_space(5.);
        let (bounds, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), n as f32 * row::HEIGHT),
            Sense::hover(),
        );
        let visible = ui.clip_rect().intersect(bounds);
        if visible.is_positive() {
            let first = ((visible.top() - bounds.top()) / row::HEIGHT).floor() as usize;
            let end = ((visible.bottom() - bounds.top()) / row::HEIGHT).ceil() as usize;
            row::paint(
                ui,
                app,
                chat,
                bounds,
                first.min(n)..end.min(n),
                Surface::Profile,
                actions,
            );
        }
        ui.add_space(5.);
    }
    if !list.initialized && list.pending.is_some() {
        spinner(ui);
    } else if let Some(error) = &list.error {
        error_row(ui, error, Action::LoadMore, actions);
    }
}

#[cfg(test)]
mod tests;

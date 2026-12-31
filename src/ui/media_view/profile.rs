//! Userpics have a different source, order and menu from shared chat media.
//! Use the same native viewport and window preferences as the media viewer.
use super::{Command, RAyugramApp, color};
use crate::telegram::profile_photos::{self as photos, Action, Data, Item, Kind, Request};
use eframe::egui::{self, TextureHandle, Vec2};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

use photos::peer::{self, Edit, Owner, Picture, Target};

mod export;
mod report;
#[cfg(test)]
mod tests;
mod view;

struct Image {
    texture: TextureHandle,
    copy: egui::ColorImage,
    bytes: Arc<[u8]>,
}

struct Entry {
    photo: Item,
    thumbnail: Option<TextureHandle>,
    image: Option<Image>,
    thumb_failed: bool,
    error: Option<String>,
}
impl Entry {
    fn new(photo: Item) -> Self {
        Self {
            photo,
            thumbnail: None,
            image: None,
            thumb_failed: false,
            error: None,
        }
    }
    fn texture(&self) -> Option<&TextureHandle> {
        self.image
            .as_ref()
            .map(|i| &i.texture)
            .or(self.thumbnail.as_ref())
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    View,
    Confirm,
    Saving,
    Error,
    Report,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Intent {
    Close,
    Move(usize),
    Retry,
    Copy,
    Download(bool),
    Remove,
    Set,
    Report,
    Rotate,
    Profile,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ticket {
    List(i64),
    File(i64, Kind),
}
type Flight = (Ticket, oneshot::Receiver<photos::Reply>);

struct Visiting {
    target: Target,
    session: (i64, u64),
    name: String,
    report: report::Form,
    saving: Option<(bool, oneshot::Receiver<photos::Reply>)>,
}

pub(crate) struct Gallery {
    visiting: Option<Box<Visiting>>,
    items: Vec<Entry>,
    active: Option<i64>,
    total: usize,
    index: usize,
    after: Option<i64>,
    requests: Vec<Flight>,
    failure: Option<String>,
    phase: Phase,
    rotate: u8,
    zoom: i32,
    pan: Vec2,
    pending: Option<Intent>,
    exporter: export::State,
    #[cfg(windows)]
    window: super::window::State,
    #[cfg(windows)]
    motion: Option<(super::Frames, f32, Instant)>,
    clip_started: bool,
    radius: usize,
    #[cfg(windows)]
    clip_error: bool,
}

impl Gallery {
    fn new(app: &RAyugramApp, now: Option<Item>) -> Self {
        Self {
            visiting: None,
            active: now.as_ref().map(|p| p.id),
            items: now.into_iter().map(Entry::new).collect(),
            total: 0,
            index: 0,
            after: Some(0),
            requests: Vec::new(),
            failure: None,
            phase: Phase::View,
            rotate: 0,
            zoom: 0,
            pan: Vec2::ZERO,
            pending: None,
            exporter: Default::default(),
            #[cfg(windows)]
            window: super::window::State::new(app.settings.media_view_window),
            #[cfg(windows)]
            motion: None,
            clip_started: false,
            radius: 1,
            #[cfg(windows)]
            clip_error: false,
        }
    }

    fn current(&self) -> Option<&Entry> {
        self.items.get(self.index)
    }
    fn can_promote(&self) -> bool {
        self.current()
            .is_some_and(|e| Some(e.photo.id) != self.active)
            && self.visiting.as_ref().is_none_or(|v| v.target.can_change())
    }
    fn can_remove(&self) -> bool {
        self.current()
            .is_some_and(|e| match self.visiting.as_ref() {
                Some(v) => v.target.can_change() && Some(e.photo.id) == self.active,
                None => self.total > 0,
            })
    }
    fn can_report(&self) -> bool {
        self.visiting.as_ref().is_some_and(|v| {
            self.current()
                .is_some_and(|e| v.target.can_report(e.photo.id))
        })
    }
    fn owner_id(&self, app: &RAyugramApp) -> i64 {
        self.visiting
            .as_ref()
            .map_or(app.account.id, |v| v.target.id().unwrap_or_default())
    }
    fn for_peer(app: &RAyugramApp, picture: Picture, name: String) -> Self {
        let mut gallery = Self::new(app, picture.current);
        gallery.visiting = Some(Box::new(Visiting {
            target: picture.target,
            name,
            session: (app.account.id, app.auth_generation),
            report: Default::default(),
            saving: None,
        }));
        gallery
    }
    fn valid(&self, app: &RAyugramApp) -> bool {
        self.visiting.as_ref().is_none_or(|v| {
            v.session == (app.account.id, app.auth_generation)
                && v.target.id().is_some_and(|id| id != app.account.id)
        })
    }
    fn stop_reading(&mut self) {
        self.requests.clear();
        #[cfg(windows)]
        {
            self.motion = None;
        }
    }
    fn write_peer(&mut self, app: &RAyugramApp, edit: Edit) {
        if self.phase == Phase::Saving
            || !self.valid(app)
            || app.ayu.streamer_mode
            || app.worker.is_none()
        {
            return;
        }
        let reporting = matches!(edit, Edit::Report { .. });
        let Some(v) = self.visiting.as_mut() else {
            return;
        };
        if !reporting && !v.target.can_change() {
            return;
        }
        let change = peer::Change {
            target: v.target,
            expected: self.active,
            edit,
        };
        let (reply, rx) = oneshot::channel();
        app.send(Command::ProfilePhotos {
            account: v.session.0,
            generation: v.session.1,
            request: Request::PeerChange(Box::new(change)),
            reply,
        });
        v.saving = Some((reporting, rx));
        self.phase = Phase::Saving;
        self.stop_reading();
    }
    fn peer_saved(&mut self, ctx: &egui::Context, app: &mut RAyugramApp) -> bool {
        let Some(v) = self.visiting.as_mut() else {
            return false;
        };
        let Some((reporting, rx)) = v.saving.as_mut() else {
            return false;
        };
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(oneshot::error::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(60));
                return false;
            }
            Err(_) => Err("Соединение прервано.".into()),
        };
        let reported = *reporting;
        v.saving = None;
        if matches!(result, Ok(Data::PeerChanged)) {
            if let Some(id) = v.target.id() {
                crate::ui::peer_info::picture_changed(app, id, reported);
            }
            return true;
        }
        self.phase = Phase::Error;
        self.failure = Some(
            result
                .err()
                .unwrap_or_else(|| "Фотография недоступна.".into()),
        );
        false
    }
    fn navigate(&mut self, index: usize) {
        if index >= self.items.len() || index == self.index {
            return;
        }
        self.index = index;
        self.pending = None;
        self.rotate = 0;
        self.zoom = 0;
        self.pan = Vec2::ZERO;
        self.clip_started = false;
        #[cfg(windows)]
        {
            self.motion = None;
            self.clip_error = false;
        }
        // In-flight loads are cancelled as soon as their receiver drops.
        self.requests.retain(|(key, _)| match key {
            Ticket::List(_) => true,
            Ticket::File(id, kind) => self
                .items
                .iter()
                .position(|e| e.photo.id == *id)
                .is_some_and(|i| match kind {
                    Kind::Thumbnail => i.abs_diff(index) <= self.radius,
                    Kind::Image => i == index,
                    Kind::Video => false,
                }),
        });
        for (i, entry) in self.items.iter_mut().enumerate() {
            let gap = i.abs_diff(index);
            if gap > 1 {
                entry.image = None;
            }
            if gap > self.radius + 1 {
                entry.thumbnail = None;
            }
        }
    }
    fn merge(&mut self, photos: Vec<Item>, count: i32, next: Option<i64>) {
        let before = self.items.len();
        let first = self.after == Some(0);
        let mut added = 0;
        let mut ids = self
            .items
            .iter()
            .map(|e| e.photo.id)
            .collect::<std::collections::HashSet<_>>();
        for photo in photos {
            if ids.insert(photo.id) {
                self.items.push(Entry::new(photo));
                added += 1;
            } else if let Some(e) = self.items.iter_mut().find(|e| e.photo.id == photo.id) {
                e.photo = photo;
            }
        }
        if first {
            // A partial user record may contain only a small avatar. The first
            // item returned by photos.getUserPhotos is then the current photo.
            if self.active.is_none() {
                self.active = self.items.first().map(|entry| entry.photo.id);
            }
            self.total = (count.max(0) as usize).max(self.items.len());
        }
        self.after =
            next.filter(|_| (added > 0 || first && before > 0) && self.items.len() < self.total);
        if self.after.is_none() {
            self.total = self.items.len();
        }
        if self.items.is_empty() {
            self.failure = Some("Фотография профиля недоступна.".into());
        }
    }

    fn request(&mut self, app: &RAyugramApp, ticket: Ticket) {
        if self.requests.iter().any(|(k, _)| *k == ticket) {
            return;
        }
        let request = match ticket {
            Ticket::List(after) => match &self.visiting {
                Some(v) => Request::PeerList {
                    target: v.target,
                    after,
                },
                None => Request::List { after },
            },
            Ticket::File(id, kind) => {
                let Some(photo) = self
                    .items
                    .iter()
                    .find(|e| e.photo.id == id)
                    .map(|e| e.photo.clone())
                else {
                    return;
                };
                Request::Load { photo, kind }
            }
        };
        let (reply, rx) = oneshot::channel();
        app.send(Command::ProfilePhotos {
            account: app.account.id,
            generation: app.auth_generation,
            request,
            reply,
        });
        self.requests.push((ticket, rx));
    }

    fn receive(&mut self, ctx: &egui::Context, ticket: Ticket, data: photos::Reply) {
        let Ticket::File(id, kind) = ticket else {
            match data {
                Ok(Data::List {
                    photos,
                    count,
                    after,
                }) => self.merge(photos, count, after),
                // A chat may allow access to its current photo but hide history.
                Err(_) if self.visiting.is_some() && !self.items.is_empty() => {
                    self.total = self.items.len();
                    self.after = None;
                }
                Err(e) => self.failure = Some(e),
                _ => {}
            }
            return;
        };
        let main = self.current().is_some_and(|e| e.photo.id == id);
        let Some(item) = self.items.iter_mut().find(|e| e.photo.id == id) else {
            return;
        };
        match data {
            Ok(Data::Picture { bytes, image }) => {
                let texture = ctx.load_texture(
                    format!("profile-{id}-{kind:?}"),
                    image.clone(),
                    egui::TextureOptions::LINEAR,
                );
                if let Some(bytes) = bytes {
                    item.image = Some(Image {
                        texture,
                        copy: image,
                        bytes,
                    });
                    item.error = None;
                } else {
                    item.thumbnail = Some(texture);
                }
            }
            #[cfg(windows)]
            Ok(Data::Video { file, duration }) if main => {
                self.motion = super::Frames::start(file, ctx.clone())
                    .ok()
                    .map(|frames| (frames, duration, Instant::now()));
                self.clip_error = self.motion.is_none();
            }
            Err(e) => match kind {
                Kind::Thumbnail => item.thumb_failed = true,
                Kind::Image => {
                    item.error = Some(e);
                    if main {
                        self.pending = None;
                    }
                }
                Kind::Video => {
                    #[cfg(windows)]
                    {
                        self.clip_error = true;
                    }
                }
            },
            _ => {}
        }
    }

    fn pump(&mut self, app: &RAyugramApp, ctx: &egui::Context) {
        let mut i = 0;
        while i < self.requests.len() {
            let data = match self.requests[i].1.try_recv() {
                Ok(data) => data,
                Err(oneshot::error::TryRecvError::Closed) => Err("Соединение прервано.".into()),
                Err(oneshot::error::TryRecvError::Empty) => {
                    i += 1;
                    continue;
                }
            };
            let (ticket, _) = self.requests.swap_remove(i);
            self.receive(ctx, ticket, data);
        }
        if self.failure.is_none()
            && self.index + 8 >= self.items.len()
            && let Some(after) = self.after
        {
            self.request(app, Ticket::List(after));
        }
        if let Some(e) = self.current() {
            let id = e.photo.id;
            let need = e.image.is_none() && e.error.is_none();
            let animated = !self.clip_started && photos::video(&e.photo).is_some();
            if need {
                self.request(app, Ticket::File(id, Kind::Image));
            }
            #[cfg(windows)]
            if animated {
                self.clip_started = true;
                self.request(app, Ticket::File(id, Kind::Video));
            }
            let range = self.index.saturating_sub(self.radius)
                ..(self.index + self.radius + 1).min(self.items.len());
            for i in range {
                if self.requests.len() >= 5 {
                    break;
                }
                let entry = &self.items[i];
                if i != self.index && entry.texture().is_none() && !entry.thumb_failed {
                    self.request(app, Ticket::File(entry.photo.id, Kind::Thumbnail));
                }
            }
        }
        if !self.requests.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(40));
        }
    }
    fn retry(&mut self) {
        self.failure = None;
        if self.items.is_empty() {
            self.after = Some(0);
        }
        if let Some(e) = self.items.get_mut(self.index) {
            e.error = None;
        }
        for e in &mut self.items {
            e.thumb_failed = false;
        }
        #[cfg(windows)]
        if self.clip_error {
            self.clip_started = false;
            self.clip_error = false;
        }
    }

    fn write(&mut self, app: &RAyugramApp, action: Action) {
        if self.phase == Phase::Saving
            || app.worker.is_none()
            || (self.visiting.is_none() && app.profile_editor.pending)
            || app.ayu.streamer_mode
        {
            return;
        }
        if action == Action::SetCurrent && !self.can_promote() {
            return;
        }
        let Some(e) = self.current() else { return };
        if action == Action::Remove && !self.can_remove() {
            return;
        }
        if self.visiting.is_some() {
            let edit = match action {
                Action::Remove => Edit::Remove(e.photo.id),
                Action::SetCurrent => Edit::Set(e.photo.clone()),
            };
            self.write_peer(app, edit);
            return;
        }
        let change = photos::Change {
            photo: e.photo.clone(),
            expected: self.active,
            action,
        };
        self.phase = Phase::Saving;
        self.stop_reading();
        app.send(Command::ChangeProfilePhoto {
            account: app.account.id,
            generation: app.auth_generation,
            change,
        });
    }
}

pub(crate) fn changed(app: &mut RAyugramApp, result: Result<photos::Updated, String>) {
    match result {
        Ok(updated) => {
            let changed = app
                .profile
                .as_ref()
                .and_then(|p| p.current_photo.as_ref())
                .map(|p| p.id)
                != updated.current.as_ref().map(|p| p.id);
            if let Some(profile) = &mut app.profile {
                profile.has_photo = updated.current.is_some();
                profile.current_photo = updated.current;
            }
            if changed {
                crate::ui::settings_profile::update_avatar(
                    app,
                    updated.avatar.map(Arc::unwrap_or_clone),
                );
            }
            if app
                .profile_gallery
                .as_ref()
                .is_some_and(|g| g.visiting.is_none() && g.phase == Phase::Saving)
            {
                app.profile_gallery = None;
            }
            app.request_profile();
        }
        Err(e) => {
            if let Some(g) = app
                .profile_gallery
                .as_mut()
                .filter(|g| g.visiting.is_none() && g.phase == Phase::Saving)
            {
                g.phase = Phase::Error;
                g.failure = Some(e);
            }
        }
    }
}

pub(in crate::ui) enum PeerAction {
    Open,
    Report,
    Upload(crate::telegram::settings_profile::photo::Upload),
}

pub(in crate::ui) fn visit(
    app: &mut RAyugramApp,
    picture: Picture,
    name: String,
    action: PeerAction,
) {
    if app.ayu.streamer_mode
        || app.worker.is_none()
        || app.profile_gallery.is_some()
        || picture.target.id() != app.peer_info.chat
        || app.peer_info.chat.is_none()
    {
        return;
    }
    let mut gallery = Gallery::for_peer(app, picture, name);
    if !gallery.valid(app) {
        return;
    }
    match action {
        PeerAction::Open if gallery.current().is_some() => {}
        PeerAction::Report
            if gallery.can_report()
                && gallery
                    .visiting
                    .as_ref()
                    .is_some_and(|v| v.target.cover_report) =>
        {
            gallery.phase = Phase::Report;
        }
        PeerAction::Upload(upload)
            if gallery
                .visiting
                .as_ref()
                .is_some_and(|v| v.target.can_change()) =>
        {
            gallery.write_peer(app, Edit::Upload(upload));
        }
        _ => return,
    }
    super::close(app);
    app.profile_gallery = Some(gallery);
}

pub(crate) fn open(app: &mut RAyugramApp) {
    if app.ayu.streamer_mode
        || app.worker.is_none()
        || app.profile_editor.pending
        || !app.profile.as_ref().is_some_and(|p| p.has_photo)
    {
        return;
    }
    let current = app.profile.as_ref().and_then(|p| p.current_photo.clone());
    super::close(app);
    app.profile_gallery = Some(Gallery::new(app, current));
}

pub(super) fn show(root: &egui::Ui, app: &mut RAyugramApp, owner: isize) {
    let Some(mut gallery) = app.profile_gallery.take() else {
        return;
    };
    if !gallery.valid(app) || gallery.peer_saved(root.ctx(), app) {
        return;
    }
    if gallery.phase == Phase::Report {
        if !gallery.can_report() {
            return;
        }
        let Some(photo) = gallery.current().map(|e| e.photo.clone()) else {
            return;
        };
        let Some(v) = gallery.visiting.as_mut() else {
            return;
        };
        match v.report.show(root, v.target.owner, photo) {
            report::Result::Close => return,
            report::Result::Submit(edit) => gallery.write_peer(app, edit),
            report::Result::Stay => {}
        }
        app.profile_gallery = Some(gallery);
        return;
    }
    if gallery.phase != Phase::View {
        if !view::decision(root, app, &mut gallery) {
            app.profile_gallery = Some(gallery);
        }
        return;
    }
    gallery.pump(app, root.ctx());
    gallery.exporter.poll(root.ctx());
    let action = view::viewport(root, app, owner, &mut gallery);
    let action = action.or_else(|| {
        gallery
            .current()
            .and_then(|e| e.image.as_ref())
            .is_some()
            .then(|| gallery.pending.take())
            .flatten()
    });
    match action {
        Some(Intent::Close) => return,
        Some(Intent::Profile) => {
            if gallery.visiting.is_none() && !app.show_settings {
                app.open_settings(crate::ui::SettingsPage::Account);
            }
            return;
        }
        Some(Intent::Move(i)) => gallery.navigate(i),
        Some(Intent::Retry) => gallery.retry(),
        Some(Intent::Rotate) => gallery.rotate = (gallery.rotate + 3) % 4,
        Some(Intent::Remove) if gallery.can_remove() => {
            gallery.phase = Phase::Confirm;
            gallery.stop_reading();
        }
        Some(Intent::Report) if gallery.can_report() => {
            gallery.phase = Phase::Report;
            gallery.stop_reading();
        }
        Some(Intent::Report | Intent::Remove) => {}
        Some(Intent::Set) => gallery.write(app, Action::SetCurrent),
        Some(action @ (Intent::Download(_) | Intent::Copy)) => {
            if let Some(e) = gallery.items.get(gallery.index) {
                if let Some(image) = &e.image {
                    match action {
                        Intent::Copy => root.ctx().copy_image(image.copy.clone()),
                        Intent::Download(ask) => {
                            gallery
                                .exporter
                                .save(app, &e.photo, image.bytes.clone(), ask)
                        }
                        _ => {}
                    }
                } else if e.error.is_none() {
                    gallery.pending = Some(action);
                }
            }
        }
        None => {}
    }
    app.profile_gallery = Some(gallery);
}

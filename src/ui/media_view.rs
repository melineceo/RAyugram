use std::{collections::BTreeMap, sync::Arc};

use chrono::Local;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Vec2, pos2, vec2};

use super::{
    assets::{self, MediaContent},
    channel_tools::resource,
    chats,
    theme::{color, semibold},
};
use crate::{
    app::RAyugramApp,
    model::{Chat, MediaPreview, Message},
    telegram::{
        Command,
        directory::{Destination, PeerTarget},
        media_view::{Content, Group, Loaded, PlaybackSource},
    },
};

pub(super) mod editor;
pub(crate) mod profile;
mod ocr;
pub(super) mod menu;
pub(crate) mod saved;
#[cfg(windows)]
mod pip;
#[cfg(windows)]
pub(crate) use pip::Placement as PipPlacement;
mod playback;
mod visibility;
#[cfg(windows)]
pub(super) use playback::rotation::Frames;
#[cfg(windows)]
pub(super) use playback::speed::Menu as SpeedMenu;
#[cfg(windows)]
pub(in crate::ui) mod window;
pub(crate) use playback::Preferences as PlaybackPreferences;
pub(super) use playback::VideoActivity;
#[cfg(windows)]
pub(crate) use window::Preferences as WindowPreferences;
#[cfg(windows)]
pub(in crate::ui) use window::work_area;

enum Load {
    Waiting,
    Image(MediaContent, Option<egui::ColorImage>),
    Video(PlaybackSource),
    File,
    Failed(String),
}

pub(crate) struct Viewer {
    // Admin-log items and welcome templates are not history ids. Keep the
    // original MTProto file reference out of the normal history/cache.
    detached: Option<Box<grammers_client::media::Media>>,
    chat: Chat,
    message: Message,
    group: Group,
    topic: Option<i32>,
    items: BTreeMap<i32, Message>,
    positions:BTreeMap<i32,usize>,
    count:usize,
    requested_around: Option<i32>,
    item_request: u64,
    media_request: u64,
    load: Load,
    dc: Option<i32>,
    playback: playback::State,
    rotate: u8,
    zoom: i32,
    pan: Vec2,
    video_fullscreen: bool,
    controls: visibility::Visibility,
    #[cfg(windows)]
    window: window::State,
    progressive: bool,
    sharing: bool,
    recognition: ocr::State,
    notice:Option<saved::Notice>,
    editor: Option<editor::Editor>,
    #[cfg(windows)]
    pip: Option<pip::Pip>,
}

impl Viewer {
    pub(crate) fn last_video_activity(&self) -> Option<std::time::Instant> {
        self.playback.activity.at
    }
}

pub(super) fn is_modal(app: &RAyugramApp) -> bool {
    app.profile_gallery.is_some() || app.media_viewer.as_ref().is_some_and(|viewer| {
        #[cfg(windows)]
        return viewer.pip.is_none();
        #[cfg(not(windows))]
        {
            let _ = viewer;
            true
        }
    })
}

pub(super) fn openable(app: &RAyugramApp, message: &Message) -> bool {
    !app.ayu.streamer_mode
        && message
            .media
            .as_ref()
            .is_some_and(|media| media.ttl_seconds.is_none())
        && (!message.local_deleted || message.media.as_ref().is_some_and(|media| media.archived))
        && Group::for_message(message).is_some()
}

pub(super) fn open_history(app: &mut RAyugramApp, chat_id: i64, message_id: i32) {
    let Some(chat) = app.discussion(chat_id).and_then(|thread| thread.chat())
        .or_else(|| app.chats.iter().chain(&app.archived_chats).find(|chat| chat.id == chat_id))
        .cloned()
    else {
        return;
    };
    let Some(mut message) = app.message(chat_id, message_id).cloned() else {
        return;
    };
    if message.media.as_ref().is_some_and(|m|m.song.is_some()) {
        super::extras::music::from_message(app,&chat,message_id);
        return;
    }
    if message.media.is_none() && message.web_page.is_some() {
        // A webpage attachment is a standalone viewer, not a member of
        // the chat's shared photos. Only promote it on the viewer copy.
        message.media = message.preview_media().cloned();
        if let Some(group) = Group::for_message(&message) {
            open(app, chat, message, group, None, BTreeMap::new(),None);
        }
        return;
    }
    let Some(group) = Group::for_message(&message) else {
        return;
    };
    let mut items = BTreeMap::new();
    if let Some(history) = app.visible_history(chat_id) {
        for item in &history.messages {
            if Group::for_message(item) == Some(group)
                && !item.local_deleted
                && item.topic_peer_id == message.topic_peer_id
            {
                items.insert(item.id, item.clone());
            }
        }
    }
    open(
        app,
        chat,
        message,
        group,
        app.composer_topic(chat_id),
        items,
        None,
    );
}

pub(super) fn open_gallery(app: &mut RAyugramApp, chat: Chat, message_id: i32) {
    let Some(message) = app
        .peer_info
        .media
        .iter()
        .find(|item| item.message.id == message_id)
        .map(|item| item.message.clone())
    else {
        return;
    };
    let Some(group) = Group::for_message(&message) else {
        return;
    };
    let items = app
        .peer_info
        .media
        .iter()
        .filter(|item| Group::for_message(&item.message) == Some(group))
        .map(|item| (item.message.id, item.message.clone()))
        .collect();
    open(app, chat, message, group, None, items,None);
}

pub(super) fn open_detached(app:&mut RAyugramApp,chat_id:i64,message:Message,source:grammers_client::media::Media){
    if message.id!=0 || message.preview_media_id()!=crate::telegram::media_preview(&source).map(|m|m.id){return}
    let Some(group)=Group::for_message(&message).or_else(||{
        let m=message.media.as_ref()?;
        (m.kind==crate::model::MediaKind::Audio || m.round).then_some(Group::File)
    }) else{return};
    let Some(chat)=app.chats.iter().chain(&app.archived_chats).find(|c|c.id==chat_id).cloned() else{return};
    open(app,chat,message,group,None,BTreeMap::new(),Some(Box::new(source)));
}

fn open(
    app: &mut RAyugramApp,
    chat: Chat,
    message: Message,
    group: Group,
    topic: Option<i32>,
    mut items: BTreeMap<i32, Message>,
    detached: Option<Box<grammers_client::media::Media>>,
) {
    if app.ayu.streamer_mode || message.media.as_ref().is_none_or(|m|m.ttl_seconds.is_some())
        || detached.is_none() && !openable(app, &message) || app.worker.is_none() && !message.local_deleted {
        return;
    }
    close(app);
    items.insert(message.id, message.clone());
    let mut viewer = Viewer {
        detached,
        chat,
        message,
        group,
        topic,
        items,
        positions:Default::default(),
        count:0,
        requested_around: None,
        item_request: 0,
        media_request: 0,
        load: Load::Waiting,
        dc: None,
        playback: playback::State::new(app.settings.media_playback),
        rotate: 0,
        zoom: 0,
        pan: Vec2::ZERO,
        video_fullscreen: false,
        controls: Default::default(),
        #[cfg(windows)]
        window: window::State::new(app.settings.media_view_window),
        progressive: true,
        sharing:false,
        recognition: Default::default(),
        notice:None,
        editor: None,
        #[cfg(windows)]
        pip: None,
    };
    viewer.request(app);
    viewer.request_items(app);
    app.media_viewer = Some(viewer);
}

pub(crate) fn close(app: &mut RAyugramApp) {
    app.profile_gallery = None;
    if let Some(viewer) = app.media_viewer.take() {
        if viewer.sharing {app.forwarding.close_picker();}
        if viewer.editor.is_some() {
            app.emoji_panel.media.close_editor_sticker();
        }
        app.send(Command::CancelViewerLoads);
    }
}

pub(crate) fn reconnect(app: &mut RAyugramApp) {
    if let Some(mut viewer) = app.media_viewer.take() {
        if matches!(viewer.load, Load::Waiting) && !viewer.message.local_deleted {
            viewer.request(app);
            viewer.requested_around = None;
            viewer.request_items(app);
        }
        app.media_viewer = Some(viewer);
    }
}

impl Viewer {
    pub(super) fn sharing(&self)->bool{self.sharing}
    pub(crate) fn can_copy(&self, app: &RAyugramApp) -> bool {
        !self.message.local_deleted && app.allows_copy(self.chat.id, &self.message)
    }

    fn can_edit(&self, app: &RAyugramApp) -> bool {
        self.message.id > 0
            && self.can_copy(app)
            && !self.chat.direct_messages
            && app.can_publish(&self.chat)
            && app.forum_writable(self.chat.id)
            && app
                .filter_dialogs
                .get(&self.chat.id)
                .and_then(|dialog| dialog.channel_menu)
                .is_none_or(|rights| rights.send_photos)
    }

    fn request(&mut self, app: &mut RAyugramApp) {
        self.media_request = app.next_request_id();
        self.load = Load::Waiting;
        self.dc = None;
        self.playback.reset();
        self.recognition = Default::default();
        let media = self
            .message
            .media
            .as_ref()
            .expect("viewer message has media");
        self.playback.duration_hint = media.duration;
        if self.message.local_deleted {
            app.load_media(self.chat.id, self.message.id, media.id);
        } else {
            if self.detached.is_none() && media.thumbnail_only && media.width > 0 && media.height > 0 {
                app.load_media(self.chat.id, self.message.id, media.id);
            }
            app.send(Command::LoadViewerMedia {
                detached: self.detached.clone(),
                cacheable: self.detached.is_none() && app.allows_copy(self.chat.id,&self.message),
                token: self.media_request,
                chat: self.chat.id,
                message: self.message.id,
                media: media.id,
                progressive: self.progressive,
            });
        }
    }

    fn request_items(&mut self, app: &mut RAyugramApp) {
        if self.detached.is_some() || self.message.local_deleted
            || self.message.web_page.is_some()
            || self.chat.direct_messages
            || self.requested_around == Some(self.message.id)
        {
            return;
        }
        self.requested_around = Some(self.message.id);
        self.item_request = app.next_request_id();
        app.send(Command::LoadViewerItems {
            token: self.item_request,
            chat: self.chat.id,
            around: self.message.id,
            topic: self.topic,
            group: self.group,
        });
    }

    pub(crate) fn receive_items(&mut self, token: u64, result: Result<crate::telegram::media_view::Page, String>) {
        if self.item_request == token
            && let Ok(items) = result
        {
            if self.count!=items.count {self.positions.clear();}
            self.count=items.count;
            self.positions.extend(items.positions);
            for item in items.messages {
                if Group::for_message(&item) == Some(self.group) {
                    self.items.insert(item.id, item);
                }
            }
        }
    }

    pub(crate) fn receive_media(
        &mut self,
        ctx: &egui::Context,
        token: u64,
        result: Result<Loaded, String>,
        can_copy: bool,
    ) {
        if self.media_request != token {
            return;
        }
        self.dc = result
            .as_ref()
            .ok()
            .and_then(|loaded| loaded.dc)
            .filter(|&dc| dc > 0);
        self.load = match result.map(|loaded| loaded.content) {
            Ok(Content::Image(decoded)) => {
                let copy = (decoded.frames.len() == 1).then(|| {
                    egui::ColorImage::from_rgba_unmultiplied(
                        [decoded.width as usize, decoded.height as usize],
                        decoded.frames[0].as_raw(),
                    )
                });
                if let Some(image) = copy.as_ref().filter(|_| can_copy) {
                    self.recognition.read(ctx, image.clone());
                }
                assets::media_content(ctx, decoded, self.chat.id, self.message.id).map_or_else(
                    || Load::Failed("Не удалось отобразить изображение".into()),
                    |frames| Load::Image(frames, copy),
                )
            }
            Ok(Content::Video(video)) => Load::Video(video),
            Ok(Content::File) => Load::File,
            Err(error) => Load::Failed(error),
        };
    }

    fn navigate(&mut self, app: &mut RAyugramApp, target: i32) {
        let Some(item) = self.items.get(&target) else {
            return;
        };
        self.message = item.clone();
        self.rotate = 0;
        self.video_fullscreen = false;
        self.controls = Default::default();
        self.zoom = 0;
        self.pan = Vec2::ZERO;
        self.progressive = true;
        self.request(app);
        if self.items.range(..target).count() < 4
            || self
                .items
                .range((
                    std::ops::Bound::Excluded(target),
                    std::ops::Bound::Unbounded,
                ))
                .count()
                < 4
        {
            self.request_items(app);
        }
    }
}

enum Action {
    Close,
    ShowMessage,
    Profile(i64),
    Navigate(i32),
    Download(bool),
    Forward,
    ShareAt(i32),
    Reveal,
    Delete,
    Overview(crate::telegram::peer_info::Category),
    Cancel,
    Retry,
    EditPhoto,
    Link(super::rich_text::TextLink),
}

pub(crate) fn show(root: &egui::Ui, app: &mut RAyugramApp, frame: &eframe::Frame) {
    if app.ayu.streamer_mode {
        close(app);
        return;
    }
    if app.profile_gallery.is_some() {
        profile::show(root, app, parent_window(frame));
        return;
    }
    let Some(mut viewer) = app.media_viewer.take() else {
        return;
    };
    let owner = parent_window(frame);
    #[cfg(windows)]
    if viewer.pip.is_some() {
        let preview = app.media_content.get(&(viewer.chat.id, viewer.message.id));
        let previous = app.settings.media_pip_placement;
        let outcome = pip::show(
            root.ctx(),
            &mut viewer,
            owner,
            preview,
            &mut app.settings.media_pip_placement,
        );
        if previous != app.settings.media_pip_placement {
            app.settings_save_after =
                Some(std::time::Instant::now() + std::time::Duration::from_millis(500));
        }
        save_playback_preferences(app, &viewer);
        app.media_viewer = Some(viewer);
        if matches!(outcome, pip::Outcome::Close) {
            close(app);
        }
        return;
    }
    let id = egui::Id::unique("media-viewer");
    let mut action = None;
    let mut edited = editor::Outcome::Keep;
    let allow_edit = viewer.can_edit(app);
    #[cfg(windows)]
    let separate = viewer.editor.is_none() && owner != 0;
    #[cfg(not(windows))]
    let separate = false;
    if separate {
        #[cfg(windows)]
        {
            let builder = viewer.window.builder(root.ctx(), owner);
            root.ctx().show_viewport_immediate(
                egui::ViewportId::from_hash_of("media-viewer-window"),
                builder,
                |ui, class| {
                    if ui.input(|input| input.viewport().close_requested()) {
                        action = Some(Action::Close);
                        return;
                    }
                    let native = class != egui::ViewportClass::EmbeddedWindow;
                    let owner = if native {
                        viewer.window.handle(ui)
                    } else {
                        owner
                    };
                    let rect = ui.ctx().content_rect();
                    let backdrop = ui.interact(rect, id, Sense::click());
                    draw(ui, app, &mut viewer, owner, rect, &backdrop, &mut action);
                    share_layer(ui,app,&mut viewer);
                    if native && !viewer.video_fullscreen {
                        let closed = visibility::paint(ui, viewer.controls.opacity(), |ui| {
                            viewer.window.chrome(ui, rect)
                        });
                        if closed {
                            action = Some(Action::Close);
                        }
                    }
                },
            );
            if viewer.pip.is_some() && viewer.playback.reparent(owner).is_err() {
                action = Some(Action::Close);
            }
            if viewer.window.preferences != app.settings.media_view_window {
                app.settings.media_view_window = viewer.window.preferences;
                app.settings_save_after =
                    Some(std::time::Instant::now() + std::time::Duration::from_millis(500));
            }
        }
    } else {
        let bounds = root.ctx().content_rect();
        egui::Modal::new(id)
            .area(
                egui::Modal::default_area(id)
                    .fixed_pos(bounds.min)
                    .constrain_to(bounds),
            )
            .backdrop_color(Color32::TRANSPARENT)
            .frame(egui::Frame::NONE)
            .show(root.ctx(), |ui| {
                let (rect, backdrop) = ui.allocate_exact_size(bounds.size(), Sense::click());
                if let Some(editor) = viewer.editor.as_mut() {
                    edited = editor.show(
                        ui,
                        rect,
                        &mut app.emoji_panel.media,
                        allow_edit
                            && app.worker.is_some()
                            && !app.sending.contains(&viewer.chat.id),
                    );
                } else {
                    draw(ui, app, &mut viewer, owner, rect, &backdrop, &mut action);
                    share_layer(ui,app,&mut viewer);
                    if !viewer.video_fullscreen && visibility::paint(ui, viewer.controls.opacity(), |ui| {
                        icon_button(
                            ui,
                            "media-close",
                            rect.right_top() + vec2(-22., 16.),
                            resource!("mediaview/title_viewer_button_close"),
                            "Закрыть",
                        ).clicked()
                    }) {
                        action = Some(Action::Close);
                    }
                }
            });
    }
    if viewer.editor.is_some() {
        for command in std::mem::take(&mut app.emoji_panel.media.commands) {
            app.send(command);
        }
        match edited {
            editor::Outcome::Keep => {}
            editor::Outcome::Cancel => action = Some(Action::Close),
            editor::Outcome::Send {
                image,
                caption,
                as_file,
                reply,
            } => {
                let topic = viewer
                    .message
                    .forum_topic_id
                    .filter(|_| viewer.chat.forum || viewer.chat.community)
                    .or(viewer.topic);
                if allow_edit
                    && app.send_edited_photo(
                        viewer.chat.id,
                        reply.then_some(viewer.message.id),
                        topic,
                        image,
                        caption,
                        as_file,
                    )
                {
                    action = Some(Action::Close);
                }
            }
        }
    }
    if action.is_none()
        && viewer.playback.failed()
        && matches!(&viewer.load, Load::Video(source) if source.is_stream())
    {
        viewer.progressive = false;
        viewer.request(app);
    }
    save_playback_preferences(app, &viewer);
    app.media_viewer = Some(viewer);
    let Some(action) = action else { return };
    let viewer = app.media_viewer.as_ref().unwrap();
    let chat = viewer.chat.id;
    let message = viewer.message.id;
    let topic = viewer
        .message
        .forum_topic_id
        .filter(|_| viewer.chat.forum || viewer.chat.community);
    let media = viewer.message.media.as_ref().unwrap().id;
    match action {
        Action::Close => close(app),
        Action::ShowMessage => {
            close(app);
            app.peer_info = Default::default();
            if let Some(topic) = topic {
                app.open_forum_message(chat, topic, message);
            } else {
                app.open_saved_original(chat, message);
            }
        }
        Action::Profile(peer) => {
            close(app);
            app.open_peer_link(PeerTarget::Id(peer), Destination::Profile);
        }
        Action::Download(ask) if viewer.can_copy(app) => app.download_from(chat,message,media,ask,viewer.detached.clone()),
        Action::Download(_)=>{},
        Action::Link(link) => {
            if matches!(&link, super::rich_text::TextLink::Peer(..) | super::rich_text::TextLink::AyuSettings(_) | super::rich_text::TextLink::Protocol(_)) {
                close(app);
            }
            link.open(app);
        }
        Action::Cancel => {
            if let Some(row) = chats::files::row(app,chat,&viewer.message).filter(|r|r.active()) {row.cancel();}
        }
        Action::Reveal => {
            let source=viewer.message.clone();
            chats::files::open(app,chat,&source,true);
        }
        Action::ShareAt(seconds) => {
            let (peer,item)=(viewer.chat.clone(),viewer.message.clone());
            if super::forwarding::share_video(app,&peer,&item,seconds)
                && let Some(viewer)=app.media_viewer.as_mut(){
                viewer.playback.pause();
                viewer.sharing=true;
                root.ctx().request_repaint();
            }
        }
        Action::Delete => {
            if viewer.detached.is_none() && app.can_delete_message(&viewer.chat,&viewer.message){
                let source=viewer.message.clone();
                close(app);
                chats::deletion::open_viewer(app,chat,source);
            }
        }
        Action::Overview(kind) => {
            let peer=viewer.chat.clone();
            close(app);
            super::peer_info::show_overview(app,peer,kind);
        }
        Action::Forward => {
            let source=viewer.message.clone();
            super::forwarding::from_message(app,chat,&source);
            close(app);
            app.peer_info = Default::default();
        }
        Action::Navigate(id) => {
            let mut viewer = app.media_viewer.take().unwrap();
            viewer.navigate(app, id);
            app.media_viewer = Some(viewer);
        }
        Action::Retry => {
            let mut viewer = app.media_viewer.take().unwrap();
            viewer.request(app);
            app.media_viewer = Some(viewer);
        }
        Action::EditPhoto => {
            let name = if viewer.chat.broadcast {
                &viewer.chat.title
            } else {
                viewer.message.sender.as_ref().unwrap_or(&viewer.chat.title)
            }
            .clone();
            if let Some(viewer) = app.media_viewer.as_mut()
                && let Load::Image(_, Some(image)) = &viewer.load
            {
                viewer.editor = Some(editor::Editor::new(root.ctx(), image, name));
            }
        }
    }
}

fn save_playback_preferences(app: &mut RAyugramApp, view: &Viewer) {
    let prefs = view.playback.preferences();
    if prefs != app.settings.media_playback {
        app.settings.media_playback = prefs;
        app.settings_save_after =
            Some(std::time::Instant::now() + std::time::Duration::from_millis(500));
    }
}

pub(crate) fn parent_window(_frame: &eframe::Frame) -> isize {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = _frame.window_handle()
            && let RawWindowHandle::Win32(window) = handle.as_raw()
        {
            return window.hwnd.get();
        }
    }
    0
}

fn share_layer(ui:&egui::Ui,app:&mut RAyugramApp,viewer:&mut Viewer){
    if !viewer.sharing{return;}
    super::forwarding::show(ui,app);
    if !app.forwarding.selecting(){
        viewer.sharing=false;
        ui.ctx().request_repaint();
    }
}

fn draw(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    view: &mut Viewer,
    owner: isize,
    rect: Rect,
    backdrop: &egui::Response,
    action: &mut Option<Action>,
) {
    let hold = view.sharing || view.playback.settings_open()
        || menu::is_open(ui, view) || view.recognition.active();
    view.controls.update(ui, hold);
    let alpha = view.controls.opacity();
    let background = if view.video_fullscreen { "mediaviewVideoBg" } else { "mediaviewBg" };
    ui.painter().rect_filled(rect, 0., color(background));
    let media = view.message.media.as_ref().unwrap();
    let key = (view.chat.id, view.message.id);
    let mut previous = view
        .items
        .range(..view.message.id)
        .rev()
        .find(|(_, message)| navigable(app, message)).map(|(&id,_)|id);
    let mut next = view
        .items
        .range((
            std::ops::Bound::Excluded(view.message.id),
            std::ops::Bound::Unbounded,
        ))
        .find(|(_, message)| navigable(app, message)).map(|(&id,_)|id);
    if view.message.local_deleted {
        previous = None;
        next = None;
    }
    let preview = app.media_content.get(&key);
    let image = match &view.load {
        Load::Image(content, _) => Some(content),
        _ => preview,
    };
    let is_video = matches!(view.load, Load::Video(_));
    let is_audio = media.kind == crate::model::MediaKind::Audio;
    let animated =
        is_video || matches!(&view.load, Load::Image(content, _) if content.frames.len() > 1);
    let group = view.message.grouped_id.filter(|id| {
        view.items
            .values()
            .filter(|item| item.grouped_id == Some(*id))
            .count()
            > 1
    });
    let transport = if animated {
        playback::CONTROLS_HEIGHT
    } else {
        0.
    };
    let album_bottom = rect.bottom() - 51_f32.max(transport + 11.);
    let caption_bottom = if group.is_some() {
        album_bottom - 77.
    } else if animated {
        rect.bottom() - transport - 17.
    } else {
        rect.bottom() - 45.
    };
    let caption = (!view.video_fullscreen)
        .then(|| caption_layout(ui, view, rect, caption_bottom))
        .flatten();
    let size = view
        .playback
        .video_dimensions()
        .filter(|_| is_video)
        .or_else(|| image.map(|content| vec2(content.width as f32, content.height as f32)))
        .unwrap_or_else(|| vec2(media.width.max(1) as f32, media.height.max(1) as f32));
    let still = matches!(&view.load, Load::Image(content, _) if content.frames.len() == 1);
    if still && !view.sharing {
        let delta = ui.input(|input| {
            let wheel = if input.modifiers.ctrl {
                input
                    .events
                    .iter()
                    .filter_map(|event| match event {
                        egui::Event::MouseWheel { delta, .. } => Some(delta.y),
                        _ => None,
                    })
                    .sum::<f32>()
            } else {
                0.
            };
            if wheel > 0.
                || input.key_pressed(egui::Key::Plus)
                || input.key_pressed(egui::Key::Equals)
            {
                1
            } else if wheel < 0. || input.key_pressed(egui::Key::Minus) {
                -1
            } else {
                0
            }
        });
        view.zoom = (view.zoom + delta).clamp(-3, 6);
        if view.zoom <= 0 {
            view.pan = Vec2::ZERO;
        }
    }
    let rotated = if view.rotate % 2 == 0 {
        size
    } else {
        vec2(size.y, size.x)
    };
    let mut bottom = if group.is_some() && !view.video_fullscreen {
        rect.bottom() - album_bottom + 77.
    } else if animated && !view.video_fullscreen {
        transport + 12.
    } else {
        0.
    };
    if is_video && let Some((_, bounds)) = &caption {
        bottom = bottom.max(rect.bottom() - bounds.top() + 6.);
    }
    let available = picture_area(rect, rotated, bottom, view.video_fullscreen);
    let scale = (available.width().max(1.) / rotated.x).min(available.height().max(1.) / rotated.y);
    let scale = if view.video_fullscreen {
        scale
    } else {
        scale.min(1.)
    };
    let zoom = 1.25f32.powi(view.zoom);
    let display = Rect::from_center_size(available.center() + view.pan, rotated * scale * zoom);
    let picture = ui.interact(
        display.intersect(rect),
        ui.scope_id().with("viewer-media"),
        Sense::click_and_drag(),
    );
    if picture.dragged() && view.zoom > 0 && !view.recognition.active() {
        let travel = ((display.size() - available.size()) / 2.).max(Vec2::ZERO);
        view.pan = (view.pan + picture.drag_delta()).clamp(-travel, travel);
    }
    #[cfg(windows)]
    view.playback.freeze(ui,view.sharing);
    let texture = if is_audio || matches!(view.load, Load::File) {
        None
    } else if let Some(texture) = view.playback.rotated_texture() {
        Some(texture)
    } else {
        image.map(|content| {
            let (texture, delay) = if matches!(view.load, Load::Image(_, _)) && animated {
                view.playback.image_frame(content)
            } else {
                content.frame(false)
            };
            if let Some(delay) = delay {
                ui.ctx().request_repaint_after(delay);
            }
            texture.id()
        })
    };
    if let Some(texture) = texture {
        let image_rect = Rect::from_center_size(display.center(), size * scale * zoom);
        paint_picture(ui, available, image_rect, texture, view.rotate);
    }
    let can_save = !view.message.local_deleted && app.allows_copy(view.chat.id, &view.message);
    if can_save && still {
        view.recognition
            .draw(ui, &picture, display, size * scale * zoom, view.rotate);
    }
    if matches!(view.load, Load::File) || is_video && is_audio {
        paint_file(ui, app, key, media, available.center(), can_save, action);
    } else if let Load::Failed(error) = &view.load {
        centered_status(
            ui,
            available,
            error,
            Some(("Повторить", Action::Retry)),
            action,
        );
    } else if view.message.local_deleted && app.failed_media.contains(&key) {
        centered_status(
            ui,
            available,
            "Не удалось загрузить сохранённое вложение",
            Some(("Повторить", Action::Retry)),
            action,
        );
    } else if matches!(view.load, Load::Waiting)
        && image.is_none_or(|_| !view.message.local_deleted)
    {
        egui::Spinner::new().color(Color32::WHITE).paint_at(
            ui,
            Rect::from_center_size(available.center(), Vec2::splat(36.)),
        );
    }
    if let Some(album) = group.filter(|_| !view.video_fullscreen) {
        visibility::paint(ui, alpha, |ui| album_strip(ui, app, view, album, rect, album_bottom, action));
    }
    saved::Notice::show(ui,rect,&mut view.notice);
    let (more_popup, menu_open) = visibility::paint(ui, alpha, |ui| {
        menu::draw(ui, app, view, rect, &picture, can_save, action)
    });
    view.playback.finish_copy(ui,can_save,rect);
    let mut popup_open=view.sharing||menu_open||view.playback.settings_open();
    let command=(!popup_open).then(||super::shortcuts::viewer_action(ui, &app.settings.shortcuts, is_video && !is_audio, animated)).flatten();
    if animated {
        view.playback.gestures(ui,&picture,is_video&&!is_audio,popup_open||command.is_some(),&mut view.video_fullscreen);
    }
    if let Some(command)=command {
        use super::shortcuts::{MediaKey, ViewerAction};
        match command {
            ViewerAction::Fullscreen=>view.video_fullscreen=!view.video_fullscreen,
            ViewerAction::Playback(MediaKey::Previous|MediaKey::Next)=>{
                if let Some(id)=if command==ViewerAction::Playback(MediaKey::Previous){previous}else{next}{
                    *action=Some(Action::Navigate(id));
                }
            }
            ViewerAction::Playback(key)=>view.playback.shortcut(key),
        }
        ui.ctx().request_repaint();
    }
    if !view.video_fullscreen {
        visibility::paint(ui, alpha, |ui| metadata(ui, app, view, rect, action));
    }
    if animated {
        let video = match &view.load {
            Load::Video(file) => Some(file),
            _ => None,
        };
        let player_rect = if is_audio {
            Rect::from_min_size(display.min, Vec2::ZERO)
        } else {
            display.intersect(available)
        };
        let bitmap_duration = match &view.load {
            Load::Image(content, _) => Some(content.duration),
            _ => None,
        };
        let transport_alpha = view.controls.transport(view.video_fullscreen);
        let enter_pip = visibility::paint(ui, transport_alpha, |ui| {
            view.playback.show(
                ui,
                owner,
                video,
                bitmap_duration,
                player_rect,
                rect,
                view.group == Group::Gif,
                !is_audio,
                if view.sharing{Some(rect)}else{more_popup},
                &mut view.video_fullscreen,
                alpha > 0.,
            )
        });
        if view.sharing {
            *action=None;
            return;
        }
        popup_open |= view.playback.settings_open();
        #[cfg(windows)]
        if enter_pip {
            view.video_fullscreen = false;
            let aspect = view.playback.video_aspect().unwrap_or(size.x / size.y);
            view.pip = Some(pip::Pip::new(if view.rotate % 2 == 0 {
                aspect
            } else {
                aspect.recip()
            }));
            ui.ctx().request_repaint();
        }
        #[cfg(not(windows))]
        let _ = enter_pip;
    }
    if alpha == 0. && !popup_open && ui.ui_contains_pointer() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::None);
    }
    let escape = !popup_open && ui.input(|input| input.key_pressed(egui::Key::Escape));
    if view.video_fullscreen {
        if menu_open || view.playback.settings_open() {
            menu::shield(ui, rect);
        }
        if escape {
            view.video_fullscreen = false;
        }
        return;
    }
    if escape || !popup_open && backdrop.clicked() {
        *action = Some(Action::Close);
    }
    #[cfg(windows)]
    if view.playback.rotation_failed(ui, rect) {
        view.rotate = 0;
    }
    let opacity = ui.opacity();
    ui.multiply_opacity(alpha);
    let rotate_available = !is_audio && (still || animated);
    if rotate_available
        && icon_button(
            ui,
            "media-rotate",
            rect.right_bottom() - vec2(69., 27.),
            resource!("mediaview/rotate"),
            "Повернуть",
        )
        .clicked() && !popup_open
    {
        let turns = (view.rotate + 3) % 4;
        #[cfg(windows)]
        let accepted = match &view.load {
            Load::Video(file) => view.playback.rotate_video(ui, file, turns),
            _ => true,
        };
        #[cfg(not(windows))]
        let accepted = !is_video;
        if accepted {
            view.rotate = turns;
        }
        ui.ctx().request_repaint();
    }
    let save_x = if rotate_available { 115. } else { 69. };
    let draw_photo = still && view.can_edit(app);
    let draw_x = save_x + if can_save { 48. } else { 0. };
    if draw_photo
        && icon_button(
            ui,
            "media-draw",
            rect.right_bottom() - vec2(draw_x, 27.),
            resource!("mediaview/draw"),
            "Рисовать",
        )
        .clicked() && !popup_open
    {
        *action = Some(Action::EditPhoto);
    }
    if can_save
        && still
        && view.recognition.ready()
        && icon_button(
            ui,
            "media-recognize",
            rect.right_bottom() - vec2(draw_x + if draw_photo { 48. } else { 0. }, 24.),
            resource!("mediaview/recognize"),
            "Распознать текст",
        )
        .clicked() && !popup_open
    {
        view.recognition.toggle();
    }
    if can_save
        && icon_button(
            ui,
            "media-save",
            rect.right_bottom() - vec2(save_x, 27.),
            resource!("mediaview/download"),
            "Скачать",
        )
        .clicked() && !popup_open
    {
        *action = Some(Action::Download(false));
    }
    for (item, direction, center, key) in [
        (
            previous,
            egui::Key::ArrowLeft,
            rect.left_center() + vec2(44., 0.),
            "media-prev",
        ),
        (
            next,
            egui::Key::ArrowRight,
            rect.right_center() - vec2(44., 0.),
            "media-next",
        ),
    ] {
        if let Some(id) = item && !popup_open
            && (icon_button(
                ui,
                key,
                center,
                resource!("mediaview/next"),
                if direction == egui::Key::ArrowLeft {
                    "Предыдущий"
                } else {
                    "Следующий"
                },
            )
            .clicked()
                || ui.input(|input| input.key_pressed(direction)))
        {
            *action = Some(Action::Navigate(id));
        }
    }
    if let Some((galley, bounds)) = caption {
        show_caption(ui, app, view, galley, bounds, action);
    }
    ui.set_opacity(opacity);
    if menu_open || view.playback.settings_open() {
        menu::shield(ui, rect);
    }
}

fn paint_picture(ui: &egui::Ui, clip: Rect, image: Rect, texture: egui::TextureId, turns: u8) {
    let mut mesh = egui::Mesh::with_texture(texture);
    mesh.add_rect_with_uv(
        image,
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        Color32::WHITE,
    );
    mesh.rotate(
        egui::emath::Rot2::from_angle(f32::from(turns) * std::f32::consts::FRAC_PI_2),
        image.center(),
    );
    ui.painter_at(clip).add(egui::Shape::mesh(mesh));
}

fn picture_area(rect: Rect, size: Vec2, bottom: f32, fullscreen: bool) -> Rect {
    if fullscreen || bottom == 0. {
        return rect;
    }
    let top = (rect.height() - size.y - bottom).clamp(11., bottom);
    Rect::from_min_max(
        rect.min + vec2(0., top),
        pos2(
            rect.right(),
            (rect.bottom() - bottom).max(rect.top() + top + 1.),
        ),
    )
}

fn navigable(app: &RAyugramApp, message: &Message) -> bool {
    openable(app, message) && !message.media.as_ref().is_some_and(|media| media.spoiler)
}

fn icon_button(
    ui: &egui::Ui,
    name: &'static str,
    center: Pos2,
    mask: [&[u8]; 3],
    hint: &str,
) -> egui::Response {
    let rect = Rect::from_center_size(center, vec2(40., 34.));
    let id = ui.scope_id().with(name);
    let response = ui.interact(rect, id, Sense::click());
    let response = if ui.opacity() > 0. {
        response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(hint)
    } else {
        response
    };
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, 8., color("mediaviewControlBg"));
    }
    let texture = assets::load_adaptive_mask(ui.ctx(), name, mask);
    let size = texture.size_vec2() / ui.ctx().pixels_per_point().ceil().clamp(1., 3.);
    let icon = Rect::from_center_size(center, size.min(Vec2::splat(32.)));
    let uv = if name == "media-prev" {
        Rect {
            min: pos2(1., 0.),
            max: pos2(0., 1.),
        }
    } else {
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.))
    };
    ui.painter()
        .image(texture.id(), icon, uv, color("mediaviewControlFg"));
    response
}

fn centered_status(
    ui: &mut egui::Ui,
    rect: Rect,
    text: &str,
    button: Option<(&str, Action)>,
    action: &mut Option<Action>,
) {
    let label = ui.painter().layout(
        text.to_owned(),
        FontId::proportional(13.),
        Color32::WHITE,
        rect.width().min(320.),
    );
    let anchor = rect.center() - vec2(label.size().x / 2., label.size().y / 2. + 12.);
    ui.painter().galley(anchor, label, Color32::WHITE);
    if let Some((label, selected)) = button
        && ui
            .put(
                Rect::from_center_size(rect.center() + vec2(0., 24.), vec2(124., 28.)),
                egui::Button::new(label),
            )
            .clicked()
    {
        *action = Some(selected);
    }
}

pub(super) fn document_preview(name: &str, mime: &str) -> (String, usize) {
    // Layout::DocumentGenericPreview uses the lowercased file name or its first UTF-16 unit.
    let name = name.to_lowercase();
    let extension = name.rsplit_once('.').map_or(name.as_str(), |(_, ext)| ext);
    let index = match extension {
        "doc" | "docx" | "txt" | "psd" if name.contains('.') => 0,
        _ if mime.starts_with("text/") => 0,
        "xls" | "xlsx" | "csv" if name.contains('.') => 1,
        "pdf" | "ppt" | "pptx" | "key" if name.contains('.') => 2,
        "zip" | "rar" | "ai" | "mp3" | "mov" | "avi" if name.contains('.') => 3,
        _ => usize::from(
            extension
                .encode_utf16()
                .next()
                .or_else(|| name.encode_utf16().next())
                .or_else(|| mime.encode_utf16().next())
                .unwrap_or(48)
                % 4,
        ),
    };
    (
        if extension.is_empty() {
            name
        } else {
            extension.to_owned()
        },
        index,
    )
}

#[test]
fn file_preview_uses_the_extension_and_upstream_palette_index() {
    assert_eq!(
        document_preview("Backup.APK", "application/vnd.android.package-archive"),
        ("apk".into(), 1)
    );
    assert_eq!(
        document_preview("MaestroAutoProxy.plugin", "application/octet-stream"),
        ("plugin".into(), 0)
    );
    assert_eq!(
        document_preview("Report.PDF", "application/pdf"),
        ("pdf".into(), 2)
    );
}

fn paint_file(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    key: (i64, i32),
    media: &MediaPreview,
    center: Pos2,
    can_save: bool,
    action: &mut Option<Action>,
) {
    let rect = Rect::from_center_size(center, vec2(340., 116.));
    ui.painter().rect_filled(rect, 8., color("mediaviewFileBg"));
    let tile = Rect::from_min_size(rect.min + Vec2::splat(18.), Vec2::splat(80.));
    let name = media.file_name.as_deref().unwrap_or("Файл");
    let (extension, index) = document_preview(name, media.mime_type.as_deref().unwrap_or_default());
    if let Some(content) = app.media_content.get(&key) {
        chats::paint_rounded_texture(
            ui.painter(),
            content.frame(false).0,
            tile,
            egui::CornerRadius::same(3),
        );
    } else {
        ui.painter().rect_filled(
            tile,
            3.,
            color(["msgFile1Bg", "msgFile2Bg", "msgFile3Bg", "msgFile4Bg"][index]),
        );
        let corner = assets::load_adaptive_mask(
            ui.ctx(),
            "media-file-corner",
            resource!("mediaview/file_corner"),
        );
        assets::paint_icon(
            ui.painter(),
            &corner,
            Rect::from_min_max(
                tile.right_top() - vec2(20., 0.),
                tile.right_top() + vec2(0., 20.),
            ),
            color(
                [
                    "mediaviewFileBlueCornerFg",
                    "mediaviewFileGreenCornerFg",
                    "mediaviewFileRedCornerFg",
                    "mediaviewFileYellowCornerFg",
                ][index],
            ),
        );
        let font = semibold(18.);
        let text = chats::ellipsize(ui, &extension, font.clone(), 60.);
        ui.painter().text(
            tile.center() + vec2(0., 5.),
            Align2::CENTER_CENTER,
            text,
            font,
            color("mediaviewFileExtFg"),
        );
    }
    let left = tile.right() + 18.;
    let font = semibold(14.);
    ui.painter().text(
        pos2(left, tile.top() + 4.),
        Align2::LEFT_TOP,
        chats::ellipsize(ui, name, font.clone(), rect.right() - left - 18.),
        font,
        color("mediaviewFileNameFg"),
    );
    if let Some(size) = media.file_size {
        ui.painter().text(
            pos2(left, tile.top() + 29.),
            Align2::LEFT_TOP,
            crate::media::presentation::format_file_size(size),
            FontId::proportional(13.),
            color("mediaviewFileSizeFg"),
        );
    }
    if can_save {
        let label = if app.pending_message_actions.contains(&key) {
            "Скачиваем…"
        } else {
            "Скачать"
        };
        if text_link(
            ui,
            ("media-file-download", key),
            pos2(left, tile.top() + 57.),
            label,
            color("mediaviewTextLinkFg"),
            label == "Скачать",
        )
        .clicked()
        {
            *action = Some(Action::Download(false));
        }
    }
}

fn sender<'a>(
    app: &'a RAyugramApp,
    chat: &'a Chat,
    message: &'a Message,
) -> (Option<i64>, Option<&'a str>) {
    let (id, name) = if let Some(forward) = &message.forwarded_from {
        (forward.peer_id, forward.name.as_deref())
    } else if chat.broadcast {
        (Some(chat.id), Some(chat.title.as_str()))
    } else {
        (
            message
                .sender_id
                .or_else(|| message.outgoing.then_some(app.account.id)),
            message.sender.as_deref(),
        )
    };
    let name = id
        .and_then(|id| {
            if id == app.account.id {
                Some(app.account.name.as_str())
            } else {
                app.saved_authors
                    .get(&id)
                    .map(|a| a.name.as_str())
                    .or_else(|| {
                        app.chats
                            .iter()
                            .chain(&app.archived_chats)
                            .find(|chat| chat.id == id)
                            .map(|chat| chat.title.as_str())
                    })
            }
        })
        .or(name);
    (id, name)
}

fn metadata(
    ui: &egui::Ui,
    app: &RAyugramApp,
    view: &Viewer,
    rect: Rect,
    action: &mut Option<Action>,
) {
    let mut cursor = rect.left_bottom() + vec2(14., -26.);
    let (id, name) = sender(app, &view.chat, &view.message);
    let ink = color("mediaviewControlFg");
    let media = view.message.media.as_ref().unwrap();
    let photo=media.kind==crate::model::MediaKind::Photo;
    let name_for_header=media.file_name.as_deref().filter(|s|!s.is_empty());
    let index = view.positions.get(&view.message.id).copied()
        .filter(|&n|view.count>1 && n>0 && n<=view.count);
    let header = match (photo,index) {
        (true,Some(n))=>format!("Фотография {n} из {}",view.count),
        (false,Some(n))=>format!("{} {n} из {}",name_for_header.unwrap_or("Файл"),view.count),
        (true,None)=>"Фотография".to_owned(),
        (false,None)=>name_for_header.unwrap_or_else(||media.kind.label()).to_owned(),
    };
    let title = chats::ellipsize(ui, &header, semibold(13.), rect.width() / 3.);
    ui.painter().text(
        rect.left_bottom() + vec2(14., -47.),
        Align2::LEFT_TOP,
        title,
        semibold(13.),
        ink,
    );
    if let Some(name) = name {
        let label = chats::ellipsize(ui, name, FontId::proportional(13.), rect.width() / 3.);
        let response = text_link(ui, "viewer-from", cursor, &label, ink, id.is_some());
        if let Some(id) = id
            && response.clicked()
        {
            *action = Some(Action::Profile(id));
        }
        cursor.x = response.rect.right() + 5.;
        let dot = text_link(ui, "viewer-separator", cursor, "•", ink, false);
        cursor.x = dot.rect.right() + 5.;
    }
    if let Some(time) = crate::telegram::clock::local_time(view.message.timestamp) {
        let now = Local::now();
        let day = match now
            .date_naive()
            .signed_duration_since(time.date_naive())
            .num_days()
        {
            0 => "сегодня".to_owned(),
            1 => "вчера".to_owned(),
            _ => time.format("%d.%m.%Y").to_string(),
        };
        let mut label = format!("{day} в {}", time.format("%-H:%M"));
        if let Some(dc) = view.dc {
            label.push_str(&format!(", DC{dc}"));
        }
        let label = chats::ellipsize(
            ui,
            &label,
            FontId::proportional(13.),
            (rect.right() - cursor.x - 145.).max(0.),
        );
        if text_link(ui, "viewer-date", cursor, &label, ink, view.detached.is_none()).clicked() && view.detached.is_none() {
            *action = Some(Action::ShowMessage);
        }
    }
}

fn text_link(
    ui: &egui::Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    pos: Pos2,
    label: &str,
    ink: Color32,
    enabled: bool,
) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.into(), FontId::proportional(13.), ink);
    let rect = Rect::from_min_size(pos, galley.size());
    let response = ui.interact(
        rect,
        ui.scope_id().with(id),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    ui.painter().galley(pos, galley, ink);
    if enabled && response.hovered() {
        ui.painter()
            .hline(rect.x_range(), rect.bottom(), egui::Stroke::new(1., ink));
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

fn caption_layout(
    ui: &egui::Ui,
    view: &Viewer,
    rect: Rect,
    bottom: f32,
) -> Option<(Arc<egui::Galley>, Rect)> {
    use super::rich_text::{self, TextColors};
    let text = &view.message.formatted;
    if text.text.is_empty() {
        return None;
    }
    let id = ui.scope_id().with(("viewer-caption", view.chat.id, view.message.id, view.media_request));
    let reveal = ui.data(|data| data.get_temp::<bool>(id).unwrap_or(false));
    let ink = color("mediaviewCaptionFg");
    let colors = TextColors {
        link: color("mediaviewTextLinkFg"),
        spoiler: ink,
        ..TextColors::from_text(ink)
    };
    let galley = rich_text::galley_with_colors(ui, text, &colors, rect.width() * 0.55, reveal, 13.);
    let height = galley.size().y.min(rect.height() / 4.);
    let bounds = Rect::from_center_size(
        pos2(rect.center().x, bottom - height / 2.),
        vec2(galley.size().x, height),
    )
    .expand2(vec2(11., 6.));
    Some((galley, bounds))
}

fn show_caption(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    view: &Viewer,
    galley: Arc<egui::Galley>,
    bounds: Rect,
    action: &mut Option<Action>,
) {
    let text = &view.message.formatted;
    let id = ui.scope_id().with(("viewer-caption", view.chat.id, view.message.id, view.media_request));
    let mut reveal = ui.data(|data| data.get_temp::<bool>(id).unwrap_or(false));
    ui.painter()
        .rect_filled(bounds, 6., color("mediaviewCaptionBg"));
    let inner = bounds.shrink2(vec2(11., 6.));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.shrink_clip_rect(inner);
    let selectable = app.allows_copy(view.chat.id, &view.message);
    egui::ScrollArea::vertical()
        .id_salt(id)
        .max_height(inner.height())
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            if let Some(link) =
                super::rich_text::show(ui, id, text, galley, &mut reveal, selectable)
            {
                *action = Some(Action::Link(link));
            }
        });
}

fn album_strip(
    ui: &egui::Ui,
    app: &RAyugramApp,
    view: &Viewer,
    album: i64,
    rect: Rect,
    bottom: f32,
    action: &mut Option<Action>,
) {
    let photos = view
        .items
        .values()
        .filter(|item| item.grouped_id == Some(album) && navigable(app, item))
        .collect::<Vec<_>>();
    let side = ((rect.width() - 28.) / photos.len().max(1) as f32 - 3.).clamp(16., 56.);
    let mut x = rect.center().x - (side + 3.) * photos.len() as f32 / 2.;
    for item in photos {
        let tile = Rect::from_min_size(pos2(x, bottom - 66.), vec2(side, 66.));
        let response = ui.interact(
            tile,
            ui.scope_id().with(("viewer-album", item.id)),
            Sense::click(),
        );
        if let Some(content) = app.media_content.get(&(view.chat.id, item.id)) {
            chats::paint_rounded_texture(
                ui.painter(),
                content.frame(false).0,
                tile,
                egui::CornerRadius::same(3),
            );
        }
        if item.id == view.message.id {
            ui.painter().rect_stroke(
                tile,
                3.,
                egui::Stroke::new(2., Color32::WHITE),
                egui::StrokeKind::Inside,
            );
        }
        if response.clicked() {
            *action = Some(Action::Navigate(item.id));
        }
        x += side + 3.;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_keeps_original_pixels_when_it_fits_above_transport() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1920., 1080.));
        let video = vec2(1280., 960.);
        let area = picture_area(screen, video, 84., false);
        let frame = Rect::from_center_size(area.center(), video);
        assert_eq!(frame, Rect::from_min_size(pos2(320., 36.), video));
        assert_eq!(picture_area(screen, video, 84., true), screen);
    }
}

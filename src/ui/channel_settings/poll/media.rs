//! CreatePollBox attachment slots. The owning form, never the active chat,
//! receives selections and async file results.
use super::{Key, Panel, PollAttachment as Media, RAyugramApp, appearance, assets, color};
use crate::{
    telegram::attachments::{self, Item, Kind},
    ui::{calls::join, chats, media_view::editor, settings_store::business::picker as geo},
};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Vec2, vec2};
use std::sync::{Arc, mpsc};

mod link;
mod preview;

enum Dialog {
    Link(link::Field),
    Map(Box<geo::Picker>),
    Edit(Box<editor::Editor>),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Choice {
    Photo,
    File,
    Location,
    Sticker,
    Link,
    Remove,
    Replace,
    Draw,
    Open,
}

fn choices(answer: bool, existing: bool) -> Vec<Choice> {
    use Choice::*;
    let mut entries = if answer {
        vec![Photo, Location, Sticker, Link]
    } else {
        vec![Photo, File, Location, Link]
    };
    if existing {
        entries.push(Remove);
    }
    entries
}

impl Choice {
    fn label(self) -> &'static str {
        match self {
            Self::Photo => "Фото или видео",
            Self::File => "Файл",
            Self::Location => "Геопозиция",
            Self::Sticker => "Стикер",
            Self::Link => "Ссылка",
            Self::Remove => "Удалить",
            Self::Replace => "Заменить вложение",
            Self::Draw => "Рисовать",
            Self::Open => "Открыть ссылку",
        }
    }

    fn icon(self, ui: &egui::Ui) -> egui::TextureHandle {
        macro_rules! mask {
            ($name:literal) => {
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                    $name,
                    "@2x.png"
                )) as &'static [u8]
            };
        }
        appearance::source_texture(
            ui,
            match self {
                Self::Photo => mask!("menu/image"),
                Self::File => mask!("menu/file"),
                Self::Location | Self::Open => mask!("menu/payment_address"),
                Self::Sticker => mask!("menu/stickers"),
                Self::Link => mask!("menu/link"),
                Self::Remove => mask!("menu/delete"),
                Self::Replace => mask!("chat/input_replace"),
                Self::Draw => mask!("mediaview/draw"),
            },
        )
    }
}

#[derive(Default)]
struct Navigation {
    selected: Option<usize>,
}

impl Navigation {
    fn rows(&mut self, ui: &mut egui::Ui, entries: &[Choice], danger: bool) -> Option<Choice> {
        let len = entries.len();
        let key = |k| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
        for (k, delta) in [(egui::Key::ArrowDown, 1), (egui::Key::ArrowUp, len - 1)] {
            if key(k) {
                self.selected = Some(
                    self.selected
                        .map_or(if k == egui::Key::ArrowUp { len - 1 } else { 0 }, |i| {
                            (i + delta) % len
                        }),
                );
            }
        }
        let mut chosen = key(egui::Key::Enter)
            .then_some(self.selected)
            .flatten()
            .and_then(|i| entries.get(i).copied());
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        for (i, &choice) in entries.iter().enumerate() {
            if self.selected == Some(i) {
                let rect =
                    Rect::from_min_size(ui.next_widget_position(), vec2(ui.available_width(), 34.));
                ui.painter().rect_filled(rect, 0., color("windowBgOver"));
            }
            let hit = chats::menu_row_with_padding(
                ui,
                Some(&choice.icon(ui)),
                choice.label(),
                color(if danger && choice == Choice::Remove {
                    "attentionButtonFg"
                } else {
                    "windowFg"
                }),
                12.,
            );
            if hit.hovered() && ui.input(|i| i.pointer.is_moving()) {
                self.selected = None;
            }
            // PopupMenu accepts either mouse button.
            if hit.clicked() || hit.secondary_clicked() {
                chosen = Some(choice);
            }
        }
        chosen
    }
}

enum Ready {
    Attachment(Media),
    Edit(egui::ColorImage),
}

type Picker = mpsc::Receiver<Result<Option<Ready>, String>>;

#[derive(Default)]
pub(in crate::ui::channel_settings) struct State {
    menu: Option<(Key, Pos2)>,
    nav: Navigation,
    stickers: Option<Key>,
    preview: Option<Key>,
    dialog: Option<(Key, Dialog)>,
    wait: Option<(Key, Picker)>,
    pages: link::Pages,
    images: Vec<(Arc<egui::ColorImage>, egui::TextureHandle)>,
    guard: bool,
}

impl State {
    pub(super) fn loading(&self) -> bool {
        self.wait.is_some()
    }

    pub(in crate::ui::channel_settings) fn received(
        &mut self,
        token: u64,
        result: &Result<Option<Box<crate::model::WebPagePreview>>, ()>,
    ) -> bool {
        self.pages.received(token, result)
    }

    pub(super) fn remap(&mut self, map: &impl Fn(usize) -> Option<usize>) {
        let remap = |key| match key {
            Key::Item(n) => map(n).map(Key::Item),
            _ => Some(key),
        };
        self.wait = self
            .wait
            .take()
            .and_then(|(key, rx)| remap(key).map(|key| (key, rx)));
        self.preview = self.preview.and_then(remap);
        self.menu = self
            .menu
            .take()
            .and_then(|(key, p)| remap(key).map(|key| (key, p)));
        self.stickers = self.stickers.and_then(remap);
        self.dialog = self
            .dialog
            .take()
            .and_then(|(key, dialog)| remap(key).map(|key| (key, dialog)));
    }

    fn begin(
        &mut self,
        app: &RAyugramApp,
        key: Key,
        job: impl FnOnce() -> Result<Option<Ready>, String> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::sync_channel(1);
        let ctx = app.context.clone();
        self.wait = Some((key, rx));
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }
}

pub(super) fn poll(app: &mut RAyugramApp, panel: &mut Panel) {
    let form = &mut panel.poll_form;
    let state = &mut form.attachments;
    state.guard = state.menu.is_some() || state.stickers.is_some();
    state.images.retain(|(data, _)| Arc::strong_count(data) > 1);
    state.pages.poll(app, &panel.poll);
    if let Some((key, rx)) = state.wait.take() {
        match rx.try_recv() {
            Ok(Ok(Some(Ready::Attachment(file)))) => panel.poll.set_media(key, Some(file)),
            Ok(Ok(Some(Ready::Edit(image)))) => {
                state.dialog = Some((
                    key,
                    Dialog::Edit(Box::new(editor::Editor::attachment(&app.context, &image))),
                ))
            }
            Ok(Err(error)) => form.toast = Some((error, std::time::Instant::now())),
            Err(mpsc::TryRecvError::Empty) => {
                state.wait = Some((key, rx));
                return;
            }
            _ => {}
        }
        form.fields.focus(key);
    }
}

fn choose(ui: &egui::Ui, app: &mut RAyugramApp, panel: &mut Panel, key: Key, choice: Choice) {
    let form = &mut panel.poll_form;
    let state = &mut form.attachments;
    let current = panel.poll.get_media(key);
    let choice = if choice == Choice::Replace {
        match current {
            Some(Media::Sticker(_)) => Choice::Sticker,
            Some(Media::Local { as_file: true, .. }) => Choice::File,
            _ => Choice::Photo,
        }
    } else {
        choice
    };
    state.nav = Navigation::default();
    state.menu = None;
    state.preview = None;
    form.fields.focus(key);
    match choice {
        Choice::Remove => panel.poll.set_media(key, None),
        Choice::Sticker => {
            app.emoji_panel.media.close_poll_picker();
            state.stickers = Some(key);
        }
        Choice::Location => {
            state.dialog = Some((key, Dialog::Map(Box::new(geo::Picker::article()))))
        }
        Choice::Photo | Choice::File => {
            let premium = app.account.premium;
            let as_file = choice == Choice::File;
            state.begin(app, key, move || {
                let Some(paths) = attachments::pick(!as_file, false) else {
                    return Ok(None);
                };
                attachments::prepare(paths, premium)?
                    .pop()
                    .map(|item| Media::local(item, as_file).map(Ready::Attachment))
                    .transpose()
            });
        }
        Choice::Link => {
            let value = if let Some(Media::Link(value)) = current {
                value.clone()
            } else {
                String::new()
            };
            state.dialog = Some((key, Dialog::Link(link::Field::new(value))));
        }
        Choice::Draw => {
            if let Some(Media::Local { item, .. }) = current {
                let item = item.clone();
                state.begin(app, key, move || {
                    let img = item.image()?;
                    let img = if img.width().max(img.height()) > 4096 {
                        img.thumbnail(4096, 4096)
                    } else {
                        img
                    }
                    .into_rgba8();
                    Ok(Some(Ready::Edit(egui::ColorImage::from_rgba_unmultiplied(
                        [img.width() as usize, img.height() as usize],
                        img.as_raw(),
                    ))))
                });
            }
        }
        Choice::Open => {
            if let Some(Media::Point(point)) = current {
                ui.ctx().open_url(egui::OpenUrl::new_tab(point.map_url()));
            }
        }
        Choice::Replace => unreachable!(),
    }
    ui.ctx().request_repaint();
}

pub(super) fn nested(root: &egui::Ui, app: &mut RAyugramApp, panel: &mut Panel) -> bool {
    let form = &mut panel.poll_form;
    let Some((key, mut dialog)) = form.attachments.dialog.take() else {
        return false;
    };
    let mut keep = false;
    let result = match &mut dialog {
        Dialog::Link(edit) => edit.show(root, &mut keep).map(Media::Link),
        Dialog::Map(map) => match geo::show(root, app, map) {
            geo::Outcome::Open => {
                keep = true;
                None
            }
            geo::Outcome::Close => None,
            geo::Outcome::Pick(point, _) => Some(Media::Point(point)),
        },
        Dialog::Edit(editor) => {
            let bounds = crate::ui::window::body_rect(root);
            let output = join::dialog(root, "poll-photo-editor")
                .frame(egui::Frame::NONE)
                .backdrop_color(Color32::TRANSPARENT)
                .show(root.ctx(), |ui| {
                    let (r, _) = ui.allocate_exact_size(bounds.size(), Sense::hover());
                    editor.show(ui, r, &mut app.emoji_panel.media, true)
                });
            match output.inner {
                editor::Outcome::Keep => {
                    keep = true;
                    None
                }
                editor::Outcome::Cancel => None,
                editor::Outcome::Send { image, .. } => Some(Media::Local {
                    item: Arc::new(Item::from_image(image)),
                    as_file: false,
                }),
            }
        }
    };
    if keep {
        form.attachments.dialog = Some((key, dialog));
    } else {
        if let Some(media) = result {
            panel.poll.set_media(key, Some(media));
        }
        form.fields.focus(key);
        root.ctx().request_repaint();
    }
    true
}

pub(in crate::ui::channel_settings) fn overlay(
    root: &egui::Ui,
    app: &mut RAyugramApp,
    panel: &mut Panel,
) -> bool {
    let state = &mut panel.poll_form.attachments;
    let Some(key) = state.preview else {
        return state.guard
            || state.menu.is_some()
            || state.stickers.is_some()
            || state.dialog.is_some();
    };
    if let Some(data) = panel.poll.get_media(key) {
        if let Some(action) = preview::show(root, app, state, data) {
            choose(root, app, panel, key, action);
        }
    } else {
        state.preview = None;
    }
    true
}

pub(super) fn attach(ui: &mut egui::Ui, app: &mut RAyugramApp, panel: &mut Panel, key: Key) {
    // The input keeps the same widget id for undo, selection and the right-click menu.
    let Some(button) = ui
        .ctx()
        .read_response(ui.scope_id().with(("poll-paperclip", key)))
    else {
        return;
    };
    let hit = button.on_hover_cursor(egui::CursorIcon::PointingHand);
    let state = &mut panel.poll_form.attachments;
    let data = panel.poll.get_media(key);
    let waiting = state.wait.as_ref().is_some_and(|(at, _)| *at == key);
    if waiting {
        egui::Spinner::new().size(20.).paint_at(ui, hit.rect);
    } else if let Some(media) = data {
        preview::paint(ui, app, state, hit.rect, media, false);
    } else {
        let icon = egui::Id::unique("poll-attach-outline");
        let t=ui.ctx().data(|d|d.get_temp::<egui::TextureHandle>(icon)).unwrap_or_else(||{
            let texture=assets::load_svg_mask(ui.ctx(),"poll-attach-outline",include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),"/.upstream/AyuGramDesktop/Telegram/Resources/icons/poll/general/outline_poll_attach.svg")),52);
            ui.ctx().data_mut(|d|d.insert_temp(icon,texture.clone()));
            texture
        });
        assets::paint_icon(
            ui.painter(),
            &t,
            Rect::from_center_size(hit.rect.center(), Vec2::splat(26.)),
            color(if hit.hovered() {
                "historyComposeIconFgOver"
            } else {
                "historyComposeIconFg"
            }),
        );
    }
    if hit.clicked() && state.stickers.is_none() {
        if waiting {
            state.wait = None;
            ui.ctx().request_repaint();
            return;
        }
        if state.wait.is_some() {
            return;
        }
        state.nav = Navigation::default();
        if data.is_some() && !matches!(data, Some(Media::Link(_))) {
            state.preview = Some(key);
            ui.ctx().request_repaint();
            return;
        }
        state.menu = Some((
            key,
            hit.interact_pointer_pos().unwrap_or(hit.rect.center()) - vec2(5., 0.),
        ));
    }
    if let Some((_, anchor)) = state.menu.filter(|(owner, _)| *owner == key) {
        let entries = choices(matches!(key, Key::Item(_)), data.is_some());
        let mut open = true;
        let popup = egui::Popup::from_response(&hit)
            .id(hit.id.with("media-menu"))
            .open_bool(&mut open)
            .width(169.)
            .at_position(anchor)
            .gap(0.)
            .align(egui::RectAlign::BOTTOM_END)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .frame(chats::popup_frame().inner_margin(egui::Margin::symmetric(0, 5)))
            .show(|ui| {
                ui.set_width(169.);
                state.nav.rows(ui, &entries, false)
            });
        if let Some(action) = popup.and_then(|r| r.inner) {
            choose(ui, app, panel, key, action);
        } else if !open {
            state.menu = None;
        }
    } else if state.stickers == Some(key) {
        let mut open = true;
        let stickers = egui::Popup::from_response(&hit)
            .id(hit.id.with("poll-stickers"))
            .open_bool(&mut open)
            .width(344.)
            .at_position(
                ui.ctx().content_rect().center()
                    + vec2(-172., crate::ui::window::CAPTION_HEIGHT * 0.5 - 162.),
            )
            .gap(0.)
            .align(egui::RectAlign::BOTTOM_START)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .frame(chats::popup_frame().inner_margin(0))
            .show(|ui| {
                let (bounds, _) = ui.allocate_exact_size(vec2(344., 322.), Sense::hover());
                app.emoji_panel.poll_sticker(ui, bounds, panel.chat, app.worker.is_some(), app.account.premium)
            });
        let selection = stickers.and_then(|result| result.inner);
        if selection.as_ref().is_some_and(|item| item.premium_sticker() && !app.account.premium) {
            app.open_settings(crate::ui::SettingsPage::Premium);
            return;
        }
        if selection.is_some() || !open {
            state.stickers = None;
            app.emoji_panel.media.close_poll_picker();
            if let Some(item) = selection {
                panel
                    .poll
                    .set_media(key, Some(Media::Sticker(Arc::new(item))));
            }
            panel.poll_form.fields.focus(key);
            ui.ctx().request_repaint();
        }
    }
}

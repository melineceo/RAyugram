use std::time::{Duration, Instant};
pub(super) mod photo;
pub(super) mod phone;

use chrono::{Datelike, Local};
pub(super) mod birthday;
mod bio_layout;
mod identity;
#[cfg(test)]
pub(super) mod scenario;
use eframe::egui::{self, Align2, FontId, Pos2, Rect, RichText, Vec2};

use crate::{
    app::RAyugramApp,
    telegram::{
        Command,
        profile::{UserBirthday, UserProfile},
        settings_profile::{Change, ChannelChoice, Saved},
    },
    ui::theme::{color, semibold},
};

#[derive(Default)]
pub struct Editor {
    dialog: Option<Dialog>,
    photo:Option<Box<photo::State>>,
    uploading:bool,
    dialog_revision: u64,
    pub pending: bool,
    saving_bio: bool,
    error: Option<String>,
    bio: Option<BioDraft>,
}

enum Dialog {
    Edit(Change),
    Identity(identity::Fields),
    Channels(identity::Channels),
}

struct BioDraft {
    value: String,
    committed: String,
    save_at: Option<Instant>,
    error: Option<String>,
}

impl BioDraft {
    fn observe(&mut self, observed: &str) {
        if self.value == self.committed {
            self.value = observed.to_owned();
        }
        self.committed = observed.to_owned();
    }
}

impl Editor {
    pub fn back(&mut self) -> bool {
        if self.dialog.is_none() {
            return false;
        }
        if !self.pending || self.saving_bio {
            self.dialog = None;
            self.error = None;
        }
        true
    }

    pub fn edit(&mut self, change: Change) {
        self.error = None;
        self.dialog_revision = self.dialog_revision.wrapping_add(1);
        self.dialog = Some(match change {
            Change::Name{..}|Change::Username(_)=>Dialog::Identity(identity::Fields::new(change)),
            other=>Dialog::Edit(other),
        });
    }
}

fn submit(app: &mut RAyugramApp, change: Change) {
    app.profile_editor.pending = true;
    app.profile_editor.saving_bio = matches!(change, Change::Bio(_));
    if !app.profile_editor.saving_bio {
        app.profile_editor.error = None;
    }
    app.send(Command::EditProfile {
        account: app.account.id,
        generation: app.auth_generation,
        change,
    });
}


pub fn open_photo(app: &mut RAyugramApp) {
    super::media_view::profile::open(app);
}

pub(in crate::ui) fn update_avatar(app: &mut RAyugramApp, image: Option<image::RgbaImage>) {
    let id = app.account.id;
    app.avatars.remove(&id);
    app.avatar_order.retain(|&avatar| avatar != id);
    app.fallback_avatars.remove(&id);
    app.fallback_avatar_order.retain(|&avatar| avatar != id);
    if let Some(texture) = image.and_then(|image| super::avatar_texture(&app.context, image, id, app.ayu.avatar_corners)) {
        app.avatars.insert(id, texture);
        app.avatar_order.push_back(id);
    }
}

pub fn open_personal_channel(app: &mut RAyugramApp) {
    app.profile_editor.error=None;
    app.profile_editor.dialog = Some(Dialog::Channels(identity::Channels::new(app)));
}

pub fn flush_bio(app: &mut RAyugramApp, ctx: &egui::Context) {
    if app.profile_loading || app.profile_editor.pending || app.ayu.streamer_mode {
        return;
    }
    let visible = app.show_settings
        && app.settings_page == super::SettingsPage::Account
        && app.privacy.title().is_none();
    let Some(profile) = app.profile.as_ref() else {
        return;
    };
    let Some(bio) = app.profile_editor.bio.as_mut() else {
        return;
    };
    let Some(deadline) = bio.save_at else { return };
    let delay = deadline.saturating_duration_since(Instant::now());
    if visible && !delay.is_zero() {
        ctx.request_repaint_after(delay);
        return;
    }
    bio.save_at = None;
    if bio.value.trim() != bio.committed && bio.value.chars().count() <= profile.bio_limit {
        let change = Change::Bio(bio.value.clone());
        submit(app, change);
    }
}

pub fn complete(app: &mut RAyugramApp, result: Result<Saved, String>) {
    let editor = &mut app.profile_editor;
    let saving_bio = std::mem::take(&mut editor.saving_bio);
    editor.pending = false;
    let uploading=std::mem::take(&mut editor.uploading);
    let saved = match result {
        Ok(saved) => saved,
        Err(error) => {
            if uploading {
                editor.photo.get_or_insert_with(Default::default).error=Some(error);
            }else if saving_bio && let Some(bio) = &mut editor.bio {
                bio.error = Some(error);
            } else {
                editor.error = Some(error);
            }
            return;
        }
    };
    match saved {
        Saved::Bio(value) => {
            if let Some(bio) = &mut editor.bio {
                if bio.save_at.is_none() {
                    bio.value.clone_from(&value);
                }
                bio.committed.clone_from(&value);
                bio.error = None;
            }
            if let Some(profile) = &mut app.profile {
                profile.bio = (!value.is_empty()).then_some(value);
            }
        }
        Saved::Name { first, last, name } => {
            app.account.name = name.clone();
            if let Some(profile) = &mut app.profile {
                profile.first_name = first;
                profile.last_name = last;
                profile.name = name;
            }
            editor.dialog = None;
        }
        Saved::Username {
            displayed,
            editable,
        } => {
            app.account.username.clone_from(&displayed);
            if let Some(profile) = &mut app.profile {
                profile.username = displayed;
                profile.editable_username = editable;
            }
            editor.dialog = None;
        }
        Saved::Photo{avatar,current} => {
            if let Some(profile) = &mut app.profile {
                profile.has_photo = true;
                profile.current_photo = current;
            }
            update_avatar(app, Some(avatar));
            app.request_profile();
        }
        Saved::Birthday(birthday) => {
            if let Some(profile) = &mut app.profile {
                profile.birthday = birthday;
            }
            editor.dialog = None;
        }

        Saved::PersonalChannel(channel) => {
            if let Some(profile) = &mut app.profile {
                profile.personal_channel = channel;
            }
            editor.dialog = None;
        }
    }
}

pub fn inline_bio(ui: &mut egui::Ui, app: &mut RAyugramApp, profile: &UserProfile) {
    let streamer = app.ayu.streamer_mode;
    let remote = profile.bio.as_deref().unwrap_or_default();
    let bio = app.profile_editor.bio.get_or_insert_with(|| BioDraft {
        value: remote.to_owned(),
        committed: remote.to_owned(),
        save_at: None,
        error: None,
    });
    if !app.profile_editor.saving_bio && remote != bio.committed {
        bio.observe(remote);
    }
    let margin = 22.0;
    let origin = ui.next_widget_position() + Vec2::new(margin, 6.0);
    let width = (ui.available_width() - 2.0 * margin).max(1.0);
    let font = FontId::proportional(14.0);
    let reserved = ui
        .painter()
        .layout_no_wrap(
            format!(" -{}", profile.max_bio_length / 2),
            font.clone(),
            color("windowSubTextFg"),
        )
        .size()
        .x;
    let field_width = (width - reserved).max(1.0);
    let rect = Rect::from_min_size(origin + Vec2::new(0.0, 7.0), Vec2::new(field_width, 18.0));
    let edit_id = ui.make_persistent_id(("account-bio", app.account.id));
    let submit = !streamer
        && ui.memory(|memory| memory.has_focus(edit_id))
        && ui.input_mut(|input| {
            input.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                || input.consume_key(egui::Modifiers::CTRL, egui::Key::Enter)
        });
    let mut hidden = if remote.is_empty() { "" } else { "…" };
    let value: &mut dyn egui::TextBuffer = if streamer {
        &mut hidden
    } else {
        &mut bio.value
    };
    let field = ui
        .scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            ui.visuals_mut().selection.bg_fill = color("msgInBgSelected");
            ui.visuals_mut().selection.stroke.color = color("historyTextInFgSelected");
            ui.add_enabled(
                !streamer && !app.profile_loading,
                egui::TextEdit::multiline(value)
                    .id(edit_id)
                    .frame(egui::Frame::NONE)
                    .font(font.clone())
                    .margin(0)
                    .min_size(Vec2::ZERO)
                    .desired_rows(1)
                    .desired_width(field_width)
                    .layouter(&mut bio_layout::layout)
                    .char_limit(profile.max_bio_length)
                    .hint_text(RichText::new("О себе").color(color("placeholderFg"))),
            )
        })
        .inner;
    let from_menu = !streamer && !app.profile_loading
        && super::appearance::input_menu::show(&field,&mut bio.value,profile.max_bio_length);
    if field.changed() || from_menu || submit {
        bio.value = bio.value.replace(['\r', '\n'], " ");
        bio.error = None;
        let now = Instant::now();
        bio.save_at = Some(if submit {
            now
        } else {
            now + Duration::from_secs(1)
        });
        ui.ctx()
            .request_repaint_after(bio.save_at.unwrap_or(now).saturating_duration_since(now));
    }
    if !streamer {
        let left = profile.bio_limit as isize - bio.value.chars().count() as isize;
        ui.painter().text(
            Pos2::new(origin.x + width, rect.top()),
            Align2::RIGHT_TOP,
            left.to_string(),
            font,
            color(if left < 0 {
                "boxTextFgError"
            } else {
                "windowSubTextFg"
            }),
        );
    }
    ui.advance_cursor_after_rect(Rect::from_min_max(
        Pos2::new(origin.x - margin, origin.y),
        Pos2::new(
            origin.x + width + margin,
            (origin.y + 32.0).max(field.rect.bottom() + 13.0) + 4.0,
        ),
    ));
    if let Some(error) = bio.error.as_deref().filter(|_| !streamer) {
        ui.horizontal(|ui| {
            ui.add_space(margin);
            ui.colored_label(color("boxTextFgError"), error);
            if ui.link("Повторить").clicked() {
                bio.save_at = Some(Instant::now());
                ui.ctx().request_repaint();
            }
        });
    }
}

pub fn show(ui: &egui::Ui, app: &mut RAyugramApp) {
    if app.ayu.streamer_mode {
        return;
    }
    if photo::show(ui,app){return;}
    if matches!(app.profile_editor.dialog, Some(Dialog::Edit(Change::Birthday(Some(_))))) {
        birthday::show(ui, app);
        return;
    }
    identity::show(ui,app);
}

pub fn birthday_draft(current: Option<&UserBirthday>) -> Change {
    let now = Local::now().date_naive();
    Change::Birthday(Some(current.cloned().unwrap_or_else(|| UserBirthday {
        day: now.day() as i32,
        month: now.month() as i32,
        year: None,
    })))
}



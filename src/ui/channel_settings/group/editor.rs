use crate::telegram::settings_profile::photo::Upload;
use crate::ui::{appearance::input_menu, settings_profile::photo};
use eframe::egui::{self, Rect, Sense, Stroke, Vec2};

use crate::{
    app::RAyugramApp,
    telegram::channel_settings::Manage,
    ui::{assets, channel_tools, emoji_panel, paint_icon, theme::color},
};

const TITLE_LIMIT: usize = 128;
const ABOUT_LIMIT: usize = 255;

fn insert_emoji(ctx: &egui::Context, field: egui::Id, text: &mut String, emoji: &str) {
    use egui::text::{CCursor, CCursorRange};
    let Some(mut state) = egui::TextEdit::load_state(ctx, field) else {
        return;
    };
    let range = state
        .cursor
        .char_range()
        .unwrap_or_else(|| CCursorRange::one(CCursor::new(text.chars().count())));
    let selected = range.as_sorted_char_range();
    let offset = |index: usize| {
        text.char_indices()
            .nth(index)
            .map_or(text.len(), |(at, _)| at)
    };
    let start = offset(selected.start.0);
    let end = offset(selected.end.0);
    if text[..start].encode_utf16().count()
        + emoji.encode_utf16().count()
        + text[end..].encode_utf16().count()
        <= TITLE_LIMIT
    {
        text.replace_range(start..end, emoji);
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(
                text[..start + emoji.len()].chars().count(),
            ))));
        state.store(ctx, field);
    }
}

pub(in crate::ui) fn clamp_utf16(value: &mut String, limit: usize) {
    let mut left = limit;
    for (index, ch) in value.char_indices() {
        if ch.len_utf16() > left {
            value.truncate(index);
            break;
        }
        left -= ch.len_utf16();
    }
}

pub(in crate::ui) struct Fields<'a> {
    pub title: &'a mut String,
    pub about: &'a mut String,
    pub info: bool,
    pub broadcast: bool,
    pub forum: bool,
    pub bot: bool,
}

#[derive(Default)]
pub(in crate::ui) struct Editor {
    focused: bool,
    title_edits: input_menu::History,
    about_edits: input_menu::History,
    new_group: bool,
    emoji: emoji_panel::EmojiPanelState,
    picker: Option<Box<photo::State>>,
    submitted: bool,
    invalid: bool,
    preview: Option<egui::TextureHandle>,
    default_background: Option<egui::TextureHandle>,
}

impl Editor {
    pub(super) fn new_group() -> Self {
        Self {
            new_group: true,
            ..Default::default()
        }
    }
    pub(in crate::ui) fn overlay(
        &mut self,
        root: &egui::Ui,
        app: &mut RAyugramApp,
        draft: &mut Option<Upload>,
    ) -> bool {
        let Some(picker) = self.picker.as_mut().filter(|p| p.active()) else {
            return false;
        };
        if let Some(upload) = picker.peer_overlay(root, app) {
            // Use the exact crop or cover that will be uploaded, never re-open
            // a mutable file path when the outer editor is finally saved.
            if let Some(rgba) = crate::media::decode_avatar(upload.cover()) {
                self.preview = Some(assets::load_image(root.ctx(), "edit-peer-userpic", rgba));
                *draft = Some(upload);
            }
        }
        self.focused = false;
        if !picker.active() {
            root.ctx().request_repaint();
        }
        true
    }

    // EditPeerInfoBox::setInnerFocus sends focus to the title after a child closes.
    pub(in crate::ui) fn refocus_title(&mut self) {
        self.focused = false;
    }

    pub(in crate::ui) fn reject_title(&mut self) {
        self.invalid = true;
        self.focused = false;
    }

    pub(in crate::ui) fn submitted(&mut self) -> bool {
        std::mem::take(&mut self.submitted)
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        app: &RAyugramApp,
        chat: i64,
        draft: &mut Manage,
    ) {
        self.fields(
            ui,
            app,
            chat,
            &mut Fields {
                title: &mut draft.title,
                about: &mut draft.about,
                info: draft.info,
                broadcast: draft.broadcast,
                forum: draft.forum,
                bot: false,
            },
        );
    }

    pub(in crate::ui) fn fields(
        &mut self,
        ui: &mut egui::Ui,
        app: &RAyugramApp,
        chat: i64,
        draft: &mut Fields<'_>,
    ) {
        if !draft.info {
            return;
        }
        let title_id = ui.make_persistent_id(("edit-peer-title", chat));
        let about_id = title_id.with("about");
        let submit = crate::ui::chats::compose_submit(
            ui,
            about_id,
            ui.is_enabled() && ui.memory(|m| m.has_focus(about_id)),
            egui::Popup::is_any_open(ui.ctx()),
            app.appearance.send_with_ctrl_enter,
        );
        if submit {
            self.invalid = draft.title.trim().is_empty();
            if self.invalid {
                ui.memory_mut(|m| m.request_focus(title_id));
            } else {
                self.submitted = true;
            }
        }
        egui::Frame::new()
            .inner_margin(egui::Margin {
                left: if self.new_group { 24 } else { 22 },
                right: if self.new_group { 24 } else { 22 },
                top: if self.new_group { 18 } else { 8 },
                bottom: if self.new_group { 13 } else { 9 },
            })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 27.;
                    let edit_photo = ui.is_enabled();
                    let (rect, response) = ui.allocate_exact_size(
                        Vec2::splat(72.),
                        if edit_photo {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    );
                    if !self.new_group {
                        app.request_avatar(chat);
                    }
                    let image = self.preview.as_ref().or_else(|| {
                        if self.new_group {
                            None
                        } else {
                            app.avatar_for(chat)
                        }
                    });
                    let missing = image.is_none();
                    let fallback = if missing && draft.info {
                        let top = color("historyPeer4UserpicBg");
                        let bottom = color("historyPeer4UserpicBg2");
                        Some(
                            self.default_background
                                .get_or_insert_with(|| {
                                    let pixels = image::RgbaImage::from_fn(1, 144, |_, y| {
                                        image::Rgba(
                                            top.lerp_to_gamma(bottom, y as f32 / 143.).to_array(),
                                        )
                                    });
                                    assets::load_image(ui.ctx(), "edit-userpic-default", pixels)
                                })
                                .clone(),
                        )
                    } else {
                        None
                    };
                    let radius = crate::ui::avatar::peer_radius(
                        rect.width(),
                        draft.forum && !draft.bot,
                        app.ayu.single_corner_radius,
                        app.ayu.avatar_corners,
                    );
                    if let Some(texture) = image.or(fallback.as_ref()) {
                        crate::ui::chats::paint_rounded_texture(
                            ui.painter(),
                            texture,
                            rect,
                            radius.into(),
                        );
                    } else {
                        crate::ui::widgets::avatar(ui, rect, None, draft.title, chat);
                    }
                    // UserpicButton::paintEvent and defaultUserpicButton.changeIconPosition.
                    if draft.info && (missing || response.hovered()) {
                        if response.hovered() {
                            ui.painter().rect_filled(
                                rect,
                                radius as f32,
                                color(if missing { "shadowFg" } else { "msgDateImgBg" }),
                            );
                        }
                        let camera = assets::load_adaptive_mask(
                            ui.ctx(),
                            "edit-peer-new-photo",
                            channel_tools::resource!("new_chat_photo"),
                        );
                        paint_icon(
                            ui.painter(),
                            &camera,
                            Rect::from_min_size(
                                rect.min + Vec2::new(21., 23.),
                                Vec2::new(30., 27.),
                            ),
                            color("activeButtonFg"),
                        );
                    }
                    if edit_photo {
                        self.picker
                            .get_or_insert_with(Default::default)
                            .peer_button(
                                &response.on_hover_cursor(egui::CursorIcon::PointingHand),
                                app,
                                self.new_group,
                            );
                    }
                    ui.vertical(|ui| self.title(ui, chat, draft, title_id, about_id));
                });
                ui.add_space(if self.new_group { 32. } else { 11. });
                let mut description =
                    ui.new_child(egui::UiBuilder::new().max_rect(ui.available_rect_before_wrap()));
                description.spacing_mut().interact_size.y = 32.;
                let limit = ABOUT_LIMIT;
                let output = egui::TextEdit::multiline(&mut *draft.about)
                    .id(about_id)
                    .char_limit(limit)
                    .font(egui::FontId::proportional(14.))
                    .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(
                        0,
                        if self.new_group { 8 } else { 7 },
                    )))
                    .desired_rows(1)
                    .desired_width(f32::INFINITY)
                    .hint_text(
                        egui::RichText::new("Описание (необязательно)")
                            .size(if self.new_group { 14. } else { 13. })
                            .color(color("placeholderFg")),
                    )
                    .show(&mut description);
                ui.advance_cursor_after_rect(description.min_rect());
                if self.new_group {
                    let focused = output.response.has_focus();
                    let r = description.min_rect();
                    ui.painter().hline(
                        r.x_range(),
                        r.bottom() - 0.5,
                        Stroke::new(
                            if focused { 2. } else { 1. },
                            color(if focused {
                                "windowActiveTextFg"
                            } else {
                                "inputBorderFg"
                            }),
                        ),
                    );
                }
                emoji_panel::input::observe(ui, &output, draft.about, limit, None);
                self.about_edits
                    .field(&output.response, draft.about, limit, true);
                clamp_utf16(draft.about, limit);
                if output.response.gained_focus() {
                    output.response.scroll_to_me(None);
                }
            });
    }

    fn title(
        &mut self,
        ui: &mut egui::Ui,
        chat: i64,
        draft: &mut Fields<'_>,
        field: egui::Id,
        about: egui::Id,
    ) {
        let active = !self.focused || ui.memory(|memory| memory.has_focus(field));
        let accent = color(if self.invalid {
            "attentionButtonFg"
        } else if active && draft.info {
            "windowActiveTextFg"
        } else {
            "windowSubTextFg"
        });
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 72.), Sense::hover());
        ui.painter().text(
            rect.min + Vec2::new(0., 20.),
            egui::Align2::LEFT_CENTER,
            if draft.bot {
                "Название бота"
            } else if draft.broadcast {
                "Название канала"
            } else {
                "Название группы"
            },
            egui::FontId::proportional(13.),
            accent,
        );
        let text_rect = Rect::from_min_size(
            rect.min + Vec2::new(0., 32.),
            Vec2::new(
                (rect.width() - if self.new_group { 0. } else { 28. }).max(24.),
                22.,
            ),
        );
        let mut input = ui.new_child(egui::UiBuilder::new().max_rect(text_rect).layout(
            egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
        ));
        let output = egui::TextEdit::singleline(&mut *draft.title)
            .id(field)
            .char_limit(TITLE_LIMIT)
            .font(egui::FontId::proportional(14.))
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .desired_width(text_rect.width())
            .show(&mut input);
        emoji_panel::input::observe(ui, &output, draft.title, TITLE_LIMIT, None);
        let edited = self
            .title_edits
            .field(&output.response, draft.title, TITLE_LIMIT, false);
        clamp_utf16(draft.title, TITLE_LIMIT);
        if edited || output.response.changed() {
            self.invalid = false;
        }
        let response = output.response;
        if draft.info && !self.focused {
            self.focused = true;
            response.request_focus();
            if self.invalid {
                response.scroll_to_me(None);
            }
        }
        if response.lost_focus()
            && !egui::Popup::is_any_open(ui.ctx())
            && ui.input(|i| i.key_pressed(egui::Key::Enter))
        {
            self.invalid = draft.title.trim().is_empty();
            if self.invalid {
                response.request_focus();
                response.scroll_to_me(None);
            } else {
                ui.memory_mut(|m| m.request_focus(about));
            }
        }
        ui.painter().hline(
            rect.x_range(),
            rect.top() + 59.,
            Stroke::new(if active { 2. } else { 1. }, accent),
        );
        if self.new_group {
            return;
        }
        let emoji_rect =
            Rect::from_center_size(rect.right_top() + Vec2::new(-15., 43.), Vec2::splat(26.));
        let button = ui.interact(emoji_rect, field.with("emoji"), Sense::click());
        let emoji = assets::load_adaptive_mask(
            ui.ctx(),
            "edit-peer-emoji",
            channel_tools::resource!("menu/emoji"),
        );
        paint_icon(
            ui.painter(),
            &emoji,
            emoji_rect.shrink(1.),
            color(if button.hovered() {
                "menuIconFgOver"
            } else {
                "menuIconFg"
            }),
        );
        egui::Popup::menu(&button).show(|ui| {
            if let Some(emoji) = emoji_panel::pick_text_emoji(ui, &mut self.emoji, chat ^ i64::MIN)
            {
                self.title_edits.checkpoint();
                insert_emoji(ui.ctx(), field, draft.title, emoji);
                self.invalid = false;
                ui.close();
                response.request_focus();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::text::{CCursor, CCursorRange};

    #[test]
    fn peer_title_emoji_replaces_the_selection_and_limit_uses_utf16() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("selection");
        let mut state = egui::text_edit::TextEditState::default();
        state
            .cursor
            .set_char_range(Some(CCursorRange::two(CCursor::new(3), CCursor::new(1))));
        state.store(&ctx, id);
        let mut text = "АБ😺В".to_owned();
        insert_emoji(&ctx, id, &mut text, "🌞");
        assert_eq!(text, "А🌞В");
        insert_emoji(&ctx, id, &mut text, "✨");
        assert_eq!(text, "А🌞✨В");
        let mut max = "я".repeat(127);
        insert_emoji(&ctx, id, &mut max, "🌞");
        assert_eq!(max.chars().count(), 127);
        max.push('🌞');
        clamp_utf16(&mut max, TITLE_LIMIT);
        assert_eq!(max, "я".repeat(127));
    }
}

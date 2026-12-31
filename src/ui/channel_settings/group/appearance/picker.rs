use super::*;
use crate::telegram::{emoji_status::Choice, stickers::Item};
use crate::ui::emoji_panel::status::{self as chooser, PeerGrid, Selection};
use std::collections::HashSet;

pub(super) struct Picker {
    pub(super) kind: EmojiKind,
    anchor: egui::Pos2,
    tint: Color32,
    pub(super) items: Option<Vec<Item>>,
    pub(super) restricted: HashSet<i64>,
    menu: Option<(egui::Pos2, Choice)>,
}

impl State {
    pub(super) fn open_picker(&mut self, kind: EmojiKind, row: Rect, tint: Color32) -> Action {
        let current = match kind {
            EmojiKind::Name => self.draft.name_emoji,
            EmojiKind::Profile => self.draft.profile_emoji,
            EmojiKind::Status => self.draft.status.map(|(choice, _)| choice.document),
        };
        self.picker = Some(Picker {
            kind,
            anchor: row.right_center() + vec2(23., -19.),
            tint,
            items: None,
            restricted: HashSet::new(),
            menu: None,
        });
        dispatch(Request::Emojis { kind, current })
    }

    fn set(&mut self, kind: EmojiKind, choice: Option<Choice>, until: Option<i32>) {
        let id = choice.map(|c| c.document);
        match kind {
            EmojiKind::Name => self.draft.name_emoji = id,
            EmojiKind::Profile => self.draft.profile_emoji = id,
            EmojiKind::Status => self.draft.status = choice.map(|c| (c, until)),
        }
        self.picker = None;
    }

    pub(in crate::ui::channel_settings::group) fn choosing_emoji(&self) -> bool {
        self.picker.as_ref().is_some_and(|picker| picker.menu.is_none())
    }

    pub(in crate::ui::channel_settings::group) fn overlay(
        &mut self,
        root: &egui::Ui,
        app: &mut RAyugramApp,
        error: &mut Option<String>,
    ) -> bool {
        let Some(picker) = &mut self.picker else {
            return false;
        };
        let kind = picker.kind;
        let body = crate::ui::window::body_rect(root);
        let size = vec2(345., 322.).min(body.size());
        let origin = (picker.anchor - size).max(body.min).min(body.max - size);
        let rect = Rect::from_min_size(origin, size);
        let id = egui::Id::unique(("edit-peer-emoji", app.account.id, kind as u8));
        let mut selection = Selection::None;
        let modal = egui::Modal::new(id)
            .area(
                egui::Area::new(id)
                    .order(egui::Order::Foreground)
                    .movable(false)
                    .fixed_pos(origin)
                    .default_size(size)
                    .constrain_to(body),
            )
            .backdrop_color(Color32::TRANSPARENT)
            .frame(egui::Frame::new().corner_radius(6.).fill(color("windowBg")))
            .show(root.ctx(), |ui| {
                ui.set_min_size(size);
                ui.shrink_clip_rect(rect);
                if let Some(items) = &picker.items {
                    selection = chooser::peer_grid(
                        ui,
                        &mut app.emoji_panel,
                        rect,
                        Some(PeerGrid {
                            status: kind == EmojiKind::Status,
                            items,
                            excluded: &picker.restricted,
                            tint: picker.tint,
                        }),
                    );
                } else if let Some(message) = error.as_deref() {
                    let text = ui.painter().layout(
                        message.into(),
                        FontId::proportional(13.),
                        color("boxTextFgError"),
                        size.x - 36.,
                    );
                    ui.painter().galley(
                        rect.center() - text.size() * 0.5,
                        text,
                        color("boxTextFgError"),
                    );
                } else {
                    egui::Spinner::new()
                        .paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(22.)));
                }
            });
        for command in std::mem::take(&mut app.emoji_panel.media.commands) {
            app.send(command);
        }
        if let Some((at, choice)) = picker.menu {
            selection = chooser::period_menu(root, at, choice);
            if matches!(selection, Selection::Close) {
                picker.menu = None;
                return true;
            }
        } else if modal.should_close() || modal.backdrop_response.secondary_clicked() {
            self.picker = None;
            *error = None;
            return true;
        }
        match selection {
            Selection::Set(choice, period) => {
                let until = period.map(|v| {
                    crate::telegram::clock::server_time()
                        .saturating_add(i64::from(v))
                        .min(i64::from(i32::MAX)) as i32
                });
                self.set(kind, choice, until);
            }
            Selection::Menu(at, choice) if kind == EmojiKind::Status => {
                picker.menu = Some((at, choice))
            }
            // In channelStatusMode the upstream selector forwards kPickCustomTimeId
            // directly to EditPeerColorSection (the account selector handles it separately).
            Selection::Custom(choice) if kind == EmojiKind::Status => {
                self.set(kind, Some(choice), Some(-1))
            }
            _ => {}
        }
        true
    }
}

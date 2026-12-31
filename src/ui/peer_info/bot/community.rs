use super::*;
use crate::telegram::settings_security::labels::tr;
use crate::ui::{
    channel_settings::{footer_button_style, group::visibility},
    theme::semibold,
};
mod photo;
pub(in crate::ui) use photo::{Photo as PhotoSelector, PhotoSource};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum Kind {
    Bot,
    Group,
    Channel,
}

impl Kind {
    pub(in crate::ui) fn chat(broadcast: bool) -> Self {
        if broadcast {
            Self::Channel
        } else {
            Self::Group
        }
    }
    pub(in crate::ui) fn about(self) -> &'static str {
        match self {
            Self::Bot => tr(
                "lng_community_add_about_bot",
                "Вы можете добавить бота в сообщество чатов, связанных между собой.",
            ),
            Self::Channel => tr(
                "lng_community_add_about_channel",
                "Вы можете добавить канал в сообщество чатов, связанных между собой.",
            ),
            Self::Group => tr(
                "lng_community_add_about",
                "Вы можете добавить группу в сообщество чатов, связанных между собой.",
            ),
        }
    }
    pub(in crate::ui) fn add(self) -> &'static str {
        match self {
            Self::Bot => tr("lng_community_add_button_bot", "Добавить бота в сообщество"),
            Self::Channel => tr(
                "lng_community_add_button_channel",
                "Добавить канал в сообщество",
            ),
            Self::Group => tr("lng_community_add_button", "Добавить группу в сообщество"),
        }
    }
    fn remove(self) -> &'static str {
        match self {
            Self::Bot => tr(
                "lng_community_remove_button_bot",
                "Убрать бота из сообщества",
            ),
            Self::Channel => tr(
                "lng_community_remove_button_channel",
                "Убрать канал из сообщества",
            ),
            Self::Group => tr("lng_community_remove_button", "Убрать группу из сообщества"),
        }
    }
    fn confirm(self) -> &'static str {
        match self {
            Self::Bot => tr(
                "lng_community_add_confirm_bot",
                "Если администратор сообщества одобрит добавление бота, все участники сообщества смогут видеть и использовать его.",
            ),
            Self::Channel => tr(
                "lng_community_add_confirm_channel",
                "Если администратор сообщества одобрит добавление канала, его подписчики смогут вступать в другие чаты сообщества или подавать заявки на вступление.",
            ),
            Self::Group => tr(
                "lng_community_add_confirm",
                "Если администратор сообщества одобрит добавление группы, её участники смогут вступать в другие чаты сообщества или подавать заявки на вступление.",
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Step {
    #[default]
    List,
    New,
    Visibility,
    Confirm,
    Remove,
}

#[derive(Default)]
pub(in crate::ui) struct Flow {
    step: Step,
    pub(in crate::ui) peers: Vec<Peer>,
    draft: Draft,
}

pub(in crate::ui) enum Event {
    Stay,
    Back,
    Dismiss,
    Send(Community),
}

pub(in crate::ui) struct Subject<'a> {
    pub kind: Kind,
    pub linked: Option<i64>,
    pub name: &'a str,
}

#[derive(Default)]
pub(super) struct Draft {
    pub id: Option<i64>,
    name: String,
    visible: bool,
    pub focus: bool,
    invalid: bool,
    pub photo: photo::Photo,
}

impl Draft {
    fn advance(&mut self) -> Step {
        self.invalid = self.name.trim().is_empty() || self.name.trim().encode_utf16().count() > 128;
        self.focus = self.invalid;
        if self.invalid {
            Step::New
        } else {
            self.visible = true;
            Step::Visibility
        }
    }
    fn action(&self, dialog: Step, linked: Option<i64>, peers: &[Peer]) -> Option<Community> {
        match (dialog, linked, self.id) {
            (Step::Visibility, None, None) if !self.name.trim().is_empty() && !self.invalid => {
                Some(Community::CreateCommunity {
                    title: self.name.trim().to_owned(),
                    visible: self.visible,
                    photo: self.photo.jpeg.clone(),
                })
            }
            (Step::Visibility | Step::Confirm, None, Some(id))
                if dialog == Step::Confirm || group::can_manage_community(peers, id) =>
            {
                Some(Community::Link {
                    community: id,
                    visible: self.visible,
                    remove: false,
                })
            }
            (Step::Remove, Some(linked), Some(id)) if linked == id => Some(Community::Link {
                community: id,
                visible: false,
                remove: true,
            }),
            _ => None,
        }
    }
}

pub(in crate::ui) fn remove_button(ui: &mut egui::Ui, kind: Kind) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 0., color("windowBgOver"));
    }
    let icon = assets::load_svg_mask(
        ui.ctx(),
        "bot-community-remove",
        include_bytes!(
            "../../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/community_remove.svg"
        ),
        24,
    );
    let fg = color("attentionButtonFg");
    assets::paint_icon(
        ui.painter(),
        &icon,
        Rect::from_center_size(r.left_center() + vec2(34., 0.), Vec2::splat(24.)),
        fg,
    );
    ui.painter().text(
        r.left_center() + vec2(60., 0.),
        Align2::LEFT_CENTER,
        kind.remove(),
        FontId::proportional(13.),
        fg,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

impl Flow {
    pub(in crate::ui) fn remove(id: i64) -> Self {
        Self {
            step: Step::Remove,
            draft: Draft {
                id: Some(id),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    pub(in crate::ui) fn success(&self, kind: Kind) -> &'static str {
        if self.step == Step::Remove {
            tr("lng_community_remove_done", "Чат убран из сообщества.")
        } else if self.draft.id.is_none() {
            tr("lng_community_created", "Сообщество создано.")
        } else {
            match kind {
                Kind::Bot => tr("lng_community_add_done_bot", "Бот добавлен в сообщество."),
                Kind::Channel => tr(
                    "lng_community_add_done_channel",
                    "Канал добавлен в сообщество.",
                ),
                Kind::Group => tr("lng_community_add_done", "Группа добавлена в сообщество."),
            }
        }
    }

    fn back(&mut self) -> Event {
        self.step = match self.step {
            Step::List | Step::Remove => return Event::Back,
            Step::Visibility if self.draft.id.is_none() => {
                self.draft.focus = true;
                Step::New
            }
            Step::Visibility | Step::New => Step::List,
            Step::Confirm => Step::Visibility,
        };
        Event::Stay
    }

    fn submit(&mut self, linked: Option<i64>) -> Event {
        if self.step == Step::New {
            self.step = self.draft.advance();
        } else if let Some(action) = self.draft.action(self.step, linked, &self.peers) {
            return Event::Send(action);
        } else if self.step == Step::Visibility && self.draft.id.is_some() && linked.is_none() {
            self.step = Step::Confirm;
        }
        Event::Stay
    }

    pub(in crate::ui) fn show(
        &mut self,
        root: &egui::Ui,
        app: &mut RAyugramApp,
        chat: i64,
        subject: Subject<'_>,
        pending: bool,
        error: &mut Option<String>,
    ) -> Event {
        let body = crate::ui::window::body_rect(root);
        let max_h = (body.height() - 20.).max(180.);
        let stage = self.step;
        let photo_page = stage == Step::New && self.draft.photo.editing();
        let width = match stage {
            Step::New if photo_page && self.draft.photo.builder_open() => 392.,
            Step::List | Step::New => 364.,
            _ => 320.,
        };
        let width = (body.width() - 16.).clamp(120., width);
        let mut result = Event::Stay;
        if stage == Step::New {
            self.draft.photo.prepare_emoji(root, &mut app.emoji_panel);
        }
        if photo_page {
            let builder = self.draft.photo.builder_open();
            let id = egui::Id::unique(("bot-community-photo", chat, builder));
            let modal = egui::Modal::new(id)
                .area(
                    egui::Modal::default_area(id)
                        .constrain_to(body)
                        .anchor(Align2::CENTER_CENTER, Vec2::ZERO),
                )
                .backdrop_color(color("layerBg"))
                .frame(egui::Frame::new().fill(color("windowBg")).corner_radius(6.))
                .show(root.ctx(), |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    self.draft.photo.edit(root, ui, &mut app.emoji_panel, max_h);
                });
            // UserpicBuilder is a layer, not a regular box. Its back arrow
            // returns to the draft, outside clicks do nothing and Escape dismisses
            // the stacked boxes. Camera and crop are ordinary nested dialogs.
            if modal.should_close() {
                if !builder {
                    self.draft.photo.cancel(&mut app.emoji_panel);
                } else if !modal.backdrop_response.clicked() && !modal.response.should_close() {
                    self.draft.photo.cancel(&mut app.emoji_panel);
                    result = Event::Dismiss;
                }
            }
            if !self.draft.photo.editing() {
                self.draft.focus = true;
            }
            for cmd in std::mem::take(&mut app.emoji_panel.media.commands) {
                app.send(cmd);
            }
            return result;
        }

        let title = match stage {
            Step::List => tr("lng_community_title", "Сообщество"),
            Step::New => tr("lng_community_create_title", "Новое сообщество"),
            Step::Visibility => tr("lng_community_visibility_title", "Отображение чата"),
            Step::Confirm => tr("lng_community_add_to", "Добавить в сообщество"),
            Step::Remove => "",
        };
        let id = egui::Id::unique(("peer-community", chat, stage));
        let mut back = false;
        let mut next = false;
        let modal = egui::Modal::new(id)
            .area(
                egui::Modal::default_area(id)
                    .constrain_to(body)
                    .anchor(Align2::CENTER_CENTER, Vec2::ZERO),
            )
            .backdrop_color(color("layerBg"))
            .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
            .show(root.ctx(), |ui| {
                ui.set_width(width);
                ui.set_max_height(max_h);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                if !title.is_empty() {
                    visibility::title(ui, title);
                }
                let room = (max_h - 54. - if title.is_empty() { 0. } else { 48. }).max(52.);
                ui.add_enabled_ui(!pending, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, true])
                        .min_scrolled_height(42.)
                        .max_height(if stage == Step::List {
                            room.min(492.)
                        } else {
                            room
                        })
                        .show(ui, |ui| {
                            next = self.content(ui, app, &subject);
                            if let Some(e) = error.as_deref() {
                                inset(ui, 8, |ui| {
                                    ui.colored_label(color("attentionButtonFg"), e);
                                });
                            }
                        });
                });
                let bar = visibility::space(ui, 54.);
                let primary = match stage {
                    Step::List => None,
                    Step::New => Some("Далее"),
                    Step::Visibility if self.draft.id.is_none() => Some("Создать"),
                    Step::Visibility => Some(tr("lng_community_add_to", "Добавить в сообщество")),
                    Step::Confirm => Some(tr("lng_community_add_confirm_add", "Добавить")),
                    Step::Remove => Some("Убрать"),
                };
                let mut right = bar.right() - 10.;
                if let Some(text) = primary {
                    let enabled = !pending && !(stage == Step::New && self.draft.photo.busy());
                    let (clicked, left) =
                        footer_button_style(ui, bar, right, text, enabled, stage == Step::Remove);
                    next |= clicked;
                    right = left - 6.;
                }
                let cancel = if stage == Step::List {
                    "Закрыть"
                } else {
                    "Отмена"
                };
                back = footer_button_style(ui, bar, right, cancel, !pending, false).0;
            });
        if !pending {
            if back || modal.should_close() {
                result = self.back();
            } else if next && stage == self.step {
                result = self.submit(subject.linked);
            }
        }
        if stage != self.step {
            *error = None;
            root.ctx().request_repaint();
        }
        result
    }

    fn content(&mut self, ui: &mut egui::Ui, app: &RAyugramApp, subject: &Subject<'_>) -> bool {
        let draft = &mut self.draft;
        match self.step {
            Step::List => {
                group::hint(ui, subject.kind.about());
                ui.add_space(6.);
                if group::row(
                    ui,
                    tr("lng_community_create", "Создать сообщество"),
                    "",
                    Icon::Blue(resource!("menu/groups_create")),
                ) {
                    *draft = Draft {
                        focus: true,
                        visible: true,
                        ..Default::default()
                    };
                    draft
                        .photo
                        .prepare(ui.ctx(), app.settings.audio.camera.clone());
                    self.step = Step::New;
                }
                ui.add_space(6.);
                if !self.peers.is_empty() {
                    divider(ui);
                    let r = visibility::space(ui, 51.);
                    ui.painter().text(
                        r.min + vec2(22., 23.),
                        Align2::LEFT_CENTER,
                        tr("lng_community_existing", "Добавить в сообщество"),
                        semibold(14.),
                        color("windowActiveTextFg"),
                    );
                    for peer in &self.peers {
                        if let Some(id) = peer.id().bare_id()
                            && group::community_row(ui, app, peer)
                        {
                            *draft = Draft {
                                id: Some(id),
                                visible: true,
                                ..Default::default()
                            };
                            self.step = Step::Visibility;
                        }
                    }
                }
            }
            Step::New => {
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 91.), Sense::hover());
                draft.photo.button(
                    ui,
                    &app.emoji_panel,
                    Rect::from_min_size(r.min + vec2(24., 10.), Vec2::splat(72.)),
                );
                let origin = r.min + vec2(123., 10.);
                let entry = Rect::from_min_max(
                    origin + vec2(0., 30.),
                    pos2(r.right() - 24., origin.y + 58.),
                );
                let response = ui.place(
                    entry,
                    egui::TextEdit::singleline(&mut draft.name)
                        .id(ui.scope_id().with("community-name"))
                        .char_limit(128)
                        .font(FontId::proportional(14.))
                        .frame(egui::Frame::NONE)
                        .margin(egui::Margin::ZERO),
                );
                crate::ui::appearance::input_menu::show(&response, &mut draft.name, 128);
                if draft.focus && !ui.is_sizing_pass() {
                    response.request_focus();
                    draft.focus = false;
                }
                if response.changed() {
                    draft.invalid = false;
                }
                let active = response.has_focus() || draft.focus;
                let fg = color(if draft.invalid {
                    "attentionButtonFg"
                } else if active {
                    "windowActiveTextFg"
                } else {
                    "windowSubTextFg"
                });
                ui.painter().text(
                    origin
                        + vec2(
                            0.,
                            if !active && draft.name.is_empty() {
                                43.
                            } else {
                                22.
                            },
                        ),
                    Align2::LEFT_CENTER,
                    tr("lng_community_create_name", "Название сообщества"),
                    FontId::proportional(if !active && draft.name.is_empty() {
                        14.
                    } else {
                        13.
                    }),
                    fg,
                );
                ui.painter().hline(
                    entry.x_range(),
                    origin.y + 59.,
                    Stroke::new(if active { 2. } else { 1. }, fg),
                );
                if response.lost_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                    && !draft.photo.busy()
                {
                    return true;
                }
                if let Some(err) = &draft.photo.error {
                    inset(ui, 6, |ui| {
                        ui.colored_label(color("attentionButtonFg"), err);
                    });
                }
            }

            Step::Visibility => {
                for (value, label, note) in [
                    (
                        true,
                        tr("lng_community_visibility_visible", "Виден"),
                        tr(
                            "lng_community_visibility_visible_about",
                            "Чат будет виден всем в сообществе.",
                        ),
                    ),
                    (
                        false,
                        tr("lng_community_visibility_hidden", "Скрыт"),
                        tr(
                            "lng_community_visibility_hidden_about",
                            "Чат будет виден только приглашённым участникам и администраторам сообщества.",
                        ),
                    ),
                ] {
                    if visibility::choice(ui, label, note, draft.visible == value) {
                        draft.visible = value;
                    }
                }
                ui.add_space(8.);
                let note = tr(
                    "lng_community_visibility_note",
                    "Эту настройку нельзя будет изменить позже.",
                );
                paragraph(ui, note, 34., 13., 18., color("windowSubTextFg"), None);
            }
            Step::Confirm => {
                paragraph(
                    ui,
                    subject.kind.confirm(),
                    24.,
                    14.,
                    22.,
                    color("windowFg"),
                    None,
                );
            }
            Step::Remove => {
                ui.add_space(22.);
                let note = tr("lng_community_remove_sure", "Убрать {group} из сообщества?");
                paragraph(
                    ui,
                    note,
                    24.,
                    14.,
                    22.,
                    color("windowFg"),
                    Some(subject.name),
                );
                ui.add_space(8.);
            }
        }
        false
    }
}

fn paragraph(
    ui: &mut egui::Ui,
    text: &str,
    margin: f32,
    size: f32,
    height: f32,
    fg: Color32,
    name: Option<&str>,
) {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = (ui.available_width() - 2. * margin).max(50.);
    let format = egui::TextFormat {
        font_id: FontId::proportional(size),
        line_height: Some(height),
        color: fg,
        ..Default::default()
    };
    if let Some((start, end)) = text.split_once("{group}")
        && let Some(peer) = name
    {
        job.append(start, 0., format.clone());
        job.append(
            peer,
            0.,
            egui::TextFormat {
                font_id: semibold(size),
                ..format.clone()
            },
        );
        job.append(end, 0., format);
    } else {
        job.append(text, 0., format);
    }
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let r = visibility::space(ui, galley.size().y);
    ui.painter().galley(r.min + vec2(margin, 0.), galley, fg);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creation_and_existing_request_have_separate_confirmation_paths() {
        let mut flow = Flow {
            step: Step::New,
            ..Default::default()
        };
        assert!(matches!(flow.submit(None), Event::Stay));
        assert!(flow.draft.invalid);
        assert_eq!(flow.step, Step::New);
        flow.draft.name = "  Example  ".into();
        assert!(matches!(flow.submit(None), Event::Stay));
        assert_eq!(flow.step, Step::Visibility);
        assert!(
            matches!(flow.submit(None),Event::Send(Community::CreateCommunity{title,visible:true,photo:None}) if title=="Example")
        );
        assert!(matches!(flow.back(), Event::Stay));
        assert_eq!(flow.draft.name, "  Example  ");
        assert!(flow.draft.focus);
        assert_eq!(flow.step, Step::New);
        assert!(matches!(flow.back(), Event::Stay));
        assert_eq!(flow.step, Step::List);
        assert!(matches!(flow.back(), Event::Back));
        let mut flow = Flow::remove(17);
        assert!(matches!(flow.submit(None), Event::Stay));
        assert!(matches!(flow.submit(Some(18)), Event::Stay));
        assert!(matches!(
            flow.submit(Some(17)),
            Event::Send(Community::Link {
                remove: true,
                community: 17,
                ..
            })
        ));
        assert!(matches!(flow.back(), Event::Back));
    }

    #[test]
    fn proposing_a_chat_to_a_community_requires_confirmation() {
        let mut flow = Flow {
            step: Step::Visibility,
            draft: Draft {
                id: Some(42),
                visible: false,
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(matches!(flow.submit(None), Event::Stay));
        assert_eq!(flow.step, Step::Confirm);
        assert!(matches!(flow.back(), Event::Stay));
        assert_eq!(flow.step, Step::Visibility);
        assert!(matches!(flow.submit(None), Event::Stay));
        assert!(matches!(flow.submit(Some(13)), Event::Stay));
        assert!(matches!(
            flow.submit(None),
            Event::Send(Community::Link {
                community: 42,
                visible: false,
                remove: false
            })
        ));
        assert!(matches!(flow.back(), Event::Stay));
        assert!(matches!(flow.back(), Event::Stay));
        assert_eq!(flow.step, Step::List);
    }
}

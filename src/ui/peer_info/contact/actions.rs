//! Contact-only controls below the public fields. Names and notes stay in
//! the editor while a nested action is open.
use super::*;
use crate::telegram::forwarding::links::Attachment;
use crate::ui::settings_profile::{birthday, photo};
use api::{Applied, Change};
use chrono::Datelike;

pub(in crate::ui::peer_info) fn shareable<'a>(
    app: &'a RAyugramApp,
    chat: &Chat,
) -> Option<&'a Details> {
    existing(app, chat)
        .or_else(|| details(app, chat))
        .filter(|d| !d.phone.is_empty())
}

fn card(data: &Details) -> Attachment {
    Attachment::Contact(grammers_tl_types::types::InputMediaContact {
        phone_number: data.phone.clone(),
        first_name: data.first.clone(),
        last_name: data.last.clone(),
        vcard: String::new(),
    })
}

pub(in crate::ui::peer_info) fn share(app: &mut RAyugramApp, chat: &Chat) {
    if let Some(d) = shareable(app, chat) {
        crate::ui::forwarding::share_profile_item(app, card(d));
    }
}

pub(in crate::ui::peer_info) struct Prompt {
    owner: (i64, u64, i64),
    edit: Change,
}

fn begin(app: &mut RAyugramApp, id: i64, edit: Change) {
    if app.peer_info.contact_pending.is_none() {
        app.peer_info.contact_action = Some(Box::new(Prompt {
            owner: (app.account.id, app.auth_generation, id),
            edit,
        }));
    }
}
pub(in crate::ui::peer_info) fn delete(app: &mut RAyugramApp, chat: &Chat) {
    if existing(app, chat).is_some() {
        begin(app, chat.id, Change::Delete);
    }
}

pub(in crate::ui::peer_info) fn changed(state: &mut State, result: Result<Page, String>) {
    state.contact_pending = None;
    let applied = match result {
        Ok(Page::ContactChanged(op)) => op,
        other => {
            let notice = Some((
                Instant::now(),
                other
                    .err()
                    .unwrap_or_else(|| "Не удалось изменить контакт".into()),
            ));
            if let Some(form) = state.contact.as_mut() {
                form.notice = notice;
            } else {
                state.contact_notice = notice;
            }
            return;
        }
    };
    if let Some(Ok(info)) = state.result.as_mut()
        && let Some(data) = info.contact.as_deref_mut()
    {
        match applied {
            Applied::Deleted => {
                data.existing = false;
                data.can_suggest = false;
                data.note = Default::default();
            }
            Applied::PersonalPhoto | Applied::ResetPhoto => {
                data.personal_photo = applied == Applied::PersonalPhoto
            }
            _ => {}
        }
    }
    match applied {
        Applied::Deleted => state.contact = None,
        Applied::SuggestedPhoto | Applied::SuggestedBirthday => {
            state.contact = None;
            state.contact_jump = true;
        }
        Applied::PersonalPhoto | Applied::ResetPhoto => {
            if let Some(form) = state.contact.as_deref_mut() {
                form.draft.personal_photo = applied == Applied::PersonalPhoto;
            }
        }
    }
}

pub(in crate::ui::peer_info) fn prompt(root: &egui::Ui, app: &mut RAyugramApp, chat: &Chat) {
    let Some(mut prompt) = app.peer_info.contact_action.take() else {
        return;
    };
    if prompt.owner != (app.account.id, app.auth_generation, chat.id) {
        return;
    }
    let Some(data) = existing(app, chat) else {
        return;
    };
    let name = if data.first.trim().is_empty() {
        &data.last
    } else {
        &data.first
    };
    let full = format!("{} {}", data.first, data.last).trim().to_owned();
    let decision = match &mut prompt.edit {
        Change::Birthday(d) if data.can_suggest && !data.birthday_set => {
            birthday::dialog(root, app.peer_info.token, d, None, false, None, true)
        }
        Change::Birthday(_) => return,
        Change::Picture { suggest: true, .. } if !data.can_suggest => return,
        edit => {
            let (question, label, delete) = match edit {
                Change::Delete => (
                    tr(
                        "lng_sure_delete_contact",
                        "Удалить {contact} из списка контактов?",
                    )
                    .replace("{contact}", &full),
                    "Удалить",
                    true,
                ),
                Change::Picture { suggest: true, .. } => (
                    format!("Предложить фото профиля пользователю {name}?"),
                    "Предложить",
                    false,
                ),
                Change::Picture { upload: None, .. } if data.personal_photo => (
                    format!("Вернуть исходную фотографию {name}?"),
                    "Вернуть",
                    false,
                ),
                Change::Picture {
                    upload: Some(_), ..
                } => (
                    format!("Установить фото для {name}? Оно будет видно только Вам."),
                    "Установить",
                    false,
                ),
                _ => return,
            };
            let modal = join::dialog(root, "profile-change-contact").show(root.ctx(), |ui| {
                let width = (crate::ui::window::body_rect(root).width() - 20.).clamp(200., 320.);
                let mut layout = egui::text::LayoutJob::simple(
                    question,
                    FontId::proportional(14.),
                    color("boxTextFg"),
                    width - 48.,
                );
                layout.sections[0].format.line_height = Some(22.);
                let text = ui.painter().layout_job(layout);
                let skip = if delete { 88. } else { 18. };
                let (r, _) =
                    ui.allocate_exact_size(vec2(width, skip + text.size().y + 66.), Sense::hover());
                if delete {
                    let avatar = Rect::from_min_size(r.min + vec2(24., 19.), vec2(48., 48.));
                    widgets::avatar(ui, avatar, app.avatar_for(chat.id), &chat.title, chat.id);
                    ui.painter().text(
                        r.min + vec2(84., 43.),
                        Align2::LEFT_CENTER,
                        tr("lng_info_delete_contact", "Удалить контакт"),
                        semibold(16.),
                        color("boxTitleFg"),
                    );
                }
                ui.painter()
                    .galley(r.min + vec2(24., skip), text, color("boxTextFg"));
                let bar = Rect::from_min_max(r.left_bottom() - vec2(0., 54.), r.max);
                let (ok, left) = channel_settings::footer_button_style(
                    ui,
                    bar,
                    r.right() - 10.,
                    label,
                    true,
                    delete,
                );
                let cancel =
                    channel_settings::modal_footer_button(ui, bar, left - 6., "Отмена", true).0;
                if ok {
                    birthday::Decision::Save
                } else if cancel {
                    birthday::Decision::Cancel
                } else {
                    birthday::Decision::Wait
                }
            });
            if modal.should_close() {
                birthday::Decision::Cancel
            } else {
                modal.inner
            }
        }
    };
    match decision {
        birthday::Decision::Save => request(
            app,
            chat.id,
            Request::ContactChange(chat.id, Box::new(prompt.edit)),
        ),
        birthday::Decision::Wait => app.peer_info.contact_action = Some(prompt),
        _ => root.ctx().request_repaint(),
    }
}

#[derive(Default)]
pub(super) struct Tools {
    pickers: [photo::State; 2],
    animation: [Option<Instant>; 2],
}

impl Tools {
    pub fn hint(ui: &egui::Ui, d: &Details, width: f32) -> Option<Label> {
        d.existing.then(|| {
            let name = d.first.trim();
            let name = if name.is_empty() { "…" } else { name };
            paragraph(
                ui,
                format!("Вы можете заменить фотографию {name} другой по своему выбору. Она будет видна только Вам."),
                width - 44.,
            )
        })
    }

    pub fn height(d: &Details, hint: Option<&Label>) -> f32 {
        let Some(hint) = hint else { return 0. };
        let rows = 2
            + usize::from(d.can_suggest)
            + usize::from(d.can_suggest && !d.birthday_set)
            + usize::from(d.personal_photo);
        // Photo and delete rows, four AddSkip regions and a wrapped
        // AddDividerText. The bottom separator meets the fixed footer.
        rows as f32 * 40. + 4. * 6. + 24. + hint.size().y - 1.
    }
    pub fn active(&self) -> bool {
        self.pickers.iter().any(photo::State::active)
    }
    pub fn overlay(&mut self, root: &egui::Ui, app: &mut RAyugramApp, chat: &Chat) -> bool {
        for (i, picker) in self.pickers.iter_mut().enumerate() {
            if !picker.active() {
                continue;
            }
            if let Some(upload) = picker.contact_overlay(root, app) {
                begin(
                    app,
                    chat.id,
                    Change::Picture {
                        suggest: i == 0,
                        upload: Some(upload),
                    },
                );
            }
            return true;
        }
        false
    }
    pub fn paint(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut RAyugramApp,
        data: &Details,
        at: Pos2,
        layout: &Layout,
    ) {
        let Some(label) = &layout.hint else {
            return;
        };
        let width = layout.width;
        let name = if data.first.trim().is_empty() {
            "…"
        } else {
            data.first.trim()
        };
        let mut y = at.y + 6.;
        let row = |ui: &egui::Ui, id: &'static str, label: &str, danger: bool, y: &mut f32| {
            let r = Rect::from_min_size(pos2(at.x, *y), vec2(width, 40.));
            *y += 40.;
            let hit = ui
                .interact(r, ui.scope_id().with(id), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if hit.hovered() {
                ui.painter().rect_filled(r, 0., color("windowBgOver"));
            }
            crate::ui::appearance::paint_left_elided(
                ui,
                r,
                label,
                FontId::proportional(14.),
                color(if danger {
                    "attentionButtonFg"
                } else {
                    "lightButtonFg"
                }),
                r.left() + if danger { 22. } else { 60. },
                r.right() - 18.,
            );
            hit
        };
        if data.can_suggest && !data.birthday_set {
            let hit = row(
                ui,
                "contact-birthday",
                "Предложить дату рождения",
                false,
                &mut y,
            );
            let tex = assets::load_svg_mask(
                ui.ctx(),
                "birthday-add",
                include_bytes!(
                    "../../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/settings/birthday_add.svg"
                ),
                22,
            );
            assets::paint_icon(
                ui.painter(),
                &tex,
                Rect::from_center_size(hit.rect.left_center() + vec2(32., 0.), Vec2::splat(22.)),
                color("lightButtonFg"),
            );
            if hit.clicked() {
                let date = chrono::Local::now();
                begin(
                    app,
                    data.user,
                    Change::Birthday(profile::UserBirthday {
                        day: date.day() as i32,
                        month: date.month() as i32,
                        year: None,
                    }),
                );
            }
        }
        for i in 0..2 {
            if i == 0 && !data.can_suggest {
                continue;
            }
            let text = if i == 0 {
                format!("Предложить фото {name}")
            } else {
                format!("Установить фото для {name}")
            };
            let hit = row(
                ui,
                if i == 0 { "offer-photo" } else { "set-photo" },
                &text,
                false,
                &mut y,
            );
            self.pickers[i].contact_button(&hit, app);
            if hit.clicked() {
                self.animation[i] = Some(Instant::now());
            }
            let elapsed = self.animation[i].map_or(-1., |at| at.elapsed().as_secs_f64());
            let bytes: &'static [u8] = if i == 0 {
                include_bytes!(
                    "../../../../.upstream/AyuGramDesktop/Telegram/Resources/animations/photo_suggest_icon.tgs"
                )
            } else {
                include_bytes!(
                    "../../../../.upstream/AyuGramDesktop/Telegram/Resources/animations/camera_outline.tgs"
                )
            };
            crate::ui::dialog_quick::animation::draw_asset(
                ui.painter(),
                bytes,
                Rect::from_center_size(hit.rect.left_center() + vec2(32., 0.), Vec2::splat(44.)),
                elapsed,
                None,
                color("lightButtonFg"),
            );
        }
        if data.personal_photo {
            let hit = row(
                ui,
                "reset-contact-photo",
                "Вернуть исходное фото",
                false,
                &mut y,
            );
            widgets::avatar(
                ui,
                Rect::from_center_size(hit.rect.left_center() + vec2(32., 0.), Vec2::splat(22.)),
                app.avatar_for(data.user),
                name,
                data.user,
            );
            if hit.clicked() {
                begin(
                    app,
                    data.user,
                    Change::Picture {
                        suggest: false,
                        upload: None,
                    },
                );
            }
        }
        let hint = Rect::from_min_size(pos2(at.x, y + 6.), vec2(width, 24. + label.size().y));
        crate::ui::appearance::paint_divider(ui, hint);
        ui.painter().galley(
            hint.min + vec2(22., 9.),
            label.clone(),
            color("windowSubTextFg"),
        );
        y = hint.bottom() + 6.;
        if row(ui, "delete-contact", "Удалить контакт", true, &mut y).clicked() {
            begin(app, data.user, Change::Delete);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sharing_ignores_private_note() {
        let details = Details {
            first: "Test".into(),
            phone: "123".into(),
            note: crate::text::entities::TextWithEntities::plain("private"),
            ..Default::default()
        };
        let Attachment::Contact(c) = card(&details) else {
            panic!()
        };
        assert_eq!(
            (c.first_name.as_str(), c.phone_number.as_str()),
            ("Test", "123")
        );
        assert!(c.vcard.is_empty());
    }
}

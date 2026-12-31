use super::*;

#[derive(Default)]
enum Decision {
    #[default]
    Stay,
    Cancel,
    Confirm,
    More(i32),
}
pub(in crate::ui::channel_settings::archive) fn show(
    root: &egui::Ui,
    app: &mut App,
    panel: &mut Panel,
    body: Rect,
    id: egui::Id,
) {
    let busy = panel.pending.is_some();
    let chat = panel.chat;
    let albums = &mut panel.archive.albums;
    let picking = albums.picker.is_some();
    let id = id.with(("album-editor", picking, albums.delete));
    let w = if picking { 364_f32 } else { 320_f32 }.min((body.width() - 16.).max(128.));
    let had_popup = egui::Popup::is_any_open(root.ctx());
    let modal = egui::Modal::new(id)
        .area(
            egui::Modal::default_area(id)
                .constrain_to(body)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO),
        )
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(root.ctx(), |ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            if let Some(picker) = &mut albums.picker {
                return pick(ui, app, chat, picker, busy, body.height());
            }
            if let Some(name) = &mut albums.name {
                return edit_name(ui, name, busy);
            }
            if albums.limit {
                header(ui, tr("lng_stories_album_limit_title", "Достигнут лимит"));
                history_menu::confirmation_text(
                    ui,
                    tr(
                        "lng_stories_album_limit_text",
                        "Чтобы добавить новый альбом, удалите один из существующих.",
                    ),
                );
                if history_menu::footer(ui, tr("lng_box_ok", "ОК"), false, false, false, true).0 {
                    return Decision::Cancel;
                }
            } else if albums.delete.is_some() {
                history_menu::confirmation_text(
                    ui,
                    tr(
                        "lng_stories_album_delete_sure",
                        "Вы уверены, что хотите удалить этот альбом?",
                    ),
                );
                let (yes, no, _) = history_menu::footer(
                    ui,
                    tr("lng_stories_album_delete_button", "Удалить"),
                    true,
                    true,
                    false,
                    !busy,
                );
                if yes {
                    return Decision::Confirm;
                }
                if no {
                    return Decision::Cancel;
                }
            }
            Decision::Stay
        });
    let decision = if !had_popup && modal.should_close() {
        Decision::Cancel
    } else {
        modal.inner
    };
    match decision {
        Decision::Cancel if !albums.pending => {
            if albums.picker.is_some() {
                panel.pending = None;
            }
            albums.delete = None;
            albums.name = None;
            albums.picker = None;
            albums.limit = false;
        }
        Decision::More(offset) if !busy => {
            super::super::super::send(app, panel, Request::Stories(offset))
        }
        Decision::Confirm if !busy => {
            let edit = if let Some(name) = &albums.name {
                let title = name.text.trim().to_owned();
                Some(if name.id == 0 {
                    Edit::Create(title)
                } else {
                    Edit::Rename(name.id, title)
                })
            } else if let Some(picker) = &albums.picker {
                picker.changes()
            } else {
                albums.delete.map(Edit::Delete)
            };
            if let Some(edit) = edit {
                save(app, panel, edit);
            } else {
                albums.picker = None;
            }
        }
        _ => {}
    }
}
fn header(ui: &mut egui::Ui, text: &str) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
    ui.painter().text(
        r.left_center() + vec2(24., 0.),
        Align2::LEFT_CENTER,
        text,
        semibold(16.),
        color("boxTitleFg"),
    );
    r
}
fn edit_name(ui: &mut egui::Ui, name: &mut Name, busy: bool) -> Decision {
    let create = name.id == 0;
    let width = ui.available_width();
    header(
        ui,
        if create {
            tr("lng_stories_album_new_title", "Новый альбом")
        } else {
            tr("lng_stories_album_edit", "Изменить название")
        },
    );
    if create {
        let hint = tr(
            "lng_stories_album_new_text",
            "Придумайте название для альбома и добавьте свои истории.",
        );
        let ink = color("boxTextFg");
        let label =
            history_menu::text_layout(ui, hint, FontId::proportional(13.), ink, width - 48., 18.);
        let (r, _) = ui.allocate_exact_size(vec2(width, label.size().y), Sense::hover());
        ui.painter().galley(r.min + vec2(24., 0.), label, ink);
    }
    let (box_rect, _) = ui.allocate_exact_size(vec2(width, 36.), Sense::hover());
    let line = box_rect.shrink2(vec2(24., 0.));
    let mut field = ui.new_child(egui::UiBuilder::new().max_rect(line.shrink2(vec2(2., 8.))));
    let out = egui::TextEdit::singleline(&mut name.text)
        .id(ui.scope_id().with(("album-name", name.id)))
        .frame(egui::Frame::NONE)
        .font(FontId::proportional(14.))
        .hint_text(tr("lng_stories_album_new_ph", "Название"))
        .char_limit(24)
        .margin(egui::Margin::ZERO)
        .desired_width(field.available_width() - 20.)
        .show(&mut field);
    let response = &out.response;
    if name.focus {
        response.request_focus();
        if !ui.is_sizing_pass() && !ui.input(|i| i.pointer.any_click()) {
            name.focus = false;
        }
    }
    let pasted = crate::ui::appearance::input_menu::show(response, &mut name.text, 24);
    if response.changed() || pasted {
        name.error = false;
        let mut units = 0;
        name.text = name
            .text
            .chars()
            .take_while(|ch| {
                units += ch.len_utf16();
                units <= 24
            })
            .collect();
    }
    let left = 12 - name.text.encode_utf16().count() as i32;
    if left < 4 {
        ui.painter().text(
            line.right_center(),
            Align2::RIGHT_CENTER,
            left.to_string(),
            FontId::proportional(12.),
            color(if left < 0 {
                "attentionButtonFg"
            } else {
                "windowSubTextFg"
            }),
        );
    }
    let ink = color(if name.error {
        "attentionButtonFg"
    } else if response.has_focus() {
        "activeButtonBg"
    } else {
        "windowSubTextFg"
    });
    ui.painter().hline(
        line.x_range(),
        line.bottom() - 1.,
        (
            if response.has_focus() || name.error {
                2.
            } else {
                1.
            },
            ink,
        ),
    );
    let enter = response.lost_focus()
        && ui.input(|i| i.key_pressed(egui::Key::Enter))
        && !egui::Popup::is_any_open(ui.ctx());
    let (ok, cancel, _) = history_menu::footer(
        ui,
        if create {
            tr("lng_stories_album_new_create", "Создать")
        } else {
            tr("lng_settings_save", "Сохранить")
        },
        false,
        true,
        false,
        !busy,
    );
    if cancel {
        return Decision::Cancel;
    }
    if (ok || enter) && !busy {
        if api::valid_title(&name.text) {
            return Decision::Confirm;
        }
        name.error = true;
        response.request_focus();
    }
    Decision::Stay
}
fn pick(
    ui: &mut egui::Ui,
    app: &mut App,
    chat: i64,
    picker: &mut Picker,
    busy: bool,
    height: f32,
) -> Decision {
    let r = header(ui, tr("lng_stories_album_add_title", "Добавить истории"));
    let close = Rect::from_min_size(r.right_top() - vec2(48., 0.), Vec2::splat(48.));
    if ayu_settings::header_button(
        ui,
        close,
        "Закрыть",
        "album-choose-close",
        4.,
        Vec2::splat(32.),
        resource!("info/info_close"),
        false,
    )
    .clicked()
    {
        return Decision::Cancel;
    }
    let mut event = Event::None;
    let mut want = 0..0;
    let mut result = Decision::Stay;
    let out = scroll::vertical(ui, ui.scope_id().with("album-items"), false)
        .min_scrolled_height(52.)
        .max_height((height - 134.).max(72.))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if !picker.grid.rows.is_empty() {
                want = grid::show(ui, app, &mut picker.grid, busy, &mut event);
            } else if busy {
                ui.vertical_centered(|ui| {
                    ui.add_space(12.);
                    ui.spinner();
                    ui.add_space(12.);
                });
            }
            if let Some(error) = &picker.error {
                ui.vertical_centered(|ui| {
                    ui.label(error);
                    if ui.link("Повторить").clicked() {
                        result = Decision::More(picker.grid.next.unwrap_or(0));
                    }
                });
            }
        });
    scroll::overlay(ui, &out, scroll::Kind::Dialogs);
    if let Event::Open(id) | Event::Select(id) = event {
        picker.grid.toggle(id);
    }
    picker.grid.preload(app, chat, want);
    let add = matches!(picker.changes(),Some(Edit::Items{remove,..}) if remove.is_empty());
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 66.), Sense::hover());
    if button(
        ui,
        r.shrink2(vec2(16., 12.)),
        if add {
            tr("lng_stories_album_add_button", "Добавить истории")
        } else {
            tr("lng_settings_save", "Сохранить")
        },
        false,
    ) && !busy
    {
        return Decision::Confirm;
    }
    if !busy
        && picker.error.is_none()
        && let Some(next) = picker.grid.next
        && out.state.clamped_offset().y + 2. * out.inner_rect.height() >= out.content_size.y
    {
        return Decision::More(next);
    }
    result
}

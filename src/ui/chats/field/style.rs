//! api_compose_with_ai.cpp's in-place shortcut. The server sees just the
//! selected rich range. A response is valid only for that unmodified draft.
use super::*;
use crate::telegram::extras::{
    Request,
    style::{Apply, Outcome},
};
use crate::ui::{
    assets, channel_tools::resource, extras, history_menu, language::key_text, shortcuts,
};
use std::time::Instant;

pub(super) struct Pending {
    token: u64,
    snapshot: Snapshot,
    slug: String,
    outcome: Option<Outcome>,
}
fn notice(app: &mut App, message: &str) {
    app.status_notice = Some((message.to_owned(), Instant::now()));
}
pub(in crate::ui) fn shortcut(ui: &Ui, app: &mut App) -> bool {
    let Some(chat) = app.selected_chat else {
        return false;
    };
    let target = super::super::planned::Target::new(app, chat);
    if !target.can_send(app)
        || app.field_editor.active()
        || app.field_editor.target.as_ref() != Some(&Target::new(app, chat))
    {
        return false;
    }
    let slug = app.settings.ai_apply_tone_slug.clone();
    if slug.is_empty() {
        notice(
            app,
            &key_text(
                "lng_ai_compose_apply_unbound",
                "С этим сочетанием клавиш не связан стиль. Откройте стиль и выберите «Применять с помощью сочетания клавиш».",
            ),
        );
        return true;
    }
    let text = app.composer_draft(chat);
    let mut draft = app
        .composer_emoji
        .get(&(chat, app.composer_format_topic(chat)))
        .cloned()
        .unwrap_or_default();
    draft.update(text);
    let snapshot = Snapshot {
        draft,
        cursor: cursor(ui, super::super::compose_field_id(chat), text),
    };
    let part = if snapshot.cursor.is_empty() {
        snapshot
            .draft
            .selection(Utf16Range::new(0, utf16_len(text)))
    } else {
        snapshot.draft.selection(snapshot.range())
    };
    let Some(part) = part.filter(|part| !part.text.is_empty()) else {
        notice(
            app,
            &key_text("lng_ai_compose_apply_empty", "Сначала введите текст."),
        );
        return true;
    };
    if app.field_editor.styled.as_ref().is_some_and(|p| {
        p.slug == slug && p.snapshot == snapshot && p.snapshot.range() == snapshot.range()
    }) {
        return true;
    }
    let token = app.next_request_id();
    let cached = extras::bound_style(app, &slug);
    app.field_editor.styled = Some(Pending {
        token,
        snapshot,
        slug: slug.clone(),
        outcome: None,
    });
    extras::request(
        app,
        Request::ApplyStyle(Apply {
            generation: app.auth_generation,
            token,
            slug,
            part,
            cached,
        }),
    );
    true
}
pub(in crate::ui) fn receive(app: &mut App, token: u64, result: Outcome) {
    let mut result = Some(result);
    let mut deliver = |app: &mut App| {
        if let Some(p) = app.field_editor.styled.as_mut()
            && p.token == token
            && result.is_some()
        {
            p.outcome = result.take();
            app.context.request_repaint();
        }
    };
    deliver(app);
    app.for_each_child(deliver);
}
pub(super) fn take_result(app: &mut App, state: &mut State, snap: &Snapshot) -> Option<Snapshot> {
    let pending = state.styled.as_ref()?;
    if pending.snapshot != *snap || pending.slug != app.settings.ai_apply_tone_slug {
        state.styled = None;
        return None;
    }
    if pending.outcome.is_none() || state.active() || state.restore.is_some() {
        return None;
    }
    let p = state.styled.take()?;
    let output = match p.outcome? {
        Ok(result) if !result.text.is_empty() && result.validate().is_ok() => result,
        Ok(_) => return None,
        Err(e) => {
            if matches!(
                e.as_str(),
                "AICOMPOSE_TONE_SLUG_INVALID" | "AICOMPOSE_TONE_INVALID" | "TONE_NOT_FOUND"
            ) {
                bind(app, String::new());
                notice(
                    app,
                    &key_text(
                        "lng_ai_compose_tone_invalid",
                        "Стиль удалён или ссылка недействительна.",
                    ),
                );
            } else {
                notice(app, &e);
            }
            return None;
        }
    };
    let mut result = p.snapshot;
    let range = result.range();
    if result.cursor.is_empty() {
        result.draft = DraftEmoji::from_rich(&output);
        let map = Utf16Map::new(result.draft.text());
        let mut pos = range.offset.min(map.utf16_len());
        if map.utf16_to_utf8(pos).is_err() {
            pos = pos.saturating_sub(1);
        }
        result.select(Utf16Range::new(pos, 0));
    } else {
        result.replace(range, output);
    }
    Some(result)
}
fn bind(app: &mut App, slug: String) {
    app.settings.ai_apply_tone_slug = slug;
    app.settings_save_after = Some(Instant::now() + std::time::Duration::from_millis(500));
}

// compose_ai_box.cpp: only named, non-default styles have a stable binding.
pub(in crate::ui) fn context(
    ui: &Ui,
    app: &mut App,
    key: Id,
    requested: Option<(String, egui::Pos2)>,
) {
    let id = key.with("ai-bind-style");
    if let Some(binding) = requested {
        ui.data_mut(|d| d.insert_temp(id, binding));
        egui::Popup::open_id(ui.ctx(), id);
    }
    if !egui::Popup::is_id_open(ui.ctx(), id) {
        return;
    }
    let Some((slug, at)) = ui.data(|d| d.get_temp::<(String, egui::Pos2)>(id)) else {
        return;
    };
    let key = shortcuts::ai_key(app);
    let label = key.as_ref().map_or_else(
        || {
            key_text(
                "lng_ai_compose_bind_set_hotkey_short",
                "Назначить сочетание клавиш…",
            )
            .into_owned()
        },
        |key| {
            key_text(
                "lng_ai_compose_bind_use_hotkey",
                "Применять с помощью {keys}",
            )
            .replace("{keys}", key)
        },
    );
    let bounds = ui.ctx().content_rect();
    let width = (ui
        .painter()
        .layout_no_wrap(
            label.clone(),
            egui::FontId::proportional(13.),
            color("windowFg"),
        )
        .size()
        .x
        + 71.)
        .ceil()
        .clamp(156., 360.)
        .min(bounds.width());
    let pos = egui::pos2(
        if at.x + width + 5. <= bounds.right() {
            at.x + 5.
        } else {
            (at.x - width - 5.).max(bounds.left())
        },
        at.y.min(bounds.bottom() - 44.).max(bounds.top()),
    );
    egui::Popup::new(id, ui.ctx().clone(), pos, ui.layer_id())
        .open_memory(None)
        .align_alternatives(&[])
        .frame(history_menu::history_popup_frame())
        .style(history_menu::menu_style)
        .show(|ui| {
            ui.set_width(width);
            let checked = app.settings.ai_apply_tone_slug == slug;
            let icon = if key.is_none() {
                Some(assets::load_adaptive_mask(
                    ui.ctx(),
                    "assign-hotkey",
                    resource!("menu/shortcut"),
                ))
            } else if checked {
                Some(assets::load_adaptive_mask(
                    ui.ctx(),
                    "active-hotkey",
                    resource!("player/player_check"),
                ))
            } else {
                None
            };
            let b = crate::ui::chats::menu_row_with_padding(
                ui,
                icon.as_ref(),
                &label,
                color("windowFg"),
                13.,
            );
            if b.clicked() || b.secondary_clicked() {
                if key.is_some() {
                    bind(app, if checked { String::new() } else { slug });
                } else {
                    ui.close();
                    shortcuts::edit_ai_key(app);
                }
            }
        });
}

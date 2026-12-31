use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, FontId, Rect, Sense, vec2};
use grammers_tl_types::enums::{Document, DocumentAttribute};

use crate::{
    telegram::store_settings::Introduction,
    ui::{
        appearance::{divider_bar, divider_text, no_icon_settings_row},
        theme::{color, semibold},
    },
};

use super::{Query, RAyugramApp, Request, field, load_or_retry, request, show_error};

pub struct Draft {
    value: Introduction,
    picker: Option<Option<(i64, i64, String)>>,
    texture: Option<egui::TextureHandle>,
    frame: Option<usize>,
    started: Instant,
}

impl Draft {
    pub fn new(value: Introduction) -> Self {
        Self {
            value,
            picker: None,
            texture: None,
            frame: None,
            started: Instant::now(),
        }
    }

    pub fn save(self, app: &mut RAyugramApp) {
        if app
            .store_settings
            .business
            .as_ref()
            .is_some_and(|data| data.intro != self.value)
        {
            request(app, Query::Business, Request::SaveBusiness(self.value));
        }
    }
}

pub(super) fn show(ui: &mut egui::Ui, app: &mut RAyugramApp, draft: &mut Draft) {
    let key = draft
        .value
        .sticker
        .as_ref()
        .and_then(|document| match document {
            Document::Document(doc) => Some(doc.id),
            _ => None,
        });
    let query = Query::BusinessIntroSticker(key);
    if app.store_settings.intro_requested != Some(key) {
        app.store_settings.intro_requested = Some(key);
        app.store_settings.intro_sticker = None;
        draft.frame = None;
        draft.texture = None;
        app.store_settings.error.remove(&query);
        request(
            app,
            query,
            Request::BusinessIntroSticker(draft.value.sticker.clone()),
        );
    }
    let width = ui.available_width();
    let bubble_width = width.min(224.);
    let title = if draft.value.title.is_empty() {
        "Здесь пока нет сообщений"
    } else {
        &draft.value.title
    };
    let about = if draft.value.description.is_empty() {
        "Отправьте сообщение или нажмите на стикер, чтобы поздороваться."
    } else {
        &draft.value.description
    };
    let label = |text: &str, font| {
        let mut job = egui::text::LayoutJob::simple(
            text.into(),
            font,
            color("windowFg"),
            (bubble_width - 32.).max(1.),
        );
        job.halign = egui::Align::Center;
        ui.painter().layout_job(job)
    };
    let title = label(title, semibold(13.));
    let about = label(about, FontId::proportional(13.));
    let bubble_height = 16. + title.size().y + 5. + about.size().y + 8. + 96. + 16.;
    let (area, _) = ui.allocate_exact_size(vec2(width, bubble_height + 26.), Sense::hover());
    crate::ui::appearance::paint_wallpaper(ui, &app.appearance, &app.assets.background, area, 0.);
    let bubble = Rect::from_center_size(area.center(), vec2(bubble_width, bubble_height));
    ui.painter().rect_filled(bubble, 18, color("msgServiceBg"));
    let text_top = bubble.center_top() + vec2(0., 16.);
    let about_top = text_top + vec2(0., title.size().y + 5.);
    let sticker_top = about_top + vec2(0., about.size().y + 8.);
    ui.painter().galley(text_top, title, Color32::PLACEHOLDER);
    ui.painter().galley(about_top, about, Color32::PLACEHOLDER);
    if let Some(sticker) = &app.store_settings.intro_sticker
        && ui.is_rect_visible(area)
        && !sticker.frames.is_empty()
    {
        if draft.frame.is_none() {
            draft.started = Instant::now();
        }
        let animate =
            ui.input(|input| input.focused) && crate::ui::power::effective(ui.ctx()).interface;
        let elapsed = draft.started.elapsed();
        let time = if animate && !sticker.duration.is_zero() {
            Duration::from_millis(
                (elapsed.as_millis() % sticker.duration.as_millis().max(1)) as u64,
            )
        } else {
            Duration::ZERO
        };
        let frame = sticker
            .deadlines
            .partition_point(|end| *end <= time)
            .min(sticker.frames.len() - 1);
        if draft.frame != Some(frame) {
            let pixels = &sticker.frames[frame];
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [pixels.width() as usize, pixels.height() as usize],
                pixels.as_raw(),
            );
            if let Some(texture) = &mut draft.texture {
                texture.set(image, egui::TextureOptions::LINEAR);
            } else {
                draft.texture = Some(ui.ctx().load_texture(
                    "business-intro-sticker",
                    image,
                    egui::TextureOptions::LINEAR,
                ));
            }
            draft.frame = Some(frame);
        }
        if let Some(texture) = &draft.texture {
            let size = texture.size_vec2();
            let size = size * (96. / size.x.max(size.y));
            crate::ui::paint_icon(
                ui.painter(),
                texture,
                Rect::from_center_size(sticker_top + vec2(0., 48.), size),
                Color32::WHITE,
            );
        }
        if animate && sticker.frames.len() > 1 {
            ui.ctx().request_repaint_after(
                sticker.deadlines[frame]
                    .saturating_sub(time)
                    .max(Duration::from_millis(1)),
            );
        }
    } else if app.store_settings.error.contains_key(&query) {
        load_or_retry(
            ui,
            app,
            query,
            Request::BusinessIntroSticker(draft.value.sticker.clone()),
        );
    }
    let enabled = !app.store_settings.pending.contains_key(&Query::Business);
    ui.add_space(6.);
    ui.add_enabled_ui(enabled, |ui| {
        field(ui, &mut draft.value.title, "Заголовок", 32, false);
        ui.add_space(3.);
        field(ui, &mut draft.value.description, "Сообщение", 70, true);
    });
    let sticker = draft.value.sticker.as_ref().and_then(emoji);
    if no_icon_settings_row(ui, "Стикер", sticker.or(Some("Случайный стикер")), enabled).clicked()
    {
        draft.picker = Some(None);
    }
    divider_text(
        ui,
        "Вы можете изменить текст и стикер на странице пустого чата с Вами. Собеседник увидит их перед отправкой первого сообщения.",
    );
    if draft.value != Introduction::default()
        && no_icon_settings_row(ui, "Вернуть по умолчанию", None, enabled).clicked()
    {
        draft.value = Introduction::default();
    }
    show_error(ui, app, Query::Business);
    if let Some(mut picker) = draft.picker.take()
        && choose_sticker(ui, app, draft, &mut picker)
    {
        draft.picker = Some(picker);
    }
}

fn emoji(document: &Document) -> Option<&str> {
    let Document::Document(doc) = document else {
        return None;
    };
    doc.attributes.iter().find_map(|attr| match attr {
        DocumentAttribute::Sticker(sticker) if !sticker.alt.is_empty() => {
            Some(sticker.alt.as_str())
        }
        _ => None,
    })
}

fn choose_sticker(
    ui: &egui::Ui,
    app: &mut RAyugramApp,
    draft: &mut Draft,
    picker: &mut Option<(i64, i64, String)>,
) -> bool {
    let modal = egui::Modal::new(egui::Id::unique("business-intro-sticker-picker"))
        .frame(
            egui::Frame::new()
                .fill(color("boxBg"))
                .corner_radius(6)
                .inner_margin(12),
        )
        .show(ui.ctx(), |ui| {
            ui.set_width(340.);
            let max_height = (ui.ctx().content_rect().height() - 130.).clamp(100., 380.);
            ui.heading(picker.as_ref().map_or("Выберите стикер", |(_, _, title)| {
                title.as_str()
            }));
            if let Some((id, access_hash, _)) = picker {
                let query = Query::BusinessIntroSet(*id);
                if let Some((_, items)) = app
                    .store_settings
                    .intro_set
                    .as_ref()
                    .filter(|(set, _)| set == id)
                {
                    egui::ScrollArea::vertical()
                        .max_height(max_height)
                        .show(ui, |ui| {
                            for (index, document) in
                                items.iter().filter(|doc| emoji(doc).is_some()).enumerate()
                            {
                                if no_icon_settings_row(
                                    ui,
                                    &format!(
                                        "{}  Стикер {}",
                                        emoji(document).unwrap_or_default(),
                                        index + 1
                                    ),
                                    None,
                                    true,
                                )
                                .clicked()
                                {
                                    draft.value.sticker = Some(document.clone());
                                    ui.close();
                                }
                            }
                        });
                } else {
                    load_or_retry(
                        ui,
                        app,
                        query,
                        Request::BusinessIntroSet {
                            id: *id,
                            access_hash: *access_hash,
                        },
                    );
                }
                if ui.link("Все наборы").clicked() {
                    *picker = None;
                }
            } else {
                if no_icon_settings_row(ui, "Случайный стикер", None, true).clicked()
                {
                    draft.value.sticker = None;
                    ui.close();
                }
                divider_bar(ui);
                if let Some(sets) = &app.store_settings.intro_sets {
                    egui::ScrollArea::vertical()
                        .max_height(max_height)
                        .show(ui, |ui| {
                            for set in sets {
                                if no_icon_settings_row(ui, &set.title, None, true).clicked() {
                                    *picker = Some((set.id, set.access_hash, set.title.clone()));
                                }
                            }
                        });
                } else {
                    load_or_retry(
                        ui,
                        app,
                        Query::BusinessIntroSets,
                        Request::BusinessIntroSets,
                    );
                }
            }
            if ui.link("Закрыть").clicked() {
                ui.close();
            }
        });
    !modal.should_close()
}

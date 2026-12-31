use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Vec2};

use crate::{
    media::presentation::geo::{GeoPoint, MAP_HEIGHT, MAP_WIDTH},
    telegram::store_settings::{Business, LocationChange},
};

use super::{
    Query, RAyugramApp, Request, masks,
    picker::{self, Outcome, Picker},
    request,
};
use crate::ui::{
    appearance::{divider_bar, toggle_source_row},
    assets, paint_icon,
    theme::color,
};

pub struct Draft {
    address: String,
    point: Option<GeoPoint>,
    picker: Option<Picker>,
}

impl Draft {
    pub fn new(data: &Business) -> Self {
        Self {
            address: data.address.clone(),
            point: data.point,
            picker: None,
        }
    }

    pub fn save(self, app: &mut RAyugramApp) {
        let Some(data) = &app.store_settings.business else {
            return;
        };
        let location = match (data.point, self.point) {
            (old, current) if old == current => LocationChange::Keep,
            (_, Some(point)) => LocationChange::Set(point),
            (_, None) => LocationChange::Clear,
        };
        if data.address != self.address.trim() || !matches!(location, LocationChange::Keep) {
            request(
                app,
                Query::Business,
                Request::SaveBusinessAddress {
                    address: self.address,
                    location,
                },
            );
        }
    }
}

pub(super) fn show(ui: &mut egui::Ui, app: &mut RAyugramApp, draft: &mut Draft) {
    let width = ui.available_width();
    super::header::show(
        ui,
        &mut app.store_settings.business_header,
        super::header::Art::Location,
        "Адрес и точка на карте в Вашем профиле.",
    );

    let text_width = (width - 44.0).max(140.0);
    let address_layout = ui.painter().layout(
        draft.address.clone(),
        FontId::proportional(13.0),
        color("windowFg"),
        text_width,
    );
    let height = address_layout.rows.len().clamp(1, 6) as f32 * 18.0 + 16.0;
    let (row, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let field = row.shrink2(egui::vec2(22.0, 7.0));
    ui.put(
        field,
        egui::TextEdit::multiline(&mut draft.address)
            .desired_width(text_width)
            .desired_rows(1)
            .margin(egui::Margin::ZERO)
            .hint_text("Адрес")
            .font(FontId::proportional(13.0))
            .char_limit(128)
            .frame(egui::Frame::NONE),
    );
    divider_bar(ui);
    ui.add_space(6.0);
    let mut show_map = draft.point.is_some();
    if toggle_source_row(
        ui,
        masks!("menu/payment_address")[0],
        "Показать на карте",
        &mut show_map,
        true,
    ) {
        if show_map {
            draft.picker = Some(Picker::new(draft.point));
        } else {
            draft.point = None;
        }
    }
    if let Some(point) = draft.point {
        ui.add_space(6.0);
        if map_preview(ui, app, point).clicked() {
            draft.picker = Some(Picker::new(Some(point)));
        }
        ui.add_space(6.0);
    }
    if let Some(mut draft_picker) = draft.picker.take() {
        match picker::show(ui, app, &mut draft_picker) {
            Outcome::Open => draft.picker = Some(draft_picker),
            Outcome::Close => release_picker(app),
            Outcome::Pick(point, address) => {
                draft.point = Some(point);
                if let Some(address) = address.filter(|address| !address.is_empty()) {
                    draft.address = address.chars().take(128).collect();
                } else if draft.address.trim().is_empty() {
                    draft.address = format!("({:.6}, {:.6})", point.latitude(), point.longitude());
                }
                release_picker(app);
            }
        }
    }
}

pub(super) fn release_picker(app: &mut RAyugramApp) {
    app.store_settings.picker_map = None;
    app.store_settings.business_venues = None;
    app.store_settings.business_map_address = None;
    app.store_settings.pending.retain(|query, _| {
        !matches!(
            query,
            Query::PickerMap(_) | Query::BusinessVenues(_) | Query::BusinessMapAddress(_)
        )
    });
    app.store_settings.error.retain(|query, _| {
        !matches!(
            query,
            Query::PickerMap(_) | Query::BusinessVenues(_) | Query::BusinessMapAddress(_)
        )
    });
}

fn map_preview(ui: &mut egui::Ui, app: &mut RAyugramApp, point: GeoPoint) -> egui::Response {
    let width = ui.available_width().min(MAP_WIDTH as f32);
    let height = width * MAP_HEIGHT as f32 / MAP_WIDTH as f32;
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let rect = Rect::from_center_size(row.center(), Vec2::new(width, height));
    let response = ui
        .interact(rect, ui.make_persistent_id("business-map"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if let Some((_, image)) = app
        .store_settings
        .business_map
        .as_ref()
        .filter(|(loaded, _)| *loaded == point)
    {
        let id = egui::Id::unique("business-map-texture");
        let texture = ui
            .data(|data| data.get_temp::<(GeoPoint, egui::TextureHandle)>(id))
            .filter(|(loaded, _)| *loaded == point)
            .map(|(_, texture)| texture)
            .unwrap_or_else(|| {
                let texture = assets::load_image(ui.ctx(), "business-map", (**image).clone());
                ui.data_mut(|data| data.insert_temp(id, (point, texture.clone())));
                texture
            });
        paint_icon(ui.painter(), &texture, rect, Color32::WHITE);
        picker::pin(ui, rect, rect.center());
    } else {
        ui.painter().rect_filled(rect, 0, color("boxDividerBg"));
        let query = Query::BusinessMap;
        if app.store_settings.business_map_requested != Some(point)
            && !app.store_settings.pending.contains_key(&query)
        {
            app.store_settings.error.remove(&query);
            app.store_settings.business_map_requested = Some(point);
        }
        if app.store_settings.error.contains_key(&query) {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "Карта недоступна",
                FontId::proportional(13.0),
                color("windowSubTextFg"),
            );
        } else {
            request(app, query, Request::BusinessMap(point));
            ui.put(
                Rect::from_center_size(rect.center(), Vec2::splat(22.0)),
                egui::Spinner::new(),
            );
        }
    }
    response
}

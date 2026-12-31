use std::{
    hash::{DefaultHasher, Hash, Hasher},
    time::{Duration, Instant},
};

use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Vec2, vec2};

use crate::{
    media::presentation::geo::{GeoPoint, MAP_HEIGHT, MAP_WIDTH, MAP_ZOOM},
    telegram::store_settings::Venue,
    ui::{
        appearance::{divider_bar, subsection_title},
        assets, paint_icon,
        theme::{color, semibold},
    },
};

use super::{Query, RAyugramApp, Request, header, masks, request};

pub(in crate::ui) struct Picker {
    article: bool,
    center: GeoPoint,
    located: bool,
    zoom: i32,
    map: bool,
    chosen: Option<GeoPoint>,
    search: Option<String>,
    changed: Instant,
    last_map: Option<(u64, egui::TextureHandle)>,
    drag: Vec2,
    cover: header::State,
    empty: header::State,
}

pub(in crate::ui) enum Outcome {
    Open,
    Close,
    Pick(GeoPoint, Option<String>),
}

impl Picker {
    pub(in crate::ui) fn article() -> Self {
        Self { article:true, ..Self::new(None) }
    }
    pub(super) fn new(point: Option<GeoPoint>) -> Self {
        Self {
            article: false,
            center: point.unwrap_or_else(|| GeoPoint::new(0., 0., 0).unwrap()),
            located: point.is_some(),
            zoom: if point.is_some() { MAP_ZOOM } else { 2 },
            map: false,
            chosen: None,
            search: None,
            changed: Instant::now(),
            last_map: None,
            drag: Vec2::ZERO,
            cover: Default::default(),
            empty: Default::default(),
        }
    }
}

pub(in crate::ui) fn show(ui: &egui::Ui, app: &mut RAyugramApp, draft: &mut Picker) -> Outcome {
    let mut outcome = Outcome::Open;
    let modal = egui::Modal::new(egui::Id::unique("business-location-picker"))
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6))
        .show(ui.ctx(), |ui| {
            let bounds = ui.ctx().content_rect();
            let width = (bounds.width() - 24.).clamp(215., 364.);
            let height = (bounds.height() - 28.).clamp(240., 680.);
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let (title, _) = ui.allocate_exact_size(vec2(width, 62.), Sense::hover());
            let close = title.right_center() - vec2(30., 0.);
            let search = close - vec2(51., 0.);
            if icon_button(
                ui,
                close,
                "info/info_close",
                masks!("info/info_close"),
                "Закрыть",
            ) {
                if draft.map && draft.chosen.is_none() {
                    draft.map = false;
                } else {
                    outcome = Outcome::Close;
                }
            }
            let search_clicked = !draft.map
                && icon_button(
                    ui,
                    search,
                    "info/info_search",
                    masks!("info/info_search"),
                    "Поиск мест",
                );
            if search_clicked {
                draft.search = if draft.search.is_some() {
                    None
                } else {
                    Some(String::new())
                };
                draft.changed = Instant::now();
            }
            if !draft.map
                && let Some(text) = &mut draft.search
            {
                let field = Rect::from_min_max(
                    title.min + vec2(22., 13.),
                    egui::pos2(search.x - 24., title.max.y - 12.),
                );
                let reply = overlay(
                    ui,
                    "venue-search",
                    field,
                    egui::TextEdit::singleline(text)
                        .hint_text("Поиск мест")
                        .char_limit(120)
                        .frame(egui::Frame::NONE)
                        .desired_width(field.width()),
                );
                if search_clicked {
                    reply.request_focus();
                }
                if reply.changed() {
                    draft.changed = Instant::now();
                }
            } else {
                ui.painter().text(
                    title.left_center() + vec2(22., 0.),
                    Align2::LEFT_CENTER,
                    "Геопозиция",
                    semibold(18.),
                    color("windowFg"),
                );
            }
            divider_bar(ui);
            if draft.map {
                if let Some(point) = draft.chosen {
                    let key = point.preview_id();
                    let query = Query::BusinessMapAddress(key);
                    if let Some((_, address)) = app
                        .store_settings
                        .business_map_address
                        .as_ref()
                        .filter(|(loaded, _)| *loaded == key)
                    {
                        outcome = Outcome::Pick(point, Some(address.clone()));
                    } else if app.store_settings.error.contains_key(&query) {
                        outcome = Outcome::Pick(point, None);
                    }
                }
                if let Some(point) = map(ui, app, draft, (height - 130.).min(480.)) {
                    if draft.article {
                        outcome=Outcome::Pick(point,None);
                        return;
                    }
                    draft.chosen = Some(point);
                    request(
                        app,
                        Query::BusinessMapAddress(point.preview_id()),
                        Request::BusinessMapAddress(point),
                    );
                }
                return;
            }
            egui::ScrollArea::vertical()
                .min_scrolled_height(height - 70.)
                .max_height(height - 70.)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if draft.search.is_none() {
                        let (cover, _) = ui
                            .allocate_exact_size(vec2(ui.available_width(), 276.), Sense::hover());
                        header::paint(
                            ui,
                            &mut draft.cover,
                            header::Art::Location,
                            Rect::from_center_size(
                                cover.center_top() + vec2(0., 84.),
                                Vec2::splat(100.),
                            ),
                        );
                        let choose = Rect::from_center_size(
                            cover.center_top() + vec2(0., 188.),
                            vec2(width.min(265.) - 32., 44.),
                        );
                        if action(ui, choose, "Выбрать на карте", true) {
                            draft.map = true;
                            draft.changed = Instant::now();
                        }
                        divider_bar(ui);
                        subsection_title(ui, "Или выберите место");
                    }
                    if let Some(venue) = venues(ui, app, draft, (height - 420.).clamp(180., 274.)) {
                        outcome = Outcome::Pick(venue.point, Some(venue.address));
                    }
                });
        });
    if modal.should_close() && matches!(outcome, Outcome::Open) {
        Outcome::Close
    } else {
        outcome
    }
}

fn icon_button(
    ui: &egui::Ui,
    center: egui::Pos2,
    name: &'static str,
    masks: [&'static [u8]; 3],
    label: &str,
) -> bool {
    let rect = Rect::from_center_size(center, Vec2::splat(38.));
    let response = ui
        .interact(rect, ui.make_persistent_id(name), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label);
    if response.hovered() {
        ui.painter()
            .circle_filled(center, 19., color("windowBgOver"));
    }
    let icon = assets::load_adaptive_mask(ui.ctx(), name, masks);
    paint_icon(
        ui.painter(),
        &icon,
        Rect::from_center_size(center, Vec2::splat(30.)),
        color("windowSubTextFg"),
    );
    response.clicked()
}

fn overlay(ui: &mut egui::Ui, id: &str, rect: Rect, widget: impl egui::Widget) -> egui::Response {
    ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(rect).layout(
        egui::Layout::centered_and_justified(egui::Direction::TopDown),
    ))
    .add(widget)
}

fn action(ui: &egui::Ui, rect: Rect, label: &str, enabled: bool) -> bool {
    let response = ui.interact(
        rect,
        ui.make_persistent_id(label),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let key = if !enabled {
        "boxDividerBg"
    } else if response.hovered() {
        "activeButtonBgOver"
    } else {
        "activeButtonBg"
    };
    ui.painter().rect_filled(rect, 22, color(key));
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        semibold(14.),
        color(if enabled {
            "activeButtonFg"
        } else {
            "windowSubTextFg"
        }),
    );
    enabled && response.clicked()
}

fn venues(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    draft: &mut Picker,
    height: f32,
) -> Option<Venue> {
    let term = draft.search.as_deref().unwrap_or_default().trim();
    let mut hash = DefaultHasher::new();
    draft.center.preview_id().hash(&mut hash);
    term.hash(&mut hash);
    let key = hash.finish();
    let query = Query::BusinessVenues(key);
    let ready = app
        .store_settings
        .business_venues
        .as_ref()
        .is_some_and(|(loaded, _)| *loaded == key);
    let delay = Duration::from_millis(900).saturating_sub(draft.changed.elapsed());
    if draft.located
        && !ready
        && !app.store_settings.error.contains_key(&query)
        && !app
            .store_settings
            .pending
            .keys()
            .any(|key| matches!(key, Query::BusinessVenues(_)))
    {
        if delay.is_zero() {
            app.store_settings
                .error
                .retain(|key, _| !matches!(key, Query::BusinessVenues(_)));
            request(
                app,
                query,
                Request::BusinessVenues {
                    point: draft.center,
                    text: term.to_owned(),
                },
            );
        } else {
            ui.ctx().request_repaint_after(delay);
        }
    }
    if let Some((_, venues)) = app
        .store_settings
        .business_venues
        .as_ref()
        .filter(|(loaded, _)| *loaded == key && draft.located)
        && !venues.is_empty()
    {
        for venue in venues {
            let row = ui.allocate_response(vec2(ui.available_width(), 54.), Sense::click());
            if row.hovered() {
                ui.painter().rect_filled(row.rect, 0, color("windowBgOver"));
            }
            for (text, y, tint) in [
                (&venue.title, 16., "windowFg"),
                (&venue.address, 36., "windowSubTextFg"),
            ] {
                let mut job = egui::text::LayoutJob::simple(
                    text.clone(),
                    FontId::proportional(13.),
                    color(tint),
                    row.rect.width() - 44.,
                );
                job.wrap.max_rows = 1;
                let galley = ui.fonts_mut(|font| font.layout_job(job));
                ui.painter().galley(
                    row.rect.min + vec2(22., y - galley.size().y / 2.),
                    galley,
                    Color32::PLACEHOLDER,
                );
            }
            if row.clicked() {
                return Some(venue.clone());
            }
        }
        return None;
    }
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    if draft.located && !ready && !app.store_settings.error.contains_key(&query) {
        overlay(
            ui,
            "venue-progress",
            Rect::from_center_size(rect.center(), Vec2::splat(24.)),
            egui::Spinner::new(),
        );
    } else {
        let center = rect.center_top() + vec2(0., height * 0.31);
        header::paint(
            ui,
            &mut draft.empty,
            header::Art::NoPlaces,
            Rect::from_center_size(center, Vec2::splat(100.)),
        );
        let line = if app.store_settings.error.contains_key(&query) {
            "Не удалось загрузить места"
        } else if !draft.located && draft.search.is_some() {
            "Сначала выберите область на карте"
        } else {
            "Не найдено мест"
        };
        ui.painter().text(
            center + vec2(0., 80.),
            Align2::CENTER_CENTER,
            line,
            FontId::proportional(14.),
            color("windowSubTextFg"),
        );
        if app.store_settings.error.contains_key(&query) {
            let retry = Rect::from_center_size(center + vec2(0., 114.), vec2(100., 28.));
            if overlay(
                ui,
                "venue-retry",
                retry,
                egui::Button::new("Повторить").frame(false),
            )
            .clicked()
            {
                app.store_settings.error.remove(&query);
            }
        }
    }
    None
}

pub(in crate::ui) fn article_map(ui:&egui::Ui,app:&mut RAyugramApp,rect:Rect,point:GeoPoint) {
    if !ui.is_rect_visible(rect){return;}
    let zoom=MAP_ZOOM;
    let key=(point.preview_id() as u64).rotate_left(5)^zoom as u64;
    let query=Query::PickerMap(key);
    let id=ui.scope_id().with(("article-map",key));
    let mut texture=ui.ctx().data(|d|d.get_temp::<egui::TextureHandle>(id));
    if texture.is_none(){
        if let Some((_,image))=app.store_settings.picker_map.as_ref().filter(|(k,_)|*k==key){
            let data=egui::ColorImage::from_rgba_unmultiplied([image.width() as usize,image.height() as usize],image.as_raw());
            let handle=ui.ctx().load_texture("article-map",data,egui::TextureOptions::LINEAR);
            ui.ctx().data_mut(|d|d.insert_temp(id,handle.clone()));
            texture=Some(handle);
        }else if !app.store_settings.error.contains_key(&query)
            && !app.store_settings.pending.keys().any(|k|matches!(k,Query::PickerMap(_))){
            request(app,query,Request::PickerMap{point,zoom});
        }
    }
    let p=ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
    p.rect_filled(rect,4.,color("boxDividerBg"));
    if let Some(texture)=texture{
        let wh=vec2(MAP_WIDTH as f32,MAP_HEIGHT as f32);
        let size=wh*(rect.width()/wh.x).max(rect.height()/wh.y);
        paint_icon(&p,&texture,Rect::from_center_size(rect.center(),size),Color32::WHITE);
        pin(ui,rect,rect.center());
    }else{
        p.text(rect.center(),Align2::CENTER_CENTER,format!("{:.6}, {:.6}",point.latitude(),point.longitude()),
            FontId::proportional(13.),color("windowFg"));
    }
}

fn map(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    draft: &mut Picker,
    height: f32,
) -> Option<GeoPoint> {
    let width = ui.available_width();
    let key = (draft.center.preview_id() as u64).rotate_left(5) ^ draft.zoom as u64;
    let query = Query::PickerMap(key);
    let current = app
        .store_settings
        .picker_map
        .as_ref()
        .filter(|(loaded, _)| *loaded == key);
    if let Some((_, image)) = current {
        if draft
            .last_map
            .as_ref()
            .is_none_or(|(loaded, _)| *loaded != key)
        {
            let size = [image.width() as usize, image.height() as usize];
            let color = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
            draft.last_map = Some((
                key,
                ui.ctx()
                    .load_texture("business-map-picker", color, egui::TextureOptions::LINEAR),
            ));
        }
    } else if !app.store_settings.error.contains_key(&query)
        && !app
            .store_settings
            .pending
            .keys()
            .any(|key| matches!(key, Query::PickerMap(_)))
    {
        app.store_settings
            .error
            .retain(|key, _| !matches!(key, Query::PickerMap(_)));
        request(
            app,
            query,
            Request::PickerMap {
                point: draft.center,
                zoom: draft.zoom,
            },
        );
    }
    let response = ui.allocate_response(
        vec2(width, height),
        if draft.chosen.is_some() {
            Sense::hover()
        } else {
            Sense::click_and_drag()
        },
    );
    let rect = response.rect;
    let scale = (width / MAP_WIDTH as f32).max(height / MAP_HEIGHT as f32);
    let image_size = vec2(MAP_WIDTH as f32, MAP_HEIGHT as f32) * scale;
    if response.dragged() {
        draft.drag = response.drag_delta();
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, 0, color("boxDividerBg"));
    if let Some((_, texture)) = &draft.last_map {
        paint_icon(
            &painter,
            texture,
            Rect::from_center_size(rect.center() + draft.drag, image_size),
            Color32::WHITE,
        );
        pin(ui, rect, rect.center());
    }
    if response.drag_stopped() {
        if let Some(point) = move_point(draft.center, -draft.drag / scale, draft.zoom) {
            draft.center = point;
            draft.located = true;
            draft.changed = Instant::now();
        }
        draft.drag = Vec2::ZERO;
    } else if response.clicked()
        && let Some(pointer) = response.interact_pointer_pos()
        && let Some(point) = move_point(draft.center, (pointer - rect.center()) / scale, draft.zoom)
    {
        draft.center = point;
        draft.located = true;
        draft.changed = Instant::now();
    }
    if response.hovered() && draft.chosen.is_none() {
        let scroll = ui.input(|input| {
            input
                .events
                .iter()
                .find_map(|event| match event {
                    egui::Event::MouseWheel { delta, .. } => Some(delta.y),
                    _ => None,
                })
                .unwrap_or_default()
        });
        if scroll.abs() > 1. {
            draft.zoom = (draft.zoom + scroll.signum() as i32).clamp(1, 18);
        }
    }
    for (i, (label, step)) in [("+", 1), ("−", -1)].into_iter().enumerate() {
        let button = Rect::from_min_size(
            rect.right_top() + vec2(-48., 12. + i as f32 * 39.),
            Vec2::splat(34.),
        );
        if overlay(
            ui,
            label,
            button,
            egui::Button::new(label).min_size(button.size()),
        )
        .clicked()
            && draft.chosen.is_none()
        {
            draft.zoom = (draft.zoom + step).clamp(1, 18);
        }
    }
    if app.store_settings.pending.contains_key(&query) {
        overlay(
            ui,
            "map-progress",
            Rect::from_center_size(rect.left_top() + vec2(24., 24.), Vec2::splat(20.)),
            egui::Spinner::new(),
        );
    } else if app.store_settings.error.contains_key(&query) {
        let retry = Rect::from_center_size(rect.center(), vec2(188., 34.));
        if overlay(
            ui,
            "map-retry",
            retry,
            egui::Button::new("Карта недоступна · Повторить"),
        )
        .clicked()
        {
            app.store_settings.error.remove(&query);
        }
    }
    let (footer, _) = ui.allocate_exact_size(vec2(width, 60.), Sense::hover());
    let submit = Rect::from_center_size(footer.center(), vec2((width - 44.).min(232.), 42.));
    let loaded = draft
        .last_map
        .as_ref()
        .is_some_and(|(loaded, _)| *loaded == key);
    let label = if draft.chosen.is_some() {
        "Определяем адрес…"
    } else if draft.article {
        "Отправить геопозицию"
    } else {
        "Установить точку"
    };
    action(ui, submit, label, loaded && draft.chosen.is_none()).then_some(draft.center)
}

pub(super) fn pin(ui: &egui::Ui, rect: Rect, center: egui::Pos2) {
    let pin = Rect::from_min_size(center - vec2(22., 44.), Vec2::splat(44.));
    let painter = ui.painter().with_clip_rect(rect);
    for (name, masks, tint) in [
        ("business-map-pin", masks!("map_point"), "mapPointDrop"),
        ("business-map-dot", masks!("map_point_inner"), "mapPointDot"),
    ] {
        let icon = assets::load_adaptive_mask(ui.ctx(), name, masks);
        paint_icon(&painter, &icon, pin, color(tint));
    }
}

fn move_point(center: GeoPoint, offset: Vec2, zoom: i32) -> Option<GeoPoint> {
    if offset == Vec2::ZERO {
        return Some(center);
    }
    let size = 256. * 2_f64.powi(zoom);
    let latitude = center
        .latitude()
        .clamp(-85.051_129, 85.051_129)
        .to_radians();
    let x = (center.longitude() + 180.) * size / 360. + f64::from(offset.x);
    let y =
        (0.5 - latitude.tan().asinh() / (2. * std::f64::consts::PI)) * size + f64::from(offset.y);
    let longitude = x.rem_euclid(size) * 360. / size - 180.;
    let latitude = (std::f64::consts::PI * (1. - 2. * y.clamp(0., size) / size))
        .sinh()
        .atan()
        .to_degrees();
    GeoPoint::new(latitude, longitude, 0)
}

#[test]
fn map_click_uses_zoom_and_wraps_at_date_line() {
    let center = GeoPoint::new(52., 179.999, 0).unwrap();
    assert_eq!(move_point(center, Vec2::ZERO, MAP_ZOOM), Some(center));
    let offset = vec2(160., 120.);
    let corner = move_point(center, offset, MAP_ZOOM).unwrap();
    assert!(corner.latitude() < center.latitude() && corner.longitude() < -179.);
    assert!(move_point(center, offset, MAP_ZOOM - 1).unwrap().latitude() < corner.latitude());
}

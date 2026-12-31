use eframe::egui::{self, Align2, Color32, ColorImage, Pos2, Rect, Sense, Vec2, pos2, vec2};
use image::RgbaImage;

use crate::{
    telegram::stickers::Shelf,
    ui::{
        assets,
        channel_tools::resource,
        chats,
        emoji_panel::sticker_selector::Library,
        theme::{color, semibold},
    },
};

mod objects;
mod raster;
use objects::ObjectDrag;
use raster::{Mark, Object, Tool};

const FULL: Rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.));

macro_rules! svg {
    ($path:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/.upstream/AyuGramDesktop/Telegram/Resources/icons/",
            $path,
            ".svg"
        ))
    };
}

macro_rules! paint_icon {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/.upstream/AyuGramDesktop/Telegram/Resources/animations/photo_editor/",
            $name,
            ".tgs"
        ))
    };
}

pub(in crate::ui) enum Outcome {
    Keep,
    Cancel,
    Send {
        image: RgbaImage,
        caption: String,
        as_file: bool,
        reply: bool,
    },
}

pub(in crate::ui) struct Editor {
    attachment:bool,
    avatar: Option<crate::ui::avatar_crop::profile::Picker>,
    paint_snapshot: Option<(Vec<Mark>, usize)>,
    original: RgbaImage,
    rendered: RgbaImage,
    texture: egui::TextureHandle,
    backdrop: egui::TextureHandle,
    profile_background: Option<crate::ui::avatar_crop::profile::backdrop::Backdrop>,
    rotate: u8,
    flipped: bool,
    crop: Rect,
    ratio: f32,
    crop_drag: Option<(Rect, Pos2, (i8, i8))>,
    paint: bool,
    tool: Tool,
    ink: Color32,
    thickness: f32,
    filled: bool,
    marks: Vec<Mark>,
    undo: Vec<Vec<Mark>>,
    redo: Vec<Vec<Mark>>,
    gesture: Vec<Pos2>,
    selected: Option<usize>,
    armed_shape: Option<Tool>,
    object_drag: Option<ObjectDrag>,
    drag_source: Option<RgbaImage>,
    shape_preview: bool,
    text: String,
    sticker_shelf: Shelf,
    pending_sticker: bool,
    review: Option<RgbaImage>,
    reply_name: String,
    reply: bool,
    as_file: bool,
    caption: String,
    error: Option<String>,
}

impl Editor {
    pub(super) fn new(ctx: &egui::Context, image: &ColorImage, reply_name: String) -> Self {
        let original = raster::decode(image);
        let thumb = image::imageops::thumbnail(&original, 48, 48);
        let backdrop = image::imageops::blur(&thumb, 5.);
        Self {
            attachment:false,
            avatar: None,
            paint_snapshot: None,
            rendered: original.clone(),
            original,
            texture: ctx.load_texture("photo-editor", image.clone(), egui::TextureOptions::LINEAR),
            profile_background: None,
            backdrop: ctx.load_texture(
                "photo-editor-background",
                raster::preview(&backdrop),
                egui::TextureOptions::LINEAR,
            ),
            rotate: 0,
            flipped: false,
            crop: FULL,
            ratio: 0.,
            crop_drag: None,
            paint: false,
            tool: Tool::Pen,
            ink: Color32::from_rgb(244, 48, 56),
            thickness: 0.018,
            filled: false,
            marks: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            gesture: Vec::new(),
            selected: None,
            armed_shape: None,
            object_drag: None,
            drag_source: None,
            shape_preview: false,
            text: String::new(),
            sticker_shelf: Shelf::Recent,
            pending_sticker: false,
            review: None,
            reply_name,
            reply: true,
            as_file: false,
            caption: String::new(),
            error: None,
        }
    }

    fn refresh(&mut self) {
        self.shape_preview = false;
        self.rendered = raster::render(&self.original, &self.marks, self.rotate, self.flipped);
        self.texture.set(
            raster::preview(&self.rendered),
            egui::TextureOptions::LINEAR,
        );
    }

    fn add(&mut self, mark: Mark) {
        self.remember(self.marks.clone());
        self.marks.push(mark);
        self.refresh();
    }

    fn remember(&mut self, before: Vec<Mark>) {
        self.undo.push(before);
        self.redo.clear();
    }

    fn undo(&mut self) {
        if let Some(before) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.marks, before));
            self.selected = None;
            self.refresh();
        }
    }

    fn redo(&mut self) {
        if let Some(after) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.marks, after));
            self.selected = None;
            self.refresh();
        }
    }

    pub(in crate::ui) fn attachment(ctx:&egui::Context, image:&ColorImage)->Self {
        let mut editor=Self::new(ctx,image,String::new());
        editor.attachment=true;
        editor
    }

    pub(in crate::ui) fn profile(ctx:&egui::Context, image:&ColorImage)->Self {
        let mut editor=Self::attachment(ctx,image);
        editor.avatar=Some(Default::default());
        editor.profile_background=Some(crate::ui::avatar_crop::profile::backdrop::Backdrop::request(ctx));
        editor.ratio=1.;
        editor.crop=crate::ui::avatar_crop::profile::centered(vec2(image.size[0] as f32,image.size[1] as f32));
        editor
    }

    fn cancel(&mut self)->Outcome {
        if self.paint && self.avatar.is_some() {
            self.paint=false;
            self.selected=None;
            self.armed_shape=None;
            self.gesture.clear();
            if let Some((before,depth))=self.paint_snapshot.take() {
                self.marks=before;
                self.undo.truncate(depth);
                self.redo.clear();
                self.refresh();
            }
            Outcome::Keep
        } else {Outcome::Cancel}
    }

    pub(in crate::ui) fn show(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        library: &mut Library,
        can_send: bool,
    ) -> Outcome {
        self.show_with_escape(ui,rect,library,can_send,ui.input(|i|i.key_pressed(egui::Key::Escape)))
    }

    // A parent layer may have consumed Escape to keep the underlying chat still.
    pub(in crate::ui) fn show_with_escape(
        &mut self,
        ui:&mut egui::Ui,
        rect:Rect,
        library:&mut Library,
        can_send:bool,
        escape:bool,
    )->Outcome {
        if self.review.is_some() {
            ui.painter()
                .rect_filled(rect, 0., Color32::from_black_alpha(110));
            return self.confirm(ui, rect, can_send);
        }
        if let Some(parent) = &self.profile_background {
            parent.paint(ui, rect);
        } else {
            ui.painter().image(self.backdrop.id(), rect, FULL, Color32::WHITE);
            ui.painter().rect_filled(rect, 0., Color32::from_black_alpha(184));
        }
        if self.pending_sticker
            && let Some(result) = library.take_editor_sticker()
        {
            self.pending_sticker = false;
            match result {
                Ok(image) => {
                    let (angle, flipped) = self.upright_object();
                    if let Some(object) =
                        Object::sticker(self.object_center(), angle, flipped, &image)
                    {
                        self.add_object(object);
                    }
                }
                Err(error) => self.error = Some(error),
            }
        }
        if escape {
            if self.object_drag.is_some() {
                self.cancel_object_drag();
            } else if self.armed_shape.take().is_some() {
                self.gesture.clear();
                if self.shape_preview {
                    self.refresh();
                }
            } else if self.selected.take().is_none() && !egui::Popup::is_any_open(ui.ctx()) {
                return self.cancel();
            }
        }
        if self.paint && ui.memory(|memory| memory.focused().is_none()) {
            if ui.input_mut(|input| {
                input.consume_key(
                    egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                    egui::Key::Z,
                )
            }) {
                self.redo();
            }
            if ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::Z)) {
                self.undo();
            }
        }
        let available = Rect::from_min_max(
            rect.min + Vec2::splat(20.),
            (rect.max - vec2(20., 146.)).max(rect.min + Vec2::splat(21.)),
        );
        let avatar=self.avatar.is_some();
        let size=vec2(self.rendered.width() as f32,self.rendered.height() as f32);
        let image = if avatar {
            Rect::from_center_size(available.center().round(),(size*(available.size()/size).min_elem().min(1.)).round().max(Vec2::splat(1.)))
        }else{fit(size,available)};
        ui.painter()
            .image(self.texture.id(), image, FULL, Color32::WHITE);
        if self.paint {
            self.paint_canvas(ui, image, available);
        } else if let Some(picker)=&mut self.avatar {
            picker.show(ui,image,&mut self.crop);
        } else {
            self.crop_canvas(ui, image);
        }
        let width = if avatar {418_f32} else {422_f32}.min(rect.width());
        let bar =
            Rect::from_center_size(pos2(rect.center().x, rect.bottom() - 44.), vec2(width, 48.));
        ui.painter()
            .rect_filled(bar, 24., color("mediaviewSaveMsgBg"));
        let cancel = text_button(
            ui,
            "editor-cancel",
            "Отмена",
            bar.left_center() + vec2(55., 0.),
            Color32::WHITE,
            true,
        );
        let done = text_button(
            ui,
            "editor-finish",
            if avatar && !self.paint {"Установить фото"}else{"Готово"},
            bar.right_center() - vec2(if avatar && !self.paint{87.}else{55.}, 0.),
            color("mediaviewTextLinkFg"),
            true,
        );
        if cancel {
            return self.cancel();
        }
        if done {
            if self.paint {
                self.paint_snapshot=None;
                self.paint = false;
                self.selected = None;
                return Outcome::Keep;
            }
            let cropped = raster::crop(&self.rendered, self.crop);
            if self.attachment {
                return Outcome::Send { image: cropped, caption:String::new(), as_file:false, reply:false };
            }
            self.texture
                .set(raster::preview(&cropped), egui::TextureOptions::LINEAR);
            self.review = Some(cropped);
            ui.ctx().request_repaint();
            return Outcome::Keep;
        }
        let x = |offset| bar.center() + vec2(offset, 0.);
        if self.paint {
            self.paint_controls(ui, bar);
            if button(
                ui,
                "editor-leave-paint",
                x(-76.),
                Icon::Bitmap(resource!("photo_editor/paint")),
                "Кадрирование",
                true,
                true,
            )
            .clicked()
            {
                self.paint = false;
                self.selected = None;
            }
            let stickers = button(
                ui,
                "editor-stickers",
                x(-25.),
                Icon::Bitmap(resource!("settings/settings_stickers")),
                "Стикеры",
                false,
                true,
            );
            egui::Popup::menu(&stickers)
                .align(egui::RectAlign::TOP_START)
                .close_behavior(egui::containers::PopupCloseBehavior::CloseOnClickOutside)
                .frame(chats::popup_frame())
                .show(|ui| self.stickers(ui, library));
            let text = glyph_button(
                ui,
                "editor-text",
                x(25.),
                "A",
                "Добавить текст",
                false,
                true,
            );
            egui::Popup::menu(&text)
                .align(egui::RectAlign::TOP_START)
                .close_behavior(egui::containers::PopupCloseBehavior::CloseOnClickOutside)
                .frame(chats::popup_frame())
                .show(|ui| {
                    ui.set_width(215.);
                    ui.add(
                        egui::TextEdit::multiline(&mut self.text)
                            .hint_text("Текст")
                            .char_limit(180)
                            .desired_rows(2),
                    );
                    if ui
                        .add_enabled(!self.text.trim().is_empty(), egui::Button::new("Добавить"))
                        .clicked()
                    {
                        let (angle, flipped) = self.upright_object();
                        let text = std::mem::take(&mut self.text);
                        if let Some(object) =
                            Object::text(self.object_center(), angle, flipped, &text, self.ink)
                        {
                            self.add_object(object);
                        }
                        ui.close();
                    }
                });
            let shapes = button(
                ui,
                "editor-shapes",
                x(76.),
                Icon::Svg(svg!("photo_editor/shapes")),
                "Фигуры",
                false,
                true,
            );
            egui::Popup::menu(&shapes)
                .align(egui::RectAlign::TOP_END)
                .width(169.)
                .close_behavior(egui::containers::PopupCloseBehavior::CloseOnClickOutside)
                .frame(media_menu_frame())
                .show(|ui| {
                    ui.set_width(169.);
                    ui.spacing_mut().item_spacing.y = 0.;
                    for (kind, label) in [
                        (Tool::Circle, "Круг"),
                        (Tool::Rectangle, "Прямоугольник"),
                        (Tool::Star, "Звезда"),
                        (Tool::Bubble, "Облако"),
                        (Tool::Arrow, "Стрелка"),
                    ] {
                        let svg: &[u8] = match (kind, self.filled) {
                            (Tool::Circle, false) => svg!("photo_editor/shape_circle"),
                            (Tool::Circle, true) => svg!("photo_editor/shape_circle_fill"),
                            (Tool::Rectangle, false) => svg!("photo_editor/shape_rectangle"),
                            (Tool::Rectangle, true) => svg!("photo_editor/shape_rectangle_fill"),
                            (Tool::Star, false) => svg!("photo_editor/shape_star"),
                            (Tool::Star, true) => svg!("photo_editor/shape_star_fill"),
                            (Tool::Bubble, false) => svg!("photo_editor/shape_bubble"),
                            (Tool::Bubble, true) => svg!("photo_editor/shape_bubble_fill"),
                            _ => svg!("photo_editor/shape_arrow"),
                        };
                        let icon = assets::load_svg_mask(
                            ui.ctx(),
                            &format!("editor-shape-{kind:?}-{}", self.filled),
                            svg,
                            24,
                        );
                        if media_menu_row(ui, label, Some(&icon), "").clicked() {
                            self.armed_shape = Some(kind);
                            self.selected = None;
                            ui.close();
                        }
                    }
                    ui.separator();
                    let row = media_menu_row(ui, "С заливкой", None, "");
                    let center = row.rect.left_center() + vec2(24., 0.);
                    let tint = color(if self.filled {
                        "photoEditorItemBaseHandleFg"
                    } else {
                        "groupCallMemberNotJoinedStatus"
                    });
                    ui.painter()
                        .circle_stroke(center, 10., egui::Stroke::new(1.5, tint));
                    if self.filled {
                        ui.painter().circle_filled(center, 6., tint);
                    }
                    if row.clicked() {
                        self.filled = !self.filled;
                    }
                });
        } else {
            if button(
                ui,
                "editor-flip",
                x(if avatar {-81.}else{-76.}),
                Icon::Bitmap(resource!("photo_editor/flip")),
                "Отразить",
                self.flipped,
                true,
            )
            .clicked()
            {
                self.flipped = !self.flipped;
                if avatar {
                    let original=self.crop;
                    self.crop=if self.rotate%2==0 {
                        original.translate(vec2(1.-original.center().x*2.,0.))
                    }else{
                        original.translate(vec2(0.,1.-original.center().y*2.))
                    };
                }
                self.refresh();
            }
            if button(
                ui,
                "editor-rotate",
                x(if avatar {-34.}else{-26.}),
                Icon::Bitmap(resource!("photo_editor/rotate")),
                "Повернуть",
                false,
                true,
            )
            .clicked()
            {
                self.rotate = (self.rotate + 3) % 4;
                if avatar {
                    let crop=self.crop;
                    self.crop=Rect::from_min_max(pos2(crop.top(),1.-crop.right()),pos2(crop.bottom(),1.-crop.left()));
                }else{
                    self.crop = FULL;
                    self.ratio = 0.;
                }
                self.refresh();
            }
            if button(
                ui,
                "editor-paint",
                x(if avatar {13.}else{25.}),
                Icon::Bitmap(resource!("photo_editor/paint")),
                "Рисовать",
                false,
                true,
            )
            .clicked()
            {
                if avatar {self.paint_snapshot=Some((self.marks.clone(),self.undo.len()));}
                self.paint = true;
            }
            if !avatar {
            let ratio = button(
                ui,
                "editor-ratio",
                x(76.),
                Icon::Svg(svg!("photo_editor/ratio")),
                "Пропорции",
                self.ratio > 0.,
                true,
            );
            egui::Popup::menu(&ratio)
                .align(egui::RectAlign::TOP_START)
                .frame(chats::popup_frame())
                .show(|ui| {
                    let original = image.width() / image.height();
                    for (label, value) in [
                        ("Оригинал", original),
                        ("Квадрат", 1.),
                        ("3:2", 1.5),
                        ("16:9", 16. / 9.),
                        ("3:4", 0.75),
                        ("9:16", 9. / 16.),
                        ("Свободно", 0.),
                    ] {
                        if ui.selectable_label(self.ratio == value, label).clicked() {
                            self.ratio = value;
                            if value > 0. {
                                let aspect = value / original;
                                let crop = vec2(aspect.min(1.), 1. / aspect.max(1.));
                                self.crop = Rect::from_center_size(FULL.center(), crop);
                            }
                            ui.close();
                        }
                    }
                });
            }
        }
        let notice = if self.pending_sticker {
            Some("Загрузка стикера…")
        } else {
            self.error.as_deref()
        };
        if let Some(notice) = notice {
            ui.painter().text(
                available.center_top(),
                Align2::CENTER_TOP,
                notice,
                semibold(13.),
                Color32::WHITE,
            );
        }
        Outcome::Keep
    }

    fn crop_canvas(&mut self, ui: &egui::Ui, image: Rect) {
        let to_screen = |p: Pos2| image.min + p.to_vec2() * image.size();
        ui.interact(
            image.expand(10.),
            ui.scope_id().with("editor-crop-photo"),
            Sense::click_and_drag(),
        );
        let mut ended = false;
        for event in ui.input(|input| input.events.clone()) {
            let point = match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } if image.expand(10.).contains(pos)
                    && ui.ctx().layer_id_at(pos) == Some(ui.layer_id()) =>
                {
                    let bounds =
                        Rect::from_min_max(to_screen(self.crop.min), to_screen(self.crop.max));
                    let edge = |value: f32, min: f32, max: f32| {
                        if (value - min).abs() < 12. {
                            -1
                        } else if (value - max).abs() < 12. {
                            1
                        } else {
                            0
                        }
                    };
                    let edges = (
                        edge(pos.x, bounds.left(), bounds.right()),
                        edge(pos.y, bounds.top(), bounds.bottom()),
                    );
                    self.crop_drag = Some((self.crop, pos, edges));
                    continue;
                }
                egui::Event::PointerMoved(pos) => pos,
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } => {
                    ended = true;
                    pos
                }
                _ => continue,
            };
            let Some((crop, start, edges)) = self.crop_drag else {
                continue;
            };
            let delta = (point - start) / image.size();
            if edges == (0, 0) {
                let offset = delta.clamp(-crop.min.to_vec2(), Pos2::new(1., 1.) - crop.max);
                self.crop = crop.translate(offset);
            } else {
                let min_width = (20. / image.width()).min(crop.width());
                let min_height = (20. / image.height()).min(crop.height());
                let mut min = crop.min;
                let mut max = crop.max;
                if edges.0 < 0 {
                    min.x = (min.x + delta.x).clamp(0., max.x - min_width);
                }
                if edges.0 > 0 {
                    max.x = (max.x + delta.x).clamp(min.x + min_width, 1.);
                }
                if edges.1 < 0 {
                    min.y = (min.y + delta.y).clamp(0., max.y - min_height);
                }
                if edges.1 > 0 {
                    max.y = (max.y + delta.y).clamp(min.y + min_height, 1.);
                }
                let next = Rect::from_min_max(min, max);
                self.crop = if self.ratio > 0. {
                    let aspect = self.ratio / (image.width() / image.height());
                    let width = next.width().min(next.height() * aspect);
                    Rect::from_center_size(next.center(), vec2(width, width / aspect))
                        .intersect(FULL)
                } else {
                    next
                };
            }
            if ended {
                self.crop_drag = None;
                break;
            }
        }
        let bounds = Rect::from_min_max(to_screen(self.crop.min), to_screen(self.crop.max));
        let painter = ui.painter();
        for outside in [
            Rect::from_min_max(image.min, pos2(image.right(), bounds.top())),
            Rect::from_min_max(pos2(image.left(), bounds.bottom()), image.max),
            Rect::from_min_max(pos2(image.left(), bounds.top()), bounds.left_bottom()),
            Rect::from_min_max(bounds.right_top(), pos2(image.right(), bounds.bottom())),
        ] {
            painter.rect_filled(outside, 0., Color32::from_black_alpha(114));
        }
        painter.rect_stroke(
            bounds,
            0.,
            egui::Stroke::new(1., Color32::from_white_alpha(160)),
            egui::StrokeKind::Inside,
        );
        for (p, x, y) in [
            (bounds.left_top(), 1., 1.),
            (bounds.right_top(), -1., 1.),
            (bounds.left_bottom(), 1., -1.),
            (bounds.right_bottom(), -1., -1.),
        ] {
            painter.line_segment(
                [p, p + vec2(19. * x, 0.)],
                egui::Stroke::new(3., Color32::WHITE),
            );
            painter.line_segment(
                [p, p + vec2(0., 19. * y)],
                egui::Stroke::new(3., Color32::WHITE),
            );
        }
    }

    fn paint_canvas(&mut self, ui: &egui::Ui, image: Rect, available: Rect) {
        let response = ui.interact(
            available,
            ui.scope_id().with("editor-mark-photo"),
            Sense::click_and_drag(),
        );
        let response = self.object_menu(ui, image, response);
        let mut released = false;
        let mut draft_changed = false;
        let mut object_moved = false;
        let mut shift = ui.input(|input| input.modifiers.shift);
        for event in ui.input(|input| input.events.clone()) {
            let point = match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } if available.contains(pos)
                    && ui.ctx().layer_id_at(pos) == Some(ui.layer_id()) =>
                {
                    if self.armed_shape.is_none() && self.pick_object(image, pos) {
                        continue;
                    }
                    if !image.contains(pos) {
                        continue;
                    }
                    self.gesture.clear();
                    self.gesture.push(pos);
                    continue;
                }
                egui::Event::PointerButton {
                    button: egui::PointerButton::Secondary,
                    pressed: true,
                    ..
                } if self.armed_shape.take().is_some() => {
                    self.gesture.clear();
                    if self.shape_preview {
                        self.refresh();
                    }
                    continue;
                }
                egui::Event::PointerMoved(pos) if self.object_drag.is_some() => {
                    object_moved |= self.drag_object(image, pos, shift, false);
                    continue;
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers,
                } if self.object_drag.is_some() => {
                    self.drag_object(image, pos, modifiers.shift, true);
                    object_moved = false;
                    continue;
                }
                egui::Event::PointerMoved(pos) if !self.gesture.is_empty() => pos,
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers,
                } if !self.gesture.is_empty() => {
                    shift = modifiers.shift;
                    released = true;
                    pos
                }
                _ => continue,
            };
            let clamped = image.min + raster::normalized_in(image, point).to_vec2() * image.size();
            if self
                .gesture
                .last()
                .is_none_or(|last| last.distance(clamped) >= 0.5)
            {
                self.gesture.push(clamped);
                draft_changed = true;
            }
            if released {
                break;
            }
        }
        if object_moved {
            self.refresh_drag(None);
        }
        let gesture_tool = self.armed_shape.unwrap_or(self.tool);
        if released {
            let gesture = std::mem::take(&mut self.gesture);
            if let Some(tool) = self.armed_shape.take() {
                if let Some(object) = self.shape_from_drag(
                    image,
                    tool,
                    gesture[0],
                    *gesture.last().unwrap(),
                    shift,
                    false,
                ) {
                    self.add_object(object);
                } else if self.shape_preview {
                    self.refresh();
                }
            } else {
                let points = gesture
                    .into_iter()
                    .map(|point| {
                        to_original(
                            raster::normalized_in(image, point),
                            self.rotate,
                            self.flipped,
                        )
                    })
                    .collect();
                self.add(Mark::Stroke {
                    tool: gesture_tool,
                    points,
                    width: self.thickness,
                    color: self.ink,
                    filled: self.filled,
                });
            }
        } else if let Some(tool) = self.armed_shape {
            if draft_changed && self.gesture.len() >= 2 {
                let draft = self.shape_from_drag(
                    image,
                    tool,
                    self.gesture[0],
                    *self.gesture.last().unwrap(),
                    shift,
                    true,
                );
                self.shape_preview = true;
                self.refresh_drag(draft);
            }
        } else if self.gesture.len() >= 2 {
            let width = self.thickness * image.width().min(image.height());
            let stroke = egui::Stroke::new(
                width.max(1.),
                self.ink.gamma_multiply(
                    if matches!(gesture_tool, Tool::Blur | Tool::Eraser | Tool::Marker) {
                        0.35
                    } else {
                        1.
                    },
                ),
            );
            let painter = ui.painter().with_clip_rect(image);
            let first = self.gesture[0];
            let last = *self.gesture.last().unwrap();
            match gesture_tool {
                Tool::Arrow => painter.arrow(first, last - first, stroke),
                _ => {
                    painter.add(egui::Shape::line(self.gesture.clone(), stroke));
                }
            }
        }
        self.paint_selection(ui, image, &response);
    }

    fn paint_controls(&mut self, ui: &mut egui::Ui, bar: Rect) {
        let upper = bar.translate(vec2(0., -54.));
        ui.painter()
            .rect_filled(upper, 24., color("mediaviewSaveMsgBg"));
        let y = upper.center().y;
        if button(
            ui,
            "editor-undo",
            pos2(upper.left() + 24., y),
            Icon::Svg(svg!("menu/tabs_undo")),
            "Отменить",
            false,
            !self.undo.is_empty(),
        )
        .clicked()
        {
            self.undo();
        }
        if button(
            ui,
            "editor-redo",
            pos2(upper.right() - 24., y),
            Icon::Svg(svg!("menu/tabs_redo")),
            "Повторить",
            false,
            !self.redo.is_empty(),
        )
        .clicked()
        {
            self.redo();
        }
        let center = pos2(upper.center().x - 96., y);
        let palette = control(
            ui,
            "editor-palette",
            center,
            Vec2::splat(26.),
            "Цвет",
            false,
            true,
        );
        let ring = [
            0xeb4b4b, 0xffa500, 0xffff00, 0x8fce00, 0x00ffff, 0x6080e4, 0xee82ee,
        ];
        for i in 0..42 {
            let a = i as f32 * std::f32::consts::TAU / 42.;
            let b = (i + 1) as f32 * std::f32::consts::TAU / 42.;
            ui.painter().line_segment(
                [
                    center + vec2(a.cos(), a.sin()) * 10.8,
                    center + vec2(b.cos(), b.sin()) * 10.8,
                ],
                egui::Stroke::new(1.7, rgb(ring[i / 6])),
            );
        }
        ui.painter().circle_filled(center, 8., self.ink);
        egui::Popup::menu(&palette)
            .align(egui::RectAlign::TOP_START)
            .frame(chats::popup_frame())
            .show(|ui| {
                ui.horizontal(|ui| {
                    for hue in [
                        0, 0xffffff, 0xea2739, 0xfc964d, 0xfcde65, 0x80c864, 0x49c5ed, 0x3051e3,
                        0xdb3ad2, 0xff72a9,
                    ] {
                        let color = rgb(hue);
                        let (spot, button) =
                            ui.allocate_exact_size(Vec2::splat(20.), Sense::click());
                        ui.painter().circle_filled(spot.center(), 8., color);
                        if button.hovered() || self.ink == color {
                            ui.painter().circle_stroke(
                                spot.center(),
                                10.,
                                egui::Stroke::new(1.5, Color32::WHITE),
                            );
                        }
                        if button.clicked() {
                            self.ink = color;
                            ui.close();
                        }
                    }
                    ui.color_edit_button_srgba(&mut self.ink)
                        .on_hover_text("Другой цвет");
                });
            });
        for (index, (tool, icon, title)) in [
            (Tool::Pen, paint_icon!("pen") as &[u8], "Перо"),
            (Tool::Arrow, paint_icon!("arrow"), "Стрелка"),
            (Tool::Marker, paint_icon!("marker"), "Маркер"),
            (Tool::Blur, paint_icon!("blur"), "Размытие"),
            (Tool::Eraser, paint_icon!("eraser"), "Ластик"),
        ]
        .into_iter()
        .enumerate()
        {
            let center = pos2(upper.center().x - 56. + index as f32 * 38., y);
            let response = control(
                ui,
                ("editor-paint-tool", index),
                center,
                Vec2::splat(31.),
                title,
                self.tool == tool,
                true,
            );
            let hover_id = response.id.with("hover-start");
            let time = ui.input(|input| input.time);
            let elapsed = ui.data_mut(|data| {
                if response.hovered() {
                    time - *data.get_temp_mut_or_insert_with(hover_id, || time)
                } else {
                    data.remove::<f64>(hover_id);
                    -1.
                }
            });
            crate::ui::dialog_quick::animation::paint_asset(
                ui.painter(),
                icon,
                Rect::from_center_size(center, Vec2::splat(20.)),
                elapsed,
                Some(0.35),
            );
            if response.clicked() {
                self.tool = tool;
                self.armed_shape = None;
                self.selected = None;
            }
        }
        let slider_center = pos2(ui.max_rect().left() + 16., ui.max_rect().center().y);
        let rail = Rect::from_center_size(slider_center, vec2(16., 220.));
        let response = ui
            .interact(
                rail.expand(8.),
                ui.scope_id().with("editor-brush-size"),
                Sense::click_and_drag(),
            )
            .on_hover_text("Толщина кисти");
        if (response.dragged() || response.clicked())
            && let Some(pointer) = response.interact_pointer_pos()
        {
            self.thickness =
                0.003 + ((rail.bottom() - pointer.y) / rail.height()).clamp(0., 1.) * 0.057;
        }
        ui.painter().rect_filled(
            Rect::from_center_size(slider_center, vec2(5., 220.)),
            3.,
            Color32::from_white_alpha(70),
        );
        ui.painter().circle_filled(
            pos2(
                rail.center().x,
                rail.bottom() - (self.thickness - 0.003) / 0.057 * rail.height(),
            ),
            8.,
            Color32::WHITE,
        );
    }

    fn stickers(&mut self, ui: &mut egui::Ui, library: &mut Library) {
        library.request(Shelf::Installed);
        ui.set_width(310.);
        egui::ComboBox::from_id_salt("editor-sticker-shelf")
            .selected_text(match self.sticker_shelf {
                Shelf::Recent => "Недавние",
                Shelf::Favorites => "Избранные",
                key => library
                    .editor_sets()
                    .iter()
                    .find(|set| set.key == key)
                    .map_or("Стикеры", |set| set.title.as_str()),
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.sticker_shelf, Shelf::Recent, "Недавние");
                ui.selectable_value(&mut self.sticker_shelf, Shelf::Favorites, "Избранные");
                for set in library.editor_sets() {
                    ui.selectable_value(&mut self.sticker_shelf, set.key, &set.title);
                }
            });
        library.request(self.sticker_shelf);
        if let Some(items) = library.items(self.sticker_shelf).map(<[_]>::to_vec) {
            egui::ScrollArea::vertical()
                .max_height(236.)
                .show(ui, |ui| {
                    for row in items.chunks(5) {
                        ui.horizontal(|ui| {
                            for item in row {
                                let (tile, response) =
                                    ui.allocate_exact_size(Vec2::splat(54.), Sense::click());
                                if response.hovered() {
                                    ui.painter().rect_filled(tile, 5., color("windowBgOver"));
                                }
                                if !library.paint_preview(
                                    ui,
                                    item,
                                    tile.shrink(3.),
                                    response.hovered(),
                                    Color32::WHITE,
                                ) {
                                    ui.painter().text(
                                        tile.center(),
                                        Align2::CENTER_CENTER,
                                        &item.emoji,
                                        semibold(15.),
                                        Color32::WHITE,
                                    );
                                }
                                if response.clicked() {
                                    library.request_editor_sticker(item);
                                    self.pending_sticker = true;
                                    self.armed_shape = None;
                                    ui.close();
                                }
                            }
                        });
                    }
                    if items.is_empty() {
                        ui.label("Здесь пока нет стикеров");
                    }
                });
        } else {
            ui.spinner();
        }
    }

    fn confirm(&mut self, ui: &mut egui::Ui, rect: Rect, can_send: bool) -> Outcome {
        let height = rect.height().min(if self.reply { 474. } else { 417. });
        let modal = Rect::from_center_size(rect.center(), vec2(364_f32.min(rect.width()), height));
        let body = modal.shrink2(vec2(26., 0.));
        let painter = ui.painter().with_clip_rect(modal);
        let ink = color("mediaviewTextLinkFg");
        painter.rect_filled(modal, 6., color("boxBg"));
        painter.text(
            body.left_top() + vec2(0., 14.),
            Align2::LEFT_TOP,
            "Отправить изображение",
            semibold(16.),
            color("windowFg"),
        );
        let photo_top = modal.top() + if self.reply { 105. } else { 48. };
        if self.reply {
            let quote =
                Rect::from_min_size(body.left_top() + vec2(0., 48.), vec2(body.width(), 49.));
            painter.rect_filled(quote, 10., color("windowBgOver"));
            let arrow =
                assets::load_adaptive_mask(ui.ctx(), "editor-reply-icon", resource!("menu/reply"));
            painter.image(
                arrow.id(),
                Rect::from_center_size(quote.left_center() + vec2(25., 0.), Vec2::splat(20.)),
                FULL,
                ink,
            );
            let thumb = Rect::from_min_size(quote.min + vec2(51., 9.), Vec2::splat(31.));
            painter.image(self.texture.id(), thumb, FULL, Color32::WHITE);
            let title = chats::ellipsize(
                ui,
                &format!("В ответ {}", self.reply_name),
                semibold(13.),
                (quote.width() - 123.).max(20.),
            );
            painter.text(
                quote.min + vec2(93., 5.),
                Align2::LEFT_TOP,
                title,
                semibold(13.),
                ink,
            );
            painter.text(
                quote.min + vec2(93., 24.),
                Align2::LEFT_TOP,
                "Фотография",
                egui::FontId::proportional(12.),
                color("windowSubTextFg"),
            );
            if super::icon_button(
                ui,
                "editor-remove-reply",
                quote.right_center() - vec2(17., 0.),
                resource!("mediaview/title_viewer_button_close"),
                "Убрать ответ",
            )
            .clicked()
            {
                self.reply = false;
            }
        }
        let area = Rect::from_min_max(
            pos2(body.left(), photo_top),
            pos2(body.right(), (modal.bottom() - 196.).max(photo_top + 20.)),
        );
        let photo = fit(self.texture.size_vec2(), area);
        painter.image(self.texture.id(), photo, FULL, Color32::WHITE);
        if ui
            .interact(
                photo,
                ui.scope_id().with("editor-review-photo"),
                Sense::click(),
            )
            .clicked()
        {
            self.review = None;
            self.texture.set(
                raster::preview(&self.rendered),
                egui::TextureOptions::LINEAR,
            );
            return Outcome::Keep;
        }
        painter.text(
            pos2(body.left(), modal.bottom() - 173.),
            Align2::LEFT_TOP,
            "Для редактирования нажмите на изображение.",
            egui::FontId::proportional(12.),
            color("windowSubTextFg"),
        );
        ui.put(
            Rect::from_min_size(
                body.left_bottom() + vec2(0., -143.),
                vec2(166_f32.min(body.width()), 28.),
            ),
            egui::Checkbox::new(&mut self.as_file, "Отправить как файл"),
        );
        painter.text(
            pos2(body.left(), modal.bottom() - 98.),
            Align2::LEFT_BOTTOM,
            "Подпись",
            semibold(12.),
            ink,
        );
        let caption =
            Rect::from_min_size(body.left_bottom() + vec2(0., -95.), vec2(body.width(), 36.));
        ui.put(
            caption,
            egui::TextEdit::singleline(&mut self.caption)
                .frame(egui::Frame::NONE)
                .desired_width(body.width()),
        );
        painter.hline(body.x_range(), caption.bottom(), egui::Stroke::new(1., ink));
        let buttons = modal.right_bottom() - vec2(65., 28.);
        if text_button(
            ui,
            "editor-send",
            "Отправить",
            buttons,
            if can_send {
                ink
            } else {
                color("windowSubTextFg")
            },
            can_send,
        ) {
            return Outcome::Send {
                image: self.review.take().unwrap(),
                caption: self.caption.clone(),
                as_file: self.as_file,
                reply: self.reply,
            };
        }
        if text_button(
            ui,
            "editor-review-cancel",
            "Отмена",
            buttons - vec2(105., 0.),
            ink,
            true,
        ) || ui.input(|input| input.key_pressed(egui::Key::Escape))
        {
            return Outcome::Cancel;
        }
        Outcome::Keep
    }
}

fn rgb(value: u32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

fn media_menu_frame() -> egui::Frame {
    chats::popup_frame().fill(color("groupCallMenuBg"))
}

fn media_menu_row(
    ui: &mut egui::Ui,
    label: &str,
    icon: Option<&egui::TextureHandle>,
    shortcut: &str,
) -> egui::Response {
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::click());
    let pressed = response.is_pointer_button_down_on();
    if response.hovered() || pressed {
        let bg = if pressed {
            "groupCallMenuBgRipple"
        } else {
            "groupCallMenuBgOver"
        };
        ui.painter().rect_filled(row, 0., color(bg));
    }
    let fg = color("groupCallMembersFg");
    if let Some(icon) = icon {
        ui.painter().image(
            icon.id(),
            Rect::from_center_size(row.left_center() + vec2(26., 0.), Vec2::splat(24.)),
            FULL,
            color("mediaviewMenuFg"),
        );
    }
    let font = egui::FontId::proportional(13.);
    ui.painter().text(
        row.left_center() + vec2(51., 0.),
        Align2::LEFT_CENTER,
        label,
        font.clone(),
        fg,
    );
    if !shortcut.is_empty() {
        ui.painter().text(
            row.right_center() - vec2(16., 0.),
            Align2::RIGHT_CENTER,
            shortcut,
            font,
            color("groupCallMemberNotJoinedStatus"),
        );
    }
    response
}

fn to_original(point: Pos2, rotation: u8, flipped: bool) -> Pos2 {
    let mut result = match rotation % 4 {
        1 => pos2(point.y, 1. - point.x),
        2 => pos2(1. - point.x, 1. - point.y),
        3 => pos2(1. - point.y, point.x),
        _ => point,
    };
    if flipped {
        result.x = 1. - result.x;
    }
    result
}

fn fit(size: Vec2, area: Rect) -> Rect {
    Rect::from_center_size(
        area.center(),
        size * (area.width() / size.x).min(area.height() / size.y),
    )
}

enum Icon {
    Bitmap([&'static [u8]; 3]),
    Svg(&'static [u8]),
}

fn button(
    ui: &egui::Ui,
    key: &'static str,
    center: Pos2,
    icon: Icon,
    title: &str,
    active: bool,
    enabled: bool,
) -> egui::Response {
    let response = control(ui, key, center, vec2(42., 42.), title, active, enabled);
    let icon = match icon {
        Icon::Bitmap(mask) => assets::load_adaptive_mask(ui.ctx(), key, mask),
        Icon::Svg(data) => assets::load_svg_mask(ui.ctx(), key, data, 24),
    };
    ui.painter().image(
        icon.id(),
        Rect::from_center_size(center, Vec2::splat(24.)),
        FULL,
        button_color(&response, active, enabled),
    );
    response
}

fn glyph_button(
    ui: &egui::Ui,
    key: impl std::hash::Hash + std::fmt::Debug,
    center: Pos2,
    glyph: &str,
    title: &str,
    active: bool,
    enabled: bool,
) -> egui::Response {
    let response = control(ui, key, center, vec2(34., 34.), title, active, enabled);
    ui.painter().text(
        center,
        Align2::CENTER_CENTER,
        glyph,
        semibold(18.),
        button_color(&response, active, enabled),
    );
    response
}

fn text_button(
    ui: &egui::Ui,
    key: &'static str,
    text: &str,
    center: Pos2,
    ink: Color32,
    enabled: bool,
) -> bool {
    let response = control(ui, key, center, vec2(if text=="Установить фото"{160.}else{96.}, 42.), "", false, enabled);
    ui.painter()
        .text(center, Align2::CENTER_CENTER, text, semibold(14.), ink);
    response.clicked()
}

fn control(
    ui: &egui::Ui,
    key: impl std::hash::Hash + std::fmt::Debug,
    center: Pos2,
    size: Vec2,
    title: &str,
    active: bool,
    enabled: bool,
) -> egui::Response {
    let rect = Rect::from_center_size(center, size);
    let response = ui.interact(
        rect,
        ui.scope_id().with(key),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if enabled && (response.hovered() || active) {
        ui.painter().rect_filled(
            rect,
            size.y / 2.,
            Color32::from_white_alpha(if active { 42 } else { 22 }),
        );
    }
    if title.is_empty() {
        response
    } else {
        response.on_hover_text(title)
    }
}

fn button_color(response: &egui::Response, active: bool, enabled: bool) -> Color32 {
    color(if !enabled {
        "mediaviewPipPlaybackInactive"
    } else if active {
        "lightButtonFg"
    } else if response.hovered() {
        "mediaviewPipControlsFgOver"
    } else {
        "mediaviewPipControlsFg"
    })
}

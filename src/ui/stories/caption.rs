//! Media::Stories::CaptionFullView and OverlayWidget::updateControlsGeometry.
//! Keep the unelided galley for hit testing: Telegram entity offsets are UTF-16.
use super::*;
use crate::{
    telegram::settings_security::labels::tr,
    text::entities::TextWithEntities,
    ui::{
        assets,
        channel_tools::resource,
        emoji_panel::sticker_selector::Library,
        power,
        rich_text::{self, TextColors, TextLink},
        theme::{color, semibold},
    },
};
use egui::{FontId, Galley, Id, Stroke, Ui, UiBuilder, pos2, vec2};
const LINE: f32 = 18.;
const MARGIN: f32 = 11.;
const PADDING: f32 = 6.;

#[derive(Default)]
pub(super) struct State {
    pub(super) full: bool,
    revealed: bool,
    pub(super) visible: Vec<i64>,
}

fn shadows(ui: &Ui, geometry: Layout, bottom: Option<f32>, fade: f32) {
    let card = geometry.card;
    let img = assets::load_adaptive_mask(
        ui.ctx(),
        "mediaview/shadow_bottom",
        resource!("mediaview/shadow_bottom"),
    );
    let alpha = 0.6 * fade;
    if alpha > 0. {
        ui.painter().rect_filled(
            card,
            8.,
            Color32::from_black_alpha((alpha * 255.).round() as u8),
        );
    }
    let draw = |y: f32, inverse: bool| {
        let v = (card.top() - y) / 70.;
        let uv = Rect::from_min_max(pos2(0., v), pos2(1., v + card.height() / 70.));
        let uv = if inverse {
            Rect::from_min_max(pos2(0., 1. - uv.top()), pos2(1., 1. - uv.bottom()))
        } else {
            uv
        };
        let clip =
            Rect::from_min_size(pos2(card.left(), y), vec2(card.width(), 70.)).intersect(card);
        if clip.is_positive() {
            ui.painter().with_clip_rect(clip).add(
                egui::epaint::RectShape::filled(
                    card,
                    8.,
                    color("windowShadowFg").gamma_multiply(1. - alpha),
                )
                .with_texture(img.id(), uv),
            );
        }
    };
    if geometry.header.top() >= card.top() {
        draw(card.top(), true);
    }
    let top = bottom.map_or(ui.max_rect().bottom() - 70., |y| y - LINE);
    draw(top, false);
    if top + 70. < card.bottom() {
        let tail = Rect::from_min_max(pos2(card.left(), top + 70.), card.max);
        ui.painter()
            .with_clip_rect(tail)
            .rect_filled(card, 8., Color32::from_black_alpha(88));
    }
}

struct Caption<'a> {
    text: &'a TextWithEntities,
    galley: Arc<Galley>,
    library: &'a Library,
    ink: Color32,
    id: Id,
    width: f32,
}

impl Caption<'_> {
    fn paint(
        &self,
        ui: &mut Ui,
        state: &mut State,
        rect: Rect,
        elide: bool,
        enabled: bool,
    ) -> Option<TextLink> {
        let mut next = None;
        let revealed = state.revealed;
        let mut response = ui.interact(rect, self.id, Sense::click());
        let icons = rich_text::inline_emoji_rects(self.text, &self.galley, revealed);
        let mut more = false;
        let clip = ui.clip_rect().intersect(rect);
        let mut clips = [clip, Rect::NOTHING];
        if elide {
            let button = ui.painter().layout_no_wrap(
                tr("lng_stories_show_more", "Показать больше").into(),
                semibold(13.),
                self.ink,
            );
            let ellipsis =
                ui.painter()
                    .layout_no_wrap("…".into(), FontId::proportional(13.), self.ink);
            let row = &self.galley.rows[1];
            let x = rect.right() + MARGIN - 6. - button.size().x;
            let room = x - 6. - ellipsis.size().x - rect.left();
            let end = row
                .glyphs
                .iter()
                .map(|g| g.max_x() + row.pos.x)
                .take_while(|&x| x <= room)
                .last()
                .unwrap_or_default();
            let split = rect.top() + row.pos.y;
            let edge = rect.left() + end;
            clips[0].max.y = split.min(clip.bottom());
            clips[1] = clip.intersect(Rect::from_min_max(
                pos2(rect.left(), split),
                pos2(edge, rect.bottom()),
            ));
            let pos = pos2(x, rect.bottom() + PADDING - 4. - button.size().y);
            let area = Rect::from_min_max(pos2(edge, split), rect.max + vec2(MARGIN, PADDING));
            let r = ui
                .interact(area, self.id.with("more"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            ui.painter().galley(pos2(edge, split), ellipsis, self.ink);
            if r.hovered() && enabled {
                ui.painter().hline(
                    x..=x + button.size().x,
                    rect.bottom(),
                    Stroke::new(1., self.ink),
                );
            }
            ui.painter().galley(pos, button, self.ink);
            more = r.clicked();
        }
        for part in clips.into_iter().filter(|c| c.is_positive()) {
            let mut layer = ui.new_child(UiBuilder::new().max_rect(rect));
            layer.set_clip_rect(part);
            layer
                .painter()
                .galley(rect.min, self.galley.clone(), self.ink);
            for &(id, local) in &icons {
                let bounds = local.translate(rect.min.to_vec2());
                if !part.contains(bounds.center()) {
                    continue;
                }
                state.visible.push(id);
                self.library.paint_inline_preview(
                    &layer,
                    id,
                    bounds,
                    power::effective(ui.ctx()).emoji_chat,
                    self.ink,
                );
            }
            let mut target = response.clone();
            target.interact_rect = part;
            if let Some(entity) =
                rich_text::context::hovered(&target, &self.galley, self.text, revealed)
            {
                rich_text::context::underline(
                    &layer,
                    &target,
                    &self.galley,
                    entity.range,
                    color("mediaviewTextLinkFg"),
                );
            }
            // Spoiler painting and link lookup are clipped to the same visible row.
            let mut local = revealed;
            let (_, link) = rich_text::label_action(
                &mut layer,
                self.id,
                self.text,
                self.galley.clone(),
                &mut local,
                target,
                self.ink,
            );
            if enabled {
                if local && ui.input(|i| i.pointer.interact_pos().is_some_and(|p| part.contains(p)))
                {
                    state.revealed = true;
                }
                if link.is_some() {
                    next = link;
                }
            }
        }
        if enabled {
            response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            if (response.clicked() || more) && next.is_none() && revealed == state.revealed {
                state.full = !state.full;
            }
        }
        next
    }
}

pub(super) fn show(
    ui: &mut Ui,
    geometry: Layout,
    token: u64,
    state: &mut State,
    text: Option<&TextWithEntities>,
    library: &Library,
    enabled: bool,
    composing: bool,
) -> Option<TextLink> {
    state.visible.clear();
    let id = ui.scope_id().with(("stories-caption", token));
    let duration = power::interface_duration(ui.ctx(), 0.2);
    let fade = ui
        .ctx()
        .animate_bool_with_time(id.with("fade"), state.full || composing, duration);
    let Some(text) = text.filter(|t| !t.text.is_empty()) else {
        shadows(ui, geometry, None, fade);
        return None;
    };
    let card = geometry.card;
    let width = (card.width() - MARGIN * 2.).max(1.);
    let ink = color("mediaviewCaptionFg");
    let palette = TextColors {
        text: ink,
        link: color("mediaviewTextLinkFg"),
        mono: ink,
        spoiler: ink,
        ..TextColors::incoming()
    };
    let galley =
        rich_text::galley_with_emoji(ui, text, &palette, width, state.revealed, 13., library);
    let elide = galley.rows.len() > 4;
    let height = galley.size().y;
    let shown = if elide {
        galley.rows[1].pos.y + galley.rows[1].size.y
    } else {
        height
    };
    let collapsed = card.bottom() - PADDING - shown;
    shadows(ui, geometry, Some(collapsed), fade);
    let caption = Caption {
        text,
        galley,
        library,
        ink,
        id,
        width,
    };
    let progress = ui
        .ctx()
        .animate_bool_with_time(id.with("expand"), state.full, duration);
    let bottom = PADDING + LINE * progress;
    let top = geometry
        .header
        .bottom()
        .max(card.top())
        .min(card.bottom() - 1.);
    let full_height = (height + PADDING * 2. + LINE).min(card.bottom() - top);
    let anim_top = egui::lerp(
        (collapsed - PADDING)..=(card.bottom() - full_height),
        progress,
    );
    if progress < 1. {
        let rect = Rect::from_min_max(
            pos2(card.left() + MARGIN, anim_top + PADDING),
            pos2(card.right() - MARGIN, card.bottom() - bottom),
        );
        return caption.paint(ui, state, rect, elide && progress <= 0., enabled);
    }
    let outer = Rect::from_min_max(pos2(card.left(), top), card.max);
    let outside = ui.interact(outer, id.with("outside"), Sense::click());
    let mut child = ui.new_child(UiBuilder::new().max_rect(outer));
    child.spacing_mut().item_spacing = Vec2::ZERO;
    child.set_clip_rect(child.clip_rect().intersect(outer));
    let result = egui::ScrollArea::vertical()
        .id_salt(id.with("scroll"))
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            let offset = PADDING + (outer.height() - full_height).max(0.);
            let (area, _) = ui.allocate_exact_size(
                vec2(outer.width(), offset + height + bottom),
                Sense::hover(),
            );
            let rect =
                Rect::from_min_size(area.min + vec2(MARGIN, offset), vec2(caption.width, height));
            caption.paint(ui, state, rect, false, enabled)
        })
        .inner;
    if enabled && outside.clicked() {
        state.full = false;
    }
    result
}

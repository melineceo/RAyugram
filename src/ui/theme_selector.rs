use crate::ui::theme::Embedded;
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, Vec2};

struct Swatch {
    theme: Embedded,
    label: &'static str,
    background: u32,
    sent: u32,
    received: u32,
    radio: u32,
}

// window/themes/window_themes_embedded.cpp, EmbeddedThemes(), in display order.
// CloudListCheck::ensureContrast derives the inactive radio from the active one.
const THEMES: [Swatch; 4] = [
    Swatch {
        theme: Embedded::Classic,
        label: "Классика",
        background: 0x9bd494,
        sent: 0xeaffdc,
        received: 0xffffff,
        radio: 0xffffff,
    },
    Swatch {
        theme: Embedded::DayBlue,
        label: "Дневная",
        background: 0x7ec4ea,
        sent: 0xd7f0ff,
        received: 0xffffff,
        radio: 0xffffff,
    },
    Swatch {
        theme: Embedded::Night,
        label: "Цветная",
        background: 0x485761,
        sent: 0x5ca7d4,
        received: 0x6b808d,
        radio: 0x5ca7d4,
    },
    Swatch {
        theme: Embedded::NightGreen,
        label: "Ночная",
        background: 0x485761,
        sent: 0x6b808d,
        received: 0x6b808d,
        radio: 0x75bfb5,
    },
];

// lib_ui/style/style_core.cpp, EnsureContrast. All input colours here are opaque.
fn radio_contrast(over: Color32, under: Color32) -> Color32 {
    let [r, g, b] = [over.r(), over.g(), over.b()].map(i32::from);
    let [ur, ug, ub] = [under.r(), under.g(), under.b()].map(i32::from);
    let mean = (r + ur) / 2;
    let distance = (((512 + mean) * (r - ur).pow(2)) >> 8)
        + 4 * (g - ug).pow(2)
        + (((767 - mean) * (b - ub).pow(2)) >> 8);
    if distance > 64 * 64 * 4 {
        return over;
    }
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let light = (max + min + 1) / 2;
    let beneath = (ur.max(ug).max(ub) + ur.min(ug).min(ub) + 1) / 2;
    let next = if light > beneath && light <= 191 {
        light + 64
    } else if light < beneath && light >= 64 {
        light - 64
    } else if beneath > 128 {
        beneath - 64
    } else {
        beneath + 64
    };
    let old_span = (max + min).min(510 - max - min) as f32;
    let factor = if old_span > 0. {
        (2 * next.min(255 - next)) as f32 / old_span
    } else {
        0.
    };
    let channel = |c| {
        (next as f32 + (c as f32 - (max + min) as f32 / 2.) * factor)
            .round()
            .clamp(0., 255.) as u8
    };
    Color32::from_rgb(channel(r), channel(g), channel(b))
}

pub fn show(ui: &mut egui::Ui, accents: &[Option<u32>; 4]) -> Option<Embedded> {
    let (row, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 10. + 99. + 18. + 8.),
        Sense::hover(),
    );
    let width = (row.width() - 44.).max(0.);
    let card_width = ((width - 12.) / 4.).floor().min(80.);
    if card_width <= 0. {
        return None;
    }
    let gap = (width - 4. * card_width) / 3.;
    let mut chosen = None;
    for (i, sample) in THEMES.iter().enumerate() {
        let colorize = |value| {
            sample
                .theme
                .preview_color(value, accents[sample.theme as usize])
        };
        let left = row.left() + (22. + i as f32 * (card_width + gap)).round();
        let origin = egui::pos2(left, row.top() + 10.);
        let preview = Rect::from_min_size(origin, egui::vec2(card_width, 92.));
        let target = Rect::from_min_size(origin, egui::vec2(card_width, 117.));
        let id = egui::Id::unique(("embedded-theme", i));
        let response = ui
            .interact(target, id, Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let selected = !Embedded::custom() && sample.theme == Embedded::current();
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::RadioButton,
                ui.is_enabled(),
                selected,
                sample.label,
            )
        });
        let painter = ui
            .painter()
            .with_clip_rect(ui.clip_rect().intersect(target));
        painter.rect_filled(preview, 6., colorize(sample.background));
        for (x, y, color) in [
            (6., 8., sample.received),
            (card_width - 46., 28., sample.sent),
        ] {
            painter.rect_filled(
                Rect::from_min_size(origin + egui::vec2(x, y), egui::vec2(40., 14.)),
                2.,
                colorize(color),
            );
        }
        let center = egui::pos2(preview.center().x, preview.bottom() - 23.);
        let value = ui.ctx().animate_bool_with_time(
            id.with("checked"),
            selected,
            super::power::interface_duration(ui.ctx(), 0.15),
        );
        let color = radio_contrast(colorize(sample.radio), colorize(sample.background));
        let radio = Color32::from_rgba_unmultiplied(
            color.r(),
            color.g(),
            color.b(),
            (192. + 63. * value).round() as u8,
        );
        painter.circle_stroke(center, 8., Stroke::new(2., radio));
        if value > 0. {
            painter.circle_filled(center, 5. * value, radio);
        }
        let palette = crate::ui::style::SemanticPalette::current();
        let text_color = if selected {
            palette.window_active_text_fg
        } else {
            palette.window_sub_text_fg
        };
        let (text, _) = super::appearance::elided_text(
            ui,
            sample.label,
            FontId::proportional(13.),
            text_color,
            card_width,
        );
        painter.text(
            egui::pos2(center.x, origin.y + 99.),
            Align2::CENTER_TOP,
            text,
            FontId::proportional(13.),
            text_color,
        );
        if response.clicked() && !selected {
            chosen = Some(sample.theme);
        }
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radio_preserves_contrast_when_accent_matches_the_background() {
        let grey = Color32::from_gray(100);
        assert_eq!(radio_contrast(grey, grey), Color32::from_gray(164));
        assert_eq!(
            radio_contrast(Color32::WHITE, Color32::BLACK),
            Color32::WHITE
        );
    }

    #[test]
    fn cards_shrink_with_panel_and_select_clicked_theme() {
        let ctx = egui::Context::default();
        crate::ui::theme::install_theme(&ctx);
        Embedded::Night.select(&ctx);
        let frame = |width, events| {
            let mut chosen = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 260.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| chosen = show(ui, &[None; 4]),
            );
            output.textures_delta.clear();
            chosen
        };
        let card = |n: usize| {
            ctx.read_response(egui::Id::unique(("embedded-theme", n)))
                .unwrap()
                .rect
        };
        assert!(frame(408., vec![]).is_none());
        assert_eq!(card(0).width(), 80.);
        frame(300., vec![]);
        frame(300., vec![]);
        let compact = card(1);
        assert!(compact.width() < 80. && compact.width() > 40.);
        assert!(card(2).left() - compact.right() >= 4.);
        let pos = compact.center();
        for pressed in [true, false] {
            let event = egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            let chosen = frame(300., vec![egui::Event::PointerMoved(pos), event]);
            if !pressed {
                assert_eq!(chosen, Some(Embedded::DayBlue));
            }
        }
    }
}

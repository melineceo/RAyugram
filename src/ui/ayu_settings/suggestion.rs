use super::*;
use crate::ui::settings_store::business::header;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct Suggestion {
    pub visible: bool,
    pub busy: bool,
    pub dismissing: bool,
    pub expires: i64,
    pub result: Option<(String,Instant)>,
    change: bool,
    animation: header::State,
}

impl Suggestion {
    pub(crate) fn link_copied(&mut self) {
        self.result = Some(("Ссылка скопирована в буфер обмена.".into(), Instant::now()));
    }

    pub(super) fn close(&mut self) {
        self.change = false;
        self.animation = Default::default();
        self.result = None;
    }
}

const HELP: &str = "https://telegram.org/faq#q-i-have-a-new-phone-number-what-do-i-do";

pub(super) fn copied_toast(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    if let Some((text,start))=&app.suggestion.result {
        if start.elapsed() < Duration::from_millis(1500) {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            egui::Area::new(egui::Id::unique("settings-link-copied"))
                .order(egui::Order::Tooltip)
                .interactable(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ui.ctx(), |ui| {
                    egui::Frame::new()
                        .fill(palette_color("toastBg"))
                        .corner_radius(8.)
                        .inner_margin(egui::Margin::symmetric(18, 12))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(text)
                                    .color(palette_color("toastFg"))
                                    .size(13.),
                            );
                        });
                });
        } else {
            app.suggestion.result = None;
        }
    }
}

pub(super) fn show(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    if !app.suggestion.visible || app.ayu.streamer_mode || app.suggestion.dismissing {
        return;
    }
    let Some(phone) = app.profile.as_ref().and_then(|p| p.phone.as_deref()) else {
        return;
    };
    let phone = crate::telegram::profile::format_phone(phone);
    let title = format!("{phone} всё ещё Ваш номер?");
    let width = ui.available_width();
    let (heading, _) = ui.allocate_exact_size(Vec2::new(width, 40.), Sense::hover());
    ui.painter().text(
        heading.left_center() + Vec2::new(24., 2.),
        Align2::LEFT_CENTER,
        title,
        semibold(14.),
        palette_color("windowActiveTextFg"),
    );
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width - 48.;
    let format = egui::TextFormat {
        font_id: FontId::proportional(14.),
        line_height: Some(22.),
        color: palette_color("windowFg"),
        ..Default::default()
    };
    job.append(
        "Чтобы Вы всегда могли зайти в Telegram, важно указать актуальный номер телефона. ",
        0.,
        format.clone(),
    );
    let start = job.text.chars().count();
    job.append(
        "Подробнее",
        0.,
        egui::TextFormat {
            color: palette_color("windowActiveTextFg"),
            ..format
        },
    );
    let galley = ui.painter().layout_job(job);
    let (intro, _) = ui.allocate_exact_size(Vec2::new(width, galley.size().y), Sense::hover());
    let origin = intro.min + Vec2::new(24., 0.);
    let mut offset = 0;
    for (i, row) in galley.rows.iter().enumerate() {
        if offset + row.glyphs.len() > start {
            let x = row.glyphs[start.saturating_sub(offset)].pos.x;
            let rect = Rect::from_min_max(
                origin + row.pos.to_vec2() + Vec2::new(x, 0.),
                origin + row.rect().max.to_vec2(),
            );
            let link = ui
                .interact(rect, ui.scope_id().with(("phone-help", i)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if link.hovered() {
                ui.painter().hline(
                    rect.x_range(),
                    rect.bottom() - 2.,
                    (1., palette_color("windowActiveTextFg")),
                );
            }
            if link.clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(HELP));
            }
        }
        offset += row.glyphs.len();
    }
    ui.painter()
        .galley(origin, galley, palette_color("windowFg"));
    ui.add_space(12.);
    let (buttons, _) = ui.allocate_exact_size(Vec2::new(width, 36.), Sense::hover());
    let half = (width - 44. - 10.) / 2.;
    for (index, label) in ["Да", "Нет"].into_iter().enumerate() {
        let rect = Rect::from_min_size(
            buttons.min + Vec2::new(22. + index as f32 * (half + 10.), 0.),
            Vec2::new(half, 36.),
        );
        let button = ui
            .interact(
                rect,
                ui.scope_id().with(("phone-confirm", index)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        let bg = if button.is_pointer_button_down_on() {
            "activeButtonBgRipple"
        } else if button.hovered() {
            "activeButtonBgOver"
        } else {
            "activeButtonBg"
        };
        ui.painter().rect_filled(rect, 18., palette_color(bg));
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            semibold(13.),
            palette_color("activeButtonFg"),
        );
        if button.clicked() {
            if index == 0 {
                app.check_phone_suggestion(true);
            } else {
                app.suggestion.change = true;
            }
        }
    }
    ui.add_space(12.);
    divider_bar(ui);
    if !app.suggestion.change {
        return;
    }
    let mut done = false;
    let response = egui::Modal::new(egui::Id::unique("change-phone-info"))
        .frame(egui::Frame::new().fill(palette_color("boxBg")).corner_radius(5.))
        .show(ui.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(320., 150.), Sense::hover());
            let ink = palette_color("windowFg");
            let paragraph = ui.painter().layout("Как можно скорее измените номер телефона в официальном мобильном приложении Telegram.".into(),
                FontId::proportional(14.), ink, 276.);
            let pos = rect.min + Vec2::new(24., 24.);
            if let Some(row) = paragraph.rows.last() {
                let center = pos + row.rect().right_center().to_vec2() + Vec2::new(12., 0.);
                header::paint(ui, &mut app.suggestion.animation, header::Art::ChangeNumber, Rect::from_center_size(center, Vec2::splat(18.)));
            }
            ui.painter().galley(pos, paragraph, ink);
            let ok = Rect::from_center_size(rect.right_bottom() - Vec2::new(35., 27.), Vec2::new(46., 36.));
            let button = ui.interact(ok, ui.scope_id().with("ok"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            if button.hovered() { ui.painter().rect_filled(ok, 5., palette_color("windowBgOver")); }
            ui.painter().text(ok.center(), Align2::CENTER_CENTER, "OK", semibold(14.), palette_color("windowActiveTextFg"));
            done = button.clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter));
        });
    if done || response.should_close() {
        app.suggestion.close();
    }
}

//! Window::Controller::openInMediaView uses a strict-cancel ConfirmBox.
//! Only the explicit "Нет" button proceeds in normal mode.
use super::*;
use crate::ui::{
    calls::join,
    channel_settings,
    theme::{color, semibold},
};
use egui::{FontId, TextFormat, pos2, vec2};

pub(super) fn ghost(root: &egui::Ui, app: &mut RAyugramApp) {
    let mut decision = None;
    let response = join::dialog(root, "story-ghost-confirm").show(root.ctx(), |ui| {
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = 272.;
        for (s, font) in [
            ("Вы хотите включить ", FontId::proportional(14.)),
            ("Режим призрака", semibold(14.)),
            (" перед просмотром истории?", FontId::proportional(14.)),
        ] {
            job.append(
                s,
                0.,
                TextFormat {
                    font_id: font,
                    line_height: Some(22.),
                    color: color("boxTextFg"),
                    ..Default::default()
                },
            );
        }
        let text = ui.painter().layout_job(job);
        let (r, _) =
            ui.allocate_exact_size(vec2(320., 48. + text.size().y + 8. + 54.), Sense::hover());
        join::heading(ui, r, "Режим призрака");
        ui.painter()
            .galley(r.min + vec2(24., 48.), text, color("windowFg"));
        let bar = Rect::from_min_max(pos2(r.left(), r.bottom() - 54.), r.max);
        let (yes, left) =
            channel_settings::modal_footer_button(ui, bar, r.right() - 10., "Да", true);
        let (no, _) = channel_settings::modal_footer_button(ui, bar, left - 6., "Нет", true);
        if no {
            decision = Some(false);
        }
        if yes || ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
            decision = Some(true);
        }
    });
    if response.should_close() {
        close(app);
    } else if let Some(enable) = decision {
        if enable
            && !app
                .ayu
                .ghost_profile(app.account.id as u64)
                .is_ghost_mode_active()
        {
            app.set_ghost_mode(true);
            app.story_view.temporary_ghost = true;
        }
        app.story_view.ask = false;
        load(app);
        root.ctx().request_repaint();
    }
}

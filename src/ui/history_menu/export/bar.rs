//! Export::View::TopBar uses the single-chat progress row above the
//! message column, including while the export panel is hidden.
use super::*;
use unicode_segmentation::UnicodeSegmentation;

const HEIGHT: f32 = 35.; // mediaPlayerHeight
const PADDING: f32 = 9. + 8.; // mediaPlayerPlayLeft + mediaPlayerPadding

pub(in crate::ui) fn show(ui: &mut Ui, app: &mut RAyugramApp, list_only: bool) {
    if app.ayu.streamer_mode || app.passcode.locked() || app.signing_out {
        return;
    }
    let Some(panel) = &mut app.export_panel else {
        return;
    };
    let Phase::Running { control, .. } = &panel.phase else {
        return;
    };
    if control.cancelled()
        || !panel
            .dialog
            .matches(app.account.id, app.auth_generation, panel.dialog.chat)
    {
        return;
    }
    let p = control.snapshot();
    let activate = if list_only {
        egui::Panel::top("export-in-dialogs")
            .frame(egui::Frame::NONE)
            .show_separator_line(false)
            .exact_size(HEIGHT + 1.)
            .show(ui, |ui| paint(ui, &panel.dialog, &p))
            .inner
    } else {
        paint(ui, &panel.dialog, &p)
    };
    if activate {
        panel.visible = true;
        panel.raise = true;
    }
    ui.ctx().request_repaint_after(Duration::from_millis(160));
}

fn middle(ui: &Ui, text: &str, width: f32) -> String {
    let fits = |s: &str| {
        ui.painter()
            .layout_no_wrap(s.to_owned(), FontId::proportional(13.), color("windowFg"))
            .size()
            .x
            <= width
    };
    if width <= 0. || !fits("…") {
        return String::new();
    }
    if fits(text) {
        return text.to_owned();
    }
    let parts: Vec<_> = text.graphemes(true).collect();
    let render = |n: usize| {
        format!(
            "{}…{}",
            parts[..n.div_ceil(2)].concat(),
            parts[parts.len() - n / 2..].concat()
        )
    };
    let mut keep = 0;
    let mut end = parts.len();
    while keep + 1 < end {
        let i = keep + (end - keep) / 2;
        if fits(&render(i)) { keep = i } else { end = i }
    }
    render(keep)
}

fn paint(ui: &mut Ui, dialog: &Dialog, p: &Progress) -> bool {
    let gap = ui.spacing().item_spacing.y;
    ui.spacing_mut().item_spacing.y = 0.;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT + 1.), Sense::hover());
    ui.spacing_mut().item_spacing.y = gap;
    let mut hit = r;
    hit.max.y -= 1.;
    let response = ui
        .interact(
            hit,
            ui.scope_id().with(("export-bar", dialog.chat)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let painter = ui.painter_at(r);
    painter.rect_filled(r, 0., color("mediaPlayerBg"));
    painter.rect_filled(
        Rect::from_min_max(hit.left_bottom(), r.max),
        0.,
        color("shadowFg"),
    );
    let value = p
        .total
        .filter(|n| *n > 0)
        .map_or(0., |n| (p.messages as f32 / n as f32).min(1.));
    if value > 0. {
        let start = r.left_bottom() - vec2(0., 4.);
        painter.rect_filled(
            Rect::from_min_size(start, vec2((value * r.width()).round(), 4.)),
            0.,
            color("mediaPlayerActiveFg"),
        );
    }
    let title = tr("lng_export_progress_title", "Экспорт данных");
    let fg = color("windowFg");
    let font = FontId::proportional(13.);
    let space = painter
        .layout_no_wrap(" ".into(), font.clone(), fg)
        .size()
        .x;
    let painter = painter.with_clip_rect(r.shrink2(vec2(PADDING.min(r.width() * 0.5), 0.)));
    let mut point = r.min + vec2(PADDING, 17.);
    let title = painter.text(
        point,
        Align2::LEFT_CENTER,
        title.as_ref(),
        semibold(13.),
        fg,
    );
    point.x = title.right();
    let dash = painter.text(point, Align2::LEFT_CENTER, " –", font.clone(), fg);
    point.x = dash.right() + space;
    let (label, info) = if p.total.is_none() && p.messages == 0 && p.file.is_none() {
        (
            tr("lng_export_state_initializing", "Подготовка...").into_owned(),
            String::new(),
        )
    } else if dialog.topic.is_some() {
        (
            tr("lng_export_state_chats", "Чаты").into_owned(),
            "1 / 1".to_owned(),
        )
    } else {
        (
            dialog.title.clone(),
            p.total
                .filter(|n| *n > 0)
                .map_or_else(String::new, |n| format!("{} / {n}", p.messages)),
        )
    };
    let info_width = if info.is_empty() {
        0.
    } else {
        painter
            .layout_no_wrap(info.clone(), font.clone(), fg)
            .size()
            .x
            + space
    };
    let room = r.right() - PADDING - point.x - info_width;
    let shown = middle(ui, &label, room);
    let middle = painter.text(point, Align2::LEFT_CENTER, shown, font.clone(), fg);
    if !info.is_empty() {
        point.x = (middle.right() + space)
            .min(r.right() - PADDING - info_width + space)
            .max(point.x);
        painter.text(
            point,
            Align2::LEFT_CENTER,
            info,
            font,
            color("windowSubTextFg"),
        );
    }
    response.clicked()
}

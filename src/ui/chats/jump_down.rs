//! chat_helpers.style::historyToDown, JumpDownButton::paintEvent and
//! HistoryView::CornerButtons::updatePositions. The upper 10px are part of
//! the button even without a counter. Only the icon is shifted down.
use super::{chat_icons, paint_icon, palette_color as color, semibold};
use crate::ui::power;
use eframe::egui::{self, CursorIcon, Id, Rect, Sense, Vec2, vec2};

pub(super) fn id(chat: i64, pinned: bool) -> Id {
    Id::unique((
        if pinned {
            "pins-to-down"
        } else {
            "history-to-down"
        },
        chat,
    ))
}

// Message context menus use container_secondary_clicked, which includes
// overlays on the same layer. Give the floating button its own input area.
pub(super) fn covers(ctx: &egui::Context, chat: i64, pinned: bool) -> bool {
    ctx.read_response(id(chat, pinned))
        .is_some_and(|hit| hit.contains_pointer())
}

pub(in crate::ui) fn button(ui: &egui::Ui, area: Rect, id: Id, show: bool, unread: usize) -> bool {
    let progress = ui.ctx().animate_bool_with_time_and_easing(
        id.with("visible"),
        show,
        power::interface_duration(ui.ctx(), 0.15),
        |t| t,
    );
    if progress <= 0. {
        return false;
    }
    let rect = Rect::from_min_size(
        area.right_bottom() - vec2(64., (72. * progress).round()),
        vec2(52., 62.),
    );
    let hit = ui
        .interact(rect.intersect(area), id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let painter = ui.painter().with_clip_rect(area);
    let button = Rect::from_min_size(rect.min + vec2(0., 10.), Vec2::splat(52.));
    let icons = chat_icons(ui.ctx());
    let down = hit.is_pointer_button_down_on();
    let over = hit.hovered() || down;
    paint_icon(
        &painter,
        &icons.down_shadow,
        button,
        color("historyToDownShadow"),
    );
    paint_icon(
        &painter,
        &icons.down_circle,
        button,
        color(if over {
            "historyToDownBgOver"
        } else {
            "historyToDownBg"
        }),
    );
    if down && ui.input(|i| i.pointer.primary_down()) {
        painter.circle_filled(button.center(), 21., color("historyToDownBgRipple"));
    }
    paint_icon(
        &painter,
        &icons.down_arrow,
        button,
        color(if over {
            "historyToDownFgOver"
        } else {
            "historyToDownFg"
        }),
    );
    if unread > 0 {
        let text = if unread >= 100_000 {
            format!("..{:04}", unread % 10000)
        } else {
            unread.to_string()
        };
        let fg = color("dialogsUnreadFg");
        let g = painter.layout_no_wrap(text, semibold(13.), fg);
        let center = rect.center_top() + vec2(0., 11.);
        painter.rect_filled(
            Rect::from_center_size(center, vec2((g.size().x + 10.).max(22.), 22.)),
            11.,
            color("dialogsUnreadBg"),
        );
        painter.galley(center - g.size() / 2., g, fg);
    }
    hit.clicked()
}

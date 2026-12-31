use super::{MainAction, palette_color, semibold};
use crate::app::RAyugramApp;
use crate::model::{Chat, Message};
use crate::telegram::forum::{GENERAL, Topic};
use eframe::egui::{self, Color32, Rect, Sense, Vec2};

// msgNameFont (18 px line height) and topicButtonPadding (3 px on each edge).
const HEIGHT: f32 = 24.;
const LEFT: f32 = 6.;
const RIGHT: f32 = 16.;
const ICON: f32 = 16.;
const ICON_GAP: f32 = 4.;

pub(super) fn topic<'a>(
    app: &'a RAyugramApp,
    chat: &Chat,
    message: &Message,
    attached_previous: bool,
) -> Option<&'a Topic> {
    if !chat.forum || attached_previous || app.forum.chat != Some(chat.id) || !app.forum.all {
        return None;
    }
    let topic_id = message.forum_topic_id.unwrap_or(GENERAL);
    app.forum.topics.iter().find(|topic| topic.id == topic_id)
}

pub(in crate::ui) fn width(ui: &egui::Ui, app: &RAyugramApp, topic: &Topic) -> f32 {
    ui.painter()
        .layout_no_wrap(title(app, topic), semibold(13.), Color32::PLACEHOLDER)
        .size()
        .x
        + LEFT
        + icon_width(topic)
        + RIGHT
}

fn title(app: &RAyugramApp, topic: &Topic) -> String {
    let title = app.display_text(&topic.title);
    if topic.id == GENERAL {
        format!("# {title}")
    } else {
        title.to_owned()
    }
}

fn icon_width(topic: &Topic) -> f32 {
    if topic.id != GENERAL && topic.icon.is_some() {
        ICON + ICON_GAP
    } else {
        0.
    }
}

pub(in crate::ui) const fn height() -> f32 {
    HEIGHT
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: i64,
    message: i32,
    topic: &Topic,
    available: f32,
    outgoing: bool,
    action: &mut Vec<MainAction>,
) {
    let hit = draw(ui, app, topic, available, outgoing);
    if hit.clicked {
        action.push(MainAction::OpenForumMessage(chat, topic.id, message));
    }
    if let Some(icon) = hit.load {
        action.push(MainAction::LoadForumBadge(icon));
    }
}

#[derive(Default)]
pub(in crate::ui) struct Hit {
    pub clicked: bool,
    pub load: Option<crate::telegram::stickers::Item>,
}

// Admin log entries use local message ids, so their links open the topic
// without requesting a jump to an item that is not part of its history.
pub(in crate::ui) fn draw(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    topic: &Topic,
    available: f32,
    outgoing: bool,
) -> Hit {
    let mut hit = Hit::default();
    let width = width(ui, app, topic).min(available).max(HEIGHT);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, HEIGHT), Sense::click());
    if !ui.is_rect_visible(rect) {
        return hit;
    }
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    hit.clicked = response.clicked();
    let foreground = palette_color(if outgoing {
        "msgOutServiceFg"
    } else {
        "msgInServiceFg"
    });
    let opacity = if response.is_pointer_button_down_on() {
        0.25
    } else {
        0.125
    };
    ui.painter()
        .rect_filled(rect, HEIGHT / 2., foreground.gamma_multiply(opacity));
    if topic.id != GENERAL
        && let Some(icon) = &topic.icon
    {
        let icon_rect = Rect::from_center_size(
            egui::pos2(rect.left() + LEFT + ICON / 2., rect.center().y),
            Vec2::splat(ICON),
        );
        let media = &app.emoji_panel.media;
        let tint = if icon.uses_text_color() {
            foreground
        } else {
            Color32::WHITE
        };
        let animate = crate::ui::power::effective(ui.ctx()).emoji_chat;
        if !media.paint_loaded_preview(ui, icon, icon_rect, animate, false, tint)
            && media.can_request_preview(icon)
        {
            hit.load = Some(icon.clone());
        }
    }
    let text_left = rect.left() + LEFT + icon_width(topic);
    let mut job = egui::text::LayoutJob::simple(
        title(app, topic),
        semibold(13.),
        foreground,
        (rect.right() - RIGHT - text_left).max(0.),
    );
    job.wrap.max_rows = 1;
    let title = ui.painter().layout_job(job);
    ui.painter().galley(
        egui::pos2(text_left, rect.center().y - title.size().y / 2.),
        title,
        foreground,
    );
    let arrow = crate::ui::assets::load_adaptive_mask(
        ui.ctx(),
        "history-topic-arrow",
        crate::ui::channel_tools::resource!("dialogs/dialogs_topic_arrow"),
    );
    crate::ui::paint_icon(
        ui.painter(),
        &arrow,
        Rect::from_center_size(
            egui::pos2(rect.right() - 9., rect.center().y),
            Vec2::new(8., 12.),
        ),
        foreground,
    );
    hit
}

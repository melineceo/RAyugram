//! Recent senders in a managed channel inbox (AyuGram Dialogs::TopicsView).
use super::*;
use crate::telegram::saved::Source;

const SHOW: usize = 5;
const AVATAR: f32 = 18.;
const LABEL: f32 = AVATAR + 3.;
const NEXT: f32 = 8.;
const ARROW: f32 = 8.;

fn recent(rows: &[Source], top: i32) -> Vec<&Source> {
    // Date order is independent of the pinned order in the tabs. Only the
    // sender of the preview message can move ahead of the other recent ones.
    let mut list = Vec::<&Source>::with_capacity(SHOW + 1);
    for row in rows {
        let i = list.partition_point(|other| other.date >= row.date);
        if i < SHOW {
            list.insert(i, row);
            list.truncate(SHOW);
        }
    }
    if top > 0
        && let Some(i) = list.iter().position(|row| row.top_message == top)
    {
        list[..=i].rotate_right(1);
    }
    list
}

fn boxes(line: Rect, title: f32, message: f32) -> (Rect, Rect) {
    let first = title.min((line.width() - 8.).max(0.));
    let second = (message + ARROW).min(line.width());
    let x = line.left() - 8.;
    let y = line.top() - 3.;
    let bottom = line.bottom() + 18. + 3.;
    if (first - second).abs() <= NEXT * 0.5 {
        return (
            Rect::from_min_max(
                egui::pos2(x, y),
                egui::pos2(x + first.max(second) + 16., bottom),
            ),
            Rect::NOTHING,
        );
    }
    let middle = line.bottom() + if first < second { -3. } else { 3. };
    (
        Rect::from_min_max(egui::pos2(x, y), egui::pos2(x + first + 16., middle)),
        Rect::from_min_max(egui::pos2(x, middle), egui::pos2(x + second + 16., bottom)),
    )
}

#[derive(Default)]
pub(super) struct Jump {
    pub(super) clicked: Option<i64>,
    pub(super) reserve: f32,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    rows: &[Source],
    response: &Response,
    active: bool,
    bounds: Rect,
    name: Color32,
    preview: Color32,
    message_width: impl Fn(&egui::Ui) -> f32,
) -> Jump {
    let mut result = Jump::default();
    let mut x = bounds.left();
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
    let painter = ui.painter_at(bounds);
    for (index, topic) in recent(rows, chat.top_message).into_iter().enumerate() {
        let jump = index == 0
            && !active
            && topic.unread
            && chat.top_message > 0
            && chat.top_message == topic.top_message;
        let right = bounds.right() - if jump { 8. } else { 0. };
        if right - x < 10. {
            break;
        }
        let fg = if topic.unread { name } else { preview };
        let font = if topic.unread {
            semibold(13.)
        } else {
            FontId::proportional(13.)
        };
        let has_avatar = right - x >= LABEL + 8.;
        let left = x + if has_avatar { LABEL } else { 0. };
        let text = if has_avatar {
            topic.short_title.as_deref().unwrap_or(&topic.title)
        } else {
            "…"
        };
        let text = ellipsize_emoji(&ui, text, font.clone(), fg, right - left);
        let width = emoji_width(&ui, &text, &font, fg).min(right - left);
        if jump {
            let message = message_width(&ui).min((bounds.width() - ARROW).max(0.));
            let (a, b) = boxes(bounds, left - x + width, message);
            let hit = |p| a.contains(p) || b.contains(p);
            if response.clicked() && response.interact_pointer_pos().is_some_and(hit) {
                result.clicked = Some(topic.id);
            }
            let ink = if response.hovered() {
                "dialogsRippleBg"
            } else {
                "dialogsBgOver"
            };
            let mut bg = palette_color(ink);
            if response.hover_pos().is_some_and(hit) {
                bg = bg.lerp_to_gamma(preview, 0.1);
            }
            let bg_painter = ui.painter_at(response.rect);
            let radius = egui::CornerRadius::same(11);
            if b.is_positive() {
                let small = ((a.width() - b.width()).abs() * 0.5).min(11.) as u8;
                bg_painter.rect_filled(
                    a,
                    egui::CornerRadius {
                        sw: 0,
                        se: small,
                        ..radius
                    },
                    bg,
                );
                bg_painter.rect_filled(
                    b,
                    egui::CornerRadius {
                        nw: 0,
                        ne: small,
                        ..radius
                    },
                    bg,
                );
                let join = a.right().min(b.right()) - small as f32;
                bg_painter.rect_filled(
                    Rect::from_center_size(
                        egui::pos2(join, a.bottom()),
                        Vec2::splat(2. * small as f32),
                    ),
                    0.,
                    bg,
                );
            } else {
                bg_painter.rect_filled(a, radius, bg);
            }
            let arrow = crate::ui::assets::load_adaptive_mask(
                ui.ctx(),
                "forum-topic-jump",
                crate::ui::channel_tools::resource!("dialogs/dialogs_topic_arrow"),
            );
            paint_icon(
                &bg_painter,
                &arrow,
                Rect::from_min_size(
                    egui::pos2(bounds.left() + message + 3., bounds.bottom() + 3.),
                    Vec2::new(8., 12.),
                ),
                preview,
            );
            result.reserve = ARROW;
        }
        if has_avatar {
            let avatar = Rect::from_min_size(egui::pos2(x, bounds.top()), Vec2::splat(AVATAR));
            crate::ui::direct_topics::paint_avatar(&mut ui, app, topic, avatar);
            if !topic.deleted {
                app.request_avatar(topic.id);
            }
        }
        paint_emoji_text(
            &painter,
            &ui,
            &text,
            &font,
            fg,
            egui::pos2(left, bounds.top()),
        );
        x = left + width + if jump { 14. } else { NEXT };
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_order_is_distinct_from_recent_senders_and_matching_sender_moves_first() {
        let rows = [2, 3, 5, 8, 6, 9, 1].map(|id| Source {
            avatar_peer: None,
            id,
            deleted: false,
            title: id.to_string(),
            peer: grammers_tl_types::enums::InputPeer::PeerSelf,
            pinned: id == 2,
            date: id as i32,
            top_message: id as i32,
            unread: false,
            short_title: None,
            preview: String::new(),
        });
        let order = |id| {
            recent(&rows, id)
                .into_iter()
                .map(|s| s.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(order(5), [5, 9, 8, 6, 3]);
        assert_eq!(order(2), [9, 8, 6, 5, 3]);
        assert_eq!(rows[0].id, 2);
    }

    #[test]
    fn only_the_first_name_and_preview_make_up_the_jump() {
        let line = Rect::from_min_size(egui::pos2(141., 296.), Vec2::new(157., 21.));
        let (a, b) = boxes(line, 55., 240.);
        assert!(a.contains(egui::pos2(182., 306.)));
        assert!(!a.contains(egui::pos2(217., 306.)));
        assert!(b.contains(egui::pos2(265., 328.)));
        assert!(!b.contains(egui::pos2(313., 306.)));
        let (one, empty) = boxes(line, 48., 41.);
        assert!(one.contains(egui::pos2(170., 330.)));
        assert!(!empty.is_positive());
    }
}

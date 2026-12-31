//! Dialogs::InnerWidget filter tags and Ui::ChatsFiltersTabs.
use super::*;
use crate::telegram::filters::{ChatFilter, FilterKind};
use crate::ui::{sidebar, theme::folder_tag_color};
use egui::vec2;

pub(super) fn row_height(forum: bool, tagged: bool) -> f32 {
    match (forum, tagged) {
        (true, true) => 96.,
        (false, true) => 72.,
        (true, false) => FORUM_ROW_HEIGHT,
        (false, false) => CHAT_ROW_HEIGHT,
    }
}

pub(super) fn tags(app: &RAyugramApp, id: i64) -> impl Iterator<Item = (&str, i32)> {
    let enabled = app.filter_tags_enabled
        && app.account.premium
        && !app.ayu.streamer_mode
        && id != ARCHIVE_ROW_ID;
    let dialog = enabled.then(|| app.filter_dialogs.get(&id)).flatten();
    let exclude = if app.show_archive {
        0
    } else {
        app.active_filter_id
    };
    dialog.into_iter().flat_map(move |d| {
        app.filters.iter().filter_map(move |f| {
            let color = f.color.filter(|c| *c >= 0)?;
            if f.id == 0 || f.id == exclude || !f.contains(d) {
                return None;
            }
            if app.selected_chat == Some(id)
                && d.fake_unread_while_opened
                && !f.is_always(id)
                && matches!(&f.kind, FilterKind::Rules(r) if r.exclude_read)
                && d.unread_count == 0
                && !d.unread_mark
                && d.unread_mentions_count == 0
            {
                return None;
            }
            let grammers_tl_types::enums::TextWithEntities::Entities(title) = &f.title;
            (!title.text.is_empty()).then_some((title.text.as_str(), color))
        })
    })
}

pub(super) fn paint_tags(
    ui: &egui::Ui,
    row: Rect,
    tags: &[(&str, i32)],
    forum: bool,
    selected: bool,
) {
    let painter = ui.painter().with_clip_rect(row);
    let x = row.left() + DIALOG_NAME_LEFT;
    let y = row.top() + if forum { 77. } else { 52. };
    let width = row.right() - DIALOG_PADDING_RIGHT - DIALOG_UNREAD_PADDING - x;
    if width <= 0. {
        return;
    }
    let font = FontId::proportional(10.);
    let padding = painter
        .layout_no_wrap("   ".to_owned(), font.clone(), Color32::WHITE)
        .size()
        .x;
    let layout = |text: String, index| {
        let ink = if selected {
            palette_color("dialogsBgActive")
        } else {
            folder_tag_color(index)
        };
        let galley = painter.layout_no_wrap(text, font.clone(), ink);
        let size = galley.size() + vec2(padding, 0.);
        (galley, ink, size)
    };
    let mut entries = Vec::new();
    let mut left = 0.;
    for &(text, index) in tags {
        let item = layout(text.to_uppercase(), index);
        if left + item.2.x > width {
            break;
        }
        left += item.2.x + 4.;
        entries.push(item);
    }
    if entries.len() < tags.len() {
        loop {
            let item = layout(format!("+{}", tags.len() - entries.len()), 4);
            if left + item.2.x <= width {
                entries.push(item);
                break;
            }
            let Some((_, _, size)) = entries.pop() else {
                break;
            };
            left -= size.x + 4.;
        }
    }
    let mut at = egui::pos2(x, y);
    for (text, ink, size) in entries {
        let bg = if selected {
            palette_color("dialogsTextFgActive")
        } else {
            ink.gamma_multiply(0.15)
        };
        let r = Rect::from_min_size(at, size);
        painter.rect_filled(r, size.y / 3., bg);
        painter.galley(r.center() - text.size() / 2., text, ink);
        at.x += size.x + 4.;
    }
}

pub(super) fn tab(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    filter: &ChatFilter,
    label: &str,
    selected: bool,
) -> Response {
    let mode = app.settings.folder_tab_mode;
    let icon = mode
        .icons(true)
        .then(|| sidebar::tab_icon(ui.ctx(), filter))
        .flatten();
    let fg = palette_color(if selected {
        "lightButtonFg"
    } else {
        "windowSubTextFg"
    });
    let painter = ui.painter().clone();
    let text = mode
        .labels()
        .then(|| crate::ui::rich_text::folder::Title::new(ui,Some((app,filter)),
            egui::text::LayoutJob::simple_singleline(label.to_owned(), semibold(13.), fg)));
    let iw = if icon.is_none() {
        0.
    } else if text.is_none() {
        18.
    } else {
        23.
    };
    let tw = text.as_ref().map_or(0., |g| g.galley.size().x);
    let unread = if app.ayu.hide_notification_counters {
        0
    } else {
        app.folder_unread(filter.id)
    };
    let badge = (unread > 0).then(|| {
        let string = if unread > 999 {
            "99+".to_owned()
        } else {
            unread.to_string()
        };
        painter.layout_no_wrap(string, semibold(12.), palette_color("dialogsUnreadFg"))
    });
    let bw = badge
        .as_ref()
        .map_or(0., |g| (g.size().x + 10.).max(19.) + 5.);
    let width = iw + tw + bw;
    let (rect, response) = ui.allocate_exact_size(vec2(width + 18., 33.), Sense::click_and_drag());
    let x = rect.left() + 9.;
    if response.is_pointer_button_down_on() {
        painter.rect_filled(rect, 0., palette_color("windowBgOver"));
    }
    if let Some(icon) = icon {
        paint_icon(
            &painter,
            &icon,
            Rect::from_min_size(egui::pos2(x, rect.top() + 7.), Vec2::splat(18.)),
            fg,
        );
    }
    if let Some(text) = text {
        text.paint(ui,&painter,egui::pos2(x + iw, rect.top() + 7.));
    }
    if let Some(badge) = badge {
        let area = Rect::from_min_size(
            egui::pos2(x + iw + tw + 5., rect.top() + 7.),
            vec2(bw - 5., 19.),
        );
        let muted = app.folder_unread_muted(filter.id);
        painter.rect_filled(
            area,
            9.5,
            palette_color(if muted {
                "dialogsUnreadBgMuted"
            } else {
                "dialogsUnreadBg"
            }),
        );
        painter.galley(
            area.center() - badge.size() / 2.,
            badge,
            palette_color("dialogsUnreadFg"),
        );
    }
    if selected {
        let bar = Rect::from_min_size(egui::pos2(x, rect.top() + 30.), vec2(width, 6.));
        painter
            .with_clip_rect(rect)
            .rect_filled(bar, 2., palette_color("sliderBgActive"));
        reveal(ui, &response, app, filter.id, true);
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if mode.labels() {
        response
    } else {
        response.on_hover_text(filter_title(filter))
    }
}

#[test]
fn folder_tags_never_leak_to_archive_header_or_streamer_mode() {
    use crate::telegram::filters::{FilterRules, test_filter_dialog};
    let mut app = RAyugramApp::isolated(&egui::Context::default());
    let mut f = ChatFilter::default_filter();
    f.id = 3;
    f.color = Some(0);
    f.kind = FilterKind::Rules(FilterRules {
        groups: true,
        ..Default::default()
    });
    let grammers_tl_types::enums::TextWithEntities::Entities(t) = &mut f.title;
    t.text = "Работа".into();
    app.filters = vec![ChatFilter::default_filter(), f];
    app.filter_dialogs.insert(-52, test_filter_dialog(-52));
    app.account.premium = true;
    app.filter_tags_enabled = true;
    assert_eq!(tags(&app, -52).next(), Some(("Работа", 0)));
    app.active_filter_id = 3;
    assert!(tags(&app, -52).next().is_none());
    app.show_archive = true;
    assert_eq!(tags(&app, -52).count(), 1);
    assert!(tags(&app, ARCHIVE_ROW_ID).next().is_none());
    app.ayu.streamer_mode = true;
    assert!(tags(&app, -52).next().is_none());
}

/// Reveal a newly selected tab or a selection displaced by a layout change.
/// Don't fight a subsequent manual wheel/trackpad scroll to another folder.
pub(super) fn reveal(
    ui: &egui::Ui,
    response: &egui::Response,
    app: &RAyugramApp,
    id: i32,
    horizontal: bool,
) {
    let key = ui.scope_id().with(("selected-filter-tab", horizontal));
    let clip = ui.clip_rect();
    let size = if horizontal { clip.width() } else { clip.height() };
    let stamp = (app.account.id, id, app.settings.folder_tab_mode, size.round() as i32,
        app.filters.iter().position(|f|f.id == id));
    let changed = ui.ctx().data_mut(|data| {
        if data.get_temp(key) == Some(stamp) {
            return false;
        }
        data.insert_temp(key, stamp);
        true
    });
    if changed && !clip.contains_rect(response.rect) {
        response.scroll_to_me(Some(Align::Center));
    }
}

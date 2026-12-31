//! Geometry is retained between frames. Opening this history never adds a
//! deleted message to the dialog cache or sends a read acknowledgement.
use super::*;
use crate::{
    model::{format_day, format_message_time},
    telegram::settings_security::labels::counted,
    text::offsets::Utf16Map,
    ui::{
        appearance,
        chats::{self, service::Layout},
        rich_text,
    },
};

use super::bubble::{self, Bubble};

struct Entry {
    id: i64,
    top: f32,
    bottom: f32,
    day: Option<Layout>,
    day_start: usize,
    summary: Option<Summary>,
    notice: Option<Layout>,
    body: Option<Bubble>,
}

struct Summary {
    group: i64,
    total: usize,
    text: String,
    toggle: std::ops::Range<usize>,
    expanded: bool,
}
fn summary(group: &[&Event], expanded: bool) -> Summary {
    let first = group[0];
    let mut authors = HashSet::new();
    let mut names = Vec::new();
    for e in group.iter().rev() {
        if let Some(body) = &e.part
            && authors.insert(body.author.id)
            && names.len() < 4
        {
            names.push(body.author.name.as_str());
        }
    }
    if authors.len() > 4 {
        names.push("…");
    }
    let template = counted(
        "lng_admin_log_deleted_messages_collapsed",
        group.len(),
        [
            "{from} удалил(а) {count} сообщение от {names} ({link}).",
            "{from} удалил(а) {count} сообщения от {names} ({link}).",
            "{from} удалил(а) {count} сообщений от {names} ({link}).",
        ],
    );
    let label = if expanded {
        tr("lng_admin_log_hide_all", "Скрыть все")
    } else {
        tr("lng_admin_log_show_all", "Показать все")
    };
    let mut text = String::new();
    let mut toggle = 0..0;
    let mut tail = template.as_str();
    while let Some((left, rest)) = tail.split_once('{')
        && let Some((name, remaining)) = rest.split_once('}')
    {
        text.push_str(left);
        match name {
            "from" => text.push_str(&first.actor.name),
            "names" => text.push_str(&names.join(", ")),
            "link" => {
                let offset = text.encode_utf16().count();
                toggle = offset..offset + label.encode_utf16().count();
                text.push_str(label);
            }
            _ => {}
        }
        tail = remaining;
    }
    text.push_str(tail);
    Summary {
        group: group[group.len() - 1].id,
        total: group.len(),
        text,
        toggle,
        expanded,
    }
}

fn visible<'a>(
    pages: &'a Pages,
    search: bool,
    expanded: &HashSet<i64>,
) -> Vec<(&'a Event, Option<Summary>)> {
    // Compute runs from newest to oldest. Five seconds is measured from
    // the newest deletion, not from each intermediate item.
    let mut rows: std::collections::VecDeque<_> = pages.rows.values().rev().collect();
    let mut result = Vec::with_capacity(rows.len());
    while let Some(&event) = rows.front() {
        let n = if !search && event.deleted {
            rows.iter()
                .take_while(|e| {
                    e.deleted
                        && e.actor.id == event.actor.id
                        && (event.date as i64 - e.date as i64).abs() <= 5
                })
                .count()
        } else {
            1
        };
        if n > 3 {
            let open = expanded.contains(&event.id);
            let mut run = rows.drain(..n).collect::<Vec<_>>();
            if open {
                result.extend(run.iter().copied().map(|e| (e, None)));
            }
            run.reverse();
            result.push((run[0], Some(summary(&run, open))));
        } else {
            result.push((rows.pop_front().unwrap(), None));
        }
    }
    result.reverse();
    result
}
struct Key {
    width: f32,
    wide: bool,
    hidden: bool,
    color: egui::Color32,
    zoom: f32,
}
pub(super) struct View {
    start: Instant,
    position: jump::Position,
    pub(super) selection: super::selection::Selection,
    key: Option<Key>,
    content: f32,
    anchor: Option<(i64, f32)>,
    entries: Vec<Entry>,
    expanded: HashSet<i64>,
    dates: date::Index,
    scroll_date: date::Follow,
    revealed: HashSet<(i64, bool)>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            start: Instant::now(),
            position: Default::default(),
            selection: Default::default(),
            key: None,
            content: 0.,
            anchor: None,
            entries: vec![],
            expanded: HashSet::new(),
            dates: Default::default(),
            scroll_date: Default::default(),
            revealed: HashSet::new(),
        }
    }
}
impl View {
    pub(super) fn invalidate(&mut self) {
        self.key = None;
    }
    fn request_jump(&mut self, id: i64) {
        // The first row of a collapsed run is already a real message.
        if !self
            .entries
            .iter()
            .any(|row| row.id == id && row.body.is_some())
            && let Some(group) = self
                .entries
                .iter()
                .filter_map(|row| {
                    row.summary
                        .as_ref()
                        .filter(|s| !s.expanded && row.id <= id && id <= s.group)
                })
                .next()
                .map(|s| s.group)
        {
            self.expanded.insert(group);
            self.invalidate();
        }
        self.position.target = Some(id);
    }

    fn layout(
        &mut self,
        ui: &egui::Ui,
        app: &App,
        pages: &Pages,
        headers: &headers::State,
        search: bool,
        revisions: Option<&revisions::Source>,
        width: f32,
    ) -> bool {
        let key = Key {
            width,
            wide: revisions.is_some() || chats::is_wide_chat(&app.appearance, width),
            hidden: app.ayu.streamer_mode,
            color: color("windowFg"),
            zoom: ui.ctx().pixels_per_point(),
        };
        if self.key.as_ref().is_some_and(|old| {
            old.width == key.width
                && old.wide == key.wide
                && old.hidden == key.hidden
                && old.color == key.color
                && old.zoom == key.zoom
        }) {
            return false;
        }
        self.entries.clear();
        let available = chats::service_width(width, key.wide);
        let mut rows = visible(pages, search, &self.expanded);
        let mut top = 0.;
        let mut prev_day = String::new();
        let mut day_start = 0;
        let mut previous: Option<(&Event, bool)> = None;
        for i in 0..rows.len() {
            let event = rows[i].0;
            let collapsed = rows[i].1.take();
            let mut time = format_message_time(event.date as i64);
            if let Some(author) = revisions.and_then(|s| s.signatures.get(&event.id)) {
                let font = FontId::proportional(13.);
                let suffix = format!(", {time}");
                let after =
                    ui.painter()
                        .layout_no_wrap(suffix.clone(), font.clone(), color("msgInDateFg"));
                let signature = chats::ellipsize(ui, author, font, (144. - after.size().x).max(1.));
                time = signature + &suffix;
            }
            let date = format_day(event.date as i64);
            let day = (date != prev_day).then(|| Layout::new(ui, &date, None, available));
            let start = top;
            if let Some(day) = &day {
                day_start = self.entries.len();
                top += 12. + day.height();
            }
            prev_day = date;
            let text = collapsed
                .as_ref()
                .map_or(event.notice.text.as_str(), |v| v.text.as_str());
            let notice = (!text.is_empty())
                .then(|| Layout::new(ui, app.display_text(text), Some(&time), available));
            if let Some(note) = &notice {
                // Ayu's 11px timestamp skip block is 19px high, one pixel
                // taller than a normal line of service text.
                top += 13. + note.height();
            }
            let part = event
                .part
                .as_ref()
                .filter(|_| !collapsed.as_ref().is_some_and(|group| group.expanded));
            let body = part.map(|part| {
                let attached = notice.is_none()
                    && day.is_none()
                    && previous.is_some_and(|(prev, had_body)| {
                        had_body
                            && prev.part.as_ref().is_some_and(|prev| {
                                prev.keyboard.is_none() && headers.same_author(prev, part)
                            })
                            && (event.date as i64 - prev.date as i64).abs() < 900
                    });
                let next = rows.get(i + 1).is_some_and(|(next, summary)| {
                    part.keyboard.is_none()
                        && summary.is_none()
                        && next.notice.text.is_empty()
                        && next
                            .part
                            .as_ref()
                            .is_some_and(|other| headers.same_author(other, part))
                        && (event.date as i64 - next.date as i64).abs() < 900
                        && format_day(next.date as i64) == prev_day
                });
                let body = Bubble::measure(
                    ui,
                    app,
                    event,
                    part,
                    headers,
                    &time,
                    width,
                    attached,
                    next,
                    &self.revealed,
                    collapsed.as_ref().map(|group| group.total - 1),
                );
                top += body.height();
                body
            });
            previous = Some((event, body.is_some()));
            self.entries.push(Entry {
                id: event.id,
                top: start,
                bottom: top,
                day,
                day_start,
                summary: collapsed,
                notice,
                body,
            });
        }
        self.content = top + 8.;
        self.key = Some(key);
        true
    }
}

fn notice_action(
    ui: &egui::Ui,
    app: &mut App,
    event: &Event,
    item: i64,
    layout: &Layout,
    rect: Rect,
    summary: Option<&Summary>,
    target: &mut Option<moderation::Target>,
) -> bool {
    if app.ayu.streamer_mode {
        return false;
    }
    let Some(pos) = ui
        .rect_contains_pointer(rect)
        .then(|| ui.input(|i| i.pointer.hover_pos()))
        .flatten()
    else {
        return false;
    };
    let Some(offset) = layout.character(rect.center().x, rect.top(), pos) else {
        return false;
    };
    let id = ui.scope_id().with(("log-notice", item));
    if let Some(group) = summary {
        let toggle = group.toggle.contains(&offset);
        if !toggle
            && !group.text.find(&event.actor.name).is_some_and(|start| {
                let at = group.text[..start].encode_utf16().count();
                (at..at + event.actor.name.encode_utf16().count()).contains(&offset)
            })
        {
            return false;
        }
        let hit = ui
            .interact(rect, id, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if !toggle && hit.secondary_clicked() {
            *target = moderation::Target::person(&hit, &event.actor, None, false);
        }
        if hit.clicked() {
            if toggle {
                return true;
            }
            bubble::profile(app, &event.actor);
        }
    } else {
        let msg = &event.notice;
        if let Some(entity) = msg
            .entities
            .iter()
            .find(|e| e.range.offset <= offset && e.range.end().is_some_and(|end| offset < end))
            && let Some(link) = rich_text::link(&Utf16Map::new(&msg.text), entity)
        {
            let hit = ui
                .interact(rect, id, Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if hit.secondary_clicked() {
                *target = moderation::Target::entity(&hit, &entity.kind, event.part.as_ref());
            }
            if hit.clicked() || hit.middle_clicked() {
                link.open(app);
            }
        }
    }
    false
}

impl Screen {
    fn empty_text(&self) -> (&'static str, String) {
        if !self.search.is_empty() || self.filter != Filter::default() {
            (
                tr("lng_admin_log_no_results_title", "Действий не найдено"),
                if self.search.is_empty() {
                    tr(
                        "lng_admin_log_no_results_text",
                        "По Вашему запросу не удалось найти недавних действий.",
                    )
                    .into()
                } else {
                    tr(
                        "lng_admin_log_no_results_search_text",
                        "Не удалось найти недавние действия, содержащие «{query}».",
                    )
                    .replace("{query}", &self.search)
                },
            )
        } else {
            (tr("lng_admin_log_no_events_title","Действий пока нет"),
             if self.broadcast{tr("lng_admin_log_no_events_text_channel","За последние 48 часов администраторы не совершали служебных действий.")}
             else{tr("lng_admin_log_no_events_text","За последние 48 часов участники и администраторы группы не совершали никаких действий.")}.into())
        }
    }
    fn empty(&self, ui: &egui::Ui, r: Rect) {
        if self.revisions.is_some() {
            let label = Layout::new(
                ui,
                tr("lng_search_messages_none", "Сообщения не найдены"),
                None,
                r.width(),
            );
            label.paint(
                ui.painter(),
                r.center().x,
                r.top() + (r.height() - label.height()) / 3.,
            );
            return;
        }
        let (title, body) = self.empty_text();
        let fg = color("msgServiceFg");
        let width = r.width().min(260.);
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = (width - 20.).max(1.);
        job.halign = egui::Align::Center;
        job.append(
            &format!("{title}\n\n"),
            0.,
            egui::TextFormat {
                font_id: semibold(13.),
                color: fg,
                line_height: Some(18.),
                ..Default::default()
            },
        );
        job.append(
            &body,
            0.,
            egui::TextFormat {
                font_id: FontId::proportional(13.),
                color: fg,
                line_height: Some(18.),
                ..Default::default()
            },
        );
        let text = ui.painter().layout_job(job);
        let h = text.size().y + 24.;
        let rect = Rect::from_min_size(
            pos2(r.center().x - width / 2., r.top() + (r.height() - h) / 3.),
            vec2(width, h),
        );
        ui.painter().rect_filled(rect, 12., color("msgServiceBg"));
        ui.painter()
            .galley(rect.center_top() + vec2(0., 12.), text, fg);
    }
    pub(super) fn history(&mut self, ui: &mut egui::Ui, app: &mut App, chat: &Chat) {
        let area = ui.available_rect_before_wrap();
        if !area.is_positive() {
            return;
        }
        appearance::paint_wallpaper(ui, &app.appearance, &app.assets.background, area, 0.);
        if let Some((error, dir)) = &self.error {
            let retry = Rect::from_center_size(
                area.center_top() + vec2(0., 20.),
                vec2(area.width().min(430.), 36.),
            );
            let resp = ui
                .interact(retry, ui.scope_id().with("retry-log"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let p = ui.painter().with_clip_rect(retry);
            p.rect_filled(retry, 8., color("msgServiceBg"));
            p.text(
                retry.center(),
                Align2::CENTER_CENTER,
                format!("{} · Повторить", error),
                semibold(13.),
                color("msgServiceFg"),
            );
            if resp.clicked() {
                self.request(app, *dir);
            }
            if self.pages.rows.is_empty() {
                return;
            }
        }
        if self.pages.rows.is_empty() {
            if self.revisions.as_ref().is_some_and(|s| s.pending.is_some()) {
                return;
            }
            if self.pending.is_none() && self.pages.done {
                self.empty(ui, area);
            } else if self.pending.is_none() && self.error.is_none() {
                self.request(app, Direction::Older);
            }
            return;
        }
        let view = &mut self.view;
        let changed = view.layout(
            ui,
            app,
            &self.pages,
            &self.headers,
            !self.search.is_empty(),
            self.revisions.as_ref(),
            area.width(),
        );
        let pad = (area.height() - view.content).max(0.);
        let service_width = chats::service_width(
            area.width(),
            self.revisions.is_some() || chats::is_wide_chat(&app.appearance, area.width()),
        );
        let center = area.left() + service_width / 2.;
        let max = (view.content - area.height()).max(0.);
        let mut scroll =
            crate::ui::scroll::vertical(ui, ("recent-history", self.chat, view.start), false)
                .auto_shrink([false, false]);
        let anchor_offset = if changed {
            view.anchor.and_then(|(id, dy)| {
                // A burst of deletions may absorb the previously visible
                // message into a freshly created summary.
                view.entries
                    .iter()
                    .find(|row| row.id == id)
                    .or_else(|| {
                        view.entries.iter().find(|row| {
                            row.id <= id && row.summary.as_ref().is_some_and(|s| id <= s.group)
                        })
                    })
                    .map(|row| row.top + pad - dy)
            })
        } else {
            None
        };
        let mut focusing = false;
        if let Some(id) = view.position.target.take()
            && let Some(row) = view
                .entries
                .iter()
                .find(|row| row.id == id && row.body.is_some())
            && let Some(bubble) = &row.body
        {
            view.position.focus(
                id,
                row.bottom + pad - bubble.height(),
                bubble.height(),
                area.height(),
                max,
                Instant::now(),
            );
            focusing = true;
        }
        let highlight = view.position.highlight(ui.ctx());
        if let Some(y) = view
            .position
            .offset(ui, changed && !focusing, anchor_offset, max)
        {
            scroll = scroll.vertical_scroll_offset(y);
        }
        let mut toggle = None;
        let mut reveal_changed = false;
        let mut target = None;
        let mut anchor = None;
        let output = scroll.show_viewport(ui, |ui, viewport| {
            ui.set_min_height(view.content + pad);
            let origin = ui.min_rect().min + vec2(0., pad);
            let first = view
                .entries
                .partition_point(|row| row.bottom + pad <= viewport.top());
            let mut photos = bubble::Userpics::default();
            for entry in &view.entries[first..] {
                if entry.top + pad > viewport.bottom() {
                    break;
                }
                let event = &self.pages.rows[&entry.id];
                let mut top = origin.y + entry.top;
                if anchor.is_none() {
                    anchor = Some((entry.id, top - area.top()));
                }
                if let Some(date) = &entry.day {
                    if entry.top + pad >= viewport.top() {
                        date.paint(ui.painter(), center, top + 10.);
                    }
                    top += date.height() + 12.;
                }
                if let Some(notice) = &entry.notice {
                    let rect = notice.paint(ui.painter(), center, top + 10.);
                    let kind = if entry.summary.is_some() {
                        date::Kind::Summary
                    } else {
                        date::Kind::Service
                    };
                    let item = view.dates.item(event.id, kind);
                    if !app.ayu.streamer_mode {
                        // The date follows the service item, including its empty sides.
                        // Only the painted text below can open a link.
                        let row = Layout::hit_rect(area.left(), rect.top(), service_width, rect.height());
                        view.dates.show(ui, row, item, event.date, None);
                    }
                    if notice_action(
                        ui,
                        app,
                        event,
                        item,
                        notice,
                        rect,
                        entry.summary.as_ref(),
                        &mut target,
                    ) {
                        toggle = entry.summary.as_ref().map(|s| s.group);
                    }
                    top += notice.height() + 13.;
                }
                if let Some(body) = &entry.body
                    && let Some(part) = &event.part
                {
                    if let Some((_, opacity)) = highlight.filter(|(id, _)| *id == event.id) {
                        let band = Rect::from_x_y_ranges(
                            ui.clip_rect().x_range(),
                            top..=top + body.height(),
                        );
                        ui.painter().rect_filled(
                            band,
                            0.,
                            color("msgSelectOverlay").gamma_multiply(opacity),
                        );
                    }
                    let (more, reveal) = body.paint(
                        ui,
                        app,
                        event,
                        self.pages.original(self.chat, event),
                        part,
                        pos2(origin.x, top),
                        &mut photos,
                        &mut view.revealed,
                        &mut view.selection,
                        &mut view.dates,
                        &mut target,
                        &mut self.headers,
                        chat,
                        &mut self.previews,
                    );
                    reveal_changed |= reveal;
                    if more {
                        toggle = entry.summary.as_ref().map(|s| s.group);
                    }
                }
            }
            if let Some(row) = view.entries.get(first) {
                let start = &view.entries[row.day_start];
                let time =
                    view.scroll_date
                        .update(start.id, viewport.top(), changed, Instant::now());
                if let Some(delay) = time {
                    ui.ctx().request_repaint_after(delay);
                }
                let opacity = ui.ctx().animate_bool_with_time(
                    ui.scope_id().with(("log-scroll-date", view.start)),
                    time.is_some(),
                    crate::ui::power::interface_duration(ui.ctx(), 0.2),
                );
                // Use the very same date layout. Slide it out as the next
                // day reaches the top; never leave two overlapping copies.
                if let Some(date) = &start.day
                    && start.top + pad < viewport.top()
                {
                    let visible = origin.y - pad + viewport.top();
                    let in_place = visible < origin.y + start.top + date.height();
                    if in_place || opacity > 0. {
                        let last = view
                            .entries
                            .partition_point(|e| e.day_start <= row.day_start)
                            - 1;
                        let bottom = origin.y + view.entries[last].bottom - 2.;
                        let top = (visible + 10.).min(bottom - date.height());
                        let mut painter = ui.painter().clone();
                        if !in_place {
                            painter.multiply_opacity(opacity);
                        }
                        date.paint(&painter, center, top);
                    }
                }
            }
        });
        crate::ui::scroll::overlay(ui, &output, crate::ui::scroll::Kind::History);
        let y = output.state.clamped_offset().y;
        let first_visible = view.entries.partition_point(|row| row.bottom + pad <= y);
        let visible = view.entries[first_visible..]
            .iter()
            .take_while(|row| row.top + pad < y + area.height())
            .map(|row| row.id);
        view.position
            .viewed(&mut self.pages.unread, visible, y, max, changed);
        view.position.button(
            ui,
            area,
            output.id.with("log-jump"),
            &mut self.pages.unread,
            y,
            max,
        );
        view.anchor = anchor;
        if let Some(id) = self.headers.jump_to.take() {
            view.request_jump(id);
            ui.ctx().request_repaint();
        }
        if let Some(id) = toggle
            && !view.expanded.remove(&id)
        {
            view.expanded.insert(id);
        }
        if toggle.is_some() || reveal_changed {
            view.invalidate();
            ui.ctx().request_repaint();
        }
        let preload = if self.revisions.is_some() {
            // Ayu's message history always uses ElementChatMode::Wide.
            // Its context menu only offers copying, never moderation.
            3. * area.height()
        } else {
            self.moderation_menu(ui, app, target);
            4. * 38.
        };
        if output.state.clamped_offset().y <= preload
            && !self.pages.done
            && self.pending.is_none()
            && self.error.is_none()
        {
            self.request(app, Direction::Older);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::entities::TextWithEntities as Text;
    use std::sync::Arc;
    #[test]
    fn collapse_only_four_by_same_actor_within_five_seconds_ignoring_search() {
        let mut pages = Pages::default();
        let person = Arc::new(log::Person {
            id: 4,
            name: "Имя {link}".into(),
            username: None,
            color: None,
            background_emoji: None,
            hash: 0,
            is_self: false,
        });
        for i in 1..=5 {
            pages.rows.insert(
                i,
                Event {
                    id: i,
                    date: if i == 1 {
                        10
                    } else {
                        2 * i as i32 + 7 - (i == 5) as i32
                    },
                    actor: person.clone(),
                    notice: Text::plain("Удалено"),
                    part: Some(log::Part {
                        author: person.clone(),
                        text: Text::plain("test"),
                        original: None,
                        media: None,
                        giveaway: None,
                        form: None,
                        message_id: None,
                        topic: None,
                        reply: None,
                        keyboard: None,
                        sent: None,
                        protected: false,
                    }),
                    deleted: true,
                },
            );
        }
        let shown = visible(&pages, false, &HashSet::new());
        assert_eq!(shown.len(), 2);
        assert_eq!(shown[0].0.id, 1);
        let group = shown[1].1.as_ref().unwrap();
        assert_eq!((group.group, group.total), (5, 4));
        assert!(group.text.contains("Имя {link}"));
        assert_eq!(visible(&pages, true, &HashSet::new()).len(), 5);
        assert_eq!(visible(&pages, false, &HashSet::from([5])).len(), 6);
        pages.rows.remove(&4);
        assert_eq!(visible(&pages, false, &HashSet::new()).len(), 4);
    }
}

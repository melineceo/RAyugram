//! HistoryMessageForwarded::create and Message::paintForwardedInfo.
//! Use one shaped run for the intrinsic width, two-line limit, avatar
//! position and hit test. A loading userpic must not change line breaks.
use super::*;
use crate::{telegram::settings_security::labels::tr, ui::widgets};
use std::sync::Arc;

const LINE: f32 = 18.;
const PICTURE: f32 = 18.;
const RIGHT: f32 = 3.;

pub(super) struct Header {
    galley: Arc<egui::Galley>,
    width: f32,
    start: usize,
    end: usize,
    avatar: Option<i64>,
    title: String,
    ink: Color32,
}

impl Header {
    pub(super) fn layout(
        ui: &egui::Ui,
        app: &RAyugramApp,
        chat: &Chat,
        message: &Message,
        max: f32,
        selected: bool,
    ) -> Option<Self> {
        if !show_forwarded_header(chat, message) {
            return None;
        }
        let forward = message.forwarded_from.as_ref()?;
        let peer_title = forward.peer_id.and_then(|id| forward_peer_name(app, id));
        let signature = forward.name.as_deref().filter(|name| !name.is_empty());
        let signed = peer_title.zip(signature).and_then(|(title, name)| {
            (title != name).then(|| {
                // Process the format tokens before inserting arbitrary names.
                let (left, right) = tr("lng_forwarded_signed", "{channel} ({user})")
                    .split_once("{channel}")
                    .unwrap_or(("", " ({user})"));
                format!(
                    "{}{title}{}",
                    left.replace("{user}", name),
                    right.replace("{user}", name)
                )
            })
        });
        let origin = signed.as_deref().or(peer_title).or(signature);
        let ink = palette_color(match (outgoing_layout(chat, message), selected) {
            (true, true) => "msgOutServiceFgSelected",
            (true, false) => "msgOutServiceFg",
            (false, true) => "msgInServiceFgSelected",
            (false, false) => "msgInServiceFg",
        });
        let channel = forward.message_id.is_some()
            || forward.peer_id.is_some_and(|id| {
                app.chats
                    .iter()
                    .chain(&app.archived_chats)
                    .any(|p| p.id == id && p.broadcast)
            });
        let (pattern, key) = if channel {
            (
                tr("lng_forwarded_channel", "Переслано от {channel}"),
                "{channel}",
            )
        } else {
            (tr("lng_forwarded", "Переслано от {user}"), "{user}")
        };
        let (prefix, suffix) = pattern.split_once(key).unwrap_or(("Переслано от ", ""));
        let format = egui::TextFormat {
            font_id: semibold(13.),
            line_height: Some(LINE),
            color: ink,
            ..Default::default()
        };
        let mut job = egui::text::LayoutJob::default();
        let avatar = forward.peer_id.filter(|_| !app.ayu.streamer_mode);
        let title = origin
            .map(|name| app.display_text(name).replace(['\n', '\r', '\t'], " "))
            .unwrap_or_default();
        let (start, end) = if origin.is_some() {
            job.append(prefix, 0., format.clone());
            let start = prefix.chars().count();
            if avatar.is_some() {
                let advance = ui
                    .painter()
                    .layout_no_wrap("\u{fffc}".into(), format.font_id.clone(), ink)
                    .size()
                    .x;
                job.append(
                    "\u{fffc}",
                    (PICTURE + RIGHT - advance).max(0.),
                    egui::TextFormat {
                        color: Color32::TRANSPARENT,
                        ..format.clone()
                    },
                );
            }
            job.append(&title, 0., format.clone());
            let end = job.text.chars().count();
            if !suffix.is_empty() {
                job.append(suffix, 0., format);
            }
            (start, end)
        } else {
            job.append("Пересланное сообщение", 0., format);
            (0, job.text.chars().count())
        };
        job.wrap.max_width = max.max(1.);
        job.wrap.max_rows = 2;
        let mut galley = crate::ui::rich_text::advances::layout(ui, job);
        if galley.elided {
            let mut job = (*galley.job).clone();
            job.wrap.break_anywhere = true;
            galley = ui.painter().layout_job(job);
        }
        let width = if galley.rows.len() > 1 || galley.elided {
            max
        } else {
            galley.size().x.ceil().min(max)
        };
        Some(Self {
            galley,
            width,
            start,
            end,
            avatar,
            title,
            ink,
        })
    }
    pub(super) fn width(&self) -> f32 {
        self.width
    }
    pub(super) fn height(&self) -> f32 {
        LINE * self.galley.rows.len().max(1) as f32
    }

    pub(super) fn show(
        &self,
        ui: &mut egui::Ui,
        app: &RAyugramApp,
        chat: &Chat,
        message: &Message,
        actions: &mut Vec<MainAction>,
    ) {
        let Some(forward) = &message.forwarded_from else {
            return;
        };
        let (bounds, _) =
            ui.allocate_exact_size(Vec2::new(self.width, self.height()), Sense::hover());
        if !ui.is_rect_visible(bounds) {
            return;
        }
        ui.painter_at(bounds)
            .galley(bounds.min, self.galley.clone(), self.ink);
        let mut offset = 0;
        for (line, row) in self.galley.rows.iter().enumerate() {
            let first = self.start.saturating_sub(offset);
            let last = self.end.saturating_sub(offset).min(row.glyphs.len());
            offset += row.glyphs.len();
            if first >= last {
                continue;
            }
            let at = bounds.min + row.pos.to_vec2();
            let begin = &row.glyphs[first];
            let end = &row.glyphs[last - 1];
            let mut left = at.x + begin.pos.x;
            let right = at.x + end.pos.x + end.advance_width;
            if let Some(id) = self.avatar.filter(|_| begin.chr == '\u{fffc}') {
                left += begin.advance_width - PICTURE - RIGHT;
                let image = Rect::from_min_size(Pos2::new(left, at.y + 1.), Vec2::splat(PICTURE));
                app.request_avatar(id);
                widgets::avatar(ui, image, app.avatar_for(id), &self.title, id);
            }
            if self.title.is_empty() && forward.peer_id.is_none() {
                continue;
            }
            let link = Rect::from_min_max(Pos2::new(left, at.y), Pos2::new(right, at.y + LINE))
                .intersect(bounds);
            let hit = ui
                .interact(
                    link,
                    ui.scope_id()
                        .with(("forwarded-author", chat.id, message.id, line)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if hit.clicked() {
                actions.push(match (forward.peer_id, forward.message_id) {
                    (Some(id), Some(post)) => MainAction::OpenSavedOriginal(id, post),
                    (Some(id), None) => MainAction::OpenAuthor(id),
                    (None, _) => MainAction::HiddenAuthor,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests;

use super::*;
use crate::{
    model::WebPagePreview,
    telegram::{channel_settings::PollDraft, extras},
};
use egui::{Align2, FontId};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

/// Draft cache is scoped to a single poll. A replacement or removal drops
/// the previous token before a delayed response can update another row.
#[derive(Default)]
pub(super) struct Pages(BTreeMap<String, Entry>);

#[derive(Default)]
struct Entry {
    token: Option<u64>,
    page: Option<Box<WebPagePreview>>,
    next: Option<Instant>,
}

impl Pages {
    pub(super) fn poll(&mut self, app: &mut RAyugramApp, draft: &PollDraft) {
        let urls = || {
            draft
                .attachment
                .iter()
                .chain(draft.answer_media.values())
                .chain(draft.solution_attachment.iter())
                .filter_map(|m| match m {
                    Media::Link(url) => Some(url),
                    _ => None,
                })
        };
        self.0.retain(|url, _| urls().any(|s| s == url));
        for url in urls() {
            let item = self.0.entry(url.clone()).or_insert_with(|| Entry {
                next: Some(Instant::now()),
                ..Default::default()
            });
            if let Some(at) = item.next {
                if let Some(wait) = at.checked_duration_since(Instant::now()) {
                    app.context.request_repaint_after(wait);
                    continue;
                }
                let id = app.next_request_id();
                item.token = Some(id);
                item.next = None;
                crate::ui::extras::request(
                    app,
                    extras::Request::Preview(app.auth_generation, id, url.clone()),
                );
            }
        }
    }
    pub(super) fn received(
        &mut self,
        token: u64,
        result: &Result<Option<Box<WebPagePreview>>, ()>,
    ) -> bool {
        let Some(item) = self.0.values_mut().find(|e| e.token == Some(token)) else {
            return false;
        };
        item.token = None;
        if let Ok(page) = result {
            item.page = page.clone();
            item.next = page.as_ref().and_then(|p| p.pending_until).map(|t| {
                Instant::now()
                    + Duration::from_secs(
                        (i64::from(t) - chrono::Utc::now().timestamp()).clamp(2, 60) as u64,
                    )
            });
        }
        true
    }
    pub(super) fn paint(&self, ui: &egui::Ui, app: &RAyugramApp, rect: Rect, url: &str) {
        if let Some(page) = self.0.get(url).and_then(|s| s.page.as_deref())
            && let Some(image) = page.data.as_ref().and_then(|data| data.image.as_ref())
            && chats::web_page::draft_image(ui, app, page.id, image, rect)
        {
            return;
        }
        ui.painter()
            .rect_filled(rect, rect.width() / 4., color("windowBgOver"));
        let icon = appearance::source_texture(
            ui,
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/.upstream/AyuGramDesktop/Telegram/Resources/icons/info/edit/links_link@2x.png"
            )),
        );
        assets::paint_icon(
            ui.painter(),
            &icon,
            rect.shrink(2.),
            color("windowSubTextFg"),
        );
    }
}

pub(super) struct Field {
    url: String,
    focus: bool,
    id: egui::Id,
}

impl Field {
    pub(super) fn new(value: String) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        Self {
            url: value,
            focus: true,
            id: egui::Id::unique(("poll-url", SERIAL.fetch_add(1, Ordering::Relaxed))),
        }
    }

    pub(super) fn show(&mut self, root: &egui::Ui, keep: &mut bool) -> Option<String> {
        let response = join::dialog(root, "poll-option-url").show(root.ctx(), |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(320., 168.), Sense::hover());
            join::heading(ui, r, "Ссылка");
            ui.painter().text(
                r.min + vec2(24., 57.),
                Align2::LEFT_CENTER,
                "Прикрепите ссылку к варианту ответа.",
                FontId::proportional(14.),
                color("windowFg"),
            );
            let rect = Rect::from_min_size(r.min + vec2(24., 78.), vec2(272., 36.));
            ui.painter()
                .rect_filled(rect, 18., color("filterInputInactiveBg"));
            if self.focus {
                ui.memory_mut(|m| m.request_focus(self.id));
                self.focus = ui.is_sizing_pass();
                ui.ctx().request_repaint();
            }
            let enter = ui.memory(|m| m.has_focus(self.id))
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            let edit = egui::TextEdit::singleline(&mut self.url)
                .id(self.id)
                .desired_width(244.)
                .font(FontId::proportional(13.))
                .margin(egui::Margin {
                    left: 14,
                    right: 14,
                    top: 8,
                    bottom: 5,
                })
                .hint_text(egui::RichText::new("URL-адрес").color(color("placeholderFg")))
                .text_color(color("windowFg"))
                .frame(egui::Frame::NONE)
                .show(&mut child);
            appearance::input_menu::show(&edit.response.response, &mut self.url, usize::MAX);
            let (done, cancel) = join::footer(ui, r, "Готово", true);
            (done || enter, cancel)
        });
        *keep = !response.should_close() && !response.inner.1;
        if *keep && response.inner.0 {
            let url = self.url.trim();
            if !url.is_empty() {
                *keep = false;
                return Some(url.to_owned());
            }
            self.focus = true;
            root.ctx().request_repaint();
        }
        None
    }
}

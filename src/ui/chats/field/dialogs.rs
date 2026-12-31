use super::*;
use crate::ui::{calls::join, channel_tools::discussion::calendar, emoji_panel::input};
use chrono::{Local, NaiveDate, TimeZone};
use egui::{Align2, FontId, Rect, Sense, vec2};

fn days() -> std::ops::RangeInclusive<NaiveDate> {
    NaiveDate::from_ymd_opt(1970, 1, 1).unwrap()..=NaiveDate::from_ymd_opt(2036, 12, 31).unwrap()
}

// The supported protocols are those of EditLinkBox. Do not let markup
// from other programs become a file, script or system handler.
pub(in crate::ui) fn validated_link(input: &str) -> Option<String> {
    let s = input.trim();
    if s.is_empty() || s.contains(['\\', '\0', '\n', '\r']) || s.len() > 16384 {
        return None;
    }
    let url = if s.contains("://") {
        s.to_owned()
    } else if s.split('/').next()?.contains('.') && !s.contains('@') {
        format!("http://{s}")
    } else {
        return None;
    };
    let parsed = reqwest::Url::parse(&url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https" | "tonsite" | "tg")
        || parsed.host_str()?.is_empty()
    {
        return None;
    }
    Some(url)
}

pub(in crate::ui) struct Link {
    name: String,
    url: String,
    edit: bool,
    focus: Option<usize>,
    error: Option<usize>,
}
impl Link {
    pub(in crate::ui) fn new(name: String, existing: Option<String>) -> Self {
        let edit = existing.is_some();
        let url = existing
            .or_else(|| {
                arboard::Clipboard::new()
                    .ok()?
                    .get_text()
                    .ok()
                    .filter(|s| {
                        ["https://", "http://", "tonsite://"]
                            .iter()
                            .any(|p| s.trim().starts_with(p))
                    })
                    .map(|t| t.trim().to_owned())
            })
            .unwrap_or_default();
        let focus = Some(usize::from(!name.is_empty()));
        Self {
            name,
            url: url.trim().to_owned(),
            edit,
            focus,
            error: None,
        }
    }
    pub(in crate::ui) fn show(&mut self, root: &Ui) -> Decision {
        let mut out = Decision::Pending;
        let modal = join::dialog(root, "composer-edit-link").show(root.ctx(), |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(320., 232.), Sense::hover());
            join::heading(
                ui,
                r,
                if self.edit {
                    "Изменить ссылку"
                } else {
                    "Добавить ссылку"
                },
            );
            let mut submit = false;
            for (n, buf) in [&mut self.name, &mut self.url].into_iter().enumerate() {
                let id = ui.scope_id().with(("link-part", n));
                let at = r.min + vec2(22., 65. + 65. * n as f32);
                let line = Rect::from_min_size(at + vec2(0., 10.), vec2(r.width() - 44., 27.));
                let label = if n == 0 {
                    "Текст"
                } else {
                    "URL-адрес"
                };
                if self.focus == Some(n) && !ui.is_sizing_pass() {
                    self.focus = None;
                    ui.memory_mut(|m| m.request_focus(id));
                    let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
                    state.clear_undoer();
                    state
                        .cursor
                        .set_char_range(Some(CCursorRange::select_all_str(buf)));
                    state.store(ui.ctx(), id);
                }
                let mut field = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(line)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                let edit = egui::TextEdit::singleline(buf)
                    .id(id)
                    .frame(egui::Frame::NONE)
                    .font(FontId::proportional(14.))
                    .text_color(color("windowFg"))
                    .desired_width(line.width())
                    .margin(egui::Margin::ZERO)
                    .show(&mut field);
                if n == 0 && input::focused(&edit.response) {
                    input::observe(ui, &edit, buf, usize::MAX, None);
                }
                if edit.response.changed() && self.error == Some(n) {
                    self.error = None;
                }
                if edit.response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    if n == 0 {
                        self.focus = Some(1);
                    } else {
                        submit = true;
                    }
                }
                let focused = edit.response.has_focus();
                let error = self.error == Some(n);
                let active = if error {
                    "boxTextFgError"
                } else {
                    "windowActiveTextFg"
                };
                let floating = focused || !buf.is_empty();
                ui.painter().text(
                    if floating { at } else { line.left_center() },
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(if floating { 13. } else { 14. }),
                    color(if focused || error {
                        active
                    } else {
                        "windowSubTextFg"
                    }),
                );
                ui.painter().hline(
                    line.x_range(),
                    line.bottom(),
                    (
                        if focused || error { 2. } else { 1. },
                        color(if focused || error {
                            active
                        } else {
                            "inputBorderFg"
                        }),
                    ),
                );
            }
            let (save, cancel) = join::footer(ui, r, "Добавить", true);
            if cancel {
                out = Decision::Cancel;
            } else if save || submit {
                if self.name.is_empty() {
                    self.error = Some(0);
                    self.focus = Some(0);
                } else if let Some(url) = validated_link(&self.url) {
                    out = Decision::Apply(Some(self.name.clone()), EntityKind::TextUrl { url });
                } else {
                    self.error = Some(1);
                    self.focus = Some(1);
                }
                ui.ctx().request_repaint();
            }
        });
        if modal.should_close() {
            Decision::Cancel
        } else {
            out
        }
    }
}

enum Step {
    Link(Link),
    Day { month: NaiveDate, year: Option<i32> },
    Time(join::Schedule),
}
pub(in crate::ui) enum Decision {
    Pending,
    Cancel,
    Apply(Option<String>, EntityKind),
}
pub(super) struct Editor {
    before: Snapshot,
    range: Utf16Range,
    step: Step,
}

impl Editor {
    pub(super) fn new(before: Snapshot, date: bool) -> Option<Self> {
        let selection = before.range();
        let link = before.draft.link_at(selection);
        let range = link.map_or(selection, |e| e.range);
        let step =
            if date || link.is_some_and(|e| matches!(e.kind, EntityKind::FormattedDate { .. })) {
                if let Some(EntityKind::FormattedDate { date, .. }) = link.map(|e| &e.kind) {
                    Step::Time(join::Schedule::starting(
                        Local.timestamp_opt(*date as i64, 0).single()?.naive_local(),
                    ))
                } else {
                    if range.is_empty() {
                        return None;
                    }
                    Step::Day {
                        month: Local::now().date_naive(),
                        year: None,
                    }
                }
            } else {
                let existing = link.and_then(|e| match &e.kind {
                    EntityKind::TextUrl { url } => Some(url.clone()),
                    _ => None,
                });
                Step::Link(Link::new(before.draft.selection(range)?.text, existing))
            };
        Some(Self {
            before,
            range,
            step,
        })
    }
    fn apply(&self, name: Option<String>, kind: EntityKind) -> Snapshot {
        let mut snap = self.before.clone();
        let mut range = self.range;
        if let Some(name) = name
            && snap.draft.selection(range).is_none_or(|t| t.text != name)
        {
            let mut selected =
                DraftEmoji::from_rich(&snap.draft.selection(range).unwrap_or_default());
            selected.update(&name);
            let len = utf16_len(&name);
            let replacement = selected
                .selection(Utf16Range::new(0, len))
                .unwrap_or_else(|| TextWithEntities::plain(name));
            snap.replace(range, replacement);
            range.length = len;
        }
        if let Some(done) = snap.draft.toggle(range, Some(kind)) {
            let end = Utf16Range::new(done.end().unwrap_or(range.offset), 0);
            if self.range.is_empty() {
                // InputField::commitMarkdownLinkEdit inserts a plain space after a new link.
                snap.replace(end, TextWithEntities::plain(" "));
            } else {
                snap.select(end);
            }
        }
        snap
    }
    pub(super) fn show(&mut self, root: &Ui) -> Option<Snapshot> {
        let action = match &mut self.step {
            Step::Link(edit) => edit.show(root),
            Step::Day { month, year } => {
                let (closed, selected) = calendar::pick(
                    root,
                    "composer-pick-day",
                    days(),
                    Local::now().date_naive(),
                    month,
                    year,
                    false,
                    None,
                );
                if let Some(day) = selected {
                    self.step = Step::Time(join::Schedule::starting(day.and_hms_opt(12, 0, 0)?));
                    root.ctx().request_repaint();
                    Decision::Pending
                } else if closed {
                    Decision::Cancel
                } else {
                    Decision::Pending
                }
            }
            Step::Time(editor) => {
                if editor.calendar(root, "composer-edit-day", days()) {
                    return None;
                }
                let mut decision = Decision::Pending;
                let modal = join::dialog(root, "composer-edit-time").show(root.ctx(), |ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(364., 197.), Sense::hover());
                    join::heading(ui, r, "Выберите дату и время");
                    let (time, enter) = editor.restriction_fields(ui, r.min, Local::now());
                    let date = time
                        .and_then(|dt| Local.from_local_datetime(&dt).earliest())
                        .map(|dt| dt.timestamp())
                        .filter(|v| (1..=2114380800).contains(v));
                    let (save, cancel) = join::footer(ui, r, "Сохранить", date.is_some());
                    if cancel {
                        decision = Decision::Cancel;
                    } else if (save || enter)
                        && let Some(ts) = date
                    {
                        decision = Decision::Apply(
                            None,
                            EntityKind::FormattedDate {
                                date: ts as i32,
                                flags: Default::default(),
                            },
                        );
                    }
                });
                if modal.should_close() {
                    Decision::Cancel
                } else {
                    decision
                }
            }
        };
        match action {
            Decision::Pending => None,
            Decision::Cancel => Some(self.before.clone()),
            Decision::Apply(name, kind) => Some(self.apply(name, kind)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn link_at_cursor_leaves_a_plain_space_for_the_next_word() {
        let before = Snapshot {
            draft: Default::default(),
            cursor: CCursorRange::default(),
        };
        let entry = Editor::new(before, false).unwrap();
        let s = entry.apply(
            Some("😺".into()),
            EntityKind::TextUrl {
                url: "https://example.invalid/".into(),
            },
        );
        assert_eq!(s.draft.text(), "😺 ");
        assert_eq!(s.draft.spans()[0].range, Utf16Range::new(0, 2));
        assert_eq!(s.range(), Utf16Range::new(3, 0));
    }
    #[test]
    fn date_and_link_apply_only_to_selected_utf16_range() {
        let mut before = Snapshot {
            draft: Default::default(),
            cursor: CCursorRange::default(),
        };
        before.draft.update("😺 Привет");
        before.select(Utf16Range::new(3, 6));
        let editor = Editor::new(before, true).unwrap();
        let date = editor.apply(
            None,
            EntityKind::FormattedDate {
                date: 1800000000,
                flags: Default::default(),
            },
        );
        assert_eq!(date.draft.spans()[0].range, Utf16Range::new(3, 6));
        assert!(matches!(
            Editor::new(date, true).unwrap().step,
            Step::Time(_)
        ));
        let result = editor.apply(
            Some("🖐".into()),
            EntityKind::TextUrl {
                url: "https://t.me/telegram".into(),
            },
        );
        assert_eq!(result.draft.text(), "😺 🖐");
        assert_eq!(result.draft.spans()[0].range, Utf16Range::new(3, 2));
        assert_eq!(result.range(), Utf16Range::new(5, 0));
    }
}

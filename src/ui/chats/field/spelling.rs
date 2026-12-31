//! Local asynchronous spellchecking for the composer. Word offsets in the
//! system API and in Telegram entities are UTF-16, egui uses scalar indices.
use super::*;
use std::{
    sync::{LazyLock, mpsc},
    time::Duration,
};
use unicode_segmentation::UnicodeSegmentation;

#[cfg(windows)]
mod windows;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Change {
    Add,
    Ignore,
    Remove,
}

#[derive(Clone, Debug)]
pub(super) struct Word {
    range: Utf16Range,
    text: String,
    pub suggestions: Vec<String>,
    pub added: bool,
}

fn skipped(draft: &DraftEmoji, range: Utf16Range) -> bool {
    skip_range(draft, &Utf16Map::new(draft.text()), range)
}
fn skip_range(draft: &DraftEmoji, map: &Utf16Map<'_>, range: Utf16Range) -> bool {
    let Ok(word) = map.slice(range) else {
        return true;
    };
    if range.length == 0
        || range.length > 99
        || !word.chars().any(char::is_alphabetic)
        || word
            .chars()
            .any(|c| !c.is_alphabetic() && !matches!(c, '\'' | '’' | '_' | '\u{301}'))
    {
        return true;
    }
    if draft.spans().iter().any(|e| {
        e.range.intersection(range).is_some()
            && (e.kind.is_link()
                || matches!(
                    e.kind,
                    EntityKind::Code
                        | EntityKind::Pre { .. }
                        | EntityKind::Underline
                        | EntityKind::CustomEmoji { .. }
                ))
    }) {
        return true;
    }
    let Ok(b) = map.range_to_utf8(range) else {
        return true;
    };
    let boundary =
        |c: char| c.is_whitespace() || matches!(c, '<' | '>' | '«' | '»' | '(' | ')' | '"' | ',');
    let start = draft.text()[..b.start].rfind(boundary).map_or(0, |i| {
        i + draft.text()[i..].chars().next().unwrap().len_utf8()
    });
    let end = b.end
        + draft.text()[b.end..]
            .find(boundary)
            .unwrap_or(draft.text().len() - b.end);
    let token = draft.text()[start..end].trim_end_matches(['.', ':', ';', '!', '?']);
    token.starts_with(['#', '/', '$'])
        || token.contains('@')
        || token.contains("://")
        || token
            .split_once('.')
            .is_some_and(|(s, suffix)| !s.is_empty() && suffix.len() >= 2)
}

fn under_cursor(draft: &DraftEmoji, index: usize) -> Option<Word> {
    let text = draft.text();
    let byte = text.char_indices().nth(index).map_or(text.len(), |p| p.0);
    for (offset, word) in text.unicode_word_indices() {
        if offset <= byte && byte <= offset + word.len() {
            let range = Utf16Map::new(text)
                .range_from_utf8(offset..offset + word.len())
                .ok()?;
            return (!skipped(draft, range)).then(|| Word {
                range,
                text: word.into(),
                suggestions: vec![],
                added: false,
            });
        }
    }
    None
}

impl Word {
    fn valid(&self, draft: &DraftEmoji) -> bool {
        Utf16Map::new(draft.text()).slice(self.range).ok() == Some(&self.text)
            && !skipped(draft, self.range)
    }
    pub(super) fn replace(&self, s: &mut Snapshot, n: usize) {
        let Some(replacement) = self.suggestions.get(n) else {
            return;
        };
        if !self.valid(&s.draft) {
            return;
        }
        let len = utf16_len(replacement);
        let mut content = TextWithEntities::plain(replacement.clone());
        for span in s
            .draft
            .spans()
            .iter()
            .filter(|e| e.range.contains_range(self.range))
        {
            let mut span = span.clone();
            span.range = Utf16Range::new(0, len);
            content.entities.push(span);
        }
        let Ok(bytes) = Utf16Map::new(s.draft.text()).range_to_utf8(self.range) else {
            return;
        };
        let first = s.draft.text()[..bytes.start].chars().count();
        let old = self.text.chars().count();
        let new = replacement.chars().count();
        let remap = |i: usize| {
            if i <= first {
                i
            } else if i < first + old {
                first + new
            } else {
                i - old + new
            }
        };
        if s.draft.splice(self.range, content).is_some() {
            s.cursor.primary = CCursor::new(remap(s.cursor.primary.index.0));
            s.cursor.secondary = CCursor::new(remap(s.cursor.secondary.index.0));
        }
    }
}

enum Job {
    Check(String, mpsc::Sender<Vec<Utf16Range>>),
    Lookup(Word, mpsc::Sender<Option<Word>>),
    Change(String, Change, mpsc::Sender<bool>),
}

#[cfg(windows)]
fn run(rx: mpsc::Receiver<(Job, egui::Context)>) {
    let engine = windows::Checker::new();
    for (task, ctx) in rx {
        match task {
            Job::Check(text, reply) => {
                let mut ranges = Vec::new();
                if let Some(engine) = &engine {
                    // Keep each COM call bounded, prefer a break between words.
                    let mut start = 0;
                    let mut units = 0;
                    while start < text.len() {
                        let rest = &text[start..];
                        let end = rest.char_indices().nth(4500).map_or(rest.len(), |(i, _)| {
                            rest[..i]
                                .rfind(char::is_whitespace)
                                .filter(|&p| p > 0)
                                .unwrap_or(i)
                        });
                        let chunk = &rest[..end];
                        for mut range in engine.check(chunk, false) {
                            range.offset += units;
                            ranges.push(range);
                        }
                        start += end;
                        units += utf16_len(chunk);
                    }
                }
                let _ = reply.send(ranges);
            }
            Job::Lookup(mut word, reply) => {
                let result = if word.added {
                    Some(word)
                } else if let Some(engine) = &engine
                    && !engine.check(&word.text, true).is_empty()
                {
                    word.suggestions = engine.suggestions(&word.text);
                    Some(word)
                } else {
                    None
                };
                let _ = reply.send(result);
            }
            Job::Change(word, action, reply) => {
                let _ = reply.send(
                    engine
                        .as_ref()
                        .is_some_and(|engine| engine.change(&word, action)),
                );
            }
        }
        ctx.request_repaint();
    }
}

#[cfg(windows)]
fn request<T>(ctx: &egui::Context, make: impl FnOnce(mpsc::Sender<T>) -> Job) -> mpsc::Receiver<T> {
    static WORKER: LazyLock<mpsc::SyncSender<(Job, egui::Context)>> = LazyLock::new(|| {
        let (tx, rx) = mpsc::sync_channel(16);
        let _ = std::thread::Builder::new()
            .name("spellcheck".into())
            .spawn(move || run(rx));
        tx
    });
    let (tx, rx) = mpsc::channel();
    let _ = WORKER.try_send((make(tx), ctx.clone()));
    rx
}
#[cfg(not(windows))]
fn request<T>(_: &egui::Context, _: impl FnOnce(mpsc::Sender<T>) -> Job) -> mpsc::Receiver<T> {
    mpsc::channel().1
}

#[derive(Default)]
pub(super) struct State {
    draft: DraftEmoji,
    due: Option<f64>,
    checking: Option<mpsc::Receiver<Vec<Utf16Range>>>,
    ranges: Vec<std::ops::Range<usize>>,
    pub keyboard: bool,
    pub word: Option<Word>,
    lookup: Option<Lookup>,
}

struct Lookup {
    point: egui::Pos2,
    keyboard: bool,
    answer: mpsc::Receiver<Option<Word>>,
}
pub(crate) struct DictionaryUpdate(String, Change, mpsc::Receiver<bool>);

pub(crate) fn finish(app: &mut App) {
    let Some(DictionaryUpdate(word, action, answer)) = app.dictionary_update.take() else {
        return;
    };
    match answer.try_recv() {
        Err(mpsc::TryRecvError::Empty) => {
            app.dictionary_update = Some(DictionaryUpdate(word, action, answer));
            return;
        }
        Ok(true) => {
            match action {
                Change::Add => {
                    app.settings.spelling_words.insert(word);
                }
                Change::Remove => {
                    app.settings.spelling_words.remove(&word);
                }
                Change::Ignore => {}
            }
            if action != Change::Ignore {
                app.settings_save_after =
                    Some(std::time::Instant::now() + Duration::from_millis(500));
            }
        }
        _ => app.global_error = Some("Не удалось изменить словарь.".into()),
    }
    app.field_editor.spelling.draft = Default::default();
}

impl State {
    pub(super) fn change(&self, app: &mut App, action: Change, s: &Snapshot) {
        if app.dictionary_update.is_some() {
            return;
        }
        let Some(word) = self.word.as_ref().filter(|w| w.valid(&s.draft)) else {
            return;
        };
        let text = word.text.clone();
        let answer = request(&app.context, |tx| Job::Change(text.clone(), action, tx));
        app.dictionary_update = Some(DictionaryUpdate(text, action, answer));
    }
    pub(super) fn watch(
        &mut self,
        ui: &Ui,
        draft: &DraftEmoji,
        output: &egui::text_edit::TextEditOutput,
        clip: egui::Rect,
    ) {
        let text = draft.text();
        let now = ui.input(|i| i.time);
        if &self.draft != draft {
            self.draft.clone_from(draft);
            self.checking = None;
            self.lookup = None;
            self.ranges.clear();
            self.due = (!text.is_empty()).then_some(if text.ends_with(char::is_whitespace) {
                now
            } else {
                now + 1.
            });
        }
        if let Some(time) = self.due {
            if now >= time {
                self.due = None;
                self.checking = Some(request(ui.ctx(), |tx| Job::Check(text.to_owned(), tx)));
            } else {
                ui.ctx()
                    .request_repaint_after(Duration::from_secs_f64(time - now));
            }
        }
        if let Some(checking) = self.checking.as_ref() {
            match checking.try_recv() {
                Ok(ranges) => {
                    let map = Utf16Map::new(text);
                    // Convert UTF-16 exactly once, independent of frame rate.
                    let indices: Vec<_> = text
                        .char_indices()
                        .map(|(b, _)| b)
                        .chain(std::iter::once(text.len()))
                        .collect();
                    self.ranges = ranges
                        .into_iter()
                        .filter(|&r| !skip_range(draft, &map, r))
                        .filter_map(|r| {
                            let bytes = map.range_to_utf8(r).ok()?;
                            Some(
                                indices.binary_search(&bytes.start).ok()?
                                    ..indices.binary_search(&bytes.end).ok()?,
                            )
                        })
                        .collect();
                    self.ranges.sort_by_key(|range| range.start);
                    self.checking = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.checking = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.ranges.is_empty() {
            return;
        }
        if output.galley.text() != text {
            return;
        }
        let painter = ui.painter_at(clip);
        let mut offset = 0;
        let stroke = egui::Stroke::new(1., color("spellUnderline"));
        for row in &output.galley.rows {
            let span = offset..offset + row.glyphs.len();
            offset = span.end + usize::from(row.ends_with_newline);
            let base = output.galley_pos + row.pos.to_vec2();
            let y = base.y + row.size.y - 1.;
            if y < clip.top() || y > clip.bottom() {
                continue;
            }
            let start = self.ranges.partition_point(|r| r.end <= span.start);
            for range in self.ranges[start..]
                .iter()
                .take_while(|r| r.start < span.end)
            {
                let from = range.start.max(span.start);
                let to = range.end.min(span.end);
                if from >= to {
                    continue;
                }
                let left = base.x + row.x_offset(egui::text::CharIndex(from - span.start));
                let right = base.x + row.x_offset(egui::text::CharIndex(to - span.start));
                let width = (right.min(clip.right()) - left.max(clip.left())).ceil() as usize;
                if width == 0 {
                    continue;
                }
                let points = (0..=width)
                    .map(|x| {
                        egui::pos2(
                            left.max(clip.left()) + x as f32,
                            y + [0., -1., 0., 1.][x % 4],
                        )
                    })
                    .collect();
                painter.add(egui::Shape::line(points, stroke));
            }
        }
    }

    pub(super) fn menu(
        &mut self,
        ui: &Ui,
        draft: &DraftEmoji,
        output: &egui::text_edit::TextEditOutput,
        open: bool,
        words: &std::collections::BTreeSet<String>,
    ) -> Option<menu::Menu> {
        let keyboard = std::mem::take(&mut self.keyboard);
        if open || keyboard {
            let (pos, index) = if keyboard {
                let cursor = output.cursor_range?.primary;
                let pos = output.galley.pos_from_cursor(cursor).min;
                (output.galley_pos + pos.to_vec2(), cursor.index.0)
            } else {
                let pos = ui.input(|i| i.pointer.interact_pos())?;
                (
                    pos,
                    output
                        .galley
                        .cursor_from_pos(pos - output.galley_pos)
                        .index
                        .0,
                )
            };
            self.lookup = None;
            if let Some(mut word) = under_cursor(draft, index) {
                word.added = words.contains(&word.text);
                self.lookup = Some(Lookup {
                    point: pos,
                    keyboard,
                    answer: request(ui.ctx(), |tx| Job::Lookup(word, tx)),
                });
            } else if !keyboard {
                return Some(menu::Menu::new(pos));
            }
        } else if self.lookup.is_some()
            && ui.input(|i| i.pointer.any_pressed() || i.key_pressed(Key::Escape))
        {
            self.lookup = None;
        }
        let waiting = self.lookup.as_ref()?;
        let word = match waiting.answer.try_recv() {
            Ok(answer) => answer.filter(|w| w.valid(draft)),
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => None,
        };
        let waiting = self.lookup.take()?;
        if word.is_none() && waiting.keyboard {
            return None;
        }
        let mut menu = menu::Menu::new(waiting.point);
        if let Some(w) = &word {
            menu.spelling(w, waiting.keyboard);
        }
        self.word = word;
        Some(menu)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::entities::Entity;
    #[test]
    fn spelling_skips_urls_emoji_code_and_underlined_runs() {
        let mut draft = DraftEmoji::default();
        for token in [
            "https://example.com/helllo",
            "#helllo",
            "@helllo",
            "helllo@example.org",
            "/helllo",
            "helllo2",
            "example.org",
            "☁️",
        ] {
            draft.update(token);
            assert!(under_cursor(&draft, 2).is_none(), "{token}");
        }
        for kind in [
            EntityKind::Pre {
                language: String::new(),
            },
            EntityKind::Code,
            EntityKind::Underline,
            EntityKind::TextUrl {
                url: "https://example.org".into(),
            },
        ] {
            let mut value = TextWithEntities::plain("helllo");
            value
                .entities
                .push(Entity::new(kind, Utf16Range::new(0, 6)));
            assert!(under_cursor(&DraftEmoji::from_rich(&value), 2).is_none());
        }
        assert_ne!(color("spellUnderline"), egui::Color32::TRANSPARENT);
    }
    #[test]
    fn spelling_replacement_preserves_utf16_styles_cursor_and_newer_edits() {
        let mut value = TextWithEntities::plain("😀 helllo!");
        value
            .entities
            .push(Entity::new(EntityKind::Bold, Utf16Range::new(3, 6)));
        let mut snap = Snapshot {
            draft: DraftEmoji::from_rich(&value),
            cursor: CCursorRange::one(CCursor::end_of_str(&value.text)),
        };
        let mut word = under_cursor(&snap.draft, 6).unwrap();
        word.suggestions = vec!["hello".into()];
        word.replace(&mut snap, 0);
        assert_eq!(snap.draft.text(), "😀 hello!");
        assert_eq!(snap.cursor.primary.index.0, 8);
        assert_eq!(
            snap.draft.spans(),
            [Entity::new(EntityKind::Bold, Utf16Range::new(3, 5))]
        );
        snap.draft.update("😀 friend!");
        word.replace(&mut snap, 0);
        assert_eq!(snap.draft.text(), "😀 friend!");
    }
}

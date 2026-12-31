//! Operations on cursor ranges are independent of viewport and network state.
//! A single undo stack includes both text and structural edits.
use super::*;
use std::collections::VecDeque;
use std::ops::Range;

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Caret {
    pub block: usize,
    pub field: usize,
    pub range: Range<usize>,
}
#[derive(Clone, Debug, Default, PartialEq)]
struct Snapshot {
    page: Page,
    caret: Caret,
}
#[derive(Default)]
pub(super) struct Document {
    pub page: Page,
    pub caret: Caret,
    undo: VecDeque<Snapshot>,
    redo: Vec<Snapshot>,
    typing: Option<(Instant, Caret)>,
    pub focus: bool,
    pub marks: Vec<(Format, bool)>,
}

impl Document {
    pub fn new(page: Page) -> Self {
        let mut doc = Self {
            page,
            ..Default::default()
        };
        let index = doc.page.blocks.len() - 1;
        let block = &doc.page.blocks[index];
        let field = block.fields.len() - 1;
        doc.move_to(index, field, block.fields[field].len());
        doc
    }
    pub fn block(&self) -> &Block {
        &self.page.blocks[self.caret.block]
    }
    pub fn field(&self) -> &Field {
        &self.block().fields[self.caret.field]
    }
    pub fn field_mut(&mut self) -> &mut Field {
        &mut self.page.blocks[self.caret.block].fields[self.caret.field]
    }
    pub fn selected(&self) -> &str {
        self.field().selected(self.caret.range.clone())
    }
    pub fn move_to(&mut self, block: usize, field: usize, pos: usize) {
        let p = pos.min(self.page.blocks[block].fields[field].len());
        self.caret = Caret {
            block,
            field,
            range: p..p,
        };
        self.focus = true;
        self.marks.clear();
    }
    pub fn select(&mut self, caret: Caret) {
        if self.caret != caret {
            self.caret = caret;
            self.marks.clear();
        }
    }
    fn snap(&self) -> Snapshot {
        Snapshot {
            page: self.page.clone(),
            caret: self.caret.clone(),
        }
    }
    pub fn change(&mut self) {
        self.typing = None;
        if self.undo.back().is_none_or(|v| v.page != self.page) {
            if self.undo.len() == 80 {
                self.undo.pop_front();
            }
            self.undo.push_back(self.snap());
        }
        self.redo.clear();
        self.focus = true;
    }
    pub fn has_undo(&self) -> bool {
        self.undo.back().is_some_and(|v| v.page != self.page)
    }
    pub fn has_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn undo(&mut self, redo: bool) {
        let Some(next) = (if redo {
            self.redo.pop()
        } else {
            self.undo.pop_back()
        }) else {
            return;
        };
        if redo {
            self.undo.push_back(self.snap());
        } else {
            self.redo.push(self.snap());
        }
        self.page = next.page;
        self.caret = next.caret;
        self.typing = None;
        self.marks.clear();
        self.focus = true;
    }
    pub fn active(&self, f: &Format) -> bool {
        self.marks
            .iter()
            .find_map(|(m, b)| (f == m).then_some(*b))
            .unwrap_or_else(|| self.field().covers(self.caret.range.clone(), f))
    }
    pub fn mark(&mut self, f: Format) {
        let range = self.caret.range.clone();
        let add = !self.active(&f);
        if range.is_empty() {
            self.marks.retain(|(old, _)| *old != f);
            if matches!(f, Format::Sub | Format::Super) {
                self.marks
                    .retain(|(old, _)| !matches!(old, Format::Sub | Format::Super));
            }
            self.marks.push((f, add));
            self.typing = None;
            self.focus = true;
        } else {
            self.change();
            self.field_mut().format(range, f, add);
        }
    }
    fn inherited(&self) -> Vec<(Format, bool)> {
        let mut marks = self.marks.clone();
        let start = self.caret.range.start;
        if start > 0 {
            for s in &self.field().spans {
                if s.range.start < start
                    && start <= s.range.end
                    && !matches!(
                        s.format,
                        Format::Emoji(_)
                            | Format::Date(..)
                            | Format::Math
                            | Format::Mention(_)
                            | Format::Button(_)
                            | Format::Link(_)
                    )
                    && !marks.iter().any(|(old, _)| *old == s.format)
                {
                    marks.push((s.format.clone(), true));
                }
            }
        }
        marks
    }
    pub fn typed(&mut self, after: String, range: Range<usize>) {
        if self
            .typing
            .as_ref()
            .is_none_or(|(at, c)| at.elapsed() > Duration::from_millis(650) || c != &self.caret)
        {
            self.change();
        }
        let marks = self.inherited();
        let cursor = self.caret.range.start;
        self.field_mut().reconcile(after, &marks, cursor);
        self.caret.range = range;
        self.typing = Some((Instant::now(), self.caret.clone()));
        self.focus = false;
    }
    pub fn insert(&mut self, text: &str, extra: Option<Format>) {
        let mut marks = self.inherited();
        if let Some(f) = extra {
            marks.push((f, true));
        }
        self.change();
        let r = self.caret.range.clone();
        let at = self.field_mut().replace(r, text, &marks);
        self.caret.range = at..at;
    }
    pub fn transform(&mut self, kind: D) {
        let at = self.caret.block;
        let field = self.caret.field;
        let target = match (&self.block().kind, &kind) {
            (D::List(_, flags), D::List(which, _)) => D::List(*which, flags.clone()),
            (
                D::List(..)
                | D::Table(_)
                | D::Buttons(_)
                | D::Attachment(_)
                | D::Map(_)
                | D::Details { .. },
                _,
            ) => {
                if matches!(self.block().kind, D::List(..)) && matches!(kind, D::Text) {
                    self.change();
                    let lines = self.page.blocks.remove(at).fields;
                    self.page
                        .blocks
                        .splice(at..at, lines.into_iter().map(Block::text));
                    self.caret.block += field;
                    self.caret.field = 0;
                } else {
                    self.add(Block {
                        kind,
                        ..Block::default()
                    });
                }
                return;
            }
            _ => kind,
        };
        self.change();
        let b = &mut self.page.blocks[at];
        b.kind = target;
        if matches!(b.kind, D::Quote { pull: true, .. } | D::Details { .. }) && b.fields.len() == 1
        {
            b.fields.push(Field::default());
        }
        if !matches!(b.kind, D::Quote { .. } | D::Details { .. } | D::List(..))
            && b.fields.len() > 1
        {
            let rest = b.fields.split_off(1);
            self.page
                .blocks
                .splice(at + 1..at + 1, rest.into_iter().map(Block::text));
            self.caret.block += field;
            self.caret.field = 0;
        }
    }
    pub fn add(&mut self, b: Block) {
        self.change();
        let divider = matches!(b.kind, D::Divider);
        let mut at = self.caret.block;
        if self.block().empty() {
            self.page.blocks[at] = b;
        } else {
            at += 1;
            self.page.blocks.insert(at, b);
        }
        if divider {
            at += 1;
            self.page.blocks.insert(at, Block::default());
        }
        self.move_to(at, 0, 0);
    }
    pub fn remove(&mut self) {
        self.change();
        self.page.blocks.remove(self.caret.block);
        if self.page.blocks.is_empty() {
            self.page.blocks.push(Block::default());
        }
        self.move_to(self.caret.block.min(self.page.blocks.len() - 1), 0, 0);
    }
    pub fn next(&mut self, reverse: bool) {
        let (b, f) = (self.caret.block, self.caret.field);
        if reverse {
            if f > 0 {
                self.move_to(b, f - 1, usize::MAX);
            } else if b > 0 {
                self.move_to(b - 1, self.page.blocks[b - 1].fields.len() - 1, usize::MAX);
            }
        } else if f + 1 < self.block().fields.len() {
            self.move_to(b, f + 1, 0);
        } else if b + 1 < self.page.blocks.len() {
            self.move_to(b + 1, 0, 0);
        } else if matches!(self.block().kind, D::Table(_)) {
            self.cell_change(false, true, false, usize::MAX);
        }
    }
    pub fn cell_change(&mut self, column: bool, after: bool, remove: bool, max_cols: usize) {
        let (b, f) = (self.caret.block, self.caret.field);
        let mut updated = self.block().clone();
        if let Some(next) = updated.table_change(f, column, after, remove, max_cols) {
            self.change();
            self.page.blocks[b] = updated;
            self.move_to(b, next, 0);
        } else if remove {
            self.remove();
        }
    }
    pub fn split(&mut self) {
        let (b, f) = (self.caret.block, self.caret.field);
        if matches!(self.block().kind, D::Table(_)) && f + 1 < self.block().fields.len() {
            self.next(false);
            return;
        }
        if matches!(self.block().kind, D::Code(_)) {
            self.insert("\n", None);
            return;
        }
        self.change();
        let cut = self.caret.range.clone();
        if matches!(self.block().kind, D::List(..)) && self.field().text.is_empty() {
            let block = &mut self.page.blocks[b];
            if let D::List(kind, flags) = &mut block.kind {
                let right = block.fields.split_off(f + 1);
                let checks = flags.split_off(f + 1);
                let kind = *kind;
                flags.pop();
                block.fields.pop();
                let new = if block.fields.is_empty() {
                    *block = Block::default();
                    b
                } else {
                    self.page.blocks.insert(b + 1, Block::default());
                    b + 1
                };
                if !right.is_empty() {
                    self.page.blocks.insert(
                        new + 1,
                        Block {
                            kind: D::List(kind, checks),
                            fields: right,
                        },
                    );
                }
                self.move_to(new, 0, 0);
            }
            return;
        }
        let next = self.field().slice(cut.end..self.field().len());
        let left = self.field().slice(0..cut.start);
        let block = &mut self.page.blocks[b];
        match &mut block.kind {
            D::List(_, flags) => {
                flags.insert(f + 1, false);
                block.fields[f] = left;
                block.fields.insert(f + 1, next);
                self.move_to(b, f + 1, 0);
            }
            D::Details { open } if f == 0 => {
                *open = true;
                if block.fields.len() < 2 {
                    block.fields.push(Field::default());
                }
                self.move_to(b, 1, 0);
            }
            D::Attachment(_) | D::Map(_) | D::Math | D::Buttons(_) | D::Table(_) | D::Divider => {
                self.page.blocks.insert(b + 1, Block::default());
                self.move_to(b + 1, 0, 0);
            }
            _ => {
                block.fields[f] = left;
                self.page.blocks.insert(b + 1, Block::text(next));
                self.move_to(b + 1, 0, 0);
            }
        }
    }
    pub fn backspace(&mut self) {
        let (b, f) = (self.caret.block, self.caret.field);
        if f > 0 {
            if matches!(self.block().kind, D::List(..)) {
                self.change();
                let block = &mut self.page.blocks[b];
                if let D::List(_, flags) = &mut block.kind {
                    flags.remove(f);
                }
                let next = block.fields.remove(f);
                let at = join(&mut block.fields[f - 1], next);
                self.move_to(b, f - 1, at);
            } else {
                self.next(true);
            }
        } else if !matches!(self.block().kind, D::Text) {
            if matches!(
                self.block().kind,
                D::Attachment(_) | D::Map(_) | D::Buttons(_) | D::Math | D::Table(_) | D::Divider
            ) {
                self.remove();
            } else {
                self.transform(D::Text);
            }
        } else if b > 0 {
            if matches!(self.page.blocks[b - 1].kind, D::Divider) {
                self.change();
                self.page.blocks.remove(b - 1);
                self.move_to(b - 1, 0, 0);
            } else if matches!(
                self.page.blocks[b - 1].kind,
                D::Text | D::Heading(_) | D::Code(_) | D::Footer | D::Quote { .. }
            ) {
                self.change();
                let next = self.page.blocks.remove(b).fields.remove(0);
                let at = join(&mut self.page.blocks[b - 1].fields[0], next);
                self.move_to(b - 1, 0, at);
            } else if self.field().text.is_empty() {
                self.change();
                self.page.blocks.remove(b);
                self.move_to(b - 1, 0, usize::MAX);
            } else {
                self.next(true);
            }
        }
    }
    pub fn find(&mut self, query: &str, back: bool, first: bool) -> usize {
        if query.is_empty() {
            return 0;
        }
        let query = query
            .chars()
            .flat_map(char::to_lowercase)
            .collect::<Vec<_>>();
        let mut found = Vec::new();
        for (block, b) in self.page.blocks.iter().enumerate() {
            for (field, f) in b.fields.iter().enumerate() {
                let text = f
                    .text
                    .chars()
                    .map(|c| c.to_lowercase().next().unwrap_or(c))
                    .collect::<Vec<_>>();
                for (start, w) in text.windows(query.len()).enumerate() {
                    if w == query {
                        found.push(Caret {
                            block,
                            field,
                            range: start..start + w.len(),
                        });
                    }
                }
            }
        }
        let n = found.len();
        if n > 0 {
            let pos = found.iter().position(|c| *c == self.caret);
            let i = if first {
                0
            } else if back {
                (pos.unwrap_or(0) + n - 1) % n
            } else {
                pos.map_or(0, |i| (i + 1) % n)
            };
            self.select(found.swap_remove(i));
        }
        n
    }
}
fn join(into: &mut Field, other: Field) -> usize {
    let n = into.len();
    into.text.push_str(&other.text);
    into.spans.extend(other.spans.into_iter().map(|mut span| {
        span.range = span.range.start + n..span.range.end + n;
        span
    }));
    n
}

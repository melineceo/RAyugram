//! Rich text belonging to an unsent poll or checklist. Keys refer to the
//! editable rows, not the compact sequence of non-empty rows sent to Telegram.
use std::collections::BTreeMap;

use super::{e, t};
use crate::text::{
    composer::DraftEmoji,
    entities::TextWithEntities,
    offsets::{Utf16Range, utf16_len},
};

#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub(crate) enum FormField {
    Title,
    Description,
    Item(usize),
    Solution,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct FormText(BTreeMap<FormField, DraftEmoji>);
impl FormText {
    pub(crate) fn edit(&mut self, field: FormField) -> &mut DraftEmoji {
        self.0.entry(field).or_default()
    }

    pub(crate) fn remap(&mut self, map: impl Fn(usize) -> Option<usize>) {
        self.0 = std::mem::take(&mut self.0)
            .into_iter()
            .filter_map(|(key, value)| match key {
                FormField::Item(i) => map(i).map(|i| (FormField::Item(i), value)),
                _ => Some((key, value)),
            })
            .collect();
    }

    pub(super) fn rich(&self, field: FormField, src: &str) -> TextWithEntities {
        let text = src.trim();
        let start = utf16_len(src) - utf16_len(src.trim_start());
        let mut data = self.0.get(&field).cloned().unwrap_or_default();
        data.update(src);
        data.selection(Utf16Range::new(start, utf16_len(text)))
            .unwrap_or_else(|| TextWithEntities::plain(text))
    }

    pub(super) fn solution(&self, src: &str) -> TextWithEntities {
        let mut data = self
            .0
            .get(&FormField::Solution)
            .cloned()
            .unwrap_or_default();
        data.update(src);
        data.outgoing(src.trim())
    }

    pub(super) fn tl(&self, field: FormField, src: &str) -> e::TextWithEntities {
        let rich = self.rich(field, src);
        t::TextWithEntities {
            entities: crate::telegram::entities::to_tl(&rich).unwrap_or_default(),
            text: rich.text,
        }
        .into()
    }
}

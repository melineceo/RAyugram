//! messages.getSuggestedDialogFilters / updateDialogFiltersOrder.
//! Never derive filters from local peer types or send an order based on a stale list.
use super::{ChatFilter, tl};
use std::collections::HashSet;
use tl::{enums as e, functions::messages as api};

#[derive(Clone, Debug)]
pub struct Recommendation {
    pub filter: ChatFilter,
    pub description: String,
    // Keep the original TL peers, access hashes, entities and pins. A suggested
    // filter has no stable id until UpdateDialogFilter creates a new one.
    raw: tl::types::DialogFilter,
}

fn id(filter: &e::DialogFilter) -> i32 {
    match filter {
        e::DialogFilter::Default => 0,
        e::DialogFilter::Filter(f) => f.id,
        e::DialogFilter::Chatlist(f) => f.id,
    }
}

pub(super) fn collect(values: Vec<e::DialogFilterSuggested>, account: i64) -> Vec<Recommendation> {
    let mut entries = Vec::<Recommendation>::new();
    for e::DialogFilterSuggested::Suggested(value) in values {
        let e::DialogFilter::Filter(raw) = value.filter else {
            continue;
        };
        let filter = ChatFilter::from_tl(e::DialogFilter::Filter(raw.clone()), account);
        if !entries.iter().any(|r| r.filter.same_suggestion(&filter)) {
            entries.push(Recommendation {
                filter,
                raw,
                description: value.description,
            });
        }
    }
    entries
}

impl Recommendation {
    pub(super) fn prepare(
        self,
        current: &[e::DialogFilter],
        account: i64,
    ) -> Result<api::UpdateDialogFilter, String> {
        if current.iter().any(|f| {
            self.filter
                .same_suggestion(&ChatFilter::from_tl(f.clone(), account))
        }) {
            return Err("Эта папка уже добавлена.".into());
        }
        let used: HashSet<_> = current.iter().map(id).collect();
        let id = (2..=i32::MAX)
            .find(|n| !used.contains(n))
            .ok_or("Нет доступного номера папки.")?;
        let filter = e::DialogFilter::Filter(tl::types::DialogFilter { id, ..self.raw });
        Ok(api::UpdateDialogFilter {
            id,
            filter: Some(filter),
        })
    }
}

pub(super) fn reorder(
    current: &[e::DialogFilter],
    before: &[i32],
    order: Vec<i32>,
) -> Result<api::UpdateDialogFiltersOrder, String> {
    let mut actual: Vec<_> = current.iter().map(id).collect();
    if !actual.contains(&0) {
        actual.insert(0, 0);
    }
    let set: HashSet<_> = before.iter().copied().collect();
    if actual != before
        || before.len() != order.len()
        || set.len() != before.len()
        || set != order.iter().copied().collect()
        || before == order
    {
        return Err("Список папок изменился. Повторите попытку.".into());
    }
    Ok(api::UpdateDialogFiltersOrder { order })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn raw(id: i32) -> e::DialogFilter {
        let mut edit = super::super::FolderEdit::new(None);
        edit.title = "Контакты".into();
        edit.rules.contacts = true;
        let mut filter = super::super::prepare(1, &Default::default(), &[], edit, false)
            .unwrap()
            .filter
            .unwrap();
        if let e::DialogFilter::Filter(f) = &mut filter {
            f.id = id;
        }
        filter
    }
    #[test]
    fn folder_recommendations_preserve_the_server_rule_and_allocate_a_fresh_id() {
        let suggested = |n| {
            e::DialogFilterSuggested::Suggested(tl::types::DialogFilterSuggested {
                filter: raw(n),
                description: "Личные чаты".into(),
            })
        };
        let mut list = collect(vec![suggested(2), suggested(4)], 1);
        assert_eq!(list.len(), 1);
        let value = list.pop().unwrap();
        assert!(value.clone().prepare(&[raw(3)], 1).is_err());
        let mut different = raw(2);
        if let e::DialogFilter::Filter(f) = &mut different {
            f.bots = true;
        }
        let update = value
            .prepare(&[e::DialogFilter::Default, different], 1)
            .unwrap();
        assert_eq!((update.id, update.filter), (3, Some(raw(3))));
    }
    #[test]
    fn folder_order_rejects_repetition_omissions_and_concurrent_reordering() {
        let expected = &[0, 2, 3];
        for order in [
            vec![0, 2, 2],
            vec![0, 3],
            vec![0, 2, 4],
            vec![3, 2, 0, 4],
            vec![0, 2, 3],
        ] {
            assert!(reorder(&[raw(2), raw(3)], expected, order).is_err());
        }
        assert!(reorder(&[raw(3), raw(2)], expected, vec![3, 0, 2]).is_err());
        assert_eq!(
            reorder(&[raw(2), raw(3)], expected, vec![3, 0, 2])
                .unwrap()
                .order,
            [3, 0, 2]
        );
    }
}

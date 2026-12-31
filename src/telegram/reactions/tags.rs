//! Saved Messages has a separate, server-ordered reaction list. Do not mix
//! it with recent chat reactions or promote the double-click reaction.
use super::{reaction_from_tl, reaction_to_tl};
use crate::reactions::model::ReactionId;
use grammers_client::Client;
use grammers_tl_types::{enums as e, functions::messages as f};

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tag {
    pub reaction: ReactionId,
    pub title: Option<String>,
    pub count: i32,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Catalog {
    pub mine: Vec<Tag>,
    defaults: Vec<ReactionId>,
    compact_documents: Vec<i64>,
}

impl Catalog {
    pub fn choices(&self) -> Vec<ReactionId> {
        let mut seen = std::collections::HashSet::new();
        self.mine
            .iter()
            .map(|t| &t.reaction)
            .chain(&self.defaults)
            .filter(|r| !r.is_empty() && **r != ReactionId::Paid && seen.insert((*r).clone()))
            .cloned()
            .collect()
    }
    pub fn title(&self, r: &ReactionId) -> Option<&str> {
        self.mine
            .iter()
            .find(|t| &t.reaction == r)?
            .title
            .as_deref()
    }
    // Resolve only the first row when Saved Messages is visible. Custom tags
    // are Telegram documents and may take several frames to decode. There
    // are at most ten 32px columns, with one reserved for the expander.
    pub fn compact_documents(&self) -> &[i64] {
        &self.compact_documents
    }

    pub fn apply(&mut self, result: Update) {
        if let Some(mine) = result.mine {
            self.mine = mine;
        }
        if let Some(defaults) = result.defaults {
            self.defaults = defaults;
        }
        self.compact_documents = self
            .choices()
            .into_iter()
            .take(9)
            .filter_map(|id| match id {
                ReactionId::CustomEmoji(document) => Some(document),
                _ => None,
            })
            .collect();
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Update {
    mine: Option<Vec<Tag>>,
    defaults: Option<Vec<ReactionId>>,
}

pub(crate) async fn load(client: &Client) -> Update {
    let defaults = f::GetDefaultTagReactions { hash: 0 };
    let saved = f::GetSavedReactionTags {
        peer: None,
        hash: 0,
    };
    let (a, b) = tokio::join!(client.invoke(&defaults), client.invoke(&saved));
    let defaults = match a {
        Ok(e::messages::Reactions::Reactions(page)) => {
            Some(page.reactions.iter().filter_map(reaction_from_tl).collect())
        }
        _ => None,
    };
    let mine = match b {
        Ok(e::messages::SavedReactionTags::Tags(page)) => Some(
            page.tags
                .into_iter()
                .filter_map(|e::SavedReactionTag::Tag(t)| {
                    let reaction = reaction_from_tl(&t.reaction)?;
                    Some(Tag {
                        reaction,
                        title: t.title.filter(|s| !s.is_empty()),
                        count: t.count,
                    })
                })
                .collect(),
        ),
        _ => None,
    };
    Update { mine, defaults }
}

pub(crate) async fn rename(
    client: &Client,
    reaction: ReactionId,
    title: String,
) -> Result<(), String> {
    let title = title.trim().to_string();
    let ok = client
        .invoke(&f::UpdateSavedReactionTag {
            reaction: reaction_to_tl(&reaction),
            title: (!title.is_empty()).then_some(title),
        })
        .await
        .map_err(|e| e.to_string())?;
    if !ok {
        return Err("Не удалось сохранить название тега".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_documents_skip_repeated_tags_and_stop_before_the_second_row() {
        let mut catalog = Catalog::default();
        let mut tags = vec![ReactionId::Emoji("⭐".into()), ReactionId::CustomEmoji(1)];
        tags.extend((1..=54).map(ReactionId::CustomEmoji));
        catalog.apply(Update {
            mine: None,
            defaults: Some(tags),
        });
        assert_eq!(catalog.compact_documents(), &[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(catalog.choices().len(), 55);
    }

    #[test]
    fn own_tags_precede_defaults_once_in_server_order() {
        let (book, star, custom) = (
            ReactionId::Emoji("📚".into()),
            ReactionId::Emoji("⭐".into()),
            ReactionId::CustomEmoji(777),
        );
        let mut c = Catalog::default();
        c.apply(Update {
            mine: Some(vec![
                Tag {
                    reaction: custom.clone(),
                    title: Some("Личное".into()),
                    count: 4,
                },
                Tag {
                    reaction: book.clone(),
                    title: None,
                    count: 2,
                },
            ]),
            defaults: Some(vec![star.clone(), book.clone(), ReactionId::Paid]),
        });
        assert_eq!(c.compact_documents(), &[777]);
        assert_eq!(c.title(&custom), Some("Личное"));
        assert_eq!(c.choices(), vec![custom, book, star.clone()]);
        c.apply(Update {
            mine: Some(vec![]),
            defaults: None,
        });
        assert_eq!(c.choices()[0], star);
        assert!(c.compact_documents().is_empty());
    }
}

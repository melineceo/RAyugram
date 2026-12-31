//! Reply metadata common to SendMessage, SendMedia, SendMultiMedia and inline
//! bot results. Resolve the original peer in the worker that owns the session.
use crate::text::{
    entities::{EntityKind, TextWithEntities},
    offsets::Utf16Range,
};
use grammers_session::types::PeerRef;
use grammers_tl_types::{enums as e, functions as f};
use std::collections::HashMap;

pub(crate) const DEFAULT_LIMIT: usize = 1024;

pub(super) struct Limits {
    pub quote:Option<usize>,
    pub article:super::article::Limits,
    pub unique:usize,
    pub stars:i32,
}

pub(super) async fn limits(client: &grammers_client::Client) -> Option<Limits> {
    let e::help::AppConfig::Config(config) = client
        .invoke(&f::help::GetAppConfig { hash: 0 })
        .await
        .ok()?
    else {
        return None;
    };
    let e::Jsonvalue::JsonObject(data) = config.config else {
        return None;
    };
    let article=super::article::Limits::config(&data.value);
    let number=|key:&str| data.value.iter().find_map(|e::JsonobjectValue::JsonObjectValue(item)| {
        let e::Jsonvalue::JsonNumber(n) = &item.value else {return None;};
        (item.key == key && (1.0..=i32::MAX as f64).contains(&n.value)).then_some(n.value as usize)
    });
    Some(Limits{
        article,
        quote:number("quote_length_max"),
        unique:number("reactions_uniq_max").unwrap_or(11),
        stars:number("stars_paid_reaction_amount_max").unwrap_or(10_000) as i32,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Quote {
    pub offset: usize,
    pub body: TextWithEntities,
}
impl Quote {
    // HistoryView::Element::FindSelectedQuote filters entity types, clips
    // intersections and measures the offset in the original UTF-16 text.
    pub fn select(text: &TextWithEntities, span: Utf16Range, limit: usize) -> Option<Self> {
        let mut selected = text.slice(span).ok()?;
        if span.length > limit {
            let mut length = 0;
            for ch in selected.text.chars() {
                if length + ch.len_utf16() > limit {
                    break;
                }
                length += ch.len_utf16();
            }
            selected = selected.slice(Utf16Range::new(0, length)).ok()?;
        }
        if selected.text.is_empty() {
            return None;
        }
        selected.entities.retain(|e| {
            !e.local
                && matches!(
                    e.kind,
                    EntityKind::Bold
                        | EntityKind::Italic
                        | EntityKind::Underline
                        | EntityKind::Strike
                        | EntityKind::Spoiler
                        | EntityKind::CustomEmoji { .. }
                        | EntityKind::FormattedDate { .. }
                )
        });
        Some(Self {
            offset: span.offset,
            body: selected,
        })
    }
    pub fn span(&self) -> Utf16Range {
        Utf16Range::new(self.offset, self.body.text.encode_utf16().count())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Details {
    pub source: i64,
    pub message: i32,
    pub quote: Option<Quote>,
    peer: Option<PeerRef>,
}
impl Details {
    pub fn new(source: i64, message: i32, quote: Option<Quote>) -> Self {
        Self {
            source,
            message,
            quote,
            peer: None,
        }
    }
    pub(super) fn resolve(details: &mut Option<Self>, peers: &HashMap<i64, PeerRef>) {
        if let Some(d) = details {
            d.peer = peers.get(&d.source).copied();
        }
    }
    pub(super) fn apply(
        details: Option<&Self>,
        chat: i64,
        reply: &mut Option<e::InputReplyTo>,
    ) -> Result<(), String> {
        let Some(details) = details else {
            return Ok(());
        };
        let Some(e::InputReplyTo::Message(r)) = reply else {
            return Err("Сообщение для ответа недоступно".into());
        };
        if details.message <= 0 || r.reply_to_msg_id != details.message {
            return Err("Сообщение для ответа изменилось".into());
        }
        if chat != details.source {
            r.reply_to_peer_id = Some(details.peer.ok_or("Исходный чат недоступен")?.into());
        }
        if let Some(quote) = &details.quote {
            quote.body.validate().map_err(|_| "Некорректная цитата")?;
            r.quote_offset =
                Some(i32::try_from(quote.offset).map_err(|_| "Некорректная позиция цитаты")?);
            r.quote_text = Some(quote.body.text.clone());
            r.quote_entities = super::entities::to_tl(&quote.body);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::entities::Entity;
    #[test]
    fn repeated_text_and_surrogates_use_original_utf16_offsets() {
        let mut t = TextWithEntities::plain("Да! 🙂 Да!🔥");
        t.entities = vec![
            Entity::new(EntityKind::Bold, Utf16Range::new(3, 6)),
            Entity::new(
                EntityKind::TextUrl {
                    url: "https://example.invalid".into(),
                },
                Utf16Range::new(7, 3),
            ),
            Entity::new(
                EntityKind::CustomEmoji { document_id: 123 },
                Utf16Range::new(10, 2),
            ),
        ];
        let q = Quote::select(&t, Utf16Range::new(7, 5), DEFAULT_LIMIT).unwrap();
        assert_eq!(q.body.text, "Да!🔥");
        assert_eq!(q.body.entities.len(), 2);
        assert_eq!(q.body.entities[0].range, Utf16Range::new(0, 2));
        assert_eq!(q.body.entities[1].range, Utf16Range::new(3, 2));
        assert_eq!(Quote::select(&t, q.span(), 4).unwrap().body.text, "Да!");
        assert!(Quote::select(&t, Utf16Range::new(5, 5), 4).is_none());
        let d = Details::new(45, 88, Some(q));
        let mut r = super::super::forum::reply(99, Some(88));
        Details::apply(Some(&d), 45, &mut r).unwrap();
        let Some(e::InputReplyTo::Message(m)) = r else {
            panic!()
        };
        assert_eq!(m.top_msg_id, Some(99));
        assert_eq!(m.quote_offset, Some(7));
        assert_eq!(m.quote_text.as_deref(), Some("Да!🔥"));
        assert!(
            matches!(m.quote_entities.as_ref().unwrap()[1],e::MessageEntity::CustomEmoji(ref v) if v.offset==3&&v.length==2)
        );
    }
    #[test]
    fn missing_source_or_changed_target_must_not_reply_to_someone_else() {
        let d = Details::new(9, 8, None);
        assert!(Details::apply(Some(&d), 4, &mut super::super::forum::reply(1, Some(8))).is_err());
        assert!(Details::apply(Some(&d), 9, &mut super::super::forum::reply(1, Some(7))).is_err());
        assert!(Details::apply(Some(&d), 9, &mut None).is_err());
    }
}

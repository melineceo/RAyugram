//! api_compose_with_ai.cpp / data_ai_compose_tones.cpp.
use super::{Client, e, f, t};
use crate::text::entities::TextWithEntities;
use grammers_mtsender::InvocationError;

#[derive(Clone, Debug)]
pub(crate) struct Apply {
    pub generation: u64,
    pub token: u64,
    pub slug: String,
    pub cached: Option<e::AiComposeTone>,
    pub part: TextWithEntities,
}
pub(crate) type Outcome = Result<TextWithEntities, String>;
pub(super) fn input(tone: e::AiComposeTone) -> e::InputAiComposeTone {
    match tone {
        e::AiComposeTone::Default(d) => t::InputAiComposeToneDefault { tone: d.tone }.into(),
        e::AiComposeTone::Tone(t) => t::InputAiComposeToneId {
            id: t.id,
            access_hash: t.access_hash,
        }
        .into(),
    }
}
fn reason(error: InvocationError) -> String {
    match error {
        InvocationError::Rpc(error) => error.name,
        _ => "NETWORK_ERROR".to_owned(),
    }
}
fn request(part: &TextWithEntities, tone: e::AiComposeTone) -> f::messages::ComposeMessageWithAi {
    f::messages::ComposeMessageWithAi {
        proofread: false,
        emojify: false,
        translate_to_lang: None,
        tone: Some(input(tone)),
        text: t::TextWithEntities {
            text: part.text.clone(),
            entities: crate::telegram::entities::to_tl(part).unwrap_or_default(),
        }
        .into(),
    }
}
pub(super) async fn apply(client: &Client, op: &Apply) -> Outcome {
    let tone = if let Some(e::AiComposeTone::Tone(t)) = &op.cached
        && t.slug == op.slug
    {
        e::AiComposeTone::Tone(t.clone())
    } else {
        let tones = client
            .invoke(&f::aicompose::GetTone {
                tone: t::InputAiComposeToneSlug {
                    slug: op.slug.clone(),
                }
                .into(),
            })
            .await
            .map_err(reason)?;
        let e::aicompose::Tones::Tones(t) = tones else {
            return Err("TONE_NOT_FOUND".to_owned());
        };
        t.tones
            .into_iter()
            .next()
            .ok_or_else(|| "TONE_NOT_FOUND".to_owned())?
    };
    let e::messages::ComposedMessageWithAi::Ai(result) = client
        .invoke(&request(&op.part, tone))
        .await
        .map_err(reason)?;
    let e::TextWithEntities::Entities(text) = result.result_text;
    Ok(crate::telegram::entities::from_tl(
        &text.text,
        &text.entities,
    ))
}

#[test]
fn shortcut_style_request_preserves_formatting_and_never_sends_a_chat_id() {
    use crate::text::{
        entities::{Entity, EntityKind},
        offsets::Utf16Range,
    };
    let mut rich = TextWithEntities::plain("🪴Привет");
    rich.entities
        .push(Entity::new(EntityKind::Italic, Utf16Range::new(2, 6)));
    let tone = t::AiComposeToneDefault {
        tone: "plain".into(),
        emoji_id: 1,
        title: "plain".into(),
    }
    .into();
    let msg = request(&rich, tone);
    let e::TextWithEntities::Entities(body) = msg.text;
    assert_eq!(
        crate::telegram::entities::from_tl(&body.text, &body.entities),
        rich
    );
    assert!(!msg.proofread && !msg.emojify && msg.translate_to_lang.is_none());
}

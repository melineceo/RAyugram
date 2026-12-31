mod external;
use crate::text::entities::TextWithEntities;
use grammers_client::Client;
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;

pub enum Request {
    Check(u64),
    SetHidden(u64, bool),
    Text {
        token: u64,
        ids: Vec<i32>,
        selection:Option<TextWithEntities>,
        language: String,
        external: Option<(
            crate::ayu::settings::TranslationProvider,
            Vec<TextWithEntities>,
        )>,
    },
}

#[derive(Clone, Debug)]
pub struct Reply {
    pub account: i64,
    pub chat: i64,
    pub token: u64,
    pub result: Result<Value, String>,
}

#[derive(Clone, Debug)]
pub enum Value {
    Hidden(bool),
    Text(Vec<TextWithEntities>),
}

pub async fn execute(
    client: &Client,
    account: i64,
    chat: i64,
    peer: Option<PeerRef>,
    request: Request,
) -> Reply {
    let token = match &request {
        Request::Check(t) | Request::SetHidden(t, _) | Request::Text { token: t, .. } => *t,
    };
    let result: anyhow::Result<Value> = async {
        let peer = peer.ok_or_else(|| anyhow::anyhow!("Чат недоступен"))?;
        match request {
            Request::Check(_) => Ok(Value::Hidden(
                super::peer_info::load(client, peer)
                    .await?
                    .hidden_translation,
            )),
            Request::SetHidden(_, disabled) => {
                let saved = client
                    .invoke(&tl::functions::messages::TogglePeerTranslations {
                        peer: peer.into(),
                        disabled,
                    })
                    .await?;
                anyhow::ensure!(saved, "Telegram не сохранил настройки перевода");
                Ok(Value::Hidden(disabled))
            }
            Request::Text {
                external: Some((provider, texts)),
                language,
                ..
            } => Ok(Value::Text(
                external::translate(provider, &language, &texts).await?,
            )),
            Request::Text { ids, language, selection, .. } => {
                let count = ids.len();
                let text=selection.map(|s|vec![tl::types::TextWithEntities{
                    entities:super::entities::to_tl(&s).unwrap_or_default(),text:s.text
                }.into()]);
                let tl::enums::messages::TranslatedText::TranslateResult(result) = client
                    .invoke(&tl::functions::messages::TranslateText {
                        peer: text.is_none().then(||peer.into()),
                        id: text.is_none().then_some(ids),
                        text,
                        to_lang: language,
                        tone: None,
                    })
                    .await?;
                anyhow::ensure!(
                    result.result.len() == count,
                    "Telegram вернул неполный перевод"
                );
                let texts = result
                    .result
                    .into_iter()
                    .map(|item| {
                        let tl::enums::TextWithEntities::Entities(item) = item;
                        super::entities::from_tl(&item.text, &item.entities)
                    })
                    .collect();
                Ok(Value::Text(texts))
            }
        }
    }
    .await;
    Reply {
        token,
        account,
        chat,
        result: result.map_err(|e| e.to_string()),
    }
}

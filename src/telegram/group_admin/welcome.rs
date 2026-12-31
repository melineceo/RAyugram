//! Welcome templates live in their own id space. Never fall through to the
//! history sender, even for a single attachment or a caption-only edit.
use super::{Client, PeerKind, PeerRef, Result, e, f, t};
use crate::{
    telegram::{attachments, entities},
    text::entities::TextWithEntities,
};

#[derive(Clone, Debug)]
pub enum Request {
    List,
    Send {
        text: TextWithEntities,
        file: Option<Box<File>>,
        random_id: i64,
    },
    Edit {
        id: i32,
        text: TextWithEntities,
    },
    Remove(i32),
    Clear,
}

#[derive(Clone, Debug)]
pub enum File {
    Local {
        item: attachments::Item,
        way: attachments::Way,
        sticker: bool,
        invert: bool,
    },
    Existing(e::InputMedia),
}

#[derive(Clone, Debug)]
pub enum Page {
    List {
        items: Vec<t::EphemeralMessage>,
        limit: usize,
    },
    Changed,
}

fn send(
    peer: PeerRef,
    text: TextWithEntities,
    media: Option<e::InputMedia>,
    invert: bool,
    random_id: i64,
) -> Result<f::ephemeral::SendMessage> {
    anyhow::ensure!(
        !text.text.trim().is_empty() || media.is_some(),
        "Пустое сообщение"
    );
    let entities = entities::to_tl(&text);
    Ok(f::ephemeral::SendMessage {
        invert_media: media.is_some() && invert && !text.text.is_empty(),
        welcome: true,
        anchor: false,
        noforwards: false,
        peer: Some(peer.into()),
        receiver_id: e::InputUser::Empty,
        query_id: None,
        message: text.text,
        entities,
        media,
        reply_markup: None,
        rich_message: None,
        random_id,
        reply_to: None,
    })
}
fn edit(peer: PeerRef, id: i32, text: TextWithEntities) -> Result<f::ephemeral::EditMessage> {
    anyhow::ensure!(id > 0, "Приветствие недоступно");
    let entities = entities::to_tl(&text);
    Ok(f::ephemeral::EditMessage {
        welcome: true,
        invert_media: false,
        peer: Some(peer.into()),
        receiver_id: e::InputUser::Empty,
        id,
        message: Some(text.text),
        entities,
        media: None,
        reply_markup: None,
        rich_message: None,
    })
}
fn ordered(raw: Vec<e::EphemeralMessage>) -> Vec<t::EphemeralMessage> {
    let mut items = std::collections::BTreeMap::new();
    for e::EphemeralMessage::Message(message) in raw {
        if message.id > 0 {
            items.insert(message.id, message);
        }
    }
    let mut items: Vec<_> = items.into_values().collect();
    items.sort_by_key(|m| (m.date, m.id));
    items
}
pub(super) async fn run(client: &Client, peer: PeerRef, request: Request) -> Result<Page> {
    anyhow::ensure!(
        matches!(peer.id.kind(), PeerKind::Chat | PeerKind::Channel),
        "Приветствие недоступно"
    );
    match request {
        Request::List => {
            let get = f::ephemeral::GetWelcomeMessages {
                peer: peer.into(),
                hash: 0,
            };
            let (raw, config) = tokio::join!(
                client.invoke(&get),
                crate::telegram::channel_settings::config_numbers(client)
            );
            let e::ephemeral::WelcomeMessages::Messages(raw) = raw? else {
                anyhow::bail!("Telegram не вернул приветствия")
            };
            let limit = config
                .get("ephemeral_welcome_messages_max")
                .copied()
                .unwrap_or(5)
                .max(0) as usize;
            return Ok(Page::List {
                items: ordered(raw.messages),
                limit,
            });
        }
        Request::Send {
            text,
            file,
            random_id,
        } => {
            let (media, invert) = match file.map(|f| *f) {
                None => (None, false),
                Some(File::Existing(media)) => (Some(media), false),
                Some(File::Local {
                    item,
                    way,
                    sticker,
                    invert,
                }) => {
                    let media =
                        attachments::stage(client, peer, &item, way, sticker, false, &|| true)
                            .await
                            .map_err(anyhow::Error::msg)?;
                    (Some(media), invert)
                }
            };
            client
                .invoke(&send(peer, text, media, invert, random_id)?)
                .await?;
        }
        Request::Edit { id, text } => match client.invoke(&edit(peer, id, text)?).await {
            Ok(_) => (),
            Err(e) if e.is("MESSAGE_NOT_MODIFIED") => (),
            Err(e) => return Err(e.into()),
        },
        Request::Remove(id) => {
            anyhow::ensure!(id > 0, "Приветствие недоступно");
            let ok = client
                .invoke(&f::ephemeral::DeleteWelcomeMessage {
                    peer: peer.into(),
                    id,
                })
                .await?;
            anyhow::ensure!(ok, "Не удалось удалить приветствие");
        }
        Request::Clear => {
            let ok = client
                .invoke(&f::ephemeral::DeleteAllWelcomeMessages { peer: peer.into() })
                .await?;
            anyhow::ensure!(ok, "Не удалось удалить приветствия");
        }
    }
    // Committed RPCs must not be offered for retry if the subsequent
    // refresh fails. The screen now requests List independently.
    Ok(Page::Changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text_files_and_edits_are_peer_scoped_templates() {
        let p: e::InputPeer = t::InputPeerChat { chat_id: 789 }.into();
        let peer = PeerRef::from(&p);
        let rich = crate::text::composer::parse_outgoing("**Привет**");
        let m = send(peer, rich.clone(), None, true, 71).unwrap();
        assert!(m.welcome && !m.invert_media && !m.anchor && !m.noforwards);
        assert_eq!(m.peer, Some(p.clone()));
        assert!(
            m.reply_to.is_none() && m.receiver_id == e::InputUser::Empty && m.query_id.is_none()
        );
        assert_eq!(m.random_id, 71);
        assert_eq!(m.entities.unwrap().len(), 1);
        let e = edit(peer, 37, rich.clone()).unwrap();
        assert!(e.welcome && e.receiver_id == e::InputUser::Empty && e.peer == Some(p.clone()));
        assert!(e.media.is_none() && e.id == 37);
        assert!(edit(peer, 0, rich.clone()).is_err());
        let m = send(peer, rich, Some(e::InputMedia::Empty), true, 72).unwrap();
        assert!(m.invert_media && m.media.is_some() && m.welcome && m.peer == Some(p));
        assert!(send(peer, Default::default(), None, false, 73).is_err());
    }
    #[test]
    fn bad_ids_are_rejected_and_multiple_versions_collapse() {
        let sample = |id, date, text: &str| {
            e::EphemeralMessage::Message(t::EphemeralMessage {
                out: false,
                welcome_template: true,
                invert_media: false,
                noforwards: false,
                id,
                from_id: t::PeerUser { user_id: 2 }.into(),
                peer_id: None,
                receiver_id: 0,
                top_msg_id: None,
                date,
                message: text.to_owned(),
                entities: None,
                media: None,
                reply_markup: None,
                reply_to: None,
                rich_message: None,
                chat_instance: None,
                anchor_msg_id: None,
            })
        };
        let result = ordered(vec![
            sample(1, 90, "before"),
            sample(-1, 2, "bad"),
            sample(4, 2, "first"),
            sample(1, 90, "after"),
        ]);
        assert_eq!(
            result
                .iter()
                .map(|m| m.message.as_str())
                .collect::<Vec<_>>(),
            ["first", "after"]
        );
    }
}

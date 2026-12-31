use grammers_client::{
    Client,
    message::{InputMessage, Message},
};
use grammers_mtsender::InvocationError;
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;

pub async fn set_channel_notify(
    client: &Client,
    peer: PeerRef,
    change: super::ChannelNotifyChange,
) -> Result<(), String> {
    let peer = tl::enums::InputNotifyPeer::Peer(tl::types::InputNotifyPeer { peer: peer.into() });
    let tl::enums::PeerNotifySettings::Settings(current) = client
        .invoke(&tl::functions::account::GetNotifySettings { peer: peer.clone() })
        .await
        .map_err(|e| super::rpc_error(&e))?;
    let mut settings = super::settings_notifications::input_settings(current);
    match change {
        super::ChannelNotifyChange::Reset => settings=super::settings_notifications::exceptions::reset(),
        super::ChannelNotifyChange::SilentPosts(value) => settings.silent = Some(value),
        super::ChannelNotifyChange::Muted(value) => {
            settings.mute_until = Some(if value { i32::MAX } else { 0 });
        }
        super::ChannelNotifyChange::MutedUntil(until) => settings.mute_until = Some(until),
        super::ChannelNotifyChange::Sound(tone) => settings.sound = Some(tone.into_raw()),
    }
    let applied = client
        .invoke(&tl::functions::account::UpdateNotifySettings {
            peer,
            settings: settings.into(),
        })
        .await
        .map_err(|e| super::rpc_error(&e))?;
    if applied {
        Ok(())
    } else {
        Err("Telegram не сохранил настройки уведомлений".into())
    }
}

pub async fn edit(
    client: &Client,
    peer: PeerRef,
    message_id: i32,
    text: String,
    entities: Option<Vec<tl::enums::MessageEntity>>,
    preview: Option<super::web_page::Selection>,
) -> Result<Option<Message>, InvocationError> {
    if let Some(choice) = preview {
        let (media, invert_media) = choice.media().map_or((None,false),|(media,above)|(Some(media),above));
        client.invoke(&tl::functions::messages::EditMessage {
            no_webpage:media.is_none(), invert_media, peer:peer.into(), id:message_id,
            message:Some(text),media,reply_markup:None,entities,
            schedule_date:None,schedule_repeat_period:None,quick_reply_shortcut_id:None,rich_message:None,
        }).await?;
        return get_by_id(client,peer,message_id).await;
    }
    let input = InputMessage::new()
        .text(text)
        .fmt_entities(entities.unwrap_or_default());
    client.edit_message(peer, message_id, input).await?;
    get_by_id(client, peer, message_id).await
}

pub async fn get_by_id(
    client: &Client,
    peer: PeerRef,
    message_id: i32,
) -> Result<Option<Message>, InvocationError> {
    Ok(client
        .get_messages_by_id(peer, &[message_id])
        .await?
        .pop()
        .flatten())
}


pub(crate) mod deletion;

pub async fn set_pinned(
    client: &Client,
    peer: PeerRef,
    message_id: i32,
    pinned: bool,
) -> Result<(), InvocationError> {
    client
        .invoke(&tl::functions::messages::UpdatePinnedMessage {
            silent: false,
            unpin: !pinned,
            pm_oneside: false,
            peer: peer.into(),
            id: message_id,
        })
        .await?;
    Ok(())
}

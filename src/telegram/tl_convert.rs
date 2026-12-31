use std::fmt;

use grammers_tl_types as tl;

use crate::compose::{
    attachments::MAX_ALBUM_ITEMS,
    model::{
        Draft, MessageContent, ReplyTarget, SendOptions, TextContent, ValidationError, WebPageDraft,
    },
};

#[derive(Clone, Debug)]
pub struct MessageInput {
    pub peer: tl::enums::InputPeer,
    pub content: MessageContent,
    pub options: SendOptions,
    pub reply_to: Option<ReplyTarget>,
}

#[derive(Clone, Debug)]
pub struct EditMessageInput {
    pub peer: tl::enums::InputPeer,
    pub message_id: i32,
    pub content: MessageContent,
    pub options: SendOptions,
    pub quick_reply_shortcut_id: Option<i32>,
}

#[derive(Clone, Debug)]
pub struct SaveDraftInput {
    pub peer: tl::enums::InputPeer,
    pub draft: Draft,
}

#[derive(Clone, Debug)]
pub struct AlbumItemInput {
    pub media: tl::enums::InputMedia,
    pub caption: TextContent,
    pub random_id: i64,
}

#[derive(Clone, Debug)]
pub struct MultiMediaInput {
    pub peer: tl::enums::InputPeer,
    pub items: Vec<AlbumItemInput>,
    pub options: SendOptions,
    pub reply_to: Option<ReplyTarget>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SendRequest {
    Message(tl::functions::messages::SendMessage),
    Media(tl::functions::messages::SendMedia),
}

#[derive(Debug)]
pub enum TlConvertError {
    Validation(ValidationError),
    UseSendMedia,
    MissingMedia,
    EmptyAlbum,
    AlbumTooLong { count: usize },
    PaidAlbumUnsupported,
    ScheduleRepeatAlbumUnsupported,
    SuggestedPostAlbumUnsupported,
    QuickReplyIdRequired,
    PaidMediaOverflow,
}

impl fmt::Display for TlConvertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Validation(error) => error.fmt(f),
            Self::UseSendMedia => f.write_str("This content must use messages.sendMedia"),
            Self::MissingMedia => f.write_str("messages.sendMedia requires input media"),
            Self::EmptyAlbum => f.write_str("An album needs at least two items"),
            Self::AlbumTooLong { count } => {
                write!(
                    f,
                    "Album has {count} items; the maximum is {MAX_ALBUM_ITEMS}"
                )
            }
            Self::PaidAlbumUnsupported => f.write_str("Paid albums need a separate send path"),
            Self::ScheduleRepeatAlbumUnsupported => {
                f.write_str("messages.sendMultiMedia has no schedule_repeat_period")
            }
            Self::SuggestedPostAlbumUnsupported => {
                f.write_str("messages.sendMultiMedia has no suggested_post")
            }
            Self::QuickReplyIdRequired => {
                f.write_str("Editing a quick reply requires its numeric shortcut ID")
            }
            Self::PaidMediaOverflow => f.write_str("Paid media price does not fit TL long"),
        }
    }
}

impl std::error::Error for TlConvertError {}

impl From<ValidationError> for TlConvertError {
    fn from(error: ValidationError) -> Self {
        Self::Validation(error)
    }
}

pub fn input_reply_to(reply: &ReplyTarget) -> Result<tl::enums::InputReplyTo, TlConvertError> {
    reply.validate()?;
    Ok(match reply {
        ReplyTarget::Message(reply) => {
            let (quote_text, quote_entities, quote_offset, quote_rich) = match &reply.quote {
                Some(quote) => {
                    let text = (!quote.text.text.is_empty()).then(|| quote.text.text.clone());
                    (
                        text.clone(),
                        non_empty(quote.text.entities.clone()),
                        text.map(|_| quote.offset),
                        quote.rich.clone(),
                    )
                }
                None => (None, None, None, None),
            };
            tl::types::InputReplyToMessage {
                reply_to_msg_id: reply.message_id.unwrap_or(0),
                top_msg_id: reply.topic_root_id,
                reply_to_peer_id: reply.reply_to_peer.clone(),
                quote_text,
                quote_entities,
                quote_offset,
                monoforum_peer_id: reply.monoforum_peer.clone(),
                todo_item_id: reply.todo_item_id,
                poll_option: reply
                    .poll_option
                    .clone()
                    .filter(|option| !option.is_empty()),
                quote_rich: quote_rich.and_then(non_empty),
            }
            .into()
        }
        ReplyTarget::Story { peer, story_id } => tl::types::InputReplyToStory {
            peer: peer.clone(),
            story_id: *story_id,
        }
        .into(),
        ReplyTarget::MonoForum { peer } => tl::types::InputReplyToMonoForum {
            monoforum_peer_id: peer.clone(),
        }
        .into(),
        ReplyTarget::EphemeralMessage { message_id } => {
            tl::types::InputReplyToEphemeralMessage { id: *message_id }.into()
        }
    })
}

pub fn web_page_media(page: &WebPageDraft) -> Option<tl::enums::InputMedia> {
    page.has_explicit_media().then(|| {
        tl::types::InputMediaWebPage {
            force_large_media: page.force_large_media,
            force_small_media: page.force_small_media,
            optional: !page.preview_changed,
            url: page.url.clone(),
        }
        .into()
    })
}

pub fn send(input: MessageInput, random_id: i64) -> Result<SendRequest, TlConvertError> {
    if input.content.media.is_some() || input.content.webpage.has_explicit_media() {
        send_media(input, random_id).map(SendRequest::Media)
    } else {
        send_message(input, random_id).map(SendRequest::Message)
    }
}

pub fn send_message(
    input: MessageInput,
    random_id: i64,
) -> Result<tl::functions::messages::SendMessage, TlConvertError> {
    input.content.validate()?;
    input.options.validate()?;
    if input.content.media.is_some() || input.content.webpage.has_explicit_media() {
        return Err(TlConvertError::UseSendMedia);
    }
    let reply_to = optional_reply(input.reply_to.as_ref())?;
    let options = input.options;
    let content = input.content;
    Ok(tl::functions::messages::SendMessage {
        no_webpage: content.webpage.removed,
        silent: options.silent,
        background: options.background,
        clear_draft: options.clear_draft,
        noforwards: options.noforwards,
        update_stickersets_order: options.update_stickersets_order,
        invert_media: options.invert_caption,
        allow_paid_floodskip: options.allow_paid_floodskip,
        peer: input.peer,
        reply_to,
        message: content.text.text,
        random_id,
        reply_markup: content.reply_markup,
        entities: non_empty(content.text.entities),
        schedule_date: options.scheduled,
        schedule_repeat_period: options.schedule_repeat_period,
        send_as: options.send_as,
        quick_reply_shortcut: options.quick_reply_shortcut,
        effect: options.effect_id,
        allow_paid_stars: options.allow_paid_stars,
        suggested_post: options.suggested_post,
        rich_message: content.rich_message,
    })
}

pub fn edit_message(
    input: EditMessageInput,
) -> Result<tl::functions::messages::EditMessage, TlConvertError> {
    if input.message_id <= 0 {
        return Err(ValidationError::InvalidEditId.into());
    }
    input.content.validate()?;
    input.options.validate()?;
    let quick_reply_shortcut_id = match (
        input.quick_reply_shortcut_id,
        input.options.quick_reply_shortcut.as_ref(),
    ) {
        (Some(id), _) => Some(id),
        (None, Some(tl::enums::InputQuickReplyShortcut::Id(shortcut))) => {
            Some(shortcut.shortcut_id)
        }
        (None, Some(tl::enums::InputQuickReplyShortcut::Shortcut(_))) => {
            return Err(TlConvertError::QuickReplyIdRequired);
        }
        (None, None) => None,
    };
    let options = input.options;
    let mut content = input.content;
    let media = take_media(&mut content, &options)?;
    Ok(tl::functions::messages::EditMessage {
        no_webpage: content.webpage.removed,
        invert_media: options.invert_caption,
        peer: input.peer,
        id: input.message_id,
        message: Some(content.text.text),
        media,
        reply_markup: content.reply_markup,
        entities: non_empty(content.text.entities),
        schedule_date: options.scheduled,
        schedule_repeat_period: options.schedule_repeat_period,
        quick_reply_shortcut_id,
        rich_message: content.rich_message,
    })
}

pub fn save_draft(
    input: SaveDraftInput,
) -> Result<tl::functions::messages::SaveDraft, TlConvertError> {
    input.draft.validate()?;
    let draft = input.draft;
    let reply_to = optional_reply(draft.reply.as_ref())?;
    Ok(tl::functions::messages::SaveDraft {
        no_webpage: draft.webpage.removed,
        invert_media: draft.webpage.invert,
        reply_to,
        peer: input.peer,
        message: draft.text.text,
        entities: non_empty(draft.text.entities),
        media: web_page_media(&draft.webpage),
        effect: draft.effect_id,
        suggested_post: draft.suggested_post,
        rich_message: draft.rich_message,
    })
}

pub fn send_media(
    input: MessageInput,
    random_id: i64,
) -> Result<tl::functions::messages::SendMedia, TlConvertError> {
    input.content.validate()?;
    input.options.validate()?;
    let reply_to = optional_reply(input.reply_to.as_ref())?;
    let options = input.options;
    let mut content = input.content;
    let media = take_media(&mut content, &options)?.ok_or(TlConvertError::MissingMedia)?;
    Ok(tl::functions::messages::SendMedia {
        silent: options.silent,
        background: options.background,
        clear_draft: options.clear_draft,
        noforwards: options.noforwards,
        update_stickersets_order: options.update_stickersets_order,
        invert_media: options.invert_caption,
        allow_paid_floodskip: options.allow_paid_floodskip,
        peer: input.peer,
        reply_to,
        media,
        message: content.text.text,
        random_id,
        reply_markup: content.reply_markup,
        entities: non_empty(content.text.entities),
        schedule_date: options.scheduled,
        schedule_repeat_period: options.schedule_repeat_period,
        send_as: options.send_as,
        quick_reply_shortcut: options.quick_reply_shortcut,
        effect: options.effect_id,
        allow_paid_stars: options.allow_paid_stars,
        suggested_post: options.suggested_post,
    })
}

pub fn send_multi_media(
    input: MultiMediaInput,
) -> Result<tl::functions::messages::SendMultiMedia, TlConvertError> {
    input.options.validate()?;
    if input.items.len() < 2 {
        return Err(TlConvertError::EmptyAlbum);
    }
    if input.items.len() > MAX_ALBUM_ITEMS {
        return Err(TlConvertError::AlbumTooLong {
            count: input.items.len(),
        });
    }
    if input.options.price != 0 {
        return Err(TlConvertError::PaidAlbumUnsupported);
    }
    if input.options.schedule_repeat_period.is_some() {
        return Err(TlConvertError::ScheduleRepeatAlbumUnsupported);
    }
    if input.options.suggested_post.is_some() {
        return Err(TlConvertError::SuggestedPostAlbumUnsupported);
    }
    let reply_to = optional_reply(input.reply_to.as_ref())?;
    let options = input.options;
    let mut multi_media = Vec::with_capacity(input.items.len());
    for item in input.items {
        item.caption.validate()?;
        let media = apply_media_defaults(item.media, &options)?;
        multi_media.push(
            tl::types::InputSingleMedia {
                media,
                random_id: item.random_id,
                message: item.caption.text,
                entities: non_empty(item.caption.entities),
            }
            .into(),
        );
    }
    Ok(tl::functions::messages::SendMultiMedia {
        silent: options.silent,
        background: options.background,
        clear_draft: options.clear_draft,
        noforwards: options.noforwards,
        update_stickersets_order: options.update_stickersets_order,
        invert_media: options.invert_caption,
        allow_paid_floodskip: options.allow_paid_floodskip,
        peer: input.peer,
        reply_to,
        multi_media,
        schedule_date: options.scheduled,
        send_as: options.send_as,
        quick_reply_shortcut: options.quick_reply_shortcut,
        effect: options.effect_id,
        allow_paid_stars: options.allow_paid_stars,
    })
}

fn optional_reply(
    reply: Option<&ReplyTarget>,
) -> Result<Option<tl::enums::InputReplyTo>, TlConvertError> {
    reply.map(input_reply_to).transpose()
}

fn take_media(
    content: &mut MessageContent,
    options: &SendOptions,
) -> Result<Option<tl::enums::InputMedia>, TlConvertError> {
    let media = match (content.media.take(), web_page_media(&content.webpage)) {
        (Some(media), None) => Some(media),
        (None, Some(media)) => Some(media),
        (None, None) => None,
        (Some(_), Some(_)) => return Err(ValidationError::MediaAndWebPage.into()),
    };
    media
        .map(|media| apply_media_defaults(media, options))
        .transpose()
}

fn apply_media_defaults(
    media: tl::enums::InputMedia,
    options: &SendOptions,
) -> Result<tl::enums::InputMedia, TlConvertError> {
    let mut media = media;
    match &mut media {
        tl::enums::InputMedia::UploadedPhoto(photo) => {
            photo.spoiler |= options.media_spoiler;
            set_ttl(&mut photo.ttl_seconds, options.ttl_seconds);
        }
        tl::enums::InputMedia::Photo(photo) => {
            photo.spoiler |= options.media_spoiler;
            set_ttl(&mut photo.ttl_seconds, options.ttl_seconds);
        }
        tl::enums::InputMedia::PhotoExternal(photo) => {
            photo.spoiler |= options.media_spoiler;
            set_ttl(&mut photo.ttl_seconds, options.ttl_seconds);
        }
        tl::enums::InputMedia::UploadedDocument(document) => {
            document.spoiler |= options.media_spoiler;
            set_ttl(&mut document.ttl_seconds, options.ttl_seconds);
        }
        tl::enums::InputMedia::Document(document) => {
            document.spoiler |= options.media_spoiler;
            set_ttl(&mut document.ttl_seconds, options.ttl_seconds);
        }
        tl::enums::InputMedia::DocumentExternal(document) => {
            document.spoiler |= options.media_spoiler;
            set_ttl(&mut document.ttl_seconds, options.ttl_seconds);
        }
        _ => {}
    }
    if options.price != 0 {
        let stars_amount =
            i64::try_from(options.price).map_err(|_| TlConvertError::PaidMediaOverflow)?;
        media = tl::types::InputMediaPaidMedia {
            stars_amount,
            extended_media: vec![media],
            payload: None,
        }
        .into();
    }
    Ok(media)
}

fn set_ttl(target: &mut Option<i32>, value: Option<i32>) {
    if value.is_some() {
        *target = value;
    }
}

fn non_empty<T>(values: Vec<T>) -> Option<Vec<T>> {
    (!values.is_empty()).then_some(values)
}

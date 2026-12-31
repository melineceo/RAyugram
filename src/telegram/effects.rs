//! Message effects used in SendMenu. Sticker effects carry their own TGS
//! video thumbnail ("f"), distinct from the sticker shown in the picker.
use super::{
    attachments::Target,
    media::{Thumbnail, download_thumbnail},
    stickers::{self, Item},
};
use crate::media::DecodedMedia;
use anyhow::{Context, Result, ensure};
use grammers_client::Client;
use grammers_tl_types::{enums as e, functions as f, types as t};
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};
use tokio::sync::{Semaphore, oneshot};

#[derive(Clone, Debug)]
pub(crate) struct Effect {
    pub id: i64,
    pub premium: bool,
    pub emoji: String,
    pub sticker: Item,
    pub around: Option<Item>,
    pub icon: Option<Item>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Selection {
    id: i64,
    target: Target,
    sticker: i64,
    premium: bool,
}

impl Effect {
    pub(crate) fn select(&self, target: Target, item: &Item) -> Selection {
        Selection {
            id: self.id,
            target,
            sticker: item.doc.id(),
            premium: self.premium,
        }
    }
}

impl Selection {
    pub(crate) fn permitted(self, premium: bool) -> bool {
        !self.premium || premium
    }

    // Ids for the effect, its artwork and the outgoing sticker are unrelated.
    pub(in crate::telegram) fn checked_id(
        self,
        target: Target,
        item: &Item,
    ) -> Result<i64, String> {
        if target == self.target
            && target.chat > 0
            && target.account > 0
            && target.direct.is_none()
            && target.author.is_none()
            && self.id != 0
            && self.sticker == item.doc.id()
        {
            Ok(self.id)
        } else {
            Err("Стикер или получатель изменился.".into())
        }
    }
}

pub(crate) enum Request {
    List(oneshot::Sender<Result<Vec<Effect>, String>>),
    Preview(Effect, oneshot::Sender<Result<DecodedMedia, String>>),
}

fn parse(data: t::messages::AvailableEffects) -> Vec<Effect> {
    let documents: HashMap<_, _> = data
        .documents
        .into_iter()
        .filter_map(Item::from_raw)
        .filter(|item| {
            matches!(
                item.doc.mime_type(),
                Some("application/x-tgsticker" | "video/webm" | "image/webp")
            )
        })
        .map(|item| (item.doc.id(), item))
        .collect();
    let mut seen = HashSet::new();
    data.effects
        .into_iter()
        .filter_map(|e::AvailableEffect::Effect(row)| {
            if row.id == 0 || row.emoticon.is_empty() {
                return None;
            }
            let sticker = documents.get(&row.effect_sticker_id)?.clone();
            let around = match row.effect_animation_id.filter(|&id| id != 0) {
                None => None,
                Some(id) => Some(documents.get(&id)?.clone()),
            };
            let icon = match row.static_icon_id.filter(|&id| id != 0) {
                None => None,
                Some(id) => Some(documents.get(&id)?.clone()),
            };
            if !seen.insert(row.id) {
                return None;
            }
            Some(Effect {
                id: row.id,
                emoji: row.emoticon,
                premium: row.premium_required,
                sticker,
                around,
                icon,
            })
        })
        .collect()
}

async fn catalog(client: &Client) -> Result<Vec<Effect>> {
    let e::messages::AvailableEffects::Effects(data) = client
        .invoke(&f::messages::GetAvailableEffects { hash: 0 })
        .await?
    else {
        anyhow::bail!("Список эффектов недоступен.")
    };
    Ok(parse(data))
}

fn animation_thumbnail(item: &Item) -> Option<Thumbnail> {
    let Some(e::Document::Document(document)) = &item.doc.raw.document else {
        return None;
    };
    document
        .video_thumbs
        .as_ref()?
        .iter()
        .find_map(|entry| match entry {
            e::VideoSize::Size(size) if size.r#type == "f" => Thumbnail::from_video(document, size),
            _ => None,
        })
}

async fn preview(client: &Client, effect: &Effect) -> Result<DecodedMedia> {
    const MAX: usize = 512 * 1024;
    static DECODER: Semaphore = Semaphore::const_new(1);
    let bytes = if let Some(animation) = &effect.around {
        ensure!(
            animation.doc.mime_type() == Some("application/x-tgsticker")
                && animation.doc.size().is_none_or(|n| n <= MAX),
            "Недоступный эффект."
        );
        super::download_with_limit(client, &animation.doc, MAX).await?
    } else {
        let thumb = animation_thumbnail(&effect.sticker).context("У стикера нет анимации.")?;
        download_thumbnail(client, &thumb, MAX as u64).await?
    };
    // Keep the permit inside the worker even if the selector is closed mid-render.
    let permit = DECODER.acquire().await?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        stickers::render_tgs(&bytes, 224, |_| Ok(None), None, true)
    })
    .await?
}

async fn answer<T>(
    mut reply: oneshot::Sender<Result<T, String>>,
    work: impl Future<Output = Result<T>>,
) -> bool {
    tokio::select! {
        biased;
        _=reply.closed()=>false,
        result=tokio::time::timeout(Duration::from_secs(15),work)=>{
            let value=result.context("Нет ответа от Telegram.").and_then(|r|r).map_err(|e|e.to_string());
            reply.send(value).is_ok()
        }
    }
}

pub(super) async fn run(client: &Client, req: Request) -> bool {
    match req {
        Request::List(reply) => answer(reply, catalog(client)).await,
        Request::Preview(effect, reply) => answer(reply, preview(client, &effect)).await,
    }
}

#[cfg(test)]
mod tests;

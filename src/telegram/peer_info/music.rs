//! Data::SavedMusic. Profile music is indexed by document, not by a
//! message from the current chat. Ordering uses the preceding document
//! in the *new* order. None moves the document to the top.
use super::{Client, Page, PeerRef, e, f, t};
use anyhow::{Context, Result, ensure};
use grammers_session::types::{PeerId, PeerKind};
use std::collections::HashSet;
pub(crate) const PAGE: i32 = 50;
pub(crate) const WINDOW: i32 = 32;
pub enum Query {
    Ids,
    List(i32),
    Change(Edit),
}
#[derive(Clone, Debug)]
pub enum Edit {
    Add(t::InputDocument),
    Remove(t::InputDocument),
    Move(t::InputDocument, Option<t::InputDocument>),
}
#[derive(Clone, Debug, Default)]
pub struct Slice {
    pub tracks: Vec<e::Document>,
    pub next: Option<i32>,
    pub saved: Option<HashSet<i64>>,
}
pub fn playable(track: &e::Document) -> bool {
    matches!(track, e::Document::Document(d) if d.id != 0 && !d.file_reference.is_empty())
        && metadata(track).is_some()
}
pub fn input(track: &e::Document) -> Option<t::InputDocument> {
    let e::Document::Document(data) = track else {
        return None;
    };
    if !playable(track) {
        return None;
    }
    Some(t::InputDocument {
        id: data.id,
        access_hash: data.access_hash,
        file_reference: data.file_reference.clone(),
    })
}
pub fn attachment(d: &e::Document) -> Option<Box<grammers_client::media::Media>> {
    input(d)?;
    Some(Box::new(grammers_client::media::Media::Document(
        crate::telegram::media::from_raw_document(d.clone()),
    )))
}
pub fn metadata(d: &e::Document) -> Option<&t::DocumentAttributeAudio> {
    let e::Document::Document(d) = d else {
        return None;
    };
    // Preserve the document type established by Telegram's video or
    // voice attributes, even when it also carries track metadata.
    if d.attributes.iter().any(|attr| match attr {
        e::DocumentAttribute::Video(_) | e::DocumentAttribute::Animated => true,
        e::DocumentAttribute::Audio(v) => v.voice,
        _ => false,
    }) {
        return None;
    }
    d.attributes.iter().find_map(|a| match a {
        e::DocumentAttribute::Audio(info) => Some(info),
        _ => None,
    })
}
// Ui::Text::FormatSongName is also used for the two profile lines.
pub fn composed_name(d: &e::Document) -> Option<(&str, &str)> {
    let e::Document::Document(raw) = d else {
        return None;
    };
    let a = metadata(d)?;
    let mut title = a.title.as_deref().unwrap_or_default().trim();
    let performer = a.performer.as_deref().unwrap_or_default().trim();
    if title.is_empty() && performer.is_empty() {
        title = raw
            .attributes
            .iter()
            .find_map(|a| match a {
                e::DocumentAttribute::Filename(n) if !n.file_name.is_empty() => {
                    Some(n.file_name.as_str())
                }
                _ => None,
            })
            .unwrap_or_default();
    }
    Some((
        if title.is_empty() {
            "Unknown Track"
        } else {
            title
        },
        performer,
    ))
}
pub fn title(d: &e::Document) -> String {
    match composed_name(d) {
        None => String::new(),
        Some((title, "")) => title.to_owned(),
        Some((title, performer)) => format!("{performer} – {title}"),
    }
}

async fn ids(client: &Client) -> Result<HashSet<i64>> {
    let r = client
        .invoke(&f::account::GetSavedMusicIds { hash: 0 })
        .await?;
    let e::account::SavedMusicIds::Ids(s) = r else {
        anyhow::bail!("Не удалось обновить плейлист")
    };
    Ok(s.ids.into_iter().collect())
}
impl Edit {
    pub fn id(&self) -> i64 {
        match self {
            Self::Add(d) | Self::Remove(d) | Self::Move(d, _) => d.id,
        }
    }
    fn build(&self, owner: bool, saved: &HashSet<i64>) -> Result<f::account::SaveMusic> {
        let validates = |d: &t::InputDocument| d.id != 0 && !d.file_reference.is_empty();
        let (doc, after_id) = match self {
            Self::Add(doc) => {
                ensure!(!saved.contains(&doc.id), "Музыка уже есть в профиле");
                (doc, None)
            }
            Self::Remove(doc) => {
                ensure!(owner && saved.contains(&doc.id), "Трек недоступен");
                (doc, None)
            }
            Self::Move(doc, after) => {
                ensure!(
                    owner
                        && saved.contains(&doc.id)
                        && after.as_ref().is_none_or(|a| validates(a)
                            && a.id != doc.id
                            && saved.contains(&a.id)),
                    "Плейлист изменился"
                );
                (doc, after.clone().map(Into::into))
            }
        };
        ensure!(validates(doc), "Трек недоступен");
        Ok(f::account::SaveMusic {
            unsave: matches!(self, Self::Remove(_)),
            id: doc.clone().into(),
            after_id,
        })
    }
}
fn next(offset: i32, rows: usize, count: i32) -> Option<i32> {
    let n = offset.checked_add(i32::try_from(rows).ok()?)?;
    (rows > 0 && n < count).then_some(n)
}
pub(super) async fn load(client: &Client, peer: PeerRef, q: Query) -> Result<Page> {
    let mine = peer.id == PeerId::self_user();
    ensure!(
        mine || peer.id.kind() == PeerKind::User,
        "Плейлист доступен только в профиле пользователя"
    );
    match q {
        Query::Ids => {
            ensure!(mine, "Плейлист недоступен");
            Ok(Page::Playlist(Box::new(Slice {
                saved: Some(ids(client).await?),
                ..Default::default()
            })))
        }
        Query::List(offset) => {
            ensure!(offset >= 0, "Недопустимая позиция в плейлисте");
            let req = f::users::GetSavedMusic {
                id: peer.into(),
                offset,
                limit: PAGE,
                hash: 0,
            };
            let (response, saved) = tokio::join!(client.invoke(&req), async {
                if offset == 0 && !mine {
                    ids(client).await.ok()
                } else {
                    None
                }
            });
            let e::users::SavedMusic::Music(page) = response? else {
                anyhow::bail!("Не удалось обновить плейлист")
            };
            let next = next(offset, page.documents.len(), page.count);
            let tracks = page
                .documents
                .into_iter()
                .filter(|d| metadata(d).is_some())
                .collect();
            Ok(Page::Playlist(Box::new(Slice {
                tracks,
                next,
                saved,
            })))
        }
        Query::Change(edit) => {
            let saved = ids(client)
                .await
                .context("Не удалось проверить сохранённую музыку")?;
            let command = edit.build(mine, &saved)?;
            let ok = client.invoke(&command).await?;
            ensure!(ok, "Не удалось обновить плейлист");
            Ok(Page::MusicChanged(edit.id()))
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn doc(id: i64) -> t::InputDocument {
        t::InputDocument {
            id,
            access_hash: 3,
            file_reference: vec![1],
        }
    }
    #[test]
    fn offsets_follow_the_raw_page_and_stop_at_empty_and_last_pages() {
        assert_eq!(next(0, 50, 110), Some(50));
        assert_eq!(next(100, 10, 110), None);
        assert_eq!(next(0, 0, 300), None);
        assert_eq!(next(i32::MAX, 1, i32::MAX), None);
    }
    #[test]
    fn edits_require_current_owner_and_never_reorder_by_index() {
        let saved = HashSet::from([7, 9]);
        assert!(Edit::Add(doc(8)).build(false, &saved).is_ok());
        assert!(Edit::Remove(doc(7)).build(false, &saved).is_err());
        assert!(Edit::Add(doc(7)).build(false, &saved).is_err());
        assert!(Edit::Remove(doc(7)).build(true, &saved).unwrap().unsave);
        let mv = Edit::Move(doc(9), Some(doc(7)));
        assert!(mv.build(false, &saved).is_err());
        assert_eq!(
            mv.build(true, &saved).unwrap().after_id,
            Some(doc(7).into())
        );
        assert_eq!(
            Edit::Move(doc(9), None)
                .build(true, &saved)
                .unwrap()
                .after_id,
            None
        );
        for id in [0, 9, 11] {
            assert!(
                Edit::Move(doc(9), Some(doc(id)))
                    .build(true, &saved)
                    .is_err()
            );
        }
    }
}

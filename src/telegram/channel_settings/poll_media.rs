//! Media common to the three fields of CreatePollBox. Retain the selected
//! handle while editing. Only stage local bytes after the user submits.
use super::*;
use crate::{
    media::presentation::geo::GeoPoint,
    telegram::{
        attachments::{self, Item, Kind, Way},
        stickers,
    },
};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(crate) enum PollAttachment {
    Local { item: Arc<Item>, as_file: bool },
    Sticker(Arc<stickers::Item>),
    Point(GeoPoint),
    Link(String),
}

impl PollAttachment {
    pub(crate) fn local(item: Item, as_file: bool) -> Result<Self, String> {
        if !as_file && !matches!(item.kind, Kind::Photo | Kind::Video) {
            return Err("Выберите фото или видео.".into());
        }
        Ok(Self::Local {
            item: Arc::new(item),
            as_file,
        })
    }

    fn reference(&self) -> Option<e::InputMedia> {
        Some(match self {
            Self::Sticker(item) => item.doc.to_raw_input_media().into(),
            Self::Point(point) => t::InputMediaGeoPoint {
                geo_point: t::InputGeoPoint {
                    lat: point.latitude(),
                    long: point.longitude(),
                    accuracy_radius: None,
                }
                .into(),
            }
            .into(),
            Self::Link(url) => t::InputMediaWebPage {
                url: url.clone(),
                optional: true,
                force_small_media: false,
                force_large_media: false,
            }
            .into(),
            Self::Local { .. } => return None,
        })
    }

    pub(super) async fn input(&self, client: &Client, peer: PeerRef) -> Result<e::InputMedia> {
        if let Self::Local { item, as_file } = self {
            let way = Way {
                group: false,
                photos: !*as_file,
                large: false,
            };
            attachments::stage(client, peer, item, way, false, true, &|| true)
                .await
                .map_err(anyhow::Error::msg)
        } else {
            self.reference()
                .context("Не удалось добавить вложение в опрос.")
        }
    }
}

impl PollDraft {
    pub(crate) fn get_media(&self, target: FormField) -> Option<&PollAttachment> {
        match target {
            FormField::Title => None,
            FormField::Description => self.attachment.as_ref(),
            FormField::Solution => self.solution_attachment.as_ref(),
            FormField::Item(i) => self.answer_media.get(&i),
        }
    }

    pub(crate) fn set_media(&mut self, target: FormField, media: Option<PollAttachment>) {
        match target {
            FormField::Title => {}
            FormField::Description => self.attachment = media,
            FormField::Solution => self.solution_attachment = media,
            FormField::Item(i) if i < self.answers.len() => {
                if let Some(item) = media {
                    self.answer_media.insert(i, item);
                } else {
                    self.answer_media.remove(&i);
                }
            }
            FormField::Item(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn links_and_coordinates_are_references_not_file_uploads() {
        let url = "https://example.org/foo?q=2";
        let Some(e::InputMedia::WebPage(page)) = PollAttachment::Link(url.into()).reference()
        else {
            panic!()
        };
        assert!(page.optional && !page.force_small_media && !page.force_large_media);
        assert_eq!(page.url, url);
        let point = GeoPoint::new(11.25, -39.5, 0).unwrap();
        let Some(e::InputMedia::GeoPoint(media)) = PollAttachment::Point(point).reference() else {
            panic!()
        };
        let e::InputGeoPoint::Point(location) = media.geo_point else {
            panic!()
        };
        assert_eq!(
            (location.lat, location.long, location.accuracy_radius),
            (11.25, -39.5, None)
        );
    }

    #[test]
    fn media_without_answer_text_is_a_draft_and_must_not_count_as_a_choice() {
        let mut draft = PollDraft {
            question: "?".into(),
            answers: vec!["A".into(), "B".into(), " ".into()],
            ..Default::default()
        };
        draft.set_media(
            FormField::Item(2),
            Some(PollAttachment::Link("example.org".into())),
        );
        draft.set_media(
            FormField::Item(9),
            Some(PollAttachment::Link("gone".into())),
        );
        assert!(!draft.answer_used(2));
        assert_eq!(draft.answer_media.len(), 1);
        let e::Poll::Poll(poll) = draft.media().poll;
        assert_eq!(poll.answers.len(), 2);
        draft.answers[2] = "C".into();
        assert!(draft.answer_used(2));
        draft.set_media(FormField::Item(2), None);
        assert!(draft.answer_media.is_empty());
    }
}

//! The peer overview uses the statistics DC. Titles, dates and media are
//! requested separately on the home DC, by id, never by row position.
use super::*;
use crate::telegram::{self, settings_security::labels::tr};
use grammers_client::media::Media;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default)]
pub struct ValuePair {
    pub current: f64,
    pub previous: f64,
}

impl From<e::StatsAbsValueAndPrev> for ValuePair {
    fn from(e::StatsAbsValueAndPrev::Prev(v): e::StatsAbsValueAndPrev) -> Self {
        Self {
            current: v.current,
            previous: v.previous,
        }
    }
}

fn unmuted(part: f64, total: f64) -> f64 {
    if total > 0. && part.is_finite() {
        (100. * part / total).clamp(0., 100.)
    } else {
        0.
    }
}

// Keep the source only when it is eligible for a preview. In particular an
// obscured thumbnail cannot accidentally become a full image in the cache.
#[derive(Debug)]
pub enum Thumbnail {
    Normal { id: i64, media: Box<Media> },
    Spoiler(Option<Arc<image::RgbaImage>>),
}

pub(super) fn thumbnail(media: Media) -> Option<Arc<Thumbnail>> {
    match &media {
        Media::Photo(_) => {}
        Media::Document(d) if !d.thumbs().is_empty() => {}
        Media::Sticker(s) if !s.document.thumbs().is_empty() => {}
        _ => return None,
    }
    let meta = crate::media::presentation::present(&media)?;
    if meta.ttl_seconds.is_some()
        || meta.width.saturating_mul(10) < meta.height
        || meta.height.saturating_mul(10) < meta.width
    {
        return None;
    }
    Some(Arc::new(if meta.spoiler {
        Thumbnail::Spoiler(telegram::preview::blurred_thumbnail(&media, false))
    } else {
        Thumbnail::Normal {
            id: meta.id,
            media: Box::new(media),
        }
    }))
}

pub(crate) fn safe_title(m: &crate::model::Message) -> String {
    if let Some(g) = &m.giveaway {
        return g.title();
    }
    if !m.formatted.text.is_empty() {
        return telegram::preview::quote(&m.formatted.text, &m.formatted.entities).0;
    }
    m.text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Clone, Debug)]
pub struct Recent {
    pub thumbnail: Option<Arc<Thumbnail>>,
    pub id: i32,
    pub story: bool,
    pub date: i64,
    pub title: String,
    pub trophy: bool,
    pub views: i32,
    pub shares: i32,
    pub reactions: i32,
}

#[derive(Clone, Debug)]
pub struct Member {
    pub user: i64,
    pub name: String,
    pub counts: [i32; 3],
}

#[derive(Clone, Debug, Default)]
pub struct Overview {
    pub broadcast: bool,
    pub period: (i32, i32),
    pub values: Vec<ValuePair>,
    pub charts: Vec<(Kind, Arc<Chart>)>,
    pub recent: Vec<Recent>,
    pub tops: [Vec<Member>; 3],
}

fn period(e::StatsDateRangeDays::Days(p): e::StatsDateRangeDays) -> (i32, i32) {
    (p.min_date, p.max_date)
}

impl Source<'_> {
    async fn charts(&self, raw: Vec<(Kind, e::StatsGraph)>) -> Vec<(Kind, Arc<Chart>)> {
        let mut out = Vec::new();
        // Empty graphs are normal, in particular for a channel without stories.
        for (kind, graph) in raw {
            if let Ok(data) = self.graph(graph).await {
                out.push((kind, data));
            }
        }
        out
    }

    async fn recent(
        &self,
        peer: PeerRef,
        raw: Vec<e::PostInteractionCounters>,
    ) -> Result<Vec<Recent>> {
        let mut messages = vec![];
        let mut stories = vec![];
        for entry in &raw {
            match entry {
                e::PostInteractionCounters::Message(m) => messages.push(m.msg_id),
                e::PostInteractionCounters::Story(s) => stories.push(s.story_id),
            }
        }
        let mut previews = HashMap::new();
        for chunk in messages.chunks(100) {
            for msg in self
                .client
                .get_messages_by_id(peer, chunk)
                .await?
                .into_iter()
                .flatten()
            {
                let e::Message::Message(m) = msg.raw else {
                    continue;
                };
                let giveaway = m
                    .media
                    .as_ref()
                    .and_then(telegram::giveaway::Giveaway::parse);
                let mut title = giveaway
                    .as_ref()
                    .map(|g| g.title())
                    .unwrap_or_else(|| telegram::preview::line(&m).0);
                let media = m.media.and_then(Media::from_raw);
                if let Some(attachment) = &media
                    && (title.is_empty()
                        || telegram::expiring_attachment_label(attachment).is_some())
                {
                    title = telegram::dialog_attachment(attachment).0;
                }
                previews.insert(
                    (false, m.id),
                    (
                        i64::from(m.date),
                        title,
                        giveaway.is_some(),
                        media.and_then(thumbnail),
                    ),
                );
            }
        }
        for chunk in stories.chunks(100) {
            let e::stories::Stories::Stories(data) = self
                .client
                .invoke(&f::stories::GetStoriesById {
                    peer: peer.into(),
                    id: chunk.to_vec(),
                })
                .await?;
            for item in data.stories {
                if let e::StoryItem::Item(s) = item {
                    let title = tr("lng_in_dlg_story", "История").to_owned();
                    previews.insert(
                        (true, s.id),
                        (
                            i64::from(s.date),
                            title,
                            false,
                            Media::from_raw(s.media).and_then(thumbnail),
                        ),
                    );
                }
            }
        }
        Ok(raw
            .into_iter()
            .filter_map(|r| {
                let (story, id, views, shares, reactions) = match r {
                    e::PostInteractionCounters::Message(m) => {
                        (false, m.msg_id, m.views, m.forwards, m.reactions)
                    }
                    e::PostInteractionCounters::Story(s) => {
                        (true, s.story_id, s.views, s.forwards, s.reactions)
                    }
                };
                let (date, title, trophy, thumbnail) = previews.remove(&(story, id))?;
                Some(Recent {
                    id,
                    thumbnail,
                    story,
                    date,
                    title: title.split_whitespace().collect::<Vec<_>>().join(" "),
                    trophy,
                    views,
                    shares,
                    reactions,
                })
            })
            .collect())
    }

    pub(super) async fn overview(
        &self,
        peer: PeerRef,
        broadcast: bool,
    ) -> Result<(Overview, Vec<Peer>)> {
        if broadcast {
            let e::stats::BroadcastStats::Stats(g) = self
                .invoke(&f::stats::GetBroadcastStats {
                    channel: peer.into(),
                    dark: false,
                })
                .await?;
            let e::StatsPercentValue::Value(n) = g.enabled_notifications;
            let values = vec![
                g.followers.into(),
                ValuePair {
                    current: unmuted(n.part, n.total),
                    previous: 0.,
                },
                g.views_per_post.into(),
                g.views_per_story.into(),
                g.shares_per_post.into(),
                g.shares_per_story.into(),
                g.reactions_per_post.into(),
                g.reactions_per_story.into(),
            ];
            let raw = vec![
                (Kind::Growth, g.growth_graph),
                (Kind::Followers, g.followers_graph),
                (Kind::Mutes, g.mute_graph),
                (Kind::Hours, g.top_hours_graph),
                (Kind::Sources, g.views_by_source_graph),
                (Kind::JoinSources, g.new_followers_by_source_graph),
                (Kind::Languages, g.languages_graph),
                (Kind::Activity, g.interactions_graph),
                (Kind::InstantView, g.iv_interactions_graph),
                (Kind::Reactions, g.reactions_by_emotion_graph),
                (Kind::StoryActivity, g.story_interactions_graph),
                (Kind::StoryReactions, g.story_reactions_by_emotion_graph),
            ];
            let (charts, recent) = tokio::join!(
                self.charts(raw),
                self.recent(peer, g.recent_posts_interactions)
            );
            return Ok((
                Overview {
                    broadcast,
                    period: period(g.period),
                    values,
                    charts,
                    recent: recent?,
                    ..Default::default()
                },
                vec![],
            ));
        }
        let e::stats::MegagroupStats::Stats(g) = self
            .invoke(&f::stats::GetMegagroupStats {
                channel: peer.into(),
                dark: false,
            })
            .await?;
        let values = vec![
            g.members.into(),
            g.messages.into(),
            g.viewers.into(),
            g.posters.into(),
        ];
        let charts = self
            .charts(vec![
                (Kind::Growth, g.growth_graph),
                (Kind::GroupMembers, g.members_graph),
                (Kind::GroupSources, g.new_members_by_source_graph),
                (Kind::GroupLanguages, g.languages_graph),
                (Kind::GroupContent, g.messages_graph),
                (Kind::GroupActions, g.actions_graph),
                (Kind::GroupHours, g.top_hours_graph),
                (Kind::GroupWeek, g.weekdays_graph),
            ])
            .await;
        let peers = peer_list(self.client, g.users, vec![]);
        let member = |user, counts| Member {
            user,
            name: name(&peers, user),
            counts,
        };
        let tops = [
            g.top_posters
                .into_iter()
                .map(|e::StatsGroupTopPoster::Poster(p)| {
                    member(p.user_id, [p.messages, p.avg_chars, 0])
                })
                .collect(),
            g.top_admins
                .into_iter()
                .map(|e::StatsGroupTopAdmin::Admin(p)| {
                    member(p.user_id, [p.deleted, p.kicked, p.banned])
                })
                .collect(),
            g.top_inviters
                .into_iter()
                .map(|e::StatsGroupTopInviter::Inviter(p)| member(p.user_id, [p.invitations, 0, 0]))
                .collect(),
        ];
        Ok((
            Overview {
                broadcast,
                period: period(g.period),
                values,
                charts,
                tops,
                ..Default::default()
            },
            peers,
        ))
    }

    pub(super) async fn story(&self, peer: PeerRef, id: i32) -> Result<(Post, Vec<Peer>)> {
        let e::stories::Stories::Stories(data) = self
            .client
            .invoke(&f::stories::GetStoriesById {
                peer: peer.into(),
                id: vec![id],
            })
            .await?;
        let story = data
            .stories
            .into_iter()
            .find_map(|s| match s {
                e::StoryItem::Item(s) if s.id == id => Some(s),
                _ => None,
            })
            .ok_or_else(|| anyhow::anyhow!("История удалена или больше недоступна"))?;
        let (views, forwards, reactions) = story
            .views
            .map(|e::StoryViews::Views(v)| {
                (
                    v.views_count,
                    v.forwards_count.unwrap_or(0),
                    v.reactions_count.unwrap_or(0),
                )
            })
            .unwrap_or((-1, -1, -1));
        let e::stats::StoryStats::Stats(g) = self
            .invoke(&f::stats::GetStoryStats {
                peer: peer.into(),
                id,
                dark: false,
            })
            .await?;
        let charts = self
            .charts(vec![
                (Kind::Activity, g.views_graph),
                (Kind::Reactions, g.reactions_by_emotion_graph),
            ])
            .await;
        let (public, peers) = self
            .shares(peer, id, true, String::new())
            .await
            .unwrap_or_else(|_| {
                (
                    Shares {
                        total: -1,
                        ..Default::default()
                    },
                    vec![],
                )
            });
        Ok((
            Post {
                thumbnail: Media::from_raw(story.media).and_then(thumbnail),
                views,
                forwards,
                reactions,
                public,
                charts,
            },
            peers,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn attachments_keep_spoilers_private_and_skip_ttl_and_extreme_aspects() {
        use grammers_tl_types::types as t;
        let photo = |spoiler, ttl_seconds, w| {
            let media = Media::from_raw(
                t::MessageMediaPhoto {
                    spoiler,
                    ttl_seconds,
                    live_photo: false,
                    video: None,
                    photo: Some(
                        t::Photo {
                            id: 77,
                            dc_id: 2,
                            has_stickers: false,
                            access_hash: 0,
                            file_reference: vec![],
                            date: 1,
                            sizes: vec![
                                t::PhotoSize {
                                    r#type: "s".into(),
                                    w,
                                    h: 10,
                                    size: 64,
                                }
                                .into(),
                            ],
                            video_sizes: None,
                        }
                        .into(),
                    ),
                }
                .into(),
            )
            .unwrap();
            thumbnail(media)
        };
        assert!(matches!(
            photo(false, None, 100).as_deref(),
            Some(Thumbnail::Normal { id: 77, .. })
        ));
        assert!(photo(false, None, 101).is_none());
        assert!(photo(false, Some(8), 40).is_none());
        assert!(matches!(
            photo(true, None, 40).as_deref(),
            Some(Thumbnail::Spoiler(None))
        ));
    }

    #[test]
    fn text_preview_cannot_leak_the_underlying_spoiler() {
        use crate::text::{
            entities::{Entity, EntityKind},
            offsets::Utf16Range,
        };
        let mut m = crate::model::Message::default();
        m.text = "До 🔥 после".into();
        m.formatted.text = m.text.clone();
        m.formatted
            .entities
            .push(Entity::new(EntityKind::Spoiler, Utf16Range::new(3, 2)));
        let text = safe_title(&m);
        assert!(!text.contains("🔥"));
        assert!(text.starts_with("До ") && text.ends_with(" после"));
    }

    #[test]
    fn notifications_are_percentages_and_empty_audiences_have_a_finite_zero() {
        assert_eq!((unmuted(37., 58.) * 100.).round(), 6379.);
        assert_eq!(unmuted(37., 0.), 0.);
        assert_eq!(unmuted(-1., 100.), 0.);
        assert_eq!(unmuted(101., 100.), 100.);
    }
}

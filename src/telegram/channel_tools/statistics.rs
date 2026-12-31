//! Channel, supergroup, post and story statistics. Graph requests use the channel's
//! statistics DC, whereas the message counters come from the home DC.
use super::super::peer_id;
use super::{Client, Loaded, Page, Peer, PeerKind, PeerRef, Result, e, f, name, peer_list};
use anyhow::ensure;
use serde_json::Value;
use std::sync::Arc;

pub mod overview;

#[derive(Clone, Debug)]
pub enum Request {
    Overview {
        broadcast: bool,
    },
    Post(i32),
    Story(i32),
    Next {
        id: i32,
        story: bool,
        offset: String,
    },
    Zoom {
        token: String,
        x: i64,
    },
}

#[derive(Clone, Debug)]
pub struct Query {
    pub dc: Option<i32>,
    pub request: Request,
}

#[derive(Clone, Debug)]
pub enum Reply {
    Overview(Box<overview::Overview>),
    Post(Box<Post>),
    Next(Shares),
    Zoom(Arc<Chart>),
}

#[derive(Clone, Debug, Default)]
pub struct Post {
    pub thumbnail: Option<Arc<overview::Thumbnail>>,
    pub views: i32,
    pub reactions: i32,
    pub forwards: i32,
    pub public: Shares,
    pub charts: Vec<(Kind, Arc<Chart>)>,
}

impl Post {
    pub fn private(&self) -> i32 {
        if self.public.total < 0 || self.forwards < self.public.total {
            return -1;
        }
        self.forwards - self.public.total
    }
}

#[derive(Clone, Debug, Default)]
pub struct Shares {
    pub total: i32,
    pub rows: Vec<Share>,
    pub next: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Share {
    pub peer: i64,
    pub id: i32,
    pub story: bool,
    pub title: String,
    pub views: i32,
    pub members: i32,
    pub group: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Growth,
    Followers,
    Mutes,
    Hours,
    Sources,
    JoinSources,
    Languages,
    InstantView,
    StoryActivity,
    StoryReactions,
    GroupMembers,
    GroupSources,
    GroupLanguages,
    GroupContent,
    GroupActions,
    GroupHours,
    GroupWeek,
    Activity,
    Reactions,
    Votes,
}

#[derive(Clone, Debug)]
pub struct Chart {
    pub x: Vec<i64>,
    pub lines: Vec<Line>,
    pub default_zoom: (usize, usize),
    pub hide_footer: bool,
    pub zoom: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub label: String,
    pub color: Option<String>,
    pub y: Vec<i64>,
    pub hidden: bool,
}

impl Chart {
    pub fn step(&self) -> i64 {
        self.x
            .get(1)
            .map_or(86_400_000, |x| x.saturating_sub(self.x[0]).max(1))
    }
    pub fn parse(json: &str, zoom: Option<String>) -> Option<Self> {
        let data: Value = serde_json::from_str(json).ok()?;
        let mut x = None;
        let mut lines = Vec::new();
        for c in data.get("columns")?.as_array()? {
            let (key, entries) = c.as_array()?.split_first()?;
            let id = key.as_str()?;
            let values = entries
                .iter()
                .map(|value| {
                    value
                        .as_i64()
                        .or_else(|| value.as_f64().map(|x| x.round() as i64))
                })
                .collect::<Option<Vec<_>>>()?;
            if id == "x" || data["types"][id] == "x" {
                if x.replace(values).is_some() {
                    return None;
                }
            } else {
                lines.push(Line {
                    label: data["names"][id].as_str().unwrap_or(id).replace('-', "—"),
                    color: data["colors"][id].as_str().map(String::from),
                    y: values,
                    hidden: data["hidden"]
                        .as_array()
                        .is_some_and(|items| items.iter().any(|v| v == id)),
                });
            }
        }
        let x = x?;
        if x.is_empty()
            || !x.windows(2).all(|p| p[0] < p[1])
            || lines.is_empty()
            || lines.iter().any(|line| line.y.len() != x.len())
        {
            return None;
        }
        if lines.iter().all(|l| l.hidden) {
            lines[0].hidden = false;
        }
        let sub = &data["subchart"];
        let range = sub["defaultZoom"].as_array();
        let idx = |v: &Value| x.binary_search(&v.as_i64()?).ok();
        let a = range.and_then(|r| r.first()).and_then(idx).unwrap_or(0);
        let b = range
            .and_then(|r| r.last())
            .and_then(idx)
            .unwrap_or(x.len() - 1);
        Some(Self {
            x,
            lines,
            default_zoom: (a.min(b), a.max(b)),
            hide_footer: sub["show"] == false,
            zoom: zoom.filter(|v| !v.is_empty()),
        })
    }
}

struct Source<'a> {
    client: &'a Client,
    dc: Option<i32>,
}

impl Source<'_> {
    async fn invoke<R: grammers_tl_types::RemoteCall>(&self, rpc: &R) -> Result<R::Return> {
        match self.dc.filter(|id| *id > 0) {
            Some(dc) => Ok(self.client.invoke_in_dc(dc, rpc).await?),
            None => Ok(self.client.invoke(rpc).await?),
        }
    }
    async fn graph(&self, raw: e::StatsGraph) -> Result<Arc<Chart>> {
        let raw = match raw {
            e::StatsGraph::Async(g) => {
                self.invoke(&f::stats::LoadAsyncGraph {
                    token: g.token,
                    x: None,
                })
                .await?
            }
            g => g,
        };
        match raw {
            e::StatsGraph::Graph(g) => {
                let e::DataJson::Json(data) = g.json;
                Chart::parse(&data.data, g.zoom_token)
                    .map(Arc::new)
                    .ok_or_else(|| anyhow::anyhow!("Некорректные данные графика"))
            }
            e::StatsGraph::Error(g) => anyhow::bail!("{}", g.error),
            _ => anyhow::bail!("Не удалось загрузить график"),
        }
    }
    async fn shares(
        &self,
        peer: PeerRef,
        id: i32,
        story: bool,
        offset: String,
    ) -> Result<(Shares, Vec<Peer>)> {
        let e::stats::PublicForwards::Forwards(r) = if story {
            self.invoke(&f::stats::GetStoryPublicForwards {
                peer: peer.into(),
                id,
                offset: offset.clone(),
                limit: 100,
            })
            .await?
        } else {
            self.invoke(&f::stats::GetMessagePublicForwards {
                channel: peer.into(),
                msg_id: id,
                offset: offset.clone(),
                limit: 100,
            })
            .await?
        };
        let peers = peer_list(self.client, r.users, r.chats);
        let rows = r
            .forwards
            .into_iter()
            .filter_map(|row| {
                let (chat, id, date, story, views) = match row {
                    e::PublicForward::Message(data) => {
                        let e::Message::Message(m) = data.message else {
                            return None;
                        };
                        (
                            peer_id(&m.peer_id),
                            m.id,
                            m.date,
                            false,
                            m.views.unwrap_or(0),
                        )
                    }
                    e::PublicForward::Story(data) => {
                        let e::StoryItem::Item(s) = data.story else {
                            return None;
                        };
                        let v = s
                            .views
                            .map(|e::StoryViews::Views(d)| d.views_count)
                            .unwrap_or_default();
                        (peer_id(&data.peer), s.id, s.date, true, v)
                    }
                };
                if date == 0 || id <= 0 {
                    return None;
                }
                let p = peers
                    .iter()
                    .find(|p| p.id().bot_api_dialog_id() == Some(chat))?;
                let channel = super::raw_channel(p);
                let group = channel.is_some_and(|c| c.megagroup) || p.id().kind() == PeerKind::Chat;
                let members = channel.and_then(|c| c.participants_count).unwrap_or(0);
                Some(Share {
                    peer: chat,
                    id,
                    story,
                    views,
                    members,
                    group,
                    title: name(&peers, chat),
                })
            })
            .collect();
        Ok((
            Shares {
                total: r.count.max(0),
                rows,
                next: r.next_offset.filter(|s| !s.is_empty() && *s != offset),
            },
            peers,
        ))
    }
    async fn post(&self, peer: PeerRef, id: i32) -> Result<(Post, Vec<Peer>)> {
        let ids = [id];
        let (message, (stats, forwards)) =
            tokio::join!(self.client.get_messages_by_id(peer, &ids), async {
                // Keep requests to the statistics DC in order even when it
                // has not been initialized for this account yet.
                let stats = self
                    .invoke(&f::stats::GetMessageStats {
                        channel: peer.into(),
                        msg_id: id,
                        dark: false,
                    })
                    .await;
                (stats, self.shares(peer, id, false, String::new()).await)
            });
        // A failed request is distinct from a real count of zero. The UI
        // and worksheet both omit an unknown value (Ayu uses -1).
        let (public, peers) = forwards.unwrap_or_else(|_| {
            (
                Shares {
                    total: -1,
                    ..Shares::default()
                },
                Vec::new(),
            )
        });
        let mut p = Post {
            thumbnail: None,
            public,
            views: -1,
            forwards: -1,
            reactions: -1,
            charts: Vec::new(),
        };
        let mut votes = false;
        match message {
            Ok(mut items) => {
                let Some(e::Message::Message(m)) = items.pop().flatten().map(|m| m.raw) else {
                    anyhow::bail!("Сообщение недоступно");
                };
                p.views = m.views.unwrap_or(0);
                p.forwards = m.forwards.unwrap_or(0);
                p.reactions = reaction_count(m.reactions);
                votes = matches!(m.media.as_ref(),Some(e::MessageMedia::Poll(p)) if matches!(p.results,e::PollResults::Results(ref r) if r.can_view_stats));
                p.thumbnail = m
                    .media
                    .and_then(grammers_client::media::Media::from_raw)
                    .and_then(overview::thumbnail);
            }
            Err(error) if stats.is_err() && p.public.total < 0 => return Err(error.into()),
            Err(_) => {}
        }
        if let Ok(e::stats::MessageStats::Stats(g)) = stats {
            for (kind, graph) in [
                (Kind::Activity, g.views_graph),
                (Kind::Reactions, g.reactions_by_emotion_graph),
            ] {
                if let Ok(data) = self.graph(graph).await {
                    p.charts.push((kind, data));
                }
            }
        }
        if votes
            && let Ok(e::stats::PollStats::Stats(g)) = self
                .invoke(&f::stats::GetPollStats {
                    peer: peer.into(),
                    msg_id: id,
                    dark: false,
                })
                .await
            && let Ok(data) = self.graph(g.votes_graph).await
        {
            p.charts.insert(0, (Kind::Votes, data));
        }
        ensure!(
            !p.charts.is_empty() || p.views >= 0 || p.public.total >= 0,
            "Не удалось загрузить статистику"
        );
        Ok((p, peers))
    }
}

fn reaction_count(r: Option<e::MessageReactions>) -> i32 {
    r.map_or(0, |e::MessageReactions::Reactions(r)| {
        r.results
            .into_iter()
            .fold(0i32, |sum, e::ReactionCount::Count(c)| {
                sum.saturating_add(c.count)
            })
    })
}

pub(super) async fn load(client: &Client, peer: PeerRef, query: Query) -> Result<Loaded> {
    ensure!(peer.id.kind() == PeerKind::Channel, "Статистика недоступна");
    let api = Source {
        client,
        dc: query.dc,
    };
    let (result, peers) = match query.request {
        Request::Overview { broadcast } => {
            let (d, peers) = Box::pin(api.overview(peer, broadcast)).await?;
            (Reply::Overview(Box::new(d)), peers)
        }
        Request::Story(id) => {
            let (p, peers) = Box::pin(api.story(peer, id)).await?;
            (Reply::Post(Box::new(p)), peers)
        }
        Request::Post(id) => {
            let (p, peers) = api.post(peer, id).await?;
            (Reply::Post(Box::new(p)), peers)
        }
        Request::Next { id, story, offset } => {
            let (s, peers) = api.shares(peer, id, story, offset).await?;
            (Reply::Next(s), peers)
        }
        Request::Zoom { token, x } => {
            let graph = api
                .invoke(&f::stats::LoadAsyncGraph { token, x: Some(x) })
                .await?;
            (Reply::Zoom(api.graph(graph).await?), Vec::new())
        }
    };
    Ok(Loaded {
        page: Page::Statistics(result),
        peers,
    })
}

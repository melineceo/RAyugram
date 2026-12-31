use anyhow::{Context, Result, ensure};
use grammers_client::{
    Client,
    peer::{Peer, User},
};
use grammers_session::types::PeerRef;
use grammers_tl_types::{enums as e, functions as f, types as t};

mod changes;
pub use changes::Draft;
pub const MAX_USES: i32 = 200_000;

pub type Cursor = (i32, String);

pub(crate) async fn count_all(client: &Client, peer: PeerRef) -> Result<i32> {
    let e::messages::ChatAdminsWithInvites::Invites(result) = client
        .invoke(&f::messages::GetAdminsWithInvites { peer: peer.into() })
        .await?;
    Ok(result
        .admins
        .into_iter()
        .map(|e::ChatAdminWithInvites::Invites(row)| row.invites_count)
        .sum())
}

#[derive(Clone, Debug)]
pub struct Admin {
    pub peer: Peer,
    pub count: i32,
}

#[derive(Clone, Debug)]
pub struct Links {
    pub rows: Vec<t::ChatInviteExported>,
    pub owner: Option<Peer>,
    pub next: Option<Cursor>,
    pub count: i32,
    pub revoked: bool,
}

#[derive(Clone, Debug)]
pub struct Use {
    pub peer: Peer,
    pub date: i32,
    pub via_folder: bool,
}

#[derive(Clone, Debug)]
pub enum Request {
    Load(Option<Peer>),
    More {
        admin: Option<Peer>,
        revoked: bool,
        cursor: Cursor,
    },
    Save(Box<changes::Draft>),
    Revoke {
        admin: Option<Peer>,
        link: String,
    },
    Delete {
        admin: Option<Peer>,
        link: String,
    },
    DeleteAll(Option<Peer>),
    Usage {
        link: String,
        requested: bool,
        offset: Option<Use>,
    },
    Pending {
        query: String,
        offset: Option<Use>,
    },
    Review {
        user: Peer,
        approve: bool,
    },
}

#[derive(Clone, Debug)]
pub enum Page {
    List {
        active: Links,
        revoked: Links,
        admins: Vec<Admin>,
        after_write: bool,
        opened: Option<Box<t::ChatInviteExported>>,
    },
    More(Links),
    Usage {
        link: String,
        rows: Vec<Use>,
        requested: bool,
        append: bool,
        more: bool,
    },
    Pending {
        query: String,
        rows: Vec<Use>,
        append: bool,
        more: bool,
    },
    Reviewed(Peer, bool),
    ReloadFailed(String),
}

async fn as_user(user: &Peer) -> Result<e::InputUser> {
    Ok(user
        .to_ref()
        .await
        .map_err(anyhow::Error::msg)?
        .context("Telegram ещё не загрузил администратора")?
        .into())
}

async fn links(
    client: &Client,
    peer: PeerRef,
    admin: e::InputUser,
    revoked: bool,
    cursor: Option<Cursor>,
) -> Result<Links> {
    let (offset_date, offset_link) = cursor
        .map(|(date, link)| (Some(date), Some(link)))
        .unwrap_or_default();
    let e::messages::ExportedChatInvites::Invites(data) = client
        .invoke(&f::messages::GetExportedChatInvites {
            revoked,
            peer: peer.into(),
            admin_id: admin,
            offset_date,
            offset_link: offset_link.clone(),
            limit: 40,
        })
        .await?;
    let full = data.invites.len() == 40;
    let rows = data
        .invites
        .into_iter()
        .filter_map(|invite| match invite {
            e::ExportedChatInvite::ChatInviteExported(invite) => Some(invite),
            _ => None,
        })
        .collect::<Vec<_>>();
    let next = rows
        .last()
        .filter(|row| full && Some(&row.link) != offset_link.as_ref())
        .map(|row| (row.date, row.link.clone()));
    let owner = rows.first().and_then(|row| {
        super::super::saved::peer_map(client, data.users, Vec::new()).remove(&row.admin_id)
    });
    Ok(Links {
        owner,
        rows,
        next,
        count: data.count,
        revoked,
    })
}

async fn list(
    client: &Client,
    peer: PeerRef,
    admin: Option<&Peer>,
    after_write: bool,
) -> Result<Page> {
    let input = match admin {
        Some(user) => as_user(user).await?,
        None => e::InputUser::UserSelf,
    };
    let (active, revoked, admins) = tokio::try_join!(
        links(client, peer, input.clone(), false, None),
        links(client, peer, input, true, None),
        async {
            if admin.is_some() {
                return Ok(Vec::new());
            }
            let Ok(e::messages::ChatAdminsWithInvites::Invites(result)) = client
                .invoke(&f::messages::GetAdminsWithInvites { peer: peer.into() })
                .await
            else {
                return Ok(Vec::new());
            };
            let users = result
                .users
                .into_iter()
                .map(|raw| User::from_raw(client, raw))
                .map(|user| (Peer::User(user.clone()).id().bare_id_unchecked(), user))
                .collect::<std::collections::HashMap<_, _>>();
            Ok(result
                .admins
                .into_iter()
                .filter_map(|e::ChatAdminWithInvites::Invites(row)| {
                    let user = users.get(&row.admin_id)?.clone();
                    (!user.is_self() && row.invites_count + row.revoked_invites_count > 0)
                        .then_some(Admin {
                            peer: Peer::User(user),
                            count: row.invites_count,
                        })
                })
                .collect())
        },
    )?;
    Ok(Page::List {
        active,
        revoked,
        admins,
        after_write,
        opened: None,
    })
}

// EditPeerInviteLink scopes the importers to one link. RequestsBox instead
// loads the entire queue, with an optional server-side name search.
enum Importers {
    Link { url: String, requested: bool },
    Pending(String),
}

impl Importers {
    fn wire(
        &self,
        peer: PeerRef,
        date: i32,
        user: e::InputUser,
    ) -> f::messages::GetChatInviteImporters {
        let (requested, link, q, limit) = match self {
            Self::Link { url, requested } => (*requested, Some(url.clone()), None, 40),
            Self::Pending(text) => (
                true,
                None,
                (!text.is_empty()).then(|| text.clone()),
                if date == 0 && text.is_empty() {
                    16
                } else {
                    200
                },
            ),
        };
        f::messages::GetChatInviteImporters {
            requested,
            subscription_expired: false,
            peer: peer.into(),
            link,
            q,
            offset_date: date,
            offset_user: user,
            limit,
        }
    }

    fn more(&self, count: usize, limit: i32) -> bool {
        match self {
            Self::Pending(q) if q.is_empty() => count > 0,
            _ => count >= limit as usize,
        }
    }
}

async fn usage(
    client: &Client,
    peer: PeerRef,
    source: Importers,
    offset: Option<Use>,
) -> Result<Page> {
    let (offset_date, offset_user) = match &offset {
        Some(row) => (row.date, as_user(&row.peer).await?),
        None => (0, e::InputUser::Empty),
    };
    let wire = source.wire(peer, offset_date, offset_user);
    let e::messages::ChatInviteImporters::Importers(data) = client.invoke(&wire).await?;
    let mut users = super::super::saved::peer_map(client, data.users, Vec::new());
    let rows: Vec<Use> = data
        .importers
        .iter()
        .filter_map(|e::ChatInviteImporter::Importer(row)| {
            Some(Use {
                peer: users.remove(&row.user_id)?,
                date: row.date,
                via_folder: row.via_chatlist,
            })
        })
        .collect();
    let more = source.more(data.importers.len(), wire.limit)
        && rows.last().is_some_and(|r| {
            offset
                .as_ref()
                .is_none_or(|p| r.date != p.date || r.peer.id() != p.peer.id())
        });
    let append = offset.is_some();
    Ok(match source {
        Importers::Link {
            url: link,
            requested,
        } => Page::Usage {
            link,
            rows,
            requested,
            append,
            more,
        },
        Importers::Pending(query) => Page::Pending {
            query,
            rows,
            append,
            more,
        },
    })
}

fn decision(
    peer: PeerRef,
    user_id: e::InputUser,
    approved: bool,
) -> f::messages::HideChatJoinRequest {
    f::messages::HideChatJoinRequest {
        approved,
        peer: peer.into(),
        user_id,
    }
}

pub(super) async fn run(client: &Client, peer: PeerRef, request: Request) -> Result<Page> {
    if !matches!(
        request,
        Request::Load(_)
            | Request::More { .. }
            | Request::Usage { .. }
            | Request::Pending { .. }
            | Request::Save(_)
    ) {
        // Recheck admin access for every destructive action after the dialog.
        changes::check_access(client, peer).await?;
    }
    let admin = match request {
        Request::Load(admin) => return list(client, peer, admin.as_ref(), false).await,
        Request::More {
            admin,
            revoked,
            cursor,
        } => {
            let admin = match admin {
                Some(user) => as_user(&user).await?,
                None => e::InputUser::UserSelf,
            };
            return Ok(Page::More(
                links(client, peer, admin, revoked, Some(cursor)).await?,
            ));
        }
        Request::Save(form) => {
            let (admin, created) = changes::save(client, peer, *form).await?;
            return Ok(reload(client, peer, admin.as_ref(), created).await);
        }
        Request::Revoke { admin, link } => {
            client
                .invoke(&f::messages::EditExportedChatInvite {
                    revoked: true,
                    peer: peer.into(),
                    link,
                    expire_date: None,
                    usage_limit: None,
                    request_needed: None,
                    title: None,
                })
                .await?;
            admin
        }
        Request::Delete { admin, link } => {
            ensure!(
                client
                    .invoke(&f::messages::DeleteExportedChatInvite {
                        peer: peer.into(),
                        link
                    })
                    .await?,
                "Telegram не удалил ссылку"
            );
            admin
        }
        Request::DeleteAll(admin) => {
            let admin_id = match &admin {
                Some(user) => as_user(user).await?,
                None => e::InputUser::UserSelf,
            };
            ensure!(
                client
                    .invoke(&f::messages::DeleteRevokedExportedChatInvites {
                        peer: peer.into(),
                        admin_id
                    })
                    .await?,
                "Telegram не удалил отозванные ссылки"
            );
            admin
        }
        Request::Usage {
            link,
            requested,
            offset,
        } => {
            return usage(
                client,
                peer,
                Importers::Link {
                    url: link,
                    requested,
                },
                offset,
            )
            .await;
        }
        Request::Pending { query, offset } => {
            return usage(client, peer, Importers::Pending(query), offset).await;
        }
        Request::Review { user, approve } => {
            client
                .invoke(&decision(peer, as_user(&user).await?, approve))
                .await?;
            return Ok(Page::Reviewed(user, approve));
        }
    };
    Ok(reload(client, peer, admin.as_ref(), None).await)
}

// A failed read after a successful write must never offer a second submission.
async fn reload(
    client: &Client,
    peer: PeerRef,
    admin: Option<&Peer>,
    created: Option<t::ChatInviteExported>,
) -> Page {
    let mut page = list(client, peer, admin, true)
        .await
        .unwrap_or_else(|error| Page::ReloadFailed(error.to_string()));
    if let Page::List { opened, .. } = &mut page {
        *opened = created.map(Box::new);
    }
    page
}

#[cfg(test)]
mod request_tests {
    use super::*;
    use grammers_session::types::PeerId;
    fn channel() -> PeerRef {
        PeerRef {
            id: PeerId::channel(67).unwrap(),
            auth: Default::default(),
        }
    }
    #[test]
    fn join_requests_are_not_limited_to_a_single_link() {
        let first = Importers::Pending(String::new());
        let message = first.wire(channel(), 0, e::InputUser::Empty);
        assert!(message.requested && message.link.is_none() && message.q.is_none());
        assert_eq!(message.limit, 16);
        assert!(first.more(7, message.limit));
        assert!(!first.more(0, message.limit));
        let second = first.wire(channel(), 50, e::InputUser::UserSelf);
        assert_eq!((second.limit, second.offset_date), (200, 50));
        assert!(matches!(second.offset_user, e::InputUser::UserSelf));
        let text = Importers::Pending("Аня".into());
        let search = text.wire(channel(), 0, e::InputUser::Empty);
        assert_eq!(search.limit, 200);
        assert!(!text.more(199, 200) && text.more(200, 200));
        assert_eq!(search.q.as_deref(), Some("Аня"));
        assert!(search.requested && search.link.is_none());
        let link = Importers::Link {
            url: "link".into(),
            requested: false,
        };
        let scoped = link.wire(channel(), 0, e::InputUser::Empty);
        assert_eq!(scoped.link.as_deref(), Some("link"));
        assert!(scoped.q.is_none() && !scoped.requested);
        assert_eq!(scoped.limit, 40);
    }
    #[test]
    fn review_targets_only_the_explicit_peer_and_applicant() {
        let user: e::InputUser = t::InputUser {
            user_id: 85,
            access_hash: 7,
        }
        .into();
        for approve in [false, true] {
            let wire = decision(channel(), user.clone(), approve);
            assert_eq!(wire.approved, approve);
            assert_eq!(wire.user_id, user);
            assert_eq!(wire.peer, e::InputPeer::from(channel()));
        }
    }
}

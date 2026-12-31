//! Only the public description of a delivered giveaway prize belongs in
//! history. Never persist its gift code or transaction id with the message.
use super::{Artwork, channel_id, e, number, tr};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Prize {
    pub channel: i64,
    pub unclaimed: bool,
    pub reward: Reward,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Reward {
    Premium { days: i32, via_giveaway: bool },
    Stars { count: i64, post: i32 },
}

impl Prize {
    pub(crate) fn from_action(action: &e::MessageAction) -> Option<Self> {
        let (peer, unclaimed, reward) = match action {
            e::MessageAction::GiftCode(a) if a.days > 0 && !a.slug.is_empty() => (
                a.boost_peer.as_ref()?,
                a.unclaimed,
                Reward::Premium {
                    days: a.days,
                    via_giveaway: a.via_giveaway,
                },
            ),
            e::MessageAction::PrizeStars(a)
                if a.stars > 0 && a.giveaway_msg_id > 0 && !a.transaction_id.is_empty() =>
            {
                (
                    &a.boost_peer,
                    a.unclaimed,
                    Reward::Stars {
                        count: a.stars,
                        post: a.giveaway_msg_id,
                    },
                )
            }
            _ => return None,
        };
        let e::Peer::Channel(channel) = peer else {
            return None;
        };
        Some(Self {
            channel: channel_id(channel.channel_id)?,
            unclaimed,
            reward,
        })
    }

    pub(crate) fn title(self) -> &'static str {
        if self.unclaimed && matches!(self.reward, Reward::Premium { .. }) {
            tr("lng_prize_unclaimed_title", "Невостребованный приз")
        } else {
            tr("lng_prize_title", "Поздравляем!")
        }
    }

    pub(crate) fn about(self, name: &str) -> String {
        (if self.unclaimed {
            tr(
                "lng_prize_unclaimed_about",
                "У Вас есть невостребованный приз в розыгрыше от {channel}.",
            )
        } else if matches!(
            self.reward,
            Reward::Premium {
                via_giveaway: false,
                ..
            }
        ) {
            tr("lng_prize_gift_about", "Вы получили подарок от {channel}.")
        } else {
            tr(
                "lng_prize_about",
                "Вы выиграли приз в розыгрыше от {channel}.",
            )
        })
        .replace("{channel}", name)
    }

    pub(crate) fn artwork(self) -> Artwork {
        // Stickers::GiftBoxPack::monthsForStars.
        let months = match self.reward {
            Reward::Premium { days, .. } => days / 30,
            Reward::Stars { count, .. } if count <= 1000 => 3,
            Reward::Stars { count, .. } if count < 2500 => 6,
            Reward::Stars { .. } => 12,
        };
        Artwork::for_months(months)
    }
}

pub(crate) fn duration(days: i32) -> String {
    if days < 30 {
        number(
            "lng_premium_gift_duration_days",
            days.into(),
            "на {count} день",
            "на {count} дня",
            "на {count} дней",
        )
    } else if days < 360 {
        number(
            "lng_premium_gift_duration_months",
            (days / 30).into(),
            "на {count} месяц",
            "на {count} месяца",
            "на {count} месяцев",
        )
    } else {
        number(
            "lng_premium_gift_duration_years",
            (days / 360).into(),
            "на {count} год",
            "на {count} года",
            "на {count} лет",
        )
    }
}

/// Re-check both the source and public reward against a fresh Telegram reply.
/// A stale/deleted message cannot resolve another post's private receipt.
pub(super) fn matching(
    peer: i64,
    id: i32,
    expected: Prize,
    rows: Vec<e::Message>,
) -> Option<e::MessageAction> {
    if id <= 0 {
        return None;
    }
    rows.into_iter().find_map(|row| {
        let e::Message::Service(s) = row else {
            return None;
        };
        (s.id == id
            && super::super::peer_id(&s.peer_id) == peer
            && Prize::from_action(&s.action) == Some(expected))
        .then_some(s.action)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_tl_types::types as t;
    #[test]
    fn message_must_match_the_requested_peer_id_and_prize() {
        let raw = e::Message::Service(t::MessageService {
            out: false,
            mentioned: false,
            media_unread: false,
            reactions_are_possible: false,
            silent: false,
            post: false,
            legacy: false,
            id: 7,
            from_id: None,
            peer_id: t::PeerUser { user_id: 11 }.into(),
            saved_peer_id: None,
            reply_to: None,
            date: 1800000000,
            action: t::MessageActionPrizeStars {
                unclaimed: false,
                stars: 1000,
                transaction_id: "isolated".into(),
                boost_peer: t::PeerChannel { channel_id: 91 }.into(),
                giveaway_msg_id: 17,
            }
            .into(),
            reactions: None,
            ttl_period: None,
        });
        let prize = Prize {
            channel: channel_id(91).unwrap(),
            unclaimed: false,
            reward: Reward::Stars {
                count: 1000,
                post: 17,
            },
        };
        assert!(matching(11, 7, prize, vec![raw.clone()]).is_some());
        assert!(matching(22, 7, prize, vec![raw.clone()]).is_none());
        assert!(matching(11, 8, prize, vec![raw.clone()]).is_none());
        assert!(
            matching(
                11,
                7,
                Prize {
                    unclaimed: true,
                    ..prize
                },
                vec![raw.clone()]
            )
            .is_none()
        );
        assert!(
            matching(
                11,
                7,
                Prize {
                    reward: Reward::Stars {
                        count: 1000,
                        post: 21
                    },
                    ..prize
                },
                vec![raw]
            )
            .is_none()
        );
        assert!(matching(11, 7, prize, vec![]).is_none());
    }

    #[test]
    fn gift_box_pack_boundaries_and_durations() {
        for (count, n) in [(1, 2), (1000, 2), (1001, 3), (2499, 3), (2500, 4)] {
            let prize = Prize {
                channel: channel_id(91).unwrap(),
                unclaimed: false,
                reward: Reward::Stars { count, post: 17 },
            };
            assert_eq!(prize.artwork(), Artwork::Gift(n));
        }
        assert_eq!(duration(14), "на 14 дней");
        assert_eq!(duration(90), "на 3 месяца");
        assert_eq!(duration(365), "на 1 год");
    }
}

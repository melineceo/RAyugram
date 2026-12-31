use std::cmp::Ordering;

use crate::model::Chat;

pub fn sort_chats(chats: &mut [crate::model::Chat]) {
    chats.sort_by(|left, right| {
        let left_pinned = left.pinned || left.pin_order.is_some();
        let right_pinned = right.pinned || right.pin_order.is_some();

        right_pinned
            .cmp(&left_pinned)
            .then_with(|| match (left.pin_order, right.pin_order) {
                (Some(left), Some(right)) => left.cmp(&right),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            })
            .then_with(|| right.dialog_timestamp().cmp(&left.dialog_timestamp()))
    });
}

pub fn merge_live_chat(existing: &mut Chat, incoming: &Chat) {
    existing.title.clone_from(&incoming.title);
    existing.username.clone_from(&incoming.username);
    existing.kind = incoming.kind;
    existing.name_color = incoming.name_color;
    if existing.top_message > incoming.top_message {
        return;
    }
    existing.top_message = incoming.top_message;
    existing.preview_sender.clone_from(&incoming.preview_sender);
    existing.preview_sender_id = incoming.preview_sender_id;
    existing.preview.clone_from(&incoming.preview);
    existing.preview_style.clone_from(&incoming.preview_style);
    existing
        .preview_thumbnail
        .clone_from(&incoming.preview_thumbnail);
    existing.timestamp = incoming.timestamp;
    existing.outgoing = incoming.outgoing;

    if incoming.pinned {
        existing.pinned = true;
    }
    if let Some(pin_order) = incoming.pin_order {
        existing.pinned = true;
        existing.pin_order = Some(pin_order);
    }
}

use super::{Names, Value, e, iso, json, rich};

pub(super) fn media(v: &mut Value, media: &e::MessageMedia) {
    use e::MessageMedia as M;
    let geo = |v: &mut Value, point: &e::GeoPoint| {
        if let e::GeoPoint::Point(p) = point {
            v["location_information"] = json!({"latitude":p.lat,"longitude":p.long});
        }
    };
    match media {
        M::Contact(c) => {
            v["contact_information"] = json!({"first_name":c.first_name,"last_name":c.last_name,"phone_number":c.phone_number})
        }
        M::Geo(g) => geo(v, &g.geo),
        M::GeoLive(g) => {
            geo(v, &g.geo);
            v["live_location_period_seconds"] = json!(g.period);
        }
        M::Venue(place) => {
            geo(v, &place.geo);
            v["place_name"] = json!(place.title);
            v["address"] = json!(place.address);
        }
        M::Game(data) => {
            let e::Game::Game(game) = &data.game;
            v["game_title"] = json!(game.title);
            v["game_description"] = json!(game.description);
        }
        M::Invoice(i) => {
            v["invoice_information"] = json!({"title":i.title,"description":i.description,"amount":i.total_amount,"currency":i.currency})
        }
        M::Poll(data) => {
            let e::Poll::Poll(poll) = &data.poll;
            let e::PollResults::Results(totals) = &data.results;
            let answers:Vec<_>=poll.answers.iter().filter_map(|answer|{
                let e::PollAnswer::Answer(answer)=answer else{return None};
                let votes=totals.results.iter().flatten().find_map(|e::PollAnswerVoters::Voters(a)| (a.option==answer.option).then_some(a));
                Some(json!({"text":rich(&answer.text),"voters":votes.and_then(|a|a.voters).unwrap_or_default(),"chosen":votes.is_some_and(|a|a.chosen)}))
            }).collect();
            v["poll"] = json!({"question":rich(&poll.question),"closed":poll.closed,"total_voters":totals.total_voters.unwrap_or_default(),"answers":answers});
        }
        M::ToDo(data) => {
            let e::TodoList::List(todo) = &data.todo;
            let answers: Vec<_> = todo
                .list
                .iter()
                .map(|e::TodoItem::Item(a)| json!({"text":rich(&a.title),"id":a.id}))
                .collect();
            v["todo_list"] = json!({"title":rich(&todo.title),"others_can_append":todo.others_can_append,
                "others_can_complete":todo.others_can_complete,"answers":answers});
        }
        M::Giveaway(g) => {
            v["giveaway_information"] = json!({"quantity":g.quantity,"months":g.months.unwrap_or_default(),
            "until_date":iso(g.until_date),"channels":g.channels,"countries":g.countries_iso2.as_deref().unwrap_or_default(),
            "additional_prize":g.prize_description.as_deref().unwrap_or_default(),"stars":g.stars.unwrap_or_default(),
            "is_only_new_subscribers":g.only_new_subscribers})
        }
        M::GiveawayResults(g) => {
            v["giveaway_results"] = json!({"channel":g.channel_id,"winners":g.winners,
            "additional_prize":g.prize_description.as_deref().unwrap_or_default(),"until_date":iso(g.until_date),
            "launch_message_id":g.launch_msg_id,"additional_peers_count":g.additional_peers_count.unwrap_or_default(),
            "winners_count":g.winners_count,"unclaimed_count":g.unclaimed_count,"months":g.months.unwrap_or_default(),
            "stars":g.stars.unwrap_or_default(),"is_refunded":g.refunded,"is_only_new_subscribers":g.only_new_subscribers})
        }
        M::PaidMedia(m) => v["paid_stars_amount"] = json!(m.stars_amount),
        M::Dice(d) => {
            v["dice_emoji"] = json!(d.emoticon);
            v["dice_value"] = json!(d.value);
        }
        M::Unsupported if v["text"] == "" => v["type"] = json!("unsupported"),
        _ => {}
    }
}

pub(super) fn action(v: &mut Value, action: &e::MessageAction, names: &Names, text: &str) {
    use e::MessageAction as A;
    let members =
        |ids: &[i64]| Value::Array(ids.iter().map(|id| json!(names.names.get(id))).collect());
    let action = match action {
        A::ChatCreate(c) => {
            v["title"] = json!(c.title);
            v["members"] = members(&c.users);
            "create_group"
        }
        A::ChatEditTitle(c) => {
            v["title"] = json!(c.title);
            "edit_group_title"
        }
        A::ChatEditPhoto(_) => "edit_group_photo",
        A::ChatDeletePhoto => "delete_group_photo",
        A::ChatAddUser(c) => {
            v["members"] = members(&c.users);
            "invite_members"
        }
        A::ChatDeleteUser(c) => {
            v["members"] = members(&[c.user_id]);
            "remove_members"
        }
        A::ChatJoinedByLink(c) => {
            v["inviter"] = json!(names.names.get(&c.inviter_id));
            "join_group_by_link"
        }
        A::ChannelCreate(c) => {
            v["title"] = json!(c.title);
            "create_channel"
        }
        A::ChatMigrateTo(_) => "migrate_to_supergroup",
        A::ChannelMigrateFrom(c) => {
            v["title"] = json!(c.title);
            "migrate_from_group"
        }
        A::PinMessage => {
            if v["reply_to_message_id"].is_number() {
                v["message_id"] = v["reply_to_message_id"].clone();
            }
            "pin_message"
        }
        A::HistoryClear => "clear_history",
        A::GameScore(s) => {
            v["score"] = json!(s.score);
            "score_in_game"
        }
        A::PaymentSent(p) => {
            v["amount"] = json!(p.total_amount);
            v["currency"] = json!(p.currency);
            "send_payment"
        }
        A::PhoneCall(c) => {
            if let Some(d) = c.duration {
                v["duration_seconds"] = json!(d);
            }
            "phone_call"
        }
        A::ScreenshotTaken => "take_screenshot",
        A::CustomAction(c) => {
            v["text"] = json!(c.message);
            return;
        }
        A::BotAllowed(_) => "allow_sending_messages",
        A::ContactSignUp => "joined_telegram",
        A::GroupCall(c) => {
            if let Some(d) = c.duration {
                v["duration_seconds"] = json!(d);
            }
            "group_call"
        }
        A::InviteToGroupCall(c) => {
            v["members"] = members(&c.users);
            "invite_to_group_call"
        }
        A::SetMessagesTtl(t) => {
            v["period"] = json!(t.period);
            "set_messages_ttl"
        }
        A::GroupCallScheduled(s) => {
            v["schedule_date"] = json!(iso(s.schedule_date));
            "group_call_scheduled"
        }
        A::SetChatTheme(_) => "edit_chat_theme",
        A::ChatJoinedByRequest => "join_group_by_request",
        A::GiftPremium(g) => {
            if g.days != 0 {
                v["days"] = json!(g.days);
            }
            "send_premium_gift"
        }
        A::TopicCreate(t) => {
            v["title"] = json!(t.title);
            "topic_created"
        }
        A::TopicEdit(t) => {
            if let Some(title) = &t.title {
                v["title"] = json!(title);
            }
            if let Some(closed) = t.closed {
                v["closed"] = json!(closed);
            }
            "topic_edit"
        }
        A::SuggestProfilePhoto(_) => "suggest_profile_photo",
        A::GiveawayLaunch(_) => "giveaway_launch",
        A::GiveawayResults(g) => {
            v["winners_count"] = json!(g.winners_count);
            v["unclaimed_count"] = json!(g.unclaimed_count);
            "giveaway_results"
        }
        A::BoostApply(_) => "boost_apply",
        A::PaymentRefunded(_) => "refunded_payment",
        A::GiftStars(_) => "send_stars_gift",
        A::ConferenceCall(_) => "conference_call",
        _ => {
            v["text"] = json!(text);
            return;
        }
    };
    v["action"] = json!(action);
}

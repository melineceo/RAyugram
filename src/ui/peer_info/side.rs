//! Info::Wrap::Side uses the same profile as a layer, but has independent
//! requests, navigation and media. Never give two copies of a peer a shared
//! request key, even when they belong to the same viewport.
use super::*;
use crate::telegram::Event;

#[derive(Default)]
pub(crate) struct Side {
    pub(crate) toggle: bool,
    pub(crate) visible: bool,
    pub(crate) fallback: bool,
    // Account, authenticated session, history, selected sender.
    owner: Option<(i64, u64, i64, Option<i64>)>,
    profile: Option<Box<State>>,
}

impl Side {
    pub(crate) fn update_presence(&mut self,owner:(i64,u64),peer:i64,status:profile::Presence) {
        if self.owner.is_some_and(|(account,generation,_,_)|(account,generation)==owner)
            && let Some(p)=self.profile.as_deref_mut(){
            p.update_presence(peer,status);
        }
    }

    pub(crate) fn clear_content(&mut self) {
        self.profile = None;
        self.owner = None;
    }

    pub(crate) fn inner_view(&self) -> bool {
        self.visible
            && self
                .profile
                .as_deref()
                .is_some_and(|s| !matches!(s.view, View::Details | View::Media(_))
                    || s.gallery.calendar.is_some())
    }

    pub(crate) fn media_message(&self, chat: i64, id: i32) -> Option<&crate::model::Message> {
        self.profile.as_deref()?.media_message(chat, id)
    }

    pub(crate) fn remove_media(&mut self, chat: Option<i64>, ids: &std::collections::HashSet<i32>) {
        if let Some(profile) = &mut self.profile { profile.remove_media(chat, ids); }
    }

    pub(crate) fn media_id(&self, chat: i64, message: i32) -> Option<i64> {
        self.profile.as_deref()?.media_id(chat, message)
    }

    pub(crate) fn owns(&self, event: &Event) -> bool {
        let (Some((owner, _, _, _)), Some(state)) = (self.owner, self.profile.as_deref()) else {
            return false;
        };
        match event {
            Event::ChannelTools { chat, token, .. } => {
                // A modal and a third column may be showing the same peer.
                // Match the pending request, including a temporarily covered
                // profile, before swapping the column into the receiver.
                let mut cursor = Some(state);
                while let Some(profile) = cursor {
                    if profile.join_requests.as_deref().is_some_and(|s| s.expects(*chat, *token))
                        || profile.boosts.as_deref().is_some_and(|s| s.expects(*chat, *token))
                        || profile.statistics.as_deref().is_some_and(|s| s.expects(*chat, *token))
                    {
                        return true;
                    }
                    cursor = profile.parent_profile.as_deref();
                }
                false
            }
            Event::PeerInfo {
                account,
                chat,
                token,
                ..
            } => owner == *account && state.chat == Some(*chat) && state.token == *token,
            Event::PeerProfilePage {
                account,
                chat,
                token,
                ..
            } => owner == *account && state.chat == Some(*chat) && state.awaiting(*token),
            _ => false,
        }
    }
}

pub(crate) fn revenue_status(
    app: &mut RAyugramApp,
    account: i64,
    generation: u64,
    chat: i64,
    status: crate::telegram::peer_info::earn::Status,
) {
    if (account, generation) != (app.account.id, app.auth_generation) { return; }
    app.for_each_child(|child| update_balance(child, chat, status));
    update_balance(app, chat, status);
}

fn update_balance(app: &mut RAyugramApp, chat: i64, status: crate::telegram::peer_info::earn::Status) {
    let side = &mut app.profile_side;
    let current = side.owner.is_some_and(|(user, generation, _, _)| {
        (user, generation) == (app.account.id, app.auth_generation)
    });
    let profiles = [Some(&mut app.peer_info), side.profile.as_deref_mut().filter(|_| current)];
    for mut next in profiles {
        while let Some(state) = next {
            next = state.parent_profile.as_deref_mut();
            if state.chat != Some(chat) {continue;}
            if let Some(Ok(overview)) = state.overview.as_mut() {
                use crate::telegram::peer_info::earn::Unit;
                match status.unit {
                    Unit::Stars => overview.balance = Some(earn::number(status.current, Unit::Stars, false)),
                    Unit::Ton => overview.ton = (status.current > 0).then_some(status.current),
                }
            }
            if let Some(screen) = state.earn.as_deref_mut() {
                screen.status_changed(status);
            }
        }
    }
}

pub(in crate::ui) fn earned_level(app: &mut RAyugramApp, chat: i64, level: i32) {
    for state in [Some(&mut app.peer_info),app.profile_side.profile.as_deref_mut()].into_iter().flatten() {
        if state.chat == Some(chat) && let Some(screen) = state.earn.as_mut() {
            screen.set_level(level);
        }
    }
}

pub(crate) fn picture_changed(app: &mut RAyugramApp, chat: i64, reported: bool) {
    if !reported {
        app.avatars.remove(&chat);
        app.fallback_avatars.remove(&chat);
        channel_tools::invalidate_details(app, chat);
        app.send(Command::RefreshDialog(chat));
    }
    // A modal profile and a side column may be displaying the same dialog.
    // Keep their navigation, scroll offsets and independent request tokens.
    for side in [false, true] {
        let token = app.next_request_id();
        let state = if side {
            let Some(state) = app.profile_side.profile.as_deref_mut() else {continue};
            state
        } else { &mut app.peer_info };
        if state.chat != Some(chat) { continue; }
        if reported {
            let message=crate::telegram::settings_security::labels::tr(
                "lng_report_thanks", "Спасибо за Вашу жалобу!",
            );
            state.contact_notice = Some((Instant::now(), message.to_owned()));
        } else {
            state.token = token;
            if let Some(Ok(info))=&mut state.result {info.picture=None;}
            app.send(Command::PeerInfo {account:app.account.id, chat, token});
        }
    }
}

fn with_profile(app: &mut RAyugramApp, body: impl FnOnce(&mut RAyugramApp)) {
    let mut side = app.profile_side.profile.take().unwrap_or_default();
    std::mem::swap(&mut *side, &mut app.peer_info);
    body(app);
    std::mem::swap(&mut *side, &mut app.peer_info);
    app.profile_side.profile = Some(side);
}

pub(crate) fn side_event(app: &mut RAyugramApp, event: Event) {
    if !app.profile_side.owns(&event)
        || app
            .profile_side
            .owner
            .is_none_or(|(a, g, _, _)| a != app.account.id || g != app.auth_generation)
    {
        return;
    }
    with_profile(app, |app| match event {
        Event::ChannelTools { chat, token, result } => channel_tools::receive(app, chat, token, result),
        Event::PeerInfo { chat, result, .. } => receive_info(app, chat, result),
        Event::PeerProfilePage { token, result, .. } => app.peer_info.receive_page(token, result),
        _ => {}
    });
}

fn sync(app: &mut RAyugramApp, chat: &Chat) -> bool {
    let sender = if chat.direct_messages
        && app.direct_topics.chat == Some(chat.id)
        && !app.direct_topics.denied
    {
        app.direct_topics.selected
    } else {
        None
    };
    let owner = (app.account.id, app.auth_generation, chat.id, sender);
    if app.profile_side.owner == Some(owner)
        && app
            .profile_side
            .profile
            .as_deref()
            .is_some_and(|s| s.chat.is_some())
    {
        return true;
    }
    app.profile_side.clear_content();
    let target = if let Some(id) = sender {
        let Some(row) = app.direct_topics.sender(chat.id) else {
            return false;
        };
        let member = row
            .avatar_peer
            .as_ref()
            .filter(|p| p.id().bot_api_dialog_id() == Some(id))
            .map(|peer| crate::telegram::discovery_chat(peer, row.title.clone()))
            .or_else(|| {
                app.chats
                    .iter()
                    .chain(&app.archived_chats)
                    .find(|c| c.id == id)
                    .cloned()
            });
        let Some(member) = member else {
            return false;
        };
        Some(member)
    } else {
        None
    };
    app.profile_side.owner = Some(owner);
    with_profile(app, |app| {
        load(app, sender.unwrap_or(chat.id), target);
        app.peer_info.from_settings = false;
        app.peer_info.side = true;
    });
    true
}

pub(crate) fn show_side(ui: &mut egui::Ui, app: &mut RAyugramApp, chat: &Chat) {
    if !sync(app, chat) {
        return;
    }
    let can_back = app.peer_info.chat.is_none()
        && !app.show_settings
        && !app.show_menu
        && app.message_report.is_none()
        && !app.chat_search_active
        && app.media_viewer.is_none()
        && app.profile_gallery.is_none()
        && ui.is_enabled()
        && !egui::Popup::is_any_open(ui.ctx())
        && ui.memory(|m| m.top_modal_layer().is_none());
    // infoTopBarHeight (54) starts just below the one-pixel top edge.
    ui.add_space(1.);
    let rect = ui.available_rect_before_wrap();
    with_profile(app, |app| {
        if can_back
            && !matches!(app.peer_info.view, View::Details | View::Ttl | View::Media(_))
            && app.peer_info.gallery.calendar.is_none()
            && app.peer_info.bot.dialog.is_none()
            && app.peer_info.gift.is_none()
            && !app.peer_info.public_name.open()
            && !app.peer_info.rating_open
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            apply(app, chat, Action::Back);
        }
        draw_overlay(ui, app, false, true);
    });
    ui.painter().vline(
        rect.left(),
        rect.y_range(),
        Stroke::new(1., color("shadowFg")),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn side_never_steals_an_overlay_or_another_account_response() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.account.id = 10;
        let chat = crate::app::test_dialog(42);
        open(&mut app, 42);
        let modal = app.peer_info.token;
        assert!(sync(&mut app, &chat));
        let side = app.profile_side.profile.as_ref().unwrap().token;
        assert_ne!(modal, side);
        let info = |account, token| Event::PeerInfo {
            account,
            chat: 42,
            token,
            result: Err("offline".into()),
        };
        assert!(!app.profile_side.owns(&info(10, modal)));
        assert!(!app.profile_side.owns(&info(12, side)));
        assert!(app.profile_side.owns(&info(10, side)));
        side_event(&mut app, info(10, side));
        assert_eq!(app.peer_info.token, modal);
        assert!(app.peer_info.result.is_none());
        assert!(matches!(
            app.profile_side.profile.as_ref().unwrap().result,
            Some(Err(_))
        ));
        assert!(sync(&mut app, &chat));
        assert_eq!(app.profile_side.profile.as_ref().unwrap().token, side);
        app.auth_generation += 1;
        assert!(sync(&mut app, &chat));
        assert!(!app.profile_side.owns(&info(10, side)));
        app.profile_side.clear_content();
        assert!(app.profile_side.profile.is_none());
    }
    #[test]
    fn profile_channel_requests_do_not_get_lost_behind_an_overlay() {
        let mut app = RAyugramApp::isolated(&egui::Context::default());
        app.account.id = 10;
        let chat = crate::app::test_dialog(42);
        open(&mut app, 42);
        assert!(sync(&mut app, &chat));
        let (worker, mut commands) = crate::telegram::TelegramHandle::capture();
        app.worker = Some(worker);
        let mut request = || {
            let Ok(Command::ChannelTools { chat, token, .. }) = commands.try_recv() else {
                panic!("expected a boosts request");
            };
            Event::ChannelTools { chat, token, result: Err("offline".into()) }
        };
        boosts::open(&mut app, &chat);
        let modal = request();
        with_profile(&mut app, |app| boosts::open(app, &chat));
        let side = request();
        assert!(!app.profile_side.owns(&modal));
        assert!(app.profile_side.owns(&side));
        side_event(&mut app, side);
        let Event::ChannelTools { chat, token, .. } = modal else { unreachable!() };
        assert!(boosts::pending(&mut app.peer_info, chat, token).is_some());
    }

    #[test]
    fn switching_to_a_sender_does_not_keep_the_inbox_profile() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let mut chat = crate::app::test_dialog(-1_000_000_000_016);
        chat.direct_messages = true;
        app.direct_topics.chat = Some(chat.id);
        assert!(sync(&mut app, &chat));
        app.direct_topics.selected = Some(42);
        assert!(!sync(&mut app, &chat));
        assert!(app.profile_side.profile.is_none());
        app.direct_topics.selected = None;
        assert!(sync(&mut app, &chat));
        assert_eq!(
            app.profile_side.profile.as_ref().unwrap().chat,
            Some(chat.id)
        );
    }
}

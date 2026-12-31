// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use grammers_session::storages::ErasedSession;
use grammers_session::types::{ChannelState, PeerId, PeerInfo, UpdateState, UpdatesState};
use grammers_session::updates::{
    MessageBoxes, PrematureEndReason, State, UpdateAndPeers, UpdatesLike,
};
use grammers_tl_types::{self as tl, Deserializable};
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, timeout, timeout_at};
use tracing::{info, trace, warn};

use crate::{InvocationError, SenderPoolHandle, UpdatesConfiguration};

// See https://core.telegram.org/method/updates.getChannelDifference.
const BOT_CHANNEL_DIFF_LIMIT: i32 = 100000;
const USER_CHANNEL_DIFF_LIMIT: i32 = 100;
const ACTIVE_CHANNEL_INTERVAL: Duration = Duration::from_secs(1);
const CHANNEL_RETRY_INTERVAL: Duration = Duration::from_secs(5);
const CHANNEL_REQUEST_TIMEOUT: Duration = Duration::from_secs(8);

pub struct UpdatesReceiver {
    handle: SenderPoolHandle,
    session: Arc<ErasedSession>,
    message_box: MessageBoxes,
    updates: mpsc::Receiver<UpdatesLike>,
    buffer: VecDeque<UpdateAndPeers>,
    should_get_state: bool,
    active_channel: Option<watch::Receiver<Vec<i64>>>,
    active_poll: HashMap<i64, Instant>,
    channel_backoff_until: Option<Instant>,
}

async fn prepare_channel_difference(
    mut request: tl::functions::updates::GetChannelDifference,
    session: Arc<ErasedSession>,
    message_box: &mut MessageBoxes,
) -> Result<
    Option<tl::functions::updates::GetChannelDifference>,
    Box<dyn std::error::Error + Send + Sync>,
> {
    let id = match &request.channel {
        tl::enums::InputChannel::Channel(channel) => PeerId::channel_unchecked(channel.channel_id),
        _ => unreachable!(),
    };

    if let Some(PeerInfo::Channel {
        id,
        auth: Some(auth),
        ..
    }) = session.peer(id).await?
    {
        request.channel = tl::enums::InputChannel::Channel(tl::types::InputChannel {
            channel_id: id,
            access_hash: auth.hash(),
        });
        request.limit = if session
            .peer(PeerId::self_user())
            .await?
            .map(|user| match user {
                PeerInfo::User { bot, .. } => bot.unwrap_or(false),
                _ => false,
            })
            .unwrap_or(false)
        {
            BOT_CHANNEL_DIFF_LIMIT
        } else {
            USER_CHANNEL_DIFF_LIMIT
        };
        trace!(?request, "requesting");
        Ok(Some(request))
    } else {
        warn!(
            channel_id = ?id,
            "cannot getChannelDifference as we're missing its hash",
        );
        message_box.end_channel_difference(PrematureEndReason::Banned);
        Ok(None)
    }
}

impl UpdatesReceiver {
    pub async fn create(
        handle: SenderPoolHandle,
        session: Arc<ErasedSession>,
        updates: mpsc::Receiver<UpdatesLike>,
        configuration: UpdatesConfiguration,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let message_box = if configuration.catch_up {
            let mut state = session.updates_state().await?;
            if configuration.active_channel.is_some() {
                // Loading these into MessageBoxes schedules a separate catch-up RPC for each
                // stored channel before any socket updates can be delivered.
                state.channels.clear();
            }
            MessageBoxes::load(state)
        } else {
            // If the user doesn't want to bother with catching up on previous update, start with
            // pristine state instead.
            MessageBoxes::new()
        };
        // Don't bother getting pristine update state if we're not logged in.
        let should_get_state =
            message_box.is_empty() && session.peer(PeerId::self_user()).await?.is_some();

        Ok(UpdatesReceiver {
            handle,
            session,
            message_box,
            updates,
            buffer: VecDeque::new(),
            should_get_state,
            active_channel: configuration.active_channel,
            active_poll: HashMap::new(),
            channel_backoff_until: None,
        })
    }

    /// Pops an updates from the queue, waiting for an updates to arrive first if the queue is empty.
    pub async fn next(
        &mut self,
    ) -> Result<
        (
            Vec<(tl::enums::Update, State)>,
            Vec<tl::enums::User>,
            Vec<tl::enums::Chat>,
        ),
        InvocationError,
    > {
        let session = self.session.clone();

        if self.should_get_state {
            self.should_get_state = false;
            match self.invoke(&tl::functions::updates::GetState {}).await {
                Ok(tl::enums::updates::State::State(state)) => {
                    let channels = session.updates_state().await?.channels;
                    session
                        .clone()
                        .set_update_state(UpdateState::All(UpdatesState {
                            pts: state.pts,
                            qts: state.qts,
                            date: state.date,
                            seq: state.seq,
                            channels,
                        }))
                        .await?;
                    self.message_box.set_state(state);
                }
                Err(_err) => {
                    // The account may no longer actually be logged in, or it can rarely fail.
                    // `message_box` will try to correct its state as updates arrive.
                }
            }
        }

        loop {
            if let Some(update) = self.buffer.pop_front() {
                return Ok(update);
            }
            if let Some(active) = &mut self.active_channel
                && (active.has_changed().unwrap_or(false)
                    || (self.active_poll.is_empty() && !active.borrow().is_empty()))
            {
                let channels = active.borrow_and_update().clone();
                self.activate_channels(channels).await?;
            }
            let (deadline, get_diff, get_channel_diff) = {
                let deadline = self.message_box.check_deadlines();
                let get_diff = self.message_box.get_difference();
                if get_diff.is_none()
                    && let Some((&channel, &due)) = self.active_poll.iter().min_by_key(|(_, t)| **t)
                    && due <= Instant::now()
                {
                    self.schedule_channel_poll(channel).await?;
                }
                (
                    deadline,
                    get_diff,
                    if self
                        .channel_backoff_until
                        .is_none_or(|until| until <= Instant::now())
                        && let Some(request) = self.message_box.get_channel_difference()
                    {
                        prepare_channel_difference(request, session.clone(), &mut self.message_box)
                            .await?
                    } else {
                        None
                    },
                )
            };

            if let Some(request) = get_diff {
                let mut response = self.invoke(&request).await?;
                if let tl::enums::updates::Difference::Difference(difference) = &mut response {
                    self.prepare_channel_signals(&mut difference.other_updates)
                        .await?;
                } else if let tl::enums::updates::Difference::Slice(difference) = &mut response {
                    self.prepare_channel_signals(&mut difference.other_updates)
                        .await?;
                }
                let full_gap = matches!(response, tl::enums::updates::Difference::TooLong(_));
                let (updates, users, chats) = self.message_box.apply_difference(response);
                if full_gap && self.active_channel.is_some() {
                    let mut updates = updates;
                    let state = self.message_box.session_state();
                    updates.push((
                        tl::enums::Update::PtsChanged,
                        State {
                            seq: state.seq,
                            date: state.date,
                            message_box: None,
                        },
                    ));
                    self.extend_update_queue(updates, users, chats);
                } else {
                    self.extend_update_queue(updates, users, chats);
                }
                continue;
            }

            if let Some(request) = get_channel_diff {
                let tl::enums::InputChannel::Channel(input) = &request.channel else {
                    unreachable!()
                };
                let channel = input.channel_id;
                let maybe_response = self.invoke_channel(&request).await;

                let response = match maybe_response {
                    Ok(r) => r,
                    Err(e) if e.is("CHANNEL_PRIVATE") => {
                        info!(
                            ?request,
                            "Account is now banned so we can no longer fetch updates with request",
                        );
                        {
                            self.message_box
                                .end_channel_difference(PrematureEndReason::Banned);
                        }
                        self.defer_active_poll(channel, Duration::from_secs(60));
                        continue;
                    }
                    Err(InvocationError::Rpc(error)) if error.name.starts_with("FLOOD_") => {
                        let delay = Duration::from_secs(u64::from(error.value.unwrap_or(5).max(1)));
                        self.message_box
                            .end_channel_difference(PrematureEndReason::TemporaryServerIssues);
                        self.defer_active_poll(channel, delay);
                        self.channel_backoff_until = Some(Instant::now() + delay);
                        continue;
                    }
                    Err(error)
                        if matches!(&error, InvocationError::Io(_))
                            || matches!(&error, InvocationError::Rpc(rpc) if rpc.code == 500)
                            || error.is("PERSISTENT_TIMESTAMP_OUTDATED") =>
                    {
                        trace!(%error, channel, "channel difference temporarily unavailable");
                        self.message_box
                            .end_channel_difference(PrematureEndReason::TemporaryServerIssues);
                        self.defer_active_poll(channel, CHANNEL_RETRY_INTERVAL);
                        continue;
                    }
                    Err(e) => return Err(e),
                };

                let (mut response, gap) = match response {
                    tl::enums::updates::ChannelDifference::TooLong(long) => {
                        let pts = match &long.dialog {
                            tl::enums::Dialog::Dialog(dialog) => dialog.pts,
                            _ => None,
                        };
                        // The snapshot may be disjoint from locally loaded history. Tell the
                        // history view to reconcile it as a page, rather than append it as pushes.
                        (
                            tl::types::updates::ChannelDifference {
                                r#final: long.r#final || pts.is_none(),
                                pts: pts.unwrap_or(request.pts),
                                timeout: long.timeout,
                                new_messages: Vec::new(),
                                other_updates: Vec::new(),
                                chats: long.chats,
                                users: long.users,
                            }
                            .into(),
                            true,
                        )
                    }
                    response => (response, false),
                };
                // Only the watched channel uses the server's short-poll interval. Without
                // taking it here, MessageBoxes also re-polls every repaired background channel.
                let (timeout, new_messages) = match &mut response {
                    tl::enums::updates::ChannelDifference::Empty(diff) => (&mut diff.timeout, 0),
                    tl::enums::updates::ChannelDifference::Difference(diff) => {
                        (&mut diff.timeout, diff.new_messages.len())
                    }
                    tl::enums::updates::ChannelDifference::TooLong(_) => unreachable!(),
                };
                let timeout = if self.active_channel.is_some() {
                    timeout.take()
                } else {
                    *timeout
                };
                self.defer_active_poll(
                    channel,
                    timeout
                        .filter(|seconds| *seconds > 0)
                        .map_or(ACTIVE_CHANNEL_INTERVAL, |seconds| {
                            Duration::from_secs(seconds as u64)
                        }),
                );
                let (mut updates, users, chats) =
                    self.message_box.apply_channel_difference(response);
                // Like AyuGram, add messages before applying reads, edits and deletions.
                updates.rotate_right(new_messages);
                trace!(channel, new_messages, "applied channel difference");
                if gap {
                    let state = self.message_box.session_state();
                    updates.push((
                        tl::types::UpdateChannelTooLong {
                            channel_id: channel,
                            pts: None,
                        }
                        .into(),
                        State {
                            seq: state.seq,
                            date: state.date,
                            message_box: None,
                        },
                    ));
                }
                self.extend_update_queue(updates, users, chats);
                continue;
            }

            let now = Instant::now();
            let socket_deadline = self
                .channel_backoff_until
                .filter(|until| *until > now && deadline <= now.into_std())
                .unwrap_or_else(|| Instant::from_std(deadline));
            let deadline = self
                .active_poll
                .values()
                .copied()
                .chain(self.channel_backoff_until.filter(|until| *until > now))
                .fold(socket_deadline, Instant::min);
            tokio::select! {
                update = timeout_at(deadline, self.updates.recv()) => match update {
                    Ok(Some(updates)) => self.process_socket_updates(updates).await?,
                    Ok(None) => break Err(InvocationError::Dropped("updates channel was closed")),
                    Err(_) => {}
                },
                changed = async { self.active_channel.as_mut().unwrap().changed().await }, if self.active_channel.is_some() => {
                    if changed.is_err() {
                        self.active_channel = None;
                        self.active_poll.clear();
                    } else if let Some(active) = &mut self.active_channel {
                        let channels = active.borrow_and_update().clone();
                        self.activate_channels(channels).await?;
                    }
                }
            }
        }
    }

    /// Synchronize the updates state to the session.
    ///
    /// This is **not** automatically done on drop.
    pub async fn sync_update_state(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if self.message_box.is_empty() {
            return Ok(());
        }
        let mut state = self.message_box.session_state();
        if self.active_channel.is_some() {
            let mut channels = self
                .session
                .updates_state()
                .await?
                .channels
                .into_iter()
                .map(|channel| (channel.id, channel.pts))
                .collect::<HashMap<_, _>>();
            channels.extend(
                state
                    .channels
                    .into_iter()
                    .map(|channel| (channel.id, channel.pts)),
            );
            state.channels = channels
                .into_iter()
                .map(|(id, pts)| ChannelState { id, pts })
                .collect();
        }
        self.session
            .clone()
            .set_update_state(UpdateState::All(state))
            .await?;
        Ok(())
    }

    async fn invoke<R: tl::RemoteCall>(&self, request: &R) -> Result<R::Return, InvocationError> {
        let dc_id = self.session.clone().home_dc_id()?;
        self.handle
            .do_invoke_in_dc(dc_id, request.to_bytes())
            .await
            .and_then(|body| R::Return::from_bytes(&body).map_err(|e| e.into()))
    }

    async fn invoke_channel<R: tl::RemoteCall>(
        &self,
        request: &R,
    ) -> Result<R::Return, InvocationError> {
        // Sleeping for flood waits in the shared retry policy also stalls socket updates.
        let dc_id = self.session.home_dc_id()?;
        let body = match timeout(
            CHANNEL_REQUEST_TIMEOUT,
            self.handle.raw_invoke_in_dc(dc_id, request.to_bytes()),
        )
        .await
        {
            Ok(response) => response?,
            Err(_) => return Err(std::io::Error::from(std::io::ErrorKind::TimedOut).into()),
        };
        R::Return::from_bytes(&body).map_err(Into::into)
    }

    async fn process_socket_updates(
        &mut self,
        mut updates: UpdatesLike,
    ) -> Result<(), InvocationError> {
        if self.active_channel.is_some() {
            let payload = match &mut updates {
                UpdatesLike::Updates(payload) => Some(payload),
                UpdatesLike::InvitedUsers(reply) => Some(&mut reply.updates),
                UpdatesLike::ChatInviteJoinResult(reply) => Some(&mut reply.updates),
                _ => None,
            };
            match payload {
                Some(tl::enums::Updates::UpdateShort(short)) => {
                    if !self.prepare_channel_signal(&mut short.update).await? {
                        return Ok(());
                    }
                }
                Some(tl::enums::Updates::Updates(data)) => {
                    self.prepare_channel_signals(&mut data.updates).await?
                }
                Some(tl::enums::Updates::Combined(data)) => {
                    self.prepare_channel_signals(&mut data.updates).await?
                }
                _ => {}
            }
        }
        if let Ok((updates, users, chats)) = self.message_box.process_updates(updates) {
            if tracing::enabled!(tracing::Level::TRACE) {
                let new_messages = updates
                    .iter()
                    .filter(|(update, _)| {
                        matches!(
                            update,
                            tl::enums::Update::NewMessage(_)
                                | tl::enums::Update::NewChannelMessage(_)
                        )
                    })
                    .count();
                if new_messages != 0 {
                    trace!(new_messages, "received live messages from MTProto");
                }
            }
            self.extend_update_queue(updates, users, chats);
        }
        Ok(())
    }

    async fn prepare_channel_signals(
        &mut self,
        updates: &mut Vec<tl::enums::Update>,
    ) -> Result<(), InvocationError> {
        if self.active_channel.is_none()
            || !updates
                .iter()
                .any(|update| matches!(update, tl::enums::Update::ChannelTooLong(_)))
        {
            return Ok(());
        }
        let mut retained = Vec::with_capacity(updates.len());
        for mut update in std::mem::take(updates) {
            if self.prepare_channel_signal(&mut update).await? {
                retained.push(update);
            }
        }
        *updates = retained;
        Ok(())
    }

    async fn prepare_channel_signal(
        &mut self,
        update: &mut tl::enums::Update,
    ) -> Result<bool, InvocationError> {
        let tl::enums::Update::ChannelTooLong(signal) = update else {
            return Ok(true);
        };
        let Some(pts) = self.channel_checkpoint(signal.channel_id).await? else {
            return Ok(false);
        };
        if signal.pts.is_some_and(|server_pts| server_pts <= pts) {
            return Ok(false);
        }
        // The advertised PTS is the server head, not our last applied update.
        signal.pts = None;
        Ok(true)
    }

    async fn channel_checkpoint(&mut self, channel: i64) -> Result<Option<i32>, InvocationError> {
        if let Some(state) = self
            .message_box
            .session_state()
            .channels
            .into_iter()
            .find(|state| state.id == channel)
        {
            return Ok(Some(state.pts));
        }
        let persisted = self
            .session
            .updates_state()
            .await?
            .channels
            .into_iter()
            .find(|state| state.id == channel);
        if let Some(state) = persisted {
            self.message_box.try_set_channel_state(channel, state.pts);
            return Ok(Some(state.pts));
        }
        Ok(None)
    }

    async fn schedule_channel_poll(&mut self, channel: i64) -> Result<(), InvocationError> {
        self.defer_active_poll(channel, ACTIVE_CHANNEL_INTERVAL);
        if let Some(until) = self.channel_backoff_until.filter(|until| *until > Instant::now()) {
            self.active_poll.insert(channel, until);
            return Ok(());
        }
        if self.channel_checkpoint(channel).await?.is_none() {
            let id = PeerId::channel_unchecked(channel);
            let Some(peer) = self.session.peer_ref(id).await? else {
                self.defer_active_poll(channel, CHANNEL_RETRY_INTERVAL);
                return Ok(());
            };
            let request = tl::functions::channels::GetFullChannel {
                channel: peer.into(),
            };
            match self.invoke_channel(&request).await {
                Ok(tl::enums::messages::ChatFull::Full(full)) => {
                    let tl::enums::ChatFull::ChannelFull(full) = full.full_chat else {
                        self.defer_active_poll(channel, Duration::from_secs(60));
                        return Ok(());
                    };
                    self.message_box.try_set_channel_state(channel, full.pts);
                }
                Err(InvocationError::Rpc(error)) if error.name.starts_with("FLOOD_") => {
                    let delay = Duration::from_secs(u64::from(error.value.unwrap_or(5).max(1)));
                    self.defer_active_poll(channel, delay);
                    self.channel_backoff_until = Some(Instant::now() + delay);
                    return Ok(());
                }
                Err(error) => {
                    trace!(%error, channel, "could not load initial channel checkpoint");
                    self.defer_active_poll(channel, Duration::from_secs(30));
                    return Ok(());
                }
            }
        }
        let signal = tl::types::UpdateChannelTooLong {
            channel_id: channel,
            pts: None,
        };
        let _ = self.message_box.process_updates(UpdatesLike::Updates(
            tl::enums::Updates::UpdateShort(tl::types::UpdateShort {
                update: signal.into(),
                date: 0,
            }),
        ));
        Ok(())
    }

    async fn activate_channels(&mut self, channels: Vec<i64>) -> Result<(), InvocationError> {
        // Preserve the independent server timeout for every still-visible peer.
        // Opening or closing a window must not restart any other peer's timer.
        self.active_poll.retain(|id, _| channels.contains(id));
        for channel in channels {
            if !self.active_poll.contains_key(&channel) {
                self.channel_checkpoint(channel).await?;
                self.active_poll.insert(channel, Instant::now() + ACTIVE_CHANNEL_INTERVAL);
            }
        }
        Ok(())
    }

    fn defer_active_poll(&mut self, channel: i64, delay: Duration) {
        if let Some(due) = self.active_poll.get_mut(&channel) {
            *due = Instant::now() + delay;
        }
    }

    fn extend_update_queue(
        &mut self,
        updates: Vec<(tl::enums::Update, State)>,
        users: Vec<tl::enums::User>,
        chats: Vec<tl::enums::Chat>,
    ) {
        self.buffer.push_back((updates, users, chats));
    }
}

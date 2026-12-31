use crate::compose::model::{ComposerMode, Draft};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DraftKind {
    Local,
    LocalEdit,
    Cloud,
    Scheduled,
    ScheduledEdit,
}

impl DraftKind {
    pub fn is_cloud(self) -> bool {
        self == Self::Cloud
    }

    pub fn is_edit(self) -> bool {
        matches!(self, Self::LocalEdit | Self::ScheduledEdit)
    }

    pub fn is_local(self) -> bool {
        matches!(self, Self::Local | Self::LocalEdit)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DraftKey {
    pub account_id: i64,
    pub peer_id: i64,
    pub topic_root_id: Option<i32>,
    pub monoforum_peer_id: Option<i64>,
    pub kind: DraftKind,
}

impl DraftKey {
    pub fn local(
        account_id: i64,
        peer_id: i64,
        topic_root_id: Option<i32>,
        monoforum_peer_id: Option<i64>,
    ) -> Self {
        Self::thread(
            account_id,
            peer_id,
            topic_root_id,
            monoforum_peer_id,
            DraftKind::Local,
        )
    }

    pub fn edit(
        account_id: i64,
        peer_id: i64,
        topic_root_id: Option<i32>,
        monoforum_peer_id: Option<i64>,
    ) -> Self {
        Self::thread(
            account_id,
            peer_id,
            topic_root_id,
            monoforum_peer_id,
            DraftKind::LocalEdit,
        )
    }

    pub fn cloud(
        account_id: i64,
        peer_id: i64,
        topic_root_id: Option<i32>,
        monoforum_peer_id: Option<i64>,
    ) -> Self {
        Self::thread(
            account_id,
            peer_id,
            topic_root_id,
            monoforum_peer_id,
            DraftKind::Cloud,
        )
    }

    pub fn scheduled(account_id: i64, peer_id: i64, edit: bool) -> Self {
        Self {
            account_id,
            peer_id,
            topic_root_id: None,
            monoforum_peer_id: None,
            kind: if edit {
                DraftKind::ScheduledEdit
            } else {
                DraftKind::Scheduled
            },
        }
    }

    fn thread(
        account_id: i64,
        peer_id: i64,
        topic_root_id: Option<i32>,
        monoforum_peer_id: Option<i64>,
        kind: DraftKind,
    ) -> Self {
        Self {
            account_id,
            peer_id,
            topic_root_id,
            monoforum_peer_id,
            kind,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct DraftState {
    pub local: Option<Draft>,
    pub edit: Option<Draft>,
    pub cloud: Option<Draft>,
    pub pending_cloud_saves: u32,
    pub accept_cloud_after: i64,
}

impl DraftState {
    pub fn effective(&self) -> Option<&Draft> {
        self.edit.as_ref().or(self.local.as_ref())
    }

    pub fn set_local(&mut self, draft: Option<Draft>) {
        self.local = draft.filter(|draft| !draft.is_null());
    }

    pub fn set_edit(&mut self, draft: Option<Draft>) {
        self.edit = draft.filter(|draft| !draft.is_null());
    }

    pub fn begin_cloud_save(&mut self) {
        self.pending_cloud_saves = self.pending_cloud_saves.saturating_add(1);
    }

    pub fn finish_cloud_save(&mut self, saved_at: i64, grace_seconds: i64) {
        self.pending_cloud_saves = self.pending_cloud_saves.saturating_sub(1);
        let until = saved_at.saturating_add(grace_seconds.max(0));
        self.accept_cloud_after = self.accept_cloud_after.max(until);
    }

    pub fn should_accept_cloud(&self, date: i64) -> bool {
        self.pending_cloud_saves == 0 && date >= self.accept_cloud_after
    }

    pub fn accept_cloud(&mut self, mut draft: Draft) -> bool {
        if !self.should_accept_cloud(draft.date) {
            return false;
        }
        draft.mode = ComposerMode::Normal;
        draft.save_request_id = None;
        if draft.is_null() {
            self.cloud = None;
            self.local = None;
        } else {
            self.local = Some(draft.clone());
            self.cloud = Some(draft);
        }
        true
    }

    pub fn clear_cloud(&mut self, date: i64) -> bool {
        if !self.should_accept_cloud(date) {
            return false;
        }
        self.cloud = None;
        self.local = None;
        true
    }

    pub fn cloud_save_needed(&self) -> bool {
        drafts_differ(self.local.as_ref(), self.cloud.as_ref())
    }

    pub fn clear_after_send(&mut self) {
        self.local = None;
        self.cloud = None;
    }
}

pub trait DraftStorage {
    type Error;

    fn load(&self, key: &DraftKey) -> Result<Option<Draft>, Self::Error>;
    fn save(&self, key: &DraftKey, draft: &Draft) -> Result<(), Self::Error>;
    fn remove(&self, key: &DraftKey) -> Result<(), Self::Error>;
}

fn drafts_differ(local: Option<&Draft>, cloud: Option<&Draft>) -> bool {
    match (local, cloud) {
        (None, None) => false,
        (Some(local), Some(cloud)) if local.is_null() && cloud.is_null() => false,
        (Some(local), Some(cloud)) => !local.cloud_equivalent(cloud),
        (Some(draft), None) | (None, Some(draft)) => !draft.is_null(),
    }
}

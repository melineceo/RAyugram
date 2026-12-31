//! A user may hang up or mute while the worker is inside an MTProto request.
//! Do not drop native operations. Share only the user's intent and check it
//! before a side effect. Changes for a previous attempt never affect redial.
use super::{Action, Control, Kind, Stage, View};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use uuid::Uuid;

#[derive(Debug)]
pub struct Attempt {
    id: Uuid,
    cancelled: AtomicBool,
    muted: AtomicBool,
    camera: AtomicBool,
}

impl Attempt {
    pub fn new(muted: bool, camera: bool) -> Arc<Self> {
        Arc::new(Self {
            id: Uuid::new_v4(),
            cancelled: AtomicBool::new(false),
            muted: AtomicBool::new(muted),
            camera: AtomicBool::new(camera),
        })
    }
    pub(super) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
    pub(super) fn media(&self) -> (bool, bool) {
        if self.cancelled() { return (true, false); }
        (self.muted.load(Ordering::Acquire), self.camera.load(Ordering::Acquire))
    }
}

impl View {
    pub fn token(&self) -> Uuid {
        self.attempt.id
    }
    pub fn request(&mut self, video:bool) {
        self.kind = Kind::Direct { incoming: false, video };
        self.stage = Stage::Requesting;
        self.started = None;
        self.camera = video;
        self.sharing = false;
        self.fingerprint.clear();
        self.other_muted = false;
        self.error = None;
        self.attempt = Attempt::new(self.muted, video);
    }
    pub fn change(&self, command: Control) -> Action {
        // Ending a room for everyone is a separate, permission-checked RPC
        // that must reach the worker. Ordinary hangup also cancels in-flight joins.
        if let Control::Leave { end_for_all } = &command
            && (self.direct() || !end_for_all)
        {
            self.attempt.cancel();
        } else if self.direct() {
            match &command {
                Control::Muted(on) => self.attempt.muted.store(*on, Ordering::Release),
                Control::Camera(on) => self.attempt.camera.store(*on, Ordering::Release),
                Control::Share(Some(_)) => self.attempt.camera.store(false, Ordering::Release),
                _ => {}
            }
        }
        Action::Change(self.token(), command)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_request_cannot_open_devices_or_cancel_a_redial() {
        let mut v = View::preview(7, "Example".into());
        v.request(true);
        let first = v.clone();
        assert_eq!(first.attempt.media(), (false,true));
        v.change(Control::Muted(true));
        assert_eq!(first.attempt.media(), (true,true));
        v.change(Control::Leave{end_for_all:false});
        v.change(Control::Muted(false));
        assert!(first.attempt.cancelled());
        assert_eq!(first.attempt.media(), (true,false));
        v.request(false);
        first.change(Control::Leave{end_for_all:false});
        assert_ne!(v.token(), first.token());
        assert!(!v.attempt.cancelled());
        assert_eq!(v.attempt.media(), (false,false));
    }
}

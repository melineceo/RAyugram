use super::Document;
use serde::{Deserialize, Serialize};
use std::hash::{BuildHasher, RandomState};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(super) enum Order {
    #[default]
    Normal,
    Reverse,
    Shuffle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(super) enum Repeat {
    #[default]
    None,
    One,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Preferences {
    pub(in crate::ui) volume: u8,
    pub(in crate::ui) muted: bool,
    pub(in crate::ui) voice_rate: u8,
    pub(in crate::ui) last_voice_rate: u8,
    pub(super) audio_rate: u8,
    pub(super) last_audio_rate: u8,
    pub(super) last_volume: u8,
    pub(in crate::ui) float_column: u8,
    pub(in crate::ui) float_corner: u8,
    pub(super) order: Order,
    pub(super) repeat: Repeat,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            volume: 100,
            muted: false,
            voice_rate: 10,
            last_voice_rate: 20,
            audio_rate: 10,
            last_audio_rate: 20,
            last_volume: 100,
            float_column: 1,
            float_corner: 1,
            order: Order::Normal,
            repeat: Repeat::None,
        }
    }
}
impl Preferences {
    pub(super) fn song_rate(self, duration: i32) -> f32 {
        if duration >= 60 {
            f32::from(self.audio_rate.clamp(5, 25)) / 10.
        } else {
            1.
        }
    }
    pub(super) fn change_volume(&mut self, level: u8) {
        if self.volume > 0 {
            self.last_volume = self.volume.min(100);
        }
        self.volume = level.min(100);
        self.muted = self.volume == 0;
        if !self.muted {
            self.last_volume = self.volume;
        }
    }
    pub(super) fn toggle_volume(&mut self) {
        if self.volume == 0 {
            self.change_volume(self.last_volume.clamp(1, 100));
        } else {
            self.muted = !self.muted;
            self.last_volume = self.volume.min(100);
        }
    }
    pub(crate) fn voice_parameters(self) -> (u8, u8) {
        (
            self.voice_rate.clamp(5, 25),
            if self.muted { 0 } else { self.volume.min(100) },
        )
    }

    pub(in crate::ui) fn level(self) -> f32 {
        f32::from(self.volume.min(100)) / 100.
    }
    pub(super) fn cycle(&mut self) {
        self.repeat = match self.repeat {
            Repeat::None => Repeat::One,
            Repeat::One => Repeat::All,
            Repeat::All => Repeat::None,
        };
    }
}

#[derive(Default)]
pub(super) struct Queue {
    pub(super) peer: i64,
    tracks: Vec<Document>,
    selected: usize,
    shuffled: Vec<usize>,
}
impl Queue {
    pub(super) fn new(peer: i64, tracks: Vec<Document>, id: i64) -> Self {
        let Some(selected) = tracks.iter().position(|d| d.id() == id) else {
            return Self::default();
        };
        Self::at(peer, tracks, selected)
    }
    pub(super) fn at(peer: i64, tracks: Vec<Document>, selected: usize) -> Self {
        if selected >= tracks.len() {
            return Self::default();
        }
        let mut queue = Self {
            peer,
            tracks,
            selected,
            shuffled: Vec::new(),
        };
        queue.shuffle();
        queue
    }
    pub(super) fn refresh_tracks(&mut self, queue: Self) {
        debug_assert_eq!(
            (self.peer, self.len(), self.selected),
            (queue.peer, queue.len(), queue.selected)
        );
        self.tracks = queue.tracks;
    }
    pub(super) fn select_index(&mut self, index: usize) {
        if index < self.len() {
            self.selected = index;
        }
    }
    pub(super) fn select(&mut self, id: i64) -> bool {
        let Some(at) = self.tracks.iter().position(|doc| doc.id() == id) else {
            return false;
        };
        self.selected = at;
        true
    }
    pub(super) fn shuffle(&mut self) {
        // Build a single permutation for the queue, so Previous undoes Next,
        // and every track is heard before a repeated cycle.
        self.shuffled = (0..self.tracks.len()).collect();
        let seed = RandomState::new();
        self.shuffled
            .sort_unstable_by_key(|i| (*i != self.selected, seed.hash_one(self.tracks[*i].id())));
    }
    pub(super) fn replace(&mut self, tracks: &[Document]) -> bool {
        let Some(id) = self.current().map(|d| d.id()) else {
            return false;
        };
        let Some(selected) = tracks.iter().position(|d| d.id() == id) else {
            return false;
        };
        let append = tracks.len() >= self.tracks.len()
            && self
                .tracks
                .iter()
                .zip(tracks)
                .all(|(l, r)| l.id() == r.id());
        let old_len = self.tracks.len();
        self.tracks = tracks.to_vec();
        self.selected = selected;
        if append {
            self.shuffle_suffix(old_len);
        } else {
            self.shuffle();
        }
        true
    }
    pub(super) fn near_tail(&self, p: Preferences) -> bool {
        let i = if p.order == Order::Shuffle {
            self.shuffled
                .iter()
                .position(|v| *v == self.selected)
                .unwrap_or(0)
        } else {
            self.selected
        };
        i.saturating_add(4) >= self.len()
    }
    pub(super) fn extend(&mut self, tracks: Vec<Document>) {
        let old = self.len();
        let mut known = self
            .tracks
            .iter()
            .map(|d| d.id())
            .collect::<std::collections::HashSet<_>>();
        self.tracks
            .extend(tracks.into_iter().filter(|d| known.insert(d.id())));
        self.shuffle_suffix(old);
    }
    fn shuffle_suffix(&mut self, start: usize) {
        let seed = RandomState::new();
        let mut tail = (start..self.len()).collect::<Vec<_>>();
        tail.sort_unstable_by_key(|i| seed.hash_one(self.tracks[*i].id()));
        self.shuffled.extend(tail);
    }
    pub(super) fn rows(&self) -> &[Document] {
        &self.tracks
    }
    pub(super) fn selected(&self) -> usize {
        self.selected
    }
    pub(super) fn len(&self) -> usize {
        self.tracks.len()
    }
    pub(super) fn current(&self) -> Option<&Document> {
        self.tracks.get(self.selected)
    }
    pub(super) fn target(&self, next: bool, automatic: bool, p: Preferences) -> Option<usize> {
        let count = self.tracks.len();
        if count == 0 {
            return None;
        }
        if automatic && p.repeat == Repeat::One {
            return Some(self.selected);
        }
        let shuffle = p.order == Order::Shuffle;
        let index = if shuffle {
            self.shuffled.iter().position(|v| *v == self.selected)?
        } else {
            self.selected
        };
        let forward = next != (p.order == Order::Reverse);
        let pos = if forward && index + 1 < count {
            index + 1
        } else if !forward && index > 0 {
            index - 1
        } else if p.repeat == Repeat::All && (count > 1 || automatic) {
            if forward { 0 } else { count - 1 }
        } else {
            return None;
        };
        Some(if shuffle { self.shuffled[pos] } else { pos })
    }
    pub(super) fn step(&mut self, next: bool, automatic: bool, p: Preferences) -> bool {
        if let Some(target) = self.target(next, automatic, p) {
            self.selected = target;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_tl_types::types::DocumentEmpty;
    fn tracks() -> Vec<Document> {
        (1..=4).map(|id| DocumentEmpty { id }.into()).collect()
    }
    #[test]
    fn next_previous_repeat_and_shuffle_obey_manual_and_automatic_end() {
        let mut p = Preferences::default();
        let mut q = Queue::new(7, tracks(), 2);
        assert!(q.step(true, false, p));
        assert_eq!(q.current().unwrap().id(), 3);
        p.cycle();
        assert!(q.step(true, true, p));
        assert_eq!(q.current().unwrap().id(), 3);
        assert!(q.step(true, false, p));
        assert!(!q.step(true, false, p));
        p.cycle();
        assert!(q.step(true, true, p));
        assert_eq!(q.current().unwrap().id(), 1);
        p.order = Order::Reverse;
        assert!(q.step(true, false, p));
        assert_eq!(q.current().unwrap().id(), 4);
        p.order = Order::Shuffle;
        let mut seen = std::collections::HashSet::new();
        for _ in 0..4 {
            assert!(seen.insert(q.current().unwrap().id()));
            assert!(q.step(true, false, p));
        }
        assert_eq!(q.current().unwrap().id(), 4);
        q.step(false, false, p);
        q.step(true, false, p);
        assert_eq!(q.current().unwrap().id(), 4);
        assert!(q.replace(&tracks()[1..]));
        assert_eq!(q.current().unwrap().id(), 4);
        assert!(!q.replace(&tracks()[..2]));
    }
}

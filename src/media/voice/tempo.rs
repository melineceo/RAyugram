//! A mono voice clock in tenths of an input sample. At 1x we copy
//! samples unchanged. At other rates overlap aligned speech segments
//! (WSOLA) so the pitch is independent of speed. No locks, temporary
//! files, heap allocations or UI calls in the output callback.
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering::Relaxed};

pub(super) struct Controls {
    cursor: AtomicUsize,
    pub(super) rate: AtomicU8,
    pub(super) level: AtomicU8,
    end: usize,
}
impl Controls {
    pub(super) fn new(len: usize, rate: u8, level: u8) -> Self {
        Self {
            cursor: AtomicUsize::new(0),
            rate: AtomicU8::new(rate.clamp(5, 25)),
            level: AtomicU8::new(level.min(100)),
            end: len * 10,
        }
    }

    pub(super) fn progress(&self) -> f32 {
        self.cursor.load(Relaxed) as f32 / self.end.max(1) as f32
    }

    pub(super) fn seek(&self, ratio: f32) {
        let tick =
            ((self.end as f64 * f64::from(ratio.clamp(0., 1.))).round() as usize).min(self.end);
        self.cursor.store(tick, Relaxed);
    }
}

pub(super) struct Reader {
    hop: usize,
    overlap: usize,
    stride: usize,
    expected: usize,
    index: usize,
    previous: usize,
    phase: usize,
    rate: usize,
}

impl Reader {
    pub(super) fn new(hz: usize) -> Self {
        Self {
            hop: hz / 50,
            overlap: hz / 100,
            stride: (hz / 8000).max(1),
            expected: 0,
            index: 0,
            previous: 0,
            phase: 0,
            rate: 10,
        }
    }

    // Search a short window around the desired source time at 8 kHz,
    // then refine only the best match. Never scan the entire clip.
    fn align(&self, pcm: &[i16], target: usize) -> usize {
        let len = self.overlap;
        let prior = self.index;
        if prior == target || prior + len > pcm.len() || target + len > pcm.len() {
            return target;
        }
        let radius = len * 3 / 4;
        let min = target.saturating_sub(radius);
        let max = (target + radius).min(pcm.len() - len);
        let score = |start: usize| {
            let mut dot = 0_f64;
            let mut power = 1_f64;
            for i in (0..len).step_by(self.stride) {
                let x = f64::from(pcm[prior + i]);
                let y = f64::from(pcm[start + i]);
                dot += x * y;
                power += x * x + y * y;
            }
            (2. * dot / power) - (start.abs_diff(target) as f64 / radius.max(1) as f64) * 0.025
        };
        let mut best = target;
        let mut rank = score(best);
        for i in (min..=max).step_by(self.stride) {
            let value = score(i);
            if value > rank {
                best = i;
                rank = value;
            }
        }
        for i in best.saturating_sub(self.stride).max(min)..=(best + self.stride).min(max) {
            let value = score(i);
            if value > rank {
                best = i;
                rank = value;
            }
        }
        best
    }

    fn restart(&mut self, tick: usize, rate: usize) {
        self.rate = rate;
        self.index = tick / 10;
        self.previous = self.index;
        self.phase = 0;
    }

    fn sample(&mut self, pcm: &[i16], tick: usize, rate: usize) -> i16 {
        if self.rate == 10 && rate == 10 {
            return pcm[tick / 10];
        }
        if self.rate != rate {
            self.restart(tick, rate);
        }
        if self.phase >= self.hop {
            let next = self.align(pcm, tick / 10);
            self.previous = self.index;
            self.index = next;
            self.phase = 0;
        }
        let value = pcm.get(self.index).copied().unwrap_or_default();
        let sample = if self.phase < self.overlap && self.previous < pcm.len() {
            let k = self.phase as i32;
            let n = self.overlap as i32;
            ((i32::from(pcm[self.previous]) * (n - k) + i32::from(value) * k) / n) as i16
        } else {
            value
        };
        self.index += 1;
        self.previous += 1;
        self.phase += 1;
        sample
    }

    pub(super) fn write<T: Copy>(
        &mut self,
        frames: &mut [T],
        channels: usize,
        pcm: &[i16],
        controls: &Controls,
        repeat: bool,
        convert: impl Fn(i16) -> T,
    ) {
        let start = controls.cursor.load(Relaxed);
        let rate = usize::from(controls.rate.load(Relaxed).clamp(5, 25));
        let gain = i32::from(controls.level.load(Relaxed).min(100));
        if start != self.expected {
            self.restart(start, rate);
        }
        let mut tick = start;
        for frame in frames.chunks_mut(channels) {
            if tick >= controls.end {
                if !repeat || pcm.is_empty() {
                    frame.fill(convert(0));
                    continue;
                }
                tick = 0;
                self.restart(tick, rate);
            }
            let value = self.sample(pcm, tick, rate);
            frame.fill(convert((i32::from(value) * gain / 100) as i16));
            tick = (tick + rate).min(controls.end);
            if repeat && tick == controls.end {
                tick = 0;
                self.restart(0, rate);
            }
        }
        self.expected = tick;
        // A concurrent seek must win over an in-flight callback.
        let _ = controls
            .cursor
            .compare_exchange(start, tick, Relaxed, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mono_stereo_seek_gain_silence_eof_and_loop_boundaries() {
        let mut reader = Reader::new(48000);
        let data = [i16::MIN, 6, 10, i16::MAX];
        let control = Controls::new(4, 10, 100);
        let mut buf = [0; 6];
        reader.write(&mut buf, 2, &data, &control, false, |v| v);
        assert_eq!(buf, [i16::MIN, i16::MIN, 6, 6, 10, 10]);
        assert_eq!(control.progress(), 0.75);
        control.seek(0.25);
        control.level.store(50, Relaxed);
        reader.write(&mut buf, 1, &data, &control, false, |v| v);
        assert_eq!(buf, [3, 5, 16383, 0, 0, 0]);
        assert_eq!(control.progress(), 1.);
        control.level.store(0, Relaxed);
        control.seek(-1.);
        reader.write(&mut buf, 1, &data, &control, true, |v| v);
        assert_eq!(buf, [0; 6]);
        assert_eq!(control.progress(), 0.5);
        control.seek(0.);
        control.level.store(100, Relaxed);
        reader.write(&mut buf, 1, &data, &control, true, |v| v);
        assert_eq!(buf, [i16::MIN, 6, 10, i16::MAX, i16::MIN, 6]);
        control.seek(2.);
        assert_eq!(control.progress(), 1.);
    }

    #[test]
    fn rate_changes_duration_preserving_pitch_and_seek_wins_callback_race() {
        let hz = 48000;
        let data = (0..hz)
            .map(|i| ((i as f32 * std::f32::consts::TAU * 220. / hz as f32).sin() * 5000.) as i16)
            .collect::<Vec<_>>();
        for rate in [5u8, 8, 10, 14, 20, 25] {
            let control = Controls::new(data.len(), rate, 100);
            let mut reader = Reader::new(hz);
            let mut out = vec![0_i16; (10 * hz).div_ceil(usize::from(rate))];
            for buf in out.chunks_mut(311) {
                reader.write(buf, 1, &data, &control, false, |v| v);
            }
            assert_eq!(control.progress(), 1.);
            let sample = &out[hz / 20..out.len() - hz / 20];
            let crossings = sample.windows(2).filter(|v| v[0] < 0 && v[1] >= 0).count();
            let pitch = crossings as f32 * hz as f32 / sample.len() as f32;
            assert!((pitch - 220.).abs() < 6., "rate {rate}, frequency {pitch}");
            control.seek(0.);
            reader.write(&mut out[..64], 1, &data, &control, false, |v| {
                control.seek(0.25);
                v
            });
            assert_eq!(control.progress(), 0.25);
            control.rate.store(10, Relaxed);
            reader.write(&mut out[..64], 1, &data, &control, false, |v| v);
            assert_eq!(out[..64], data[hz / 4..hz / 4 + 64]);
        }
    }
}

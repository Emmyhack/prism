//! Track and master meters (Task 8 contract item 9).
//!
//! The output thread publishes post-fader peak and RMS levels of each
//! rendered block through atomics; the UI reads snapshots about 30 times a
//! second and keeps peak holds with [`PeakHold`]. Levels describe the most
//! recently rendered block, which is ahead of what is audible by at most the
//! output ring's depth (about 85 ms).

use prism_audio::{BlockLevels, LoudnessLevels, MixLevels};
use std::sync::atomic::{AtomicI64, AtomicU32, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Tracks metered per session; later tracks are not metered.
pub const MAX_METERED_TRACKS: usize = 64;

/// How long a peak is held before it falls back to the current level.
pub const PEAK_HOLD: Duration = Duration::from_secs(1);

#[derive(Debug, Default)]
struct AtomicLevels([AtomicU32; 4]);

impl AtomicLevels {
    fn store(&self, levels: BlockLevels) {
        for (slot, value) in self.0.iter().zip([
            levels.peak_left,
            levels.peak_right,
            levels.rms_left,
            levels.rms_right,
        ]) {
            slot.store(value.to_bits(), Ordering::Relaxed);
        }
    }

    fn load(&self) -> BlockLevels {
        let value = |index: usize| f32::from_bits(self.0[index].load(Ordering::Relaxed));
        BlockLevels {
            peak_left: value(0),
            peak_right: value(1),
            rms_left: value(2),
            rms_right: value(3),
        }
    }
}

/// Levels shared between the output thread and the UI.
#[derive(Debug)]
pub struct MeterBank {
    tracks: Vec<AtomicLevels>,
    track_count: AtomicUsize,
    master: AtomicLevels,
    loudness: [AtomicU32; 5],
    track_loudness: Vec<[AtomicU32; 5]>,
    frame: AtomicI64,
}

/// Loudness readings as stored, momentary first.
fn loudness_bits(loudness: LoudnessLevels) -> [u32; 5] {
    [
        loudness.momentary,
        loudness.short_term,
        loudness.integrated,
        loudness.range,
        loudness.true_peak,
    ]
    .map(f32::to_bits)
}

fn load_loudness(slots: &[AtomicU32; 5]) -> LoudnessLevels {
    let value = |index: usize| f32::from_bits(slots[index].load(Ordering::Relaxed));
    LoudnessLevels {
        momentary: value(0),
        short_term: value(1),
        integrated: value(2),
        range: value(3),
        true_peak: value(4),
    }
}

fn silent_loudness() -> [AtomicU32; 5] {
    loudness_bits(LoudnessLevels::default()).map(AtomicU32::new)
}

impl Default for MeterBank {
    fn default() -> Self {
        Self {
            tracks: (0..MAX_METERED_TRACKS)
                .map(|_| AtomicLevels::default())
                .collect(),
            track_count: AtomicUsize::new(0),
            master: AtomicLevels::default(),
            loudness: silent_loudness(),
            track_loudness: (0..MAX_METERED_TRACKS).map(|_| silent_loudness()).collect(),
            frame: AtomicI64::new(0),
        }
    }
}

impl MeterBank {
    pub(crate) fn publish(
        &self,
        levels: &MixLevels,
        loudness: (LoudnessLevels, impl Iterator<Item = LoudnessLevels>),
        frame: i64,
    ) {
        let count = levels.tracks.len().min(MAX_METERED_TRACKS);
        for (slot, track) in self.tracks.iter().zip(&levels.tracks) {
            slot.store(*track);
        }
        self.track_count.store(count, Ordering::Relaxed);
        self.master.store(levels.master);
        self.publish_loudness(loudness.0, loudness.1);
        self.frame.store(frame, Ordering::Release);
    }

    /// Replaces the loudness readings alone, as after a reset: the
    /// output's, then each plan track's in plan order.
    pub(crate) fn publish_loudness(
        &self,
        loudness: LoudnessLevels,
        tracks: impl Iterator<Item = LoudnessLevels>,
    ) {
        let store = |slots: &[AtomicU32; 5], levels: LoudnessLevels| {
            for (slot, bits) in slots.iter().zip(loudness_bits(levels)) {
                slot.store(bits, Ordering::Relaxed);
            }
        };
        store(&self.loudness, loudness);
        for (slots, levels) in self.track_loudness.iter().zip(tracks) {
            store(slots, levels);
        }
    }

    /// The latest published levels.
    #[must_use]
    pub fn snapshot(&self) -> MeterSnapshot {
        let frame = self.frame.load(Ordering::Acquire);
        let count = self.track_count.load(Ordering::Relaxed);
        MeterSnapshot {
            frame,
            tracks: self.tracks[..count]
                .iter()
                .map(AtomicLevels::load)
                .collect(),
            master: self.master.load(),
            loudness: load_loudness(&self.loudness),
            track_loudness: self.track_loudness[..count]
                .iter()
                .map(load_loudness)
                .collect(),
        }
    }
}

/// Levels of one rendered block.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeterSnapshot {
    /// Timeline frame at the start of the measured block.
    pub frame: i64,
    /// Post-fader levels of each audible plan track, in plan order.
    pub tracks: Vec<BlockLevels>,
    /// Master bus levels.
    pub master: BlockLevels,
    /// Loudness of the output since playback started or last sought.
    pub loudness: LoudnessLevels,
    /// Loudness of each audible plan track after its fader and pan, in
    /// plan order, since playback started or last sought.
    pub track_loudness: Vec<LoudnessLevels>,
}

/// Holds the highest peak for [`PEAK_HOLD`], then follows the level down.
#[derive(Clone, Copy, Debug, Default)]
pub struct PeakHold {
    value: f32,
    since: Option<Instant>,
}

impl PeakHold {
    /// Feeds a new peak observed at `now` and returns the held peak.
    pub fn update(&mut self, peak: f32, now: Instant) -> f32 {
        let expired = self
            .since
            .is_none_or(|since| now.saturating_duration_since(since) >= PEAK_HOLD);
        if peak >= self.value || expired {
            self.value = peak;
            self.since = Some(now);
        }
        self.value
    }
}

#[cfg(test)]
mod tests {
    use super::{MeterBank, PEAK_HOLD, PeakHold};
    use prism_audio::{BlockLevels, LoudnessLevels, MixLevels};
    use std::time::{Duration, Instant};

    #[test]
    fn publishes_track_and_master_levels() {
        let bank = MeterBank::default();
        let track = BlockLevels {
            peak_left: 0.5,
            peak_right: 0.25,
            rms_left: 0.3,
            rms_right: 0.1,
        };
        bank.publish(
            &MixLevels {
                tracks: vec![track, BlockLevels::default()],
                master: track,
            },
            (
                LoudnessLevels {
                    momentary: -18.0,
                    short_term: -19.5,
                    integrated: -21.25,
                    range: 6.5,
                    true_peak: -0.75,
                },
                [LoudnessLevels {
                    short_term: -24.0,
                    ..LoudnessLevels::default()
                }]
                .into_iter(),
            ),
            4_096,
        );
        let snapshot = bank.snapshot();
        assert!((snapshot.loudness.integrated + 21.25).abs() < f32::EPSILON);
        assert!((snapshot.loudness.range - 6.5).abs() < f32::EPSILON);
        assert!((snapshot.loudness.true_peak + 0.75).abs() < f32::EPSILON);
        assert!(
            MeterBank::default()
                .snapshot()
                .loudness
                .true_peak
                .is_infinite()
        );
        assert_eq!(snapshot.frame, 4_096);
        assert_eq!(snapshot.tracks, vec![track, BlockLevels::default()]);
        assert_eq!(snapshot.master, track);
        assert_eq!(snapshot.track_loudness.len(), 2);
        assert!((snapshot.track_loudness[0].short_term + 24.0).abs() < f32::EPSILON);
        assert!(snapshot.track_loudness[1].short_term.is_infinite());
    }

    #[test]
    fn peaks_hold_for_one_second_then_follow_the_level() {
        let start = Instant::now();
        let mut hold = PeakHold::default();
        assert!((hold.update(0.8, start) - 0.8).abs() < f32::EPSILON);
        let soon = start + Duration::from_millis(500);
        assert!((hold.update(0.2, soon) - 0.8).abs() < f32::EPSILON);
        let later = start + PEAK_HOLD;
        assert!((hold.update(0.2, later) - 0.2).abs() < f32::EPSILON);
        assert!((hold.update(0.9, later) - 0.9).abs() < f32::EPSILON);
    }
}

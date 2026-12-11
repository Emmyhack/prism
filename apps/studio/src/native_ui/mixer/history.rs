//! Short-term loudness over the last minute of playback, for the Mixer's
//! loudness graph (`docs/QUESTIONS.md`, "Mixer loudness meter").

use std::collections::VecDeque;

/// Timeline frames (48 kHz) between readings: 100 ms, the meter's step.
const STEP_FRAMES: i64 = 4_800;
/// Readings kept: 60 s.
pub(in crate::native_ui) const READINGS: usize = 600;
/// A jump larger than this (a seek forward) starts a new stretch.
const MAX_GAP_FRAMES: i64 = 2 * 48_000;

/// Short-term loudness in LUFS every 100 ms of playback, oldest first;
/// negative infinity marks silence or a break (a seek or reset).
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::native_ui) struct LoudnessHistory {
    readings: VecDeque<f32>,
    /// The playback frame of the last reading.
    last_frame: Option<i64>,
}

impl LoudnessHistory {
    /// Notes `short_term` at playback `frame`: one reading per 100 ms
    /// played since the last, or a break when playback jumped.
    pub(in crate::native_ui) fn record(&mut self, frame: i64, short_term: f32) {
        let Some(last) = self.last_frame else {
            self.last_frame = Some(frame);
            return;
        };
        let elapsed = frame - last;
        if !(0..=MAX_GAP_FRAMES).contains(&elapsed) {
            self.push(f32::NEG_INFINITY);
            self.last_frame = Some(frame);
            return;
        }
        let steps = elapsed / STEP_FRAMES;
        for _ in 0..steps {
            self.push(short_term);
        }
        self.last_frame = Some(last + steps * STEP_FRAMES);
    }

    /// Forgets every reading.
    pub(in crate::native_ui) fn clear(&mut self) {
        self.readings.clear();
        self.last_frame = None;
    }

    /// The readings, oldest first.
    pub(in crate::native_ui) fn readings(&self) -> impl ExactSizeIterator<Item = f32> + '_ {
        self.readings.iter().copied()
    }

    fn push(&mut self, value: f32) {
        if self.readings.len() == READINGS {
            self.readings.pop_front();
        }
        self.readings.push_back(value);
    }
}

#[cfg(test)]
mod tests {
    use super::{LoudnessHistory, READINGS};

    #[test]
    fn records_one_reading_per_100_ms_and_breaks_on_jumps() {
        let mut history = LoudnessHistory::default();
        history.record(0, -20.0);
        assert_eq!(history.readings().len(), 0, "the first call only starts");
        // Polled about 30 times a second: 1,600 frames apart.
        for poll in 1..=9 {
            history.record(
                poll * 1_600,
                -20.0 + f32::from(u8::try_from(poll).unwrap_or(0)),
            );
        }
        // 14,400 frames played: three readings, at the levels then.
        assert_eq!(
            history.readings().collect::<Vec<_>>(),
            [-17.0, -14.0, -11.0]
        );
        // Paused: the same frame adds nothing.
        history.record(14_400, -11.0);
        assert_eq!(history.readings().len(), 3);
        // A seek back, then forward past two seconds: one break each.
        history.record(0, -30.0);
        history.record(500_000, -30.0);
        let readings: Vec<f32> = history.readings().collect();
        assert_eq!(readings.len(), 5);
        assert!(readings[3].is_infinite() && readings[4].is_infinite());
        // Only the last minute is kept.
        for step in 1..=700 {
            history.record(500_000 + step * 4_800, -16.0);
        }
        assert_eq!(history.readings().len(), READINGS);
        assert!(
            history
                .readings()
                .all(|lufs| (lufs + 16.0).abs() < f32::EPSILON)
        );
        history.clear();
        assert_eq!(history, LoudnessHistory::default());
    }
}

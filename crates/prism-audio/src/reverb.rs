//! A room reverb for audio clips (`docs/QUESTIONS.md`, "Reverb"): the
//! Schroeder–Moorer design popularised as Freeverb, eight damped comb
//! filters in parallel then four allpass filters in series for each
//! channel, the right channel's delays a little longer for width.
//!
//! The tail is kept under a second. Clip effects restart from silence every
//! two seconds after a one-second pre-roll ([`super::PREROLL_FRAMES`]) so
//! a sample depends only on its position; a tail that outlived the pre-roll
//! would step at each restart. The tail falls 60 dB in about 0.4 s at the
//! smallest size and 0.9 s at the largest, which a second on is over 70 dB
//! down, so what a restart leaves out cannot be heard.

use super::mix::MIX_SAMPLE_RATE;

/// Comb delays in frames at 44.1 kHz, Freeverb's tuning.
const COMBS: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
/// Allpass delays in frames at 44.1 kHz.
const ALLPASSES: [usize; 4] = [556, 441, 341, 225];
/// Extra delay of the right channel, at 44.1 kHz.
const SPREAD: usize = 23;
/// Input level into the combs, and the level the network comes out at.
const INPUT_GAIN: f32 = 0.015;
const OUTPUT_GAIN: f32 = 3.0;
const ALLPASS_FEEDBACK: f32 = 0.5;
/// Comb feedback at size 0 and how much size 1 adds: tails of about 0.4 to
/// 0.9 s.
const FEEDBACK_MIN: f32 = 0.5;
const FEEDBACK_RANGE: f32 = 0.24;
/// The most high-frequency loss per pass, at damping 1.
const DAMPING_MAX: f32 = 0.4;

/// `frames` at 44.1 kHz, at the mix rate.
fn scaled(frames: usize) -> usize {
    frames * MIX_SAMPLE_RATE as usize / 44_100
}

#[derive(Clone, Debug, PartialEq)]
struct Comb {
    buffer: Vec<f32>,
    index: usize,
    store: f32,
}

impl Comb {
    fn new(frames: usize) -> Self {
        Self {
            buffer: vec![0.0; scaled(frames)],
            index: 0,
            store: 0.0,
        }
    }

    fn process(&mut self, input: f32, feedback: f32, damping: f32) -> f32 {
        let output = self.buffer[self.index];
        self.store = output * (1.0 - damping) + self.store * damping;
        self.buffer[self.index] = input + self.store * feedback;
        self.index = (self.index + 1) % self.buffer.len();
        output
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Allpass {
    buffer: Vec<f32>,
    index: usize,
}

impl Allpass {
    fn new(frames: usize) -> Self {
        Self {
            buffer: vec![0.0; scaled(frames)],
            index: 0,
        }
    }

    fn process(&mut self, input: f32) -> f32 {
        let delayed = self.buffer[self.index];
        self.buffer[self.index] = input + delayed * ALLPASS_FEEDBACK;
        self.index = (self.index + 1) % self.buffer.len();
        delayed - input
    }
}

/// One channel's network.
#[derive(Clone, Debug, PartialEq)]
struct Channel {
    combs: Vec<Comb>,
    allpasses: Vec<Allpass>,
}

impl Channel {
    fn new(spread: usize) -> Self {
        Self {
            combs: COMBS
                .iter()
                .map(|frames| Comb::new(frames + spread))
                .collect(),
            allpasses: ALLPASSES
                .iter()
                .map(|frames| Allpass::new(frames + spread))
                .collect(),
        }
    }

    fn process(&mut self, input: f32, feedback: f32, damping: f32) -> f32 {
        let mut output: f32 = self
            .combs
            .iter_mut()
            .map(|comb| comb.process(input, feedback, damping))
            .sum();
        for allpass in &mut self.allpasses {
            output = allpass.process(output);
        }
        output
    }
}

/// A running reverb.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Reverb {
    left: Channel,
    right: Channel,
    feedback: f32,
    damping: f32,
    wet: f32,
}

impl Reverb {
    /// A reverb with `[size, damping, mix]`, size and damping 0 to 1 and mix
    /// 0 to 100 %.
    pub(super) fn new(values: [f32; 3]) -> Self {
        let mut reverb = Self {
            left: Channel::new(0),
            right: Channel::new(SPREAD),
            feedback: 0.0,
            damping: 0.0,
            wet: 0.0,
        };
        reverb.set(values);
        reverb
    }

    pub(super) fn set(&mut self, [size, damping, mix]: [f32; 3]) {
        self.feedback = FEEDBACK_MIN + FEEDBACK_RANGE * size.clamp(0.0, 1.0);
        self.damping = DAMPING_MAX * damping.clamp(0.0, 1.0);
        self.wet = mix.clamp(0.0, 100.0) / 100.0;
    }

    /// Processes one interleaved stereo frame (a mono frame passes through).
    pub(super) fn process(&mut self, frame: &mut [f32]) {
        let [left, right] = frame else {
            return;
        };
        let input = (*left + *right) * INPUT_GAIN;
        let wet_left = self.left.process(input, self.feedback, self.damping) * OUTPUT_GAIN;
        let wet_right = self.right.process(input, self.feedback, self.damping) * OUTPUT_GAIN;
        let dry = 1.0 - self.wet;
        *left = *left * dry + wet_left * self.wet;
        *right = *right * dry + wet_right * self.wet;
    }
}

#[cfg(test)]
mod tests {
    use super::Reverb;
    use crate::mix::MIX_SAMPLE_RATE;

    /// The response to a click at full wet, `seconds` long.
    fn impulse(values: [f32; 3], seconds: usize) -> Vec<f32> {
        let mut reverb = Reverb::new(values);
        let mut out = Vec::new();
        for frame in 0..seconds * MIX_SAMPLE_RATE as usize {
            let mut samples = if frame == 0 { [1.0, 1.0] } else { [0.0, 0.0] };
            reverb.process(&mut samples);
            out.push(samples[0]);
        }
        out
    }

    /// Energy in dB of `samples`.
    fn energy_db(samples: &[f32]) -> f32 {
        10.0 * samples
            .iter()
            .map(|sample| sample * sample)
            .sum::<f32>()
            .max(1e-30)
            .log10()
    }

    #[test]
    fn the_largest_room_dies_away_within_the_preroll() {
        let rate = MIX_SAMPLE_RATE as usize;
        let response = impulse([1.0, 0.0, 100.0], 2);
        let early = energy_db(&response[..rate / 10]);
        let after_preroll = energy_db(&response[rate..rate + rate / 10]);
        assert!(
            early - after_preroll > 70.0,
            "only {} dB down after 1 s",
            early - after_preroll
        );
        // A smaller room dies away sooner.
        let small = impulse([0.0, 0.0, 100.0], 2);
        assert!(
            energy_db(&small[rate / 2..rate / 2 + rate / 10])
                < energy_db(&response[rate / 2..rate / 2 + rate / 10])
        );
    }

    #[test]
    fn mix_zero_is_dry_and_damping_darkens_the_tail() {
        let mut reverb = Reverb::new([0.5, 0.5, 0.0]);
        for value in [0.25_f32, -0.5, 0.75] {
            let mut frame = [value, -value];
            reverb.process(&mut frame);
            assert_eq!(frame.map(f32::to_bits), [value, -value].map(f32::to_bits));
        }
        // Damping takes highs out of the tail: it changes sign less often.
        let crossings = |samples: &[f32]| {
            samples
                .windows(2)
                .filter(|pair| pair[0].signum() != pair[1].signum())
                .count()
        };
        let rate = MIX_SAMPLE_RATE as usize;
        let bright = impulse([0.5, 0.0, 100.0], 1);
        let dark = impulse([0.5, 1.0, 100.0], 1);
        assert!(crossings(&dark[rate / 4..]) < crossings(&bright[rate / 4..]));
    }
}

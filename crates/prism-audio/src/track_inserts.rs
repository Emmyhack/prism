//! Track inserts in the mix (`docs/QUESTIONS.md`, "Track inserts"): a
//! track's own effect chain, run on the sum of its clips after stereo width
//! and polarity and before its limiter, ducking, fader and pan.
//!
//! The mix stays pure as it does for clip effects (see `clip_effects`): the
//! chain restarts from silence every [`SEGMENT_FRAMES`] of timeline time,
//! after [`PREROLL_FRAMES`] of the track's own mix rendered before the
//! segment. A cache continues a chain between back-to-back blocks, which
//! gives the same samples as starting again, so steady playback and export
//! render the pre-roll once per segment.

use super::clip_effects::{Chain, ClipEffect, EffectCache, PREROLL_FRAMES, SEGMENT_FRAMES};
use super::mix::{Buffers, MixClip, MixSource, MixTrack, accumulate, process_track_effects};
use std::collections::HashMap;

/// Where a cached chain stopped, and what it was made for.
#[derive(Debug)]
struct Cached {
    effects: Vec<ClipEffect>,
    clips: Vec<MixClip>,
    shape: (f32, bool),
    segment: i64,
    next: i64,
    chain: Chain,
}

impl Cached {
    /// Whether this chain carries on at `position` of `segment` for `track`.
    fn continues(&self, track: &MixTrack, segment: i64, position: i64) -> bool {
        self.segment == segment
            && self.next == position
            && self.shape == (track.stereo_width, track.invert_polarity)
            && self.effects == track.effects
            && self.clips == track.clips
    }
}

/// Track chains kept between blocks, by plan track, and the buffers their
/// pre-roll renders into.
#[derive(Debug, Default)]
pub(super) struct TrackInserts {
    chains: HashMap<usize, Cached>,
    preroll: Vec<f32>,
    clip: Vec<f32>,
    /// Clip effects for pre-roll, apart from the main render's so each
    /// keeps running on contiguous blocks.
    clip_effects: EffectCache,
}

impl TrackInserts {
    /// Applies `track`'s inserts to `samples`, its mix from timeline frame
    /// `start` on.
    pub(super) fn apply(
        &mut self,
        (index, track): (usize, &MixTrack),
        source: &mut impl MixSource,
        start: i64,
        samples: &mut [f32],
    ) {
        if track.effects.is_empty() {
            return;
        }
        let frames = i64::try_from(samples.len() / 2).unwrap_or(i64::MAX);
        let mut done = 0_i64;
        while done < frames {
            let position = start + done;
            let segment = position.div_euclid(SEGMENT_FRAMES);
            let count = (frames - done).min((segment + 1) * SEGMENT_FRAMES - position);
            let mut cached = match self.chains.remove(&index) {
                Some(cached) if cached.continues(track, segment, position) => cached,
                _ => Cached {
                    effects: track.effects.clone(),
                    clips: track.clips.clone(),
                    shape: (track.stereo_width, track.invert_polarity),
                    segment,
                    next: position,
                    chain: self.fresh_chain((index, track), source, segment, position),
                },
            };
            #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
            let range = (done as usize * 2)..((done + count) as usize * 2);
            cached
                .chain
                .process((&track.effects, &[]), position, &mut samples[range]);
            cached.next = position + count;
            self.chains.insert(index, cached);
            done += count;
        }
    }

    /// A chain restarted for `segment` and run up to timeline frame
    /// `position`: through the track's mix in the pre-roll, then the
    /// segment so far.
    fn fresh_chain(
        &mut self,
        (index, track): (usize, &MixTrack),
        source: &mut impl MixSource,
        segment: i64,
        position: i64,
    ) -> Chain {
        let mut chain = Chain::new((&track.effects, &[]));
        let mut at = (segment * SEGMENT_FRAMES - PREROLL_FRAMES).max(0);
        while at < position {
            let count = (position - at).min(PREROLL_FRAMES);
            #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
            self.preroll.resize(count as usize * 2, 0.0);
            self.preroll.fill(0.0);
            let mut buffers = Buffers {
                clip: &mut self.clip,
                effects: &mut self.clip_effects,
            };
            // Unavailable source frames are reported by the main render.
            if accumulate((index, track), source, &mut buffers, at, &mut self.preroll).is_ok() {
                process_track_effects(track, &mut self.preroll);
            }
            chain.process((&track.effects, &[]), at, &mut self.preroll);
            at += count;
        }
        chain
    }
}

#[cfg(test)]
#[path = "track_inserts_tests.rs"]
mod tests;

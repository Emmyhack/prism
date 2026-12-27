//! Audio scrubbing (`docs/QUESTIONS.md`, "Audio scrubbing (#591)"): while
//! paused, dragging the timeline ruler or the Program scrub bar plays a
//! short burst of sound at the playhead in the drag's direction (reversed
//! when dragging left), and stepping a frame plays that frame's sound.
//!
//! One mix session stays open while scrubbing, and each move sends it a
//! burst that ends by itself (`PlaybackSession::burst`), so the sound
//! stops within the burst once the pointer stops, however late Studio
//! polls. The session closes after a few idle seconds, and whenever
//! playback or a shuttle starts. Playback › Audio Scrubbing (Shift+S)
//! turns it off, saved for every project.

use super::mix_playback::MixPlayback;
use super::{NativeExportRuntime, PrismStudio};
use prism_timeline::RationalTime;
use std::time::{Duration, Instant};

/// A drag move's burst: 80 ms at 48 kHz.
pub(super) const DRAG_BURST: usize = 3_840;

/// How long an unused scrub session stays open.
const IDLE: Duration = Duration::from_secs(5);

/// The open scrub session and when it last played.
pub(super) struct ScrubSound {
    pub(super) audio: MixPlayback,
    last: Instant,
}

impl NativeExportRuntime {
    /// After the playhead moved from `from` by a scrub or a frame step,
    /// plays `frames` of sound from the playhead toward where it went.
    pub(super) fn scrub_sound(&self, ui: &PrismStudio, from: RationalTime, frames: usize) {
        let to = self.playhead.get();
        if to == from
            || !self.audio_scrubbing.get()
            || self.playing.get()
            || self.shuttle.get().is_some()
            || ui.get_source_playing()
        {
            return;
        }
        let rate = if to < from { -1 } else { 1 };
        let mut scrub = self.scrub_audio.borrow_mut();
        if scrub.is_none() {
            match self.start_mix_session() {
                Ok(audio) => {
                    *scrub = Some(ScrubSound {
                        audio,
                        last: Instant::now(),
                    });
                }
                Err(error) => {
                    drop(scrub);
                    ui.set_feedback(format!("Could not play scrub sound: {error}").into());
                    return;
                }
            }
        }
        if let Some(scrub) = scrub.as_mut() {
            scrub.audio.burst(to, rate, frames);
            scrub.last = Instant::now();
        }
    }

    /// Closes the scrub session once it has been idle for a while.
    pub(super) fn poll_scrub_audio(&self) {
        let idle = self
            .scrub_audio
            .borrow()
            .as_ref()
            .is_some_and(|scrub| scrub.last.elapsed() > IDLE);
        if idle {
            self.stop_scrub_audio();
        }
    }

    /// Closes the scrub session, if one is open.
    pub(super) fn stop_scrub_audio(&self) {
        self.scrub_audio.borrow_mut().take();
    }

    /// Playback › Audio Scrubbing: turns scrubbing sound on or off and
    /// saves the choice.
    pub(super) fn toggle_audio_scrubbing(&self, ui: &PrismStudio) {
        let on = !self.audio_scrubbing.get();
        self.audio_scrubbing.set(on);
        if !on {
            self.stop_scrub_audio();
        }
        ui.set_feedback(
            if on {
                "Audio scrubbing on · dragging the playhead plays its sound"
            } else {
                "Audio scrubbing off"
            }
            .into(),
        );
        if let Some(store) = crate::playback_setting::default_store()
            && let Err(error) = crate::playback_setting::save(&store, on)
        {
            ui.set_feedback(format!("Could not save the scrubbing setting: {error}").into());
        }
    }

    /// The timeline ruler or Program scrub bar moved the playhead to
    /// `ratio` of the sequence: seeks there through the seek callback (so
    /// whatever handles seeking sees it) with a burst of its sound.
    pub(super) fn scrub_ratio(&self, ui: &PrismStudio, ratio: f32) {
        let from = self.playhead.get();
        ui.invoke_seek(ratio);
        self.scrub_sound(ui, from, DRAG_BURST);
    }
}

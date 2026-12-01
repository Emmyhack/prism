//! J/K/L shuttle: L plays forward, J plays backward, K stops.
//!
//! Reverse playback shows the picture without sound (the mix engine plays
//! forward only), requesting each frame once the previous one has arrived.
//! Faster speeds from pressing J or L again are not built; Studio says so.

use super::{NativeExportRuntime, PrismStudio};
use prism_timeline::RationalTime;
use std::time::Instant;

impl NativeExportRuntime {
    /// L: plays forward from the playhead.
    pub(super) fn shuttle_forward(&self, ui: &PrismStudio) -> Result<(), String> {
        if self.reverse_playback.get().is_some() {
            self.stop_reverse(ui);
        } else if self.playing.get() {
            ui.set_feedback("Already playing · faster shuttle speeds are not built yet".into());
            return Ok(());
        }
        self.handle("playback.play_pause", ui)
    }

    /// J: plays backward from the playhead, picture only.
    pub(super) fn shuttle_reverse(&self, ui: &PrismStudio) -> Result<(), String> {
        if self.reverse_playback.get().is_some() {
            ui.set_feedback(
                "Already playing backward · faster shuttle speeds are not built yet".into(),
            );
            return Ok(());
        }
        if !self.playhead.get().is_positive() {
            return Err("Already at the start".to_owned());
        }
        if self.playing.get() {
            self.handle("playback.play_pause", ui)?;
        }
        self.stop_source_playback(ui);
        self.reverse_playback
            .set(Some((Instant::now(), self.playhead.get())));
        ui.set_playing(true);
        ui.set_feedback("Playing backward · picture only".into());
        Ok(())
    }

    /// Stops reverse playback where it is.
    pub(super) fn stop_reverse(&self, ui: &PrismStudio) {
        if self.reverse_playback.take().is_some() {
            ui.set_playing(false);
            self.seek_time(ui, self.playhead.get());
        }
    }

    /// Moves a reversing playhead; called from the poll loop.
    pub(super) fn poll_reverse(&self, ui: &PrismStudio) {
        let Some((started, origin)) = self.reverse_playback.get() else {
            return;
        };
        let elapsed = RationalTime::new(
            i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX),
            1000,
        )
        .unwrap_or(RationalTime::ZERO);
        let target = origin
            .checked_sub(elapsed)
            .unwrap_or(RationalTime::ZERO)
            .max(RationalTime::ZERO);
        // Ask for the next frame only once the last has arrived.
        if !self.program_preview.busy.get() || target.is_zero() {
            self.seek_time(ui, target);
        }
        if target.is_zero() {
            self.reverse_playback.set(None);
            ui.set_playing(false);
        }
    }
}

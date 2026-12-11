//! J/K/L shuttle: L plays forward, J plays backward, K stops. Pressing L or
//! J again in the same direction doubles the speed, up to 8×.
//!
//! Forward play at normal speed uses the mix engine, with sound. Backward
//! play, and forward play at 2× or faster, show the picture without sound
//! (the mix engine plays forward at normal speed only), requesting each frame
//! once the previous one has arrived.

use super::active_sequence::ActiveSequence as _;
use super::{NativeExportRuntime, PrismStudio};
use prism_timeline::RationalTime;
use std::time::Instant;

/// The fastest shuttle speed, in either direction.
pub(super) const FASTEST: i64 = 8;

/// A picture-only shuttle: when it started, from where, and how fast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Shuttle {
    pub(super) started: Instant,
    pub(super) origin: RationalTime,
    /// Speed and direction: negative plays backward. Forward is 2× or more,
    /// since forward at normal speed plays with sound instead.
    pub(super) rate: i64,
}

/// What Studio says when a shuttle starts at `rate`.
pub(super) fn shuttle_text(rate: i64) -> String {
    let direction = if rate < 0 { "backward" } else { "forward" };
    let speed = rate.abs();
    if speed == 1 {
        format!("Playing {direction} · picture only")
    } else {
        format!("Playing {direction} {speed}× · picture only")
    }
}

impl NativeExportRuntime {
    /// The active sequence's duration; zero without one.
    fn shuttle_end(&self) -> RationalTime {
        self.project
            .borrow()
            .as_ref()
            .and_then(|project| project.active_sequence())
            .and_then(|sequence| sequence.duration().ok())
            .unwrap_or(RationalTime::ZERO)
    }

    /// L: plays forward from the playhead; again, faster.
    pub(super) fn shuttle_forward(&self, ui: &PrismStudio) -> Result<(), String> {
        match self.shuttle.get() {
            Some(shuttle) if shuttle.rate > 0 => self.speed_up(ui, shuttle),
            Some(_) => {
                self.stop_shuttle(ui);
                self.handle("playback.play_pause", ui)
            }
            None if self.playing.get() => {
                self.handle("playback.play_pause", ui)?;
                self.start_shuttle(ui, 2)
            }
            None => self.handle("playback.play_pause", ui),
        }
    }

    /// J: plays backward from the playhead, picture only; again, faster.
    pub(super) fn shuttle_reverse(&self, ui: &PrismStudio) -> Result<(), String> {
        match self.shuttle.get() {
            Some(shuttle) if shuttle.rate < 0 => self.speed_up(ui, shuttle),
            Some(_) => {
                self.shuttle.set(None);
                self.start_shuttle(ui, -1)
            }
            None => {
                if self.playing.get() {
                    self.handle("playback.play_pause", ui)?;
                }
                self.start_shuttle(ui, -1)
            }
        }
    }

    /// Doubles a running shuttle's speed from where the playhead is now.
    fn speed_up(&self, ui: &PrismStudio, shuttle: Shuttle) -> Result<(), String> {
        if shuttle.rate.abs() >= FASTEST {
            ui.set_feedback(format!("Already at the fastest shuttle speed ({FASTEST}×)").into());
            return Ok(());
        }
        self.shuttle.set(None);
        self.start_shuttle(ui, shuttle.rate * 2)
    }

    /// Starts a picture-only shuttle at `rate` from the playhead.
    fn start_shuttle(&self, ui: &PrismStudio, rate: i64) -> Result<(), String> {
        let playhead = self.playhead.get();
        if rate < 0 && !playhead.is_positive() {
            ui.set_playing(false);
            return Err("Already at the start".to_owned());
        }
        if rate > 0 && playhead >= self.shuttle_end() {
            ui.set_playing(false);
            return Err("Already at the end".to_owned());
        }
        self.stop_source_playback(ui);
        self.shuttle.set(Some(Shuttle {
            started: Instant::now(),
            origin: playhead,
            rate,
        }));
        ui.set_playing(true);
        ui.set_feedback(shuttle_text(rate).into());
        Ok(())
    }

    /// Stops a picture-only shuttle where it is.
    pub(super) fn stop_shuttle(&self, ui: &PrismStudio) {
        if self.shuttle.take().is_some() {
            ui.set_playing(false);
            self.seek_time(ui, self.playhead.get());
        }
    }

    /// Moves a shuttling playhead; called from the poll loop.
    pub(super) fn poll_shuttle(&self, ui: &PrismStudio) {
        let Some(shuttle) = self.shuttle.get() else {
            return;
        };
        let millis = i64::try_from(shuttle.started.elapsed().as_millis()).unwrap_or(i64::MAX);
        let travelled = RationalTime::new(millis.saturating_mul(shuttle.rate.abs()), 1000)
            .unwrap_or(RationalTime::ZERO);
        let end = self.shuttle_end();
        let target = if shuttle.rate < 0 {
            shuttle
                .origin
                .checked_sub(travelled)
                .unwrap_or(RationalTime::ZERO)
                .max(RationalTime::ZERO)
        } else {
            shuttle
                .origin
                .checked_add(travelled)
                .unwrap_or(end)
                .min(end)
        };
        let finished = if shuttle.rate < 0 {
            target.is_zero()
        } else {
            target >= end
        };
        // Ask for the next frame only once the last has arrived.
        if !self.program_preview.busy.get() || finished {
            self.seek_time(ui, target);
        }
        if finished {
            self.shuttle.set(None);
            ui.set_playing(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shuttle_text_names_direction_and_speed() {
        assert_eq!(shuttle_text(-1), "Playing backward · picture only");
        assert_eq!(shuttle_text(-4), "Playing backward 4× · picture only");
        assert_eq!(shuttle_text(2), "Playing forward 2× · picture only");
    }
}

//! Forward Program playback can repeat the marked sequence range.

use super::{NativeExportRuntime, PrismStudio};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_timeline::RationalTime;

fn loop_range(
    length: RationalTime,
    marked_in: Option<RationalTime>,
    marked_out: Option<RationalTime>,
) -> Option<(RationalTime, RationalTime)> {
    if !length.is_positive() {
        return None;
    }
    let start = marked_in
        .unwrap_or(RationalTime::ZERO)
        .clamp(RationalTime::ZERO, length);
    let end = marked_out
        .unwrap_or(length)
        .clamp(RationalTime::ZERO, length);
    Some(if start < end {
        (start, end)
    } else {
        (RationalTime::ZERO, length)
    })
}

impl NativeExportRuntime {
    fn program_loop(&self, ui: &PrismStudio) -> Option<(RationalTime, RationalTime)> {
        // A take runs on until Stop rather than looping.
        if !ui.get_program_loop() || self.recording_input() {
            return None;
        }
        let project = self.project.borrow();
        let length = project.as_ref()?.active_sequence()?.duration().ok()?;
        loop_range(length, self.sequence_in.get(), self.sequence_out.get())
    }

    pub(super) fn start_program_playback(&self, ui: &PrismStudio) {
        if let Some((start, end)) = self.program_loop(ui)
            && !(start..end).contains(&self.playhead.get())
        {
            self.seek_time(ui, start);
        }
        self.start_program_clock(ui);
    }

    fn start_program_clock(&self, ui: &PrismStudio) {
        // Frames already rendered play from the render cache.
        self.program_preview
            .set_render_cache(self.project_render_cache());
        self.playback_origin.set(self.playhead.get());
        self.playback_started.set(Some(std::time::Instant::now()));
        if let Err(error) = self.start_audio_playback(ui) {
            self.stop_playback(ui);
            ui.set_feedback(error.into());
        } else if self.playing.get() {
            self.begin_automation_passes(ui);
        }
        ui.set_playback_buffering(self.playing.get() && self.mix_playback.borrow().is_some());
    }

    pub(super) fn advance_program_playback(&self, ui: &PrismStudio, target: RationalTime) {
        if let Some((start, end)) = self.program_loop(ui)
            && !(start..end).contains(&target)
        {
            // The next mix session must start at the same position as video.
            self.program_preview.invalidate();
            self.seek_time(ui, start);
            self.start_program_clock(ui);
        } else {
            self.seek_time(ui, target);
            // A take may run past the sequence end; Stop ends it.
            if ui.get_playhead_ratio() >= 1.0 && !self.recording_input() {
                self.stop_playback(ui);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{RationalTime, loop_range};

    #[test]
    fn loop_uses_valid_marks_and_falls_back_to_sequence_bounds() {
        let start = RationalTime::from_integer(2);
        let end = RationalTime::from_integer(4);
        let length = RationalTime::from_integer(8);
        let zero = RationalTime::ZERO;
        assert_eq!(loop_range(length, None, None), Some((zero, length)));
        assert_eq!(
            loop_range(length, Some(start), Some(end)),
            Some((start, end))
        );
        assert_eq!(loop_range(length, Some(start), None), Some((start, length)));
        assert_eq!(loop_range(length, None, Some(end)), Some((zero, end)));
        assert_eq!(
            loop_range(length, Some(start), Some(start)),
            Some((zero, length))
        );
        assert_eq!(
            loop_range(length, Some(start), Some(RationalTime::from_integer(16))),
            Some((start, length))
        );
        assert_eq!(loop_range(zero, None, None), None);
    }
}

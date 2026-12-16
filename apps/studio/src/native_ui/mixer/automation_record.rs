//! Runs the fader automation passes of [`super::automation_pass`] against
//! Program playback. Play starts a pass for every audio track in Touch,
//! Latch or Write mode. Each playback tick advances the passes, and the
//! playing mix follows the written values. Stop, or a loop back to the
//! start, commits everything written as one undoable "Write Track
//! Automation" edit.

use super::automation_pass::Pass;
use super::{audio_tracks, gain_db_text, parse_gain_db, step_or_parse_gain};
use crate::native_ui::PrismStudio;
use crate::native_ui::active_sequence::ActiveSequence as _;
use crate::native_ui::runtime::NativeExportRuntime;
use crate::native_ui::toolkit::Model;
use prism_commands::Command;
use prism_core::{SequenceId, TrackId};
use prism_project::{Project, TrackAutomationMode};

/// One track's pass and where its Mixer strip is.
#[derive(Debug)]
struct TrackPass {
    sequence_id: SequenceId,
    track_id: TrackId,
    strip: usize,
    pass: Pass,
}

/// The passes of the playback in progress.
#[derive(Debug, Default)]
pub(in crate::native_ui) struct Recording {
    passes: Vec<TrackPass>,
    /// The fader moved since the playing mix last caught up.
    moved: bool,
}

/// Starts a pass for every audio track of the active sequence that is not
/// in Read mode.
fn begin_passes(project: &Project, now: prism_timeline::RationalTime) -> Vec<TrackPass> {
    let Some((sequence_id, duration)) = project.active_sequence_key().and_then(|id| {
        let duration = project.sequences.get(id)?.duration().ok()?;
        Some((*id, duration))
    }) else {
        return Vec::new();
    };
    audio_tracks(project)
        .into_iter()
        .enumerate()
        .filter_map(|(strip, (_, track))| {
            let mode = project.track_automation_mode(track.id);
            (mode != TrackAutomationMode::Read).then(|| TrackPass {
                sequence_id,
                track_id: track.id,
                strip,
                pass: Pass::new(
                    mode,
                    (
                        project.track_gain_keyframes(track.id).to_vec(),
                        project.track_audio(track.id).gain,
                    ),
                    duration,
                    now,
                ),
            })
        })
        .collect()
}

/// Shows a strip's fader gain in the Mixer.
fn show_gain(ui: &PrismStudio, strip: usize, gain: f32) {
    let tracks = ui.get_mixer_tracks();
    let text = gain_db_text(gain);
    if let Some(item) = tracks.row_data(strip)
        && item.gain_db.as_str() != text
    {
        tracks.set_row_data(
            strip,
            crate::native_ui::MixerTrackItem {
                gain_db: text.into(),
                ..item
            },
        );
    }
}

impl NativeExportRuntime {
    /// Starts the passes for a playback run from the playhead, committing
    /// any run still open.
    pub(in crate::native_ui) fn begin_automation_passes(&self, ui: &PrismStudio) {
        self.finish_automation_passes(ui);
        let passes = self
            .project
            .borrow()
            .as_ref()
            .map(|project| begin_passes(project, self.playhead.get()))
            .unwrap_or_default();
        *self.automation.borrow_mut() = Recording {
            passes,
            moved: false,
        };
    }

    /// Advances the passes to the playhead and lets the playing mix follow.
    pub(in crate::native_ui) fn sample_automation(&self, ui: &PrismStudio) {
        let now = self.playhead.get();
        let mut moved = false;
        {
            let mut recording = self.automation.borrow_mut();
            if recording.passes.is_empty() {
                return;
            }
            for track in &mut recording.passes {
                let before = track.pass.fader();
                track.pass.tick(now);
                moved |= (track.pass.fader() - before).abs() > f32::EPSILON;
                show_gain(ui, track.strip, track.pass.fader());
            }
            moved |= std::mem::take(&mut recording.moved);
        }
        if moved {
            self.preview_automation(ui);
        }
    }

    /// Plays the mix with every pass's writing so far.
    fn preview_automation(&self, ui: &PrismStudio) {
        let now = self.playhead.get();
        let Some(mut project) = self.project.borrow().clone() else {
            return;
        };
        for track in &self.automation.borrow().passes {
            for stretch in track.pass.preview(now) {
                project.replace_track_gain_range(
                    track.track_id,
                    (stretch.start, stretch.end),
                    &stretch.points,
                );
            }
        }
        self.refresh_playback_mix(ui, &project);
    }

    /// Ends the passes at the playhead and commits what they wrote.
    pub(in crate::native_ui) fn finish_automation_passes(&self, ui: &PrismStudio) {
        let passes = std::mem::take(&mut self.automation.borrow_mut().passes);
        let now = self.playhead.get();
        let commands: Vec<Command> = passes
            .into_iter()
            .flat_map(|track| {
                let (sequence_id, track_id) = (track.sequence_id, track.track_id);
                track.pass.finish(now).into_iter().map(move |stretch| {
                    Command::WriteTrackGainAutomation {
                        sequence_id,
                        track_id,
                        start: stretch.start,
                        end: stretch.end,
                        points: stretch.points,
                    }
                })
            })
            .collect();
        if commands.is_empty() {
            return;
        }
        if let Err(error) = self.commit_commands(ui, commands, "Write Track Automation") {
            ui.set_feedback(format!("Could not save the automation pass: {error}").into());
        }
    }

    /// Feeds a fader action on strip `row` to its pass while playing.
    /// Returns false when the strip has no pass, so the action edits the
    /// static gain instead.
    pub(super) fn drive_automation(
        &self,
        row: i32,
        action: &str,
        value: &str,
    ) -> Result<bool, String> {
        let now = self.playhead.get();
        let strip = usize::try_from(row).map_err(|error| error.to_string())?;
        let mut recording = self.automation.borrow_mut();
        let Some(track) = recording
            .passes
            .iter_mut()
            .find(|track| track.strip == strip)
        else {
            return Ok(false);
        };
        let pass = &mut track.pass;
        match action {
            "touch" => pass.touch(now),
            "gain-live" => pass.set(parse_gain_db(value)?),
            "release" => {
                if !value.is_empty() {
                    pass.set(parse_gain_db(value)?);
                }
                pass.release(now);
            }
            _ => {
                let gain = step_or_parse_gain(pass.fader(), action, value)?;
                pass.step(gain, now);
            }
        }
        recording.moved = true;
        Ok(true)
    }
}

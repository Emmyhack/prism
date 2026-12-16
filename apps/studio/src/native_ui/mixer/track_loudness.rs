//! Per-track loudness (`docs/QUESTIONS.md`, "Per-track loudness"). The
//! playing mix measures each audible track after its fader and pan, as well
//! as the whole mix. Every Mixer strip shows its track's short-term
//! loudness, and the Loudness panel reads the mix or any one track.

use super::audio_tracks;
use crate::native_ui::PrismStudio;
use crate::native_ui::runtime::NativeExportRuntime;
use prism_audio::LoudnessLevels;
use prism_audio_output::MeterSnapshot;
use prism_core::TrackId;
use prism_project::Project;

/// Keeps the snapshot's readings: the mix's, each audible track's, and
/// silence for audio tracks that are not playing (muted, or soloed out).
pub(super) fn store(
    ui: &PrismStudio,
    project: &Project,
    snapshot: &MeterSnapshot,
    audible: &[TrackId],
) {
    ui.set_mix_loudness(snapshot.loudness);
    for (_, track) in audio_tracks(project) {
        let levels = audible
            .iter()
            .position(|id| *id == track.id)
            .and_then(|index| snapshot.track_loudness.get(index).copied())
            .unwrap_or_default();
        ui.set_track_loudness(track.id, levels);
    }
}

/// Shows the chosen source's readings on the Loudness panel, adding its
/// short-term loudness to the history at `frame` when playing.
pub(super) fn show(ui: &PrismStudio, frame: Option<i64>) {
    let levels: LoudnessLevels = ui
        .loudness_source()
        .map_or_else(|| ui.mix_loudness(), |track_id| ui.track_loudness(track_id));
    ui.set_master_loudness([levels.momentary, levels.short_term, levels.integrated]);
    ui.set_master_loudness_range(levels.range);
    ui.set_master_true_peak(levels.true_peak);
    if let Some(frame) = frame {
        ui.record_master_loudness(frame, levels.short_term);
    }
}

/// Text for a strip's readout: short-term loudness to a tenth.
pub(in crate::native_ui) fn strip_text(levels: LoudnessLevels) -> String {
    super::loudness_text(levels.short_term)
}

/// The hover text for a strip's readout.
pub(in crate::native_ui) fn strip_hint(levels: LoudnessLevels) -> String {
    format!(
        "This track after its fader and pan. Momentary {} · short-term {} · \
         integrated {} LUFS · range {} · true peak {} dBTP. Click to show \
         it on the Loudness panel.",
        super::loudness_text(levels.momentary),
        super::loudness_text(levels.short_term),
        super::loudness_text(levels.integrated),
        super::range_text(levels.range, levels.integrated),
        if levels.true_peak.is_finite() {
            format!("{:.1}", levels.true_peak)
        } else {
            "—".to_owned()
        },
    )
}

impl NativeExportRuntime {
    /// Points the Loudness panel at Mixer strip `strip`, or at the mix for
    /// -1. The history starts again for the new source.
    pub(super) fn choose_loudness_source(
        &self,
        ui: &PrismStudio,
        strip: i32,
    ) -> Result<(), String> {
        let project = self.project.borrow();
        let project = project.as_ref().ok_or("Open a project first")?;
        let source = if strip < 0 {
            None
        } else {
            let tracks = audio_tracks(project);
            let (_, track) = tracks
                .get(usize::try_from(strip).map_err(|error| error.to_string())?)
                .ok_or("Audio track unavailable")?;
            Some(track.id)
        };
        if ui.loudness_source() != source {
            ui.set_loudness_source(source);
            ui.clear_master_loudness_history();
        }
        super::apply_mixer(ui, project);
        show(ui, None);
        Ok(())
    }

    /// Sets strip `strip`'s fader so the track's integrated loudness, as
    /// last measured, meets `target` LUFS: one undoable edit.
    pub(super) fn match_track_loudness(
        &self,
        ui: &PrismStudio,
        strip: i32,
        target: &str,
    ) -> Result<(), String> {
        let target: f32 = target.parse().map_err(|_| "Invalid loudness target")?;
        let (command, message) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence_id =
                *crate::native_ui::active_sequence::ActiveSequence::active_sequence_key(project)
                    .ok_or("Open a sequence first")?;
            let tracks = audio_tracks(project);
            let (_, track) = tracks
                .get(usize::try_from(strip).map_err(|error| error.to_string())?)
                .ok_or("Audio track unavailable")?;
            gain_command(
                project,
                (sequence_id, track.id),
                ui.track_loudness(track.id).integrated,
                target,
            )?
        };
        self.commit(ui, command, "Match Track Loudness")?;
        ui.set_feedback(message.into());
        Ok(())
    }
}

/// The fader change that brings a track measured at `integrated` LUFS to
/// `target`, and what to tell the user.
fn gain_command(
    project: &Project,
    (sequence_id, track_id): (prism_core::SequenceId, TrackId),
    integrated: f32,
    target: f32,
) -> Result<(prism_commands::Command, String), String> {
    if !(integrated.is_finite() && integrated >= -70.0) {
        return Err("Play the track first so its loudness can be measured".to_owned());
    }
    if !project.track_gain_keyframes(track_id).is_empty() {
        return Err(
            "This track's fader is automated; clear its automation or adjust the clips instead"
                .to_owned(),
        );
    }
    let current = project.track_audio(track_id).gain;
    if current <= 0.0 {
        return Err("The track's fader is at silence".to_owned());
    }
    let wanted = current * 10_f32.powf((target - integrated) / 20.0);
    let gain = wanted.min(prism_project::MAX_AUDIO_GAIN);
    let change = 20.0 * (gain / current).log10();
    let mut message =
        format!("Track fader {change:+.1} dB to meet {target:.0} LUFS · play it again to check");
    if gain < wanted {
        message = format!(
            "Track fader at its +12 dB limit ({change:+.1} dB), {:.1} LU short of the target",
            20.0 * (wanted / gain).log10()
        );
    }
    Ok((
        prism_commands::Command::Audio(prism_commands::AudioCommand::SetTrackGain {
            sequence_id,
            track_id,
            gain,
        }),
        message,
    ))
}

#[cfg(test)]
mod tests {
    use super::gain_command;
    use prism_commands::{AudioCommand, Command, CommandEngine};
    use prism_core::{SequenceId, TrackId};
    use prism_project::{Project, TrackKind};

    #[test]
    fn matching_moves_the_fader_by_the_gap_up_to_its_limit()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Match");
        let (sequence_id, track_id) = (SequenceId::new(), TrackId::new());
        CommandEngine::execute_transaction(
            &mut project,
            "Setup",
            vec![
                Command::CreateSequence {
                    id: sequence_id,
                    name: "Main".to_owned(),
                },
                Command::CreateTrack {
                    sequence_id,
                    id: track_id,
                    kind: TrackKind::Audio,
                },
            ],
        )?;
        let gain = |command: &Command| match command {
            Command::Audio(AudioCommand::SetTrackGain { gain, .. }) => *gain,
            _ => f32::NAN,
        };
        let ids = (sequence_id, track_id);
        // 6 LU loud: about half the gain.
        let (down, _) = gain_command(&project, ids, -8.0, -14.0)?;
        assert!((gain(&down) - 10_f32.powf(-0.3)).abs() < 1e-4);
        // 20 LU quiet: capped at +12 dB and said so.
        let (capped, message) = gain_command(&project, ids, -34.0, -14.0)?;
        assert!((gain(&capped) - prism_project::MAX_AUDIO_GAIN).abs() < 1e-6);
        assert!(message.contains("limit"), "{message}");
        // Nothing measured yet.
        assert!(gain_command(&project, ids, f32::NEG_INFINITY, -14.0).is_err());
        Ok(())
    }
}

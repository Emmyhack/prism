//! Match Loudness in the Sound panel (`docs/QUESTIONS.md`, "Match
//! loudness"): each selected audio clip is measured on its own (its source
//! through its effects and gain, without track or master controls) on a
//! worker thread, then its clip gain is set so it plays at the target, in
//! one undoable step.

use super::super::effects_ui::first_sequence;
use super::super::{NativeExportRuntime, PrismStudio, media_tool, selection};
use prism_commands::{ClipRef, Command};
use prism_core::{ProjectId, SequenceId};
use prism_export::{ExportCancellation, ExportError};
use prism_project::{
    AnimatedProperty, AudioClipType, KeyframeInterpolation, MAX_AUDIO_GAIN, Project,
};
use prism_timeline::RationalTime;
use std::fmt::Write as _;
use std::sync::mpsc;

/// The starting target for each type, in [`slot`] order.
pub(in crate::native_ui) const DEFAULT_TARGETS: [f32; 5] =
    crate::view_preferences::DEFAULT_MATCH_TARGETS;

/// Target sets that move every type at once, as (command name, label,
/// targets): Broadcast is the defaults (EBU R128's -23 for dialogue); Web
/// lifts everything 7 LU so dialogue sits at -16, as streaming platforms
/// and podcasts commonly play.
pub(in crate::native_ui) const PRESETS: [(&str, &str, [f32; 5]); 2] = [
    ("broadcast", "Broadcast", DEFAULT_TARGETS),
    ("web", "Web", [-16.0, -16.0, -20.0, -18.0, -23.0]),
];

/// Where a type's target is kept: untyped, Dialogue, Music, SFX, Ambience.
pub(in crate::native_ui) const fn slot(kind: Option<AudioClipType>) -> usize {
    match kind {
        None => 0,
        Some(AudioClipType::Dialogue) => 1,
        Some(AudioClipType::Music) => 2,
        Some(AudioClipType::Sfx) => 3,
        Some(AudioClipType::Ambience) => 4,
    }
}

/// What the panel says while clips are measured.
pub(in crate::native_ui) const MATCHING: &str = "Measuring the clips…";

type Measured = Result<Vec<(ClipRef, Option<f64>)>, ExportError>;

/// Clips being measured on a worker thread.
pub(in crate::native_ui) struct MatchJob {
    receiver: mpsc::Receiver<Measured>,
    cancellation: ExportCancellation,
    project: ProjectId,
    revision: u64,
    sequence: SequenceId,
    /// Each clip's target, by its type when matching began.
    targets: Vec<(ClipRef, f32)>,
}

impl Drop for MatchJob {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}

#[cfg(test)]
impl MatchJob {
    /// A job that has already finished with `result`, for tests.
    pub(in crate::native_ui) fn finished(
        result: Measured,
        project: &Project,
        sequence: SequenceId,
        targets: Vec<(ClipRef, f32)>,
    ) -> Self {
        let (sender, receiver) = mpsc::channel();
        let _ = sender.send(result);
        Self {
            receiver,
            cancellation: ExportCancellation::new(),
            project: project.id,
            revision: project.revision(),
            sequence,
            targets,
        }
    }
}

/// The gain commands that bring `clip`, measuring `lufs`, to `target`:
/// one gain at the clip start when it has no gain keyframes, otherwise
/// every gain keyframe scaled alike. Gains stop at [`MAX_AUDIO_GAIN`];
/// the bool says whether one did.
pub(in crate::native_ui) fn gain_commands(
    project: &Project,
    sequence_id: SequenceId,
    clip: ClipRef,
    lufs: f64,
    target: f32,
) -> (Vec<Command>, bool) {
    #[allow(clippy::cast_possible_truncation)]
    let factor = 10.0_f32.powf((f64::from(target) - lufs) as f32 / 20.0);
    let keys: Vec<_> = project
        .clip_keyframes(clip.clip_id)
        .iter()
        .filter(|key| key.property == AnimatedProperty::AudioGain)
        .map(|key| (key.time, key.value, key.interpolation))
        .collect();
    let keys = if keys.is_empty() {
        vec![(RationalTime::ZERO, 1.0, KeyframeInterpolation::Linear)]
    } else {
        keys
    };
    let mut capped = false;
    let commands = keys
        .into_iter()
        .map(|(time, value, interpolation)| {
            let wanted = value * factor;
            capped |= wanted > MAX_AUDIO_GAIN;
            Command::SetClipKeyframe {
                sequence_id,
                track_id: clip.track_id,
                clip_id: clip.clip_id,
                property: AnimatedProperty::AudioGain,
                time,
                value: wanted.min(MAX_AUDIO_GAIN),
                interpolation,
            }
        })
        .collect();
    (commands, capped)
}

/// What the panel says after matching.
/// `target` is None when the clips' types gave them different targets.
pub(in crate::native_ui) fn summary(
    matched: usize,
    silent: usize,
    capped: usize,
    target: Option<f32>,
) -> String {
    let clips = |count: usize| if count == 1 { "clip" } else { "clips" };
    let mut text = match (matched, target) {
        (0, _) => "Nothing to match".to_owned(),
        (_, Some(target)) => format!("Matched {matched} {} to {target:.1} LUFS", clips(matched)),
        (_, None) => format!(
            "Matched {matched} {} to their types' targets",
            clips(matched)
        ),
    };
    if silent > 0 {
        let _ = write!(text, "; {silent} silent {} left alone", clips(silent));
    }
    if capped > 0 {
        let _ = write!(
            text,
            "; {capped} {} stopped at the +12 dB gain limit",
            clips(capped)
        );
    }
    text
}

impl NativeExportRuntime {
    /// `sound.match` measures the selected audio clips (or cancels a
    /// measurement); `sound.match_lufs.<LUFS>` sets the panel type's target
    /// and `sound.match_preset.<name>` sets every type's from [`PRESETS`].
    pub(in crate::native_ui) fn match_command(
        &self,
        command: &str,
        ui: &PrismStudio,
    ) -> Result<(), String> {
        if let Some(value) = command.strip_prefix("sound.match_lufs.") {
            let target = value
                .parse::<f32>()
                .ok()
                .filter(|lufs| (-40.0..=-5.0).contains(lufs))
                .ok_or("The target must be from -40 to -5 LUFS")?;
            *self.match_job.borrow_mut() = None;
            let mut targets = ui.sound_match_targets();
            targets[slot(AudioClipType::from_name(ui.get_sound_type().as_str()))] = target;
            ui.set_sound_match_targets(targets);
            ui.set_sound_match_text("".into());
            return Ok(());
        }
        if let Some(name) = command.strip_prefix("sound.match_preset.") {
            let (_, label, targets) = PRESETS
                .iter()
                .find(|(each, _, _)| *each == name)
                .ok_or_else(|| format!("No loudness preset named {name}"))?;
            *self.match_job.borrow_mut() = None;
            ui.set_sound_match_targets(*targets);
            ui.set_sound_match_text(format!("{label} targets").into());
            return Ok(());
        }
        if self.match_job.borrow_mut().take().is_some() {
            ui.set_sound_match_text("Matching cancelled".into());
            return Ok(());
        }
        self.start_match(ui)
    }

    /// A copy of the project, its sequence and the selected unlocked audio
    /// clips, for a worker thread; `verb` completes "Select an unlocked
    /// audio clip to …" when there are none.
    pub(in crate::native_ui) fn selected_audio_clips(
        &self,
        ui: &PrismStudio,
        verb: &str,
    ) -> Result<(Project, SequenceId, Vec<ClipRef>), String> {
        let project = self.project.borrow();
        let project = project.as_ref().ok_or("Open a project first")?;
        let sequence = first_sequence(project)?;
        let clips: Vec<ClipRef> = selection::group_or_clip(
            project,
            &ui.get_selected_clips(),
            ui.get_selected_clip_index(),
        )?
        .into_iter()
        .filter(|clip| super::super::audio_effects_ui::is_audio(project, sequence, *clip))
        .filter(|clip| !track_locked(project, sequence, *clip))
        .collect();
        if clips.is_empty() {
            return Err(format!("Select an unlocked audio clip to {verb}"));
        }
        Ok((project.clone(), sequence, clips))
    }

    fn start_match(&self, ui: &PrismStudio) -> Result<(), String> {
        let (project, sequence, clips) = self.selected_audio_clips(ui, "match")?;
        let targets = ui.sound_match_targets();
        let clips: Vec<(ClipRef, f32)> = clips
            .into_iter()
            .map(|clip| (clip, targets[slot(project.clip_audio_type(clip.clip_id))]))
            .collect();
        let targets = clips.clone();
        let (job_project, revision) = (project.id, project.revision());
        let cancellation = ExportCancellation::new();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        let (ffmpeg, ffprobe) = (media_tool("ffmpeg"), media_tool("ffprobe"));
        std::thread::Builder::new()
            .name("prism-match-loudness".to_owned())
            .spawn(move || {
                let result = clips
                    .into_iter()
                    .map(|(clip, _)| {
                        prism_export::measure_clip_loudness(
                            (&ffmpeg, &ffprobe),
                            &project,
                            sequence,
                            clip.clip_id,
                            Some(&worker_cancellation),
                        )
                        .map(|lufs| (clip, lufs))
                    })
                    .collect::<Result<Vec<_>, _>>();
                let _ = sender.send(result);
            })
            .map_err(|error| error.to_string())?;
        *self.match_job.borrow_mut() = Some(MatchJob {
            receiver,
            cancellation,
            project: job_project,
            revision,
            sequence,
            targets,
        });
        ui.set_sound_match_text(MATCHING.into());
        Ok(())
    }

    /// Applies a finished measurement; called from the poll loop.
    pub(in crate::native_ui) fn poll_match(&self, ui: &PrismStudio) {
        let result = match self.match_job.borrow().as_ref() {
            Some(job) => match job.receiver.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err(ExportError::AudioDecode("the worker stopped".to_owned()))
                }
            },
            None => return,
        };
        let Some(job) = self.match_job.borrow_mut().take() else {
            return;
        };
        let measured = match result {
            Err(ExportError::Cancelled) => return,
            Err(error) => {
                ui.set_sound_match_text(format!("Could not measure: {error}").into());
                return;
            }
            Ok(measured) => measured,
        };
        let (commands, matched, silent, capped) = {
            let project = self.project.borrow();
            let Some(project) = project
                .as_ref()
                .filter(|project| project.id == job.project && project.revision() == job.revision)
            else {
                ui.set_sound_match_text("The clips changed; match again".into());
                return;
            };
            let (mut commands, mut matched, mut silent, mut capped) = (Vec::new(), 0, 0, 0);
            for (clip, lufs) in measured {
                let Some(lufs) = lufs else {
                    silent += 1;
                    continue;
                };
                let Some(&(_, target)) = job.targets.iter().find(|(each, _)| *each == clip) else {
                    continue;
                };
                let (more, held) = gain_commands(project, job.sequence, clip, lufs, target);
                commands.extend(more);
                matched += 1;
                capped += usize::from(held);
            }
            (commands, matched, silent, capped)
        };
        let first = job.targets.first().map(|(_, target)| *target);
        let same = job.targets.iter().all(|(_, target)| Some(*target) == first);
        let message = summary(matched, silent, capped, first.filter(|_| same));
        if !commands.is_empty() {
            if let Err(error) = self.commit_commands(ui, commands, "Match Loudness") {
                ui.set_sound_match_text(error.into());
                return;
            }
            self.update_inspector(ui);
        }
        ui.set_sound_match_text(message.into());
    }
}

fn track_locked(project: &Project, sequence: SequenceId, clip: ClipRef) -> bool {
    project
        .sequences
        .get(&sequence)
        .and_then(|sequence| {
            sequence
                .tracks
                .iter()
                .find(|track| track.id == clip.track_id)
        })
        .is_some_and(|track| track.locked)
}

#[cfg(test)]
mod tests {
    use super::summary;

    #[test]
    fn the_summary_counts_what_happened() {
        assert_eq!(
            summary(1, 0, 0, Some(-23.0)),
            "Matched 1 clip to -23.0 LUFS"
        );
        assert_eq!(
            summary(2, 0, 0, None),
            "Matched 2 clips to their types' targets"
        );
        assert_eq!(
            summary(3, 1, 2, Some(-16.0)),
            "Matched 3 clips to -16.0 LUFS; 1 silent clip left alone; 2 clips stopped at \
             the +12 dB gain limit"
        );
        assert_eq!(
            summary(0, 2, 0, Some(-23.0)),
            "Nothing to match; 2 silent clips left alone"
        );
    }
}

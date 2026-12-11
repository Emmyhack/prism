//! Find Hum in the Sound panel (`docs/QUESTIONS.md`, "Hum detection"):
//! each selected audio clip's source is checked for mains hum on a worker
//! thread; where there is some, a Hum Removal tuned to it is added (or the
//! clip's own one retuned), in one undoable step.

use super::super::{NativeExportRuntime, PrismStudio, media_tool};
use prism_audio::Hum;
use prism_commands::{ClipRef, Command};
use prism_core::{ProjectId, SequenceId};
use prism_export::{ExportCancellation, ExportError};
use prism_project::{
    AnimatedProperty, AudioEffect, AudioEffectKind, MAX_CLIP_AUDIO_EFFECTS, Project,
};
use std::fmt::Write as _;
use std::sync::mpsc;

/// What the panel says while clips are checked.
pub(in crate::native_ui) const FINDING: &str = "Listening for hum…";

type Found = Result<Vec<(ClipRef, Option<Hum>)>, ExportError>;

/// Clips being checked on a worker thread.
pub(in crate::native_ui) struct HumJob {
    receiver: mpsc::Receiver<Found>,
    cancellation: ExportCancellation,
    project: ProjectId,
    revision: u64,
    sequence: SequenceId,
}

impl Drop for HumJob {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}

#[cfg(test)]
impl HumJob {
    /// A job that has already finished with `result`, for tests.
    pub(in crate::native_ui) fn finished(
        result: Found,
        project: &Project,
        sequence: SequenceId,
    ) -> Self {
        let (sender, receiver) = mpsc::channel();
        let _ = sender.send(result);
        Self {
            receiver,
            cancellation: ExportCancellation::new(),
            project: project.id,
            revision: project.revision(),
            sequence,
        }
    }
}

/// Why a clip with hum was not changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::native_ui) enum Skipped {
    /// Its Hum Removal's frequency or harmonics are keyframed.
    Keyframed,
    /// It already has the most effects a clip may carry.
    Full,
}

/// The command that removes `hum` from `clip`: its first Hum Removal is
/// retuned (and turned on), or one is added at the end of its stack.
pub(in crate::native_ui) fn hum_command(
    project: &Project,
    sequence: SequenceId,
    clip: ClipRef,
    hum: Hum,
) -> Result<Command, Skipped> {
    let mut effects = project.clip_audio_effects(clip.clip_id).to_vec();
    let frequency_hz = (hum.frequency_hz * 20.0).round() / 20.0;
    let existing = effects
        .iter()
        .position(|effect| matches!(effect.kind, AudioEffectKind::HumRemoval { .. }));
    match existing {
        Some(index) => {
            let keyframed = project.clip_keyframes(clip.clip_id).iter().any(|key| {
                matches!(key.property, AnimatedProperty::Effect { effect, setting }
                    if usize::from(effect) == index && setting < 2)
            });
            if keyframed {
                return Err(Skipped::Keyframed);
            }
            if let AudioEffectKind::HumRemoval {
                harmonics,
                reduction_db,
                ..
            } = effects[index].kind
            {
                effects[index] = AudioEffect::new(AudioEffectKind::HumRemoval {
                    frequency_hz,
                    harmonics: harmonics.max(detected_harmonics(hum)),
                    reduction_db,
                });
            }
        }
        None if effects.len() >= MAX_CLIP_AUDIO_EFFECTS => return Err(Skipped::Full),
        None => effects.push(AudioEffect::new(AudioEffectKind::HumRemoval {
            frequency_hz,
            harmonics: detected_harmonics(hum).max(4.0),
            reduction_db: 30.0,
        })),
    }
    Ok(Command::SetClipAudioEffects {
        sequence_id: sequence,
        track_id: clip.track_id,
        clip_id: clip.clip_id,
        effects,
    })
}

/// The harmonics found, as a Hum Removal setting (1 to 8).
fn detected_harmonics(hum: Hum) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let harmonics = hum.harmonics.clamp(1, 8) as f32;
    harmonics
}

/// What the panel says afterwards: `fixed` holds each changed clip's hum
/// frequency.
pub(in crate::native_ui) fn summary(
    fixed: &[f32],
    clean: usize,
    keyframed: usize,
    full: usize,
) -> String {
    let clips = |count: usize| if count == 1 { "clip" } else { "clips" };
    let mut text = match fixed.first() {
        None => "No hum to remove".to_owned(),
        Some(first) if fixed.iter().all(|each| (each - first).abs() < 0.05) => format!(
            "Removed {first:.1} Hz hum from {} {}",
            fixed.len(),
            clips(fixed.len())
        ),
        Some(_) => format!(
            "Removed hum from {} clips at their own frequencies",
            fixed.len()
        ),
    };
    if clean > 0 && !fixed.is_empty() {
        let _ = write!(text, "; {clean} {} had none", clips(clean));
    }
    if keyframed > 0 {
        let _ = write!(
            text,
            "; {keyframed} keyframed Hum Removal {} left alone",
            if keyframed == 1 { "was" } else { "were" }
        );
    }
    if full > 0 {
        let _ = write!(
            text,
            "; {full} {} had no room for another effect",
            clips(full)
        );
    }
    text
}

impl NativeExportRuntime {
    /// `sound.find_hum` checks the selected audio clips for hum, or cancels
    /// a check that is running.
    pub(in crate::native_ui) fn find_hum_command(&self, ui: &PrismStudio) -> Result<(), String> {
        if self.hum_job.borrow_mut().take().is_some() {
            ui.set_sound_hum_text("Cancelled".into());
            return Ok(());
        }
        let (project, sequence, clips) = self.selected_audio_clips(ui, "check for hum")?;
        let (job_project, revision) = (project.id, project.revision());
        let cancellation = ExportCancellation::new();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        let (ffmpeg, ffprobe) = (media_tool("ffmpeg"), media_tool("ffprobe"));
        std::thread::Builder::new()
            .name("prism-find-hum".to_owned())
            .spawn(move || {
                let result = clips
                    .into_iter()
                    .map(|clip| {
                        prism_export::detect_clip_hum(
                            (&ffmpeg, &ffprobe),
                            &project,
                            sequence,
                            clip.clip_id,
                            Some(&worker_cancellation),
                        )
                        .map(|hum| (clip, hum))
                    })
                    .collect::<Result<Vec<_>, _>>();
                let _ = sender.send(result);
            })
            .map_err(|error| error.to_string())?;
        *self.hum_job.borrow_mut() = Some(HumJob {
            receiver,
            cancellation,
            project: job_project,
            revision,
            sequence,
        });
        ui.set_sound_hum_text(FINDING.into());
        Ok(())
    }

    /// Applies a finished check; called from the poll loop.
    pub(in crate::native_ui) fn poll_hum(&self, ui: &PrismStudio) {
        let result = match self.hum_job.borrow().as_ref() {
            Some(job) => match job.receiver.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err(ExportError::AudioDecode("the worker stopped".to_owned()))
                }
            },
            None => return,
        };
        let Some(job) = self.hum_job.borrow_mut().take() else {
            return;
        };
        let found = match result {
            Err(ExportError::Cancelled) => return,
            Err(error) => {
                ui.set_sound_hum_text(format!("Could not listen: {error}").into());
                return;
            }
            Ok(found) => found,
        };
        let (commands, message) = {
            let project = self.project.borrow();
            let Some(project) = project
                .as_ref()
                .filter(|project| project.id == job.project && project.revision() == job.revision)
            else {
                ui.set_sound_hum_text("The clips changed; find hum again".into());
                return;
            };
            let (mut commands, mut fixed, mut clean, mut keyframed, mut full) =
                (Vec::new(), Vec::new(), 0, 0, 0);
            for (clip, hum) in found {
                let Some(hum) = hum else {
                    clean += 1;
                    continue;
                };
                match hum_command(project, job.sequence, clip, hum) {
                    Ok(command) => {
                        commands.push(command);
                        fixed.push(hum.frequency_hz);
                    }
                    Err(Skipped::Keyframed) => keyframed += 1,
                    Err(Skipped::Full) => full += 1,
                }
            }
            (commands, summary(&fixed, clean, keyframed, full))
        };
        if !commands.is_empty() {
            if let Err(error) = self.commit_commands(ui, commands, "Remove Hum") {
                ui.set_sound_hum_text(error.into());
                return;
            }
            self.update_inspector(ui);
        }
        ui.set_sound_hum_text(message.into());
    }
}

#[cfg(test)]
mod tests {
    use super::summary;

    #[test]
    fn the_summary_names_the_hum_and_what_was_left() {
        assert_eq!(summary(&[], 2, 0, 0), "No hum to remove");
        assert_eq!(summary(&[50.0], 0, 0, 0), "Removed 50.0 Hz hum from 1 clip");
        assert_eq!(
            summary(&[60.0, 60.02], 1, 1, 0),
            "Removed 60.0 Hz hum from 2 clips; 1 clip had none; 1 keyframed Hum Removal \
             was left alone"
        );
        assert_eq!(
            summary(&[50.0, 60.0], 0, 0, 3),
            "Removed hum from 2 clips at their own frequencies; 3 clips had no room for \
             another effect"
        );
    }
}

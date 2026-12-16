//! Auto Tag in the Sound panel (`docs/QUESTIONS.md`, "Automatic audio
//! types"): each selected audio clip's source is listened to on a worker
//! thread and typed Dialogue, Music, SFX or Ambience by how it sounds
//! (`prism_audio::AudioKind`), in one undoable step.

use super::super::{NativeExportRuntime, PrismStudio, media_tool};
use prism_audio::AudioKind;
use prism_commands::{ClipRef, Command};
use prism_core::{ProjectId, SequenceId};
use prism_export::{ExportCancellation, ExportError};
use prism_project::AudioClipType;
use std::fmt::Write as _;
use std::sync::mpsc;

/// What the panel says while clips are listened to.
pub(in crate::native_ui) const TAGGING: &str = "Listening…";

type Heard = Result<Vec<(ClipRef, Option<AudioKind>)>, ExportError>;

/// Clips being listened to on a worker thread.
pub(in crate::native_ui) struct TagJob {
    receiver: mpsc::Receiver<Heard>,
    cancellation: ExportCancellation,
    project: ProjectId,
    revision: u64,
    sequence: SequenceId,
}

impl Drop for TagJob {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}

#[cfg(test)]
impl TagJob {
    /// A job that has already finished with `result`, for tests.
    pub(in crate::native_ui) fn finished(
        result: Heard,
        project: &prism_project::Project,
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

/// The audio type for what a clip was heard to hold.
#[must_use]
pub(in crate::native_ui) const fn clip_type(kind: AudioKind) -> AudioClipType {
    match kind {
        AudioKind::Dialogue => AudioClipType::Dialogue,
        AudioKind::Music => AudioClipType::Music,
        AudioKind::Effects => AudioClipType::Sfx,
        AudioKind::Ambience => AudioClipType::Ambience,
    }
}

/// What the panel says afterwards: how many clips were heard as each type
/// (in [`AudioClipType::ALL`] order), and how many were silent.
pub(in crate::native_ui) fn summary(counts: [usize; 4], silent: usize) -> String {
    let clips = |count: usize| if count == 1 { "clip" } else { "clips" };
    let tagged: usize = counts.iter().sum();
    let mut text = if tagged == 0 {
        "Nothing to tag".to_owned()
    } else {
        let kinds: Vec<String> = AudioClipType::ALL
            .iter()
            .zip(counts)
            .filter(|(_, count)| *count > 0)
            .map(|(kind, count)| format!("{count} {}", kind.label()))
            .collect();
        format!("Tagged {tagged} {}: {}", clips(tagged), kinds.join(", "))
    };
    if silent > 0 {
        let _ = write!(
            text,
            "; {silent} {} too short or silent",
            if silent == 1 {
                "clip was"
            } else {
                "clips were"
            }
        );
    }
    text
}

impl NativeExportRuntime {
    /// `sound.auto_tag` listens to the selected audio clips and types them,
    /// or cancels listening that is running.
    pub(in crate::native_ui) fn auto_tag_command(&self, ui: &PrismStudio) -> Result<(), String> {
        if self.tag_job.borrow_mut().take().is_some() {
            ui.set_sound_tag_text("Cancelled".into());
            return Ok(());
        }
        let (project, sequence, clips) = self.selected_audio_clips(ui, "tag")?;
        let (job_project, revision) = (project.id, project.revision());
        let cancellation = ExportCancellation::new();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        let (ffmpeg, ffprobe) = (media_tool("ffmpeg"), media_tool("ffprobe"));
        std::thread::Builder::new()
            .name("prism-auto-tag".to_owned())
            .spawn(move || {
                let result = clips
                    .into_iter()
                    .map(|clip| {
                        prism_export::detect_clip_audio_kind(
                            (&ffmpeg, &ffprobe),
                            &project,
                            sequence,
                            clip.clip_id,
                            Some(&worker_cancellation),
                        )
                        .map(|traits| (clip, traits.map(|traits| traits.kind())))
                    })
                    .collect::<Result<Vec<_>, _>>();
                let _ = sender.send(result);
            })
            .map_err(|error| error.to_string())?;
        *self.tag_job.borrow_mut() = Some(TagJob {
            receiver,
            cancellation,
            project: job_project,
            revision,
            sequence,
        });
        ui.set_sound_tag_text(TAGGING.into());
        Ok(())
    }

    /// Applies finished listening; called from the poll loop.
    pub(in crate::native_ui) fn poll_auto_tag(&self, ui: &PrismStudio) {
        let result = match self.tag_job.borrow().as_ref() {
            Some(job) => match job.receiver.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err(ExportError::AudioDecode("the worker stopped".to_owned()))
                }
            },
            None => return,
        };
        let Some(job) = self.tag_job.borrow_mut().take() else {
            return;
        };
        let heard = match result {
            Err(ExportError::Cancelled) => return,
            Err(error) => {
                ui.set_sound_tag_text(format!("Could not listen: {error}").into());
                return;
            }
            Ok(heard) => heard,
        };
        let (commands, message) = {
            let project = self.project.borrow();
            let Some(project) = project
                .as_ref()
                .filter(|project| project.id == job.project && project.revision() == job.revision)
            else {
                ui.set_sound_tag_text("The clips changed; auto tag again".into());
                return;
            };
            let (mut commands, mut counts, mut silent) = (Vec::new(), [0; 4], 0);
            for (clip, kind) in heard {
                let Some(kind) = kind.map(clip_type) else {
                    silent += 1;
                    continue;
                };
                if let Some(slot) = AudioClipType::ALL.iter().position(|each| *each == kind) {
                    counts[slot] += 1;
                }
                if project.clip_audio_type(clip.clip_id) != Some(kind) {
                    commands.push(Command::SetClipAudioType {
                        sequence_id: job.sequence,
                        track_id: clip.track_id,
                        clip_id: clip.clip_id,
                        kind: Some(kind),
                    });
                }
            }
            (commands, summary(counts, silent))
        };
        if !commands.is_empty() {
            if let Err(error) = self.commit_commands(ui, commands, "Auto Tag Audio") {
                ui.set_sound_tag_text(error.into());
                return;
            }
            self.update_inspector(ui);
        }
        ui.set_sound_tag_text(message.into());
    }
}

#[cfg(test)]
mod tests {
    use super::summary;

    #[test]
    fn the_summary_counts_each_type() {
        assert_eq!(summary([0; 4], 0), "Nothing to tag");
        assert_eq!(summary([1, 0, 0, 0], 0), "Tagged 1 clip: 1 Dialogue");
        assert_eq!(
            summary([2, 1, 0, 1], 1),
            "Tagged 4 clips: 2 Dialogue, 1 Music, 1 Ambience; 1 clip was too short or silent"
        );
        assert_eq!(
            summary([0, 0, 0, 0], 2),
            "Nothing to tag; 2 clips were too short or silent"
        );
    }
}

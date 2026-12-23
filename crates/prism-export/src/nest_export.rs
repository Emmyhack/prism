//! Nested sequences in export (`docs/QUESTIONS.md`, "Nested sequences").
//! Before a sequence exports, each sequence it nests is rendered with the
//! same sequence export to a temporary file, innermost first, and the nest's
//! media points at that file. Paths that do not render nests refuse them.

use super::{
    BasicMp4Exporter, CaptionExport, ExportCancellation, ExportError, SequenceMp4ExportRequest,
};
use prism_core::SequenceId;
use prism_project::{MediaAsset, Project, Sequence};
use std::path::PathBuf;

/// Video bitrate of a nested sequence's intermediate render, high enough
/// that the second encode costs little.
const NEST_VIDEO_KBPS: u32 = 60_000;
/// Audio bitrate of a nested sequence's intermediate render.
const NEST_AUDIO_KBPS: u32 = 320;

/// Refuses a sequence with an adjustment layer, for paths that render one
/// track alone: an adjustment layer needs the tracks beneath it.
pub(crate) fn refuse_adjustments(
    project: &Project,
    sequence: &Sequence,
) -> Result<(), ExportError> {
    match sequence
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .find(|clip| project.is_adjustment_media(clip.media_id))
    {
        Some(clip) => Err(ExportError::AdjustmentLayerNotExported(clip.id)),
        None => Ok(()),
    }
}

/// Refuses a sequence with a clip that nests another sequence whose render
/// has not replaced it.
pub(crate) fn refuse_nests(project: &Project, sequence: &Sequence) -> Result<(), ExportError> {
    match sequence
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .find(|clip| {
            project
                .media
                .get(&clip.media_id)
                .is_some_and(MediaAsset::is_nested_sequence)
        }) {
        Some(clip) => Err(ExportError::NestedSequenceNotExported(clip.id)),
        None => Ok(()),
    }
}

/// The renders of the sequences one export nests, deleted when dropped.
pub(crate) struct NestRenders {
    project: Option<Project>,
    files: Vec<PathBuf>,
}

impl Drop for NestRenders {
    fn drop(&mut self) {
        for file in &self.files {
            let _ = std::fs::remove_file(file);
        }
    }
}

impl NestRenders {
    /// The project with every nest in `sequence_id` pointing at its render,
    /// or `None` when the sequence nests nothing.
    pub(crate) fn project(&self) -> Option<&Project> {
        self.project.as_ref()
    }

    /// Renders each sequence that `sequence_id` nests at its own frame size
    /// and the export's frame rate. Deeper nests render inside those exports.
    pub(crate) fn render(
        exporter: &BasicMp4Exporter,
        project: &Project,
        sequence_id: SequenceId,
        frame_rate: prism_timeline::RationalTime,
        cancellation: Option<&ExportCancellation>,
    ) -> Result<Self, ExportError> {
        let mut renders = Self {
            project: None,
            files: Vec::new(),
        };
        let nested = project.sequences_nested_in(sequence_id);
        if nested.is_empty() {
            return Ok(renders);
        }
        let mut resolved = project.clone();
        for inner in nested {
            let nest = project
                .nest_of_sequence(inner)
                .ok_or(ExportError::MissingMedia)?;
            check_ranges(project, sequence_id, inner, nest)?;
            let canvas = project
                .sequence_canvas(inner)
                .ok_or(ExportError::SequenceNotFound)?;
            let output =
                std::env::temp_dir().join(format!("prism-nest-{}.mp4", uuid::Uuid::new_v4()));
            let request = SequenceMp4ExportRequest {
                width: canvas.width,
                height: canvas.height,
                frame_rate,
                video_bitrate_kbps: NEST_VIDEO_KBPS,
                audio_bitrate_kbps: NEST_AUDIO_KBPS,
                output: output.clone(),
            };
            exporter.export_sequence_with_captions(
                project,
                inner,
                &request,
                CaptionExport::default(),
                cancellation,
                |_| {},
            )?;
            renders.files.push(output.clone());
            if let Some(asset) = resolved.media.get_mut(&nest) {
                asset.source_path = output.to_string_lossy().into_owned();
            }
        }
        renders.project = Some(resolved);
        Ok(renders)
    }
}

/// Refuses a clip that shows past the end of the sequence it nests.
fn check_ranges(
    project: &Project,
    sequence_id: SequenceId,
    inner: SequenceId,
    nest: prism_core::MediaAssetId,
) -> Result<(), ExportError> {
    let end = project
        .sequences
        .get(&inner)
        .ok_or(ExportError::SequenceNotFound)?
        .duration()?;
    for clip in project
        .sequences
        .get(&sequence_id)
        .into_iter()
        .flat_map(|sequence| &sequence.tracks)
        .flat_map(|track| &track.clips)
        .filter(|clip| clip.media_id == nest)
    {
        if clip.source_start.checked_add(clip.source_duration)? > end {
            return Err(ExportError::NestRangeBeyondSequence(clip.id));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{ExportError, plan_sequence_export, plan_single_video_track};
    use prism_commands::{Command, CommandEngine};
    use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
    use prism_project::{Project, TrackKind};
    use prism_timeline::RationalTime;

    #[test]
    fn planning_and_single_track_export_refuse_a_nest() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Nest");
        let (outer, inner, track, nest, clip) = (
            SequenceId::new(),
            SequenceId::new(),
            TrackId::new(),
            MediaAssetId::new(),
            ClipId::new(),
        );
        CommandEngine::execute_transaction(
            &mut project,
            "Nest",
            vec![
                Command::CreateSequence {
                    id: inner,
                    name: "Inner".to_owned(),
                },
                Command::CreateSequence {
                    id: outer,
                    name: "Outer".to_owned(),
                },
                Command::CreateTrack {
                    sequence_id: outer,
                    id: track,
                    kind: TrackKind::Video,
                },
                Command::NestSequence {
                    id: nest,
                    sequence_id: inner,
                },
                Command::InsertClip {
                    sequence_id: outer,
                    track_id: track,
                    id: clip,
                    media_id: nest,
                    timeline_start: RationalTime::ZERO,
                    source_start: RationalTime::ZERO,
                    source_duration: RationalTime::from_integer(2),
                },
            ],
        )?;
        assert!(matches!(
            plan_sequence_export(&project, outer),
            Err(ExportError::NestedSequenceNotExported(id)) if id == clip
        ));
        assert!(matches!(
            plan_single_video_track(&project, outer, track),
            Err(ExportError::NestedSequenceNotExported(id)) if id == clip
        ));
        Ok(())
    }
}

//! Nested sequences in export (`docs/QUESTIONS.md`, "Nested sequences"):
//! refused until export renders the inner sequence (step 2).

use super::ExportError;
use prism_project::{Project, Sequence};

/// Refuses a sequence with a clip that nests another sequence.
pub(crate) fn refuse_nests(project: &Project, sequence: &Sequence) -> Result<(), ExportError> {
    match sequence
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .find(|clip| {
            project
                .media
                .get(&clip.media_id)
                .is_some_and(prism_project::MediaAsset::is_nested_sequence)
        }) {
        Some(clip) => Err(ExportError::NestedSequenceNotExported(clip.id)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use crate::{ExportError, plan_sequence_export, plan_single_video_track};
    use prism_commands::{Command, CommandEngine};
    use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
    use prism_project::{Project, TrackKind};
    use prism_timeline::RationalTime;

    #[test]
    fn export_refuses_a_nested_sequence_for_now() -> Result<(), Box<dyn std::error::Error>> {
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

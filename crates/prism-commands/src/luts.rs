//! Project LUTs (`docs/QUESTIONS.md`, "LUTs"): listing a LUT file and
//! pointing a listed LUT at another file.

use super::{CommandError, Event};
use prism_core::LutId;
use prism_project::Project;

fn checked(source_path: &str) -> Result<(), CommandError> {
    if source_path.trim().is_empty() {
        return Err(CommandError::EmptyField {
            field: "source_path",
        });
    }
    Ok(())
}

pub(super) fn add_lut(
    project: &mut Project,
    id: LutId,
    source_path: String,
) -> Result<Event, CommandError> {
    checked(&source_path)?;
    if project.lut_path(id).is_some() {
        return Err(CommandError::DuplicateId);
    }
    project.set_lut_path(id, source_path);
    Ok(Event::LutChanged { id })
}

pub(super) fn relink_lut(
    project: &mut Project,
    id: LutId,
    source_path: String,
) -> Result<Event, CommandError> {
    checked(&source_path)?;
    if project.lut_path(id).is_none() {
        return Err(CommandError::LutNotFound);
    }
    project.set_lut_path(id, source_path);
    Ok(Event::LutChanged { id })
}

#[cfg(test)]
mod tests {
    use crate::{Command, CommandEngine, CommandError};
    use prism_core::{ClipId, LutId, MediaAssetId, SequenceId, TrackId};
    use prism_project::{Project, TrackKind, VideoEffect, VideoEffectKind};
    use prism_timeline::RationalTime;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn a_lut_is_added_with_its_effect_relinked_and_dropped_when_unused() -> TestResult {
        let mut project = Project::new("LUTs");
        let (media_id, sequence_id, track_id, clip_id) = (
            MediaAssetId::new(),
            SequenceId::new(),
            TrackId::new(),
            ClipId::new(),
        );
        let lut = LutId::new();
        let effects = |effects: Vec<VideoEffect>| Command::SetClipEffects {
            sequence_id,
            track_id,
            clip_id,
            effects,
        };
        CommandEngine::execute_transaction(
            &mut project,
            "Setup",
            vec![
                Command::ImportMedia {
                    id: media_id,
                    source_path: "/media/a.mov".to_owned(),
                },
                Command::CreateSequence {
                    id: sequence_id,
                    name: "Main".to_owned(),
                },
                Command::CreateTrack {
                    sequence_id,
                    id: track_id,
                    kind: TrackKind::Video,
                },
                Command::InsertClip {
                    sequence_id,
                    track_id,
                    id: clip_id,
                    media_id,
                    timeline_start: RationalTime::ZERO,
                    source_start: RationalTime::ZERO,
                    source_duration: RationalTime::from_integer(2),
                },
                Command::AddLut {
                    id: lut,
                    source_path: "/looks/film.cube".to_owned(),
                },
                effects(vec![VideoEffect::new(VideoEffectKind::Lut {
                    lut,
                    intensity: 1.0,
                })]),
            ],
        )?;
        assert_eq!(project.lut_path(lut), Some("/looks/film.cube"));
        CommandEngine::execute(
            &mut project,
            Command::RelinkLut {
                id: lut,
                source_path: "/moved/film.cube".to_owned(),
            },
        )?;
        assert_eq!(project.lut_path(lut), Some("/moved/film.cube"));
        // An effect may not use a LUT the project does not list.
        let unknown = VideoEffect::new(VideoEffectKind::Lut {
            lut: LutId::new(),
            intensity: 1.0,
        });
        assert!(CommandEngine::execute(&mut project, effects(vec![unknown])).is_err());
        assert!(matches!(
            CommandEngine::execute(
                &mut project,
                Command::RelinkLut {
                    id: LutId::new(),
                    source_path: "/x.cube".to_owned()
                }
            ),
            Err(CommandError::LutNotFound)
        ));
        // Removing the effect drops the LUT.
        CommandEngine::execute(&mut project, effects(Vec::new()))?;
        assert!(project.luts().is_empty());
        Ok(())
    }
}

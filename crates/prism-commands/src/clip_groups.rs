//! Group and Ungroup (`docs/QUESTIONS.md`, "Clip groups").

use super::operations::ensure_track_editable;
use super::{ClipId, CommandError, Event, Project, SequenceId};
use prism_core::GroupId;
use prism_project::ClipGroup;
use std::collections::BTreeSet;

/// Ensures every clip is in `sequence_id` on an unlocked track.
fn ensure_members_editable(
    project: &Project,
    sequence_id: SequenceId,
    clips: &BTreeSet<ClipId>,
) -> Result<(), CommandError> {
    let sequence = project
        .sequences
        .get(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    for clip_id in clips {
        let track = sequence
            .tracks
            .iter()
            .find(|track| track.clips.iter().any(|clip| clip.id == *clip_id))
            .ok_or(CommandError::ClipNotFound)?;
        ensure_track_editable(track)?;
    }
    Ok(())
}

pub(super) fn group_clips(
    project: &mut Project,
    sequence_id: SequenceId,
    group_id: GroupId,
    clip_ids: &[ClipId],
) -> Result<Event, CommandError> {
    let clips: BTreeSet<ClipId> = clip_ids.iter().copied().collect();
    if clips.len() != clip_ids.len() || project.all_clip_groups().contains_key(&group_id) {
        return Err(CommandError::DuplicateId);
    }
    if clips.len() < 2 {
        return Err(CommandError::InvalidGroup(
            "a group needs two or more clips",
        ));
    }
    ensure_members_editable(project, sequence_id, &clips)?;
    if clips
        .iter()
        .any(|clip| project.group_of_clip(*clip).is_some())
    {
        return Err(CommandError::InvalidGroup("a clip is already in a group"));
    }
    let clip_count = clips.len();
    project.insert_clip_group(ClipGroup {
        id: group_id,
        sequence_id,
        clips,
    });
    Ok(Event::ClipsGrouped {
        id: group_id,
        clip_count,
    })
}

pub(super) fn ungroup_clips(
    project: &mut Project,
    sequence_id: SequenceId,
    group_id: GroupId,
) -> Result<Event, CommandError> {
    let clips = match project.all_clip_groups().get(&group_id) {
        Some(group) if group.sequence_id == sequence_id => group.clips.clone(),
        _ => return Err(CommandError::GroupNotFound),
    };
    ensure_members_editable(project, sequence_id, &clips)?;
    project.remove_clip_group(group_id);
    Ok(Event::ClipsUngrouped { id: group_id })
}

#[cfg(test)]
mod tests {
    use crate::{Command, CommandEngine, CommandError};
    use prism_core::{ClipId, GroupId, MediaAssetId, SequenceId, TrackId};
    use prism_project::{Project, TrackKind};
    use prism_timeline::RationalTime;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    /// Three clips on one video track and one on an audio track.
    fn setup() -> Result<(Project, SequenceId, [TrackId; 2], [ClipId; 4]), CommandError> {
        let mut project = Project::new("Groups");
        let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
        let tracks = [TrackId::new(), TrackId::new()];
        let clips = [ClipId::new(), ClipId::new(), ClipId::new(), ClipId::new()];
        let mut commands = vec![
            Command::ImportMedia {
                id: media_id,
                source_path: "take.mov".to_owned(),
            },
            Command::CreateSequence {
                id: sequence_id,
                name: "Main".to_owned(),
            },
            Command::CreateTrack {
                sequence_id,
                id: tracks[0],
                kind: TrackKind::Video,
            },
            Command::CreateTrack {
                sequence_id,
                id: tracks[1],
                kind: TrackKind::Audio,
            },
        ];
        for ((index, id), start) in clips.iter().enumerate().zip([0, 3, 6, 0]) {
            let on_audio = index == 3;
            commands.push(Command::InsertClip {
                sequence_id,
                track_id: tracks[usize::from(on_audio)],
                id: *id,
                media_id,
                timeline_start: RationalTime::from_integer(start),
                source_start: RationalTime::ZERO,
                source_duration: RationalTime::from_integer(2),
            });
        }
        CommandEngine::execute_transaction(&mut project, "Setup", commands)?;
        Ok((project, sequence_id, tracks, clips))
    }

    #[test]
    fn groups_take_clips_on_one_track_or_several_and_dissolve_when_emptied() -> TestResult {
        let (mut project, sequence_id, tracks, clips) = setup()?;
        let group_id = GroupId::new();
        let group = |clip_ids: Vec<ClipId>, group_id| Command::GroupClips {
            sequence_id,
            group_id,
            clip_ids,
        };
        assert!(matches!(
            CommandEngine::execute(&mut project, group(vec![clips[0]], group_id)),
            Err(CommandError::InvalidGroup(_))
        ));
        // Two clips on the same track and one on another may be grouped.
        CommandEngine::execute(
            &mut project,
            group(vec![clips[0], clips[1], clips[3]], group_id),
        )?;
        assert_eq!(
            project.group_of_clip(clips[1]).map(|g| g.clips.len()),
            Some(3)
        );
        assert!(matches!(
            CommandEngine::execute(
                &mut project,
                group(vec![clips[1], clips[2]], GroupId::new())
            ),
            Err(CommandError::InvalidGroup(_))
        ));
        // Deleting members drops them; the last pair's group dissolves with one.
        for clip_id in [clips[3], clips[1]] {
            let track_id = tracks[usize::from(clip_id == clips[3])];
            CommandEngine::execute(
                &mut project,
                Command::DeleteClip {
                    sequence_id,
                    track_id,
                    clip_id,
                },
            )?;
        }
        assert_eq!(project.clip_groups().count(), 0);

        // Ungroup dissolves a group and leaves its clips in place.
        let (mut project, sequence_id, tracks, clips) = setup()?;
        let group_id = GroupId::new();
        CommandEngine::execute(
            &mut project,
            Command::GroupClips {
                sequence_id,
                group_id,
                clip_ids: vec![clips[0], clips[2]],
            },
        )?;
        CommandEngine::execute(
            &mut project,
            Command::UngroupClips {
                sequence_id,
                group_id,
            },
        )?;
        assert_eq!(project.clip_groups().count(), 0);
        assert_eq!(project.sequences[&sequence_id].tracks[0].clips.len(), 3);
        assert!(matches!(
            CommandEngine::execute(
                &mut project,
                Command::UngroupClips {
                    sequence_id,
                    group_id,
                },
            ),
            Err(CommandError::GroupNotFound)
        ));
        // A locked track's clips cannot be grouped.
        CommandEngine::execute(
            &mut project,
            Command::SetTrackLocked {
                sequence_id,
                track_id: tracks[0],
                locked: true,
            },
        )?;
        assert!(
            CommandEngine::execute(
                &mut project,
                Command::GroupClips {
                    sequence_id,
                    group_id: GroupId::new(),
                    clip_ids: vec![clips[0], clips[1]],
                },
            )
            .is_err()
        );
        Ok(())
    }
}

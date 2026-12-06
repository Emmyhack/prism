//! Studio track targeting (Task 7 contract item 1).
//!
//! Targets are view state, not project state: Studio keeps the targeted
//! track IDs in the `track-targets` UI property (comma-separated canonical
//! UUIDs), saves them with the per-project workspace, and passes the
//! resolved tracks to each edit explicitly. Locked tracks are never targets.

use super::PrismStudio;
use super::toolkit::Model;
use prism_core::TrackId;
use prism_project::{Project, Sequence, TrackKind};
use std::collections::BTreeSet;

fn key(track_id: TrackId) -> String {
    track_id.as_uuid().to_string()
}

/// Parses the `track-targets` property into a set of track ID strings.
pub(super) fn parse(text: &str) -> BTreeSet<String> {
    text.split(',')
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .collect()
}

fn format(targets: &BTreeSet<String>) -> String {
    targets.iter().cloned().collect::<Vec<_>>().join(",")
}

/// Unlocked targeted tracks of `sequence`, top to bottom.
pub(super) fn targeted_tracks(sequence: &Sequence, text: &str) -> Vec<TrackId> {
    let targets = parse(text);
    sequence
        .tracks
        .iter()
        .filter(|track| !track.locked && targets.contains(&key(track.id)))
        .map(|track| track.id)
        .collect()
}

/// The video slot precedes the audio slot.
pub(super) fn patch_slot(kind: TrackKind) -> usize {
    usize::from(kind == TrackKind::Audio)
}

/// Explicit source patches override regular track targets of the same kind.
pub(super) fn source_targets(
    sequence: &Sequence,
    targets: &str,
    patches: [Option<TrackId>; 2],
) -> Vec<TrackId> {
    let mut resolved = targeted_tracks(sequence, targets);
    for patch in patches.into_iter().flatten() {
        if let Some(track) = sequence.tracks.iter().find(|track| track.id == patch) {
            resolved.retain(|id| {
                sequence
                    .tracks
                    .iter()
                    .any(|candidate| candidate.id == *id && candidate.kind != track.kind)
            });
            resolved.push(patch);
        }
    }
    resolved
}

/// The `track-targets` text with `track_id` toggled.
pub(super) fn toggle(text: &str, track_id: TrackId) -> String {
    let mut targets = parse(text);
    let id = key(track_id);
    if !targets.remove(&id) {
        targets.insert(id);
    }
    format(&targets)
}

/// Updates each track row's `targeted` flag from the `track-targets` property.
pub(super) fn refresh(ui: &PrismStudio, project: Option<&Project>) {
    let Some(sequence) = project.and_then(|project| project.sequences.values().next()) else {
        return;
    };
    let targets = parse(&ui.get_track_targets());
    let rows = ui.get_tracks();
    for (index, track) in sequence.tracks.iter().enumerate() {
        if let Some(mut row) = rows.row_data(index) {
            let targeted = !track.locked && targets.contains(&key(track.id));
            let patched = ui.source_patches().contains(&Some(track.id));
            if row.targeted != targeted || row.source_patched != patched {
                row.targeted = targeted;
                row.source_patched = patched;
                rows.set_row_data(index, row);
            }
        }
    }
}

/// A `TrackItem` flag for one track, used when the rows are rebuilt.
pub(super) fn is_targeted(ui: &PrismStudio, track_id: TrackId, locked: bool) -> bool {
    !locked && parse(&ui.get_track_targets()).contains(&key(track_id))
}

#[cfg(test)]
mod tests {
    use super::{parse, source_targets, targeted_tracks, toggle};
    use prism_commands::{Command, CommandEngine, PasteMode};
    use prism_core::TrackId;
    use prism_project::{Project, TrackKind};
    use prism_timeline::RationalTime;

    fn s(seconds: i64) -> RationalTime {
        RationalTime::from_integer(seconds)
    }

    #[test]
    fn add_edit_cuts_only_targeted_crossings_and_preserves_linked_pairs()
    -> Result<(), Box<dyn std::error::Error>> {
        let (mut project, empty) = project()?;
        let sequence = project
            .sequences
            .values()
            .next()
            .ok_or("missing sequence")?;
        let video_track = sequence
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Video && track.id != empty)
            .ok_or("missing video")?;
        let video = video_track.id;
        let first_clip = video_track.clips.first().ok_or("missing imported clip")?.id;
        let audio = sequence
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Audio)
            .ok_or("missing audio")?
            .id;
        let first_link = project
            .link_of_clip(first_clip)
            .ok_or("missing imported link")?
            .id;
        project.remove_clip_link(first_link);
        let targets = video.as_uuid().to_string();
        let split = |project: &Project, at| {
            super::super::split_crossing_commands(project, s(at), Some(&targets))
        };
        assert!(
            super::super::split_crossing_commands(
                &project,
                s(1),
                Some(&empty.as_uuid().to_string())
            )
            .is_err()
        );
        assert!(split(&project, 0).is_err());
        let commands = split(&project, 1)?;
        let undo =
            CommandEngine::execute_transaction(&mut project, "Targeted Add Edit", commands)?.undo;
        let count = |project: &Project, id| {
            project
                .sequences
                .values()
                .next()
                .and_then(|sequence| sequence.tracks.iter().find(|track| track.id == id))
                .map(|track| track.clips.len())
        };
        assert_eq!(count(&project, video), Some(3));
        assert_eq!(count(&project, audio), Some(2));
        undo.apply(&mut project)?;
        let commands = split(&project, 4)?;
        assert_eq!(commands.len(), 1);
        CommandEngine::execute_transaction(&mut project, "Linked Add Edit", commands)?;
        assert_eq!(count(&project, video), Some(3));
        assert_eq!(count(&project, audio), Some(3));
        Ok(())
    }

    /// Linked A/V pairs at 0-3 s and 3-6 s
    /// (selection index 1), then an empty second video track at the bottom.
    fn project() -> Result<(Project, TrackId), Box<dyn std::error::Error>> {
        let mut project = Project::new("Targets");
        super::super::insert_stream_media_into_project(
            &mut project,
            std::path::Path::new("interview.mp4"),
            s(3),
            true,
            true,
            None,
        )?;
        let media_id = *project.media.keys().next().ok_or("missing media")?;
        let append =
            super::super::append_source_commands(&project, media_id, RationalTime::ZERO, s(3))?;
        CommandEngine::execute_transaction(&mut project, "Append", append)?;
        let sequence_id = *project.sequences.keys().next().ok_or("missing sequence")?;
        let second = TrackId::new();
        CommandEngine::execute(
            &mut project,
            Command::CreateTrack {
                sequence_id,
                id: second,
                kind: TrackKind::Video,
            },
        )?;
        Ok((project, second))
    }

    #[test]
    fn toggling_and_resolving_targets_skips_locked_and_unknown_tracks()
    -> Result<(), Box<dyn std::error::Error>> {
        let (mut project, second) = project()?;
        let text = toggle("", second);
        assert_eq!(parse(&text).len(), 1);
        let stale = toggle(&text, TrackId::new());
        let sequence = project
            .sequences
            .values()
            .next()
            .ok_or("missing sequence")?;
        assert_eq!(targeted_tracks(sequence, &stale), vec![second]);
        assert!(toggle(&text, second).is_empty(), "toggling again clears it");
        let sequence = project
            .sequences
            .values_mut()
            .next()
            .ok_or("missing sequence")?;
        for track in &mut sequence.tracks {
            track.locked = track.id == second;
        }
        let sequence = project
            .sequences
            .values()
            .next()
            .ok_or("missing sequence")?;
        assert!(targeted_tracks(sequence, &text).is_empty());
        Ok(())
    }

    #[test]
    fn source_patch_overrides_only_its_stream_kind() -> Result<(), Box<dyn std::error::Error>> {
        let (mut project, second) = project()?;
        let sequence_id = *project.sequences.keys().next().ok_or("missing sequence")?;
        let sequence = project
            .sequences
            .get(&sequence_id)
            .ok_or("missing sequence")?;
        let first = sequence
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Video && track.id != second)
            .ok_or("missing video track")?
            .id;
        let audio = sequence
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Audio)
            .ok_or("missing audio track")?
            .id;
        let targets = toggle(&toggle("", first), audio);
        let patched = source_targets(sequence, &targets, [Some(second), None]);
        assert_eq!(patched, [audio, second]);
        assert!(targeted_tracks(sequence, &targets).contains(&first));

        let media_id = *project.media.keys().next().ok_or("missing media")?;
        let commands = super::super::source_edit_commands(
            &project,
            media_id,
            RationalTime::ZERO,
            s(1),
            s(5),
            true.into(),
            &patched,
        )?;
        let Some(Command::OverwriteEdit { placements, .. }) = commands.last() else {
            return Err("expected an overwrite edit".into());
        };
        assert_eq!(
            placements
                .iter()
                .map(|placement| placement.track_id)
                .collect::<Vec<_>>(),
            [second, audio]
        );

        let sequence = project
            .sequences
            .get_mut(&sequence_id)
            .ok_or("missing sequence")?;
        sequence
            .tracks
            .iter_mut()
            .find(|track| track.id == second)
            .ok_or("missing patch track")?
            .locked = true;
        assert!(
            super::super::source_edit_commands(
                &project,
                media_id,
                RationalTime::ZERO,
                s(1),
                s(5),
                true.into(),
                &patched,
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn source_edits_and_paste_use_the_targeted_track() -> Result<(), Box<dyn std::error::Error>> {
        let (project, second) = project()?;
        let media_id = *project.media.keys().next().ok_or("missing media")?;
        let commands = super::super::source_edit_commands(
            &project,
            media_id,
            RationalTime::ZERO,
            s(1),
            s(5),
            true.into(),
            &[second],
        )?;
        let Some(Command::OverwriteEdit { placements, .. }) = commands.last() else {
            return Err("expected an overwrite edit".into());
        };
        assert!(
            placements
                .iter()
                .any(|placement| placement.track_id == second)
        );

        // With the bottom video track targeted, a video-only paste starts
        // there, while a linked A/V copy no longer fits below it.
        let payload = super::super::clipboard::copy_selected(&project, 1)?;
        assert_eq!(payload.clips.len(), 2, "video plus linked audio");
        let video_only = prism_commands::ClipboardPayload {
            clips: payload
                .clips
                .iter()
                .filter(|clip| clip.track_kind == TrackKind::Video)
                .map(|clip| prism_commands::ClipboardClip {
                    track_offset: 0,
                    ..clip.clone()
                })
                .collect(),
            links: Vec::new(),
            ..payload.clone()
        };
        let paste = super::super::clipboard::paste_command(
            &project,
            &video_only,
            s(7),
            PasteMode::Overwrite,
            &[second],
        )?;
        let Command::PasteClips { base_track_id, .. } = paste else {
            return Err("expected a paste".into());
        };
        assert_eq!(base_track_id, second);
        let error = super::super::clipboard::paste_command(
            &project,
            &payload,
            s(7),
            PasteMode::Overwrite,
            &[second],
        )
        .err()
        .ok_or("an A/V layout should not fit below the last track")?;
        assert!(error.contains("targeted"));
        Ok(())
    }
}

//! Edits may not reach past the end of a clip's source file.
//!
//! The project does not record how long each media file is, so the command
//! engine cannot check this. Studio checks every clip an edit adds or
//! changes against the file's probed length before the edit is committed;
//! without this, a slip, slide, roll or trim past the last frame is accepted
//! and only fails at export.

use super::{NativeExportRuntime, source_length};
use prism_core::{ClipId, MediaAssetId};
use prism_project::Project;
use prism_timeline::RationalTime;
use std::collections::BTreeMap;
use std::path::Path;

/// Every timeline clip's media and source range, by clip.
fn ranges(project: &Project) -> BTreeMap<ClipId, (MediaAssetId, RationalTime, RationalTime)> {
    project
        .sequences
        .values()
        .flat_map(|sequence| &sequence.tracks)
        .flat_map(|track| &track.clips)
        .map(|clip| {
            (
                clip.id,
                (clip.media_id, clip.source_start, clip.source_duration),
            )
        })
        .collect()
}

impl NativeExportRuntime {
    /// Refuses `after` when a clip it adds or changes ends past its source.
    pub(super) fn check_source_bounds(
        &self,
        before: &Project,
        after: &Project,
    ) -> Result<(), String> {
        let previous = ranges(before);
        // How far each media already reaches on the timeline: an edit that
        // reaches no further (a split, a move) is never refused, even in a
        // project whose clips already overrun their source.
        let mut reach: BTreeMap<MediaAssetId, RationalTime> = BTreeMap::new();
        for (media_id, start, duration) in previous.values() {
            if let Ok(end) = start.checked_add(*duration) {
                let entry = reach.entry(*media_id).or_insert(end);
                *entry = (*entry).max(end);
            }
        }
        for (clip_id, range) in ranges(after) {
            if previous.get(&clip_id) == Some(&range) {
                continue;
            }
            let (media_id, start, duration) = range;
            let Some(asset) = after.media.get(&media_id) else {
                continue;
            };
            let Some(length) = self.media_length(after, media_id) else {
                continue;
            };
            let end = start
                .checked_add(duration)
                .map_err(|error| error.to_string())?;
            let slack = RationalTime::new(1, 1000).map_err(|error| error.to_string())?;
            let already = reach.get(&media_id).is_some_and(|reached| end <= *reached);
            if !already
                && end
                    > length
                        .checked_add(slack)
                        .map_err(|error| error.to_string())?
            {
                let name = Path::new(&asset.source_path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(&asset.source_path);
                return Err(format!(
                    "Not enough media: {name} ends at {}; this edit needs {}",
                    self.display_timecode(length),
                    self.display_timecode(end)
                ));
            }
        }
        Ok(())
    }

    /// How long `media_id` lasts in source time: its file's length, read at
    /// the rate set in Interpret Footage (#668). `None` as for
    /// [`Self::source_length_cached`].
    pub(super) fn media_length(
        &self,
        project: &Project,
        media_id: MediaAssetId,
    ) -> Option<RationalTime> {
        let asset = project.media.get(&media_id)?;
        let length = self.source_length_cached(&asset.source_path)?;
        project.source_time_of_file(media_id, length).ok()
    }

    /// The probed length of a source file; `None` for a still (any length)
    /// or a file that cannot be read (offline: nothing to check against).
    /// Keyed by path, so a relinked source is probed again.
    pub(super) fn source_length_cached(&self, path: &str) -> Option<RationalTime> {
        if let Some(length) = self.source_lengths.borrow().get(path) {
            return *length;
        }
        let length = source_length(Path::new(path)).ok().flatten();
        self.source_lengths
            .borrow_mut()
            .insert(path.to_owned(), length);
        length
    }
}

#[cfg(test)]
mod tests {
    use super::super::runtime_edit::fit_dissolve;
    use super::NativeExportRuntime;
    use prism_commands::{Command, CommandEngine};
    use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
    use prism_project::{Project, TrackKind, TransitionAlignment};
    use prism_timeline::RationalTime;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn s(seconds: i64) -> RationalTime {
        RationalTime::from_integer(seconds)
    }

    #[test]
    fn edits_past_the_end_of_the_source_are_refused() -> TestResult {
        let mut project = Project::new("Bounds");
        let (media, sequence, track, clip) = (
            MediaAssetId::new(),
            SequenceId::new(),
            TrackId::new(),
            ClipId::new(),
        );
        CommandEngine::execute_transaction(
            &mut project,
            "Build",
            vec![
                Command::ImportMedia {
                    id: media,
                    source_path: "/media/clip.mp4".to_owned(),
                },
                Command::CreateSequence {
                    id: sequence,
                    name: "Main".to_owned(),
                },
                Command::CreateTrack {
                    sequence_id: sequence,
                    id: track,
                    kind: TrackKind::Video,
                },
                Command::InsertClip {
                    sequence_id: sequence,
                    track_id: track,
                    id: clip,
                    media_id: media,
                    timeline_start: s(0),
                    source_start: s(0),
                    source_duration: s(4),
                },
            ],
        )?;
        let runtime = NativeExportRuntime::new(None, None);
        runtime
            .source_lengths
            .borrow_mut()
            .insert("/media/clip.mp4".to_owned(), Some(s(4)));
        let edit = |command: Command| -> Result<Project, Box<dyn std::error::Error>> {
            let mut after = project.clone();
            CommandEngine::execute_transaction(&mut after, "Edit", vec![command])?;
            Ok(after)
        };
        let frame = RationalTime::new(1, 30)?;
        // Slipping later needs a frame the file does not have.
        let slipped = edit(Command::SlipClip {
            sequence_id: sequence,
            track_id: track,
            clip_id: clip,
            source_delta: frame,
        })?;
        let error = runtime
            .check_source_bounds(&project, &slipped)
            .err()
            .ok_or("slip was allowed")?;
        assert!(error.contains("Not enough media"), "{error}");
        // Moving or shortening reaches no further: allowed.
        let moved = edit(Command::MoveClip {
            sequence_id: sequence,
            track_id: track,
            clip_id: clip,
            timeline_start: s(2),
        })?;
        runtime.check_source_bounds(&project, &moved)?;
        // An unknown (offline) file is not checked.
        runtime
            .source_lengths
            .borrow_mut()
            .insert("/media/clip.mp4".to_owned(), None);
        runtime.check_source_bounds(&project, &slipped)?;
        Ok(())
    }

    #[test]
    fn dissolves_fit_the_spare_media_either_side_of_the_cut() -> TestResult {
        use TransitionAlignment::{Centered, EndAtCut, StartAtCut};
        let frame = RationalTime::new(1, 30)?;
        let wanted = frame.checked_mul_i64(15)?;
        let fourteen = frame.checked_mul_i64(14)?;
        let half_second = RationalTime::new(1, 2)?;
        // Plenty both sides: centred, the even length nearest 15 frames.
        assert_eq!(
            fit_dissolve(wanted, s(1), Some(s(1)), frame)?,
            (fourteen, Centered, false)
        );
        // Only the outgoing clip has spare frames: starts at the cut.
        assert_eq!(
            fit_dissolve(wanted, s(0), Some(half_second), frame)?,
            (wanted, StartAtCut, false)
        );
        // Only the incoming clip has spare frames: ends at the cut.
        assert_eq!(
            fit_dissolve(wanted, half_second, Some(s(0)), frame)?,
            (wanted, EndAtCut, false)
        );
        // A still outgoing clip has no end.
        assert_eq!(fit_dissolve(wanted, s(0), None, frame)?.1, StartAtCut);
        // Nothing spare: starts at the cut, holding the outgoing clip's last frame.
        assert_eq!(
            fit_dissolve(wanted, s(0), Some(s(0)), frame)?,
            (wanted, StartAtCut, true)
        );
        Ok(())
    }
}

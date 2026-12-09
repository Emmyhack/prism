//! Frame hold in Studio (`docs/QUESTIONS.md`, "Frame hold"): Clip › Frame
//! Hold adds a hold from the playhead, inserts a 2 s hold segment, holds the
//! whole clip on its first, last or playhead frame, or removes the hold.
//! Each is one undoable step; only video clips hold, linked audio plays on.

use super::{NativeExportRuntime, PrismStudio, link_edits};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::{Command, EditPlacement};
use prism_core::{ClipId, TrackId};
use prism_project::{Clip, Project, Sequence, TrackKind};
use prism_timeline::RationalTime;

/// How long Insert Frame Hold Segment holds, on the timeline.
const SEGMENT: RationalTime = RationalTime::from_integer(2);

/// The selected clip with its sequence and track; it must be a video clip on
/// an unlocked track.
fn selected(project: &Project, index: i32) -> Result<(&Sequence, TrackId, &Clip), String> {
    let sequence = project.active_sequence().ok_or("Open a sequence first")?;
    let (track, clip) = sequence
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter().map(move |clip| (track, clip)))
        .nth(usize::try_from(index).map_err(|_| "Select a video clip first")?)
        .ok_or("Select a video clip first")?;
    if track.kind != TrackKind::Video {
        return Err("Frame hold applies to video clips; select the picture".to_owned());
    }
    if track.locked {
        return Err("The clip's track is locked".to_owned());
    }
    Ok((sequence, track.id, clip))
}

/// The source time the clip shows at timeline time `time`.
fn source_at(clip: &Clip, time: RationalTime) -> Result<RationalTime, String> {
    let offset = time
        .checked_sub(clip.timeline_start)
        .map_err(|e| e.to_string())?;
    clip.source_start
        .checked_add(clip.source_span(offset).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}

/// Whether timeline time `time` is inside `clip`.
fn covers(clip: &Clip, time: RationalTime) -> bool {
    clip.timeline_end()
        .is_ok_and(|end| clip.timeline_start <= time && time < end)
}

fn hold(sequence: &Sequence, track_id: TrackId, clip_id: ClipId, at: RationalTime) -> Command {
    Command::SetClipHold {
        sequence_id: sequence.id,
        track_id,
        clip_id,
        hold: Some(at),
    }
}

impl NativeExportRuntime {
    /// Runs one of the `clip.hold.*` commands on the selected clip.
    pub(super) fn frame_hold_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        let playhead = self.playhead.get();
        let frame = self.frame_duration();
        let (commands, label, feedback) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let (sequence, track_id, clip) = selected(project, ui.get_selected_clip_index())?;
            let under_playhead = || -> Result<RationalTime, String> {
                if covers(clip, playhead) {
                    source_at(clip, playhead)
                } else {
                    Err("Move the playhead over the selected clip".to_owned())
                }
            };
            match command {
                "clip.hold.add" => {
                    let at = under_playhead()?;
                    let commands = if playhead == clip.timeline_start {
                        vec![hold(sequence, track_id, clip.id, at)]
                    } else {
                        let split =
                            link_edits::split_command(project, sequence, track_id, clip, playhead);
                        let Command::SplitClip { right_clip_id, .. } = split else {
                            return Err("Could not split the clip".to_owned());
                        };
                        vec![split, hold(sequence, track_id, right_clip_id, at)]
                    };
                    (
                        commands,
                        "Add frame hold",
                        "Holding this frame to the clip's end",
                    )
                }
                "clip.hold.insert" => (
                    self.insert_segment(project, sequence, track_id, clip, under_playhead()?),
                    "Insert frame hold segment",
                    "Inserted a 2 s frame hold",
                ),
                "clip.hold.first" => (
                    vec![hold(sequence, track_id, clip.id, clip.source_start)],
                    "Hold first frame",
                    "Holding the clip's first frame",
                ),
                "clip.hold.last" => {
                    let end = clip
                        .source_start
                        .checked_add(clip.source_duration)
                        .and_then(|end| end.checked_sub(clip.source_span(frame)?))
                        .map_err(|e| e.to_string())?
                        .max(clip.source_start);
                    (
                        vec![hold(sequence, track_id, clip.id, end)],
                        "Hold last frame",
                        "Holding the clip's last frame",
                    )
                }
                "clip.hold.playhead" => (
                    vec![hold(sequence, track_id, clip.id, under_playhead()?)],
                    "Hold playhead frame",
                    "Holding the frame at the playhead",
                ),
                "clip.hold.off" => {
                    if project.clip_hold(clip.id).is_none() {
                        return Err("The selected clip has no frame hold".to_owned());
                    }
                    (
                        vec![Command::SetClipHold {
                            sequence_id: sequence.id,
                            track_id,
                            clip_id: clip.id,
                            hold: None,
                        }],
                        "Remove frame hold",
                        "The clip plays normally again",
                    )
                }
                _ => return Err("Unknown frame hold action".to_owned()),
            }
        };
        self.commit_commands(ui, commands, label)?;
        ui.set_feedback(feedback.into());
        Ok(())
    }

    /// Insert Frame Hold Segment: a 2 s clip holding source time `at`,
    /// inserted at the playhead on the clip's track.
    fn insert_segment(
        &self,
        project: &Project,
        sequence: &Sequence,
        track_id: TrackId,
        clip: &Clip,
        at: RationalTime,
    ) -> Vec<Command> {
        let playhead = self.playhead.get();
        // The new clip's source range starts at the held frame, kept inside
        // the file so releasing the hold plays media.
        let length = project
            .media
            .get(&clip.media_id)
            .and_then(|asset| self.source_length_cached(&asset.source_path));
        let source_start = length
            .and_then(|length| length.checked_sub(SEGMENT).ok())
            .map_or(at, |latest| at.min(latest).max(RationalTime::ZERO));
        let new_clip = ClipId::new();
        let split_ids = link_edits::insert_split_ids(project, sequence, playhead, &[track_id]);
        let split_link_ids =
            link_edits::insert_split_link_ids(project, sequence, playhead, &split_ids);
        vec![
            Command::InsertEdit {
                sequence_id: sequence.id,
                time: playhead,
                placements: vec![EditPlacement {
                    track_id,
                    clip_id: new_clip,
                    media_id: clip.media_id,
                    source_start,
                    source_duration: SEGMENT,
                }],
                split_ids,
                split_link_ids,
                link_id: None,
            },
            hold(sequence, track_id, new_clip, at),
        ]
    }
}

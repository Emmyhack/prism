//! Extend Edit (E): moves an edit to the playhead (`docs/QUESTIONS.md`,
//! "Extend Edit (#692)"). In Trim mode it moves the open edit with the
//! session's side; otherwise it moves the selected clip's edge nearest the
//! playhead, rolling with a clip that touches that edge and otherwise
//! trimming without a ripple.

use super::{NativeExportRuntime, PrismStudio, selection};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::Command;
use prism_core::{SequenceId, TrackId};
use prism_project::{Clip, Project};
use prism_timeline::RationalTime;

/// Which edge of a clip moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Edge {
    Start,
    End,
}

/// The trim that puts `clip`'s `edge` at `to`, its source moving by the
/// matching amount at the clip's speed.
fn trim_to(
    project: &Project,
    (sequence_id, track_id): (SequenceId, TrackId),
    clip: &Clip,
    edge: Edge,
    to: RationalTime,
) -> Result<Command, String> {
    if project.clip_time_remap(clip.id).is_some() {
        return Err("Extend Edit cannot move a time-remapped clip's edge".to_owned());
    }
    let time = |result: Result<RationalTime, prism_timeline::TimeError>| {
        result.map_err(|error| error.to_string())
    };
    let (timeline_start, source_start, source_duration) = match edge {
        Edge::Start => {
            let moved = clip.source_span(time(to.checked_sub(clip.timeline_start))?);
            let moved = time(moved)?;
            (
                to,
                time(clip.source_start.checked_add(moved))?,
                time(clip.source_duration.checked_sub(moved))?,
            )
        }
        Edge::End => {
            let moved = clip.source_span(time(to.checked_sub(time(clip.timeline_end())?))?);
            (
                clip.timeline_start,
                clip.source_start,
                time(clip.source_duration.checked_add(time(moved)?))?,
            )
        }
    };
    if !source_duration.is_positive() {
        return Err("The playhead is past the clip's other edge".to_owned());
    }
    if source_start.is_negative() {
        return Err("Not enough media before the clip's first frame".to_owned());
    }
    Ok(Command::TrimClip {
        sequence_id,
        track_id,
        clip_id: clip.id,
        timeline_start,
        source_start,
        source_duration,
    })
}

/// The commands that move the selected clip's nearest edge to `to`.
fn clip_edit(project: &Project, selected: i32, to: RationalTime) -> Result<Vec<Command>, String> {
    let sequence = project.active_sequence().ok_or("Open a sequence first")?;
    let chosen =
        selection::clip_at(project, selected).ok_or("Select a clip, or open Trim mode, first")?;
    let track = sequence
        .tracks
        .iter()
        .find(|track| track.id == chosen.track_id)
        .ok_or("That clip is no longer in the sequence")?;
    let clip = track
        .clips
        .iter()
        .find(|clip| clip.id == chosen.clip_id)
        .ok_or("That clip is no longer in the sequence")?;
    let (start, end) = (
        clip.timeline_start,
        clip.timeline_end().map_err(|error| error.to_string())?,
    );
    if to == start || to == end {
        return Err("The clip's edge is already at the playhead".to_owned());
    }
    // The nearer edge; a tie moves the out point.
    let from_start = to.checked_sub(start).map_err(|error| error.to_string())?;
    let to_end = end.checked_sub(to).map_err(|error| error.to_string())?;
    let edge = if to < start || (to < end && from_start < to_end) {
        Edge::Start
    } else {
        Edge::End
    };
    let place = (sequence.id, track.id);
    let mut commands = vec![trim_to(project, place, clip, edge, to)?];
    // A clip touching that edge rolls with it: whichever clip shortens
    // goes first, so the two never overlap.
    let touching = track.clips.iter().find(|other| {
        other.id != clip.id
            && match edge {
                Edge::Start => other
                    .timeline_end()
                    .is_ok_and(|other_end| other_end == start),
                Edge::End => other.timeline_start == end,
            }
    });
    if let Some(other) = touching {
        let other_edge = match edge {
            Edge::Start => Edge::End,
            Edge::End => Edge::Start,
        };
        let shortened = trim_to(project, place, other, other_edge, to)?;
        let grows = match edge {
            Edge::Start => to < start,
            Edge::End => to > end,
        };
        if grows {
            commands.insert(0, shortened);
        } else {
            commands.push(shortened);
        }
    }
    Ok(commands)
}

impl NativeExportRuntime {
    /// Runs `timeline.extend_edit`.
    pub(super) fn extend_edit(&self, ui: &PrismStudio) -> Result<(), String> {
        if let Some(result) = self.extend_trim_edit(ui) {
            return result;
        }
        let commands = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            clip_edit(project, ui.get_selected_clip_index(), self.playhead.get())?
        };
        let label = if commands.len() > 1 {
            "Roll edit to playhead"
        } else {
            "Extend edit to playhead"
        };
        self.commit_commands(ui, commands, label)?;
        ui.set_feedback(label.into());
        Ok(())
    }
}

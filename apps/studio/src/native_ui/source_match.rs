//! Reverse Match Frame maps the current Source time to its occurrences in
//! every sequence, starting with the open one.

use super::{NativeExportRuntime, PrismStudio, active_sequence, selection};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_core::{MediaAssetId, SequenceId};
use prism_project::{Clip, NORMAL_SPEED, Project};
use prism_timeline::RationalTime;

fn timeline_at_source(
    clip: &Clip,
    hold: Option<RationalTime>,
    source: RationalTime,
) -> Option<RationalTime> {
    if let Some(hold) = hold {
        return (source == hold).then_some(clip.timeline_start);
    }
    let offset = source.checked_sub(clip.source_start).ok()?;
    if offset < RationalTime::ZERO || offset >= clip.source_duration {
        return None;
    }
    clip.timeline_start
        .checked_add(offset.checked_mul_ratio(NORMAL_SPEED, clip.speed).ok()?)
        .ok()
}

/// One place a source frame is used: the sequence, the timeline time and
/// the clip's index in that sequence's timeline list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Occurrence {
    sequence: SequenceId,
    time: RationalTime,
    clip_index: i32,
}

/// Every occurrence of `source` of `asset` in the project, sequence by
/// sequence in tab order and in time order within each.
fn occurrences(project: &Project, asset: MediaAssetId, source: RationalTime) -> Vec<Occurrence> {
    let mut found = Vec::new();
    for (sequence_id, _) in active_sequence::tabs(project) {
        let Some(sequence) = project.sequences.get(&sequence_id) else {
            continue;
        };
        let mut matches: Vec<_> = sequence
            .tracks
            .iter()
            .flat_map(|track| &track.clips)
            .enumerate()
            .filter(|(_, clip)| clip.media_id == asset)
            .filter_map(|(index, clip)| {
                let time = timeline_at_source(clip, project.clip_hold(clip.id), source)?;
                Some((time, i32::try_from(index).ok()?))
            })
            .collect();
        matches.sort_unstable();
        found.extend(matches.into_iter().map(|(time, clip_index)| Occurrence {
            sequence: sequence_id,
            time,
            clip_index,
        }));
    }
    found
}

/// The occurrence to show next: the one after the selected clip when it is
/// an occurrence, else the first in the open sequence, else the first in any
/// other sequence (`docs/QUESTIONS.md`, "Reverse Match Frame across
/// sequences").
fn next_occurrence(found: &[Occurrence], open: SequenceId, selected: i32) -> Option<usize> {
    if found.is_empty() {
        return None;
    }
    found
        .iter()
        .position(|item| item.sequence == open && item.clip_index == selected)
        .map(|index| (index + 1) % found.len())
        .or_else(|| found.iter().position(|item| item.sequence == open))
        .or(Some(0))
}

impl NativeExportRuntime {
    pub(super) fn reverse_match_frame(&self, ui: &PrismStudio) -> Result<(), String> {
        if !ui.get_source_ready() {
            return Err("Select an available source first".to_owned());
        }
        let (target, open, occurrence, total, name) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let media_index = usize::try_from(ui.get_selected_media_index())
                .map_err(|_| "Select source footage first")?;
            let asset = *project
                .media
                .keys()
                .nth(media_index)
                .ok_or("Source media unavailable")?;
            let open = *project
                .active_sequence_key()
                .ok_or("No sequence available")?;
            let found = occurrences(project, asset, self.source_position.get());
            let index = next_occurrence(&found, open, ui.get_selected_clip_index())
                .ok_or("This source frame is not used in any sequence")?;
            let target = found[index];
            let name = project
                .sequences
                .get(&target.sequence)
                .map(|sequence| sequence.name.clone())
                .unwrap_or_default();
            (target, open, index + 1, found.len(), name)
        };
        self.stop_playback(ui);
        self.stop_source_playback(ui);
        if target.sequence != open {
            active_sequence::set_active(Some(target.sequence));
            self.show_open_sequence(ui);
        }
        ui.set_selected_clip_index(target.clip_index);
        selection::select_only(ui, self.project.borrow().as_ref(), target.clip_index);
        self.update_inspector(ui);
        self.seek_time(ui, target.time);
        ui.set_active_workspace("EDIT".into());
        ui.set_focused_panel("timeline".into());
        ui.set_feedback(
            format!("Matched source frame in {name} · occurrence {occurrence} of {total}").into(),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn occurrences_cycle_from_the_open_sequence_into_others() {
        let (a, b) = (SequenceId::new(), SequenceId::new());
        let at = |sequence, seconds, clip_index| Occurrence {
            sequence,
            time: RationalTime::from_integer(seconds),
            clip_index,
        };
        // Tab order: A's two uses, then B's one.
        let found = [at(a, 1, 0), at(a, 5, 2), at(b, 3, 0)];
        // Nothing selected in A: its first use.
        assert_eq!(next_occurrence(&found, a, -1), Some(0));
        assert_eq!(next_occurrence(&found, a, 0), Some(1));
        // After A's last use comes B's, and after B's the first again.
        assert_eq!(next_occurrence(&found, a, 2), Some(2));
        assert_eq!(next_occurrence(&found, b, 0), Some(0));
        // Open in a sequence that does not use it: its own first use, else
        // the first anywhere.
        assert_eq!(next_occurrence(&found, b, 4), Some(2));
        assert_eq!(next_occurrence(&found, SequenceId::new(), -1), Some(0));
        assert_eq!(next_occurrence(&[], a, -1), None);
    }

    #[test]
    fn reverse_match_handles_speed_trim_and_held_frames() {
        let seconds = RationalTime::from_integer;
        let clip = Clip {
            id: prism_core::ClipId::new(),
            media_id: prism_core::MediaAssetId::new(),
            timeline_start: seconds(10),
            source_start: seconds(2),
            source_duration: seconds(4),
            transform: prism_project::ClipTransform::default(),
            speed: seconds(2),
        };
        assert_eq!(
            timeline_at_source(&clip, None, seconds(4)),
            Some(seconds(11))
        );
        assert_eq!(timeline_at_source(&clip, None, seconds(1)), None);
        assert_eq!(timeline_at_source(&clip, None, seconds(6)), None);
        assert_eq!(
            timeline_at_source(&clip, Some(seconds(5)), seconds(5)),
            Some(seconds(10))
        );
        assert_eq!(
            timeline_at_source(&clip, Some(seconds(5)), seconds(4)),
            None
        );
    }
}

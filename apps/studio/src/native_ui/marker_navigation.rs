//! Go to Next and Previous Marker (`docs/QUESTIONS.md`, "Marker navigation"):
//! moves the playhead to the nearest sequence marker strictly after or before
//! it and selects that marker in the Markers panel.

use super::{NativeExportRuntime, PrismStudio};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_project::Project;
use prism_timeline::RationalTime;

/// The index (in the sequence's marker list) and time of the nearest marker
/// after `position` (or before it when `forward` is false). Markers at the
/// same time resolve to the first in the list.
pub(super) fn marker_target(
    project: &Project,
    position: RationalTime,
    forward: bool,
) -> Option<(usize, RationalTime)> {
    let sequence = project.active_sequence()?;
    nearest_marker(
        sequence.markers.iter().map(|marker| marker.time),
        position,
        forward,
    )
}

fn nearest_marker(
    times: impl IntoIterator<Item = RationalTime>,
    position: RationalTime,
    forward: bool,
) -> Option<(usize, RationalTime)> {
    let mut best = None;
    for (index, time) in times.into_iter().enumerate() {
        let beyond = if forward {
            time > position
        } else {
            time < position
        };
        let closer = best.is_none_or(|(_, previous)| {
            if forward {
                time < previous
            } else {
                time > previous
            }
        });
        if beyond && closer {
            best = Some((index, time));
        }
    }
    best
}

impl NativeExportRuntime {
    pub(super) fn go_to_clip_marker(&self, ui: &PrismStudio, forward: bool) -> Result<(), String> {
        let (index, time, label) = {
            let project = self.project.borrow();
            let project = project
                .as_ref()
                .ok_or("Open a sequence to go to its clip markers")?;
            let clips = super::clip_markers::occurrences(project);
            let (index, time) = nearest_marker(
                clips.iter().map(|marker| marker.2),
                self.playhead.get(),
                forward,
            )
            .ok_or("No more clip markers in that direction")?;
            (index, time, clips[index].1.clone())
        };
        self.stop_playback(ui);
        self.seek_time(ui, time);
        ui.set_selected_marker_index(-1);
        ui.set_selected_clip_marker_index(i32::try_from(index).unwrap_or(-1));
        ui.set_clip_marker_label(label.clone().into());
        ui.set_feedback(format!("At clip marker \"{label}\"").into());
        Ok(())
    }

    pub(super) fn go_to_source_marker(
        &self,
        ui: &PrismStudio,
        forward: bool,
    ) -> Result<(), String> {
        let id = self.selected_media_id(ui)?;
        let (time, label) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let markers: Vec<_> = project
                .media_markers(id)
                .into_iter()
                .filter(|marker| marker.time < self.source_duration.get())
                .collect();
            let (index, time) = nearest_marker(
                markers.iter().map(|marker| marker.time),
                self.source_position.get(),
                forward,
            )
            .ok_or("No more source markers in that direction")?;
            let label = markers[index].label.clone();
            (time, label)
        };
        self.stop_source_playback(ui);
        self.seek_source_time(ui, time);
        ui.set_inspector_open(false);
        ui.set_feedback(format!("At source marker \"{label}\"").into());
        Ok(())
    }

    /// Runs `playback.next_marker` or `playback.previous_marker`.
    pub(super) fn go_to_marker(&self, ui: &PrismStudio, forward: bool) -> Result<(), String> {
        let (index, time, label) = {
            let project = self.project.borrow();
            let project = project
                .as_ref()
                .ok_or("Open a sequence to go to its markers")?;
            let (index, time) =
                marker_target(project, self.playhead.get(), forward).ok_or(if forward {
                    "No marker after the playhead"
                } else {
                    "No marker before the playhead"
                })?;
            let label = project
                .active_sequence()
                .and_then(|sequence| sequence.markers.get(index))
                .map(|marker| marker.label.clone())
                .unwrap_or_default();
            (index, time, label)
        };
        self.stop_playback(ui);
        self.seek_time(ui, time);
        ui.set_selected_clip_marker_index(-1);
        ui.set_selected_marker_index(i32::try_from(index).unwrap_or(-1));
        ui.set_marker_label(label.clone().into());
        ui.set_feedback(format!("At marker \"{label}\"").into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::marker_target;
    use prism_core::{MarkerId, SequenceId};
    use prism_project::{Marker, Project, Sequence};
    use prism_timeline::RationalTime;

    #[test]
    fn markers_are_found_strictly_after_or_before_the_playhead() {
        let mut project = Project::new("Markers");
        let id = SequenceId::new();
        let marker = |seconds, label: &str| Marker {
            id: MarkerId::new(),
            time: RationalTime::from_integer(seconds),
            label: label.to_owned(),
        };
        // Out of time order, with two at 4 s.
        project.sequences.insert(
            id,
            Sequence {
                id,
                name: "Main".to_owned(),
                markers: vec![
                    marker(4, "b"),
                    marker(1, "a"),
                    marker(4, "c"),
                    marker(9, "d"),
                ],
                transitions: Vec::new(),
                titles: Vec::new(),
                tracks: Vec::new(),
            },
        );
        let at = RationalTime::from_integer;
        assert_eq!(marker_target(&project, at(0), true), Some((1, at(1))));
        assert_eq!(marker_target(&project, at(1), true), Some((0, at(4))));
        assert_eq!(marker_target(&project, at(4), true), Some((3, at(9))));
        assert_eq!(marker_target(&project, at(9), true), None);
        assert_eq!(marker_target(&project, at(9), false), Some((0, at(4))));
        assert_eq!(marker_target(&project, at(4), false), Some((1, at(1))));
        assert_eq!(marker_target(&project, at(1), false), None);
        assert_eq!(
            marker_target(&Project::new("Empty"), at(0), true),
            None,
            "no sequence"
        );
    }
}

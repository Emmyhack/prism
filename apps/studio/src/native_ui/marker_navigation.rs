//! Go to Next and Previous Marker (`docs/QUESTIONS.md`, "Marker navigation"):
//! moves the playhead to the nearest sequence marker strictly after or before
//! it and selects that marker in the Markers panel.

use super::{NativeExportRuntime, PrismStudio};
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
    let sequence = project.sequences.values().next()?;
    let mut best: Option<(usize, RationalTime)> = None;
    for (index, marker) in sequence.markers.iter().enumerate() {
        let beyond = if forward {
            marker.time > position
        } else {
            marker.time < position
        };
        let closer = best.is_none_or(|(_, time)| {
            if forward {
                marker.time < time
            } else {
                marker.time > time
            }
        });
        if beyond && closer {
            best = Some((index, marker.time));
        }
    }
    best
}

impl NativeExportRuntime {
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
                .sequences
                .values()
                .next()
                .and_then(|sequence| sequence.markers.get(index))
                .map(|marker| marker.label.clone())
                .unwrap_or_default();
            (index, time, label)
        };
        self.stop_playback(ui);
        self.seek_time(ui, time);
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

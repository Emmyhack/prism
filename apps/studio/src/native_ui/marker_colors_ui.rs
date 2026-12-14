//! Marker colours and moves in Studio (`docs/QUESTIONS.md`, "Marker
//! navigation and colours" and "Moving markers"): how each colour looks,
//! `marker.color.N`, which colours the marker selected in the Markers panel,
//! and `marker.move_to_playhead` and ruler drags, which move a marker; each
//! is one undoable step.

use super::toolkit::Color;
use super::{NativeExportRuntime, PrismStudio};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::{Command, MarkerCommand};
use prism_core::MarkerId;
use prism_project::MarkerColor;
use prism_timeline::RationalTime;

/// How `color` is drawn.
pub(super) const fn marker_rgb(color: MarkerColor) -> Color {
    let rgb = match color {
        MarkerColor::Amber => [0xd3, 0x9b, 0x58],
        MarkerColor::Red => [0xd9, 0x60, 0x5a],
        MarkerColor::Rose => [0xd9, 0x7a, 0xa6],
        MarkerColor::Violet => [0x92, 0x85, 0xf5],
        MarkerColor::Blue => [0x5f, 0x8f, 0xe0],
        MarkerColor::Cyan => [0x4f, 0xb8, 0xc9],
        MarkerColor::Green => [0x6f, 0xb3, 0x6a],
        MarkerColor::Yellow => [0xe0, 0xc9, 0x5a],
    };
    Color {
        rgba: [rgb[0], rgb[1], rgb[2], 0xff],
    }
}

/// The name Studio shows for `color`.
pub(super) const fn marker_color_label(color: MarkerColor) -> &'static str {
    match color {
        MarkerColor::Amber => "Amber",
        MarkerColor::Red => "Red",
        MarkerColor::Rose => "Rose",
        MarkerColor::Violet => "Violet",
        MarkerColor::Blue => "Blue",
        MarkerColor::Cyan => "Cyan",
        MarkerColor::Green => "Green",
        MarkerColor::Yellow => "Yellow",
    }
}

impl NativeExportRuntime {
    fn selected_marker_id(&self, ui: &PrismStudio) -> Result<prism_core::MarkerId, String> {
        let project = self.project.borrow();
        let project = project.as_ref().ok_or("Open a project first")?;
        let sequence_marker = usize::try_from(ui.get_selected_marker_index())
            .ok()
            .and_then(|index| {
                project
                    .active_sequence()?
                    .markers
                    .get(index)
                    .map(|marker| marker.id)
            });
        let clip_marker = usize::try_from(ui.get_selected_clip_marker_index())
            .ok()
            .and_then(|index| {
                super::clip_markers::occurrences(project)
                    .get(index)
                    .map(|found| found.0)
            });
        sequence_marker
            .or(clip_marker)
            .ok_or("Select a marker first")
            .map_err(str::to_owned)
    }

    pub(super) fn set_marker_comment(&self, ui: &PrismStudio, value: String) -> Result<(), String> {
        let marker_id = self.selected_marker_id(ui)?;
        let unchanged = self
            .project
            .borrow()
            .as_ref()
            .is_some_and(|project| project.marker_comment(marker_id) == value);
        if unchanged {
            return Ok(());
        }
        let selected = (
            ui.get_selected_marker_index(),
            ui.get_selected_clip_marker_index(),
        );
        self.commit(
            ui,
            Command::SetMarkerComment {
                marker_id,
                comment: value,
            },
            "Edit marker comment",
        )?;
        ui.set_selected_marker_index(selected.0);
        ui.set_selected_clip_marker_index(selected.1);
        Ok(())
    }

    pub(super) fn set_marker_duration(&self, ui: &PrismStudio, value: &str) -> Result<(), String> {
        let marker_id = self.selected_marker_id(ui)?;
        let duration = super::preview::parse_timing(value)?;
        self.commit(
            ui,
            Command::SetMarkerDuration {
                marker_id,
                duration,
            },
            "Set marker duration",
        )
    }

    /// `marker.color.N`: colours the selected sequence marker, or else the
    /// selected clip marker, with colour N of `MarkerColor::ALL`.
    pub(super) fn marker_color_command(
        &self,
        command: &str,
        ui: &PrismStudio,
    ) -> Result<(), String> {
        let color = command
            .strip_prefix("marker.color.")
            .and_then(|index| index.parse::<usize>().ok())
            .and_then(|index| MarkerColor::ALL.get(index).copied())
            .ok_or("Unknown marker colour")?;
        let marker_id = self.selected_marker_id(ui)?;
        self.commit(
            ui,
            Command::SetMarkerColor { marker_id, color },
            "Set marker colour",
        )?;
        self.refresh_source_markers(ui);
        ui.set_feedback(format!("Marker colour: {}", marker_color_label(color)).into());
        Ok(())
    }

    /// `marker.*`: colours or moves the selected marker.
    pub(super) fn marker_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        if command == "marker.move_to_playhead" {
            return self.move_marker_to_playhead(ui);
        }
        self.marker_color_command(command, ui)
    }

    /// Moves the selected sequence marker to the playhead, or the selected
    /// clip marker to the source frame under the playhead on the clip it was
    /// listed on.
    fn move_marker_to_playhead(&self, ui: &PrismStudio) -> Result<(), String> {
        let playhead = self.playhead.get();
        let (marker_id, time) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            if let Ok(index) = usize::try_from(ui.get_selected_marker_index()) {
                let marker = project
                    .active_sequence()
                    .and_then(|sequence| sequence.markers.get(index))
                    .ok_or("Selected marker is unavailable")?;
                (marker.id, playhead)
            } else {
                let index = usize::try_from(ui.get_selected_clip_marker_index())
                    .map_err(|_| "Select a marker first")?;
                let (id, _, at) = super::clip_markers::occurrences(project)
                    .get(index)
                    .cloned()
                    .ok_or("Selected marker is unavailable")?;
                let time = super::clip_markers::source_time_under(project, id, at, playhead)
                    .ok_or("Put the playhead on the clip that shows this marker")?;
                (id, time)
            }
        };
        self.move_marker(ui, marker_id, time)
    }

    /// A ruler flag dragged to `ratio` of the sequence: moves sequence marker
    /// `index` to that frame and the playhead with it.
    pub(super) fn drag_marker(
        &self,
        ui: &PrismStudio,
        index: i32,
        ratio: f32,
    ) -> Result<(), String> {
        let found = self.project.borrow().as_ref().and_then(|project| {
            let sequence = project.active_sequence()?;
            let marker = sequence.markers.get(usize::try_from(index).ok()?)?;
            Some((marker.id, marker.time, sequence.duration().ok()?))
        });
        let (marker_id, from, length) = found.ok_or("Marker unavailable")?;
        let ratio = if ratio.is_finite() {
            ratio.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let time = self
            .quantize_to_frame(length.as_seconds_f64() * f64::from(ratio))
            .min(length);
        if time == from {
            return Ok(());
        }
        self.move_marker(ui, marker_id, time)?;
        self.seek_time(ui, time);
        Ok(())
    }

    /// Moves `marker_id` to `time` and keeps it selected in the Markers panel.
    fn move_marker(
        &self,
        ui: &PrismStudio,
        marker_id: MarkerId,
        time: RationalTime,
    ) -> Result<(), String> {
        self.commit(
            ui,
            Command::Marker(MarkerCommand::Move { marker_id, time }),
            "Move marker",
        )?;
        self.refresh_source_markers(ui);
        let (sequence_index, clip_index) = {
            let project = self.project.borrow();
            let project = project.as_ref();
            let sequence_index = project
                .and_then(|project| project.active_sequence())
                .and_then(|sequence| sequence.markers.iter().position(|m| m.id == marker_id));
            let clip_index = project.and_then(|project| {
                let found = super::clip_markers::occurrences(project);
                let playhead = self.playhead.get();
                found
                    .iter()
                    .position(|(id, _, at)| *id == marker_id && *at == playhead)
                    .or_else(|| found.iter().position(|(id, _, _)| *id == marker_id))
            });
            (sequence_index, clip_index)
        };
        let index = |found: Option<usize>| found.and_then(|i| i32::try_from(i).ok()).unwrap_or(-1);
        ui.set_selected_marker_index(index(sequence_index));
        ui.set_selected_clip_marker_index(if sequence_index.is_some() {
            -1
        } else {
            index(clip_index)
        });
        ui.set_feedback(format!("Moved marker to {}", self.display_timecode(time)).into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{marker_color_label, marker_rgb};
    use prism_project::MarkerColor;

    #[test]
    fn every_colour_looks_different_and_amber_is_the_old_marker_colour() {
        let looks: std::collections::BTreeSet<[u8; 4]> = MarkerColor::ALL
            .into_iter()
            .map(|color| marker_rgb(color).rgba)
            .collect();
        assert_eq!(looks.len(), MarkerColor::ALL.len());
        assert_eq!(
            marker_rgb(MarkerColor::Amber).rgba,
            [0xd3, 0x9b, 0x58, 0xff]
        );
        assert_eq!(marker_color_label(MarkerColor::Cyan), "Cyan");
    }
}

//! Marker colours in Studio (`docs/QUESTIONS.md`, "Marker navigation and
//! colours"): how each colour looks, and `marker.color.N`, which colours the
//! marker selected in the Markers panel as one undoable step.

use super::toolkit::Color;
use super::{NativeExportRuntime, PrismStudio};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::Command;
use prism_project::MarkerColor;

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

//! Sequence › Frame Size: the sequence canvas every export preset must match;
//! Sequence › Drop-Frame Timecode: how 29.97 and 59.94 sequences count frames.

use super::{NativeExportRuntime, PrismStudio};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::Command;
use prism_project::SequenceCanvas;

/// Frame sizes Studio offers, with the Export preset index that matches each.
pub(super) const FRAME_SIZES: [(&str, u32, u32, i32); 4] = [
    ("sequence.frame_landscape", 1920, 1080, 0),
    ("sequence.frame_4k", 3840, 2160, 1),
    ("sequence.frame_vertical", 1080, 1920, 2),
    ("sequence.frame_square", 1080, 1080, 3),
];

/// The Export preset index whose output size is `width` × `height`.
pub(super) fn matching_preset(width: u32, height: u32) -> Option<i32> {
    FRAME_SIZES
        .iter()
        .find(|(_, w, h, _)| (*w, *h) == (width, height))
        .map(|(_, _, _, preset)| *preset)
}

impl NativeExportRuntime {
    /// Sets the sequence frame size for `command` (one of [`FRAME_SIZES`]) and
    /// selects the matching Export preset.
    pub(super) fn set_frame_size(&self, ui: &PrismStudio, command: &str) -> Result<(), String> {
        let (_, width, height, preset) = FRAME_SIZES
            .iter()
            .find(|(id, ..)| *id == command)
            .copied()
            .ok_or_else(|| "Unknown frame size".to_owned())?;
        let sequence_id = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.active_sequence_key().copied())
            .ok_or_else(|| "Import media or open a project first".to_owned())?;
        let canvas = SequenceCanvas::new(width, height).map_err(|error| error.to_string())?;
        ui.set_export_preset_index(preset);
        self.commit(
            ui,
            Command::SetSequenceCanvas {
                sequence_id,
                canvas,
            },
            "Change frame size",
        )?;
        ui.set_feedback(
            format!(
                "Sequence frame size is now {width} × {height}; Export uses the matching preset"
            )
            .into(),
        );
        Ok(())
    }

    /// Switches the open sequence between drop-frame and non-drop-frame
    /// timecode. Only 29.97 and 59.94 fps sequences have a drop-frame count.
    pub(super) fn toggle_drop_frame(&self, ui: &PrismStudio) -> Result<(), String> {
        let (sequence_id, drop_frame) = {
            let project = self.project.borrow();
            let project = project
                .as_ref()
                .ok_or_else(|| "Import media or open a project first".to_owned())?;
            let sequence_id = project
                .active_sequence_key()
                .copied()
                .ok_or_else(|| "Open a sequence first".to_owned())?;
            let allowed = project
                .sequence_frame_rate(sequence_id)
                .is_some_and(prism_timeline::Timecode::allows_drop_frame);
            if !allowed {
                return Err("Drop-frame timecode needs a 29.97 or 59.94 fps sequence".to_owned());
            }
            (sequence_id, !project.sequence_drop_frame(sequence_id))
        };
        self.commit(
            ui,
            Command::SetSequenceTimecode {
                sequence_id,
                drop_frame,
            },
            "Change timecode",
        )?;
        ui.set_feedback(
            if drop_frame {
                "Timecode is now drop-frame (HH:MM:SS;FF)"
            } else {
                "Timecode is now non-drop-frame (HH:MM:SS:FF)"
            }
            .into(),
        );
        Ok(())
    }
}

#[cfg(test)]
#[path = "sequence_settings_tests.rs"]
mod tests;

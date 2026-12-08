//! Blend Mode in Effect Controls' Opacity section (`docs/QUESTIONS.md`,
//! "Blend modes"): `clip.blend.<mode>` sets the selected video clip's mode
//! as one undoable step.

use super::effects_ui::{first_sequence, is_video};
use super::{NativeExportRuntime, PrismStudio, selection};
use prism_commands::Command;
use prism_project::ClipBlendMode;

impl NativeExportRuntime {
    /// Runs `clip.blend.<mode>` on the selected clip.
    pub(super) fn blend_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        let mode = command
            .strip_prefix("clip.blend.")
            .and_then(ClipBlendMode::from_name)
            .ok_or("Unknown blend mode")?;
        let command = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence_id = first_sequence(project)?;
            let clip = selection::clip_at(project, ui.get_selected_clip_index())
                .filter(|clip| is_video(project, sequence_id, *clip))
                .ok_or("Blend modes apply to video clips; select the picture")?;
            if project.clip_blend_mode(clip.clip_id) == mode {
                return Ok(());
            }
            Command::SetClipBlendMode {
                sequence_id,
                track_id: clip.track_id,
                clip_id: clip.clip_id,
                mode,
            }
        };
        let result = self.commit(ui, command, &format!("Blend mode {}", mode.label()));
        self.update_inspector(ui);
        result
    }
}

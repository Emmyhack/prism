//! Clip › Enable (Shift+E): leaves the selected clips and their linked
//! partners out of the picture and the mix, or brings them back
//! (`docs/QUESTIONS.md`, "Clip Enable (#682)").

use super::{NativeExportRuntime, PrismStudio, selection};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::Command;
use prism_core::ClipId;
use prism_project::Project;
use std::collections::BTreeSet;

/// The clips Enable changes for the selection: the group or the clip, with
/// every linked partner.
pub(super) fn enable_targets(project: &Project, ui: &PrismStudio) -> Result<Vec<ClipId>, String> {
    let selected = selection::group_or_clip(
        project,
        &ui.get_selected_clips(),
        ui.get_selected_clip_index(),
    )?;
    let mut clips = BTreeSet::new();
    for clip in selected {
        clips.insert(clip.clip_id);
        if let Some(link) = project.link_of_clip(clip.clip_id) {
            clips.extend(link.clips.iter().copied());
        }
    }
    Ok(clips.into_iter().collect())
}

impl NativeExportRuntime {
    /// Runs `clip.enable`: disables the selection when it is all enabled,
    /// otherwise enables all of it.
    pub(super) fn toggle_clip_enable(&self, ui: &PrismStudio) -> Result<(), String> {
        let (command, feedback) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence = project.active_sequence().ok_or("Open a sequence first")?;
            let clips = enable_targets(project, ui)?;
            let enabled = !clips.iter().all(|clip| project.clip_enabled(*clip));
            let feedback = match (enabled, clips.len()) {
                (true, 1) => "Clip enabled".to_owned(),
                (false, 1) => "Clip disabled".to_owned(),
                (true, count) => format!("{count} clips enabled"),
                (false, count) => format!("{count} clips disabled"),
            };
            (
                Command::SetClipsEnabled {
                    sequence_id: sequence.id,
                    clip_ids: clips,
                    enabled,
                },
                feedback,
            )
        };
        let label = if feedback.contains("enabled") {
            "Enable Clips"
        } else {
            "Disable Clips"
        };
        self.commit_commands(ui, vec![command], label)?;
        ui.set_feedback(feedback.into());
        Ok(())
    }
}

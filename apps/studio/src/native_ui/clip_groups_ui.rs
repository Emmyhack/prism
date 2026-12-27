//! Clip › Group (Ctrl/⌘ G) and Ungroup (Ctrl/⌘ Shift G)
//! (`docs/QUESTIONS.md`, "Clip groups").

use super::{NativeExportRuntime, PrismStudio, selection};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::Command;
use prism_core::GroupId;
use std::collections::BTreeSet;

impl NativeExportRuntime {
    /// Runs `clip.group` and `clip.ungroup`.
    pub(super) fn clip_group_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        let (commands, label, feedback) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence = project.active_sequence().ok_or("Open a sequence first")?;
            let selected = selection::group_or_clip(
                project,
                &ui.get_selected_clips(),
                ui.get_selected_clip_index(),
            )?;
            // The groups the selected clips are in now.
            let groups: BTreeSet<GroupId> = selected
                .iter()
                .filter_map(|clip| project.group_of_clip(clip.clip_id))
                .map(|group| group.id)
                .collect();
            let mut commands: Vec<Command> = groups
                .iter()
                .map(|group_id| Command::UngroupClips {
                    sequence_id: sequence.id,
                    group_id: *group_id,
                })
                .collect();
            if command == "clip.group" {
                if selected.len() < 2 {
                    return Err("Select two or more clips to group".to_owned());
                }
                // Groups among the selection merge into one.
                commands.push(Command::GroupClips {
                    sequence_id: sequence.id,
                    group_id: GroupId::new(),
                    clip_ids: selected.iter().map(|clip| clip.clip_id).collect(),
                });
                (
                    commands,
                    "Group",
                    format!("Grouped {} clips", selected.len()),
                )
            } else {
                if commands.is_empty() {
                    return Err("The selected clips are not grouped".to_owned());
                }
                let feedback = if groups.len() == 1 {
                    "Ungrouped".to_owned()
                } else {
                    format!("Ungrouped {} groups", groups.len())
                };
                (commands, "Ungroup", feedback)
            }
        };
        self.commit_commands(ui, commands, label)?;
        selection::refresh(ui, self.project.borrow().as_ref());
        ui.set_feedback(feedback.into());
        Ok(())
    }
}

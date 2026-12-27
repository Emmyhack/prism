//! The sequence open in the Timeline. Studio edits one sequence at a time;
//! every panel asks for it here instead of taking the project's first one.

use std::cell::Cell;

use prism_commands::Command;
use prism_core::{SequenceId, TrackId};
use prism_project::{Project, Sequence, TrackKind};

use super::{NativeExportRuntime, PrismStudio, apply_project_summary};

thread_local! {
    // View state, like the playhead: it is not saved with the project. The
    // UI runs on one thread, and each test thread gets its own value.
    static ACTIVE: Cell<Option<SequenceId>> = const { Cell::new(None) };
}

/// Opens `id` in the Timeline. `None` falls back to the first sequence.
pub(super) fn set_active(id: Option<SequenceId>) {
    ACTIVE.with(|active| active.set(id));
}

/// The sequence the user last opened, as set, whether or not it exists.
pub(super) fn active() -> Option<SequenceId> {
    ACTIVE.with(Cell::get)
}

/// The sequence the user opened, if it is still in `project`, or else the
/// first sequence.
fn active_id(project: &Project) -> Option<SequenceId> {
    ACTIVE
        .with(Cell::get)
        .filter(|id| project.sequences.contains_key(id))
        .or_else(|| project.sequences.keys().next().copied())
}

/// Finds the open sequence of a project.
pub(super) trait ActiveSequence {
    /// The open sequence.
    fn active_sequence(&self) -> Option<&Sequence>;
    /// The open sequence's ID.
    fn active_sequence_key(&self) -> Option<&SequenceId>;
    /// The open sequence with its ID.
    fn active_sequence_entry(&self) -> Option<(&SequenceId, &Sequence)>;
}

impl ActiveSequence for Project {
    fn active_sequence(&self) -> Option<&Sequence> {
        self.sequences.get(&active_id(self)?)
    }

    fn active_sequence_key(&self) -> Option<&SequenceId> {
        self.active_sequence_entry().map(|(id, _)| id)
    }

    fn active_sequence_entry(&self) -> Option<(&SequenceId, &Sequence)> {
        self.sequences.get_key_value(&active_id(self)?)
    }
}

/// Whether `sequence` has anything to export: visible video, audible audio
/// (exported over black) or a title.
pub(super) fn has_output(sequence: &Sequence) -> bool {
    !sequence.titles.is_empty()
        || sequence.tracks.iter().any(|track| {
            !track.clips.is_empty()
                && match track.kind {
                    TrackKind::Video => track.visible,
                    TrackKind::Audio => !track.muted,
                }
        })
}

/// The Timeline's tabs: each sequence's ID and name, sorted by name.
pub(super) fn tabs(project: &Project) -> Vec<(SequenceId, String)> {
    let mut tabs: Vec<_> = project
        .sequences
        .values()
        .map(|sequence| (sequence.id, sequence.name.clone()))
        .collect();
    tabs.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
    tabs
}

/// A name for a new sequence that no sequence in `project` uses yet.
pub(super) fn next_name(project: &Project) -> String {
    // One more number than there are sequences always leaves one free.
    (1..=project.sequences.len() + 1)
        .map(|n| format!("Sequence {n:02}"))
        .find(|name| project.sequences.values().all(|s| &s.name != name))
        .unwrap_or_default()
}

/// A name for a copy of `name` that no sequence in `project` uses yet:
/// "<name> Copy", then "<name> Copy 2" and so on.
pub(super) fn copy_name(project: &Project, name: &str) -> String {
    let taken = |candidate: &String| project.sequences.values().any(|s| &s.name == candidate);
    let first = format!("{name} Copy");
    if !taken(&first) {
        return first;
    }
    (2..=project.sequences.len() + 1)
        .map(|n| format!("{name} Copy {n}"))
        .find(|candidate| !taken(candidate))
        .unwrap_or(first)
}

impl NativeExportRuntime {
    /// Runs `sequence.new`, `sequence.duplicate`, the Rename and Delete
    /// dialogs' commands, and `sequence.open.<tab>`.
    pub(super) fn sequence_tab_command(
        &self,
        command: &str,
        ui: &PrismStudio,
    ) -> Result<(), String> {
        match command {
            "sequence.new" => return self.new_sequence(ui),
            "sequence.duplicate" => return self.duplicate_sequence(ui),
            "sequence.rename_open" | "sequence.delete_open" => {
                return self.open_sequence_dialog(command, ui);
            }
            "sequence.rename" => return self.rename_sequence(ui),
            "sequence.delete" => return self.delete_sequence(ui),
            _ => {}
        }
        let index = command
            .strip_prefix("sequence.open.")
            .and_then(|index| index.parse::<usize>().ok())
            .ok_or("This command is not available")?;
        let id = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            tabs(project)
                .get(index)
                .map(|(id, _)| *id)
                .ok_or("No such sequence")?
        };
        set_active(Some(id));
        self.show_open_sequence(ui);
        Ok(())
    }

    /// Adds a sequence with one video and one audio track, sized like the
    /// open one, and opens it. Undo removes it again.
    fn new_sequence(&self, ui: &PrismStudio) -> Result<(), String> {
        let (commands, id, name) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let id = SequenceId::new();
            let name = next_name(project);
            let mut commands = vec![Command::CreateSequence {
                id,
                name: name.clone(),
            }];
            if let Some(open) = project.active_sequence_key().copied() {
                if let Some(frame_rate) = project.sequence_frame_rate(open) {
                    commands.push(Command::SetSequenceFrameRate {
                        sequence_id: id,
                        frame_rate,
                    });
                }
                if project.sequence_drop_frame(open) {
                    commands.push(Command::SetSequenceTimecode {
                        sequence_id: id,
                        drop_frame: true,
                    });
                }
                if let Some(canvas) = project.sequence_canvas(open) {
                    commands.push(Command::SetSequenceCanvas {
                        sequence_id: id,
                        canvas,
                    });
                }
            }
            for kind in [TrackKind::Video, TrackKind::Audio] {
                commands.push(Command::CreateTrack {
                    sequence_id: id,
                    id: TrackId::new(),
                    kind,
                });
            }
            (commands, id, name)
        };
        let previous = ACTIVE.with(Cell::get);
        set_active(Some(id));
        if let Err(error) = self.commit_commands(ui, commands, &format!("New {name}")) {
            set_active(previous);
            return Err(error);
        }
        self.show_open_sequence(ui);
        Ok(())
    }

    /// Copies the open sequence, with everything in it, and opens the copy.
    /// Undo removes the copy again.
    fn duplicate_sequence(&self, ui: &PrismStudio) -> Result<(), String> {
        let (command, id, name) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence = project.active_sequence().ok_or("Open a sequence first")?;
            let (id, name) = (SequenceId::new(), copy_name(project, &sequence.name));
            let command = Command::DuplicateSequence {
                sequence_id: sequence.id,
                id,
                name: name.clone(),
            };
            (command, id, name)
        };
        let previous = ACTIVE.with(Cell::get);
        set_active(Some(id));
        if let Err(error) = self.commit_commands(ui, vec![command], &format!("Duplicate as {name}"))
        {
            set_active(previous);
            return Err(error);
        }
        self.show_open_sequence(ui);
        Ok(())
    }

    /// Opens the Rename or Delete dialog for the open sequence.
    fn open_sequence_dialog(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        let project = self.project.borrow();
        let sequence = project
            .as_ref()
            .and_then(ActiveSequence::active_sequence)
            .ok_or("Open a sequence first")?;
        let deleting = command == "sequence.delete_open";
        let detail = if deleting {
            let clips: usize = sequence.tracks.iter().map(|track| track.clips.len()).sum();
            format!(
                "Its {} tracks, {clips} clips, markers, titles and captions go with it. \
                 Media stays in the project, and Undo brings the sequence back.",
                sequence.tracks.len()
            )
        } else {
            String::new()
        };
        ui.set_sequence_dialog_name(sequence.name.as_str().into());
        ui.set_sequence_dialog_detail(detail.into());
        ui.set_sequence_dialog(if deleting { "delete" } else { "rename" }.into());
        Ok(())
    }

    /// Renames the open sequence to the dialog's name.
    fn rename_sequence(&self, ui: &PrismStudio) -> Result<(), String> {
        let name = ui.get_sequence_dialog_name().trim().to_owned();
        if name.is_empty() {
            return Err("Name the sequence first".to_owned());
        }
        let sequence_id = self
            .project
            .borrow()
            .as_ref()
            .and_then(ActiveSequence::active_sequence_key)
            .copied()
            .ok_or("Open a sequence first")?;
        self.commit_commands(
            ui,
            vec![Command::RenameSequence { sequence_id, name }],
            "Rename sequence",
        )?;
        ui.set_sequence_dialog("".into());
        Ok(())
    }

    /// Deletes the open sequence and opens the first remaining one.
    fn delete_sequence(&self, ui: &PrismStudio) -> Result<(), String> {
        let sequence_id = self
            .project
            .borrow()
            .as_ref()
            .and_then(ActiveSequence::active_sequence_key)
            .copied()
            .ok_or("Open a sequence first")?;
        self.commit_commands(
            ui,
            vec![Command::DeleteSequence { sequence_id }],
            "Delete sequence",
        )?;
        ui.set_sequence_dialog("".into());
        set_active(None);
        self.show_open_sequence(ui);
        Ok(())
    }

    /// The open sequence's ID, for saved workspaces.
    pub(super) fn open_sequence_key(&self) -> Option<String> {
        self.project
            .borrow()
            .as_ref()
            .and_then(ActiveSequence::active_sequence_key)
            .map(|id| id.as_uuid().to_string())
    }

    /// Opens the sequence a saved workspace named, if the project has it.
    pub(super) fn restore_open_sequence(&self, ui: &PrismStudio, saved: Option<&str>) {
        let Some(saved) = saved else { return };
        let found = self.project.borrow().as_ref().and_then(|project| {
            project
                .sequences
                .keys()
                .find(|id| id.as_uuid().to_string() == saved)
                .copied()
        });
        let current = self
            .project
            .borrow()
            .as_ref()
            .and_then(ActiveSequence::active_sequence_key)
            .copied();
        if found.is_some() && found != current {
            set_active(found);
            self.show_open_sequence(ui);
        }
    }

    /// Shows the open sequence everywhere: stops playback and clears the
    /// selection and In/Out marks, which belonged to the sequence left.
    pub(super) fn show_open_sequence(&self, ui: &PrismStudio) {
        self.stop_playback(ui);
        ui.set_selected_clip_index(-1);
        ui.set_selected_clips("".into());
        self.sequence_in.set(None);
        self.sequence_out.set(None);
        if let (Some(project), Some(path)) = (
            self.project.borrow().as_ref(),
            self.project_path.borrow().as_ref(),
        ) {
            apply_project_summary(ui, project, path);
        }
        self.refresh_timeline_waveforms(ui);
        self.refresh_source_markers(ui);
        self.update_inspector(ui);
        self.update_ruler(ui);
        self.show_sequence_marks(ui);
        self.seek_time(ui, self.playhead.get());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_commands::{Command, CommandEngine};

    fn project_with(names: &[&str]) -> (Project, Vec<SequenceId>) {
        let mut project = Project::new("Tabs");
        let ids: Vec<_> = names.iter().map(|_| SequenceId::new()).collect();
        let commands = ids
            .iter()
            .zip(names)
            .map(|(id, name)| Command::CreateSequence {
                id: *id,
                name: (*name).to_owned(),
            })
            .collect();
        CommandEngine::execute_transaction(&mut project, "Sequences", commands).unwrap();
        (project, ids)
    }

    #[test]
    fn falls_back_to_the_first_sequence() {
        let (project, ids) = project_with(&["B", "A"]);
        set_active(None);
        let first = *project.sequences.keys().next().unwrap();
        assert_eq!(project.active_sequence_key(), Some(&first));
        set_active(Some(SequenceId::new()));
        assert_eq!(project.active_sequence().map(|s| s.id), Some(first));
        let other = ids.into_iter().find(|id| *id != first).unwrap();
        set_active(Some(other));
        assert_eq!(
            project.active_sequence_entry().map(|(id, _)| *id),
            Some(other)
        );
        set_active(None);
    }

    #[test]
    fn tabs_sort_by_name_and_new_names_are_free() {
        let (project, _) = project_with(&["sequence 02", "Sequence 01", "Main"]);
        let names: Vec<_> = tabs(&project).into_iter().map(|(_, name)| name).collect();
        assert_eq!(names, ["Main", "Sequence 01", "sequence 02"]);
        assert_eq!(next_name(&project), "Sequence 02");
        assert_eq!(next_name(&Project::new("Empty")), "Sequence 01");
    }
}

#[cfg(test)]
#[path = "active_sequence_tests.rs"]
mod runtime_tests;

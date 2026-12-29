//! Program-monitor title drafts are rendered into paused previews only.

use super::{NativeExportRuntime, PrismStudio};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::Command;
use prism_core::{ProjectId, SequenceId, TitleId};
use prism_project::{Project, Title};
use prism_timeline::RationalTime;

#[derive(Clone)]
pub(super) struct ProgramTitleDraft {
    project: ProjectId,
    sequence: SequenceId,
    title: TitleId,
    original: String,
    pub(super) text: String,
}

fn visible(title: &Title, time: RationalTime) -> bool {
    time >= title.start
        && title
            .start
            .checked_add(title.duration)
            .is_ok_and(|end| time < end)
}

impl ProgramTitleDraft {
    fn matches(&self, project: ProjectId, sequence: SequenceId, title: &Title) -> bool {
        self.project == project
            && self.sequence == sequence
            && self.title == title.id
            && self.original == title.text
    }

    pub(super) fn preview(
        &self,
        project: ProjectId,
        sequence: SequenceId,
        time: RationalTime,
        titles: &mut [(Title, prism_project::TitleStyle)],
    ) -> bool {
        if let Some((title, _)) = titles
            .iter_mut()
            .find(|(title, _)| self.matches(project, sequence, title) && visible(title, time))
        {
            title.text.clone_from(&self.text);
            true
        } else {
            false
        }
    }
}

impl NativeExportRuntime {
    pub(super) fn visible_selected_title(&self, ui: &PrismStudio) -> Option<ProgramTitleDraft> {
        let index = usize::try_from(ui.get_selected_title_index()).ok()?;
        let project = self.project.borrow();
        let project = project.as_ref()?;
        let sequence = project.active_sequence()?;
        let title = sequence.titles.get(index)?;
        visible(title, self.playhead.get()).then(|| ProgramTitleDraft {
            project: project.id,
            sequence: sequence.id,
            title: title.id,
            original: title.text.clone(),
            text: title.text.clone(),
        })
    }

    pub(super) fn title_draft_available(&self, draft: &ProgramTitleDraft) -> bool {
        let project = self.project.borrow();
        project.as_ref().is_some_and(|project| {
            draft_title(project, draft).is_some_and(|title| visible(title, self.playhead.get()))
        })
    }

    pub(super) fn apply_program_title(
        &self,
        ui: &PrismStudio,
        draft: &ProgramTitleDraft,
    ) -> Result<(), String> {
        let text = draft.text.trim();
        let (mut title, shapes) = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| {
                let title = draft_title(project, draft)?.clone();
                let shapes = !project.title_style(title.id).shapes.is_empty();
                Some((title, shapes))
            })
            .ok_or("The title changed while you were editing it")?;
        // A shape graphic may have no text; any other title needs some.
        if text.is_empty() && !shapes {
            return Err("Title text cannot be empty".to_owned());
        }
        if title.text == text {
            self.seek_time(ui, self.playhead.get());
            return Ok(());
        }
        text.clone_into(&mut title.text);
        self.commit(
            ui,
            Command::UpdateTitle {
                sequence_id: draft.sequence,
                title,
            },
            "Edit title text",
        )?;
        self.update_title_inspector(ui);
        Ok(())
    }
}

fn draft_title<'a>(project: &'a Project, draft: &ProgramTitleDraft) -> Option<&'a Title> {
    project
        .sequences
        .get(&draft.sequence)?
        .titles
        .iter()
        .find(|title| draft.matches(project.id, draft.sequence, title))
}

impl super::NativeExportRuntime {
    /// Puts the Program title draft, if any, into `titles` for a paused
    /// frame; whether it did.
    pub(super) fn preview_title_draft(
        &self,
        project: ProjectId,
        sequence: SequenceId,
        time: RationalTime,
        titles: &mut [(Title, prism_project::TitleStyle)],
    ) -> bool {
        self.program_title_draft
            .borrow()
            .as_ref()
            .is_some_and(|draft| draft.preview(project, sequence, time, titles))
    }
}

//! Snapshot-based undo records.

use super::{CommandError, Event};
use prism_project::Project;

/// Result of an atomic command batch.
#[derive(Debug)]
pub struct TransactionOutcome {
    /// Events published in command order after commit.
    pub events: Vec<Event>,
    /// Snapshot-based undo record for this initial architecture.
    pub undo: UndoRecord,
}

/// Reversible project-state record.
#[derive(Debug)]
pub struct UndoRecord {
    pub(super) label: String,
    pub(super) previous: Project,
    pub(super) expected_revision: u64,
}

impl UndoRecord {
    /// User-visible transaction label.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Stores `analysis` of `media` in the state this record restores, when
    /// that state holds the media (`docs/QUESTIONS.md`, "Stabilise"). An
    /// analysis is measured from the source rather than edited, so it
    /// belongs in every state, and undoing past the edit that needed it
    /// must not throw it away.
    pub fn keep_stabilisation_analysis(
        &mut self,
        media: prism_core::MediaAssetId,
        analysis: &prism_project::StabilisationAnalysis,
    ) {
        if self.previous.media.contains_key(&media) {
            self.previous
                .set_stabilisation_analysis(media, Some(analysis.clone()));
        }
    }

    /// Restores the state before this transaction and returns a redo record.
    ///
    /// # Errors
    ///
    /// Returns [`CommandError::RevisionConflict`] if later edits made this
    /// record stale.
    pub fn apply(self, project: &mut Project) -> Result<Self, CommandError> {
        if project.revision() != self.expected_revision {
            return Err(CommandError::RevisionConflict {
                expected: self.expected_revision,
                actual: project.revision(),
            });
        }
        let current = std::mem::replace(project, self.previous);
        Ok(Self {
            label: self.label,
            previous: current,
            expected_revision: project.revision(),
        })
    }
}

//! Clip markers on source media (`docs/QUESTIONS.md`, "Clip markers"):
//! add, rename and delete, each undoable. Marker IDs are shared with
//! sequence markers, so a new one must be unused by both.

use super::{CommandError, Event};
use prism_core::{MarkerId, MediaAssetId};
use prism_project::{Project, SourceMarker};
use prism_timeline::RationalTime;

/// A clip marker change, wrapped by [`super::Command::SourceMarker`].
#[derive(Clone, Debug)]
pub enum SourceMarkerCommand {
    /// Marks a media file at an exact source time.
    Add {
        /// New marker identifier.
        id: MarkerId,
        /// Marked media.
        media_id: MediaAssetId,
        /// Exact, non-negative source time.
        time: RationalTime,
        /// Non-empty label.
        label: String,
    },
    /// Renames a clip marker.
    Rename {
        /// Marker to rename.
        marker_id: MarkerId,
        /// New non-empty label.
        label: String,
    },
    /// Removes a clip marker.
    Delete {
        /// Marker to remove.
        marker_id: MarkerId,
    },
}

/// What a [`SourceMarkerCommand`] changed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SourceMarkerEvent {
    /// A clip marker was added.
    Added {
        /// New marker.
        id: MarkerId,
    },
    /// A clip marker was renamed.
    Renamed {
        /// Renamed marker.
        id: MarkerId,
    },
    /// A clip marker was removed.
    Deleted {
        /// Removed marker.
        id: MarkerId,
    },
}

fn checked_label(label: &str) -> Result<String, CommandError> {
    let label = label.trim();
    if label.is_empty() {
        return Err(CommandError::EmptyField { field: "label" });
    }
    Ok(label.to_owned())
}

pub(super) fn apply(
    project: &mut Project,
    command: SourceMarkerCommand,
) -> Result<Event, CommandError> {
    let event = match command {
        SourceMarkerCommand::Add {
            id,
            media_id,
            time,
            label,
        } => {
            if !project.media.contains_key(&media_id) {
                return Err(CommandError::MediaNotFound);
            }
            if !time.is_non_negative() {
                return Err(CommandError::InvalidTime {
                    field: "time",
                    constraint: "non-negative",
                });
            }
            let in_use = project.source_marker(id).is_some()
                || project
                    .sequences
                    .values()
                    .any(|sequence| sequence.markers.iter().any(|marker| marker.id == id));
            if in_use {
                return Err(CommandError::DuplicateId);
            }
            project.insert_source_marker(SourceMarker {
                id,
                media_id,
                time,
                label: checked_label(&label)?,
            });
            SourceMarkerEvent::Added { id }
        }
        SourceMarkerCommand::Rename { marker_id, label } => {
            let mut marker = project
                .source_marker(marker_id)
                .cloned()
                .ok_or(CommandError::MarkerNotFound)?;
            marker.label = checked_label(&label)?;
            project.insert_source_marker(marker);
            SourceMarkerEvent::Renamed { id: marker_id }
        }
        SourceMarkerCommand::Delete { marker_id } => {
            project
                .remove_source_marker(marker_id)
                .ok_or(CommandError::MarkerNotFound)?;
            SourceMarkerEvent::Deleted { id: marker_id }
        }
    };
    Ok(Event::SourceMarkerChanged(event))
}

//! Marker colours (`docs/QUESTIONS.md`, "Marker navigation and colours"):
//! one command sets a sequence or clip marker's colour as one undoable step.

use super::{CommandError, Event};
use prism_core::MarkerId;
use prism_project::{MarkerColor, Project};

/// Sets marker `marker_id`'s colour; the marker may be a sequence marker or
/// a clip marker.
pub(super) fn set_marker_color(
    project: &mut Project,
    marker_id: MarkerId,
    color: MarkerColor,
) -> Result<Event, CommandError> {
    if !project.marker_exists(marker_id) {
        return Err(CommandError::MarkerNotFound);
    }
    project.set_marker_color(marker_id, color);
    Ok(Event::MarkerColorChanged { id: marker_id })
}

pub(super) fn set_marker_duration(
    project: &mut Project,
    marker_id: MarkerId,
    duration: prism_timeline::RationalTime,
) -> Result<Event, CommandError> {
    if !project.marker_exists(marker_id) {
        return Err(CommandError::MarkerNotFound);
    }
    if !duration.is_non_negative() {
        return Err(CommandError::InvalidMarkerDuration);
    }
    project.set_marker_duration(marker_id, duration);
    Ok(Event::MarkerDurationChanged { id: marker_id })
}

pub(super) fn set_marker_comment(
    project: &mut Project,
    marker_id: MarkerId,
    comment: String,
) -> Result<Event, CommandError> {
    if !project.marker_exists(marker_id) {
        return Err(CommandError::MarkerNotFound);
    }
    if !prism_project::is_valid_marker_comment(&comment) {
        return Err(CommandError::InvalidMarkerComment);
    }
    project.set_marker_comment(marker_id, comment);
    Ok(Event::MarkerCommentChanged { id: marker_id })
}

#[cfg(test)]
mod tests {
    use crate::{Command, CommandEngine, CommandError, Event};
    use prism_core::{MarkerId, SequenceId};
    use prism_project::{MarkerColor, Project, Sequence};
    use prism_timeline::RationalTime;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn a_colour_is_set_reset_and_refused_for_unknown_markers() -> TestResult {
        let mut project = Project::new("Colours");
        let sequence_id = SequenceId::new();
        project.sequences.insert(
            sequence_id,
            Sequence {
                id: sequence_id,
                name: "Main".to_owned(),
                markers: Vec::new(),
                transitions: Vec::new(),
                titles: Vec::new(),
                tracks: Vec::new(),
            },
        );
        let id = MarkerId::new();
        CommandEngine::execute(
            &mut project,
            Command::AddMarker {
                sequence_id,
                id,
                time: RationalTime::ZERO,
                label: "Intro".to_owned(),
            },
        )?;
        let set = |color| Command::SetMarkerColor {
            marker_id: id,
            color,
        };
        let events = CommandEngine::execute(&mut project, set(MarkerColor::Violet))?;
        assert_eq!(events, vec![Event::MarkerColorChanged { id }]);
        assert_eq!(project.marker_color(id), MarkerColor::Violet);
        CommandEngine::execute(&mut project, set(MarkerColor::Amber))?;
        assert!(project.marker_colors().is_empty(), "back to the default");
        let unknown = Command::SetMarkerColor {
            marker_id: MarkerId::new(),
            color: MarkerColor::Red,
        };
        assert!(matches!(
            CommandEngine::execute(&mut project, unknown),
            Err(CommandError::MarkerNotFound)
        ));
        Ok(())
    }
}

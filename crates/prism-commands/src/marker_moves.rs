//! Moving markers (`docs/QUESTIONS.md`, "Moving markers"): one command puts
//! a sequence marker at a new sequence time or a clip marker at a new source
//! time, as one undoable step. Colour, comment and duration stay with it.

use super::{CommandError, Event};
use prism_core::MarkerId;
use prism_project::Project;
use prism_timeline::RationalTime;

/// A marker change, wrapped by [`super::Command::Marker`].
#[derive(Clone, Copy, Debug)]
pub enum MarkerCommand {
    /// Moves a sequence marker (to a sequence time) or a clip marker (to a
    /// source time on its media).
    Move {
        /// Marker to move.
        marker_id: MarkerId,
        /// Exact, non-negative new time.
        time: RationalTime,
    },
}

pub(super) fn apply(project: &mut Project, command: MarkerCommand) -> Result<Event, CommandError> {
    match command {
        MarkerCommand::Move { marker_id, time } => move_marker(project, marker_id, time),
    }
}

fn move_marker(
    project: &mut Project,
    marker_id: MarkerId,
    time: RationalTime,
) -> Result<Event, CommandError> {
    if !time.is_non_negative() {
        return Err(CommandError::InvalidTime {
            field: "marker_time",
            constraint: "non-negative",
        });
    }
    if let Some(mut marker) = project.source_marker(marker_id).cloned() {
        marker.time = time;
        project.insert_source_marker(marker);
        return Ok(Event::MarkerMoved { id: marker_id });
    }
    let sequence = project
        .sequences
        .values_mut()
        .find(|sequence| sequence.markers.iter().any(|marker| marker.id == marker_id))
        .ok_or(CommandError::MarkerNotFound)?;
    let index = sequence
        .markers
        .iter()
        .position(|marker| marker.id == marker_id)
        .ok_or(CommandError::MarkerNotFound)?;
    let mut marker = sequence.markers.remove(index);
    marker.time = time;
    // Markers stay in time order; a moved marker goes after any already at
    // its new time, as an added one would.
    let index = sequence
        .markers
        .partition_point(|existing| existing.time <= time);
    sequence.markers.insert(index, marker);
    Ok(Event::MarkerMoved { id: marker_id })
}

#[cfg(test)]
mod tests {
    use crate::{Command, CommandEngine, CommandError, Event, MarkerCommand, SourceMarkerCommand};
    use prism_core::{MarkerId, MediaAssetId, SequenceId};
    use prism_project::{MarkerColor, Project};
    use prism_timeline::RationalTime;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn s(seconds: i64) -> RationalTime {
        RationalTime::from_integer(seconds)
    }

    fn marker(sequence_id: SequenceId, id: MarkerId, time: i64, label: &str) -> Command {
        Command::AddMarker {
            sequence_id,
            id,
            time: s(time),
            label: label.to_owned(),
        }
    }

    fn moved(marker_id: MarkerId, time: RationalTime) -> Command {
        Command::Marker(MarkerCommand::Move { marker_id, time })
    }

    fn labels(project: &Project, sequence_id: SequenceId) -> Vec<(String, RationalTime)> {
        project.sequences[&sequence_id]
            .markers
            .iter()
            .map(|marker| (marker.label.clone(), marker.time))
            .collect()
    }

    #[test]
    fn sequence_markers_move_in_time_order_and_undo() -> TestResult {
        let mut project = Project::new("Moves");
        let sequence_id = SequenceId::new();
        let (first, second) = (MarkerId::new(), MarkerId::new());
        CommandEngine::execute_transaction(
            &mut project,
            "Setup",
            vec![
                Command::CreateSequence {
                    id: sequence_id,
                    name: "Main".to_owned(),
                },
                marker(sequence_id, first, 1, "A"),
                marker(sequence_id, second, 4, "B"),
                Command::SetMarkerColor {
                    marker_id: first,
                    color: MarkerColor::Green,
                },
            ],
        )?;
        let outcome = CommandEngine::execute_transaction(
            &mut project,
            "Move marker",
            vec![moved(first, s(6))],
        )?;
        assert_eq!(outcome.events, vec![Event::MarkerMoved { id: first }]);
        assert_eq!(
            labels(&project, sequence_id),
            vec![("B".to_owned(), s(4)), ("A".to_owned(), s(6))]
        );
        assert_eq!(project.marker_color(first), MarkerColor::Green);
        outcome.undo.apply(&mut project)?;
        assert_eq!(
            labels(&project, sequence_id),
            vec![("A".to_owned(), s(1)), ("B".to_owned(), s(4))]
        );
        Ok(())
    }

    #[test]
    fn clip_markers_move_in_source_time_and_bad_moves_are_refused() -> TestResult {
        let mut project = Project::new("Moves");
        let (media_id, id) = (MediaAssetId::new(), MarkerId::new());
        CommandEngine::execute_transaction(
            &mut project,
            "Setup",
            vec![
                Command::ImportMedia {
                    id: media_id,
                    source_path: "/media/a.mov".to_owned(),
                },
                Command::SourceMarker(SourceMarkerCommand::Add {
                    id,
                    media_id,
                    time: s(2),
                    label: "Laugh".to_owned(),
                }),
            ],
        )?;
        CommandEngine::execute(&mut project, moved(id, s(3)))?;
        let marker = project.source_marker(id).ok_or("marker")?;
        assert_eq!((marker.time, marker.label.as_str()), (s(3), "Laugh"));
        assert!(matches!(
            CommandEngine::execute(&mut project, moved(id, s(-1))),
            Err(CommandError::InvalidTime { .. })
        ));
        assert_eq!(
            CommandEngine::execute(&mut project, moved(MarkerId::new(), s(1))),
            Err(CommandError::MarkerNotFound)
        );
        Ok(())
    }
}

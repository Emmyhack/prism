//! Clip markers on source media.

use super::{Command, CommandEngine, CommandError, Event, SourceMarkerCommand, SourceMarkerEvent};
use prism_core::{MarkerId, MediaAssetId, SequenceId};
use prism_project::Project;
use prism_timeline::RationalTime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

fn project() -> Result<(Project, MediaAssetId, SequenceId), Box<dyn std::error::Error>> {
    let mut project = Project::new("Clip markers");
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    CommandEngine::execute_transaction(
        &mut project,
        "Setup",
        vec![
            Command::ImportMedia {
                id: media_id,
                source_path: "/media/a.mov".to_owned(),
            },
            Command::CreateSequence {
                id: sequence_id,
                name: "Main".to_owned(),
            },
        ],
    )?;
    Ok((project, media_id, sequence_id))
}

fn add(id: MarkerId, media_id: MediaAssetId, time: RationalTime, label: &str) -> Command {
    Command::SourceMarker(SourceMarkerCommand::Add {
        id,
        media_id,
        time,
        label: label.to_owned(),
    })
}

#[test]
fn clip_markers_add_rename_delete_and_undo() -> TestResult {
    let (mut project, media_id, _) = project()?;
    let id = MarkerId::new();
    let added = CommandEngine::execute_transaction(
        &mut project,
        "Add",
        vec![add(id, media_id, s(2), "  Laugh  ")],
    )?;
    assert_eq!(
        added.events,
        vec![Event::SourceMarkerChanged(SourceMarkerEvent::Added { id })]
    );
    let marker = project.source_marker(id).ok_or("marker")?;
    assert_eq!((marker.time, marker.label.as_str()), (s(2), "Laugh"));
    assert_eq!(project.media_markers(media_id).len(), 1);

    CommandEngine::execute(
        &mut project,
        Command::SourceMarker(SourceMarkerCommand::Rename {
            marker_id: id,
            label: "Big laugh".to_owned(),
        }),
    )?;
    assert_eq!(
        project.source_marker(id).map(|m| m.label.as_str()),
        Some("Big laugh")
    );
    let deleted = CommandEngine::execute_transaction(
        &mut project,
        "Delete",
        vec![Command::SourceMarker(SourceMarkerCommand::Delete {
            marker_id: id,
        })],
    )?;
    assert!(project.source_marker(id).is_none());
    deleted.undo.apply(&mut project)?;
    assert!(project.source_marker(id).is_some(), "undo restores it");
    Ok(())
}

#[test]
fn invalid_clip_markers_are_refused() -> TestResult {
    let (mut project, media_id, sequence_id) = project()?;
    let cases = [
        (
            add(MarkerId::new(), MediaAssetId::new(), s(1), "x"),
            CommandError::MediaNotFound,
        ),
        (
            add(MarkerId::new(), media_id, s(-1), "x"),
            CommandError::InvalidTime {
                field: "time",
                constraint: "non-negative",
            },
        ),
        (
            add(MarkerId::new(), media_id, s(1), "  "),
            CommandError::EmptyField { field: "label" },
        ),
        (
            Command::SourceMarker(SourceMarkerCommand::Delete {
                marker_id: MarkerId::new(),
            }),
            CommandError::MarkerNotFound,
        ),
    ];
    for (command, expected) in cases {
        assert_eq!(CommandEngine::execute(&mut project, command), Err(expected));
    }
    // IDs are shared with sequence markers, in both directions.
    let shared = MarkerId::new();
    CommandEngine::execute(
        &mut project,
        Command::AddMarker {
            sequence_id,
            id: shared,
            time: s(1),
            label: "Chapter".to_owned(),
        },
    )?;
    assert_eq!(
        CommandEngine::execute(&mut project, add(shared, media_id, s(1), "x")),
        Err(CommandError::DuplicateId)
    );
    let source = MarkerId::new();
    CommandEngine::execute(&mut project, add(source, media_id, s(1), "x"))?;
    assert_eq!(
        CommandEngine::execute(
            &mut project,
            Command::AddMarker {
                sequence_id,
                id: source,
                time: s(1),
                label: "Chapter".to_owned(),
            },
        ),
        Err(CommandError::DuplicateId)
    );
    Ok(())
}

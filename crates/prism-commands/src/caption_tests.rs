//! Caption edits.

use super::{CaptionCommand, CaptionEvent, ClipEdge, Command, CommandEngine, CommandError, Event};
use prism_core::{CaptionId, ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::{Caption, Project, TrackKind};
use prism_timeline::RationalTime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

fn caption(start: i64, duration: i64, text: &str) -> Caption {
    Caption {
        id: CaptionId::new(),
        start: s(start),
        duration: s(duration),
        text: text.to_owned(),
        words: Vec::new(),
    }
}

/// A sequence with one 4 s video clip at 0 s.
fn project() -> Result<(Project, SequenceId, TrackId, ClipId), Box<dyn std::error::Error>> {
    let mut project = Project::new("Captions");
    let (media_id, sequence_id, track_id, clip_id) = (
        MediaAssetId::new(),
        SequenceId::new(),
        TrackId::new(),
        ClipId::new(),
    );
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
            Command::CreateTrack {
                sequence_id,
                id: track_id,
                kind: TrackKind::Video,
            },
            Command::InsertClip {
                sequence_id,
                track_id,
                id: clip_id,
                media_id,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                source_duration: s(4),
            },
        ],
    )?;
    Ok((project, sequence_id, track_id, clip_id))
}

#[test]
fn captions_add_update_delete_and_replace_with_undo() -> TestResult {
    let (mut project, sequence_id, ..) = project()?;
    let first = caption(0, 2, "Hello");
    let add = |caption: Caption| {
        Command::Caption(CaptionCommand::Add {
            sequence_id,
            caption,
        })
    };
    let outcome =
        CommandEngine::execute_transaction(&mut project, "Add", vec![add(first.clone())])?;
    assert_eq!(
        outcome.events,
        vec![Event::CaptionChanged(CaptionEvent::Added { id: first.id })]
    );
    CommandEngine::execute(&mut project, add(caption(2, 1, "world")))?;
    assert_eq!(project.captions(sequence_id).len(), 2);

    let edited = Caption {
        text: "Hello there".to_owned(),
        ..first.clone()
    };
    CommandEngine::execute(
        &mut project,
        Command::Caption(CaptionCommand::Update {
            sequence_id,
            caption: edited,
        }),
    )?;
    assert_eq!(project.captions(sequence_id)[0].text, "Hello there");
    let deleted = CommandEngine::execute_transaction(
        &mut project,
        "Delete",
        vec![Command::Caption(CaptionCommand::Delete {
            sequence_id,
            caption_id: first.id,
        })],
    )?;
    assert_eq!(project.captions(sequence_id).len(), 1);
    deleted.undo.apply(&mut project)?;
    assert_eq!(project.captions(sequence_id).len(), 2, "undo restores");

    // Replace swaps the whole list in one step, sorted by time.
    CommandEngine::execute(
        &mut project,
        Command::Caption(CaptionCommand::Replace {
            sequence_id,
            captions: vec![caption(5, 1, "c"), caption(1, 1, "a"), caption(3, 1, "b")],
        }),
    )?;
    let texts: Vec<&str> = project
        .captions(sequence_id)
        .iter()
        .map(|caption| caption.text.as_str())
        .collect();
    assert_eq!(texts, ["a", "b", "c"]);
    Ok(())
}

#[test]
fn invalid_captions_are_refused() -> TestResult {
    let (mut project, sequence_id, ..) = project()?;
    let existing = caption(0, 2, "Hello");
    CommandEngine::execute(
        &mut project,
        Command::Caption(CaptionCommand::Add {
            sequence_id,
            caption: existing.clone(),
        }),
    )?;
    let add = |caption: Caption| {
        Command::Caption(CaptionCommand::Add {
            sequence_id,
            caption,
        })
    };
    let cases = [
        (
            add(caption(1, 2, "Overlap")),
            CommandError::InvalidCaption("captions may not overlap"),
        ),
        (
            add(caption(4, 1, "  ")),
            CommandError::InvalidCaption(
                "a caption needs text, a start at or after 0 and a positive length",
            ),
        ),
        (add(existing.clone()), CommandError::DuplicateId),
        (
            Command::Caption(CaptionCommand::Delete {
                sequence_id,
                caption_id: CaptionId::new(),
            }),
            CommandError::CaptionNotFound,
        ),
        (
            Command::Caption(CaptionCommand::Add {
                sequence_id: SequenceId::new(),
                caption: caption(9, 1, "x"),
            }),
            CommandError::SequenceNotFound,
        ),
    ];
    for (command, expected) in cases {
        assert_eq!(CommandEngine::execute(&mut project, command), Err(expected));
    }
    Ok(())
}

#[test]
fn ripple_edits_move_later_captions_like_titles() -> TestResult {
    let (mut project, sequence_id, track_id, clip_id) = project()?;
    CommandEngine::execute(
        &mut project,
        Command::Caption(CaptionCommand::Replace {
            sequence_id,
            captions: vec![caption(1, 1, "inside"), caption(5, 1, "after")],
        }),
    )?;
    // Shortening the clip's end by 1 s pulls material from its old end
    // (4 s) 1 s earlier; the caption inside the clip stays.
    CommandEngine::execute(
        &mut project,
        Command::RippleTrim {
            sequence_id,
            track_id,
            clip_id,
            edge: ClipEdge::End,
            delta: s(-1),
        },
    )?;
    let starts: Vec<RationalTime> = project
        .captions(sequence_id)
        .iter()
        .map(|caption| caption.start)
        .collect();
    assert_eq!(
        starts,
        [s(1), s(4)],
        "the later caption moved with the ripple"
    );
    Ok(())
}

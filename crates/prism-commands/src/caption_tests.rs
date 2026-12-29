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
        style: None,
        speaker: None,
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

#[test]
fn caption_tracks_are_undoable_and_ripple_moves_every_track() -> TestResult {
    let (mut project, sequence_id, track_id, clip_id) = project()?;
    let replace = |captions| {
        Command::Caption(CaptionCommand::Replace {
            sequence_id,
            captions,
        })
    };
    CommandEngine::execute(&mut project, replace(vec![caption(5, 1, "after")]))?;
    let added = CommandEngine::execute(
        &mut project,
        Command::Caption(CaptionCommand::AddTrack {
            sequence_id,
            name: "Español".to_owned(),
        }),
    )?;
    assert_eq!(
        added,
        [Event::CaptionChanged(CaptionEvent::TracksChanged {
            sequence_id,
            active: 1
        })]
    );
    assert!(project.captions(sequence_id).is_empty());
    CommandEngine::execute(&mut project, replace(vec![caption(6, 1, "después")]))?;
    // Ripple moves the inactive English track too.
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
    assert_eq!(project.captions(sequence_id)[0].start, s(5));
    let tracks = project.caption_tracks(sequence_id);
    assert_eq!(tracks.tracks[0].captions[0].start, s(4));

    let duplicate = Command::Caption(CaptionCommand::Add {
        sequence_id,
        caption: tracks.tracks[0].captions[0].clone(),
    });
    assert!(matches!(
        CommandEngine::execute(&mut project, duplicate),
        Err(CommandError::DuplicateId)
    ));
    let bad = Command::Caption(CaptionCommand::RenameTrack {
        sequence_id,
        index: 1,
        name: "captions".to_owned(),
    });
    assert!(matches!(
        CommandEngine::execute(&mut project, bad),
        Err(CommandError::InvalidCaption(_))
    ));
    CommandEngine::execute(
        &mut project,
        Command::Caption(CaptionCommand::ShowTrackWith {
            sequence_id,
            index: Some(0),
        }),
    )?;
    assert_eq!(
        project.shown_with_captions(sequence_id).map(<[_]>::len),
        Some(1)
    );
    let removed = CommandEngine::execute_transaction(
        &mut project,
        "Delete caption track",
        vec![Command::Caption(CaptionCommand::RemoveTrack {
            sequence_id,
            index: 1,
        })],
    )?;
    assert_eq!(project.caption_track_names(sequence_id).0, ["Captions"]);
    assert_eq!(project.captions(sequence_id)[0].text, "after");
    removed.undo.apply(&mut project)?;
    assert_eq!(project.caption_track_names(sequence_id).1, 1);
    assert_eq!(project.captions(sequence_id)[0].text, "después");
    Ok(())
}

#[test]
fn caption_track_languages_are_checked_and_undoable() -> TestResult {
    let (mut project, sequence_id, _, _) = project()?;
    CommandEngine::execute(
        &mut project,
        Command::Caption(CaptionCommand::AddTrack {
            sequence_id,
            name: "Español".to_owned(),
        }),
    )?;
    let language = |language: Option<&str>| {
        Command::Caption(CaptionCommand::SetTrackLanguage {
            sequence_id,
            index: 1,
            language: language.map(str::to_owned),
        })
    };
    let named = CommandEngine::execute_transaction(
        &mut project,
        "Set caption track language",
        vec![language(Some("spa"))],
    )?;
    assert_eq!(
        project.caption_tracks(sequence_id).tracks[1]
            .language
            .as_deref(),
        Some("spa")
    );
    assert!(matches!(
        CommandEngine::execute(&mut project, language(Some("Spanish"))),
        Err(CommandError::InvalidCaption(_))
    ));
    named.undo.apply(&mut project)?;
    assert_eq!(project.caption_tracks(sequence_id).tracks[1].language, None);
    Ok(())
}

#[test]
fn caption_track_styles_are_checked_and_undoable() -> TestResult {
    let (mut project, sequence_id, _, _) = project()?;
    let style = |style| {
        Command::Caption(CaptionCommand::SetTrackStyle {
            sequence_id,
            index: 0,
            style,
        })
    };
    let social = prism_project::CaptionStyle::PRESETS[3].1;
    let styled =
        CommandEngine::execute_transaction(&mut project, "Style track", vec![style(Some(social))])?;
    assert_eq!(project.caption_track_style(sequence_id, 0), Some(social));
    let mut bad = social;
    bad.size = 1.0;
    assert!(matches!(
        CommandEngine::execute(&mut project, style(Some(bad))),
        Err(CommandError::InvalidCaption(_))
    ));
    styled.undo.apply(&mut project)?;
    assert_eq!(project.caption_track_style(sequence_id, 0), None);
    Ok(())
}

#[test]
fn a_caption_keeps_its_own_style_and_bad_ones_are_refused() -> TestResult {
    let (mut project, sequence_id, _, _) = project()?;
    let added = caption(0, 2, "Hello");
    CommandEngine::execute(
        &mut project,
        Command::Caption(CaptionCommand::Add {
            sequence_id,
            caption: added.clone(),
        }),
    )?;
    let update = |style| {
        Command::Caption(CaptionCommand::Update {
            sequence_id,
            caption: Caption {
                style,
                ..added.clone()
            },
        })
    };
    let social = prism_project::CaptionStyle::PRESETS[3].1;
    let styled = CommandEngine::execute_transaction(
        &mut project,
        "Style caption",
        vec![update(Some(social))],
    )?;
    assert_eq!(project.captions(sequence_id)[0].style, Some(social));
    let mut bad = social;
    bad.size = 1.0;
    assert!(CommandEngine::execute(&mut project, update(Some(bad))).is_err());
    assert_eq!(project.captions(sequence_id)[0].style, Some(social));
    styled.undo.apply(&mut project)?;
    assert_eq!(project.captions(sequence_id)[0].style, None);
    Ok(())
}

//! Pointing a clip at other media (`SetClipSource`, used by Reverse).

use super::{AudioCommand, Command, CommandEngine, CommandError, Event};
use prism_core::{ClipId, LinkId, MediaAssetId, SequenceId, TrackId};
use prism_project::{AnimatedProperty, ClipTransform, KeyframeInterpolation, Project, TrackKind};
use prism_timeline::RationalTime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

struct Fixture {
    project: Project,
    sequence_id: SequenceId,
    original: MediaAssetId,
    reversed: MediaAssetId,
    video: TrackId,
    audio: TrackId,
    clip: ClipId,
    sound: ClipId,
    scaled: ClipTransform,
}

/// A linked 4 s picture and sound pair on `original` at 2x, with a
/// transform, a keyframe and a fade, plus a second media item `reversed`.
fn fixture() -> Result<Fixture, Box<dyn std::error::Error>> {
    let mut project = Project::new("Source");
    let (original, reversed, sequence_id) =
        (MediaAssetId::new(), MediaAssetId::new(), SequenceId::new());
    let (video, audio, clip, sound) =
        (TrackId::new(), TrackId::new(), ClipId::new(), ClipId::new());
    let scaled = ClipTransform {
        scale_x: 0.5,
        ..ClipTransform::default()
    };
    let mut commands = vec![
        Command::ImportMedia {
            id: original,
            source_path: "/media/a.mov".to_owned(),
        },
        Command::ImportMedia {
            id: reversed,
            source_path: "/cache/a-reversed.mov".to_owned(),
        },
        Command::CreateSequence {
            id: sequence_id,
            name: "Main".to_owned(),
        },
    ];
    for (track, kind, id) in [
        (video, TrackKind::Video, clip),
        (audio, TrackKind::Audio, sound),
    ] {
        commands.push(Command::CreateTrack {
            sequence_id,
            id: track,
            kind,
        });
        commands.push(Command::InsertClip {
            sequence_id,
            track_id: track,
            id,
            media_id: original,
            timeline_start: RationalTime::ZERO,
            source_start: s(1),
            source_duration: s(4),
        });
    }
    commands.extend([
        Command::LinkClips {
            sequence_id,
            link_id: LinkId::new(),
            clip_ids: vec![clip, sound],
        },
        Command::SetClipSpeed {
            sequence_id,
            track_id: video,
            clip_id: clip,
            speed: s(2),
        },
        Command::SetClipTransform {
            sequence_id,
            track_id: video,
            clip_id: clip,
            transform: scaled,
        },
        Command::SetClipKeyframe {
            sequence_id,
            track_id: video,
            clip_id: clip,
            property: AnimatedProperty::Opacity,
            time: s(1),
            value: 0.5,
            interpolation: KeyframeInterpolation::Linear,
        },
        Command::Audio(AudioCommand::SetClipFades {
            sequence_id,
            track_id: audio,
            clip_id: sound,
            fade_in: s(1),
            fade_out: RationalTime::ZERO,
        }),
    ]);
    CommandEngine::execute_transaction(&mut project, "Setup", commands)?;
    Ok(Fixture {
        project,
        sequence_id,
        original,
        reversed,
        video,
        audio,
        clip,
        sound,
        scaled,
    })
}

#[test]
fn a_clip_moves_to_other_media_keeping_everything_else() -> TestResult {
    let Fixture {
        mut project,
        sequence_id,
        original,
        reversed,
        video,
        audio,
        clip,
        sound,
        scaled,
    } = fixture()?;
    let outcome = CommandEngine::execute_transaction(
        &mut project,
        "Reverse",
        vec![
            Command::SetClipSource {
                sequence_id,
                track_id: video,
                clip_id: clip,
                media_id: reversed,
                source_start: s(5),
            },
            Command::SetClipSource {
                sequence_id,
                track_id: audio,
                clip_id: sound,
                media_id: reversed,
                source_start: s(5),
            },
        ],
    )?;
    assert_eq!(outcome.events[0], Event::ClipSourceChanged { id: clip });
    let tracks = &project.sequences[&sequence_id].tracks;
    let moved = &tracks[0].clips[0];
    assert_eq!((moved.media_id, moved.source_start), (reversed, s(5)));
    assert_eq!(
        (moved.source_duration, moved.speed),
        (s(4), s(2)),
        "timing kept"
    );
    assert_eq!(moved.transform, scaled);
    assert_eq!(project.clip_keyframes(clip).len(), 1);
    assert_eq!(project.clip_fades(sound).fade_in, s(1));
    assert!(project.link_of_clip(clip).is_some(), "still linked");
    outcome.undo.apply(&mut project)?;
    let back = &project.sequences[&sequence_id].tracks[0].clips[0];
    assert_eq!((back.media_id, back.source_start), (original, s(1)));
    Ok(())
}

#[test]
fn invalid_sources_are_refused() -> TestResult {
    let Fixture {
        mut project,
        sequence_id,
        reversed,
        video,
        clip,
        ..
    } = fixture()?;

    let set = |media_id, source_start, clip_id| Command::SetClipSource {
        sequence_id,
        track_id: video,
        clip_id,
        media_id,
        source_start,
    };
    let refusals = [
        (
            set(MediaAssetId::new(), s(0), clip),
            CommandError::MediaNotFound,
        ),
        (
            set(reversed, s(-1), clip),
            CommandError::InvalidTime {
                field: "source_start",
                constraint: "non-negative",
            },
        ),
        (
            set(reversed, s(0), ClipId::new()),
            CommandError::ClipNotFound,
        ),
    ];
    for (command, expected) in refusals {
        assert_eq!(CommandEngine::execute(&mut project, command), Err(expected));
    }
    CommandEngine::execute(
        &mut project,
        Command::SetTrackLocked {
            sequence_id,
            track_id: video,
            locked: true,
        },
    )?;
    assert_eq!(
        CommandEngine::execute(&mut project, set(reversed, s(0), clip)),
        Err(CommandError::TrackLocked)
    );
    Ok(())
}

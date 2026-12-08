//! Frame hold on video clips.

use super::{Command, CommandEngine, CommandError, Event, PasteMode};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::{Project, TrackKind};
use prism_timeline::RationalTime;

pub(super) type TestResult = Result<(), Box<dyn std::error::Error>>;

pub(super) fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

pub(super) struct Fixture {
    pub(super) project: Project,
    pub(super) sequence_id: SequenceId,
    pub(super) video: TrackId,
    pub(super) audio: TrackId,
    pub(super) clip: ClipId,
    pub(super) sound: ClipId,
}

/// A 4 s video clip and a 4 s audio clip, both at 0 s.
pub(super) fn fixture() -> Result<Fixture, Box<dyn std::error::Error>> {
    let mut project = Project::new("Holds");
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let (video, audio, clip, sound) =
        (TrackId::new(), TrackId::new(), ClipId::new(), ClipId::new());
    let mut commands = vec![
        Command::ImportMedia {
            id: media_id,
            source_path: "/media/a.mov".to_owned(),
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
            media_id,
            timeline_start: RationalTime::ZERO,
            source_start: s(1),
            source_duration: s(4),
        });
    }
    CommandEngine::execute_transaction(&mut project, "Fixture", commands)?;
    Ok(Fixture {
        project,
        sequence_id,
        video,
        audio,
        clip,
        sound,
    })
}

fn hold(fixture: &Fixture, track: TrackId, clip: ClipId, time: Option<RationalTime>) -> Command {
    Command::SetClipHold {
        sequence_id: fixture.sequence_id,
        track_id: track,
        clip_id: clip,
        hold: time,
    }
}

#[test]
fn a_video_clip_holds_a_frame_and_releases_it_with_undo() -> TestResult {
    let mut fixture = fixture()?;
    let command = hold(&fixture, fixture.video, fixture.clip, Some(s(2)));
    let outcome = CommandEngine::execute_transaction(&mut fixture.project, "Hold", vec![command])?;
    assert_eq!(
        outcome.events,
        vec![Event::ClipHoldChanged {
            id: fixture.clip,
            hold: Some(s(2)),
        }]
    );
    assert_eq!(fixture.project.clip_hold(fixture.clip), Some(s(2)));
    outcome.undo.apply(&mut fixture.project)?;
    assert_eq!(fixture.project.clip_hold(fixture.clip), None);

    let refusals = [
        (
            hold(&fixture, fixture.audio, fixture.sound, Some(s(2))),
            CommandError::InvalidClipHold("frame hold applies to video clips"),
        ),
        (
            hold(&fixture, fixture.video, fixture.clip, Some(s(-1))),
            CommandError::InvalidClipHold("the held frame time must not be negative"),
        ),
    ];
    for (command, expected) in refusals {
        assert_eq!(
            CommandEngine::execute(&mut fixture.project, command),
            Err(expected)
        );
    }
    CommandEngine::execute(
        &mut fixture.project,
        Command::SetTrackLocked {
            sequence_id: fixture.sequence_id,
            track_id: fixture.video,
            locked: true,
        },
    )?;
    let command = hold(&fixture, fixture.video, fixture.clip, Some(s(2)));
    assert_eq!(
        CommandEngine::execute(&mut fixture.project, command),
        Err(CommandError::TrackLocked)
    );
    Ok(())
}

#[test]
fn edits_carry_the_hold_by_clip() -> TestResult {
    let mut fixture = fixture()?;
    let command = hold(&fixture, fixture.video, fixture.clip, Some(s(2)));
    CommandEngine::execute(&mut fixture.project, command)?;

    // A split gives both halves the hold.
    let right = ClipId::new();
    CommandEngine::execute(
        &mut fixture.project,
        Command::SplitClip {
            sequence_id: fixture.sequence_id,
            track_id: fixture.video,
            clip_id: fixture.clip,
            right_clip_id: right,
            timeline_position: s(1),
            linked_ids: Vec::new(),
            new_link_id: None,
        },
    )?;
    assert_eq!(fixture.project.clip_hold(right), Some(s(2)));

    // Duplicate copies it; copy and paste keep it.
    let copy = ClipId::new();
    CommandEngine::execute(
        &mut fixture.project,
        Command::DuplicateClip {
            sequence_id: fixture.sequence_id,
            track_id: fixture.video,
            clip_id: right,
            new_clip_id: copy,
            timeline_start: s(10),
            linked_ids: Vec::new(),
            new_link_id: None,
        },
    )?;
    assert_eq!(fixture.project.clip_hold(copy), Some(s(2)));
    let payload = super::copy_clips(
        &fixture.project,
        fixture.sequence_id,
        &[super::ClipRef {
            track_id: fixture.video,
            clip_id: copy,
        }],
    )?;
    assert_eq!(payload.clips[0].hold, Some(s(2)));
    let pasted = ClipId::new();
    CommandEngine::execute(
        &mut fixture.project,
        Command::PasteClips {
            sequence_id: fixture.sequence_id,
            payload,
            time: s(20),
            base_track_id: fixture.video,
            mode: PasteMode::Overwrite,
            clip_ids: vec![super::LinkedClipId {
                clip_id: copy,
                new_clip_id: pasted,
            }],
            link_ids: Vec::new(),
            split_ids: Vec::new(),
            split_link_ids: Vec::new(),
        },
    )?;
    assert_eq!(fixture.project.clip_hold(pasted), Some(s(2)));

    // Deleting a clip drops its hold.
    CommandEngine::execute(
        &mut fixture.project,
        Command::DeleteClip {
            sequence_id: fixture.sequence_id,
            track_id: fixture.video,
            clip_id: pasted,
        },
    )?;
    assert_eq!(fixture.project.clip_hold(pasted), None);
    assert_eq!(fixture.project.clip_holds().len(), 3);
    Ok(())
}

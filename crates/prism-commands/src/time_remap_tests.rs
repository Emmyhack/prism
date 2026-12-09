//! Time remapping: speed ramps and freeze frames inside a video clip.

use super::hold_tests::{Fixture, TestResult, fixture, s};
use super::{Command, CommandEngine, CommandError, Event};
use prism_core::{ClipId, TrackId};
use prism_timeline::{RationalTime, RetimePoint};

fn half(value: i64) -> RationalTime {
    RationalTime::new(value, 2).unwrap_or(RationalTime::ZERO)
}

fn point(timeline_time: RationalTime, source_time: RationalTime) -> RetimePoint {
    RetimePoint {
        timeline_time,
        source_time,
    }
}

fn remap(
    fixture: &Fixture,
    track: TrackId,
    clip: ClipId,
    points: Option<Vec<RetimePoint>>,
) -> Command {
    Command::SetClipTimeRemap {
        sequence_id: fixture.sequence_id,
        track_id: track,
        clip_id: clip,
        points,
    }
}

fn the_clip(fixture: &Fixture) -> Result<prism_project::Clip, Box<dyn std::error::Error>> {
    Ok(fixture.project.sequences[&fixture.sequence_id]
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .find(|clip| clip.id == fixture.clip)
        .ok_or("missing clip")?
        .clone())
}

#[test]
fn a_ramp_and_a_freeze_reshape_source_time_with_undo() -> TestResult {
    let mut fixture = fixture()?;
    // Half speed for 2 s, a 1 s freeze, then 3 s of source in the last 1 s.
    let points = vec![
        point(s(0), s(0)),
        point(s(2), s(1)),
        point(s(3), s(1)),
        point(s(4), s(4)),
    ];
    let command = remap(&fixture, fixture.video, fixture.clip, Some(points.clone()));
    let outcome = CommandEngine::execute_transaction(&mut fixture.project, "Remap", vec![command])?;
    assert_eq!(
        outcome.events,
        vec![Event::ClipTimeRemapChanged {
            id: fixture.clip,
            points: 4,
        }]
    );
    assert_eq!(
        fixture.project.clip_time_remap(fixture.clip),
        Some(points.as_slice())
    );
    let clip = the_clip(&fixture)?;
    let at = |time| fixture.project.clip_source_offset(&clip, time);
    assert_eq!(at(s(1)), Some(half(1)));
    assert_eq!(at(half(5)), Some(s(1)), "frozen");
    assert_eq!(at(s(4)), Some(s(4)));
    assert_eq!(at(s(5)), None, "outside the clip");
    outcome.undo.apply(&mut fixture.project)?;
    assert_eq!(fixture.project.clip_time_remap(fixture.clip), None);
    let clip = the_clip(&fixture)?;
    assert_eq!(fixture.project.clip_source_offset(&clip, s(3)), Some(s(3)));
    Ok(())
}

#[test]
fn remaps_that_do_not_fit_are_refused() -> TestResult {
    let mut fixture = fixture()?;
    let (video, clip, audio, sound) = (fixture.video, fixture.clip, fixture.audio, fixture.sound);
    let mut refuse = |track, clip, points: Vec<RetimePoint>, reason: &'static str| {
        let command = remap(&fixture, track, clip, Some(points));
        assert_eq!(
            CommandEngine::execute(&mut fixture.project, command),
            Err(CommandError::InvalidTimeRemap(reason))
        );
    };
    let line = vec![point(s(0), s(0)), point(s(4), s(4))];
    refuse(
        audio,
        sound,
        line.clone(),
        "time remapping applies to video clips",
    );
    refuse(
        video,
        clip,
        vec![point(s(0), s(0)), point(s(3), s(4))],
        "a time remap ends at the clip's last frame",
    );
    refuse(
        video,
        clip,
        vec![
            point(s(0), s(0)),
            point(RationalTime::new(1, 4)?, s(3)),
            point(s(4), s(4)),
        ],
        "a time remap plays between 10% and 1000% speed",
    );
    refuse(
        video,
        clip,
        vec![
            point(s(0), s(0)),
            point(s(2), s(3)),
            point(s(3), s(2)),
            point(s(4), s(4)),
        ],
        "a time remap never plays backwards; use Reverse",
    );
    refuse(
        video,
        clip,
        vec![point(s(0), s(0)); 65],
        "a time remap has 2 to 64 points",
    );
    Ok(())
}

#[test]
fn holds_and_remaps_exclude_each_other() -> TestResult {
    let mut fixture = fixture()?;
    let line = vec![point(s(0), s(0)), point(s(2), s(1)), point(s(4), s(4))];
    let hold = |fixture: &Fixture, time| Command::SetClipHold {
        sequence_id: fixture.sequence_id,
        track_id: fixture.video,
        clip_id: fixture.clip,
        hold: time,
    };
    {
        let command = hold(&fixture, Some(s(1)));
        CommandEngine::execute(&mut fixture.project, command)
    }?;
    let command = remap(&fixture, fixture.video, fixture.clip, Some(line.clone()));
    assert_eq!(
        CommandEngine::execute(&mut fixture.project, command),
        Err(CommandError::InvalidTimeRemap(
            "release the clip's frame hold before remapping it"
        ))
    );
    {
        let command = hold(&fixture, None);
        CommandEngine::execute(&mut fixture.project, command)
    }?;
    let command = remap(&fixture, fixture.video, fixture.clip, Some(line));
    CommandEngine::execute(&mut fixture.project, command)?;
    assert_eq!(
        {
            let command = hold(&fixture, Some(s(1)));
            CommandEngine::execute(&mut fixture.project, command)
        },
        Err(CommandError::InvalidClipHold(
            "remove the clip's time remap before holding a frame"
        ))
    );
    Ok(())
}

#[test]
fn a_length_change_drops_the_remap_until_undo() -> TestResult {
    let mut fixture = fixture()?;
    let line = vec![point(s(0), s(0)), point(s(2), s(1)), point(s(4), s(4))];
    let command = remap(&fixture, fixture.video, fixture.clip, Some(line));
    CommandEngine::execute(&mut fixture.project, command)?;
    let outcome = CommandEngine::execute_transaction(
        &mut fixture.project,
        "Speed",
        vec![Command::SetClipSpeed {
            sequence_id: fixture.sequence_id,
            track_id: fixture.video,
            clip_id: fixture.clip,
            speed: s(2),
        }],
    )?;
    assert_eq!(fixture.project.clip_time_remap(fixture.clip), None);
    outcome.undo.apply(&mut fixture.project)?;
    assert!(fixture.project.clip_time_remap(fixture.clip).is_some());
    Ok(())
}

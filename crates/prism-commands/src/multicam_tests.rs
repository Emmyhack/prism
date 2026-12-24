//! Multicam sources and switching angles (`docs/QUESTIONS.md`, "Multicam
//! (#508)").

use super::{Command, CommandEngine, CommandError, LinkedClipId};
use prism_core::{ClipId, LinkId, MediaAssetId, MulticamId, SequenceId, TrackId};
use prism_project::{ClipAngle, MulticamAngle, MulticamSource, Project, TrackKind};
use prism_timeline::RationalTime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

struct Fixture {
    project: Project,
    sequence_id: SequenceId,
    video: TrackId,
    clip: ClipId,
    sound: ClipId,
    wide: MediaAssetId,
    close: MediaAssetId,
    multicam: MulticamId,
}

/// Two angles: `wide` from the start, `close` starting 2 s later. A 4 s
/// picture clip and its linked sound play `wide` from 5 s.
fn fixture() -> Result<Fixture, Box<dyn std::error::Error>> {
    let mut project = Project::new("Multicam");
    let (wide, close, sequence_id) = (MediaAssetId::new(), MediaAssetId::new(), SequenceId::new());
    let (video, audio, clip, sound) =
        (TrackId::new(), TrackId::new(), ClipId::new(), ClipId::new());
    let multicam = MulticamId::new();
    let mut commands = vec![
        Command::ImportMedia {
            id: wide,
            source_path: "/media/wide.mov".to_owned(),
        },
        Command::ImportMedia {
            id: close,
            source_path: "/media/close.mov".to_owned(),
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
            media_id: wide,
            timeline_start: RationalTime::ZERO,
            source_start: s(5),
            source_duration: s(4),
        });
    }
    commands.push(Command::LinkClips {
        sequence_id,
        link_id: LinkId::new(),
        clip_ids: vec![clip, sound],
    });
    commands.push(Command::CreateMulticamSource {
        source: source(multicam, &[(wide, 0), (close, 2)]),
    });
    CommandEngine::execute_transaction(&mut project, "Fixture", commands)?;
    Ok(Fixture {
        project,
        sequence_id,
        video,
        clip,
        sound,
        wide,
        close,
        multicam,
    })
}

fn source(id: MulticamId, angles: &[(MediaAssetId, i64)]) -> MulticamSource {
    MulticamSource {
        id,
        name: "Interview".to_owned(),
        angles: angles
            .iter()
            .map(|(media_id, delay)| MulticamAngle {
                media_id: *media_id,
                delay: s(*delay),
            })
            .collect(),
        sound_angle: None,
    }
}

impl Fixture {
    fn run(
        &mut self,
        track_id: TrackId,
        clip_id: ClipId,
        angle: usize,
    ) -> Result<Vec<super::Event>, CommandError> {
        let command = self.switch(track_id, clip_id, angle);
        CommandEngine::execute(&mut self.project, command)
    }

    fn switch(&self, track_id: TrackId, clip_id: ClipId, angle: usize) -> Command {
        Command::SetClipAngle {
            sequence_id: self.sequence_id,
            track_id,
            clip_id,
            multicam_id: self.multicam,
            angle,
        }
    }

    /// The file and source start a clip plays.
    fn plays(&self, clip_id: ClipId) -> Option<(MediaAssetId, RationalTime)> {
        self.project.sequences[&self.sequence_id]
            .tracks
            .iter()
            .flat_map(|track| &track.clips)
            .find(|clip| clip.id == clip_id)
            .map(|clip| (clip.media_id, clip.source_start))
    }

    fn angle(&self, angle: usize) -> ClipAngle {
        ClipAngle {
            source: self.multicam,
            angle,
        }
    }
}

#[test]
fn switching_angle_shows_the_same_moment_and_takes_the_sound_along() -> TestResult {
    let mut fixture = fixture()?;
    let command = fixture.switch(fixture.video, fixture.clip, 1);
    let outcome =
        CommandEngine::execute_transaction(&mut fixture.project, "Switch Angle", vec![command])?;
    // 5 s into the wide shot is 3 s into the close-up, which started 2 s
    // later; the linked sound follows the picture.
    assert_eq!(fixture.plays(fixture.clip), Some((fixture.close, s(3))));
    assert_eq!(fixture.plays(fixture.sound), Some((fixture.close, s(3))));
    assert_eq!(
        fixture.project.clip_angle(fixture.clip),
        Some(fixture.angle(1))
    );
    assert_eq!(
        fixture.project.clip_angle(fixture.sound),
        Some(fixture.angle(1))
    );

    outcome.undo.apply(&mut fixture.project)?;
    assert_eq!(
        fixture.plays(fixture.clip),
        Some((fixture.wide, s(5))),
        "one undo step"
    );
    assert_eq!(fixture.plays(fixture.sound), Some((fixture.wide, s(5))));
    assert_eq!(fixture.project.clip_angle(fixture.clip), None);
    assert_eq!(fixture.project.clip_angle(fixture.sound), None);

    // Back to angle 1, as a multicam clip now.
    fixture.run(fixture.video, fixture.clip, 1)?;
    fixture.run(fixture.video, fixture.clip, 0)?;
    assert_eq!(fixture.plays(fixture.clip), Some((fixture.wide, s(5))));
    assert_eq!(fixture.plays(fixture.sound), Some((fixture.wide, s(5))));
    assert_eq!(
        fixture.project.clip_angle(fixture.sound),
        Some(fixture.angle(0))
    );
    Ok(())
}

#[test]
fn sound_can_stay_on_one_angle() -> TestResult {
    let mut fixture = fixture()?;
    CommandEngine::execute(
        &mut fixture.project,
        Command::SetMulticamSound {
            id: fixture.multicam,
            sound_angle: Some(0),
        },
    )?;
    fixture.run(fixture.video, fixture.clip, 1)?;
    assert_eq!(fixture.plays(fixture.clip), Some((fixture.close, s(3))));
    assert_eq!(fixture.plays(fixture.sound), Some((fixture.wide, s(5))));
    assert_eq!(fixture.project.clip_angle(fixture.sound), None);
    let error = CommandEngine::execute(
        &mut fixture.project,
        Command::SetMulticamSound {
            id: fixture.multicam,
            sound_angle: Some(2),
        },
    );
    assert!(matches!(error, Err(CommandError::InvalidMulticam(_))));
    Ok(())
}

#[test]
fn an_angle_that_was_not_recording_is_refused() -> TestResult {
    let mut fixture = fixture()?;
    CommandEngine::execute(
        &mut fixture.project,
        Command::SetClipSource {
            sequence_id: fixture.sequence_id,
            track_id: fixture.video,
            clip_id: fixture.clip,
            media_id: fixture.wide,
            source_start: s(1),
        },
    )?;
    let revision = fixture.project.revision();
    let error = fixture.run(fixture.video, fixture.clip, 1);
    assert_eq!(
        error.err(),
        Some(CommandError::InvalidMulticam(
            "Angle 2 was not recording at this clip's start".to_owned()
        ))
    );
    assert_eq!(fixture.project.revision(), revision, "nothing changed");
    assert_eq!(fixture.plays(fixture.clip), Some((fixture.wide, s(1))));
    let error = fixture.run(fixture.video, fixture.clip, 2);
    assert_eq!(
        error.err(),
        Some(CommandError::InvalidMulticam(
            "Interview has 2 angles, not 3".to_owned()
        ))
    );
    Ok(())
}

#[test]
fn a_split_keeps_the_angle_and_each_half_switches_alone() -> TestResult {
    let mut fixture = fixture()?;
    fixture.run(fixture.video, fixture.clip, 0)?;
    let (right, right_sound) = (ClipId::new(), ClipId::new());
    CommandEngine::execute(
        &mut fixture.project,
        Command::SplitClip {
            sequence_id: fixture.sequence_id,
            track_id: fixture.video,
            clip_id: fixture.clip,
            right_clip_id: right,
            timeline_position: s(2),
            linked_ids: vec![LinkedClipId {
                clip_id: fixture.sound,
                new_clip_id: right_sound,
            }],
            new_link_id: Some(LinkId::new()),
        },
    )?;
    assert_eq!(fixture.project.clip_angle(right), Some(fixture.angle(0)));
    assert_eq!(
        fixture.project.clip_angle(right_sound),
        Some(fixture.angle(0))
    );
    fixture.run(fixture.video, right, 1)?;
    // The right half starts 7 s into the wide shot: 5 s into the close-up.
    assert_eq!(fixture.plays(right), Some((fixture.close, s(5))));
    assert_eq!(fixture.plays(right_sound), Some((fixture.close, s(5))));
    assert_eq!(fixture.plays(fixture.clip), Some((fixture.wide, s(5))));
    assert_eq!(fixture.plays(fixture.sound), Some((fixture.wide, s(5))));
    Ok(())
}

#[test]
fn a_held_frame_moves_with_the_angle() -> TestResult {
    let mut fixture = fixture()?;
    CommandEngine::execute(
        &mut fixture.project,
        Command::SetClipHold {
            sequence_id: fixture.sequence_id,
            track_id: fixture.video,
            clip_id: fixture.clip,
            hold: Some(s(6)),
        },
    )?;
    fixture.run(fixture.video, fixture.clip, 1)?;
    assert_eq!(fixture.project.clip_hold(fixture.clip), Some(s(4)));
    Ok(())
}

#[test]
fn giving_a_multicam_clip_another_file_keeps_it_valid() -> TestResult {
    let mut fixture = fixture()?;
    fixture.run(fixture.video, fixture.clip, 0)?;
    let source = |media_id| Command::SetClipSource {
        sequence_id: fixture.sequence_id,
        track_id: fixture.video,
        clip_id: fixture.clip,
        media_id,
        source_start: s(3),
    };
    CommandEngine::execute(&mut fixture.project, source(fixture.close))?;
    assert_eq!(
        fixture.project.clip_angle(fixture.clip),
        Some(fixture.angle(1))
    );
    let other = MediaAssetId::new();
    CommandEngine::execute(
        &mut fixture.project,
        Command::ImportMedia {
            id: other,
            source_path: "/media/other.mov".to_owned(),
        },
    )?;
    CommandEngine::execute(&mut fixture.project, source(other))?;
    assert_eq!(
        fixture.project.clip_angle(fixture.clip),
        None,
        "an ordinary clip"
    );
    Ok(())
}

#[test]
fn a_source_in_use_is_not_removed() -> TestResult {
    let mut fixture = fixture()?;
    fixture.run(fixture.video, fixture.clip, 0)?;
    let remove = |id| Command::RemoveMulticamSource { id };
    assert!(matches!(
        CommandEngine::execute(&mut fixture.project, remove(fixture.multicam)),
        Err(CommandError::InvalidMulticam(_))
    ));
    // Deleting the picture deletes its linked sound too.
    CommandEngine::execute(
        &mut fixture.project,
        Command::DeleteClip {
            sequence_id: fixture.sequence_id,
            track_id: fixture.video,
            clip_id: fixture.clip,
        },
    )?;
    assert!(
        fixture.project.clip_angles().is_empty(),
        "deleted clips forget their angle"
    );
    CommandEngine::execute(&mut fixture.project, remove(fixture.multicam))?;
    assert!(fixture.project.multicam_source(fixture.multicam).is_none());
    Ok(())
}

#[test]
fn malformed_sources_are_refused() -> TestResult {
    let mut fixture = fixture()?;
    let nest = MediaAssetId::new();
    CommandEngine::execute(
        &mut fixture.project,
        Command::AddAdjustmentLayer { id: nest },
    )?;
    let (wide, close) = (fixture.wide, fixture.close);
    for (angles, why) in [
        (vec![(wide, 0)], "A multicam source needs 2 to 9 angles"),
        (
            vec![(wide, 0), (wide, 1)],
            "Angle 2 repeats an earlier angle's file",
        ),
        (
            vec![(wide, 0), (nest, 0)],
            "Angle 2 must be a media file, not a sequence or adjustment layer",
        ),
        (
            vec![(wide, 0), (close, -1)],
            "A multicam source needs a name, delays of zero or more and a sound angle among its angles",
        ),
    ] {
        let error = CommandEngine::execute(
            &mut fixture.project,
            Command::CreateMulticamSource {
                source: source(MulticamId::new(), &angles),
            },
        );
        assert_eq!(
            error.err(),
            Some(CommandError::InvalidMulticam(why.to_owned()))
        );
    }
    let error = CommandEngine::execute(
        &mut fixture.project,
        Command::CreateMulticamSource {
            source: source(MulticamId::new(), &[(wide, 0), (MediaAssetId::new(), 0)]),
        },
    );
    assert_eq!(error.err(), Some(CommandError::MediaNotFound));
    // A clip of a file the source does not hold cannot join it.
    let other = MediaAssetId::new();
    CommandEngine::execute(
        &mut fixture.project,
        Command::ImportMedia {
            id: other,
            source_path: "/media/other.mov".to_owned(),
        },
    )?;
    CommandEngine::execute(
        &mut fixture.project,
        Command::SetClipSource {
            sequence_id: fixture.sequence_id,
            track_id: fixture.video,
            clip_id: fixture.clip,
            media_id: other,
            source_start: s(5),
        },
    )?;
    assert!(matches!(
        fixture.run(fixture.video, fixture.clip, 1),
        Err(CommandError::InvalidMulticam(_))
    ));
    Ok(())
}

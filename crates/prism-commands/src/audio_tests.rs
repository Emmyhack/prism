//! Audio mix control commands under the approved Task 8 contract.

use super::{
    AudioCommand, AudioEvent, ClipRef, Command, CommandEngine, CommandError, Event, LinkedClipId,
    PasteMode, copy_clips,
};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::{ClipFades, Project, TrackAudio, TrackKind};
use prism_timeline::RationalTime;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Video track `v` with clip A 0-4 s; audio track `a` with clip X 0-4 s;
/// audio track `b` (empty).
struct Fixture {
    project: Project,
    sequence_id: SequenceId,
    video: TrackId,
    audio: TrackId,
    spare: TrackId,
    a: ClipId,
    x: ClipId,
}

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

fn half() -> TestResult<RationalTime> {
    Ok(RationalTime::new(1, 2)?)
}

fn fixture() -> TestResult<Fixture> {
    let mut project = Project::new("Audio");
    let media_id = MediaAssetId::new();
    let sequence_id = SequenceId::new();
    let (video, audio, spare) = (TrackId::new(), TrackId::new(), TrackId::new());
    let (a, x) = (ClipId::new(), ClipId::new());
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
    for (id, kind) in [
        (video, TrackKind::Video),
        (audio, TrackKind::Audio),
        (spare, TrackKind::Audio),
    ] {
        commands.push(Command::CreateTrack {
            sequence_id,
            id,
            kind,
        });
    }
    for (track_id, id) in [(video, a), (audio, x)] {
        commands.push(Command::InsertClip {
            sequence_id,
            track_id,
            id,
            media_id,
            timeline_start: RationalTime::ZERO,
            source_start: RationalTime::ZERO,
            source_duration: s(4),
        });
    }
    CommandEngine::execute_transaction(&mut project, "Fixture", commands)?;
    Ok(Fixture {
        project,
        sequence_id,
        video,
        audio,
        spare,
        a,
        x,
    })
}

fn run(project: &mut Project, command: AudioCommand) -> Result<Event, CommandError> {
    CommandEngine::execute_transaction(project, "Audio", vec![Command::Audio(command)])
        .map(|outcome| outcome.events[0].clone())
}

/// Fixture with X faded in by 0.5 s and out by 1 s.
fn faded() -> TestResult<Fixture> {
    let mut fixture = fixture()?;
    run(
        &mut fixture.project,
        AudioCommand::SetClipFades {
            sequence_id: fixture.sequence_id,
            track_id: fixture.audio,
            clip_id: fixture.x,
            fade_in: half()?,
            fade_out: s(1),
        },
    )?;
    Ok(fixture)
}

fn fades(fade_in: RationalTime, fade_out: RationalTime) -> ClipFades {
    ClipFades { fade_in, fade_out }
}

#[test]
#[allow(clippy::too_many_lines)]
fn track_and_master_controls_validate_store_and_undo() -> TestResult {
    let mut f = fixture()?;
    let (sequence_id, track_id) = (f.sequence_id, f.audio);
    let event = run(
        &mut f.project,
        AudioCommand::SetTrackGain {
            sequence_id,
            track_id,
            gain: 0.5,
        },
    )?;
    assert_eq!(
        event,
        Event::AudioChanged(AudioEvent::TrackAudioChanged { track_id })
    );
    let outcome = CommandEngine::execute_transaction(
        &mut f.project,
        "Pan and solo",
        vec![
            Command::Audio(AudioCommand::SetTrackPan {
                sequence_id,
                track_id,
                pan: -0.25,
            }),
            Command::Audio(AudioCommand::SetTrackSolo {
                sequence_id,
                track_id,
                solo: true,
            }),
            Command::Audio(AudioCommand::SetMasterGain {
                sequence_id,
                gain: 2.0,
            }),
        ],
    )?;
    assert_eq!(
        f.project.track_audio(track_id),
        TrackAudio {
            gain: 0.5,
            pan: -0.25,
            solo: true,
            ..TrackAudio::default()
        }
    );
    assert!((f.project.master_gain(sequence_id) - 2.0).abs() < f32::EPSILON);
    outcome.undo.apply(&mut f.project)?;
    assert_eq!(
        f.project.track_audio(track_id),
        TrackAudio {
            gain: 0.5,
            ..TrackAudio::default()
        }
    );
    assert!((f.project.master_gain(sequence_id) - 1.0).abs() < f32::EPSILON);

    // Returning to neutral stores nothing.
    run(
        &mut f.project,
        AudioCommand::SetTrackGain {
            sequence_id,
            track_id,
            gain: 1.0,
        },
    )?;
    assert!(f.project.audio().tracks.is_empty());

    for gain in [4.5, f32::NAN, -0.1] {
        let error = run(
            &mut f.project,
            AudioCommand::SetTrackGain {
                sequence_id,
                track_id,
                gain,
            },
        );
        assert!(
            matches!(error, Err(CommandError::InvalidAudio(_))),
            "{gain}"
        );
    }
    assert!(matches!(
        run(
            &mut f.project,
            AudioCommand::SetTrackPan {
                sequence_id,
                track_id,
                pan: 1.5
            }
        ),
        Err(CommandError::InvalidAudio(_))
    ));
    assert!(matches!(
        run(
            &mut f.project,
            AudioCommand::SetTrackSolo {
                sequence_id,
                track_id: f.video,
                solo: true
            }
        ),
        Err(CommandError::InvalidAudio(_))
    ));
    assert_eq!(
        run(
            &mut f.project,
            AudioCommand::SetMasterGain {
                sequence_id: SequenceId::new(),
                gain: 1.0
            }
        ),
        Err(CommandError::SequenceNotFound)
    );
    Ok(())
}

#[test]
fn track_controls_stay_editable_on_locked_tracks_but_fades_do_not() -> TestResult {
    let mut f = fixture()?;
    let (sequence_id, track_id) = (f.sequence_id, f.audio);
    CommandEngine::execute(
        &mut f.project,
        Command::SetTrackLocked {
            sequence_id,
            track_id,
            locked: true,
        },
    )?;
    run(
        &mut f.project,
        AudioCommand::SetTrackGain {
            sequence_id,
            track_id,
            gain: 2.0,
        },
    )?;
    assert_eq!(
        run(
            &mut f.project,
            AudioCommand::SetClipFades {
                sequence_id,
                track_id,
                clip_id: f.x,
                fade_in: s(1),
                fade_out: RationalTime::ZERO,
            }
        ),
        Err(CommandError::TrackLocked)
    );
    Ok(())
}

#[test]
fn fades_must_fit_an_audio_clip() -> TestResult {
    let mut f = faded()?;
    assert_eq!(f.project.clip_fades(f.x), fades(half()?, s(1)));
    let (sequence_id, audio, x) = (f.sequence_id, f.audio, f.x);
    for (fade_in, fade_out) in [(s(3), s(2)), (s(-1), s(1))] {
        assert!(matches!(
            run(
                &mut f.project,
                AudioCommand::SetClipFades {
                    sequence_id,
                    track_id: audio,
                    clip_id: x,
                    fade_in,
                    fade_out,
                }
            ),
            Err(CommandError::InvalidAudio(_))
        ));
    }
    assert!(matches!(
        run(
            &mut f.project,
            AudioCommand::SetClipFades {
                sequence_id,
                track_id: f.video,
                clip_id: f.a,
                fade_in: s(1),
                fade_out: s(1),
            }
        ),
        Err(CommandError::InvalidAudio(_))
    ));
    // Fades exactly filling the clip are accepted.
    run(
        &mut f.project,
        AudioCommand::SetClipFades {
            sequence_id,
            track_id: audio,
            clip_id: x,
            fade_in: s(1),
            fade_out: s(3),
        },
    )?;
    Ok(())
}

#[test]
fn split_and_lift_keep_each_fade_with_its_edge() -> TestResult {
    let mut f = faded()?;
    let right = ClipId::new();
    CommandEngine::execute(
        &mut f.project,
        Command::SplitClip {
            sequence_id: f.sequence_id,
            track_id: f.audio,
            clip_id: f.x,
            right_clip_id: right,
            timeline_position: s(2),
            linked_ids: Vec::new(),
            new_link_id: None,
        },
    )?;
    assert_eq!(
        f.project.clip_fades(f.x),
        fades(half()?, RationalTime::ZERO)
    );
    assert_eq!(f.project.clip_fades(right), fades(RationalTime::ZERO, s(1)));

    // Lifting the middle of a faded clip leaves a head and a tail.
    let mut f = faded()?;
    let tail = ClipId::new();
    CommandEngine::execute(
        &mut f.project,
        Command::LiftRange {
            sequence_id: f.sequence_id,
            track_ids: vec![f.audio],
            start: s(1),
            end: s(2),
            split_ids: vec![LinkedClipId {
                clip_id: f.x,
                new_clip_id: tail,
            }],
        },
    )?;
    assert_eq!(
        f.project.clip_fades(f.x),
        fades(half()?, RationalTime::ZERO)
    );
    assert_eq!(f.project.clip_fades(tail), fades(RationalTime::ZERO, s(1)));

    // Lifting the clip's end drops its fade-out with that edge.
    let mut f = faded()?;
    CommandEngine::execute(
        &mut f.project,
        Command::LiftRange {
            sequence_id: f.sequence_id,
            track_ids: vec![f.audio],
            start: s(3),
            end: s(4),
            split_ids: Vec::new(),
        },
    )?;
    assert_eq!(
        f.project.clip_fades(f.x),
        fades(half()?, RationalTime::ZERO)
    );
    Ok(())
}

#[test]
fn duplicate_and_paste_copy_fades_and_delete_drops_them() -> TestResult {
    let mut f = faded()?;
    let copy = ClipId::new();
    CommandEngine::execute(
        &mut f.project,
        Command::DuplicateClip {
            sequence_id: f.sequence_id,
            track_id: f.audio,
            clip_id: f.x,
            new_clip_id: copy,
            timeline_start: s(10),
            linked_ids: Vec::new(),
            new_link_id: None,
        },
    )?;
    assert_eq!(f.project.clip_fades(copy), fades(half()?, s(1)));

    let payload = copy_clips(
        &f.project,
        f.sequence_id,
        &[ClipRef {
            track_id: f.audio,
            clip_id: f.x,
        }],
    )?;
    assert_eq!(payload.clips[0].fades, fades(half()?, s(1)));
    let pasted = ClipId::new();
    CommandEngine::execute(
        &mut f.project,
        Command::PasteClips {
            sequence_id: f.sequence_id,
            payload: payload.clone(),
            time: s(20),
            base_track_id: f.spare,
            mode: PasteMode::Overwrite,
            clip_ids: vec![LinkedClipId {
                clip_id: f.x,
                new_clip_id: pasted,
            }],
            link_ids: Vec::new(),
            split_ids: Vec::new(),
            split_link_ids: Vec::new(),
        },
    )?;
    assert_eq!(f.project.clip_fades(pasted), fades(half()?, s(1)));

    for clip_id in [f.x, copy] {
        CommandEngine::execute(
            &mut f.project,
            Command::DeleteClip {
                sequence_id: f.sequence_id,
                track_id: f.audio,
                clip_id,
            },
        )?;
    }
    assert_eq!(
        f.project
            .audio()
            .clip_fades
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        vec![pasted],
        "deleted clips leave no fades behind"
    );

    // A payload carrying fades for a video clip is rejected.
    let mut video_payload = payload;
    video_payload.clips[0].track_kind = TrackKind::Video;
    let result = CommandEngine::execute(
        &mut f.project,
        Command::PasteClips {
            sequence_id: f.sequence_id,
            payload: video_payload,
            time: s(30),
            base_track_id: f.video,
            mode: PasteMode::Overwrite,
            clip_ids: vec![LinkedClipId {
                clip_id: f.x,
                new_clip_id: ClipId::new(),
            }],
            link_ids: Vec::new(),
            split_ids: Vec::new(),
            split_link_ids: Vec::new(),
        },
    );
    assert_eq!(result.err(), Some(CommandError::InvalidClipboard));
    Ok(())
}

#[test]
fn ducking_is_set_on_audio_tracks_and_a_voice_track_cannot_duck() -> TestResult {
    let mut f = fixture()?;
    let (sequence_id, music, voice) = (f.sequence_id, f.audio, f.spare);
    let ducking = prism_project::Ducking::default();
    let set = |track_id, voice, ducking| AudioCommand::SetTrackDucking {
        sequence_id,
        track_id,
        voice,
        ducking,
    };
    run(&mut f.project, set(voice, true, None))?;
    run(&mut f.project, set(music, false, Some(ducking)))?;
    assert!(f.project.track_audio(voice).voice);
    assert_eq!(f.project.track_audio(music).ducking, Some(ducking));
    let refused = [
        set(voice, true, Some(ducking)),
        set(
            music,
            false,
            Some(prism_project::Ducking {
                depth_db: 0.0,
                ..ducking
            }),
        ),
        set(
            music,
            false,
            Some(prism_project::Ducking {
                fade_ms: f32::NAN,
                ..ducking
            }),
        ),
    ];
    for command in refused {
        assert!(matches!(
            run(&mut f.project, command),
            Err(CommandError::InvalidAudio(_))
        ));
    }
    assert!(matches!(
        run(&mut f.project, set(f.video, true, None)),
        Err(CommandError::InvalidAudio(_))
    ));
    run(&mut f.project, set(music, false, None))?;
    run(&mut f.project, set(voice, false, None))?;
    assert!(
        f.project.audio().tracks.is_empty(),
        "neutral stores nothing"
    );
    Ok(())
}

/// Two adjacent 2 s clips of one 10 s source on a new track of `kind`.
fn adjacent_pair(kind: TrackKind) -> TestResult<(Project, SequenceId, ClipId, ClipId)> {
    let mut project = Project::new("Crossfades");
    let (media_id, sequence_id, track_id) =
        (MediaAssetId::new(), SequenceId::new(), TrackId::new());
    let (outgoing, incoming) = (ClipId::new(), ClipId::new());
    let s = RationalTime::from_integer;
    let insert = |id, start: i64| Command::InsertClip {
        sequence_id,
        track_id,
        id,
        media_id,
        timeline_start: s(start),
        source_start: s(start + 1),
        source_duration: s(2),
    };
    CommandEngine::execute_transaction(
        &mut project,
        "Build",
        vec![
            Command::ImportMedia {
                id: media_id,
                source_path: "voice.wav".to_owned(),
            },
            Command::CreateSequence {
                id: sequence_id,
                name: "Main".to_owned(),
            },
            Command::CreateTrack {
                sequence_id,
                id: track_id,
                kind,
            },
            insert(outgoing, 0),
            insert(incoming, 2),
        ],
    )?;
    Ok((project, sequence_id, outgoing, incoming))
}

fn transition(
    sequence_id: SequenceId,
    (outgoing_clip, incoming_clip): (ClipId, ClipId),
    kind: prism_project::TransitionKind,
) -> Command {
    Command::AddTransition {
        sequence_id,
        id: prism_core::TransitionId::new(),
        outgoing_clip,
        incoming_clip,
        duration: RationalTime::from_integer(1),
        alignment: prism_project::TransitionAlignment::Centered,
        kind,
    }
}

#[test]
fn audio_crossfades_join_audio_clips_only() -> TestResult {
    use prism_project::TransitionKind;
    let (mut audio, sequence_id, a, b) = adjacent_pair(TrackKind::Audio)?;
    assert_eq!(
        CommandEngine::execute(
            &mut audio,
            transition(sequence_id, (a, b), TransitionKind::Dissolve)
        ),
        Err(CommandError::ClipNotFound),
        "a video dissolve does not join audio clips"
    );
    for kind in TransitionKind::AUDIO {
        let mut project = audio.clone();
        CommandEngine::execute(&mut project, transition(sequence_id, (a, b), kind))?;
        assert_eq!(project.sequences[&sequence_id].transitions[0].kind, kind);
    }
    let (mut video, sequence_id, a, b) = adjacent_pair(TrackKind::Video)?;
    assert_eq!(
        CommandEngine::execute(
            &mut video,
            transition(sequence_id, (a, b), TransitionKind::ConstantPower)
        ),
        Err(CommandError::ClipNotFound),
        "an audio crossfade does not join video clips"
    );
    Ok(())
}

#[test]
fn track_inserts_are_checked_kept_on_locked_tracks_and_go_with_the_track() -> TestResult {
    use prism_project::{AudioEffect, AudioEffectKind};
    let mut f = fixture()?;
    let (sequence_id, track_id) = (f.sequence_id, f.audio);
    let reverb = AudioEffect::new(AudioEffectKind::Reverb {
        size: 0.4,
        damping: 0.5,
        mix: 25.0,
    });
    let set = |project: &mut Project, track_id, effects| {
        CommandEngine::execute(
            project,
            Command::SetTrackAudioEffects {
                sequence_id,
                track_id,
                effects,
            },
        )
    };
    // Video tracks, more than five and out-of-range settings are refused.
    assert!(set(&mut f.project, f.video, vec![reverb]).is_err());
    assert!(set(&mut f.project, track_id, vec![reverb; 6]).is_err());
    let loud = AudioEffect::new(AudioEffectKind::Reverb {
        size: 0.4,
        damping: 0.5,
        mix: 150.0,
    });
    assert!(set(&mut f.project, track_id, vec![loud]).is_err());
    assert!(f.project.track_audio_effects(track_id).is_empty());
    // A mix setting: a locked track takes it.
    CommandEngine::execute(
        &mut f.project,
        Command::SetTrackLocked {
            sequence_id,
            track_id,
            locked: true,
        },
    )?;
    assert_eq!(
        set(&mut f.project, track_id, vec![reverb; 5])?,
        [Event::AudioChanged(AudioEvent::TrackAudioChanged {
            track_id
        })]
    );
    assert_eq!(f.project.track_audio_effects(track_id).len(), 5);
    // A copied sequence's track has its own copy.
    let copy = SequenceId::new();
    CommandEngine::execute(
        &mut f.project,
        Command::DuplicateSequence {
            sequence_id,
            id: copy,
            name: "Copy".to_owned(),
        },
    )?;
    let copied = f
        .project
        .sequences
        .get(&copy)
        .and_then(|sequence| {
            sequence
                .tracks
                .iter()
                .find(|track| track.kind == TrackKind::Audio)
        })
        .map(|track| track.id)
        .ok_or("no copied audio track")?;
    assert_eq!(f.project.track_audio_effects(copied).len(), 5);
    // An empty list removes them; deleting a track drops them.
    set(&mut f.project, track_id, Vec::new())?;
    assert!(!f.project.audio().track_effects.contains_key(&track_id));
    set(&mut f.project, f.spare, vec![reverb])?;
    CommandEngine::execute(
        &mut f.project,
        Command::DeleteTrack {
            sequence_id,
            track_id: f.spare,
        },
    )?;
    assert!(!f.project.audio().track_effects.contains_key(&f.spare));
    f.project.validate()?;
    Ok(())
}

#[test]
fn written_automation_replaces_only_its_range_and_is_checked() -> TestResult {
    use prism_effects::KeyframeInterpolation::{EaseIn, Hold, Linear};
    use prism_project::TrackGainKeyframe;
    let mut f = fixture()?;
    let (sequence_id, track_id) = (f.sequence_id, f.audio);
    let point = |time, value, interpolation| TrackGainKeyframe {
        time,
        value,
        interpolation,
    };
    let write = |project: &mut Project, track_id, (start, end), points| {
        CommandEngine::execute(
            project,
            Command::WriteTrackGainAutomation {
                sequence_id,
                track_id,
                start,
                end,
                points,
            },
        )
    };
    for time in [s(0), s(1), s(2), s(3)] {
        CommandEngine::execute(
            &mut f.project,
            Command::Audio(AudioCommand::SetTrackGainKeyframe {
                sequence_id,
                track_id,
                time,
                gain: 1.0,
                interpolation: Linear,
            }),
        )?;
    }
    let before = f.project.track_gain_keyframes(track_id).to_vec();
    // Video tracks, points outside the range or out of order, bad gains,
    // eased curves and ranges past the sequence end are refused.
    let refused = [
        write(&mut f.project, f.video, (s(1), s(2)), Vec::new()),
        write(
            &mut f.project,
            track_id,
            (s(1), s(2)),
            vec![point(s(3), 0.5, Linear)],
        ),
        write(
            &mut f.project,
            track_id,
            (s(1), s(2)),
            vec![point(s(2), 0.5, Linear), point(s(1), 0.5, Linear)],
        ),
        write(
            &mut f.project,
            track_id,
            (s(1), s(2)),
            vec![point(s(1), 9.0, Linear)],
        ),
        write(
            &mut f.project,
            track_id,
            (s(1), s(2)),
            vec![point(s(1), 0.5, EaseIn)],
        ),
        write(&mut f.project, track_id, (s(2), s(1)), Vec::new()),
        write(&mut f.project, track_id, (s(1), s(9)), Vec::new()),
    ];
    assert!(refused.iter().all(Result::is_err));
    assert_eq!(f.project.track_gain_keyframes(track_id), before);
    // A mix setting: a locked track takes it, keeping points outside the pass.
    CommandEngine::execute(
        &mut f.project,
        Command::SetTrackLocked {
            sequence_id,
            track_id,
            locked: true,
        },
    )?;
    let pass = vec![
        point(s(1), 0.5, Hold),
        point(half()?.checked_add(s(1))?, 0.25, Linear),
        point(s(2), 0.75, Linear),
    ];
    assert_eq!(
        write(&mut f.project, track_id, (s(1), s(2)), pass.clone())?,
        [Event::AudioChanged(AudioEvent::TrackAutomationChanged {
            track_id
        })]
    );
    let mut expected = vec![point(s(0), 1.0, Linear)];
    expected.extend(pass);
    expected.push(point(s(3), 1.0, Linear));
    assert_eq!(f.project.track_gain_keyframes(track_id), expected);
    // An empty pass over everything clears the track's automation.
    write(&mut f.project, track_id, (s(0), s(4)), Vec::new())?;
    assert!(
        !f.project
            .audio()
            .track_gain_keyframes
            .contains_key(&track_id)
    );
    f.project.validate()?;
    Ok(())
}

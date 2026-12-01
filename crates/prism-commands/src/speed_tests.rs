//! Clip speed through every edit: the timeline length is `source / speed`,
//! and timeline deltas move the source by `delta * speed`.

use super::{AudioCommand, ClipEdge, Command, CommandEngine, CommandError, copy_clips};
use super::{ClipRef, EditPlacement, LinkedClipId, PasteMode, SplitLinkId};
use prism_core::{ClipId, LinkId, MediaAssetId, SequenceId, TrackId};
use prism_project::{AnimatedProperty, Clip, ClipFades, KeyframeInterpolation, Project, TrackKind};
use prism_timeline::RationalTime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

fn r(value: i64, scale: u32) -> RationalTime {
    RationalTime::new(value, scale).unwrap_or(RationalTime::ZERO)
}

struct Fixture {
    project: Project,
    sequence: SequenceId,
    video: TrackId,
    audio: TrackId,
    media: MediaAssetId,
    /// X on video 0-4 s (source 0-4), linked to Y on audio; Z on video at 10 s.
    x: ClipId,
    y: ClipId,
    z: ClipId,
}

fn fixture() -> Result<Fixture, Box<dyn std::error::Error>> {
    let mut project = Project::new("Speed");
    let (media, sequence, video, audio) = (
        MediaAssetId::new(),
        SequenceId::new(),
        TrackId::new(),
        TrackId::new(),
    );
    let (x, y, z) = (ClipId::new(), ClipId::new(), ClipId::new());
    let mut commands = vec![
        Command::ImportMedia {
            id: media,
            source_path: "/media/take.mov".to_owned(),
        },
        Command::CreateSequence {
            id: sequence,
            name: "Main".to_owned(),
        },
        Command::CreateTrack {
            sequence_id: sequence,
            id: video,
            kind: TrackKind::Video,
        },
        Command::CreateTrack {
            sequence_id: sequence,
            id: audio,
            kind: TrackKind::Audio,
        },
    ];
    for (id, track, start) in [(x, video, 0), (y, audio, 0), (z, video, 10)] {
        commands.push(Command::InsertClip {
            sequence_id: sequence,
            track_id: track,
            id,
            media_id: media,
            timeline_start: s(start),
            source_start: RationalTime::ZERO,
            source_duration: s(4),
        });
    }
    commands.push(Command::LinkClips {
        sequence_id: sequence,
        link_id: LinkId::new(),
        clip_ids: vec![x, y],
    });
    CommandEngine::execute_transaction(&mut project, "Build", commands)?;
    Ok(Fixture {
        project,
        sequence,
        video,
        audio,
        media,
        x,
        y,
        z,
    })
}

fn clip(project: &Project, id: ClipId) -> Result<Clip, Box<dyn std::error::Error>> {
    project
        .sequences
        .values()
        .flat_map(|sequence| &sequence.tracks)
        .flat_map(|track| &track.clips)
        .find(|clip| clip.id == id)
        .cloned()
        .ok_or_else(|| "missing clip".into())
}

fn run(project: &mut Project, command: Command) -> Result<(), CommandError> {
    CommandEngine::execute_transaction(project, "Edit", vec![command]).map(|_| ())
}

fn set_speed(
    f: &mut Fixture,
    id: ClipId,
    track: TrackId,
    speed: RationalTime,
) -> Result<(), CommandError> {
    let sequence_id = f.sequence;
    run(
        &mut f.project,
        Command::SetClipSpeed {
            sequence_id,
            track_id: track,
            clip_id: id,
            speed,
        },
    )
}

#[test]
fn half_speed_doubles_the_length_and_scales_keyframes_and_fades_with_the_link() -> TestResult {
    let mut f = fixture()?;
    let key = |time| Command::SetClipKeyframe {
        sequence_id: f.sequence,
        track_id: f.video,
        clip_id: f.x,
        property: AnimatedProperty::Opacity,
        time,
        value: 0.5,
        interpolation: KeyframeInterpolation::Linear,
    };
    run(&mut f.project, key(s(1)))?;
    run(
        &mut f.project,
        Command::Audio(AudioCommand::SetClipFades {
            sequence_id: f.sequence,
            track_id: f.audio,
            clip_id: f.y,
            fade_in: s(1),
            fade_out: r(1, 2),
        }),
    )?;
    let (id, track) = (f.x, f.video);
    set_speed(&mut f, id, track, r(1, 2))?;
    let x = clip(&f.project, f.x)?;
    assert_eq!(x.speed, r(1, 2));
    assert_eq!(x.source_duration, s(4), "the source range is kept");
    assert_eq!(x.timeline_duration()?, s(8));
    assert_eq!(
        clip(&f.project, f.y)?.speed,
        r(1, 2),
        "the linked audio follows"
    );
    assert_eq!(
        f.project.clip_keyframes(f.x)[0].time,
        s(2),
        "keyframe stays on its frame"
    );
    assert_eq!(
        f.project.clip_fades(f.y),
        ClipFades {
            fade_in: s(2),
            fade_out: s(1)
        }
    );
    assert_eq!(f.project.sequences[&f.sequence].duration()?, s(14));
    Ok(())
}

#[test]
fn speeds_outside_range_and_overlaps_are_refused() -> TestResult {
    let mut f = fixture()?;
    for bad in [RationalTime::ZERO, s(11), r(1, 20), s(-1)] {
        let (id, track) = (f.x, f.video);
        assert_eq!(
            set_speed(&mut f, id, track, bad),
            Err(CommandError::InvalidClipSpeed)
        );
    }
    // A third of the speed makes X 12 s long, running into Z at 10 s.
    let (id, track) = (f.x, f.video);
    assert_eq!(
        set_speed(&mut f, id, track, r(1, 3)),
        Err(CommandError::ClipOverlap)
    );
    assert!(Clip::is_valid_speed(r(1, 10)) && Clip::is_valid_speed(s(10)));
    Ok(())
}

#[test]
fn split_trim_roll_and_ripple_move_the_source_by_delta_times_speed() -> TestResult {
    let mut f = fixture()?;
    let (id, track) = (f.x, f.video);
    set_speed(&mut f, id, track, s(2))?; // X: 0-2 s on the timeline, source 0-4.
    let right = ClipId::new();
    let audio_right = ClipId::new();
    run(
        &mut f.project,
        Command::SplitClip {
            sequence_id: f.sequence,
            track_id: f.video,
            clip_id: f.x,
            right_clip_id: right,
            timeline_position: s(1),
            linked_ids: vec![LinkedClipId {
                clip_id: f.y,
                new_clip_id: audio_right,
            }],
            new_link_id: Some(LinkId::new()),
        },
    )?;
    let (left, after) = (clip(&f.project, f.x)?, clip(&f.project, right)?);
    assert_eq!(
        (left.source_duration, left.timeline_duration()?),
        (s(2), s(1))
    );
    assert_eq!(
        (after.source_start, after.source_duration, after.speed),
        (s(2), s(2), s(2))
    );
    assert_eq!(after.timeline_start, s(1));
    // Ripple trim the right piece's end 1/2 s later on the timeline: its
    // source grows by 1 s and Z, after it, moves 1/2 s later.
    run(
        &mut f.project,
        Command::RippleTrim {
            sequence_id: f.sequence,
            track_id: f.video,
            clip_id: right,
            edge: ClipEdge::End,
            delta: r(1, 2),
        },
    )?;
    let after = clip(&f.project, right)?;
    assert_eq!(after.source_duration, s(3));
    assert_eq!(after.timeline_end()?, r(5, 2));
    assert_eq!(clip(&f.project, f.z)?.timeline_start, r(21, 2));
    // Roll the cut between the 2x pieces 1/4 s later: 1/2 s of source moves.
    run(
        &mut f.project,
        Command::RollEdit {
            sequence_id: f.sequence,
            track_id: f.video,
            left_clip_id: f.x,
            right_clip_id: right,
            delta: r(1, 4),
        },
    )?;
    assert_eq!(clip(&f.project, f.x)?.source_duration, r(5, 2));
    assert_eq!(clip(&f.project, right)?.source_start, r(5, 2));
    assert_eq!(clip(&f.project, right)?.timeline_start, r(5, 4));
    Ok(())
}

#[test]
fn overwrite_duplicate_and_paste_keep_speed_and_exact_source_ranges() -> TestResult {
    let mut f = fixture()?;
    let link_id = f
        .project
        .link_of_clip(f.x)
        .map(|link| link.id)
        .ok_or("no link")?;
    let sequence_id = f.sequence;
    run(
        &mut f.project,
        Command::UnlinkClips {
            sequence_id,
            link_id,
        },
    )?;
    let (id, track) = (f.x, f.video);
    set_speed(&mut f, id, track, r(1, 2))?; // X: 0-8 s, source 0-4.
    // Overwrite 2-4 s on the video track with a new 2 s clip.
    let tail = ClipId::new();
    let placed = ClipId::new();
    let split_ids = vec![LinkedClipId {
        clip_id: f.x,
        new_clip_id: tail,
    }];
    run(
        &mut f.project,
        Command::OverwriteEdit {
            sequence_id: f.sequence,
            time: s(2),
            placements: vec![EditPlacement {
                track_id: f.video,
                clip_id: placed,
                media_id: f.media,
                source_start: RationalTime::ZERO,
                source_duration: s(2),
            }],
            split_ids,
            link_id: None,
        },
    )?;
    let (head, tail) = (clip(&f.project, f.x)?, clip(&f.project, tail)?);
    assert_eq!((head.source_duration, head.timeline_end()?), (s(1), s(2)));
    assert_eq!(
        (tail.timeline_start, tail.source_start, tail.speed),
        (s(4), s(2), r(1, 2))
    );
    assert_eq!(tail.timeline_end()?, s(8));
    assert_eq!(clip(&f.project, placed)?.speed, prism_project::NORMAL_SPEED);
    // Duplicate keeps the speed; it lands after Z (10-14 s).
    let copy = ClipId::new();
    run(
        &mut f.project,
        Command::DuplicateClip {
            sequence_id: f.sequence,
            track_id: f.video,
            clip_id: tail.id,
            new_clip_id: copy,
            timeline_start: s(14),
            linked_ids: Vec::new(),
            new_link_id: None,
        },
    )?;
    assert_eq!(clip(&f.project, copy)?.timeline_duration()?, s(4));
    // Copy and paste keeps it too.
    let payload = copy_clips(
        &f.project,
        f.sequence,
        &[ClipRef {
            track_id: f.video,
            clip_id: copy,
        }],
    )?;
    assert_eq!(payload.clips[0].speed, r(1, 2));
    let pasted = ClipId::new();
    run(
        &mut f.project,
        Command::PasteClips {
            sequence_id: f.sequence,
            payload,
            time: s(20),
            base_track_id: f.video,
            mode: PasteMode::Overwrite,
            clip_ids: vec![LinkedClipId {
                clip_id: copy,
                new_clip_id: pasted,
            }],
            link_ids: Vec::<SplitLinkId>::new(),
            split_ids: Vec::new(),
            split_link_ids: Vec::new(),
        },
    )?;
    assert_eq!(clip(&f.project, pasted)?.timeline_end()?, s(24));
    Ok(())
}

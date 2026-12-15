//! Video effects on clips (`docs/QUESTIONS.md`, "Video effects").

use super::{Command, CommandEngine, CommandError, Event, PasteMode};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::{Project, TrackKind, VIDEO_EFFECTS, VideoEffect, VideoEffectKind};
use prism_timeline::RationalTime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

struct Fixture {
    project: Project,
    sequence_id: SequenceId,
    video: TrackId,
    audio: TrackId,
    clip: ClipId,
    sound: ClipId,
}

/// A 4 s video clip and a 4 s audio clip, both at 0 s.
fn fixture() -> Result<Fixture, Box<dyn std::error::Error>> {
    let mut project = Project::new("Effects");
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

fn set(fixture: &Fixture, track: TrackId, clip: ClipId, effects: Vec<VideoEffect>) -> Command {
    Command::SetClipEffects {
        sequence_id: fixture.sequence_id,
        track_id: track,
        clip_id: clip,
        effects,
    }
}

fn stack() -> Vec<VideoEffect> {
    vec![
        VideoEffect::new(VideoEffectKind::GaussianBlur { radius: 4.0 }),
        VideoEffect {
            enabled: false,
            kind: VideoEffectKind::BlackAndWhite,
            limits_next: false,
        },
    ]
}

#[test]
fn every_default_effect_is_valid_and_resets_to_itself() {
    for effect in VIDEO_EFFECTS {
        assert!(effect.is_valid(), "{}", effect.name());
        assert_eq!(effect.reset(), effect);
    }
    let changed = VideoEffectKind::Vignette { amount: 0.9 };
    assert_eq!(changed.reset(), VideoEffectKind::Vignette { amount: 0.5 });
}

#[test]
fn a_video_clip_takes_an_effect_stack_with_undo() -> TestResult {
    let mut fixture = fixture()?;
    let command = set(&fixture, fixture.video, fixture.clip, stack());
    let outcome =
        CommandEngine::execute_transaction(&mut fixture.project, "Effects", vec![command])?;
    assert_eq!(
        outcome.events,
        vec![Event::ClipEffectsChanged { id: fixture.clip }]
    );
    assert_eq!(
        fixture.project.clip_effects(fixture.clip),
        stack().as_slice()
    );
    outcome.undo.apply(&mut fixture.project)?;
    assert!(fixture.project.clip_effects(fixture.clip).is_empty());

    // An empty list removes the stack.
    let command = set(&fixture, fixture.video, fixture.clip, stack());
    CommandEngine::execute(&mut fixture.project, command)?;
    let command = set(&fixture, fixture.video, fixture.clip, Vec::new());
    CommandEngine::execute(&mut fixture.project, command)?;
    assert!(fixture.project.all_clip_effects().is_empty());

    let too_many = vec![VideoEffect::new(VideoEffectKind::BlackAndWhite); 17];
    let refusals = [
        (
            set(&fixture, fixture.audio, fixture.sound, stack()),
            CommandError::InvalidClipEffects("effects apply to video clips"),
        ),
        (
            set(
                &fixture,
                fixture.video,
                fixture.clip,
                vec![VideoEffect::new(VideoEffectKind::GaussianBlur {
                    radius: 101.0,
                })],
            ),
            CommandError::InvalidClipEffects("an effect setting is out of range"),
        ),
        (
            set(
                &fixture,
                fixture.video,
                fixture.clip,
                vec![VideoEffect::new(VideoEffectKind::Sharpen {
                    amount: f32::NAN,
                })],
            ),
            CommandError::InvalidClipEffects("an effect setting is out of range"),
        ),
        (
            set(&fixture, fixture.video, fixture.clip, too_many),
            CommandError::InvalidClipEffects("a clip can carry at most 16 effects"),
        ),
        (
            set(&fixture, fixture.video, fixture.sound, stack()),
            CommandError::ClipNotFound,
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
    let command = set(&fixture, fixture.video, fixture.clip, stack());
    assert_eq!(
        CommandEngine::execute(&mut fixture.project, command),
        Err(CommandError::TrackLocked)
    );
    Ok(())
}

#[test]
fn edits_carry_the_effects_by_clip() -> TestResult {
    let mut fixture = fixture()?;
    let command = set(&fixture, fixture.video, fixture.clip, stack());
    CommandEngine::execute(&mut fixture.project, command)?;

    // A split gives both halves the effects.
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
    assert_eq!(fixture.project.clip_effects(right), stack().as_slice());

    // Duplicate copies them; copy and paste keep them.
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
    assert_eq!(fixture.project.clip_effects(copy), stack().as_slice());
    let payload = super::copy_clips(
        &fixture.project,
        fixture.sequence_id,
        &[super::ClipRef {
            track_id: fixture.video,
            clip_id: copy,
        }],
    )?;
    assert_eq!(payload.clips[0].effects, stack());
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
    assert_eq!(fixture.project.clip_effects(pasted), stack().as_slice());

    // Deleting a clip drops its effects.
    CommandEngine::execute(
        &mut fixture.project,
        Command::DeleteClip {
            sequence_id: fixture.sequence_id,
            track_id: fixture.video,
            clip_id: pasted,
        },
    )?;
    assert!(fixture.project.clip_effects(pasted).is_empty());
    assert_eq!(fixture.project.all_clip_effects().len(), 3);
    Ok(())
}

#[test]
fn only_shape_masks_may_limit_the_next_effect() -> TestResult {
    let mut fixture = fixture()?;
    let limiting = |kind| VideoEffect {
        limits_next: true,
        ..VideoEffect::new(kind)
    };
    let mask = VIDEO_EFFECTS
        .iter()
        .copied()
        .find(|kind| matches!(kind, VideoEffectKind::Mask { .. }))
        .ok_or("no Mask")?;
    let path = VIDEO_EFFECTS
        .iter()
        .copied()
        .find(|kind| matches!(kind, VideoEffectKind::PathMask { .. }))
        .ok_or("no Path Mask")?;
    let stack = vec![
        limiting(mask),
        limiting(path),
        VideoEffect::new(VideoEffectKind::BlackAndWhite),
    ];
    let command = set(&fixture, fixture.video, fixture.clip, stack.clone());
    CommandEngine::execute_transaction(&mut fixture.project, "Limit", vec![command])?;
    assert_eq!(fixture.project.clip_effects(fixture.clip), stack.as_slice());

    let refused = set(
        &fixture,
        fixture.video,
        fixture.clip,
        vec![limiting(VideoEffectKind::BlackAndWhite)],
    );
    assert!(matches!(
        CommandEngine::execute_transaction(&mut fixture.project, "Limit", vec![refused]),
        Err(CommandError::InvalidClipEffects(_))
    ));
    assert_eq!(fixture.project.clip_effects(fixture.clip), stack.as_slice());
    Ok(())
}

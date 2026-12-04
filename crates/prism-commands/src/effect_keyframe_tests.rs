//! Keyframes on video effect settings: set within range, carried by a
//! split, evaluated over time, and dropped when the effect goes away.

use crate::{Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::{
    AnimatedProperty, KeyframeInterpolation, Project, TrackKind, VideoEffect, VideoEffectKind,
};
use prism_timeline::RationalTime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// A 4 s video clip with Black & White then a 0.5 Vignette.
fn setup() -> Result<(Project, SequenceId, TrackId, ClipId), Box<dyn std::error::Error>> {
    let mut project = Project::new("Effect keyframes");
    let (media_id, sequence_id, track_id, clip_id) = (
        MediaAssetId::new(),
        SequenceId::new(),
        TrackId::new(),
        ClipId::new(),
    );
    let effects = |effects: Vec<VideoEffect>| Command::SetClipEffects {
        sequence_id,
        track_id,
        clip_id,
        effects,
    };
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
                source_duration: RationalTime::from_integer(4),
            },
            effects(vec![
                VideoEffect::new(VideoEffectKind::BlackAndWhite),
                VideoEffect::new(VideoEffectKind::Vignette { amount: 0.5 }),
            ]),
        ],
    )?;
    Ok((project, sequence_id, track_id, clip_id))
}

#[test]
fn effect_settings_animate_within_range() -> TestResult {
    let (mut project, sequence_id, track_id, clip_id) = setup()?;
    let vignette = AnimatedProperty::Effect {
        effect: 1,
        setting: 0,
    };
    let key = |property, seconds: i64, value| Command::SetClipKeyframe {
        sequence_id,
        track_id,
        clip_id,
        property,
        time: RationalTime::from_integer(seconds),
        value,
        interpolation: KeyframeInterpolation::Linear,
    };
    CommandEngine::execute(&mut project, key(vignette, 0, 0.0))?;
    CommandEngine::execute(&mut project, key(vignette, 2, 1.0))?;
    // Out of range, a setting that does not exist, and an effect with no
    // settings are refused.
    assert!(CommandEngine::execute(&mut project, key(vignette, 1, 2.0)).is_err());
    let missing = AnimatedProperty::Effect {
        effect: 1,
        setting: 1,
    };
    assert!(CommandEngine::execute(&mut project, key(missing, 1, 0.5)).is_err());
    let none = AnimatedProperty::Effect {
        effect: 0,
        setting: 0,
    };
    assert!(CommandEngine::execute(&mut project, key(none, 1, 0.5)).is_err());

    let clip = project
        .sequences
        .get(&sequence_id)
        .ok_or("no sequence")?
        .tracks[0]
        .clips[0]
        .clone();
    let amount_at = |project: &Project, clip: &prism_project::Clip, seconds: i64| match project
        .evaluate_clip_effects(clip, RationalTime::from_integer(seconds))[1]
        .kind
    {
        VideoEffectKind::Vignette { amount } => amount,
        _ => f32::NAN,
    };
    assert!(
        (amount_at(&project, &clip, 1) - 0.5).abs() < 1e-6,
        "halfway"
    );
    assert!(
        (amount_at(&project, &clip, 3) - 1.0).abs() < 1e-6,
        "holds after"
    );
    assert_eq!(
        project.clip_effects(clip_id)[1].kind,
        VideoEffectKind::Vignette { amount: 0.5 },
        "the stored value is unchanged"
    );
    Ok(())
}

#[test]
fn effect_keyframes_split_trim_and_drop_with_their_effect() -> TestResult {
    let (mut project, sequence_id, track_id, clip_id) = setup()?;
    let effects = |effects: Vec<VideoEffect>| Command::SetClipEffects {
        sequence_id,
        track_id,
        clip_id,
        effects,
    };
    let vignette = AnimatedProperty::Effect {
        effect: 1,
        setting: 0,
    };
    let key = |property, seconds: i64, value| Command::SetClipKeyframe {
        sequence_id,
        track_id,
        clip_id,
        property,
        time: RationalTime::from_integer(seconds),
        value,
        interpolation: KeyframeInterpolation::Linear,
    };
    CommandEngine::execute(&mut project, key(vignette, 0, 0.0))?;
    CommandEngine::execute(&mut project, key(vignette, 2, 1.0))?;
    let amount_at = |project: &Project, clip: &prism_project::Clip, seconds: i64| match project
        .evaluate_clip_effects(clip, RationalTime::from_integer(seconds))[1]
        .kind
    {
        VideoEffectKind::Vignette { amount } => amount,
        _ => f32::NAN,
    };
    // Split at 1 s: the right half starts at the same amount, 0.5.
    let right_id = ClipId::new();
    CommandEngine::execute(
        &mut project,
        Command::SplitClip {
            sequence_id,
            track_id,
            clip_id,
            right_clip_id: right_id,
            timeline_position: RationalTime::from_integer(1),
            linked_ids: Vec::new(),
            new_link_id: None,
        },
    )?;
    let right = project
        .sequences
        .get(&sequence_id)
        .ok_or("no sequence")?
        .tracks[0]
        .clips[1]
        .clone();
    assert_eq!(right.id, right_id);
    assert!(
        (amount_at(&project, &right, 0) - 0.5).abs() < 1e-6,
        "{:?}",
        project.clip_keyframes(right_id)
    );

    // Trimming the left half (0-1 s) to 0.5 s keeps its animation up to the
    // new end instead of refusing the trim.
    CommandEngine::execute(
        &mut project,
        Command::TrimClip {
            sequence_id,
            track_id,
            clip_id,
            timeline_start: RationalTime::ZERO,
            source_start: RationalTime::ZERO,
            source_duration: RationalTime::new(1, 2)?,
        },
    )?;
    assert!(
        project
            .clip_keyframes(clip_id)
            .iter()
            .all(|keyframe| keyframe.time < RationalTime::new(1, 2).unwrap_or(RationalTime::ZERO)),
        "{:?}",
        project.clip_keyframes(clip_id)
    );
    let left = project
        .sequences
        .get(&sequence_id)
        .ok_or("no sequence")?
        .tracks[0]
        .clips[0]
        .clone();
    assert!(amount_at(&project, &left, 0).abs() < 1e-6);

    // Removing the effect drops its keyframes; the clip's others stay.
    CommandEngine::execute(&mut project, key(AnimatedProperty::Opacity, 0, 0.5))?;
    CommandEngine::execute(
        &mut project,
        effects(vec![VideoEffect::new(VideoEffectKind::BlackAndWhite)]),
    )?;
    assert!(
        project
            .clip_keyframes(clip_id)
            .iter()
            .all(|keyframe| keyframe.property == AnimatedProperty::Opacity),
        "{:?}",
        project.clip_keyframes(clip_id)
    );
    assert_eq!(project.clip_keyframes(clip_id).len(), 1);
    Ok(())
}

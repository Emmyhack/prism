//! Unit tests for sequence export planning and filter building.

use super::*;
use prism_core::{MediaAssetId, SequenceId, TrackId, TransitionId};
use prism_project::{
    AnimatedProperty, Clip, KeyframeInterpolation, MediaAsset, PropertyKeyframe, Sequence, Track,
    Transition, TransitionAlignment, TransitionKind,
};

/// Two clips on the lower track joined by a centered 2 s dissolve, both
/// at `speed` with source ranges scaled to match, under a normal clip.
fn centered_dissolve(speed: i64) -> Result<SequenceExportPlan, Box<dyn std::error::Error>> {
    centered_dissolve_with(speed, |_, _, _| {})
}

/// [`centered_dissolve`], after `adjust` sees the project and the outgoing and
/// incoming clips.
fn centered_dissolve_with(
    speed: i64,
    adjust: impl FnOnce(&mut Project, ClipId, ClipId),
) -> Result<SequenceExportPlan, Box<dyn std::error::Error>> {
    let media_id = MediaAssetId::new();
    let sequence_id = SequenceId::new();
    let lower_id = TrackId::new();
    let upper_id = TrackId::new();
    let outgoing = ClipId::new();
    let incoming = ClipId::new();
    let mut project = Project::new("Sequence");
    project.media.insert(
        media_id,
        MediaAsset {
            id: media_id,
            source_path: "/fixture.mp4".to_owned(),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    let clip = |id, start, source_start, duration| Clip {
        speed: prism_project::NORMAL_SPEED,
        id,
        media_id,
        timeline_start: RationalTime::from_integer(start),
        source_start: RationalTime::from_integer(source_start),
        source_duration: RationalTime::from_integer(duration),
        transform: prism_project::ClipTransform::default(),
    };
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: vec![Transition {
                id: TransitionId::new(),
                outgoing_clip: outgoing,
                incoming_clip: incoming,
                duration: RationalTime::new(2, 1)?,
                alignment: TransitionAlignment::Centered,
                kind: TransitionKind::Dissolve,
            }],
            titles: Vec::new(),
            tracks: vec![
                Track {
                    id: lower_id,
                    kind: TrackKind::Video,
                    clips: vec![
                        Clip {
                            speed: RationalTime::from_integer(speed),
                            ..clip(outgoing, 0, 0, 4 * speed)
                        },
                        Clip {
                            speed: RationalTime::from_integer(speed),
                            ..clip(incoming, 4, 5 * speed, 4 * speed)
                        },
                    ],
                    locked: false,
                    visible: true,
                    muted: false,
                },
                Track {
                    id: upper_id,
                    kind: TrackKind::Video,
                    clips: vec![clip(ClipId::new(), 7, 0, 2)],
                    locked: false,
                    visible: true,
                    muted: false,
                },
            ],
        },
    );
    adjust(&mut project, outgoing, incoming);
    project.validate()?;
    Ok(plan_sequence_export(&project, sequence_id)?)
}

#[test]
fn plans_centered_dissolve_handles_and_multitrack_tail() -> Result<(), Box<dyn std::error::Error>> {
    let plan = centered_dissolve(1)?;
    assert_eq!(plan.duration, RationalTime::new(9, 1)?);
    assert_eq!(plan.video_tracks.len(), 2);
    assert!(matches!(
        plan.video_tracks[0].segments[1],
        SequenceVideoSegment::Dissolve {
            outgoing_source_start,
            incoming_source_start,
            duration,
            ..
        } if outgoing_source_start == RationalTime::new(3, 1)?
            && incoming_source_start == RationalTime::new(4, 1)?
            && duration == RationalTime::new(2, 1)?
    ));
    Ok(())
}

#[test]
fn blend_windows_merge_and_a_dissolve_blends_only_when_both_clips_share_the_mode()
-> Result<(), Box<dyn std::error::Error>> {
    use prism_project::ClipBlendMode;
    let window = |mode, start, duration| SequenceBlendWindow {
        mode,
        timeline_start: RationalTime::from_integer(start),
        duration: RationalTime::from_integer(duration),
    };
    let shared = centered_dissolve_with(1, |project, outgoing, incoming| {
        project.set_clip_blend_mode(outgoing, ClipBlendMode::Screen);
        project.set_clip_blend_mode(incoming, ClipBlendMode::Screen);
    })?;
    assert_eq!(
        shared.video_tracks[0].blend_windows,
        [window(ClipBlendMode::Screen, 0, 8)]
    );
    assert!(shared.video_tracks[1].blend_windows.is_empty());
    let mixed = centered_dissolve_with(1, |project, outgoing, _| {
        project.set_clip_blend_mode(outgoing, ClipBlendMode::Multiply);
    })?;
    assert_eq!(
        mixed.video_tracks[0].blend_windows,
        [window(ClipBlendMode::Multiply, 0, 3)]
    );
    Ok(())
}

#[test]
fn re_timed_dissolve_handles_read_speed_times_the_timeline_length()
-> Result<(), Box<dyn std::error::Error>> {
    // At 2x the 1 s handles on each side of the cut are 2 s of media.
    let plan = centered_dissolve(2)?;
    let double = RationalTime::from_integer(2);
    let segments = &plan.video_tracks[0].segments;
    assert!(matches!(
        segments[0],
        SequenceVideoSegment::Clip { source_start, duration, speed, .. }
            if source_start == RationalTime::ZERO && duration == RationalTime::new(3, 1)? && speed == double
    ));
    assert!(matches!(
        segments[1],
        SequenceVideoSegment::Dissolve {
            outgoing_source_start,
            incoming_source_start,
            outgoing_speed,
            incoming_speed,
            ..
        } if outgoing_source_start == RationalTime::new(6, 1)?
            && incoming_source_start == RationalTime::new(8, 1)?
            && outgoing_speed == double
            && incoming_speed == double
    ));
    assert!(matches!(
        segments[2],
        SequenceVideoSegment::Clip { timeline_start, source_start, .. }
            if timeline_start == RationalTime::new(5, 1)? && source_start == RationalTime::new(12, 1)?
    ));
    Ok(())
}

#[test]
fn plans_keyframed_visual_properties_at_frame_boundaries() -> Result<(), Box<dyn std::error::Error>>
{
    let media_id = MediaAssetId::new();
    let sequence_id = SequenceId::new();
    let track_id = TrackId::new();
    let clip_id = ClipId::new();
    let mut project = Project::new("Keyframed video");
    project.media.insert(
        media_id,
        MediaAsset {
            id: media_id,
            source_path: "/fixture.mp4".to_owned(),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: Vec::new(),
            tracks: vec![Track {
                id: track_id,
                kind: TrackKind::Video,
                clips: vec![Clip {
                    speed: prism_project::NORMAL_SPEED,
                    id: clip_id,
                    media_id,
                    timeline_start: RationalTime::ZERO,
                    source_start: RationalTime::ZERO,
                    source_duration: RationalTime::new(1, 15)?,
                    transform: ClipTransform::default(),
                }],
                locked: false,
                visible: true,
                muted: false,
            }],
        },
    );
    project.set_clip_keyframes(
        clip_id,
        vec![
            PropertyKeyframe {
                property: AnimatedProperty::Opacity,
                time: RationalTime::ZERO,
                value: 0.0,
                interpolation: KeyframeInterpolation::Linear,
            },
            PropertyKeyframe {
                property: AnimatedProperty::Opacity,
                time: RationalTime::new(1, 30)?,
                value: 1.0,
                interpolation: KeyframeInterpolation::Linear,
            },
        ],
    );
    project.validate()?;

    let plan = plan_sequence_export(&project, sequence_id)?;
    assert_eq!(plan.video_tracks[0].segments.len(), 2);
    assert!(matches!(
        plan.video_tracks[0].segments[0],
        SequenceVideoSegment::Clip { transform, .. } if transform.opacity.abs() <= f32::EPSILON
    ));
    assert!(matches!(
        plan.video_tracks[0].segments[1],
        SequenceVideoSegment::Clip { transform, .. }
            if (transform.opacity - 1.0).abs() <= f32::EPSILON
    ));
    Ok(())
}

#[test]
fn each_dissolve_run_gets_its_own_vignette_links() {
    use prism_project::{VideoEffect, VideoEffectKind};
    let effects = [VideoEffect::new(VideoEffectKind::ShapedVignette {
        amount: 0.5,
        midpoint: 0.5,
        roundness: 0.5,
        feather: 0.5,
    })];
    let compiled = prism_render::ffmpeg_effect_filters(
        &effects,
        1.0,
        &std::collections::BTreeMap::new(),
        super::RUN_SCOPE,
    );
    let first = super::scoped(&compiled, "v0_3o_0");
    let second = super::scoped(&compiled, "v0_3o_2");
    assert!(first.contains("[v0_3o_0_v0a]") && !first.contains(super::RUN_SCOPE));
    assert!(second.contains("[v0_3o_2_v0a]"));
    assert_ne!(
        first, second,
        "two runs with the same effects get different links"
    );
}

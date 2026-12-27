//! Unit tests for the project model.

use super::{
    Clip, ClipTransform, Marker, MediaAsset, Project, ProjectError, ProjectValidationError,
    Sequence, Track, TrackKind, Transition, TransitionAlignment, TransitionKind,
};
use prism_core::{ClipId, MarkerId, MediaAssetId, SequenceId, TrackId, TransitionId};
use prism_timeline::{RationalTime, TimeError};

#[test]
fn clip_transform_defaults_and_bounds_are_explicit() {
    assert!(ClipTransform::default().is_valid());
    assert!(
        !ClipTransform {
            position_x: f32::INFINITY,
            ..ClipTransform::default()
        }
        .is_valid()
    );
    assert!(
        !ClipTransform {
            scale_x: 0.0,
            ..ClipTransform::default()
        }
        .is_valid()
    );
    assert!(
        !ClipTransform {
            crop_left: 0.5,
            crop_right: 0.5,
            ..ClipTransform::default()
        }
        .is_valid()
    );
}

#[test]
fn validator_rejects_missing_media_reference() -> Result<(), TimeError> {
    let mut project = Project::new("Test");
    let sequence_id = SequenceId::new();
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: Vec::new(),
            tracks: vec![Track {
                id: TrackId::new(),
                kind: TrackKind::Video,
                clips: vec![Clip {
                    speed: crate::NORMAL_SPEED,
                    id: ClipId::new(),
                    media_id: MediaAssetId::new(),
                    timeline_start: RationalTime::ZERO,
                    source_start: RationalTime::ZERO,
                    source_duration: RationalTime::new(1, 1)?,
                    transform: ClipTransform::default(),
                }],
                locked: false,
                visible: true,
                muted: false,
            }],
        },
    );
    assert!(matches!(
        project.validate(),
        Err(ProjectError::InvalidState(
            ProjectValidationError::MissingMedia { .. }
        ))
    ));
    Ok(())
}

#[test]
fn sequence_duration_uses_latest_exact_clip_end() -> Result<(), TimeError> {
    let track_id = TrackId::new();
    let sequence = Sequence {
        id: SequenceId::new(),
        name: "Main".to_owned(),
        markers: Vec::new(),
        transitions: Vec::new(),
        titles: Vec::new(),
        tracks: vec![Track {
            id: track_id,
            kind: TrackKind::Video,
            clips: vec![Clip {
                speed: crate::NORMAL_SPEED,
                id: ClipId::new(),
                media_id: MediaAssetId::new(),
                timeline_start: RationalTime::new(5, 1)?,
                source_start: RationalTime::ZERO,
                source_duration: RationalTime::new(2, 1)?,
                transform: ClipTransform::default(),
            }],
            locked: false,
            visible: true,
            muted: false,
        }],
    };
    assert_eq!(sequence.duration()?, RationalTime::new(7, 1)?);
    assert_eq!(
        sequence.track_duration(track_id)?,
        Some(RationalTime::new(7, 1)?)
    );
    assert_eq!(sequence.track_duration(TrackId::new())?, None);
    Ok(())
}

#[test]
fn validator_rejects_overlapping_clips() -> Result<(), TimeError> {
    let mut project = Project::new("Test");
    let media_id = MediaAssetId::new();
    project.media.insert(
        media_id,
        MediaAsset {
            id: media_id,
            source_path: "/media/source.mov".to_owned(),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    let sequence_id = SequenceId::new();
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: Vec::new(),
            tracks: vec![Track {
                id: TrackId::new(),
                kind: TrackKind::Video,
                clips: vec![
                    Clip {
                        speed: crate::NORMAL_SPEED,
                        id: ClipId::new(),
                        media_id,
                        timeline_start: RationalTime::ZERO,
                        source_start: RationalTime::ZERO,
                        source_duration: RationalTime::new(2, 1)?,
                        transform: ClipTransform::default(),
                    },
                    Clip {
                        speed: crate::NORMAL_SPEED,
                        id: ClipId::new(),
                        media_id,
                        timeline_start: RationalTime::new(1, 1)?,
                        source_start: RationalTime::ZERO,
                        source_duration: RationalTime::new(2, 1)?,
                        transform: ClipTransform::default(),
                    },
                ],
                locked: false,
                visible: true,
                muted: false,
            }],
        },
    );
    assert!(matches!(
        project.validate(),
        Err(ProjectError::InvalidState(
            ProjectValidationError::ClipOrderOrOverlap { .. }
        ))
    ));
    Ok(())
}

#[test]
fn validator_rejects_invalid_marker_order_and_labels() -> Result<(), TimeError> {
    let mut project = Project::new("Test");
    let sequence_id = SequenceId::new();
    let first = MarkerId::new();
    let second = MarkerId::new();
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: vec![
                Marker {
                    id: first,
                    time: RationalTime::new(3, 1)?,
                    label: "Later".to_owned(),
                },
                Marker {
                    id: second,
                    time: RationalTime::new(1, 1)?,
                    label: "Earlier".to_owned(),
                },
            ],
            transitions: Vec::new(),
            titles: Vec::new(),
            tracks: Vec::new(),
        },
    );
    assert!(matches!(
        project.validate(),
        Err(ProjectError::InvalidState(
            ProjectValidationError::MarkerOrder
        ))
    ));
    if let Some(sequence) = project.sequences.get_mut(&sequence_id) {
        sequence.markers[1].time = RationalTime::new(4, 1)?;
        sequence.markers[1].label = " ".to_owned();
    }
    assert!(matches!(
        project.validate(),
        Err(ProjectError::InvalidState(
            ProjectValidationError::EmptyName { object: "marker" }
        ))
    ));
    Ok(())
}

#[test]
fn transition_alignment_derives_exact_visible_spans_and_handles() -> Result<(), TimeError> {
    let mut transition = Transition {
        id: TransitionId::new(),
        outgoing_clip: ClipId::new(),
        incoming_clip: ClipId::new(),
        duration: RationalTime::new(1, 2)?,
        alignment: TransitionAlignment::StartAtCut,
        kind: TransitionKind::Dissolve,
    };
    let start = transition.handles()?;
    assert_eq!(start.before_cut, RationalTime::ZERO);
    assert_eq!(start.after_cut, RationalTime::new(1, 2)?);
    assert_eq!(start.outgoing_postroll, RationalTime::new(1, 2)?);
    transition.alignment = TransitionAlignment::Centered;
    let centered = transition.handles()?;
    assert_eq!(centered.before_cut, RationalTime::new(1, 4)?);
    assert_eq!(centered.after_cut, RationalTime::new(1, 4)?);
    transition.alignment = TransitionAlignment::EndAtCut;
    let end = transition.handles()?;
    assert_eq!(end.before_cut, RationalTime::new(1, 2)?);
    assert_eq!(end.after_cut, RationalTime::ZERO);
    assert_eq!(end.incoming_preroll, RationalTime::new(1, 2)?);
    Ok(())
}

#[test]
fn dips_follow_the_xfade_curve_and_round_trip_by_name() {
    for kind in TransitionKind::VIDEO
        .into_iter()
        .chain(TransitionKind::AUDIO)
    {
        assert_eq!(TransitionKind::from_name(kind.name()), Some(kind));
    }
    assert_eq!(TransitionKind::DipToBlack.track_kind(), TrackKind::Video);
    assert_eq!(TransitionKind::DipToWhite.xfade_name(), "fadewhite");
    assert_eq!(TransitionKind::Dissolve.xfade_name(), "fade");
    let plain = crate::TransitionSettings::default();
    assert_eq!(TransitionKind::DipToWhite.dip_colour(plain), Some([255; 3]));
    assert_eq!(TransitionKind::Dissolve.dip_colour(plain), None);
    let teal = crate::TransitionSettings {
        colour: [0, 128, 128],
        ..plain
    };
    assert_eq!(
        TransitionKind::DipToColour.dip_colour(teal),
        Some([0, 128, 128])
    );
    assert_eq!(TransitionKind::DipToBlack.dip_colour(teal), Some([0; 3]));
    for kind in TransitionKind::VIDEO {
        assert_eq!(TransitionKind::from_name(kind.name()), Some(kind));
    }
    let close =
        |left: [f32; 3], right: [f32; 3]| left.iter().zip(right).all(|(a, b)| (a - b).abs() < 1e-4);
    assert!(close(
        TransitionKind::Dissolve.video_weights(0.25),
        [0.75, 0.25, 0.0]
    ));
    // Dip to Colour follows the dips' curve.
    assert!(close(
        TransitionKind::DipToColour.video_weights(0.5),
        TransitionKind::DipToBlack.video_weights(0.5)
    ));
    let dip = TransitionKind::DipToBlack;
    assert!(close(dip.video_weights(0.0), [1.0, 0.0, 0.0]));
    assert!(close(dip.video_weights(1.0), [0.0, 1.0, 0.0]));
    // p = 0.5: no outgoing left; smoothstep(0.2, 1, 0.5) = 0.31640625, so
    // the incoming share is 0.68359375 * 0.5.
    assert!(close(
        dip.video_weights(0.5),
        [0.0, 0.341_796_9, 0.658_203_1]
    ));
    // p = 0.9: smoothstep(0.8, 1, 0.9) = 0.5 gives 0.45 outgoing.
    let early = dip.video_weights(0.1);
    assert!((early[0] - 0.45).abs() < 1e-4, "{early:?}");
    for step in 0..=20 {
        #[allow(clippy::cast_precision_loss)]
        let weights = dip.video_weights(step as f32 / 20.0);
        assert!(
            (weights.iter().sum::<f32>() - 1.0).abs() < 1e-5,
            "{weights:?}"
        );
        assert!(weights.iter().all(|share| (0.0..=1.0).contains(share)));
    }
    assert!(close(dip.video_weights(f32::NAN), [1.0, 0.0, 0.0]));
}

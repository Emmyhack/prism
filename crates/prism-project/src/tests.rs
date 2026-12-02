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

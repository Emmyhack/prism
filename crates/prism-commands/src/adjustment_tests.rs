//! Adjustment layers: media with no picture, made only by
//! `AddAdjustmentLayer`, placed on video tracks like any clip.

use super::hold_tests::{TestResult, fixture, s};
use super::{Command, CommandEngine, CommandError, Event};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::adjustment_layer_path;

fn insert(sequence_id: SequenceId, track_id: TrackId, media_id: MediaAssetId) -> Command {
    Command::InsertClip {
        sequence_id,
        track_id,
        id: ClipId::new(),
        media_id,
        timeline_start: s(10),
        source_start: s(0),
        source_duration: s(2),
    }
}

#[test]
fn an_adjustment_layer_goes_on_video_tracks_and_has_no_file() -> TestResult {
    let mut fixture = fixture()?;
    let layer = MediaAssetId::new();
    let outcome = CommandEngine::execute(
        &mut fixture.project,
        Command::AddAdjustmentLayer { id: layer },
    )?;
    assert_eq!(outcome, vec![Event::AdjustmentLayerAdded { id: layer }]);
    assert_eq!(
        fixture.project.media[&layer].source_path,
        adjustment_layer_path(layer)
    );
    assert!(fixture.project.is_adjustment_media(layer));
    // On a video track it is a clip like any other; on an audio track it is
    // refused.
    CommandEngine::execute(
        &mut fixture.project,
        insert(fixture.sequence_id, fixture.video, layer),
    )?;
    assert!(
        CommandEngine::execute(
            &mut fixture.project,
            insert(fixture.sequence_id, fixture.audio, layer)
        )
        .is_err()
    );
    // Its path is not imported, and it has nothing to relink or proxy.
    let refused = |result: Result<_, CommandError>| {
        matches!(result, Err(CommandError::InvalidAdjustmentLayer(_)))
    };
    assert!(refused(CommandEngine::execute(
        &mut fixture.project,
        Command::ImportMedia {
            id: MediaAssetId::new(),
            source_path: adjustment_layer_path(MediaAssetId::new()),
        },
    )));
    assert!(refused(CommandEngine::execute(
        &mut fixture.project,
        Command::RelinkMedia {
            media_id: layer,
            source_path: "/media/b.mov".to_owned(),
        },
    )));
    assert!(matches!(
        CommandEngine::execute(
            &mut fixture.project,
            Command::AddAdjustmentLayer { id: layer }
        ),
        Err(CommandError::DuplicateId)
    ));
    Ok(())
}

//! Protocol tests for per-clip looks (frame hold, blend mode, frame
//! sampling) and audio
//! clip types and time remaps.

use super::{API_VERSION, Request, TransactionRequest};
use prism_commands::CommandEngine;
use prism_project::Project;

#[test]
fn set_clip_hold_runs_through_the_engine_and_shows_in_the_snapshot()
-> Result<(), Box<dyn std::error::Error>> {
    let sequence = "00000000-0000-0000-0000-000000000001";
    let track = "00000000-0000-0000-0000-000000000002";
    let media = "00000000-0000-0000-0000-000000000003";
    let clip = "00000000-0000-0000-0000-000000000004";
    let time =
        |value: i64, timescale: u32| serde_json::json!({"value": value, "timescale": timescale});
    let request: TransactionRequest = serde_json::from_value(serde_json::json!({
        "requestId": "hold",
        "apiVersion": API_VERSION,
        "expectedRevision": 0,
        "label": "Hold a frame",
        "dryRun": false,
        "operations": [
            {"type": "importMedia", "id": media, "sourcePath": "source.mp4"},
            {"type": "createSequence", "id": sequence, "name": "Main"},
            {"type": "createTrack", "sequenceId": sequence, "id": track, "kind": "video"},
            {"type": "insertClip", "sequenceId": sequence, "trackId": track, "id": clip, "mediaId": media,
             "timelineStart": time(0, 1), "sourceStart": time(0, 1), "sourceDuration": time(3, 1)},
            {"type": "setClipHold", "sequenceId": sequence, "trackId": track, "clipId": clip,
             "hold": time(3, 2)}
        ]
    }))?;
    let transaction = request.into_transaction()?;
    let mut project = Project::new("Protocol hold");
    CommandEngine::execute_transaction(&mut project, transaction.label, transaction.commands)?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    assert_eq!(
        snapshot["sequences"][0]["tracks"][0]["clips"][0]["hold"],
        time(3, 2)
    );

    // A null hold releases it, and the snapshot then omits the field.
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "release", "apiVersion": API_VERSION,
        "operation": {"type": "setClipHold", "sequenceId": sequence, "trackId": track,
                      "clipId": clip, "hold": null}
    }))?;
    CommandEngine::execute_transaction(&mut project, "Release", vec![request.into_command()?])?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    assert!(
        snapshot["sequences"][0]["tracks"][0]["clips"][0]
            .get("hold")
            .is_none()
    );
    Ok(())
}

#[test]
fn set_clip_blend_mode_runs_through_the_engine_and_shows_in_the_snapshot()
-> Result<(), Box<dyn std::error::Error>> {
    let sequence = "00000000-0000-0000-0000-000000000001";
    let track = "00000000-0000-0000-0000-000000000002";
    let media = "00000000-0000-0000-0000-000000000003";
    let clip = "00000000-0000-0000-0000-000000000004";
    let time =
        |value: i64, timescale: u32| serde_json::json!({"value": value, "timescale": timescale});
    let request: TransactionRequest = serde_json::from_value(serde_json::json!({
        "requestId": "blend",
        "apiVersion": API_VERSION,
        "expectedRevision": 0,
        "label": "Blend",
        "dryRun": false,
        "operations": [
            {"type": "importMedia", "id": media, "sourcePath": "source.mp4"},
            {"type": "createSequence", "id": sequence, "name": "Main"},
            {"type": "createTrack", "sequenceId": sequence, "id": track, "kind": "video"},
            {"type": "insertClip", "sequenceId": sequence, "trackId": track, "id": clip, "mediaId": media,
             "timelineStart": time(0, 1), "sourceStart": time(0, 1), "sourceDuration": time(3, 1)},
            {"type": "setClipBlendMode", "sequenceId": sequence, "trackId": track, "clipId": clip,
             "mode": "screen"}
        ]
    }))?;
    let transaction = request.into_transaction()?;
    let mut project = Project::new("Protocol blend");
    CommandEngine::execute_transaction(&mut project, transaction.label, transaction.commands)?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    assert_eq!(
        snapshot["sequences"][0]["tracks"][0]["clips"][0]["blendMode"],
        "screen"
    );

    // Normal is the default, so the snapshot leaves it out.
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "normal", "apiVersion": API_VERSION,
        "operation": {"type": "setClipBlendMode", "sequenceId": sequence, "trackId": track,
                      "clipId": clip, "mode": "normal"}
    }))?;
    CommandEngine::execute_transaction(&mut project, "Normal", vec![request.into_command()?])?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    assert!(
        snapshot["sequences"][0]["tracks"][0]["clips"][0]
            .get("blendMode")
            .is_none()
    );
    Ok(())
}

#[test]
fn set_clip_frame_sampling_runs_through_the_engine_and_shows_in_the_snapshot()
-> Result<(), Box<dyn std::error::Error>> {
    let sequence = "00000000-0000-0000-0000-000000000001";
    let track = "00000000-0000-0000-0000-000000000002";
    let media = "00000000-0000-0000-0000-000000000003";
    let clip = "00000000-0000-0000-0000-000000000004";
    let time =
        |value: i64, timescale: u32| serde_json::json!({"value": value, "timescale": timescale});
    let request: TransactionRequest = serde_json::from_value(serde_json::json!({
        "requestId": "sampling",
        "apiVersion": API_VERSION,
        "expectedRevision": 0,
        "label": "Sampling",
        "dryRun": false,
        "operations": [
            {"type": "importMedia", "id": media, "sourcePath": "source.mp4"},
            {"type": "createSequence", "id": sequence, "name": "Main"},
            {"type": "createTrack", "sequenceId": sequence, "id": track, "kind": "video"},
            {"type": "insertClip", "sequenceId": sequence, "trackId": track, "id": clip, "mediaId": media,
             "timelineStart": time(0, 1), "sourceStart": time(0, 1), "sourceDuration": time(3, 1)},
            {"type": "setClipFrameSampling", "sequenceId": sequence, "trackId": track, "clipId": clip,
             "sampling": "opticalFlow"}
        ]
    }))?;
    let transaction = request.into_transaction()?;
    let mut project = Project::new("Protocol sampling");
    CommandEngine::execute_transaction(&mut project, transaction.label, transaction.commands)?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    assert_eq!(
        snapshot["sequences"][0]["tracks"][0]["clips"][0]["frameSampling"],
        "opticalFlow"
    );

    // Nearest is the default, so the snapshot leaves it out.
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "nearest", "apiVersion": API_VERSION,
        "operation": {"type": "setClipFrameSampling", "sequenceId": sequence, "trackId": track,
                      "clipId": clip, "sampling": "nearest"}
    }))?;
    CommandEngine::execute_transaction(&mut project, "Nearest", vec![request.into_command()?])?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    assert!(
        snapshot["sequences"][0]["tracks"][0]["clips"][0]
            .get("frameSampling")
            .is_none()
    );
    Ok(())
}

#[test]
fn set_clip_maintain_pitch_runs_through_the_engine_and_shows_in_the_snapshot()
-> Result<(), Box<dyn std::error::Error>> {
    let sequence = "00000000-0000-0000-0000-000000000001";
    let track = "00000000-0000-0000-0000-000000000002";
    let media = "00000000-0000-0000-0000-000000000003";
    let clip = "00000000-0000-0000-0000-000000000004";
    let time =
        |value: i64, timescale: u32| serde_json::json!({"value": value, "timescale": timescale});
    let request: TransactionRequest = serde_json::from_value(serde_json::json!({
        "requestId": "pitch",
        "apiVersion": API_VERSION,
        "expectedRevision": 0,
        "label": "Pitch",
        "dryRun": false,
        "operations": [
            {"type": "importMedia", "id": media, "sourcePath": "voice.wav"},
            {"type": "createSequence", "id": sequence, "name": "Main"},
            {"type": "createTrack", "sequenceId": sequence, "id": track, "kind": "audio"},
            {"type": "insertClip", "sequenceId": sequence, "trackId": track, "id": clip, "mediaId": media,
             "timelineStart": time(0, 1), "sourceStart": time(0, 1), "sourceDuration": time(3, 1)},
            {"type": "setClipMaintainPitch", "sequenceId": sequence, "trackId": track, "clipId": clip,
             "maintain": false}
        ]
    }))?;
    let transaction = request.into_transaction()?;
    let mut project = Project::new("Protocol pitch");
    CommandEngine::execute_transaction(&mut project, transaction.label, transaction.commands)?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    assert_eq!(
        snapshot["sequences"][0]["tracks"][0]["clips"][0]["maintainPitch"],
        false
    );

    // Keeping pitch is the default, so the snapshot leaves it out.
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "kept", "apiVersion": API_VERSION,
        "operation": {"type": "setClipMaintainPitch", "sequenceId": sequence, "trackId": track,
                      "clipId": clip, "maintain": true}
    }))?;
    CommandEngine::execute_transaction(&mut project, "Kept", vec![request.into_command()?])?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    assert!(
        snapshot["sequences"][0]["tracks"][0]["clips"][0]
            .get("maintainPitch")
            .is_none()
    );
    Ok(())
}

#[test]
fn set_clip_audio_type_runs_through_the_engine_and_shows_in_the_snapshot()
-> Result<(), Box<dyn std::error::Error>> {
    let sequence = "00000000-0000-0000-0000-000000000001";
    let track = "00000000-0000-0000-0000-000000000002";
    let media = "00000000-0000-0000-0000-000000000003";
    let clip = "00000000-0000-0000-0000-000000000004";
    let time =
        |value: i64, timescale: u32| serde_json::json!({"value": value, "timescale": timescale});
    let request: TransactionRequest = serde_json::from_value(serde_json::json!({
        "requestId": "type",
        "apiVersion": API_VERSION,
        "expectedRevision": 0,
        "label": "Type",
        "dryRun": false,
        "operations": [
            {"type": "importMedia", "id": media, "sourcePath": "voice.wav"},
            {"type": "createSequence", "id": sequence, "name": "Main"},
            {"type": "createTrack", "sequenceId": sequence, "id": track, "kind": "audio"},
            {"type": "insertClip", "sequenceId": sequence, "trackId": track, "id": clip, "mediaId": media,
             "timelineStart": time(0, 1), "sourceStart": time(0, 1), "sourceDuration": time(3, 1)},
            {"type": "setClipAudioType", "sequenceId": sequence, "trackId": track, "clipId": clip,
             "audioType": "dialogue"}
        ]
    }))?;
    let transaction = request.into_transaction()?;
    let mut project = Project::new("Protocol type");
    CommandEngine::execute_transaction(&mut project, transaction.label, transaction.commands)?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    assert_eq!(
        snapshot["sequences"][0]["tracks"][0]["clips"][0]["audioType"],
        "dialogue"
    );

    // A null type clears it, and the snapshot then omits the field.
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "clear", "apiVersion": API_VERSION,
        "operation": {"type": "setClipAudioType", "sequenceId": sequence, "trackId": track,
                      "clipId": clip, "audioType": null}
    }))?;
    CommandEngine::execute_transaction(&mut project, "Clear", vec![request.into_command()?])?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    assert!(
        snapshot["sequences"][0]["tracks"][0]["clips"][0]
            .get("audioType")
            .is_none()
    );
    Ok(())
}

#[test]
fn set_clip_time_remap_runs_through_the_engine_and_shows_in_the_snapshot()
-> Result<(), Box<dyn std::error::Error>> {
    let sequence = "00000000-0000-0000-0000-000000000001";
    let track = "00000000-0000-0000-0000-000000000002";
    let media = "00000000-0000-0000-0000-000000000003";
    let clip = "00000000-0000-0000-0000-000000000004";
    let time =
        |value: i64, timescale: u32| serde_json::json!({"value": value, "timescale": timescale});
    let point = |t: i64, s: i64| serde_json::json!({"time": time(t, 1), "source": time(s, 1)});
    let request: TransactionRequest = serde_json::from_value(serde_json::json!({
        "requestId": "remap",
        "apiVersion": API_VERSION,
        "expectedRevision": 0,
        "label": "Remap",
        "dryRun": false,
        "operations": [
            {"type": "importMedia", "id": media, "sourcePath": "source.mp4"},
            {"type": "createSequence", "id": sequence, "name": "Main"},
            {"type": "createTrack", "sequenceId": sequence, "id": track, "kind": "video"},
            {"type": "insertClip", "sequenceId": sequence, "trackId": track, "id": clip, "mediaId": media,
             "timelineStart": time(0, 1), "sourceStart": time(0, 1), "sourceDuration": time(4, 1)},
            {"type": "setClipTimeRemap", "sequenceId": sequence, "trackId": track, "clipId": clip,
             "points": [point(0, 0), point(2, 1), point(3, 1), point(4, 4)]}
        ]
    }))?;
    let transaction = request.into_transaction()?;
    let mut project = Project::new("Protocol remap");
    CommandEngine::execute_transaction(&mut project, transaction.label, transaction.commands)?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    let remap = &snapshot["sequences"][0]["tracks"][0]["clips"][0]["timeRemap"];
    assert_eq!(remap.as_array().map(Vec::len), Some(4));
    assert_eq!(remap[1], point(2, 1));

    // Null removes it, and the snapshot then omits the field.
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "clear", "apiVersion": API_VERSION,
        "operation": {"type": "setClipTimeRemap", "sequenceId": sequence, "trackId": track,
                      "clipId": clip, "points": null}
    }))?;
    CommandEngine::execute_transaction(&mut project, "Clear", vec![request.into_command()?])?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    assert!(
        snapshot["sequences"][0]["tracks"][0]["clips"][0]
            .get("timeRemap")
            .is_none()
    );
    Ok(())
}

#[test]
#[allow(clippy::too_many_lines)]
fn set_transition_style_runs_through_the_engine_and_shows_in_the_snapshot()
-> Result<(), Box<dyn std::error::Error>> {
    let sequence = "00000000-0000-0000-0000-000000000001";
    let track = "00000000-0000-0000-0000-000000000002";
    let media = "00000000-0000-0000-0000-000000000003";
    let (first, second) = (
        "00000000-0000-0000-0000-000000000004",
        "00000000-0000-0000-0000-000000000005",
    );
    let transition = "00000000-0000-0000-0000-000000000006";
    let time =
        |value: i64, timescale: u32| serde_json::json!({"value": value, "timescale": timescale});
    let request: TransactionRequest = serde_json::from_value(serde_json::json!({
        "requestId": "style",
        "apiVersion": API_VERSION,
        "expectedRevision": 0,
        "label": "Wipe",
        "dryRun": false,
        "operations": [
            {"type": "importMedia", "id": media, "sourcePath": "source.mp4"},
            {"type": "createSequence", "id": sequence, "name": "Main"},
            {"type": "createTrack", "sequenceId": sequence, "id": track, "kind": "video"},
            {"type": "insertClip", "sequenceId": sequence, "trackId": track, "id": first, "mediaId": media,
             "timelineStart": time(0, 1), "sourceStart": time(0, 1), "sourceDuration": time(3, 1)},
            {"type": "insertClip", "sequenceId": sequence, "trackId": track, "id": second, "mediaId": media,
             "timelineStart": time(3, 1), "sourceStart": time(4, 1), "sourceDuration": time(3, 1)},
            {"type": "addTransition", "sequenceId": sequence, "id": transition, "outgoingClip": first,
             "incomingClip": second, "duration": time(1, 1), "alignment": "centered", "kind": "dissolve"},
            {"type": "setTransitionStyle", "sequenceId": sequence, "transitionId": transition,
             "kind": "wipe", "direction": "up", "softness": 20}
        ]
    }))?;
    let transaction = request.into_transaction()?;
    let mut project = Project::new("Protocol style");
    CommandEngine::execute_transaction(&mut project, transaction.label, transaction.commands)?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    let shown = &snapshot["sequences"][0]["transitions"][0];
    assert_eq!(shown["kind"], "wipe");
    assert_eq!(shown["direction"], "up");
    assert_eq!(shown["softness"], 20);

    // A direction on a dip, or a softness on a push, is refused before it
    // reaches the engine.
    for operation in [
        serde_json::json!({"type": "setTransitionStyle", "sequenceId": sequence,
                           "transitionId": transition, "kind": "dipToBlack", "direction": "left"}),
        serde_json::json!({"type": "setTransitionStyle", "sequenceId": sequence,
                           "transitionId": transition, "kind": "push", "softness": 0}),
        serde_json::json!({"type": "setTransitionStyle", "sequenceId": sequence,
                           "transitionId": transition, "kind": "wipe", "softness": 51}),
    ] {
        let request: Request = serde_json::from_value(serde_json::json!({
            "requestId": "bad", "apiVersion": API_VERSION, "operation": operation
        }))?;
        assert!(matches!(
            request.into_command(),
            Err(super::ProtocolError::InvalidTransitionStyle)
        ));
    }

    // A dissolve shows its kind but no direction or softness.
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "dissolve", "apiVersion": API_VERSION,
        "operation": {"type": "setTransitionStyle", "sequenceId": sequence,
                      "transitionId": transition, "kind": "dissolve"}
    }))?;
    CommandEngine::execute_transaction(&mut project, "Dissolve", vec![request.into_command()?])?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    let shown = &snapshot["sequences"][0]["transitions"][0];
    assert_eq!(shown["kind"], "dissolve");
    assert!(shown.get("direction").is_none() && shown.get("softness").is_none());

    // Irises and the clock take a softness; a dip to color a colour.
    let style = |project: &mut Project,
                 operation: serde_json::Value|
     -> Result<serde_json::Value, Box<dyn std::error::Error>> {
        let request: Request = serde_json::from_value(serde_json::json!({
            "requestId": "shape", "apiVersion": API_VERSION, "operation": operation
        }))?;
        CommandEngine::execute_transaction(project, "Shape", vec![request.into_command()?])?;
        let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&*project))?;
        Ok(snapshot["sequences"][0]["transitions"][0].clone())
    };
    for kind in ["irisRound", "irisBox", "clockWipe"] {
        let shown = style(
            &mut project,
            serde_json::json!({"type": "setTransitionStyle", "sequenceId": sequence,
                               "transitionId": transition, "kind": kind, "softness": 15}),
        )?;
        assert_eq!(shown["kind"], kind);
        assert_eq!(shown["softness"], 15);
        assert!(shown.get("direction").is_none() && shown.get("color").is_none());
    }
    let shown = style(
        &mut project,
        serde_json::json!({"type": "setTransitionStyle", "sequenceId": sequence,
                           "transitionId": transition, "kind": "dipToColor", "color": "#0A80c8"}),
    )?;
    assert_eq!(shown["kind"], "dipToColor");
    assert_eq!(shown["color"], "#0a80c8");
    assert!(shown.get("softness").is_none());
    for operation in [
        serde_json::json!({"type": "setTransitionStyle", "sequenceId": sequence,
                           "transitionId": transition, "kind": "irisBox", "direction": "up"}),
        serde_json::json!({"type": "setTransitionStyle", "sequenceId": sequence,
                           "transitionId": transition, "kind": "dipToBlack", "color": "#ffffff"}),
        serde_json::json!({"type": "setTransitionStyle", "sequenceId": sequence,
                           "transitionId": transition, "kind": "dipToColor", "color": "teal"}),
        serde_json::json!({"type": "setTransitionStyle", "sequenceId": sequence,
                           "transitionId": transition, "kind": "dipToColor", "color": "#12345"}),
        serde_json::json!({"type": "setTransitionStyle", "sequenceId": sequence,
                           "transitionId": transition, "kind": "dipToColor", "softness": 5}),
    ] {
        let request: Request = serde_json::from_value(serde_json::json!({
            "requestId": "bad", "apiVersion": API_VERSION, "operation": operation
        }))?;
        assert!(matches!(
            request.into_command(),
            Err(super::ProtocolError::InvalidTransitionStyle)
        ));
    }
    Ok(())
}

#[test]
fn multicam_runs_through_the_engine_and_shows_in_the_snapshot()
-> Result<(), Box<dyn std::error::Error>> {
    let sequence = "00000000-0000-0000-0000-000000000001";
    let track = "00000000-0000-0000-0000-000000000002";
    let (wide, close) = (
        "00000000-0000-0000-0000-000000000003",
        "00000000-0000-0000-0000-000000000005",
    );
    let clip = "00000000-0000-0000-0000-000000000004";
    let multicam = "00000000-0000-0000-0000-000000000006";
    let time =
        |value: i64, timescale: u32| serde_json::json!({"value": value, "timescale": timescale});
    let request: TransactionRequest = serde_json::from_value(serde_json::json!({
        "requestId": "multicam",
        "apiVersion": API_VERSION,
        "expectedRevision": 0,
        "label": "Multicam",
        "dryRun": false,
        "operations": [
            {"type": "importMedia", "id": wide, "sourcePath": "wide.mp4"},
            {"type": "importMedia", "id": close, "sourcePath": "close.mp4"},
            {"type": "createSequence", "id": sequence, "name": "Main"},
            {"type": "createTrack", "sequenceId": sequence, "id": track, "kind": "video"},
            {"type": "insertClip", "sequenceId": sequence, "trackId": track, "id": clip, "mediaId": wide,
             "timelineStart": time(0, 1), "sourceStart": time(5, 1), "sourceDuration": time(3, 1)},
            {"type": "createMulticamSource", "id": multicam, "name": "Interview", "angles": [
                {"mediaId": wide, "delay": time(0, 1)},
                {"mediaId": close, "delay": time(2, 1)}]},
            {"type": "setMulticamSound", "id": multicam, "soundAngle": 0},
            {"type": "setClipAngle", "sequenceId": sequence, "trackId": track, "clipId": clip,
             "multicamId": multicam, "angle": 1}
        ]
    }))?;
    let transaction = request.into_transaction()?;
    let mut project = Project::new("Protocol multicam");
    CommandEngine::execute_transaction(&mut project, transaction.label, transaction.commands)?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    let shown = &snapshot["sequences"][0]["tracks"][0]["clips"][0];
    assert_eq!(shown["mediaId"], close);
    assert_eq!(shown["sourceStart"], time(3, 1));
    assert_eq!(
        shown["angle"],
        serde_json::json!({"multicamId": multicam, "angle": 1})
    );
    assert_eq!(
        snapshot["multicamSources"],
        serde_json::json!([{"id": multicam, "name": "Interview", "soundAngle": 0, "angles": [
            {"mediaId": wide, "delay": time(0, 1)},
            {"mediaId": close, "delay": time(2, 1)}]}])
    );
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "remove", "apiVersion": API_VERSION,
        "operation": {"type": "removeMulticamSource", "id": multicam}
    }))?;
    assert!(
        CommandEngine::execute_transaction(&mut project, "Remove", vec![request.into_command()?])
            .is_err(),
        "a source in use stays"
    );
    Ok(())
}

/// `setClipsEnabled` (#682).
#[test]
fn set_clips_enabled_runs_through_the_engine_and_shows_in_the_snapshot()
-> Result<(), Box<dyn std::error::Error>> {
    let sequence = "00000000-0000-0000-0000-000000000001";
    let track = "00000000-0000-0000-0000-000000000002";
    let media = "00000000-0000-0000-0000-000000000003";
    let clip = "00000000-0000-0000-0000-000000000004";
    let time =
        |value: i64, timescale: u32| serde_json::json!({"value": value, "timescale": timescale});
    let request: TransactionRequest = serde_json::from_value(serde_json::json!({
        "requestId": "enable",
        "apiVersion": API_VERSION,
        "expectedRevision": 0,
        "label": "Disable",
        "dryRun": false,
        "operations": [
            {"type": "importMedia", "id": media, "sourcePath": "take.mov"},
            {"type": "createSequence", "id": sequence, "name": "Main"},
            {"type": "createTrack", "sequenceId": sequence, "id": track, "kind": "video"},
            {"type": "insertClip", "sequenceId": sequence, "trackId": track, "id": clip, "mediaId": media,
             "timelineStart": time(0, 1), "sourceStart": time(0, 1), "sourceDuration": time(3, 1)},
            {"type": "setClipsEnabled", "sequenceId": sequence, "clipIds": [clip], "enabled": false}
        ]
    }))?;
    let transaction = request.into_transaction()?;
    let mut project = Project::new("Protocol enable");
    CommandEngine::execute_transaction(&mut project, transaction.label, transaction.commands)?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    assert_eq!(
        snapshot["sequences"][0]["tracks"][0]["clips"][0]["enabled"],
        false
    );

    // Enabled is the default, so the snapshot leaves it out.
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "back", "apiVersion": API_VERSION,
        "operation": {"type": "setClipsEnabled", "sequenceId": sequence, "clipIds": [clip],
                      "enabled": true}
    }))?;
    CommandEngine::execute_transaction(&mut project, "Enable", vec![request.into_command()?])?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    assert!(
        snapshot["sequences"][0]["tracks"][0]["clips"][0]
            .get("enabled")
            .is_none()
    );
    Ok(())
}
